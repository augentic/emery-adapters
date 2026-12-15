//! Runs two amendments of a seeded target through publication, repair and retry.
//!
//! Each amendment is specified once. Builds of the first use independent
//! copies of its proposal. A broken rename, retry and rerun share one copy
//! of the second proposal per repetition.

mod arms;
mod attempts;
mod card;
mod grade;
mod oracle;
mod probe;
mod repository;
#[cfg(test)]
mod tests;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;
use std::{fs, io};

use serde::Deserialize;
use serde_json::Value;

use self::attempts::Attempts;
use self::oracle::Oracle;
use self::repository::{CandidateReading, Repository};
use crate::build::{Build, Candidate, failure};
use crate::case::{Arm, CONTROL, Case, Change, Journey, PROPOSAL, SECOND, Second};
use crate::run::tail;
use crate::stage::{copy_tree, git, sources, toml_escaped};
use crate::{Settings, Turns, emery};

const TARGET: &str = "node";
const CHANGES: &str = ".scratch/changes";

enum Expect {
    Published,
    Refused { arm: String, names: Vec<String> },
    RepairFailed { arm: String, names: Vec<String> },
    AlreadyPublished { result: String },
}

struct Outcome {
    label: String,
    project: PathBuf,
    expect: Expect,
    digest: String,
    observation: Observation,
    misses: Vec<String>,
}

struct Observation {
    build: Build,
    attempts: Attempts,
    before: io::Result<Repository>,
    after: io::Result<Repository>,
    candidates: Vec<CandidateReading>,
}

#[derive(Deserialize)]
struct Staged {
    proposal: String,
    base: String,
    changes: Vec<Change>,
}

struct Proposal {
    project: PathBuf,
    base: String,
    staged: Result<Staged, String>,
    amendment: Option<String>,
}

#[derive(Default)]
struct Phase {
    outcomes: Vec<Outcome>,
    skipped: Vec<String>,
}

struct Walk<'a> {
    settings: &'a Settings,
    journey: &'a Journey,
    rust_log: String,
    dir: PathBuf,
}

struct Step<'a> {
    project: PathBuf,
    log: &'static str,
    label: String,
    component: &'a Path,
    expect: Expect,
}

// The proposal's base advances between phases. The checkout must stay at
// the original seed for both.
struct Round<'a> {
    walk: &'a Walk<'a>,
    seed: &'a str,
    staged: &'a Staged,
    oracle: Oracle<'a>,
}

pub fn journey(dir: &Path, settings: &Settings, case: &Case) -> io::Result<String> {
    let journey = case.expected.journey.as_ref().ok_or_else(|| io::Error::other("no journey"))?;
    let selected = std::env::var("EVAL_ARMS").ok();
    let mut arms: Vec<&Arm> = journey
        .arms
        .iter()
        .filter(|arm| {
            selected.as_deref().is_none_or(|names| names.split(',').any(|name| name == arm.name))
        })
        .collect();
    let first_count = arms.len();
    arms.extend(journey.second.as_ref().map(|second| &second.arm));
    let built = arms::build(settings, &arms)?;
    let walk = Walk {
        settings,
        journey,
        rust_log: settings.rust_log(case),
        dir: dir.join(&case.name),
    };
    let first = arms[..first_count].iter().copied().zip(&built).collect::<Vec<_>>();
    walk.run(case, &first, journey.second.as_ref().zip(built.get(first_count)))
}

