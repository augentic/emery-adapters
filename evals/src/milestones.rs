//! Mines a planned case once, then delivers the change it opened milestone by milestone.
//!
//! The mined project is kept as it stood. Each attempt is a whole copy of it,
//! held to the mined change and an empty target before its first milestone.
//! An attempt opens each milestone with `emery change <number> --milestone`,
//! reviews it, builds the proposal its review shows, and stops at the first
//! step that does not publish.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, Instant};
use std::{fs, io};

use emery_sdk::spec::Contract;
use serde::Deserialize as _;
use serde_json::{Value, json};

use crate::build::{Build, built, refused, remove_worktree_builds, strings};
use crate::card::short;
use crate::case::Case;
use crate::change::{self, Approved, Review};
use crate::fidelity::Target;
use crate::grade::stem;
use crate::reference::Reference;
use crate::reference::oracle::{Delivered, GroupReading};
use crate::run::{Run, Tokens, instant, run};
use crate::stage::{RUN_1, copy_whole, git, stage};
use crate::{Settings, Turns, emery};

// The one config every step reads, which carries the `[plan]` table.
const CONFIG: &str = "emery.toml";
// Where the mined change is recorded, beside the mined project.
const MINED: &str = "mined.json";

// Whether `case` is delivered by milestone under these settings.
pub fn planned(settings: &Settings, case: &Case) -> bool {
    settings.build && settings.target == Target::Omnia && case.expected.plan.is_some()
}

// The mining run, graded as a case's run is, and the delivery's card.
pub struct Delivery {
    pub mined: Run,
    pub text: String,
}

// Stages `case` under `dir/<case>/`, mines it once at the ladder's first rung
// with no rerun, then delivers the change `EVAL_RUNS` times, each attempt in
// a whole copy of the mined project beside it.
pub fn deliver(dir: &Path, settings: &Settings, case: &Case) -> io::Result<Delivery> {
    let plan = case.expected.plan.as_ref().ok_or_else(|| io::Error::other("no plan"))?;
    let home = dir.join(&case.name);
    let project = stage(&home, case, settings)?;
    let config = project.join(CONFIG);
    let staged = fs::read_to_string(&config)?;
    fs::write(&config, format!("{staged}{}", plan.table()))?;

    // the one mining run
    eprintln!("eval: `{}` mining once at {}", case.name, settings.ladder[0]);
    let mined = run(&project, settings, case, 1, settings.ladder[0], RUN_1)?;
    eprintln!("eval: `{}` mined: {}", case.name, mined.summary());
    let walk = Walk {
        settings,
        case,
        rust_log: settings.rust_log(case),
    };
    let seed = match walk.seed(&project, &mined) {
        Ok(seed) => seed,
        Err(why) => {
            let text = card(case, &mined, Err(&why), &[]);
            return Ok(Delivery { mined, text });
        }
    };
    fs::write(home.join(MINED), serde_json::to_string_pretty(&seed.record())?)?;

    // the attempts, one after another, each in a copy of its own
    let mut attempts = Vec::with_capacity(settings.runs);
    for n in 1..=settings.runs {
        let copy = home.join(format!("attempt-{n}"));
        copy_whole(&project, &copy)?;
        eprintln!("eval: `{}` attempt {n} in {}", case.name, copy.display());
        let attempt = walk.attempt(n, copy, &seed)?;
        eprintln!("eval: `{}` attempt {n}: {}", case.name, attempt.outcome());
        attempts.push(attempt);
    }
    let text = card(case, &mined, Ok(&seed), &attempts);
    Ok(Delivery { mined, text })
}

struct Walk<'a> {
    settings: &'a Settings,
    case: &'a Case,
    rust_log: String,
}

// The mined change every attempt starts from.
struct Seed {
    change: u64,
    proposal: String,
    digest: String,
    // the commit the target repository stands at, with no result branch
    base: String,
    plan: Vec<Planned>,
    // the reference's scenarios, `<group>/<name>`, which every reading accounts for
    scenarios: Vec<String>,
}

// One milestone as the review of the mined change lists it.
struct Planned {
    records: Vec<String>,
    requirements: u64,
    scenarios: u64,
    examples: u64,
    // the stems of the requirements it holds, by their subjects
    stems: BTreeSet<String>,
}

