//! Builds the proposal a run's review approved and reads the build back.

use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, Instant};
use std::{fs, io};

use serde_json::Value;

use crate::card::short;
use crate::case::Case;
use crate::change::Approved;
use crate::fidelity::{Fidelity, Target, build_dir, remove_dir};
use crate::reference::Reference;
use crate::run::{Completion, Tokens, completions, tail};
use crate::stage::{RUN_1, export, git};
use crate::{Settings, Turns, emery};

// One `emery build` of the proposal the run's review approved, at the build
// rung, then the host's own pass over the candidate it committed, where one
// stands. The build's log and envelope are kept as `<tag>.build.stderr` /
// `<tag>.build.stdout`, the pass as `<tag>.fidelity.md`. The working copies'
// build directories go once the build is read back, whether or not that read
// fails.
pub fn build(
    project: &Path, settings: &Settings, case: &Case, tag: &str, approved: &Approved,
    spec: Option<&Value>,
) -> io::Result<Build> {
    let read = built(project, settings, case, tag, approved).and_then(|mut build| {
        build.read_host(project, settings, case, tag, spec)?;
        Ok(build)
    });
    remove_worktree_builds(project);
    read
}

// One `emery build` of the proposal the review approved, at the build rung,
// its log and envelope kept as `<tag>.build.stderr` / `<tag>.build.stdout`,
// read back with no host pass.
#[expect(clippy::disallowed_methods, reason = "the eval is a native operator tool, not a guest")]
pub fn built(
    project: &Path, settings: &Settings, case: &Case, tag: &str, approved: &Approved,
) -> io::Result<Build> {
    let rust_log = settings.rust_log(case);
    let started = Instant::now();
    let command = approved.build();
    let mut args: Vec<&str> = command.iter().map(String::as_str).collect();
    args.extend(["--config", "emery.toml"]);
    let output = emery(project, settings, &rust_log, settings.build_rung, &args, Turns::Live)?;
    let wall = started.elapsed();
    keep(project, tag, &output, wall, settings.target)
}

// What one `emery build` left, its log and envelope kept beside the run.
fn keep(
    project: &Path, tag: &str, output: &Output, wall: Duration, target: Target,
) -> io::Result<Build> {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    fs::write(project.join(format!("{tag}.build.stderr")), stderr.as_bytes())?;
    fs::write(project.join(format!("{tag}.build.stdout")), stdout.as_bytes())?;
    Ok(Build::read(target, wall, output.status.code(), &stdout, &stderr))
}

impl Build {
    // The host's pass over the candidate this build left, kept as
    // `<tag>.fidelity.md`. It is read beside the build, never in its place:
    // a toolchain the host lacks leaves the cells empty and the card whole.
    pub fn read_host(
        &mut self, project: &Path, settings: &Settings, case: &Case, tag: &str,
        spec: Option<&Value>,
    ) -> io::Result<()> {
        let reference = Reference::locate(&settings.root, case.expected.reference.as_deref());
        self.host = match Candidate::left(project, self) {
            Ok(candidate) => {
                eprintln!("eval: `{tag}` host checks over {candidate}");
                let read = Fidelity::read(
                    &settings.root,
                    project,
                    tag,
                    &candidate,
                    self,
                    spec,
                    reference.as_ref(),
                );
                match read {
                    Ok(fidelity) => {
                        fs::write(project.join(&fidelity.file), fidelity.to_string())?;
                        Host::Read(Box::new(fidelity))
                    }
                    Err(error) => {
                        eprintln!("eval: `{tag}` host checks not read: {error}");
                        Host::Unread(error)
                    }
                }
            }
            Err(missing) => Host::Missing(missing),
        };
        Ok(())
    }
}

// Where the engine keeps the working copies of a project's builds.
const WORKTREES: &str = ".emery/vcs/worktrees";

