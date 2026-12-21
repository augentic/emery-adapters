//! Opens a change over a staged case, reviews it, and reads the run back from its log and review.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, io};

use emery_sdk::{Anchor, Claim, ClaimKind, Evidence, Lexicon};
use serde::Deserialize;
use serde_json::Value;

use crate::build::{Build, Failure, build, failure, strings};
use crate::case::{Behaviour, Case, ExpectedClaim, Outcome};
use crate::change::{self, Approved, Review};
use crate::grade::{Holders, Stated, citations, cites, held, mechanism, stem, under};
use crate::stage::retarget;
use crate::{Rung, Settings, Turns, emery};

const BOOTSTRAP: &str = "start";
const CHANGE: &[&str] = &["change", "--config", "emery.toml"];

pub struct Run {
    pub n: usize,
    pub rung: Rung,
    pub wall: Duration,
    pub exit: Option<i32>,
    pub tail: String,
    // the failure envelope a refused run printed among its log lines
    pub failure: Option<Failure>,
    // each record the change adds, changes, or retires, as the `change`
    // envelope reports it: `{ operation, id }`, an addition by placeholder
    pub changes: Vec<Value>,
    // each seam's accepted evidence, under the source it was mined from
    pub evidence: Vec<(String, Evidence)>,
    pub completions: Vec<Completion>,
    // the surfaces each source's seams were cut from, as its adapter logged them
    pub surveyed: BTreeMap<String, Vec<Surveyed>>,
    // the modules each source's survey placed under no surface, by the
    // adapter's own count (`placed by model`), else as the model listed them
    // (the SDK's `surveyed by model` line)
    pub unreached: BTreeMap<String, usize>,
    // the change and the proposal its review showed, which a build names
    pub approved: Option<Approved>,
    // the proposed specification, as `show change` reviews it, each
    // requirement carrying the claims that explain it as `sources` and its
    // statement as `body`
    pub spec: Option<Value>,
    // the proposed design, its decisions as reviewed
    pub design: Option<Value>,
    // the summary of a stillborn attempt this run was put again after
    pub dead: Option<String>,
    // the build of the proposal, on `--build` after a review that showed one
    pub build: Option<Build>,
}

impl Run {
    pub fn summary(&self) -> String {
        let specified = match self.exit {
            Some(0) => format!(
                "ok in {}s, {} completions, {} claims",
                self.wall.as_secs(),
                self.completions.len(),
                self.evidence.iter().map(|(_, evidence)| evidence.claims.len()).sum::<usize>()
            ),
            Some(code) => {
                let died = self.died_in().map_or_default(|label| format!(" in `{label}`"));
                format!("exit {code}{died} after {}s", self.wall.as_secs())
            }
            None => format!("killed after {}s", self.wall.as_secs()),
        };
        match &self.build {
            Some(build) => format!("{specified}; build {}", build.summary()),
            None => specified,
        }
    }

    // Whether the backend's cap ended a completion: what the next rung of
    // the ladder is for.
    pub fn starved(&self) -> bool {
        self.completions
            .iter()
            .any(|completion| matches!(completion.outcome.as_str(), "timeout" | "inactive"))
    }

    // Whether the backend refused the run before any claim was accepted:
    // `bad_gateway` exits 4, and with no evidence there is nothing to grade.
    pub fn stillborn(&self) -> bool {
        self.exit == Some(4) && self.evidence.is_empty()
    }

    pub fn passed(&self) -> bool {
        self.exit == Some(0) && !self.starved()
    }

    // The recovery code the engine refused the run with, if it was refused.
    pub fn code(&self) -> Option<&str> {
        self.failure.as_ref().map(|failure| failure.code.as_str())
    }