impl Planned {
    // The requirement records it holds, as the request names them.
    fn requirement_ids(&self) -> BTreeSet<&str> {
        self.records.iter().map(String::as_str).filter(|id| id.starts_with("REQ-")).collect()
    }
}

impl Seed {
    fn record(&self) -> Value {
        let plan: Vec<Value> = self
            .plan
            .iter()
            .map(|planned| {
                json!({
                    "records": planned.records,
                    "requirements": planned.requirements,
                    "scenarios": planned.scenarios,
                    "examples": planned.examples,
                    "stems": planned.stems,
                })
            })
            .collect();
        json!({
            "change": self.change,
            "proposal": self.proposal,
            "digest": self.digest,
            "base": self.base,
            "milestones": plan,
        })
    }

    // How much of `group`'s behaviour the first `published` milestones
    // deliver: the group is the stem its requirements lead with. Where the
    // published steps were not the plan's milestones, in order, the mapping
    // is unknown.
    fn delivered(&self, group: &str, published: usize, faithful: bool) -> Delivered {
        if !faithful {
            return Delivered::Unknown;
        }
        let holding: Vec<usize> =
            (0..self.plan.len()).filter(|index| self.plan[*index].stems.contains(group)).collect();
        if holding.is_empty() {
            return Delivered::Unknown;
        }
        let done = holding.iter().filter(|index| **index < published).count();
        match done {
            0 => Delivered::Not,
            done if done == holding.len() => Delivered::Whole,
            _ => Delivered::Partly,
        }
    }
}