// Removes the `target` directory of each working copy the engine keeps in
// `project`, leaving every other file. The engine confines a build to its
// working copy, so its build directory sits among the results until the run
// has read them. A link, as a working copy or as its `target`, is never
// followed. The directory is a disposable cache, so a failure to remove it is
// logged and never costs the run the build it read.
pub fn remove_worktree_builds(project: &Path) {
    let worktrees = project.join(WORKTREES);
    let entries = match fs::read_dir(&worktrees) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => {
            eprintln!("eval: build directories under {} left: {error}", worktrees.display());
            return;
        }
        Ok(entries) => entries,
    };
    for entry in entries.filter_map(Result::ok) {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let target = entry.path().join("target");
        if fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir())
            && let Err(error) = fs::remove_dir_all(&target)
        {
            eprintln!("eval: build directory {} left: {error}", target.display());
        }
    }
}

// The reference comparison alone over the candidate `run-1` of the case
// staged at `project` left. The commit is exported once to `run-1.oracle/`
// beside the run's files and kept, so an operator may patch the export by
// hand and read the oracle again, and the next invocation reuses its build
// directory under `root`'s `target/` while it stands. The comparison is
// written to `run-1.oracle.md`, the harness's own output to `run-1.oracle.log`.
pub fn oracle(root: &Path, project: &Path, reference: &Reference) -> io::Result<(PathBuf, String)> {
    if !project.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no staged project at `{}`", project.display()),
        ));
    }
    let build = Build::recorded(project, RUN_1, Target::Omnia)?;
    let candidate = Candidate::left(project, &build).map_err(|missing| {
        io::Error::other(format!("`{RUN_1}` left no candidate to read: {missing}"))
    })?;

    // the export kept with its edits, or exported afresh with no build of an earlier one
    let export_dir = project.join(format!("{RUN_1}.oracle"));
    if export_dir.is_dir() {
        eprintln!(
            "eval: `{RUN_1}` oracle over the export kept at {}; remove it to export {candidate} \
             again",
            export_dir.display()
        );
    } else {
        eprintln!("eval: `{RUN_1}` exporting {candidate} to {}", export_dir.display());
        export(&candidate, &export_dir)?;
        remove_dir(&build_dir(root, &export_dir))?;
    }

    let comparison = reference.compare(root, &export_dir)?;
    let text = comparison.to_string();
    fs::write(project.join(format!("{RUN_1}.oracle.log")), comparison.log())?;
    let file = project.join(format!("{RUN_1}.oracle.md"));
    fs::write(&file, &text)?;
    Ok((file, text))
}

// What one `emery build` did, read from its envelope and its log.
pub struct Build {
    pub target: Target,
    pub wall: Duration,
    pub exit: Option<i32>,
    // the `build` envelope on success
    pub envelope: Option<Value>,
    // the failure envelope the binary wrote among its log lines
    pub failure: Option<Failure>,
    pub completions: Vec<Completion>,
    pub tail: String,
    pub host: Host,
}

impl Build {
    pub fn read(
        target: Target, wall: Duration, exit: Option<i32>, stdout: &str, stderr: &str,
    ) -> Self {
        Self {
            target,
            wall,
            exit,
            envelope: serde_json::from_str(stdout).ok(),
            failure: failure(stderr),
            completions: completions(stderr),
            tail: tail(stderr),
            host: Host::Skipped,
        }
    }

    // A build read back from the files `build` kept beside its run: the exit
    // is the envelope's success or the failure's class, and the wall time,
    // unkept, is zero.
    pub fn recorded(project: &Path, tag: &str, target: Target) -> io::Result<Self> {
        let stdout = fs::read_to_string(project.join(format!("{tag}.build.stdout")))?;
        let stderr = fs::read_to_string(project.join(format!("{tag}.build.stderr")))?;
        let mut build = Self::read(target, Duration::ZERO, None, &stdout, &stderr);
        build.exit = match (&build.envelope, &build.failure) {
            (Some(_), _) => Some(0),
            (None, Some(failure)) => Some(match failure.code.as_str() {
                "not_found" => 2,
                "server_error" => 3,
                "bad_gateway" => 4,
                "conflict" => 5,
                _ => 1,
            }),
            (None, None) => None,
        };
        Ok(build)
    }