    // What the run made of its sources: staged where its proposal was read
    // back, else refused under the engine's code, else failed.
    pub fn outcome(&self) -> Outcome<'_> {
        if self.spec.is_some() {
            return Outcome::Staged;
        }
        self.code().map_or(Outcome::Failed, Outcome::Refused)
    }

    // The label of the completion a failed run died in: the one the backend
    // or the gate ended, the siblings it aborted set aside.
    pub fn died_in(&self) -> Option<&str> {
        self.completions
            .iter()
            .rev()
            .find(|completion| !matches!(completion.outcome.as_str(), "ok" | "corrected" | "abort"))
            .or_else(|| self.completions.last())
            .map(|completion| completion.label.as_str())
    }

    // Where the accepted requirement claims anchor against the surfaces the
    // surveys decided, each source's against its own, the bootstrap set
    // aside — its span is its module or its guard, not a registration or a
    // declaration; none when no adapter logged a surface span.
    pub fn landing(&self) -> Option<Landing> {
        let spans: Vec<SurfaceSpan<'_>> = self
            .surveyed
            .iter()
            .flat_map(|(source, surfaces)| {
                surfaces.iter().filter(|surface| surface.stem != BOOTSTRAP).filter_map(|surface| {
                    let (first, last) = surface.span()?;
                    Some(SurfaceSpan {
                        source: source.as_str(),
                        entry: surface.entry.as_str(),
                        first,
                        last,
                    })
                })
            })
            .collect();
        if spans.is_empty() {
            return None;
        }
        let mut landing = Landing::default();
        for (source, claim) in self.sourced(ClaimKind::Requirement) {
            let Some(Ok(anchor)) = claim.anchor() else { continue };
            let Some((start, end)) = anchor.lines else { continue };
            let matching =
                || spans.iter().filter(|span| span.source == source && span.entry == anchor.path);
            if matching().any(|span| start <= span.first && span.first <= end) {
                landing.head += 1;
            } else if matching().any(|span| span.first < start && end <= span.last) {
                landing.inside += 1;
            } else {
                landing.outside += 1;
            }
        }
        Some(landing)
    }

    // Every accepted claim of `kind`, with the source it was mined from.
    fn sourced(&self, kind: ClaimKind) -> impl Iterator<Item = (&str, &Claim)> {
        self.evidence
            .iter()
            .flat_map(|(source, evidence)| {
                evidence.claims.iter().map(move |claim| (source.as_str(), claim))
            })
            .filter(move |(_, claim)| claim.kind == kind)
    }

    pub fn claims(&self, kind: ClaimKind) -> impl Iterator<Item = &Claim> {
        self.sourced(kind).map(|(_, claim)| claim)
    }

    pub fn claims_of<'r>(
        &'r self, source: &'r str, kind: ClaimKind,
    ) -> impl Iterator<Item = &'r Claim> {
        self.sourced(kind).filter(move |(of, _)| *of == source).map(|(_, claim)| claim)
    }

    // The id of the accepted criterion through which `requirement` covers
    // `claim`, when one does: a criterion of the claim's source held to its
    // lines, under a claim id the requirement cites from that source — the
    // engine's own reading of `covered`.
    fn covers(&self, requirement: &Value, claim: &ExpectedClaim) -> Option<String> {
        let Ok(wanted) = Anchor::parse(&claim.anchor) else { return None };
        let parents: Vec<&str> = requirement["sources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cited| cited["source"].as_str() == Some(claim.source.as_str()))
            .filter_map(|cited| cited["claim"].as_str())
            .collect();
        self.claims_of(&claim.source, ClaimKind::Criterion).find_map(|criterion| {
            let Some(Ok(anchor)) = criterion.anchor() else { return None };
            let id = criterion.id.as_deref()?;
            (held(anchor, wanted) && parents.iter().any(|parent| under(id, parent)))
                .then(|| id.to_owned())
        })
    }

    pub fn meets(&self, requirement: &Value, claim: &ExpectedClaim) -> bool {
        cites(requirement, claim) || self.covers(requirement, claim).is_some()
    }

    // The requirements holding `behaviour`: those citing one of its claims,
    // and those holding one as a criterion alone.
    pub fn holders(&self, behaviour: &Behaviour) -> Holders {
        let requirements = self.requirements();
        let citing: Vec<usize> = (0..requirements.len())
            .filter(|&index| {
                behaviour.claims.iter().any(|claim| cites(&requirements[index], claim))
            })
            .collect();
        let covering = (0..requirements.len())
            .filter(|index| !citing.contains(index))
            .filter(|&index| {
                behaviour
                    .claims
                    .iter()
                    .any(|claim| self.covers(&requirements[index], claim).is_some())
            })
            .collect();
        Holders { citing, covering }
    }

    // The criteria through which the requirements at `indices` hold
    // `behaviour`, each under its requirement's subject.
    pub fn criteria_under(&self, indices: &[usize], behaviour: &Behaviour) -> Vec<String> {
        indices
            .iter()
            .flat_map(|&index| {
                behaviour.claims.iter().filter_map(move |claim| {
                    self.covers(&self.requirements()[index], claim)
                        .map(|id| format!("`{id}` under `{}`", self.subject(index)))
                })
            })
            .collect()
    }

    pub fn subject(&self, index: usize) -> String {
        self.requirements()[index]["subject"]
            .as_str()
            .map_or_else(|| index.to_string(), str::to_owned)
    }

    // The stems each source's requirement claims lead with, as (source, stem).
    pub fn stems(&self) -> BTreeSet<(&str, &str)> {
        self.sourced(ClaimKind::Requirement)
            .filter_map(|(source, claim)| Some((source, stem(claim.id.as_deref()?)?)))
            .collect()
    }

    pub fn stems_of<'r>(&'r self, source: &'r str) -> BTreeSet<&'r str> {
        self.stems().into_iter().filter(|(of, _)| *of == source).map(|(_, stem)| stem).collect()
    }

    pub fn ids(&self) -> BTreeSet<(&str, &str)> {
        self.sourced(ClaimKind::Requirement)
            .filter_map(|(source, claim)| Some((source, claim.id.as_deref()?)))
            .collect()
    }

    // The (source, entry, stem) triples the surveys decided, however many
    // surfaces share one.
    pub fn pairs(&self) -> BTreeSet<(&str, &str, &str)> {
        self.surveyed
            .iter()
            .flat_map(|(source, surfaces)| {
                surfaces.iter().map(move |surface| {
                    (source.as_str(), surface.entry.as_str(), surface.stem.as_str())
                })
            })
            .collect()
    }

    pub fn pairs_of<'r>(&'r self, source: &'r str) -> BTreeSet<(&'r str, &'r str)> {
        self.pairs()
            .into_iter()
            .filter(|(of, _, _)| *of == source)
            .map(|(_, entry, stem)| (entry, stem))
            .collect()
    }

    pub fn requirements(&self) -> &[Value] {
        self.spec
            .as_ref()
            .and_then(|spec| spec["requirements"].as_array())
            .map_or_default(Vec::as_slice)
    }

    pub fn subjects(&self) -> BTreeSet<&str> {
        self.requirements()
            .iter()
            .filter_map(|requirement| requirement["subject"].as_str())
            .collect()
    }

    // The records the proposal stages under `operation`: `add`, `change`,
    // or `retire`.
    pub fn changed(&self, operation: &str) -> usize {
        self.changes.iter().filter(|change| change["operation"] == operation).count()
    }

    pub fn unknown_outcomes(&self) -> usize {
        self.requirements()
            .iter()
            .filter_map(|requirement| requirement["scenarios"].as_array())
            .flatten()
            .flat_map(|scenario| strings(&scenario["then"]))
            .filter(|outcome| outcome == "[unknown]")
            .count()
    }

    // The proposed design's decisions.
    pub fn decisions(&self) -> usize {
        self.design
            .as_ref()
            .and_then(|design| design["decisions"].as_array())
            .map_or_default(Vec::len)
    }

    pub fn mechanism(&self) -> Vec<Stated> {
        mechanism(self.requirements())
    }

    // The lexicon the run's specification is held to, as the engine holds
    // its spec draft: the fixed names, and the packages the accepted `call`
    // claims spell before the `:` of their `callee`.
    pub fn lexicon(&self) -> Lexicon {
        Lexicon::from_packages(
            self.claims(ClaimKind::Call)
                .filter_map(|claim| claim.extras.get("callee")?.as_str())
                .filter_map(|callee| callee.split_once(':').map(|(package, _)| package)),
        )
    }

    // Every place the specification's own words name a technology, in the
    // order the gates read them: each accepted `requirement` and
    // `criterion` claim's id and body, then the proposed specification's
    // statements and scenario lines. Each is one the SDK's or the engine's
    // gate should have returned for correction, so the list is expected
    // empty.
    pub fn leaks(&self) -> Vec<String> {
        let lexicon = self.lexicon();
        let mut leaks = Vec::new();
        let mut leak = |label: String, text: &str| {
            let named = lexicon.names(text);
            if !named.is_empty() {
                let named: Vec<String> = named.iter().map(|name| format!("`{name}`")).collect();
                leaks.push(format!("{label} names {}", named.join(", ")));
            }
        };

        // the accepted claims
        for (kind, field) in
            [(ClaimKind::Requirement, "statement"), (ClaimKind::Criterion, "criterion")]
        {
            for (source, claim) in self.sourced(kind) {
                let id = claim.id.as_deref().unwrap_or("<unnamed>");
                leak(format!("{source}:`{id}` id"), id);
                if let Some(text) = claim.extras.get(field).and_then(Value::as_str) {
                    leak(format!("{source}:`{id}` {field}"), text);
                }
            }
        }

        // the specification
        for requirement in self.requirements() {
            let subject = requirement["subject"].as_str().unwrap_or("?");
            if let Some(statement) = requirement["statement"].as_str() {
                leak(format!("`{subject}` statement"), statement);
            }
            for (index, scenario) in
                requirement["scenarios"].as_array().into_iter().flatten().enumerate()
            {
                let number = index + 1;
                for field in ["given", "when", "then"] {
                    let lines = match &scenario[field] {
                        Value::String(line) => vec![line.clone()],
                        value => strings(value),
                    };
                    for line in lines {
                        leak(format!("`{subject}` scenario {number} {field}"), &line);
                    }
                }
            }
        }

        leaks
    }

    // The requirements citing `source`.
    pub fn citing(&self, source: &str) -> usize {
        self.requirements()
            .iter()
            .filter(|requirement| citations(requirement).any(|(of, _)| of == source))
            .count()
    }

    pub fn tokens(&self) -> Tokens {
        self.completions
            .iter()
            .map(|completion| completion.tokens)
            .fold(Tokens::default(), Tokens::add)
    }
}