impl Walk<'_> {
    fn emery(&self, project: &Path, args: &[&str], turns: Turns) -> io::Result<Output> {
        emery(project, self.settings, &self.rust_log, self.settings.ladder[0], args, turns)
    }

    // What the mining run left to deliver: its change and proposal, the
    // digest the store gives the change, the empty target's commit, and the
    // milestones its review lists; why not, where the mining stands short.
    fn seed(&self, project: &Path, mined: &Run) -> Result<Seed, String> {
        let (Some(approved), Some(review)) = (&mined.approved, &mined.review) else {
            return Err(format!("the mining run reviewed no change: {}", mined.summary()));
        };
        let read = self.read(project, approved.change, "mined")?;
        let base = git(&project.join(repository()), &["rev-parse", "HEAD"])
            .map_err(|error| format!("the target repository: {error}"))?;
        let plan =
            Planned::listed(review).ok_or("the review of the mined change lists no milestones")?;
        let scenarios =
            Reference::locate(&self.settings.root, self.case.expected.reference.as_deref())
                .map(|reference| reference.scenario_names())
                .transpose()
                .map_err(|error| format!("the reference's scenarios: {error}"))?
                .unwrap_or_default();
        Ok(Seed {
            change: approved.change,
            proposal: approved.proposal.clone(),
            digest: read,
            base,
            plan,
            scenarios,
        })
    }

    // The digest the store gives change `number`, read with no model and the
    // read kept as `<log>.read.*`.
    fn read(&self, project: &Path, number: u64, log: &str) -> Result<String, String> {
        let number = number.to_string();
        let output = self
            .emery(project, &["change", &number], Turns::None)
            .map_err(|error| format!("`change {number}`: {error}"))?;
        keep(project, &format!("{log}.read"), &output).map_err(|error| error.to_string())?;
        if let Some(refusal) = refused(&output, "change") {
            return Err(refusal);
        }
        let envelope: Value = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("`change {number}` answered no JSON: {error}"))?;
        envelope["digest"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("`change {number}` names no digest"))
    }

    // Whether the copy at `project` holds the mined change at its digest and
    // the target at the mined commit with no result branch.
    fn guard(&self, project: &Path, seed: &Seed) -> Result<(), String> {
        let digest = self.read(project, seed.change, "guard")?;
        if digest != seed.digest {
            return Err(format!("the copy holds change {} at digest `{digest}`", seed.change));
        }
        let repository = project.join(repository());
        let head = git(&repository, &["rev-parse", "HEAD"]).map_err(|error| error.to_string())?;
        if head != seed.base {
            return Err(format!("the copy's target stands at `{head}`, not `{}`", seed.base));
        }
        let branch = format!("refs/heads/emery/{RUN_1}");
        let standing = git(&repository, &["for-each-ref", "--format=%(refname)", &branch])
            .map_err(|error| error.to_string())?;
        if !standing.is_empty() {
            return Err(format!("the copy's target already has `emery/{RUN_1}`"));
        }
        Ok(())
    }

    // One attempt over the copy at `project`: each milestone opened,
    // reviewed and built in turn, the last through the mined change itself,
    // stopping at the first step that does not publish.
    #[expect(
        clippy::disallowed_methods,
        reason = "the eval is a native operator tool, not a guest"
    )]
    fn attempt(&self, n: usize, project: PathBuf, seed: &Seed) -> io::Result<Attempt> {
        let started = Instant::now();
        let mut attempt = Attempt {
            n,
            project,
            steps: Vec::new(),
            stop: None,
            wall: Duration::ZERO,
        };
        if let Err(why) = self.guard(&attempt.project, seed) {
            attempt.stop = Some(format!("the copy is not the mined project: {why}"));
            attempt.wall = started.elapsed();
            return Ok(attempt);
        }
        for index in 0..=seed.plan.len() {
            if index == seed.plan.len() {
                attempt.stop = Some(format!(
                    "`--milestone` still opened a milestone after the {} the plan lists",
                    seed.plan.len()
                ));
                break;
            }
            match self.step(&attempt.project, seed, index)? {
                Ok(step) => {
                    let halted = step.stop();
                    let last = step.last;
                    attempt.steps.push(step);
                    if let Some(why) = halted {
                        attempt.stop = Some(why);
                        break;
                    }
                    if last {
                        break;
                    }
                }
                Err(why) => {
                    attempt.stop = Some(why);
                    break;
                }
            }
        }
        attempt.wall = started.elapsed();

        // the host's pass over the last published candidate, the scoring
        // basis, and over the candidate a failed build left, read apart
        let published = attempt.steps.iter().rposition(|step| step.published().is_some());
        let failed = attempt
            .steps
            .last()
            .filter(|step| step.published().is_none())
            .map(|_| attempt.steps.len() - 1);
        for index in published.into_iter().chain(failed) {
            let step = &mut attempt.steps[index];
            let tag = step.tag();
            let spec = Some(&step.review.spec);
            step.build.read_host(&attempt.project, self.settings, self.case, &tag, spec)?;
            remove_worktree_builds(&attempt.project);
        }
        Ok(attempt)
    }

    // Milestone `index` of the plan: opened, reviewed and built. `Err` is
    // why the step stopped before a build, with nothing built.
    #[expect(
        clippy::disallowed_methods,
        reason = "the eval is a native operator tool, not a guest"
    )]
    fn step(&self, project: &Path, seed: &Seed, index: usize) -> io::Result<Result<Step, String>> {
        let tag = format!("milestone-{}", index + 1);
        let number = seed.change.to_string();
        let args = ["change", number.as_str(), "--milestone", "--config", CONFIG];
        let started = Instant::now();
        let output = self.emery(project, &args, Turns::None)?;
        let opened_wall = started.elapsed();
        keep(project, &format!("{tag}.open"), &output)?;
        if let Some(refusal) = refused(&output, "change --milestone") {
            return Ok(Err(format!("milestone {} was not opened: {refusal}", index + 1)));
        }
        let Ok(envelope) = serde_json::from_slice::<Value>(&output.stdout) else {
            return Ok(Err(format!("milestone {}: `--milestone` answered no JSON", index + 1)));
        };
        let carried: Vec<u64> = envelope["carried"]
            .as_array()
            .map_or_default(|all| all.iter().filter_map(Value::as_u64).collect());
        let (change, last) = match envelope["outcome"].as_str() {
            Some("opened") => match envelope["change"].as_u64() {
                Some(change) => (change, false),
                None => return Ok(Err(format!("milestone {} names no change", index + 1))),
            },
            Some("milestone-last") => (seed.change, true),
            outcome => {
                return Ok(Err(format!(
                    "milestone {}: `--milestone` answered `{}`, opening nothing",
                    index + 1,
                    outcome.unwrap_or("nothing")
                )));
            }
        };
        let opened = Opened {
            command: format!("emery {}", args.join(" ")),
            change,
            carried,
            records: envelope["changes"].as_array().map_or_default(|all| {
                all.iter().filter_map(|c| c["id"].as_str()).map(str::to_owned).collect()
            }),
            wall: opened_wall,
        };

        // the review of what opened, whose proposal the build names
        let started = Instant::now();
        let shown =
            change::show(project, self.settings, &self.rust_log, self.settings.ladder[0], change)?;
        let review_wall = started.elapsed();
        keep(project, &format!("{tag}.review"), &shown)?;
        if let Some(refusal) = refused(&shown, "show change") {
            return Ok(Err(format!("the review of change {change} failed: {refusal}")));
        }
        let review = match Review::decode(change, &shown.stdout) {
            Ok(review) => Reviewed::read(review, review_wall),
            Err(why) => return Ok(Err(why)),
        };
        let records = if last { review.placeholders() } else { opened.records.clone() };
        let partition = seed.plan[index].requirement_ids()
            == records.iter().map(String::as_str).filter(|id| id.starts_with("REQ-")).collect();
        if last && index + 1 != seed.plan.len() {
            eprintln!(
                "eval: `{}` the mined change is its own last milestone at step {}, of {} planned",
                self.case.name,
                index + 1,
                seed.plan.len()
            );
        }

        // the build of exactly the reviewed proposal
        eprintln!(
            "eval: `{}` {tag} building change {change} at {}",
            self.case.name, self.settings.build_rung
        );
        let build = built(project, self.settings, self.case, &tag, &review.approved)?;
        remove_worktree_builds(project);
        let ended = build.envelope.is_some() || build.failure.is_some();
        let trace = fs::read_to_string(project.join(format!("{tag}.build.stderr")))
            .map_or_else(|_| Trace::read("", false), |stderr| Trace::read(&stderr, ended));
        Ok(Ok(Step {
            index,
            last,
            opened,
            records,
            partition,
            review,
            build,
            trace,
        }))
    }
}

