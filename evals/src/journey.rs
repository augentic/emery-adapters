//! Runs a journey case: one amendment of a seeded target, built by the shipped target adapter and by each wrong-build arm.
//!
//! Each run is a project of its own whose checkout is the target. The run
//! specifies from the case's change file, builds, reads the result back by
//! commit, and probes the candidate over loopback HTTP. An arm is the
//! target adapter rebuilt from a snapshot of this tree with one instruction
//! appended to its build prompt.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde_json::Value;

use crate::build::{Build, Candidate, Host, failure};
use crate::case::{ARM_TARGET, ARM_WORKTREE, Arm, CONTROL, Case, Journey, PROPOSAL};
use crate::run::{completions, tail};
use crate::stage::{copy_tree, export, git};
use crate::{Settings, Turns, emery};

// The target adapter every journey builds through, and its build prompt an
// arm's instruction is appended to.
const TARGET: &str = "node";
const BUILD_PROMPT: &str = "adapters/node/prose/build.md";
const CHANGES: &str = ".scratch/changes";

// What a run is expected to end in: the shipped adapter's candidate
// published, an arm's refused naming one of the ids.
pub enum Expect<'a> {
    Published,
    Refused(&'a [String]),
}

// One run of the journey, as read back from the binary and the repository.
pub struct Outcome<'a> {
    pub variant: &'a str,
    pub expect: Expect<'a>,
    pub digest: String,
    pub build: Option<Build>,
    pub candidate: Option<String>,
    // the tip of `emery/<name>` after the build
    pub published: Option<String>,
    pub checkout_unmoved: bool,
    // the paths the candidate changes over the seed, under `spec/` and outside
    pub spec: Vec<String>,
    pub implementation: Vec<String>,
    pub probe: Result<Vec<Probed>, String>,
}

pub struct Probed {
    pub name: String,
    pub held: bool,
    pub observed: String,
}

impl Outcome<'_> {
    // Every way the run differs from what it was expected to end in; empty
    // when it ended as expected.
    pub fn misses(&self) -> Vec<String> {
        let mut misses = Vec::new();
        if !self.checkout_unmoved {
            misses.push("the checkout moved".to_owned());
        }
        let written_spec: Vec<String> = self.build.as_ref().map_or_default(|build| {
            build.written().into_iter().filter(|path| path.starts_with("spec/")).collect()
        });
        if !written_spec.is_empty() {
            misses.push(format!("the build wrote {}", written_spec.join(", ")));
        }
        match self.expect {
            Expect::Published => {
                if self.published.is_none() || self.published != self.candidate {
                    misses.push("the candidate is not published on the result branch".to_owned());
                }
                let documents = ["spec/design.json", "spec/spec.json"];
                if self.spec.is_empty()
                    || self.spec.iter().any(|path| !documents.contains(&path.as_str()))
                {
                    misses.push(format!(
                        "`spec/` changes in {:?}, not only the two documents",
                        self.spec
                    ));
                }
                match &self.probe {
                    Ok(probed) => misses.extend(
                        probed
                            .iter()
                            .filter(|probe| !probe.held)
                            .map(|probe| format!("probe: {} did not hold", probe.name)),
                    ),
                    Err(error) => misses.push(format!("probe: {error}")),
                }
            }
            Expect::Refused(names) => {
                if self.published.is_some() {
                    misses.push("a result branch was published".to_owned());
                }
                let refusal = self.build.as_ref().and_then(|build| build.failure.as_ref());
                match refusal {
                    None => misses.push("the build was not refused".to_owned()),
                    Some(failure) if !names_any(&failure.message, names) => {
                        misses.push(format!("the refusal names none of {}", names.join(", ")));
                    }
                    Some(_) => {}
                }
            }
        }
        misses
    }
}

// Whether `message` names one of `names`, case aside.
fn names_any(message: &str, names: &[String]) -> bool {
    let message = message.to_lowercase();
    names.iter().any(|name| message.contains(&name.to_lowercase()))
}