// One surface as an adapter's `surveyed` line spells it; `lines` is its
// registration or declaration, `L<n>` or `L<n>-L<n>`, where the adapter
// logs one.
#[derive(Deserialize)]
pub struct Surveyed {
    pub name: String,
    pub entry: String,
    pub stem: String,
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default)]
    lines: Option<String>,
}

impl Surveyed {
    fn span(&self) -> Option<(u64, u64)> {
        let text = self.lines.as_deref()?.strip_prefix('L')?;
        let (start, end) = text.split_once("-L").unwrap_or((text, text));
        Some((start.parse().ok()?, end.parse().ok()?))
    }
}

struct SurfaceSpan<'a> {
    source: &'a str,
    entry: &'a str,
    first: u64,
    last: u64,
}

// Where the accepted requirement claims land against the registered or
// declared surfaces: covering a surface's own first line — the span a
// requirement over a whole handler takes, from its decorator or
// registration — inside a surface's span past that line, or outside every
// surface (the bootstrap's module among the outside). What an arm over the
// anchor set is read by.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Landing {
    pub head: usize,
    pub inside: usize,
    pub outside: usize,
}

impl Display for Landing {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} covering a surface's head, {} inside a surface past it, {} outside every surface",
            self.head, self.inside, self.outside
        )
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    pub reasoning: u64,
}

