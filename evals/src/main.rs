//! Live evaluation runner for shipped source and target adapters.
//!
//! Stages cases from `evals/cases/` under `.emery/eval/<card>/`, opens a
//! change with `emery change`, reviews it with `emery show change`, on
//! `--build` runs `emery build` of the reviewed proposal, and writes the
//! graded scorecard to `.emery/eval/<card>.md`. See `evals/README.md` for
//! flags.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "operator-facing CLI; stdout and stderr are the interface"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs, io};

mod build;
mod card;
mod case;
mod change;
mod fidelity;
mod grade;
mod journey;
mod milestones;
mod reference;
mod run;
mod stage;

use self::build::{build, oracle};
use self::card::scorecard;
use self::case::{CASES, Case, cases};
use self::fidelity::Target;
use self::grade::{Attempt, Report, grade};
use self::reference::Reference;
use self::run::{Run, facts, run};
use self::stage::stage;

// Where every result is written, beneath the repository root: staged cases,
// exported trees, logs, and scorecards. It is never under `target/`, which
// holds only what Cargo can rebuild and may be deleted at any time.
const RESULTS: &str = ".emery/eval";

const LADDER: &str = "600/120,1200/240,2400/480";
// A build's turn writes the whole assignment and repairs its findings, so it
// runs at the ladder's second rung from the start rather than losing the
// build to the first.
const BUILD_RUNG: &str = "1200/240";

// The backend the binary answers the model through, read from its file
// name: `emery-dev` is the genai runtime, anything else the shipped Cursor
// one. Each names its own model and budget variables, which the runner
// sets from the rung and the card records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    Cursor,
    GenAi,
}

impl Backend {
    fn of(emery: &Path) -> Self {
        if emery.file_stem().is_some_and(|stem| stem == "emery-dev") {
            Self::GenAi
        } else {
            Self::Cursor
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Cursor => "cursor",
            Self::GenAi => "genai",
        }
    }

    const fn model_var(self) -> &'static str {
        match self {
            Self::Cursor => "CURSOR_MODEL",
            Self::GenAi => "GENAI_MODEL",
        }
    }

    const fn default_model(self) -> &'static str {
        match self {
            Self::Cursor => "auto",
            Self::GenAi => "gpt-5.5",
        }
    }

    // Caps one completion; `inactivity_var` caps silence — Cursor's inactivity
    // exempts a running shell, while genai caps one shell command, so a build
    // rung's second figure is the longest `cargo` step under genai.
    const fn timeout_var(self) -> &'static str {
        match self {
            Self::Cursor => "CURSOR_TIMEOUT_SECS",
            Self::GenAi => "GENAI_TIMEOUT_SECS",
        }
    }

    const fn inactivity_var(self) -> &'static str {
        match self {
            Self::Cursor => "CURSOR_INACTIVITY_SECS",
            Self::GenAi => "GENAI_SHELL_TIMEOUT_SECS",
        }
    }

    // The budget variables the runner inherits and the card names where
    // the caller set them.
    const fn knobs(self) -> &'static [&'static str] {
        match self {
            Self::Cursor => &["CURSOR_MAX_TOOL_CALLS"],
            Self::GenAi => &[
                "GENAI_MAX_TOOL_CALLS",
                "GENAI_MAX_ROUNDS",
                "GENAI_MAX_CANDIDATES",
                "GENAI_MAX_REPEATS",
                "GENAI_MAX_TOKENS",
            ],
        }
    }
}

struct Settings {
    // the repository root, which every fixture path is relative to
    root: PathBuf,
    emery: PathBuf,
    // the binary's package store, where each component is staged under its
    // `eval:` reference
    store: PathBuf,
    // every component the run stages: each adapter a selected case runs
    // under and, on `--build`, the target
    wasm: BTreeMap<String, PathBuf>,
    // the target every run proposes for, which `change` requires; a
    // `--build` run builds each proposal through it
    target: Target,
    // whether each proposal is built
    build: bool,
    runs: usize,
    ladder: Vec<Rung>,
    // the one rung every `emery build` runs at, since a build's turn writes
    // a tree and repairs its findings where a change turn answers claims
    build_rung: Rung,
    backend: Backend,
    model: String,
    // the caller's `RUST_LOG`, when set, over the per-case default
    rust_log: Option<String>,
    // the backend's budget variables the caller set; the runner inherits
    // them, the card names them
    knobs: Vec<(String, String)>,
}

