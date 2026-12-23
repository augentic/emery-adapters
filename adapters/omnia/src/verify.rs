//! Verifies a built tree in code: runs its checks, decides each obligation
//! its tests show, and replays each recorded example over the built guest,
//! leaving a model only the readings code cannot make.

mod replay;
mod scenario;

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use emery_sdk::target::{
    self, Command, Decided, Exit, Item, Judgement, Operation, Status, Verdict, VerifyContext,
};
use emery_sdk::{Error, Standing, make_dirs, standing, tracing, write_whole};

use self::scenario::{Shown, Tests};
use crate::layout::{self, Toml};
use crate::tree::Tree;

// How long one step of the loop may run before the host stops it.
const STEP: Duration = Duration::from_mins(30);
// How long the probe for a nightly formatter may run.
const PROBE: Duration = Duration::from_secs(60);
// The most lines of a stream a check carries as its output.
const TAIL_LINES: usize = 20;
// Where each step's transcript is kept for a model's reading, ignored by the
// tree.
const TRANSCRIPTS: &str = "target/emery-verify";
// What leads a lent tree's absolute path, ahead of its own directory.
const WORKTREES: &str = "/.emery/vcs/worktrees/";
// The lines that open a compiler or cargo diagnostic.
const HEADINGS: [&str; 5] = ["error:", "error[", "warning:", "warning[", "note:"];
// The error lines cargo and rustc close a failed build with, which name no
// fault of their own.
const SUMMARIES: [&str; 2] = ["error: could not compile `", "error: aborting due to"];

// The stem directory `path` lies in, from a diagnostic's `<path>:<line>`
// relative to the tree or absolute through its lend, or `None` outside
// `crates/<dir>/`.
fn stem_of(path: &str) -> Option<String> {
    let path = path.split(':').next().unwrap_or(path);
    let path = path
        .split_once(WORKTREES)
        .map_or(path, |(_, rest)| rest.split_once('/').map_or(rest, |(_, relative)| relative));
    path.strip_prefix("crates/")?.split_once('/').map(|(dir, _)| dir.to_owned())
}

pub async fn verify(ctx: &VerifyContext) -> Result<Verdict, Error> {
    let root = Path::new(&ctx.workspace);
    let steps = Steps::run(ctx, root).await?;
    let tests = Tests::read(root)?;
    let runs = tests.run(ctx, root).await;
    let decided = decide(ctx, root, &steps, &tests, &runs)?;
    let decided = replay::replay(ctx, root, steps.guest(), decided).await;
    target::verify(ctx, crate::PROSE, decided, |_| Tree::read(root)?.check_verify()).await
}

// One program of the loop as it ran in the lent tree, or why the host did
// not run it.
pub struct Ran {
    pub command: String,
    pub outcome: Result<Exit, String>,
}

impl Ran {
    // Runs `program` through `env`, so a toolchain proxy such as rustup's
    // `cargo` keeps the name it was invoked by: the sandbox starts a program
    // by its resolved path.
    pub async fn of(ctx: &VerifyContext, words: &[&str], timeout: Duration) -> Self {
        let command = Command::new("env").args(words.iter().copied()).timeout(timeout);
        let outcome = ctx.run(&command).await.map_err(|error| error.to_string());
        let ran = Self {
            command: words.join(" "),
            outcome,
        };
        tracing::info!(command = %ran.command, passed = ran.passed(), "ran a check");
        ran
    }

    pub fn passed(&self) -> bool {
        self.outcome.as_ref().is_ok_and(Exit::success)
    }

    pub fn stdout(&self) -> &str {
        self.outcome.as_ref().map_or("", |exit| exit.stdout.as_str())
    }

    // The stem directories a failed run's errors are located in, or `None`
    // where they do not attribute it to stems alone: the run was refused or
    // cut, it shows no error, an error carries no location, or one is located
    // outside `crates/<dir>/`. An error's location is the first `--> <path>`
    // under its `error` heading, and each rustfmt `Diff in <path>` is an error
    // at its path. A warning's or note's span narrows nothing, and cargo's
    // progress lines and its closing `could not compile` name no fault.
    fn located(&self) -> Option<BTreeSet<String>> {
        let exit = self.outcome.as_ref().ok().filter(|exit| !exit.truncated)?;
        let mut dirs = BTreeSet::new();
        let mut errors = 0_usize;
        // an error heading whose location has not been read yet
        let mut unlocated = false;
        for line in exit.stderr.lines().chain(exit.stdout.lines()).map(str::trim) {
            if HEADINGS.iter().any(|heading| line.starts_with(heading)) {
                if unlocated {
                    return None;
                }
                let summary = SUMMARIES.iter().any(|summary| line.starts_with(summary));
                unlocated = line.starts_with("error") && !summary;
                errors += usize::from(unlocated);
            } else if let Some(path) = line.strip_prefix("--> ") {
                if unlocated {
                    dirs.insert(stem_of(path)?);
                    unlocated = false;
                }
            } else if let Some(path) = line.strip_prefix("Diff in ") {
                errors += 1;
                dirs.insert(stem_of(path)?);
            }
        }
        (!unlocated && errors > 0).then_some(dirs)
    }