impl Tokens {
    pub const fn add(self, other: Self) -> Self {
        Self {
            input: self.input + other.input,
            cached: self.cached + other.cached,
            output: self.output + other.output,
            reasoning: self.reasoning + other.reasoning,
        }
    }
}

pub struct Completion {
    pub label: String,
    pub outcome: String,
    pub duration: Duration,
    pub tokens: Tokens,
    pub shell: ShellUse,
    pub writes: Writes,
}

// The shell calls one completion made: how many, their summed wall time
// from the call to its completion, and the bytes their results carried back.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ShellUse {
    pub calls: usize,
    pub time: Duration,
    pub bytes: u64,
}

// What one turn's `write_files` and `edit_files` calls did, read from the
// SDK's `responded` lines: the `write_files` calls answered, and among the
// files they wrote those the turn had written before, those written empty,
// and those rewritten at under half their last size; the `edit_files` calls
// answered; and the calls of either tool refused.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Writes {
    pub calls: usize,
    pub rewrites: usize,
    pub empty: usize,
    pub shrinking: usize,
    pub edits: usize,
    pub refused: usize,
}

impl Writes {
    pub const fn any(&self) -> bool {
        self.calls + self.edits + self.refused > 0
    }
}

impl Display for Writes {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "write_files {} calls, {} rewrites, {} empty, {} shrinking",
            self.calls, self.rewrites, self.empty, self.shrinking
        )?;
        if self.edits > 0 {
            write!(f, "; edit_files {} calls", self.edits)?;
        }
        if self.refused > 0 {
            write!(f, "; {} refused", self.refused)?;
        }
        Ok(())
    }
}