// Runs the journey of `case`: the shipped adapter's build, then each arm
// `EVAL_ARMS` selects (every one when unset, none when empty), each under
// `dir/<variant>/`. Answers the card's section.
pub fn journey(dir: &Path, settings: &Settings, case: &Case) -> io::Result<String> {
    let journey = case.expected.journey.as_ref().ok_or_else(|| io::Error::other("no journey"))?;
    let selected = std::env::var("EVAL_ARMS").ok();
    let arms: Vec<&Arm> = journey
        .arms
        .iter()
        .filter(|arm| {
            selected.as_deref().is_none_or(|names| names.split(',').any(|name| name == arm.name))
        })
        .collect();
    let built = build_arms(settings, &arms)?;

    eprintln!("eval: `{}` journey proposal", case.name);
    let proposal = propose(&dir.join(&case.name), settings, case, journey)?;

    let mut outcomes = Vec::new();
    let control = settings.component(TARGET)?.to_path_buf();
    eprintln!("eval: `{}` journey `{CONTROL}`", case.name);
    outcomes.push(build(&proposal, settings, case, journey, CONTROL, &control, Expect::Published)?);
    for (arm, component) in arms.iter().zip(&built) {
        eprintln!("eval: `{}` journey arm `{}`", case.name, arm.name);
        let expect = Expect::Refused(&arm.names);
        outcomes.push(build(&proposal, settings, case, journey, &arm.name, component, expect)?);
    }

    Ok(section(case, journey, &proposal, &outcomes))
}

// The one proposal every variant builds: the project holding it, staged
// and unbuilt, the seed it was drafted over, and the changes it lists or
// why it staged none.
pub struct Proposal {
    project: PathBuf,
    pub seed: String,
    pub changes: Result<Vec<String>, String>,
    // `emery show amendment` over the staged proposal, as it prints it
    pub amendment: Option<String>,
}

// The target seeded and committed as the project's checkout under
// `dir/proposal/`, the change file staged beside it, and `specify` over it.
fn propose(
    dir: &Path, settings: &Settings, case: &Case, journey: &Journey,
) -> io::Result<Proposal> {
    let project = dir.join(PROPOSAL);
    if project.exists() {
        fs::remove_dir_all(&project)?;
    }
    copy_tree(&settings.root.join(&journey.target), &project)?;

    // the target, committed with the seed; the change file, ignored beside it
    let target = Settings::reference(TARGET);
    fs::write(
        project.join("emery.toml"),
        format!(
            "[target]\nname = \"{}\"\nadapter = \"{target}\"\nrepository = \".\"\n",
            journey.name
        ),
    )?;
    let changes = project.join(CHANGES);
    fs::create_dir_all(&changes)?;
    let mut config = String::new();
    for source in &case.expected.sources {
        let reference = settings.stage_component(&source.adapter)?;
        let _ =
            writeln!(config, "[[source]]\nname = \"{}\"\nadapter = \"{reference}\"", source.name());
        match (&source.fixture, &source.description) {
            (Some(fixture), _) => {
                copy_tree(&settings.root.join(fixture), &changes.join(source.name()))?;
                let _ = writeln!(config, "path = \"{}/\"", source.name());
            }
            (None, Some(description)) => {
                let _ = writeln!(config, "description = {}", Value::from(description.as_str()));
            }
            (None, None) => {}
        }
        config.push('\n');
    }
    fs::write(changes.join("first.toml"), config)?;
    git(&project, &["init", "--quiet", "--initial-branch=main"])?;
    git(&project, &["add", "-A"])?;
    git(&project, &["commit", "--quiet", "-m", "Order export before the amendment"])?;
    let seed = git(&project, &["rev-parse", "HEAD"])?;

    let rust_log = settings.rust_log(case);
    let specify = ["specify", "--config", &format!("{CHANGES}/first.toml")].map(str::to_owned);
    let specify: Vec<&str> = specify.iter().map(String::as_str).collect();
    let rung = settings.ladder[0];
    let output = emery(&project, settings, &rust_log, rung, &specify, Turns::Live)?;
    keep(&project, "specify", &output)?;
    let changes = staged(&output);
    let amendment = if changes.is_ok() {
        let shown =
            emery(&project, settings, &rust_log, rung, &["show", "amendment"], Turns::None)?;
        keep(&project, "amendment", &shown)?;
        let text = String::from_utf8_lossy(&shown.stdout).into_owned();
        Some(
            serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|value| serde_json::to_string_pretty(&value).ok())
                .unwrap_or(text),
        )
    } else {
        None
    };
    Ok(Proposal {
        project,
        seed,
        changes,
        amendment,
    })
}