// The target repository every attempt's copy holds, beneath its project.
fn repository() -> String {
    format!(".emery/vcs/repos/{RUN_1}")
}

impl Planned {
    // Each milestone the review's `milestones` lists, with the stems its
    // requirements lead with; none where the review lists none.
    fn listed(review: &Value) -> Option<Vec<Self>> {
        let milestones = review["milestones"].as_array().filter(|all| !all.is_empty())?;
        let requirements = review["spec"]["requirements"].as_array().map_or_default(Vec::as_slice);
        let subject = |id: &str| {
            let permanent = review["numbered"][id].as_str().unwrap_or(id);
            requirements
                .iter()
                .find(|requirement| requirement["id"] == permanent)
                .and_then(|requirement| requirement["subject"].as_str())
                .and_then(stem)
                .map(str::to_owned)
        };
        Some(
            milestones
                .iter()
                .map(|milestone| {
                    let records = strings(&milestone["records"]);
                    let stems = records
                        .iter()
                        .filter(|id| id.starts_with("REQ-"))
                        .filter_map(|id| subject(id))
                        .collect();
                    Self {
                        requirements: milestone["requirements"].as_u64().unwrap_or_default(),
                        scenarios: milestone["scenarios"].as_u64().unwrap_or_default(),
                        examples: milestone["examples"].as_u64().unwrap_or_default(),
                        records,
                        stems,
                    }
                })
                .collect(),
        )
    }
}

// What became of the engine's one repair in a build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Repair {
    // a candidate's verdict is in the log, no repair followed, and the build ended
    None,
    // the first verdict failed and the build ended with no repair candidate
    Attempted,
    // the repair build committed a second candidate
    Committed,
    // the log does not show which, as one cut short or with no engine trace
    Unknown,
}

impl Repair {
    const fn cell(self) -> &'static str {
        match self {
            Self::None => "no",
            Self::Attempted => "attempted, no candidate",
            Self::Committed => "committed",
            Self::Unknown => "[unknown]",
        }
    }
}

// What the engine's and the SDK's trace in a build's log shows: the
// repair, each candidate committed, and how long verification took.
struct Trace {
    repair: Repair,
    candidates: Vec<String>,
    // whether the log runs from the build's start to its answer
    complete: bool,
    // from each candidate's commit to its verdict; none where no pair shows,
    // or where a committed candidate has no verdict
    verification: Option<Duration>,
}