#[expect(clippy::disallowed_methods, reason = "the eval is a native operator tool, not a guest")]
pub fn run(
    project: &Path, settings: &Settings, case: &Case, n: usize, rung: Rung, tag: &str,
) -> io::Result<Run> {
    // every run proposes for a new target of its own
    retarget(project, settings, n)?;
    let started = Instant::now();
    let rust_log = settings.rust_log(case);
    let output = emery(project, settings, &rust_log, rung, CHANGE, Turns::Live)?;
    let wall = started.elapsed();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    fs::write(project.join(format!("{tag}.stderr")), stderr.as_bytes())?;
    fs::write(project.join(format!("{tag}.stdout")), stdout.as_bytes())?;
    let facts = survey_facts(&stderr);
    if !facts.is_empty() {
        fs::write(project.join(format!("{tag}.facts.md")), facts_text(&facts))?;
    }

    // what the run opened, read back through `show change`
    let envelope: Option<Value> = serde_json::from_str(&stdout).ok();
    let opened = change::opened(&output.stdout);
    let mut run = Run {
        n,
        rung,
        wall,
        exit: output.status.code(),
        tail: tail(&stderr),
        failure: failure(&stderr),
        changes: envelope
            .as_ref()
            .and_then(|out| out["changes"].as_array())
            .cloned()
            .unwrap_or_default(),
        evidence: accepted(&stderr),
        completions: completions(&stderr),
        surveyed: surveyed(&stderr),
        unreached: unreached(&stderr),
        approved: None,
        spec: None,
        design: None,
        dead: None,
        build: None,
    };
    if run.exit == Some(0)
        && let Some(number) = opened
    {
        let shown = change::show(project, settings, &rust_log, rung, number)?;
        let stderr = String::from_utf8_lossy(&shown.stderr);
        fs::write(project.join(format!("{tag}.review.stderr")), stderr.as_bytes())?;
        // the review read, or the change it cannot resolve graded as the refusal it is
        if shown.status.success() {
            let review = Review::decode(number, &shown.stdout).map_err(io::Error::other)?;
            fs::write(
                project.join(format!("{tag}.review.json")),
                serde_json::to_string_pretty(&review.document)?,
            )?;
            run.spec = Some(cited(&review.document));
            run.design = Some(review.document["design"].clone());
            run.approved = Some(review.approved);
        } else {
            run.exit = shown.status.code();
            run.failure = failure(&stderr);
            run.tail = tail(&stderr);
        }
    }
    // the claims are graded whether or not the engine's turns landed after them
    for (index, (source, evidence)) in run.evidence.iter().enumerate() {
        fs::write(
            project.join(format!("{tag}.evidence-{source}-{index}.json")),
            serde_json::to_string_pretty(evidence)?,
        )?;
    }

    // the proposal is built once its review showed it, as the ladder reads
    // it: a starved run climbs a rung instead, and a failed one opened none
    if settings.build
        && run.passed()
        && let Some(approved) = &run.approved
    {
        eprintln!("eval: `{}` run {n} building at {}", case.name, settings.build_rung);
        run.build = Some(build(project, settings, case, tag, approved, run.spec.as_ref())?);
    }

    Ok(run)
}

