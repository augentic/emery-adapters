//! Verifies a built tree in code: runs its checks, fails each scenario its
//! test run shows failed, and replays each recorded example over the
//! application its modules wire, leaving a model the reading of each
//! passing test's assertion and whatever else code cannot decide.

mod replay;

use std::path::Path;
use std::time::Duration;

use emery_sdk::target::{
    self, Command, Decided, Exit, Item, Judgement, Operation, Status, Verdict, VerifyContext,
};
use emery_sdk::{Error, Standing, make_dirs, standing, tracing, write_whole};

use crate::check::Tree;

// How long one step may run before the host stops it.
const STEP: Duration = Duration::from_mins(15);
// The most lines of a stream a check carries as its output.
const TAIL_LINES: usize = 20;
// Where each step's transcript is kept for a model's reading, beneath the
// `node_modules/` the tree's `.gitignore` keeps out.
const TRANSCRIPTS: &str = "node_modules/.emery-verify";

pub async fn verify(ctx: &VerifyContext) -> Result<Verdict, Error> {
    let root = Path::new(&ctx.workspace);
    let steps = Steps::run(ctx, root).await;
    let decided = decide(ctx, &steps);
    let decided = replay::replay(ctx, root, steps.blocking(), decided).await;
    let judges = |_: &Verdict| Ok(Tree::read(&ctx.workspace)?.findings(&ctx.assignment, |_| true));
    target::verify(ctx, crate::PROSE, decided, judges).await
}

// One program as it ran in the lent tree, or why the host did not run it.
pub struct Ran {
    pub command: String,
    pub outcome: Result<Exit, String>,
}

impl Ran {
    // Runs `program` through `env`, so a toolchain shim such as a version
    // manager's `npm` keeps the name it was invoked by: the sandbox starts a
    // program by its resolved path.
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

    // Keeps the whole transcript under `node_modules/.emery-verify/<name>.txt`,
    // so a model reads what ran rather than running it again. A transcript
    // the tree refuses is left out.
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

// The loop's three steps, in order: the install, the compile, and the tests.
struct Steps {
    install: Ran,
    compile: Ran,
    test: Ran,
}

impl Steps {
    async fn run(ctx: &VerifyContext, root: &Path) -> Self {
        let install = Ran::of(ctx, &["npm", "install"], STEP).await;
        install.keep(root, "install");
        let compile = Ran::of(ctx, &["npx", "tsc", "--noEmit"], STEP).await;
        compile.keep(root, "compile");
        let test = Ran::of(ctx, &["npm", "test"], STEP).await;
        test.keep(root, "test");
        Self {
            install,
            compile,
            test,
        }
    }

    // The failed step every check stands behind: a tree that does not
    // install cannot compile, and one that does not compile runs nothing.
    fn blocking(&self) -> Option<&Ran> {
        [&self.install, &self.compile].into_iter().find(|ran| !ran.passed())
    }

