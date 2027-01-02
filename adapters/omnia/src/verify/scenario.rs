//! Finds each scenario's test by the markers the scaffold lays, runs each
//! test file holding one, and reads what its run shows of the scenario.

use std::collections::BTreeMap;
use std::path::Path;

use emery_sdk::spec::Specification;
use emery_sdk::target::VerifyContext;
use emery_sdk::{Error, Standing, standing};

use super::{Ran, STEP, Steps};
use crate::layout::{self, START_TESTS, StemCrate, Toml};
use crate::scaffold::unrouted_start;
use crate::syntax;
use crate::tree::{fns_named, test_of};

// Where a scenario's test is looked for, as its checks name the read.
const READ: &str = "read the scenario tests";

// What code can say of one obligation from the tests' runs.
pub enum Shown {
    Passed { command: String, output: String },
    Failed { command: String, output: String },
    // Code cannot say: a model reads it.
    Open,
}

impl Shown {
    // What a requirement's scenarios together show: failed where any is,
    // passed where all are, else open.
    pub fn all(scenarios: impl Iterator<Item = Self>) -> Self {
        let mut passed = Vec::new();
        let mut open = false;
        for shown in scenarios {
            match shown {
                Self::Failed { .. } => return shown,
                Self::Passed { command, output } => passed.push((command, output)),
                Self::Open => open = true,
            }
        }
        if open || passed.is_empty() {
            return Self::Open;
        }
        let mut commands: Vec<String> = passed.iter().map(|(command, _)| command.clone()).collect();
        commands.dedup();
        Self::Passed {
            command: commands.join("; "),
            output: passed.into_iter().map(|(_, output)| output).collect::<Vec<_>>().join("\n"),
        }
    }
}

// Each test file's own run, by its root-relative path.
pub type Runs = BTreeMap<String, Ran>;

// Every test a scenario marker names in a stem's `tests/*.rs`.
pub struct Tests {
    found: Vec<Test>,
}

struct Test {
    requirement: String,
    scenario: String,
    // Root-relative, `crates/<dir>/tests/<target>.rs` or `tests/start.rs`.
    path: String,
    // The stem crate's directory, empty for the root package.
    dir: String,
    package: String,
    target: String,
    name: String,
    attributed: bool,
    ignored: bool,
    // How many functions in the file share the test's name, so its run
    // cannot be told apart when more than one does.
    namesakes: usize,
}

impl Tests {
    // Every marked test in a stem crate's `tests/*.rs`, and in the root
    // package's `tests/start.rs` those of a `start` requirement no
    // contracted route relays under a stem alone.
    pub fn read(root: &Path, specification: &Specification) -> Result<Self, Error> {
        let mut found = Vec::new();
        for dir in layout::crates(root)? {
            if dir == "common" {
                continue;
            }
            let crate_dir = root.join("crates").join(&dir);
            let manifest = crate_dir.join("Cargo.toml");
            let package = if manifest.is_file() {
                let text = layout::read(&manifest)?;
                Toml::read(&text).package().map(str::to_owned)
            } else {
                None
            }
            .unwrap_or_else(|| StemCrate::from_dir(&dir).package);
            let tests = crate_dir.join("tests");
            for file in layout::sources(&tests)? {
                if file.parent() != Some(tests.as_path()) {
                    continue;
                }
                let Some(target) = file.file_stem().and_then(|stem| stem.to_str()) else {
                    continue;
                };
                let text = layout::read(&file)?;
                let file = TestFile {
                    path: layout::relative(root, &file),
                    dir: &dir,
                    package: &package,
                    target,
                };
                found.extend(file.marked(&text, |_| true));
            }
        }
        if matches!(standing(root, START_TESTS), Ok(Standing::File)) {
            let manifest = layout::read(&root.join("Cargo.toml"))?;
            let package = Toml::read(&manifest)
                .package()
                .map_or_else(layout::root_package, |name| Ok(name.to_owned()))?;
            let text = layout::read(&root.join(START_TESTS))?;
            let file = TestFile {
                path: START_TESTS.to_owned(),
                dir: "",
                package: &package,
                target: "start",
            };
            let unrouted = unrouted_start(specification);
            found.extend(file.marked(&text, |id| unrouted.contains(id)));
        }
        Ok(Self { found })
    }

    // Runs each test file holding a scenario's test once, alone, so its
    // names are its own: `cargo test -p <package> --test <target>`.
    pub async fn run(&self, ctx: &VerifyContext, root: &Path) -> Runs {
        let mut runs = Runs::new();
        for test in &self.found {
            if runs.contains_key(&test.path) {
                continue;
            }
            let ran =
                Ran::of(ctx, &["cargo", "test", "-p", &test.package, "--test", &test.target], STEP)
                    .await;
            ran.keep(root, &format!("test-{}-{}", test.package, test.target));
            runs.insert(test.path.clone(), ran);
        }
        runs
    }