// The proposed specification of a `show change` document with its
// contracts beside the requirements, each requirement carrying the claims
// that explain it as `sources` — the shape a requirement's citations are
// graded in — and its statement as `body`. A citation names its record as
// the saved request holds it, an addition by the placeholder `numbered`
// maps to the permanent id the review shows.
pub fn cited(document: &Value) -> Value {
    let mut spec = document["spec"].clone();
    if let Some(record) = spec.as_object_mut() {
        record.insert("contracts".to_owned(), document["contracts"]["contracts"].clone());
    }
    let numbered = &document["numbered"];
    let citations = document["citations"].as_array().map_or_default(Vec::as_slice);
    let record_of = |cited: &Value| {
        let id = cited["record-id"].as_str()?;
        Some(numbered[id].as_str().unwrap_or(id).to_owned())
    };
    if let Some(requirements) = spec["requirements"].as_array_mut() {
        for requirement in requirements {
            let id = requirement["id"].as_str().unwrap_or_default().to_owned();
            let sources = citations
                .iter()
                .filter(|cited| record_of(cited).as_deref() == Some(id.as_str()))
                .map(|cited| {
                    let mut source = cited.clone();
                    if let Some(fields) = source.as_object_mut() {
                        fields.remove("record-id");
                    }
                    source
                })
                .collect();
            let sources = Value::Array(sources);
            let body = Value::Array(requirement.get("statement").cloned().into_iter().collect());
            if let Some(record) = requirement.as_object_mut() {
                record.insert("sources".to_owned(), sources);
                record.insert("body".to_owned(), body);
            }
        }
    }
    spec
}

// An adapter's `survey facts` trace line carries the text rendered before the
// model as one JSON string at the end of the line, per source.
fn survey_facts(stderr: &str) -> BTreeMap<String, String> {
    stderr
        .lines()
        .filter(|line| line.contains(" survey facts source="))
        .filter_map(|line| {
            let source = field(line, " source=")?;
            let (_, json) = line.split_once(" facts=")?;
            Some((source.to_owned(), serde_json::from_str(json.trim()).ok()?))
        })
        .collect()
}

// The value a log line carries under `<key>=`, bare up to the next space.
fn field<'l>(line: &'l str, key: &str) -> Option<&'l str> {
    let (_, rest) = line.split_once(key)?;
    rest.split_whitespace().next()
}

// One source's facts bare; several each under a heading naming the source.
fn facts_text(facts: &BTreeMap<String, String>) -> String {
    if facts.len() == 1
        && let Some(text) = facts.values().next()
    {
        return text.clone();
    }
    facts
        .iter()
        .map(|(source, text)| format!("# source `{source}`\n\n{text}\n"))
        .collect::<Vec<_>>()
        .join("\n")
}

// The survey facts a staged project's adapters render, read from one run that
// spends no turn: the run fails at the first completion, after the facts
// are logged.
pub fn facts(project: &Path, settings: &Settings, case: &Case) -> io::Result<String> {
    retarget(project, settings, 1)?;
    let rust_log = settings.rust_log(case);
    let rung =
        settings.ladder.first().copied().ok_or_else(|| io::Error::other("EVAL_LADDER: no rung"))?;
    let output = emery(project, settings, &rust_log, rung, CHANGE, Turns::None)?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    fs::write(project.join("facts.stderr"), stderr.as_bytes())?;
    let facts = survey_facts(&stderr);
    if facts.is_empty() {
        let adapters: Vec<&str> = case.expected.adapters().collect();
        return Err(io::Error::other(format!(
            "no `survey facts` line from {adapters:?} (does any survey? is each at `trace` in \
             RUST_LOG?); the run ended:\n{}",
            tail(&stderr)
        )));
    }
    Ok(facts_text(&facts))
}

// The last five lines of a log, in order, for a failed run's summary.
pub fn tail(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().rev().take(5).collect();
    lines.reverse();
    lines.join("\n")
}