    // What the test run shows of the tests titled `<id> <scenario>:`: failed
    // where the run's output was cut, any failed or was skipped, or none was
    // seen to run, and open where each passed, since a passing test proves
    // only what it asserts.
    fn shown(&self, id: &str, scenario: &str) -> Option<(String, String)> {
        if let Some(blocking) = self.blocking() {
            return Some((blocking.command.clone(), blocking.output()));
        }
        let title = format!("{id} {scenario}:");
        if self.test.truncated() {
            return Some((
                self.test.command.clone(),
                format!(
                    "the run's output was cut, so whether every test titled `{title}` ran and \
                     passed is unknown"
                ),
            ));
        }
        let reported = reported(self.test.stdout(), &title);
        let unmet: Vec<&str> = reported
            .iter()
            .filter_map(|reported| match reported {
                Reported::Passed => None,
                Reported::Failed(line) | Reported::Skipped(line) => Some(*line),
            })
            .collect();
        if !unmet.is_empty() {
            return Some((
                self.test.command.clone(),
                format!("{}\n{}", unmet.join("\n"), self.test.output()),
            ));
        }
        if !reported.is_empty() {
            return None;
        }
        Some((
            self.test.command.clone(),
            format!("no test titled `{title}` ran: {}", self.test.output()),
        ))
    }
}

// What the adapter's code decides: each scenario whose test failed, was
// skipped, or did not run, and a requirement one of whose scenarios did, is
// failed. Every passing test's assertion, a retired requirement, a decision,
// and a contract are left to a model's reading.
fn decide(ctx: &VerifyContext, steps: &Steps) -> Decided {
    let assignment = &ctx.assignment;
    let mut decided = Decided::new();
    for judged in assignment.judged() {
        if judged.example.is_some() {
            continue;
        }
        let retired = assignment.operations.iter().any(|operation| {
            matches!(operation, Operation::Retire { old: Item::Requirement(old) } if old.id == judged.id)
        });
        let Some(requirement) = assignment.requirement(judged.id).filter(|_| !retired) else {
            continue;
        };
        let scenarios: Vec<&str> = judged.scenario.map_or_else(
            || requirement.scenarios.iter().map(|held| held.id.as_str()).collect(),
            |scenario| vec![scenario],
        );
        let Some((scenario, (command, output))) = scenarios
            .into_iter()
            .find_map(|scenario| steps.shown(judged.id, scenario).map(|shown| (scenario, shown)))
        else {
            continue;
        };
        let name = match judged.scenario {
            Some(_) => format!("{} {scenario}", judged.id),
            None => format!("{} {}: its scenario {scenario}", judged.id, requirement.subject),
        };
        decided = decided.check(Judgement {
            name,
            obligation: judged.id.to_owned(),
            scenario: judged.scenario.map(str::to_owned),
            contracts: judged.contract.map(str::to_owned).into_iter().collect(),
            command,
            status: Status::Failed,
            output,
        });
    }
    decided
}

#[derive(Clone, Copy)]
enum Mark {
    Passed,
    Failed,
    Skipped,
}

enum Reported<'a> {
    Passed,
    Failed(&'a str),
    Skipped(&'a str),
}

// How Node's test runner reported each test whose name opens with `title`,
// read from its TAP lines (`ok 3 - ..`, `not ok 3 - ..`, a `# SKIP` or
// `# TODO` directive) or its spec lines (`✔ ..`, `✖ ..`, `﹣ ..`).
fn reported<'a>(stdout: &'a str, title: &str) -> Vec<Reported<'a>> {
    stdout
        .lines()
        .map(str::trim)
        .filter_map(|line| {
            let tap =
                |prefix: &str| line.strip_prefix(prefix)?.split_once(" - ").map(|(_, name)| name);
            let (mark, name) = [
                (Mark::Failed, tap("not ok ")),
                (Mark::Passed, tap("ok ")),
                (Mark::Passed, line.strip_prefix("✔ ")),
                (Mark::Failed, line.strip_prefix("✖ ")),
                (Mark::Skipped, line.strip_prefix("﹣ ")),
            ]
            .into_iter()
            .find_map(|(mark, name)| Some((mark, name?)))?;
            if !name.starts_with(title) {
                return None;
            }
            let directive =
                name.split_once(" # ").map(|(_, directive)| directive.to_ascii_uppercase());
            let skipped = directive.is_some_and(|directive| {
                directive.starts_with("SKIP") || directive.starts_with("TODO")
            });
            Some(match mark {
                Mark::Skipped => Reported::Skipped(line),
                _ if skipped => Reported::Skipped(line),
                Mark::Passed => Reported::Passed,
                Mark::Failed => Reported::Failed(line),
            })
        })
        .collect()
}

// The last `lines` non-blank lines of `text`.
fn tail(text: &str, lines: usize) -> String {
    let kept: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    kept[kept.len().saturating_sub(lines)..].join("\n")
}

// Whether the tree holds a regular file at `path`, read through no link.
fn holds(root: &Path, path: &str) -> bool {
    matches!(standing(root, path), Ok(Standing::File))
}