const BUILDING: &str = " emery_engine::build: building ";
const COMMITTED: &str = " emery_engine::build: committed candidate=";
const REPAIRING: &str = " emery_engine::build: the verdict did not pass; building once more";
const VERIFIED: &str = " emery_sdk::target::verify: verified ";

impl Trace {
    // The trace in a build's log; `ended` where the build's output carries an
    // envelope or a refusal, so the log ran to its end.
    fn read(stderr: &str, ended: bool) -> Self {
        let mut trace = Self {
            repair: Repair::Unknown,
            candidates: Vec::new(),
            complete: false,
            verification: None,
        };
        if !stderr.contains(BUILDING) {
            return trace;
        }
        trace.complete = ended;
        let judged =
            stderr.split_once(COMMITTED).is_some_and(|(_, after)| after.contains(VERIFIED));
        trace.repair = match stderr.split_once(REPAIRING) {
            Some((_, after)) if after.contains(COMMITTED) => Repair::Committed,
            Some(_) if ended => Repair::Attempted,
            None if ended && judged => Repair::None,
            _ => Repair::Unknown,
        };
        let mut committed = None;
        for line in stderr.lines() {
            if let Some((_, rest)) = line.split_once(COMMITTED) {
                trace.candidates.push(rest.split_whitespace().next().unwrap_or(rest).to_owned());
                committed = instant(line);
            } else if line.contains(VERIFIED)
                && let (Some(from), Some(to)) = (committed.take(), instant(line))
            {
                let spent = Duration::from_micros(to.saturating_sub(from));
                trace.verification = Some(trace.verification.unwrap_or_default() + spent);
            }
        }
        if committed.is_some() {
            trace.verification = None;
        }
        trace
    }
}

// Keeps one command's output beside the run as `<log>.stdout` / `<log>.stderr`.
fn keep(project: &Path, log: &str, output: &Output) -> io::Result<()> {
    fs::write(project.join(format!("{log}.stdout")), &output.stdout)?;
    fs::write(project.join(format!("{log}.stderr")), &output.stderr)
}

struct Attempt {
    n: usize,
    project: PathBuf,
    steps: Vec<Step>,
    // why the plan stopped; none where every milestone published
    stop: Option<String>,
    wall: Duration,
}

impl Attempt {
    fn outcome(&self) -> String {
        let published = self.published();
        self.stop.as_ref().map_or_else(
            || format!("every milestone published ({published})"),
            |stop| format!("{published} published, then stopped: {stop}"),
        )
    }

    fn published(&self) -> usize {
        self.steps.iter().filter(|step| step.published().is_some()).count()
    }

    fn last_published(&self) -> Option<&Step> {
        self.steps.iter().rev().find(|step| step.published().is_some())
    }

    fn builds(&self) -> impl Iterator<Item = &Build> {
        self.steps.iter().map(|step| &step.build)
    }
}

// How a step's change was opened.
struct Opened {
    command: String,
    change: u64,
    carried: Vec<u64>,
    // what the opened milestone holds, an addition by its placeholder
    records: Vec<String>,
    wall: Duration,
}

// What the review of a step's change showed.
struct Reviewed {
    approved: Approved,
    wall: Duration,
    // the proposed specification with its contracts beside the requirements
    spec: Value,
    // each record the change adds, changes or retires, by permanent ID
    changes: Vec<String>,
    numbered: Value,
    requirements: Vec<String>,
    // the recorded examples the proposal holds, `None` where its contracts
    // do not read as the pinned records
    examples: Option<usize>,
    // the requirements no recorded example names
    unproven: Vec<String>,
}

impl Reviewed {
    fn read(review: Review, wall: Duration) -> Self {
        let document = &review.document;
        let examples = Vec::<Contract>::deserialize(&document["contracts"]["contracts"])
            .ok()
            .map(|contracts| contracts.iter().filter(|contract| contract.is_example()).count());
        let requirements = document["spec"]["requirements"].as_array().map_or_default(|all| {
            all.iter()
                .filter_map(|requirement| requirement["id"].as_str())
                .map(str::to_owned)
                .collect()
        });
        Self {
            spec: crate::run::cited(document),
            changes: document["changes"].as_array().map_or_default(|all| {
                all.iter().filter_map(|change| change["id"].as_str()).map(str::to_owned).collect()
            }),
            numbered: document["numbered"].clone(),
            requirements,
            examples,
            unproven: strings(&document["unproven"]),
            approved: review.approved,
            wall,
        }
    }