// The SDK's `accepted` trace line carries each seam's evidence as one JSON
// object at the end of the line, under the source it was mined from.
pub fn accepted(stderr: &str) -> Vec<(String, Evidence)> {
    stderr
        .lines()
        .filter(|line| line.contains(" accepted source="))
        .filter_map(|line| {
            let source = field(line, " source=")?;
            let (_, json) = line.split_once("evidence=")?;
            Some((source.to_owned(), serde_json::from_str(json.trim()).ok()?))
        })
        .collect()
}

// An adapter's `surveyed` trace line carries the surfaces as one JSON array
// at the end of the line, per source.
pub fn surveyed(stderr: &str) -> BTreeMap<String, Vec<Surveyed>> {
    stderr
        .lines()
        .filter(|line| line.contains(" surveyed source="))
        .filter_map(|line| {
            let source = field(line, " source=")?;
            let (_, json) = line.split_once("surfaces=")?;
            Some((source.to_owned(), serde_json::from_str(json.trim()).ok()?))
        })
        .collect()
}

// An adapter's `placed by model` info line carries how many modules no
// surface reaches by code's own count; the SDK's `surveyed by model` line,
// how many the accepted inventory listed as `unreached`. The count is the
// adapter's where it logs one, per source.
pub fn unreached(stderr: &str) -> BTreeMap<String, usize> {
    let count = |mark: &str, key: &str| {
        stderr
            .lines()
            .filter(|line| line.contains(mark))
            .filter_map(|line| {
                Some((field(line, " source=")?.to_owned(), field(line, key)?.parse().ok()?))
            })
            .collect::<BTreeMap<String, usize>>()
    };
    let mut counts = count(" surveyed by model source=", "unreached=");
    counts.extend(count(" placed by model source=", "unplaced="));
    counts
}

// The backend's one line per completion: `label="…"` in the span, then
// `key=value` pairs after the message. The lines before it fill the rest:
// the completion's shell calls, under its `complete{n=…}` span, paired
// start to completion by subject; and the SDK's `responded` lines of the
// turn it ran, `turn=build`, which the outcome line closes, since a build's
// turns never overlap.
#[derive(Default)]
struct TurnWrites {
    writes: Writes,
    sizes: BTreeMap<String, u64>,
}

pub fn completions(stderr: &str) -> Vec<Completion> {
    let mut completions = Vec::new();
    let mut shells: BTreeMap<u64, ShellUse> = BTreeMap::new();
    let mut started: BTreeMap<(u64, String), Vec<u64>> = BTreeMap::new();
    let mut open: BTreeMap<String, TurnWrites> = BTreeMap::new();
    for line in stderr.lines() {
        if let Some((head, tail)) = line.split_once(": completion outcome=") {
            let label = span_label(head);
            let fields: BTreeMap<&str, &str> = tail
                .split(' ')
                .filter_map(|pair| pair.split_once('='))
                .map(|(key, value)| (key, value.trim_matches('"')))
                .collect();
            let count = |key: &str| {
                fields.get(key).and_then(|value| value.parse::<u64>().ok()).unwrap_or(0)
            };
            let turn = label;
            completions.push(Completion {
                label: label.to_owned(),
                outcome: leading_value(tail).to_owned(),
                duration: Duration::from_millis(count("duration_ms")),
                tokens: Tokens {
                    input: count("input_tokens"),
                    cached: count("cache_read_tokens"),
                    output: count("output_tokens"),
                    reasoning: count("reasoning_tokens"),
                },
                shell: span_n(head).and_then(|span| shells.remove(&span)).unwrap_or_default(),
                writes: open.remove(turn).map_or_default(|turn| turn.writes),
            });
        } else if let Some((head, tail)) = line.split_once(" tool call tool=shell") {
            if let (Some(span), Some(at)) = (span_n(head), instant(line)) {
                let subject = field(tail, "subject=").unwrap_or("").to_owned();
                started.entry((span, subject)).or_default().push(at);
            }
        } else if let Some((head, tail)) = line.split_once(" tool call completed tool=shell") {
            if let (Some(span), Some(at)) = (span_n(head), instant(line)) {
                let subject = field(tail, "subject=").unwrap_or("").to_owned();
                let shell = shells.entry(span).or_default();
                shell.calls += 1;
                shell.bytes += field(tail, "result_bytes=")
                    .and_then(|bytes| bytes.parse::<u64>().ok())
                    .unwrap_or(0);
                if let Some(from) = started
                    .get_mut(&(span, subject))
                    .and_then(|starts| (!starts.is_empty()).then(|| starts.remove(0)))
                {
                    shell.time += Duration::from_micros(at.saturating_sub(from));
                }
            }
        } else if let Some((_, tail)) = line.split_once("target::write: responded turn=") {
            let (turn, rest) = tail.split_once(' ').unwrap_or((tail, ""));
            responded(rest, open.entry(turn.to_owned()).or_default());
        }
    }
    completions
}