impl Walk<'_> {
    fn run(
        &self, case: &Case, arms: &[(&Arm, &PathBuf)], second: Option<(&Second, &PathBuf)>,
    ) -> io::Result<String> {
        let shipped = self.settings.component(TARGET)?;
        let first = self.propose(case)?;
        let mut report = card::Card::new(case, self.journey, self.settings.runs, &first.base);
        let phase = if let Ok(staged) = &first.staged {
            let round = Round {
                walk: self,
                seed: &first.base,
                staged,
                oracle: Oracle {
                    amendment: &self.journey.first,
                    previous: None,
                },
            };
            round.first(&first.project, shipped, arms)?
        } else {
            Phase::default()
        };
        report.phase("first", &first, &self.journey.first, &phase);
        if let Some((rename, arm)) = second {
            let from = phase.outcomes.iter().find_map(|run| {
                if !matches!(run.expect, Expect::Published) {
                    return None;
                }
                Some((run, run.observation.publication()?))
            });
            if let Some((from, result)) = from {
                let project = self.copy(&from.project, SECOND)?;
                let intent = format!("{}={}", rename.source, rename.intent);
                let next = self.specify(project, &["specify", "-d", &intent], result.to_owned())?;
                let builds = if let Ok(staged) = &next.staged {
                    let round = Round {
                        walk: self,
                        seed: &first.base,
                        staged,
                        oracle: Oracle {
                            amendment: &rename.amendment,
                            previous: Some(&self.journey.first.field),
                        },
                    };
                    round.second(&next.project, shipped, &rename.arm, arm)?
                } else {
                    Phase::default()
                };
                report.from(&from.label);
                report.phase("second", &next, &rename.amendment, &builds);
            } else {
                report.no_control();
            }
        }
        Ok(report.finish())
    }

    fn copy(&self, from: &Path, name: &str) -> io::Result<PathBuf> {
        let project = self.dir.join(name);
        copy_whole(from, &project)?;
        Ok(project)
    }

    fn propose(&self, case: &Case) -> io::Result<Proposal> {
        let (settings, journey) = (self.settings, self.journey);
        let project = self.dir.join(PROPOSAL);
        if project.exists() {
            fs::remove_dir_all(&project)?;
        }
        copy_tree(&settings.root.join(&journey.target), &project)?;

        // commit the target and the rename's configured source, not the change file
        let mut config = String::new();
        if let Some(second) = &journey.second {
            let reference = settings.stage_component(&second.source)?;
            let _ = writeln!(
                config,
                "[[source]]\nname = \"{}\"\nadapter = \"{reference}\"\n",
                toml_escaped(&second.source)
            );
        }
        let _ = writeln!(
            config,
            "[target]\nname = \"{}\"\nadapter = \"{}\"\nrepository = \".\"",
            toml_escaped(&journey.name),
            Settings::reference(TARGET)
        );
        fs::write(project.join("emery.toml"), config)?;
        let changes = project.join(CHANGES);
        fs::create_dir_all(&changes)?;
        fs::write(changes.join("first.toml"), sources(case, settings, &changes)?)?;
        git(&project, &["init", "--quiet", "--initial-branch=main"])?;
        git(&project, &["config", "core.logAllRefUpdates", "true"])?;
        git(&project, &["add", "-A"])?;
        git(&project, &["commit", "--quiet", "-m", "Order export before the amendment"])?;
        let seed = git(&project, &["rev-parse", "HEAD"])?;
        self.specify(project, &["specify", "--config", &format!("{CHANGES}/first.toml")], seed)
    }

    fn specify(&self, project: PathBuf, args: &[&str], base: String) -> io::Result<Proposal> {
        let (settings, rust_log) = (self.settings, &self.rust_log);
        let rung = settings.ladder[0];
        let output = emery(&project, settings, rust_log, rung, args, Turns::Live)?;
        keep(&project, "specify", &output)?;
        let mut staged = Staged::read(&output, &base);
        let mut amendment = None;
        if staged.is_ok() {
            let shown =
                emery(&project, settings, rust_log, rung, &["show", "amendment"], Turns::None)?;
            keep(&project, "amendment", &shown)?;
            match serde_json::from_slice::<Value>(&shown.stdout) {
                Ok(value) if shown.status.success() => {
                    amendment = Some(serde_json::to_string_pretty(&value)?);
                }
                _ => {
                    staged = Err(format!(
                        "cannot read the staged amendment: {}",
                        tail(&String::from_utf8_lossy(&shown.stderr))
                    ));
                }
            }
        }
        Ok(Proposal {
            project,
            base,
            staged,
            amendment,
        })
    }
}

impl Staged {
    fn read(output: &std::process::Output, base: &str) -> Result<Self, String> {
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(failure(&stderr).map_or_else(
                || format!("specify failed: {}", tail(&stderr).trim()),
                |failure| format!("`{}`: {}", failure.code, failure.message),
            ));
        }
        Self::decode(&output.stdout, base)
    }

    fn decode(stdout: &[u8], base: &str) -> Result<Self, String> {
        let staged: Self = serde_json::from_slice(stdout)
            .map_err(|error| format!("specify staged no readable proposal: {error}"))?;
        if staged.proposal.trim().is_empty() || staged.changes.is_empty() {
            return Err("specify staged no proposal".into());
        }
        if staged.base != base {
            return Err(format!("specify used base `{}`, not `{base}`", staged.base));
        }
        Ok(staged)
    }
}