    // The records the change holds as the request names them: an addition
    // by the placeholder the review numbered.
    fn placeholders(&self) -> Vec<String> {
        let by_placeholder = self.numbered.as_object();
        self.changes
            .iter()
            .map(|id| {
                by_placeholder
                    .and_then(|map| {
                        map.iter().find(|(_, permanent)| permanent.as_str() == Some(id))
                    })
                    .map_or_else(|| id.clone(), |(placeholder, _)| placeholder.clone())
            })
            .collect()
    }

    // The requirements the proposal keeps standing, which earlier milestones
    // delivered, since the target started empty.
    fn kept(&self) -> BTreeSet<&str> {
        let changed: BTreeSet<&str> = self.changes.iter().map(String::as_str).collect();
        self.requirements.iter().map(String::as_str).filter(|id| !changed.contains(id)).collect()
    }
}

struct Step {
    index: usize,
    last: bool,
    opened: Opened,
    records: Vec<String>,
    // whether the requirements it holds are those its plan entry lists
    partition: bool,
    review: Reviewed,
    build: Build,
    trace: Trace,
}

impl Step {
    fn tag(&self) -> String {
        format!("milestone-{}", self.index + 1)
    }

    fn published(&self) -> Option<&str> {
        self.build.published()
    }

    // Why the plan stops here: a build that did not publish.
    fn stop(&self) -> Option<String> {
        if self.published().is_some() {
            return None;
        }
        Some(format!(
            "the build of change {} did not publish: {}",
            self.opened.change,
            self.summary()
        ))
    }

    // The build's outcome and time. An envelope other than `published`
    // carries no coverage or checks, so none are counted.
    fn summary(&self) -> String {
        let build = &self.build;
        match build.envelope.as_ref().and_then(|out| out["outcome"].as_str()) {
            Some(outcome) if outcome != "published" => {
                format!("`{outcome}` in {}s", build.wall.as_secs())
            }
            _ => build.summary(),
        }
    }

    // Every check of the verdict the build ended on, as its envelope or a
    // failed verification's detail carries them; none where neither does, as
    // after `already-published`, which verified nothing.
    fn checks(&self) -> Option<Vec<Value>> {
        let build = &self.build;
        let carried = match (&build.envelope, &build.failure) {
            (Some(out), _) => &out["checks"],
            (None, Some(failure)) => &failure.detail["checks"],
            (None, None) => return None,
        };
        carried.as_array().cloned()
    }

    // The requirements a published build lists as `unproven`, which the
    // envelope omits when there are none; none for any other outcome.
    fn built_unproven(&self) -> Option<usize> {
        self.build.published()?;
        self.build.envelope.as_ref().map(|out| strings(&out["unproven"]).len())
    }

    // The candidates the build committed: the engine's trace, else what its
    // output names; none where neither shows one and the trace is cut short.
    fn candidates(&self) -> Option<Vec<String>> {
        if !self.trace.candidates.is_empty() {
            return Some(self.trace.candidates.clone());
        }
        let detail = self.build.failure.as_ref().map(|failure| &failure.detail);
        let named: Vec<String> = [
            detail.and_then(|detail| detail["repaired"].as_str()),
            detail.and_then(|detail| detail["candidate"].as_str()),
            self.build.published(),
        ]
        .into_iter()
        .flatten()
        .map(str::to_owned)
        .collect();
        (!named.is_empty() || self.trace.complete).then_some(named)
    }

    // Whether the step opened what the plan lists at its place: its
    // requirements, and the mined change itself only at the plan's end.
    const fn faithful(&self, planned: usize) -> bool {
        self.partition && self.last == (self.index + 1 == planned)
    }
}