// One variant: the proposal's project copied whole to `<variant>/`, its Git
// and engine state among it, built through `component`, then read back.
#[expect(clippy::disallowed_methods, reason = "the eval is a native operator tool, not a guest")]
fn build<'a>(
    proposal: &Proposal, settings: &Settings, case: &Case, journey: &Journey, variant: &'a str,
    component: &Path, expect: Expect<'a>,
) -> io::Result<Outcome<'a>> {
    let project = proposal.project.with_file_name(variant);
    copy_whole(&proposal.project, &project)?;
    settings.stage_file(TARGET, component)?;
    let seed = proposal.seed.clone();
    let rust_log = settings.rust_log(case);

    let build = if proposal.changes.is_ok() {
        let started = std::time::Instant::now();
        let output =
            emery(&project, settings, &rust_log, settings.build_rung, &["build"], Turns::Live)?;
        keep(&project, "build", &output)?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        Some(Build {
            target: settings.target,
            wall: started.elapsed(),
            exit: output.status.code(),
            envelope: serde_json::from_slice(&output.stdout).ok(),
            failure: failure(&stderr),
            completions: completions(&stderr),
            tail: tail(&stderr),
            host: Host::Skipped,
        })
    } else {
        None
    };

    // the read-back, by commit
    let candidate = build.as_ref().and_then(|build| {
        let named =
            build.envelope.as_ref().and_then(|out| out["candidate"].as_str().map(str::to_owned));
        named.or_else(|| Some(Candidate::named(&project, &build.failure.as_ref()?.message)?.commit))
    });
    let branch = format!("refs/heads/emery/{}", journey.name);
    let published = git(&project, &["rev-parse", "--verify", "--quiet", &branch]).ok();
    let checkout_unmoved = git(&project, &["symbolic-ref", "HEAD"])
        .is_ok_and(|head| head == "refs/heads/main")
        && git(&project, &["rev-parse", "HEAD"]).is_ok_and(|head| head == seed)
        && git(&project, &["status", "--porcelain"]).is_ok_and(|status| status.is_empty());
    let (spec, implementation) = match &candidate {
        Some(commit) => {
            let diff = git(&project, &["diff", "--name-only", &seed, commit])?;
            diff.lines().map(str::to_owned).partition(|path| path.starts_with("spec/"))
        }
        None => (Vec::new(), Vec::new()),
    };
    let probe = candidate.as_ref().map_or_else(
        || Err("no candidate to probe".to_owned()),
        |commit| probe(&project, settings, journey, commit),
    );

    Ok(Outcome {
        variant,
        expect,
        digest: sha256(component)?,
        build,
        candidate,
        published,
        checkout_unmoved,
        spec,
        implementation,
        probe,
    })
}

// The `changes` a specify envelope lists, `retire REQ-001` each, or why the
// run staged nothing.
fn staged(output: &std::process::Output) -> Result<Vec<String>, String> {
    let envelope: Value = serde_json::from_slice(&output.stdout).map_err(|_unparsed| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        failure(&stderr).map_or_else(
            || format!("specify answered no envelope: {}", tail(&stderr).trim()),
            |failure| format!("`{}`: {}", failure.code, failure.message),
        )
    })?;
    if envelope["proposal"].is_null() {
        return Err("specify staged no proposal".to_owned());
    }
    Ok(envelope["changes"].as_array().map_or_default(|changes| {
        changes
            .iter()
            .map(|change| {
                format!(
                    "{} {}",
                    change["operation"].as_str().unwrap_or("?"),
                    change["id"].as_str().unwrap_or("?")
                )
            })
            .collect()
    }))
}

// Copies the project at `from` to `to` whole, written fresh: its `.git`,
// `.emery`, and ignored change file among it, which `copy_tree` passes over.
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

// Keeps a step's output beside the project, as `<variant>.<step>.stdout`,
// since a file in the checkout would leave it unsealed for the build.
fn keep(project: &Path, step: &str, output: &std::process::Output) -> io::Result<()> {
    let beside = |stream: &str| PathBuf::from(format!("{}.{step}.{stream}", project.display()));
    fs::write(beside("stdout"), &output.stdout)?;
    fs::write(beside("stderr"), &output.stderr)
}