impl Round<'_> {
    fn first(
        &self, project: &Path, shipped: &Path, arms: &[(&Arm, &PathBuf)],
    ) -> io::Result<Phase> {
        let mut phase = Phase::default();
        let variants = std::iter::once((None, shipped))
            .chain(arms.iter().map(|(arm, component)| (Some(*arm), component.as_path())));
        for (arm, component) in variants {
            let name = arm.map_or(CONTROL, |arm| &arm.name);
            for n in 1..=self.walk.settings.runs {
                let step = Step {
                    project: self.walk.copy(project, &format!("{name}-{n}"))?,
                    log: "build",
                    label: format!("{name} {n}"),
                    component,
                    expect: arm.map_or(Expect::Published, |arm| Expect::Refused {
                        arm: arm.name.clone(),
                        names: arm.names.clone(),
                    }),
                };
                phase.outcomes.push(self.build(step)?);
            }
        }
        Ok(phase)
    }

    fn second(
        &self, proposal: &Path, shipped: &Path, arm: &Arm, component: &Path,
    ) -> io::Result<Phase> {
        let mut phase = Phase::default();
        for n in 1..=self.walk.settings.runs {
            let project = self.walk.copy(proposal, &format!("{}-{n}", arm.name))?;
            phase.outcomes.push(self.build(Step {
                project: project.clone(),
                log: "build",
                label: format!("{} {n}", arm.name),
                component,
                expect: Expect::RepairFailed {
                    arm: arm.name.clone(),
                    names: arm.names.clone(),
                },
            })?);
            let retry = self.build(Step {
                project: project.clone(),
                log: "retry",
                label: format!("retry {n}"),
                component: shipped,
                expect: Expect::Published,
            })?;
            let published = retry.observation.publication().map(str::to_owned);
            phase.outcomes.push(retry);
            let Some(result) = published else {
                phase
                    .skipped
                    .push(format!("rerun {n}: skipped, since retry {n} published nothing"));
                continue;
            };
            phase.outcomes.push(self.build(Step {
                project,
                log: "rerun",
                label: format!("rerun {n}"),
                component: shipped,
                expect: Expect::AlreadyPublished { result },
            })?);
        }
        Ok(phase)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "the eval is a native operator tool, not a guest"
    )]
    fn build(&self, step: Step<'_>) -> io::Result<Outcome> {
        let settings = self.walk.settings;
        let journey = self.walk.journey;
        eprintln!("eval: `{}` journey `{}`", journey.name, step.label);
        settings.stage_file(TARGET, step.component)?;
        let before = Repository::read(&step.project, &journey.name);
        let turns = match step.expect {
            Expect::AlreadyPublished { .. } => Turns::None,
            _ => Turns::Live,
        };
        let started = Instant::now();
        let output = emery(
            &step.project,
            settings,
            &self.walk.rust_log,
            settings.build_rung,
            &["build"],
            turns,
        )?;
        let wall = started.elapsed();
        keep(&step.project, step.log, &output)?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        let build = Build::read(
            settings.target,
            wall,
            output.status.code(),
            &String::from_utf8_lossy(&output.stdout),
            &stderr,
        );
        let observation = self.observe(&step.project, before, build, &stderr, |commit, index| {
            let log =
                index.map_or_else(|| step.log.to_owned(), |n| format!("{}.attempt-{n}", step.log));
            probe::run(&step.project, &log, settings, journey, commit, &self.oracle)
        });
        let misses = observation.misses(self, &step.expect);
        Ok(Outcome {
            label: step.label,
            project: step.project,
            expect: step.expect,
            digest: arms::sha256(step.component)?,
            observation,
            misses,
        })
    }

    // The final candidate keeps the build's log name. Earlier attempts
    // need distinct exports so the repair cannot overwrite their evidence.
    fn observe(
        &self, project: &Path, before: io::Result<Repository>, build: Build, stderr: &str,
        probe: impl Fn(&str, Option<usize>) -> Result<probe::Report, String>,
    ) -> Observation {
        let after = Repository::read(project, &self.walk.journey.name);
        let attempts = Attempts::read(stderr);
        let mut commits: Vec<_> = attempts.commits.iter().map(|commit| commit.id.clone()).collect();
        if let Some(named) = named_candidate(&build)
            && !commits.contains(&named)
        {
            commits.push(named);
        }
        let candidates = commits
            .iter()
            .enumerate()
            .map(|(index, commit)| {
                let earlier = (index + 1 < commits.len()).then_some(index + 1);
                CandidateReading::read(self, project, commit, || probe(commit, earlier))
            })
            .collect();
        Observation {
            build,
            attempts,
            before,
            after,
            candidates,
        }
    }
}

fn named_candidate(build: &Build) -> Option<String> {
    if let Some(out) = &build.envelope {
        return out["candidate"].as_str().map(str::to_owned);
    }
    Candidate::named(Path::new("."), &build.failure.as_ref()?.message).map(|c| c.commit)
}

// The ordinary fixture copy skips Git, the revision store and ignored files.
#[expect(clippy::disallowed_types, reason = "the eval copies a repository with the host's `cp`")]
fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        fs::remove_dir_all(to)?;
    }
    let copied = std::process::Command::new("cp").arg("-R").arg(from).arg(to).output()?;
    if !copied.status.success() {
        return Err(io::Error::other(format!(
            "copying the proposal to `{}`: {}",
            to.display(),
            String::from_utf8_lossy(&copied.stderr).trim()
        )));
    }
    Ok(())
}

// Keeping logs inside the checkout would leave it unsealed for the build.
fn keep(project: &Path, step: &str, output: &std::process::Output) -> io::Result<()> {
    let beside = |stream: &str| project.with_extension(format!("{step}.{stream}"));
    fs::write(beside("stdout"), &output.stdout)?;
    fs::write(beside("stderr"), &output.stderr)
}