// The delivery's card: the mined change and its plan, then each attempt.
fn card(case: &Case, mined: &Run, seed: Result<&Seed, &String>, attempts: &[Attempt]) -> String {
    let mut text = format!("\n## Milestone delivery: `{}`\n\n", case.name);
    let _ = writeln!(text, "- Mined once, at {}: {}.", mined.rung, mined.summary());
    let _ = writeln!(
        text,
        "- The case's row above grades this mining run alone, with no build columns: its whole \
         proposal is never built. The milestones below are built instead."
    );
    let seed = match seed {
        Ok(seed) => seed,
        Err(why) => {
            let _ = writeln!(text, "- No attempt ran: {why}.");
            return text;
        }
    };
    let _ = writeln!(
        text,
        "- Change {}, proposal `{}`, digest `{}`, over the empty target at `{}`.",
        seed.change,
        short(&seed.proposal),
        seed.digest,
        short(&seed.base)
    );
    let _ = writeln!(
        text,
        "- Metered energy: `[unknown]`; engineer minutes: `[unknown]`, the operator's to record."
    );

    // the plan
    let _ = writeln!(
        text,
        "\n### The plan\n\n| milestone | requirements | scenarios | examples | stems | records |\n| --- | --- | --- | --- | --- | --- |"
    );
    for (index, planned) in seed.plan.iter().enumerate() {
        let stems: Vec<&str> = planned.stems.iter().map(String::as_str).collect();
        let _ = writeln!(
            text,
            "| {} | {} | {} | {} | {} | {} |",
            index + 1,
            planned.requirements,
            planned.scenarios,
            planned.examples,
            stems.join(", "),
            planned.records.join(", ")
        );
    }

    for attempt in attempts {
        attempt_card(&mut text, seed, attempt);
    }
    text
}

fn attempt_card(text: &mut String, seed: &Seed, attempt: &Attempt) {
    let tokens = attempt.builds().map(Build::tokens).fold(Tokens::default(), Tokens::add);
    let turns: usize = attempt.builds().map(|build| build.completions.len()).sum();
    let _ = writeln!(
        text,
        "\n### Attempt {}\n\n- In `{}`: {}.\n- Whole plan: {}s, {turns} turns, {} input and {} output tokens; metered Wh `[unknown]`.",
        attempt.n,
        attempt.project.display(),
        attempt.outcome(),
        attempt.wall.as_secs(),
        tokens.input,
        tokens.output,
    );
    if attempt.steps.is_empty() {
        return;
    }
    let _ = writeln!(
        text,
        "\n| milestone | change | carried | as planned | proposal | build | repair | verification | checks | earlier | replays | unproven | published |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for step in &attempt.steps {
        step_row(text, step);
    }
    let _ = writeln!(text);
    for step in &attempt.steps {
        step_evidence(text, step);
    }
    let planned = seed.plan.len();
    let faithful = attempt
        .steps
        .iter()
        .filter(|step| step.published().is_some())
        .all(|step| step.faithful(planned));
    if !faithful {
        let _ = writeln!(
            text,
            "\n- The milestones published are not the plan's, in its order, so which behaviour a \
             published milestone delivered is `[unknown]` and no group is scored."
        );
    }

    // the oracle over the last published candidate, then the failed one apart
    let published = attempt.published();
    match attempt.last_published() {
        Some(step) => {
            let _ = writeln!(
                text,
                "\n#### The oracle over {} (`{}`)\n",
                step.tag(),
                short(step.published().unwrap_or_default())
            );
            oracle_rows(text, seed, step, |group| seed.delivered(group, published, faithful));
        }
        None => {
            let _ =
                writeln!(text, "\n- No milestone published: no candidate to score, not a zero.");
        }
    }
    if let Some(step) = attempt.steps.last().filter(|step| step.published().is_none()) {
        let _ = writeln!(text, "\n#### The failed candidate of {}, read apart\n", step.tag());
        oracle_rows(text, seed, step, |_| Delivered::Unknown);
    }
}