impl Settings {
    fn from_env(
        root: &Path, adapters: &BTreeSet<&str>, target: Target, build: bool,
    ) -> Result<Self, String> {
        // a relative path is from the repository root, the directory the
        // runner is run from; the binary runs with each staged project as
        // its directory, so the path it is spawned by must be absolute
        let given = |name: &str, default: &str| {
            root.join(env::var_os(name).map_or_else(|| PathBuf::from(default), PathBuf::from))
        };
        let emery = given("EMERY_BIN", "../emery/target/release/emery");
        if !emery.is_file() {
            return Err(format!("EMERY_BIN: no file at `{}`", emery.display()));
        }
        let store = env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(".emery/adapters"))
            .ok_or("HOME: unset, so the binary's store `~/.emery/adapters` has no home")?;
        let mut wasm = BTreeMap::new();
        let staged = build.then(|| target.name());
        for component in adapters.iter().copied().chain(staged) {
            // the crate is `emery-<kind>`; cargo spells the hyphen as an underscore
            let artifact = format!("emery_{component}");
            let name = format!("{}_WASM", artifact.to_uppercase());
            let path = given(&name, &format!("target/wasm32-wasip3/release/{artifact}.wasm"));
            if !path.is_file() {
                return Err(format!("{name}: no file at `{}`", path.display()));
            }
            wasm.insert(component.to_owned(), path);
        }
        let runs = match env::var("EVAL_RUNS") {
            Ok(runs) => runs.parse().map_err(|error| format!("EVAL_RUNS: `{runs}`: {error}"))?,
            Err(_) => 3,
        };
        let ladder = env::var("EVAL_LADDER").unwrap_or_else(|_| LADDER.to_owned());
        let ladder: Vec<Rung> = ladder
            .split(',')
            .map(|rung| Rung::parse(rung, "EVAL_LADDER"))
            .collect::<Result<_, _>>()?;
        let build_rung = Rung::parse(
            &env::var("EVAL_BUILD_RUNG").unwrap_or_else(|_| BUILD_RUNG.to_owned()),
            "EVAL_BUILD_RUNG",
        )?;
        let backend = Backend::of(&emery);
        let knobs = backend
            .knobs()
            .iter()
            .filter_map(|knob| Some(((*knob).to_owned(), env::var(knob).ok()?)))
            .collect();

        Ok(Self {
            root: root.to_path_buf(),
            emery,
            store,
            wasm,
            target,
            build,
            runs,
            ladder,
            build_rung,
            backend,
            model: env::var(backend.model_var())
                .unwrap_or_else(|_| backend.default_model().to_owned()),
            rust_log: env::var("RUST_LOG").ok(),
            knobs,
        })
    }

    // The component an adapter was built to: every selected case's is read
    // at start.
    fn component(&self, adapter: &str) -> io::Result<&Path> {
        self.wasm.get(adapter).map(PathBuf::as_path).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, format!("no component for adapter `{adapter}`"))
        })
    }

    // Stages an adapter's component in the store as the `eval:` package
    // every case names it by, replacing the last run's, and answers the
    // reference: the store serves the file before any registry is asked.
    fn stage_component(&self, adapter: &str) -> io::Result<String> {
        self.stage_file(adapter, self.component(adapter)?)
    }

    // Stages the component at `path` under `adapter`'s `eval:` reference, as
    // `stage_component` does: a journey's arm in place of the adapter's own.
    fn stage_file(&self, adapter: &str, path: &Path) -> io::Result<String> {
        fs::create_dir_all(&self.store)?;
        fs::copy(
            path,
            self.store.join(format!("eval_{adapter}@{}.wasm", env!("CARGO_PKG_VERSION"))),
        )?;
        Ok(Self::reference(adapter))
    }

    // The `eval:` reference every case names `adapter` by.
    fn reference(adapter: &str) -> String {
        format!("eval:{adapter}@{}", env!("CARGO_PKG_VERSION"))
    }

    // The reference a run's `[target]` names: the target's component staged
    // where the run builds, else its name alone, since `change` loads no
    // target adapter.
    fn target_reference(&self) -> io::Result<String> {
        if self.build {
            self.stage_component(self.target.name())
        } else {
            Ok(Self::reference(self.target.name()))
        }
    }

    fn rust_log(&self, case: &Case) -> String {
        self.rust_log.clone().unwrap_or_else(|| rust_log(case.expected.adapters()))
    }
}