    pub fn summary(&self) -> String {
        match self.exit {
            Some(0) => {
                let (covered, all) = self.covered();
                format!(
                    "ok in {}s, covered {covered}/{all}, {} checks",
                    self.wall.as_secs(),
                    self.checks().len()
                )
            }
            Some(code) => {
                let failed =
                    self.failure.as_ref().map_or_default(|failure| format!(" `{}`", failure.code));
                format!("exit {code}{failed} after {}s", self.wall.as_secs())
            }
            None => format!("killed after {}s", self.wall.as_secs()),
        }
    }

    pub fn landed(&self) -> bool {
        self.exit == Some(0)
    }

    // The commit this build verified and published, its envelope's `result`.
    // An `already-published` build built nothing, so it names none.
    pub fn published(&self) -> Option<&str> {
        let out = self.envelope.as_ref()?;
        (out["outcome"] == "published").then(|| out["result"].as_str()).flatten()
    }

    pub fn code(&self) -> Option<&str> {
        self.failure.as_ref().map(|failure| failure.code.as_str())
    }

    // The record ids the build reported satisfied.
    pub fn covered_ids(&self) -> Vec<String> {
        self.envelope.as_ref().map_or_default(|out| strings(&out["covered"]))
    }

    // The assignment's record ids the build did not report satisfied.
    pub fn uncovered(&self) -> Vec<String> {
        self.envelope.as_ref().map_or_default(|out| strings(&out["uncovered"]))
    }

    // The records covered over the records assigned, as the envelope reports
    // them; nothing of either for a build that failed.
    pub fn covered(&self) -> (usize, usize) {
        let covered = self.covered_ids().len();
        (covered, covered + self.uncovered().len())
    }

    // The paths the build changed, as the envelope reads them from the tree.
    pub fn written(&self) -> Vec<String> {
        self.envelope.as_ref().map_or_default(|out| strings(&out["written"]))
    }

    // Every check the verification reported, as the envelope carries them.
    pub fn checks(&self) -> Vec<Value> {
        self.envelope.as_ref().and_then(|out| out["checks"].as_array()).cloned().unwrap_or_default()
    }

    // The checks a `verify-failed` run quotes, one per `- ` line.
    pub fn verify_failures(&self) -> Vec<&str> {
        match &self.failure {
            Some(failure) if failure.code == "verify-failed" => {
                failure.message.lines().filter_map(|line| line.strip_prefix("- ")).collect()
            }
            _ => Vec::new(),
        }
    }

    // The completions of one turn, by its label: `build` or `verify`.
    pub fn turns(&self, label: &str) -> impl Iterator<Item = &Completion> {
        self.completions.iter().filter(move |completion| completion.label == label)
    }

    // The time the turns labelled `label` took, every round of each.
    pub fn spent(&self, label: &str) -> Duration {
        self.turns(label).map(|completion| completion.duration).sum()
    }

    pub fn tokens(&self) -> Tokens {
        self.completions
            .iter()
            .map(|completion| completion.tokens)
            .fold(Tokens::default(), Tokens::add)
    }
}

// What the host's own pass over the candidate a build committed came to.
pub enum Host {
    // No pass was made: the build was read back from its files, or is a
    // journey's, which probes its candidate instead.
    Skipped,
    Read(Box<Fidelity>),
    Missing(Missing),
    // The repository holds the candidate and the pass over it failed.
    Unread(io::Error),
}

impl Host {
    pub const fn fidelity(&self) -> Option<&Fidelity> {
        match self {
            Self::Read(fidelity) => Some(fidelity),
            Self::Skipped | Self::Missing(_) | Self::Unread(_) => None,
        }
    }
}