    // What the runs show of `requirement`'s scenario `scenario`.
    pub fn shown(&self, requirement: &str, scenario: &str, runs: &Runs, steps: &Steps) -> Shown {
        let named: Vec<&Test> = self
            .found
            .iter()
            .filter(|test| test.requirement == requirement && test.scenario == scenario)
            .collect();
        match named.as_slice() {
            [] => Shown::Failed {
                command: READ.to_owned(),
                output: format!(
                    "no test under `crates/*/tests/`, nor in `{START_TESTS}` for a `start` \
                     requirement no route is contracted for, is marked {requirement} {scenario}"
                ),
            },
            [test] => test.shown(runs, steps),
            // several tests name it: any failing fails it, and where all pass
            // a model reads which shows the scenario
            several => match Shown::all(several.iter().map(|test| test.shown(runs, steps))) {
                Shown::Passed { .. } => Shown::Open,
                shown => shown,
            },
        }
    }
}

// One test file a scenario's test may stand in: where it is and the
// package and target its run names.
struct TestFile<'a> {
    path: String,
    dir: &'a str,
    package: &'a str,
    target: &'a str,
}

impl TestFile<'_> {
    // Each test a marker names whose requirement `admits`, as `text` holds
    // it; a file `syn` refuses holds none.
    fn marked(&self, text: &str, admits: impl Fn(&str) -> bool) -> Vec<Test> {
        let Ok(parsed) = syntax::parse(text) else { return Vec::new() };
        syntax::scenario_markers(text)
            .into_iter()
            .filter(|(requirement, _, _)| admits(requirement))
            .filter_map(|(requirement, scenario, name)| {
                let read = test_of(&parsed, &name)?;
                Some(Test {
                    requirement,
                    scenario,
                    path: self.path.clone(),
                    dir: self.dir.to_owned(),
                    package: self.package.to_owned(),
                    target: self.target.to_owned(),
                    namesakes: fns_named(&parsed, &name),
                    name,
                    attributed: read.attributed,
                    ignored: read.ignored,
                })
            })
            .collect()
    }
}

impl Test {
    fn shown(&self, runs: &Runs, steps: &Steps) -> Shown {
        let place = format!("`{}` in `{}`", self.name, self.path);
        if !self.attributed {
            return Shown::Failed {
                command: READ.to_owned(),
                output: format!("{place} carries no test attribute, so it never runs"),
            };
        }
        if self.ignored {
            return Shown::Failed {
                command: READ.to_owned(),
                output: format!("{place} is ignored, so it never runs"),
            };
        }
        if self.namesakes > 1 {
            return Shown::Failed {
                command: READ.to_owned(),
                output: format!(
                    "{} functions in `{}` are named `{}`, so the scenario's run cannot be told \
                     apart; give its test a name of its own",
                    self.namesakes, self.path, self.name
                ),
            };
        }
        let Some(ran) = runs.get(&self.path) else {
            return Shown::Failed {
                command: READ.to_owned(),
                output: format!("{place} was not run"),
            };
        };
        let command = ran.command.clone();
        if ran.truncated() {
            return Shown::Failed {
                command,
                output: format!(
                    "the run's output was cut, so whether {place} alone ran and passed is unknown"
                ),
            };
        }
        let reported = outcomes(ran.stdout(), &self.name);
        if reported.len() > 1 {
            return Shown::Failed {
                command,
                output: format!(
                    "the run reports {} tests named `{}`, so the scenario's cannot be told apart:\n{}",
                    reported.len(),
                    self.name,
                    reported.iter().map(|(_, line)| *line).collect::<Vec<_>>().join("\n")
                ),
            };
        }
        match reported.first().copied() {
            Some(("ok", line)) => steps.blocking(&self.dir).map_or_else(
                || Shown::Passed {
                    command,
                    output: line.to_owned(),
                },
                |blocking| Shown::Failed {
                    output: format!(
                        "{line}\nbut `{}` failed: {}",
                        blocking.command, blocking.output
                    ),
                    command: blocking.command,
                },
            ),
            Some((_, line)) => Shown::Failed {
                command,
                output: format!("{line}\n{}", ran.output()),
            },
            None => Shown::Failed {
                command,
                output: format!("{place} did not run: {}", ran.output()),
            },
        }
    }
}

// Each line the run reports a test named `name` on, top-level or nested, with
// its result: `ok`, `FAILED`, or `ignored`.
fn outcomes<'a>(stdout: &'a str, name: &str) -> Vec<(&'a str, &'a str)> {
    stdout
        .lines()
        .map(str::trim)
        .filter_map(|line| {
            let (test, result) = line.strip_prefix("test ")?.split_once(" ... ")?;
            (leaf(test) == name).then(|| (result.trim(), line))
        })
        .collect()
}

// The last segment of a reported test path, `a::read` → `read`.
fn leaf(test: &str) -> &str {
    test.rsplit("::").next().unwrap_or(test)
}