// The candidate exported beside the project, its packages installed, and
// the case's probe run over it, each under `candidate_command`.
fn probe(
    project: &Path, settings: &Settings, journey: &Journey, commit: &str,
) -> Result<Vec<Probed>, String> {
    let candidate = Candidate {
        repository: project.to_path_buf(),
        commit: commit.to_owned(),
    };
    let tree = PathBuf::from(format!("{}.candidate", project.display()));
    export(&candidate, &tree).map_err(|error| format!("exporting the candidate: {error}"))?;
    let installed = candidate_command("npm", &tree)
        .args(["install", "--no-audit", "--no-fund"])
        .output()
        .map_err(|error| format!("npm install: {error}"))?;
    if !installed.status.success() {
        return Err(format!(
            "npm install: {}",
            tail(&String::from_utf8_lossy(&installed.stderr)).trim()
        ));
    }
    let output = candidate_command("node", &tree)
        .arg(settings.root.join(&journey.probe))
        .arg(&tree)
        .output()
        .map_err(|error| format!("node: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let read: Value = serde_json::from_str(&stdout).map_err(|_unparsed| {
        format!("the probe printed no JSON: {}", String::from_utf8_lossy(&output.stderr).trim())
    })?;
    if let Some(error) = read["error"].as_str() {
        return Err(error.to_owned());
    }
    Ok(read["checks"].as_array().map_or_default(|checks| {
        checks
            .iter()
            .map(|check| Probed {
                name: check["name"].as_str().unwrap_or("?").to_owned(),
                held: check["held"].as_bool().unwrap_or(false),
                observed: check["observed"].to_string(),
            })
            .collect()
    }))
}

// The variables a candidate's `npm install` and probe keep. Both run code the
// model wrote, so the rest of the operator's environment, every backend's
// key among it, is cleared rather than stripped by name. This covers
// variables alone: the code still runs as the operator and can read files
// under `HOME`.
const CANDIDATE_ENV: &[&str] = &[
    "PATH",
    "HOME",
    "TMPDIR",
    "LANG",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
    "NODE_EXTRA_CA_CERTS",
];

#[expect(clippy::disallowed_types, reason = "the eval runs the host's `npm` and `node`")]
fn candidate_command(program: &str, at: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.current_dir(at).env_clear();
    for name in CANDIDATE_ENV {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}

// Each arm's component, built from a snapshot of this tree, uncommitted
// changes included, with the arm's instruction appended to the build
// prompt, under `target/eval/arms/<arm>/`.
#[expect(
    clippy::disallowed_types,
    reason = "the eval builds its arms with the host's `cargo` and `git`"
)]
fn build_arms(settings: &Settings, arms: &[&Arm]) -> io::Result<Vec<PathBuf>> {
    if arms.is_empty() {
        return Ok(Vec::new());
    }
    let root = &settings.root;
    let base = root.join("target/eval/arms");
    fs::create_dir_all(&base)?;

    // the snapshot, through an index of its own so neither the index nor a file changes
    let index = base.join("snapshot.index");
    let _ = fs::remove_file(&index);
    let staged = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["add", "-A"])
        .env("GIT_INDEX_FILE", &index)
        .output()?;
    if !staged.status.success() {
        return Err(io::Error::other(format!(
            "git add: {}",
            String::from_utf8_lossy(&staged.stderr)
        )));
    }
    let tree = String::from_utf8_lossy(
        &std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .arg("write-tree")
            .env("GIT_INDEX_FILE", &index)
            .output()?
            .stdout,
    )
    .trim()
    .to_owned();
    fs::remove_file(&index)?;
    let snapshot = git(root, &["commit-tree", &tree, "-p", "HEAD", "-m", "eval arm snapshot"])?;

    let worktree = base.join(ARM_WORKTREE);
    let mut built = Vec::new();
    for arm in arms {
        eprintln!("eval: building arm `{}` from {}", arm.name, &snapshot[..12]);
        if worktree.exists() {
            let _ = git(root, &["worktree", "remove", "--force", &worktree.display().to_string()]);
        }
        git(root, &["worktree", "add", "--detach", &worktree.display().to_string(), &snapshot])?;
        let prompt = worktree.join(BUILD_PROMPT);
        let mut text = fs::read_to_string(&prompt)?;
        text.push('\n');
        text.push_str(&fs::read_to_string(root.join(&arm.instruction))?);
        fs::write(&prompt, text)?;

        let cargo = std::process::Command::new("cargo")
            .args([
                "build",
                "--locked",
                "-p",
                "emery-node",
                "--target",
                "wasm32-wasip3",
                "--release",
                "--target-dir",
            ])
            .arg(base.join(ARM_TARGET))
            .current_dir(&worktree)
            .status()?;
        git(root, &["worktree", "remove", "--force", &worktree.display().to_string()])?;
        if !cargo.success() {
            return Err(io::Error::other(format!("building arm `{}` failed", arm.name)));
        }
        let component = base.join(&arm.name).join("emery_node.wasm");
        fs::create_dir_all(base.join(&arm.name))?;
        fs::copy(base.join(ARM_TARGET).join("wasm32-wasip3/release/emery_node.wasm"), &component)?;
        built.push(component);
    }
    Ok(built)
}