// The run's log filter unless the caller sets one: the engine at debug,
// every adapter the case runs under at trace beside the SDK's, and, for
// either backend, its completion and tool-call lines and the tool-call
// arguments whole, which it logs under a target of their own. The crate is
// `emery-<kind>`, so the tracing target is `emery_<kind>`.
fn rust_log<'a>(adapters: impl IntoIterator<Item = &'a str>) -> String {
    let mut filter = "emery_engine=debug,emery_sdk=trace".to_owned();
    for adapter in adapters {
        let _ = write!(filter, ",emery_{adapter}=trace");
    }
    filter
        + ",omnia_cursor=info,omnia_cursor::tools=trace,omnia_genai=debug,omnia_genai::tools=trace,\
           omnia_core=off"
}

// One rung of the budget ladder: the backend's cap per completion and its
// inactivity cut-off, in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rung {
    timeout: u64,
    inactivity: u64,
}

impl Rung {
    // `text` read as a rung, `variable` the setting it came from.
    fn parse(text: &str, variable: &str) -> Result<Self, String> {
        let parsed = text.trim().split_once('/').and_then(|(timeout, inactivity)| {
            Some(Self {
                timeout: timeout.parse().ok()?,
                inactivity: inactivity.parse().ok()?,
            })
        });
        parsed.ok_or_else(|| {
            format!("{variable}: `{text}`: a rung is `<timeout>/<inactivity>` in seconds")
        })
    }
}

impl Display for Rung {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.timeout, self.inactivity)
    }
}

// Whether a run may put a turn to the model: `None` strips `CURSOR_API_KEY`
// from the binary's environment, or points genai's `GENAI_ENDPOINT` at a
// port nothing answers on, so the backend refuses the first turn after the
// adapters have read their trees and logged their facts.
#[derive(Clone, Copy)]
enum Turns {
    Live,
    None,
}

// Where a `Turns::None` run under genai sends its first request: the
// discard port of the loopback, so the connection is refused whichever
// provider the model id routes to, a local server that needs no key included.
const NOWHERE: &str = "http://127.0.0.1:9";

#[expect(clippy::disallowed_types, reason = "the eval runs the shipped `emery` binary natively")]
fn emery(
    project: &Path, settings: &Settings, rust_log: &str, rung: Rung, args: &[&str], turns: Turns,
) -> io::Result<std::process::Output> {
    let mut command = std::process::Command::new(&settings.emery);
    command
        .arg("--format")
        .arg("json")
        .args(args)
        .current_dir(project)
        .env("NO_COLOR", "1")
        .env("RUST_LOG", rust_log)
        .env(settings.backend.timeout_var(), rung.timeout.to_string())
        .env(settings.backend.inactivity_var(), rung.inactivity.to_string());
    if matches!(turns, Turns::None) {
        match settings.backend {
            Backend::Cursor => command.env_remove("CURSOR_API_KEY"),
            Backend::GenAi => command.env("GENAI_ENDPOINT", NOWHERE),
        };
    }
    command.output()
}

fn main() -> ExitCode {
    match eval() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("eval: {error}");
            ExitCode::FAILURE
        }
    }
}

#[expect(clippy::disallowed_methods, reason = "the eval is a native operator tool, not a guest")]
fn eval() -> Result<(), Box<dyn std::error::Error>> {
    // the crate sits one level beneath the repository root, which every
    // fixture, binary, and scorecard path is relative to
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("CARGO_MANIFEST_DIR: no parent directory")?;
    let args = Args::parse(env::args().skip(1))?;
    let cases = cases(root, &args.filter)?;
    if cases.is_empty() {
        return Err(format!("no case under `{CASES}` matches").into());
    }
    let eval_dir = root.join(RESULTS);

    // the oracle alone needs no binary, no component, and no model
    if let Some(card) = &args.oracle {
        for case in &cases {
            let Some(reference) = Reference::locate(root, case.expected.reference.as_deref())
            else {
                eprintln!("eval: case `{}` names no reference; nothing driven", case.name);
                continue;
            };
            let project = eval_dir.join(card).join(&case.name);
            let (file, text) = self::oracle(root, &project, &reference)?;
            print!("{text}");
            eprintln!("eval: `{}` oracle at {}", case.name, file.display());
        }
        return Ok(());
    }

    let (journeys, cases) = args.journeys(cases)?;
    if journeys.is_empty() && cases.is_empty() {
        return Err(format!("no case under `{CASES}` runs under these flags").into());
    }
    let adapters: BTreeSet<&str> =
        journeys.iter().chain(&cases).flat_map(|case| case.expected.adapters()).collect();
    let settings = Settings::from_env(root, &adapters, args.target, args.build)?;
    if args.facts_only {
        for case in &cases {
            let project = stage(&eval_dir.join("facts"), case, &settings)?;
            let text = facts(&project, &settings, case)?;
            fs::write(project.join("facts.md"), &text)?;
            println!("# {} — survey facts\n\n{text}\n", case.name);
            eprintln!("eval: `{}` facts at {}", case.name, project.join("facts.md").display());
        }
        return Ok(());
    }

    evaluate(&settings, &journeys, &cases)
}