fn step_row(text: &mut String, step: &Step) {
    let review = &step.review;
    let checks = step.checks();
    let kept = review.kept();
    let counted = |keep: &dyn Fn(&Value) -> bool| {
        checks.as_ref().map_or_else(
            || "[unknown]".to_owned(),
            |checks| checks.iter().filter(|check| keep(check)).count().to_string(),
        )
    };
    let all = counted(&|_| true);
    let earlier =
        counted(&|check| check["obligation"].as_str().is_some_and(|id| kept.contains(id)));
    let replays = counted(&|check| check["example"].is_string());
    let verification = step
        .trace
        .verification
        .map_or_else(|| "[unknown]".to_owned(), |spent| format!("{}s", spent.as_secs()));
    let carried: Vec<String> = step.opened.carried.iter().map(u64::to_string).collect();
    let change = if step.last {
        format!("{} (the mined change)", step.opened.change)
    } else {
        step.opened.change.to_string()
    };
    let _ = writeln!(
        text,
        "| {} | {change} | {} | {} | `{}` | {} | {} | {verification} | {all} | {earlier} | {replays} of {} examples | {} reviewed, {} built | {} |",
        step.index + 1,
        if carried.is_empty() { "—".to_owned() } else { carried.join(", ") },
        if step.partition { "yes" } else { "no" },
        short(&review.approved.proposal),
        step.summary(),
        step.trace.repair.cell(),
        review.examples.map_or_else(|| "[unknown]".to_owned(), |count| count.to_string()),
        review.unproven.len(),
        step.built_unproven().map_or_else(|| "[unknown]".to_owned(), |count| count.to_string()),
        step.published().map_or_else(|| "—".to_owned(), |commit| format!("`{}`", short(commit))),
    );
}

// What a step's row leaves out: how it was opened and what it holds, the
// candidates and refusal, the replays and the ordinary checks by who decided
// them, and how many requirements an example names.
fn step_evidence(text: &mut String, step: &Step) {
    let review = &step.review;
    let _ = writeln!(
        text,
        "- {}: `{}` in {}s, reviewed in {}s; holds {}.",
        step.tag(),
        step.opened.command,
        step.opened.wall.as_secs(),
        review.wall.as_secs(),
        step.records.join(", ")
    );
    let candidates = match step.candidates() {
        None => "`[unknown]`".to_owned(),
        Some(candidates) if candidates.is_empty() => "none".to_owned(),
        Some(candidates) => {
            let named: Vec<String> =
                candidates.iter().map(|commit| format!("`{}`", short(commit))).collect();
            named.join(", ")
        }
    };
    let _ = writeln!(text, "  - Candidates: {candidates}.");
    if let Some(failure) = &step.build.failure {
        let reason = failure.message.lines().next().unwrap_or_default();
        let _ = writeln!(text, "  - Refused `{}`: {reason}", failure.code);
    }
    let covered = review.requirements.len().saturating_sub(review.unproven.len());
    let _ = writeln!(
        text,
        "  - Examples name {covered} of the proposal's {} requirements.",
        review.requirements.len()
    );
    let Some(checks) = step.checks() else {
        let _ = writeln!(text, "  - Checks: `[unknown]`, the build's output carries no verdict.");
        return;
    };
    let replays: Vec<String> = checks
        .iter()
        .filter_map(|check| {
            let example = check["example"].as_str()?;
            Some(format!(
                "`{example}` ({}, {})",
                check["provenance"].as_str().unwrap_or("[unknown]"),
                check["status"].as_str().unwrap_or("[unknown]")
            ))
        })
        .collect();
    let by = |provenance: &str| {
        checks
            .iter()
            .filter(|check| !check["example"].is_string() && check["provenance"] == provenance)
            .count()
    };
    let replays = if replays.is_empty() { "none".to_owned() } else { replays.join(", ") };
    let _ = writeln!(
        text,
        "  - Replays: {replays}. Ordinary checks: {} by code, {} by a model.",
        by("code"),
        by("model")
    );
}

// The reference's scenarios by group, read from `step`'s host pass.
fn oracle_rows(text: &mut String, seed: &Seed, step: &Step, delivered: impl Fn(&str) -> Delivered) {
    let Some(fidelity) = step.build.host.fidelity() else {
        let _ = writeln!(text, "- not run: the host's pass read no candidate.");
        return;
    };
    let Some(comparison) = &fidelity.reference else {
        let _ = writeln!(text, "- not run: the case's reference was not compared.");
        return;
    };
    let readings: Vec<GroupReading> = comparison.oracle.readings(&seed.scenarios, delivered);
    let _ = writeln!(text, "| group | reading |\n| --- | --- |");
    for reading in &readings {
        let _ = writeln!(text, "| `{}` | {} |", reading.name, reading.cell());
    }
    let _ = writeln!(text, "\nEach scenario's outcome is in `{}`.", fidelity.file);
}