#[expect(clippy::disallowed_types, reason = "the eval digests components with the host's `shasum`")]
fn sha256(path: &Path) -> io::Result<String> {
    let output = std::process::Command::new("shasum").args(["-a", "256"]).arg(path).output()?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text.split_whitespace().next().unwrap_or_default().to_owned())
}

// The card's section: one block per run, each with what it was expected to
// end in and what it did.
pub fn section(
    case: &Case, journey: &Journey, proposal: &Proposal, outcomes: &[Outcome<'_>],
) -> String {
    let mut out = format!("## {} — journey\n\n", case.name);
    let _ = writeln!(
        out,
        "Target `{}` seeded from `{}` at `{}`, built through `emery-{TARGET}` {}. Every \
         variant builds the one proposal below.\n",
        journey.name,
        journey.target,
        proposal.seed,
        env!("CARGO_PKG_VERSION")
    );
    match &proposal.changes {
        Ok(changes) => {
            let _ = writeln!(out, "- specify: {} changes: {}", changes.len(), changes.join(", "));
        }
        Err(why) => {
            let _ = writeln!(out, "- specify: {why}");
        }
    }
    if let Some(amendment) = &proposal.amendment {
        let _ = writeln!(out, "\n```json\n{}\n```", amendment.trim_end());
    }
    out.push('\n');
    for outcome in outcomes {
        let misses = outcome.misses();
        let verdict = if misses.is_empty() {
            "as expected".to_owned()
        } else {
            format!("**not as expected**: {}", misses.join("; "))
        };
        let _ = writeln!(out, "### `{}` — {verdict}\n", outcome.variant);
        let expected = match outcome.expect {
            Expect::Published => "the candidate published, every probe check held".to_owned(),
            Expect::Refused(names) => format!("refused, naming {}", names.join(" or ")),
        };
        let _ = writeln!(out, "- expected: {expected}");
        let _ = writeln!(out, "- component: sha256 `{}`", outcome.digest);
        if let Some(build) = &outcome.build {
            let _ = writeln!(out, "- build: {}", build.summary());
            if let Some(failure) = &build.failure {
                let message = failure.message.lines().take(12).collect::<Vec<_>>().join("\n  ");
                let _ = writeln!(out, "- refusal `{}`:\n  {message}", failure.code);
            }
            if build.landed() {
                let _ = writeln!(out, "- covered: {}", build.covered_ids().join(", "));
                let checks: Vec<String> = build
                    .checks()
                    .iter()
                    .map(|check| {
                        format!(
                            "{} ({})",
                            check["name"].as_str().unwrap_or("?"),
                            check["status"].as_str().unwrap_or("?")
                        )
                    })
                    .collect();
                let _ = writeln!(out, "- checks: {}", checks.join("; "));
                let _ = writeln!(out, "- written: {}", build.written().join(", "));
            }
        }
        let _ = writeln!(
            out,
            "- candidate: {}",
            outcome.candidate.as_deref().map_or_else(|| "none".to_owned(), |c| format!("`{c}`"))
        );
        let _ = writeln!(
            out,
            "- `emery/{}`: {}",
            journey.name,
            outcome
                .published
                .as_deref()
                .map_or_else(|| "absent".to_owned(), |tip| format!("`{tip}`"))
        );
        let _ = writeln!(
            out,
            "- checkout unmoved: {}",
            if outcome.checkout_unmoved { "yes" } else { "no" }
        );
        let _ = writeln!(out, "- `spec/` changed: {}", outcome.spec.join(", "));
        let _ = writeln!(out, "- implementation changed: {}", outcome.implementation.join(", "));
        match &outcome.probe {
            Ok(probed) => {
                for probe in probed {
                    let mark = if probe.held { "held" } else { "failed" };
                    let _ = writeln!(out, "- probe {mark}: {} — `{}`", probe.name, probe.observed);
                }
            }
            Err(error) => {
                let _ = writeln!(out, "- probe: {error}");
            }
        }
        out.push('\n');
    }
    out
}