// Runs and grades every journey and case under one card named for the clock,
// and writes its scorecard, each beneath the results root.
fn evaluate(
    settings: &Settings, journeys: &[Case], cases: &[Case],
) -> Result<(), Box<dyn std::error::Error>> {
    let eval_dir = settings.root.join(RESULTS);
    let started = now();
    let card_name = started.replace(':', "-");
    let mut journeys_text = String::new();
    for case in journeys {
        journeys_text.push_str(&journey::journey(&eval_dir.join(&card_name), settings, case)?);
    }

    // a planned case under an `omnia` build is mined once and delivered by
    // milestone, its mining graded as a case's run is
    let (planned, cases): (Vec<&Case>, Vec<&Case>) =
        cases.iter().partition(|case| milestones::planned(settings, case));
    let mut reports = Vec::with_capacity(planned.len() + cases.len());
    for case in planned {
        let delivery = milestones::deliver(&eval_dir.join(&card_name), settings, case)?;
        journeys_text.push_str(&delivery.text);
        reports.push(Report {
            case,
            runs: vec![vec![Attempt {
                grade: grade(&case.expected, &delivery.mined),
                run: delivery.mined,
            }]],
        });
    }

    // run and grade every case, each run climbing the ladder while the cap
    // is what fails it
    for case in cases {
        eprintln!("eval: case `{}`", case.name);
        let project = stage(&eval_dir.join(&card_name), case, settings)?;
        let mut runs = Vec::with_capacity(settings.runs);

        for n in 1..=settings.runs {
            let mut attempts = Vec::new();

            for (index, rung) in settings.ladder.iter().enumerate() {
                eprintln!("eval: `{}` run {n} at {rung}", case.name);
                let tag = tag(n, index, *rung);
                let mut run = attempt(&project, settings, case, n, *rung, &tag)?;

                // the proposal is built once its review showed it, as the
                // ladder reads it: a starved run climbs a rung instead, and a
                // failed one opened none
                if settings.build
                    && run.passed()
                    && let Some(approved) = &run.approved
                {
                    eprintln!("eval: `{}` run {n} building at {}", case.name, settings.build_rung);
                    run.build =
                        Some(build(&project, settings, case, &tag, approved, run.spec.as_ref())?);
                }
                eprintln!("eval: `{}` run {n} at {rung} {}", case.name, run.summary());
                let climb = run.starved() && index + 1 < settings.ladder.len();
                attempts.push(Attempt {
                    grade: grade(&case.expected, &run),
                    run,
                });

                if !climb {
                    break;
                }
            }

            runs.push(attempts);
        }

        reports.push(Report { case, runs });
    }

    write_scorecard(&eval_dir, settings, &reports, &journeys_text, &started, &card_name)
}

// What the command line asks for: the cases or adapters named, and the
// mode (`--facts`, `--build`, `--oracle <card>`) with the target each run
// proposes for.
struct Args {
    filter: BTreeSet<String>,
    facts_only: bool,
    build: bool,
    // the card whose `omnia` build the reference's fixtures are driven through
    oracle: Option<String>,
    // the target every run proposes for and a build runs through
    target: Target,
}