    pub fn truncated(&self) -> bool {
        self.outcome.as_ref().is_ok_and(|exit| exit.truncated)
    }

    // What a check of this run quotes: how it ended, then the tail of each
    // stream.
    pub fn output(&self) -> String {
        match &self.outcome {
            Err(refused) => format!("the host did not run it: {refused}"),
            Ok(exit) => {
                let ended = exit.code.map_or_else(
                    || "ended by a signal".to_owned(),
                    |code| format!("exited {code}"),
                );
                let streams: Vec<String> = [&exit.stderr, &exit.stdout]
                    .into_iter()
                    .map(|stream| tail(stream, TAIL_LINES))
                    .filter(|stream| !stream.is_empty())
                    .collect();
                if streams.is_empty() { ended } else { format!("{ended}\n{}", streams.join("\n")) }
            }
        }
    }

    // Keeps the whole transcript under `target/emery-verify/<name>.txt`, so a
    // model reads what ran rather than running it again. A transcript the
    // tree refuses is left out.
    fn keep(&self, root: &Path, name: &str) {
        let path = format!("{TRANSCRIPTS}/{name}.txt");
        let text = match &self.outcome {
            Err(refused) => format!("$ {}\nthe host did not run it: {refused}\n", self.command),
            Ok(exit) => format!(
                "$ {}\nexit: {:?}{}\n--- stderr ---\n{}\n--- stdout ---\n{}\n",
                self.command,
                exit.code,
                if exit.truncated { " (each stream's tail alone)" } else { "" },
                exit.stderr,
                exit.stdout
            ),
        };
        let written = make_dirs(root, TRANSCRIPTS).and_then(|()| {
            let held = standing(root, &path)
                .map_err(|refused| std::io::Error::other(refused.to_string()))?;
            write_whole(root, &path, held, text.as_bytes())
        });
        if let Err(error) = written {
            tracing::warn!(%path, %error, "the transcript was not kept");
        }
    }
}

// The loop's four steps, in order: the lint, the tests, the guest build, and
// the formatter where a nightly toolchain is installed. Each scenario stands
// on its own test's run and on the workspace's whole.
struct Steps {
    lint: Ran,
    test: Ran,
    guest: Ran,
    // Where the guest build left its component, when it did.
    wasm: Option<String>,
    format: Option<Ran>,
}

// A failed step every passing scenario it reaches stands against.
pub struct Blocked {
    pub command: String,
    pub output: String,
}