pub struct Failure {
    pub code: String,
    pub message: String,
    // the failure as data, for the codes that carry it (`verify-failed`
    // holds every check of the last verdict); `null` elsewhere
    pub detail: Value,
}

pub fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map_or_default(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
}

// The failure envelope the binary prints among its log lines: pretty JSON,
// so its braces stand alone at the margin where no log line starts.
pub fn failure(stderr: &str) -> Option<Failure> {
    let lines: Vec<&str> = stderr.lines().collect();
    let open = lines.iter().rposition(|line| *line == "{")?;
    let close = open + lines[open..].iter().position(|line| *line == "}")?;
    let envelope: Value = serde_json::from_str(&lines[open..=close].join("\n")).ok()?;
    Some(Failure {
        code: envelope["error"].as_str()?.to_owned(),
        message: envelope["message"].as_str().unwrap_or("").to_owned(),
        detail: envelope["detail"].clone(),
    })
}

// Why `command` failed, from the failure envelope among its log lines; none
// where it exited successfully.
pub fn refused(output: &Output, command: &str) -> Option<String> {
    if output.status.success() {
        return None;
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Some(failure(&stderr).map_or_else(
        || format!("`{command}` failed: {}", tail(&stderr).trim()),
        |failure| format!("`{}`: {}", failure.code, failure.message),
    ))
}

// The candidate commit a build left to read, and the repository holding it:
// the one its envelope names, where that repository still stands, else the
// one its failure names. A passing build publishes its candidate to the
// target's result branch, a new target's in the repository the engine keeps,
// while one whose verification failed names it beside the repository it
// leaves for inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub repository: PathBuf,
    pub commit: String,
}

impl Candidate {
    pub fn left(project: &Path, build: &Build) -> Result<Self, Missing> {
        let named = build
            .envelope
            .as_ref()
            .and_then(|out| {
                Some(Self {
                    repository: project.join(out["repository"].as_str()?),
                    commit: build.published()?.to_owned(),
                })
            })
            .or_else(|| Self::named(project, &build.failure.as_ref()?.message))
            .ok_or(Missing::Unnamed)?;
        let object = format!("{}^{{commit}}", named.commit);
        match git(&named.repository, &["cat-file", "-e", &object]) {
            Ok(_) => Ok(named),
            Err(error) => Err(Missing::Unheld {
                candidate: named,
                error,
            }),
        }
    }

    // The candidate a failure's description names, as the engine spells it:
    // `candidate `<commit>` in repository `<path>``, which a failed repair
    // follows with `, which repaired candidate `<commit>``.
    pub fn named(project: &Path, message: &str) -> Option<Self> {
        let (head, rest) = message.rsplit_once("` in repository `")?;
        let (_, commit) = head.rsplit_once("candidate `")?;
        let (repository, _) = rest.split_once('`')?;
        Some(Self {
            repository: project.join(repository),
            commit: commit.to_owned(),
        })
    }

    // The failed candidate a failed repair names as the one it repaired.
    pub fn repaired(message: &str) -> Option<&str> {
        let (_, rest) = message.rsplit_once("which repaired candidate `")?;
        rest.split_once('`').map(|(commit, _)| commit)
    }
}

impl Display for Candidate {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "the candidate `{}`", short(&self.commit))
    }
}

// Why a build left no candidate to read.
#[derive(Debug)]
pub enum Missing {
    // Neither the build's envelope nor its failure names one.
    Unnamed,
    // The host's git found no such commit in the repository named; `error`
    // is what it answered.
    Unheld { candidate: Candidate, error: io::Error },
}

impl Display for Missing {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unnamed => write!(f, "the build names no candidate"),
            Self::Unheld { candidate, error } => {
                write!(f, "{candidate} is not in the repository the build names: {error}")
            }
        }
    }
}