impl Args {
    fn parse(
        argv: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut argv = argv.into_iter().map(Into::into);
        let mut filter: BTreeSet<String> = BTreeSet::new();
        let mut oracle: Option<String> = None;
        let mut target: Option<Target> = None;
        while let Some(arg) = argv.next() {
            if arg == "--oracle" {
                oracle = Some(argv.next().ok_or("`--oracle` names a card")?);
            } else if arg == "--target" {
                let name = argv.next().ok_or("`--target` names a target adapter")?;
                target = Some(Target::parse(&name)?);
            } else {
                filter.insert(arg);
            }
        }
        let facts_only = filter.remove("--facts");
        let build = filter.remove("--build");
        if facts_only && filter.is_empty() {
            return Err("`--facts` names a case or an adapter".into());
        }
        if facts_only && build {
            return Err("`--facts` spends no turn, so it cannot `--build`".into());
        }
        if oracle.is_some() {
            if filter.is_empty() {
                return Err("`--oracle` names a case or an adapter".into());
            }
            if facts_only || build {
                return Err(
                    "`--oracle` spends no turn and builds nothing, so it cannot `--facts` or \
                     `--build`"
                        .into(),
                );
            }
            if target.is_some_and(|target| target != Target::Omnia) {
                return Err("`--oracle` reads an `omnia` build; `--target` names another".into());
            }
        } else if target.is_some() && !build {
            return Err("`--target` chooses what `--build` builds through".into());
        }
        Ok(Self {
            filter,
            facts_only,
            build,
            oracle,
            target: target.unwrap_or_default(),
        })
    }

    // Splits the journeys from `cases`, the journeys first. A journey runs
    // under `--build` through `node` alone: under other flags, one the
    // command names is refused, and one an adapter's name or no name
    // selected is skipped, as a case lacking its fixture is.
    fn journeys(&self, cases: Vec<Case>) -> Result<(Vec<Case>, Vec<Case>), String> {
        const MODE: &str = "runs under `--build` through `node`";
        let (journeys, cases): (Vec<Case>, Vec<Case>) =
            cases.into_iter().partition(|case| case.expected.journey.is_some());
        if self.build && self.target == Target::Node {
            return Ok((journeys, cases));
        }
        if let Some(named) = journeys.iter().find(|case| self.filter.contains(&case.name)) {
            return Err(format!("case `{}` is a journey, which {MODE}", named.name));
        }
        for case in &journeys {
            eprintln!("eval: `{}` skipped, a journey {MODE}", case.name);
        }
        Ok((Vec::new(), cases))
    }
}

// The UTC wall clock as `YYYY-MM-DDTHH:MM:SSZ`, for the scorecard's name and title.
#[expect(clippy::disallowed_methods, reason = "the eval is a native operator tool, not a guest")]
fn now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or_default(|since| since.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (year, month, day) = civil(days);

    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's algorithm).
fn civil(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);

    (year, month, day)
}

// The name a run's files carry beneath its case: `run-N` at the first rung,
// `run-N@<timeout>-<inactivity>` up the ladder — the rung's `/` as a `-`,
// since the tag is a file name.
fn tag(n: usize, index: usize, rung: Rung) -> String {
    if index == 0 {
        format!("run-{n}")
    } else {
        format!("run-{n}@{}-{}", rung.timeout, rung.inactivity)
    }
}

// One run at one rung, put again once when the backend refused it before
// any claim was accepted: the failure is the host's, not the arm's, and a
// second opening is cheaper than a run short. The dead attempt's files are
// kept as `<tag>.dead.*`.
fn attempt(
    project: &Path, settings: &Settings, case: &Case, n: usize, rung: Rung, tag: &str,
) -> io::Result<Run> {
    let first = run(project, settings, case, n, rung, tag)?;
    if !first.stillborn() {
        return Ok(first);
    }
    eprintln!("eval: `{}` run {n} at {rung} {} — put again", case.name, first.summary());
    for suffix in ["stderr", "stdout", "facts.md"] {
        let from = project.join(format!("{tag}.{suffix}"));
        if from.exists() {
            fs::rename(from, project.join(format!("{tag}.dead.{suffix}")))?;
        }
    }
    let mut again = run(project, settings, case, n, rung, tag)?;
    again.dead = Some(first.summary());

    Ok(again)
}

fn write_scorecard(
    eval_dir: &Path, settings: &Settings, reports: &[Report<'_>], journeys: &str, started: &str,
    card_name: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut card = scorecard(settings, reports, started, card_name);
    if !journeys.is_empty() {
        card.push('\n');
        card.push_str(journeys);
    }
    let out = eval_dir.join(format!("{card_name}.md"));
    fs::create_dir_all(eval_dir)?;
    fs::write(&out, &card)?;
    print!("{card}");
    eprintln!("eval: scorecard at {}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests;