impl Steps {
    async fn run(ctx: &VerifyContext, root: &Path) -> Result<Self, Error> {
        let lint = Ran::of(
            ctx,
            &["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
            STEP,
        )
        .await;
        lint.keep(root, "lint");
        let test = Ran::of(ctx, &["cargo", "test", "--workspace"], STEP).await;
        test.keep(root, "test");
        let guest = Ran::of(ctx, &["cargo", "build", "--target", "wasm32-wasip3"], STEP).await;
        guest.keep(root, "guest");
        let wasm = guest_wasm(root)?.filter(|_| guest.passed());
        let probe =
            Ran::of(ctx, &["rustup", "run", "nightly", "rustfmt", "--version"], PROBE).await;
        let format = if probe.passed() {
            let format =
                Ran::of(ctx, &["cargo", "+nightly", "fmt", "--all", "--", "--check"], STEP).await;
            format.keep(root, "format");
            Some(format)
        } else {
            None
        };
        Ok(Self {
            lint,
            test,
            guest,
            wasm,
            format,
        })
    }

    // The built component, or why there is none.
    fn guest(&self) -> Result<&str, String> {
        match &self.wasm {
            Some(wasm) => Ok(wasm),
            None if self.guest.passed() => {
                Err("the guest build left no component under `target/wasm32-wasip3/debug/`"
                    .to_owned())
            }
            None => Err(format!("`{}` failed: {}", self.guest.command, self.guest.output())),
        }
    }

    // The failed step a passing test of the crate at `crates/<dir>/` does not
    // stand against: a lint, guest build, or formatter whose diagnostics are
    // located in that crate or not in stems alone, the workspace's test run,
    // or a guest build that left no component. The workspace's run reports its tests'
    // results apart from the target each ran in, so a failure there is never
    // attributed to one scenario's test: it stands against every one.
    fn blocking(&self, dir: &str) -> Option<Blocked> {
        let failed = [Some(&self.lint), Some(&self.guest), self.format.as_ref()]
            .into_iter()
            .flatten()
            .filter(|ran| !ran.passed())
            .find(|ran| ran.located().is_none_or(|dirs| dirs.contains(dir)));
        if let Some(ran) = failed {
            return Some(Blocked {
                command: ran.command.clone(),
                output: ran.output(),
            });
        }
        if !self.test.passed() {
            return Some(Blocked {
                command: self.test.command.clone(),
                output: format!(
                    "the workspace's tests failed, and its output attributes no failure to one \
                     scenario's test:\n{}",
                    self.test.output()
                ),
            });
        }
        match self.guest() {
            Err(missing) if self.guest.passed() => Some(Blocked {
                command: self.guest.command.clone(),
                output: missing,
            }),
            _ => None,
        }
    }
}

// `target/wasm32-wasip3/debug/<package>.wasm` for the root package, where
// the tree holds it.
fn guest_wasm(root: &Path) -> Result<Option<String>, Error> {
    let manifest = layout::read(&root.join("Cargo.toml"))?;
    let Some(package) = Toml::read(&manifest).package() else {
        return Ok(None);
    };
    let path = format!("target/wasm32-wasip3/debug/{}.wasm", package.replace('-', "_"));
    Ok(matches!(standing(root, &path), Ok(Standing::File)).then_some(path))
}

// What the adapter's code decides of each ordinary obligation: a scenario
// its test shows, a requirement all of whose scenarios its tests show, and
// a retired requirement the sources still name. A scenario judged against a
// contract its test passed, a decision, a contract, and whatever the tests
// cannot show are left to a model's reading.
fn decide(
    ctx: &VerifyContext, root: &Path, steps: &Steps, tests: &Tests, runs: &scenario::Runs,
) -> Result<Decided, Error> {
    let assignment = &ctx.assignment;
    let named = layout::named_ids(root)?;
    let mut decided = Decided::new();
    for judged in assignment.judged() {
        if judged.example.is_some() {
            continue;
        }
        let retired = assignment.operations.iter().any(|operation| {
            matches!(operation, Operation::Retire { old: Item::Requirement(old) } if old.id == judged.id)
        });
        let requirement = assignment
            .specification
            .requirements
            .iter()
            .find(|requirement| requirement.id == judged.id);
        let (name, shown) = match (retired, requirement, judged.scenario) {
            (true, _, _) => {
                let shown = if named.contains(judged.id) {
                    Shown::Failed {
                        command: "read crates/*/src".to_owned(),
                        output: format!(
                            "{} is retired and a source under `crates/` still names it",
                            judged.id
                        ),
                    }
                } else {
                    Shown::Open
                };
                (format!("{} is retired", judged.id), shown)
            }
            (false, Some(requirement), Some(scenario)) => {
                let title = requirement
                    .scenarios
                    .iter()
                    .find(|held| held.id == scenario)
                    .map_or("", |held| held.name.as_str());
                let shown = tests.shown(judged.id, scenario, runs, steps);
                let shown = match (shown, judged.contract) {
                    (Shown::Passed { .. }, Some(_)) => Shown::Open,
                    (shown, _) => shown,
                };
                (format!("{} {scenario}: {title}", judged.id), shown)
            }
            (false, Some(requirement), None) if !requirement.scenarios.is_empty() => {
                let shown = Shown::all(
                    requirement
                        .scenarios
                        .iter()
                        .map(|held| tests.shown(judged.id, &held.id, runs, steps)),
                );
                (format!("{} {}", judged.id, requirement.subject), shown)
            }
            _ => continue,
        };
        let (command, status, output) = match shown {
            Shown::Passed { command, output } => (command, Status::Passed, output),
            Shown::Failed { command, output } => (command, Status::Failed, output),
            Shown::Open => continue,
        };
        decided = decided.check(Judgement {
            name,
            obligation: judged.id.to_owned(),
            scenario: judged.scenario.map(str::to_owned),
            contracts: judged.contract.map(str::to_owned).into_iter().collect(),
            command,
            status,
            output,
        });
    }
    Ok(decided)
}

// The last `lines` non-blank lines of `text`.
fn tail(text: &str, lines: usize) -> String {
    let kept: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    kept[kept.len().saturating_sub(lines)..].join("\n")
}