fn span_label(head: &str) -> &str {
    head.split_once("label=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or_default(|(label, _)| label)
}

fn leading_value(tail: &str) -> &str {
    tail.split(' ').next().unwrap_or("").trim_matches('"')
}

// The `n` of the `complete{n=…}` span a backend line sits under.
fn span_n(head: &str) -> Option<u64> {
    field(head, "complete{n=")?.trim_end_matches(|ch: char| !ch.is_ascii_digit()).parse().ok()
}

// One `responded` line of the SDK's writer, after `turn=<id> `, folded into
// the turn's counts: a `write_files` call (`wrote=Some(["path"=bytes, ..])`),
// an `edit_files` call (`edited=Some([..])`), or either refused (`error=Some(..)`).
fn responded(rest: &str, turn: &mut TurnWrites) {
    if rest.contains("error=Some(") {
        turn.writes.refused += 1;
        return;
    }
    if rest.contains("tool=\"edit_files\"") {
        turn.writes.edits += 1;
        return;
    }
    turn.writes.calls += 1;
    for (path, bytes) in written_in(rest) {
        if let Some(&last) = turn.sizes.get(&path) {
            turn.writes.rewrites += 1;
            if last > 0 && bytes * 2 < last {
                turn.writes.shrinking += 1;
            }
        }
        if bytes == 0 {
            turn.writes.empty += 1;
        }
        turn.sizes.insert(path, bytes);
    }
}

// The files a `write_files` line wrote, each with its bytes: `wrote=Some(["path"=bytes, ..])`.
fn written_in(rest: &str) -> Vec<(String, u64)> {
    let Some(list) = between(rest, "wrote=Some([") else {
        return Vec::new();
    };
    list.split(", ")
        .filter_map(|entry| {
            let (path, bytes) = entry.trim().rsplit_once("\"=")?;
            Some((path.trim_start_matches('"').to_owned(), bytes.trim().parse().ok()?))
        })
        .collect()
}

// The text between `key` and the `])` closing its list.
fn between<'l>(line: &'l str, key: &str) -> Option<&'l str> {
    let (_, rest) = line.split_once(key)?;
    let end = rest.find("])")?;
    Some(&rest[..end])
}

// The microseconds since the epoch a backend line's leading timestamp
// names, `2026-10-12T07:13:44.434540Z`, for differences within one run.
fn instant(line: &str) -> Option<u64> {
    let stamp = line.split_whitespace().next()?.strip_suffix('Z')?;
    let (date, time) = stamp.split_once('T')?;
    let mut ymd = date.split('-').map(str::parse::<i64>);
    let (year, month, day) = (ymd.next()?.ok()?, ymd.next()?.ok()?, ymd.next()?.ok()?);
    let mut hms = time.split(':');
    let hour: u64 = hms.next()?.parse().ok()?;
    let minute: u64 = hms.next()?.parse().ok()?;
    let seconds = hms.next()?;
    let (second, fraction) = seconds.split_once('.').unwrap_or((seconds, "0"));
    let second: u64 = second.parse().ok()?;
    let micros: u64 = format!("{fraction:0<6}")[..6].parse().ok()?;
    // days from civil, proleptic Gregorian
    let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days: u64 = (era * 146_097 + doe - 719_468).try_into().ok()?;
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1_000_000 + micros)
}
