//! Stages a case as a project of its own and drives the host's git over what a run leaves.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::Settings;
use crate::build::Candidate;
use crate::case::{Case, Source};

// Copies each source's fixture into a project of its own beneath `dir` —
// `emery` mounts its invocation directory, so the tree must sit inside it,
// and the engine's state and the repositories its runs build in stay with
// the case — and each adapter's component into the binary's store under the
// `eval:` reference the project names. Each source's tree sits under its
// name; each run, and the facts read, adds its `[target]` table before its
// `change`, which refuses a project naming no target.
pub fn stage(dir: &Path, case: &Case, settings: &Settings) -> io::Result<PathBuf> {
    let project = dir.join(&case.name);
    if project.exists() {
        fs::remove_dir_all(&project)?;
    }
    fs::create_dir_all(&project)?;
    let config = sources(case, settings, &project)?;
    fs::write(project.join("emery.toml"), config)?;

    Ok(project)
}

// The `[[source]]` tables of a config file in `dir` binding each of the
// case's sources: each adapter's component staged, and each fixture copied
// to `dir/<name>/`, which its table's `path` names.
pub fn sources(case: &Case, settings: &Settings, dir: &Path) -> io::Result<String> {
    let mut config = String::new();
    for source in &case.expected.sources {
        let reference = settings.stage_component(&source.adapter)?;
        if let Some(fixture) = &source.fixture {
            copy_tree(&settings.root.join(fixture), &dir.join(source.name()))?;
        }
        config.push_str(&source_table(source, &reference));
    }
    Ok(config)
}

// One source's `[[source]]` table under the adapter `reference`: its tree
// as the directory named for it, or its inline value, and its rank.
pub fn source_table(source: &Source, reference: &str) -> String {
    let mut table = format!(
        "[[source]]\nname = \"{}\"\nadapter = \"{reference}\"\n",
        toml_escaped(source.name())
    );
    match (&source.fixture, &source.description) {
        (Some(_), _) => {
            let _ = writeln!(table, "path = \"{}/\"", toml_escaped(source.name()));
        }
        (None, Some(description)) => {
            let _ = writeln!(table, "description = \"{}\"", toml_escaped(description));
        }
        (None, None) => {}
    }
    if let Some(rank) = source.rank {
        let _ = writeln!(table, "rank = {rank}");
    }
    table.push('\n');
    table
}

pub fn toml_escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

// What a fixture's checkout may hold that no run reads: dependencies,
// environments, caches, build output, and the engine's state of an earlier
// run; `*.egg-info` by its suffix.
const UNCOPIED: &[&str] = &[
    "node_modules",
    ".git",
    ".emery",
    "dist",
    "target",
    "__pycache__",
    ".venv",
    "venv",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
];

pub fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if skipped_entry(&name) {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }

    Ok(())
}

// Copies the project at `from` whole to `to`, written fresh: the engine's
// state and repositories with it, which the ordinary fixture copy skips.
#[expect(clippy::disallowed_types, reason = "the eval copies a repository with the host's `cp`")]
pub fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        fs::remove_dir_all(to)?;
    }
    let copied = std::process::Command::new("cp").arg("-R").arg(from).arg(to).output()?;
    if !copied.status.success() {
        return Err(io::Error::other(format!(
            "copying the project to `{}`: {}",
            to.display(),
            String::from_utf8_lossy(&copied.stderr).trim()
        )));
    }
    Ok(())
}

// Points the project's `emery.toml` at run `n`'s own target before the run's
// `change`, so the change is opened for that target. One target per run:
// each is new, in a repository the engine keeps, so no run proposes over
// another's. Both targets scaffold a whole tree, so no repository is named.
pub fn retarget(project: &Path, settings: &Settings, n: usize) -> io::Result<()> {
    let path = project.join("emery.toml");
    let config = fs::read_to_string(&path)?;
    let sources = config.split_once("[target]").map_or(config.as_str(), |(sources, _)| sources);
    let reference = settings.target_reference()?;
    fs::write(&path, format!("{sources}[target]\nname = \"run-{n}\"\nadapter = \"{reference}\"\n"))
}

// One host git over a repository the runner created or reads, under an
// identity of the runner's own so no operator configuration is needed;
// its stdout trimmed, its stderr the error when it fails.
#[expect(
    clippy::disallowed_types,
    reason = "the eval creates and reads its repositories with the host's git"
)]
pub fn git(at: &Path, args: &[&str]) -> io::Result<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(at)
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", "emery eval")
        .env("GIT_AUTHOR_EMAIL", "eval@emery.invalid")
        .env("GIT_COMMITTER_NAME", "emery eval")
        .env("GIT_COMMITTER_EMAIL", "eval@emery.invalid")
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "git {args:?} at `{}`: {}",
            at.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub fn skipped_entry(name: &std::ffi::OsStr) -> bool {
    UNCOPIED.iter().any(|skip| name == *skip)
        || name.to_str().is_some_and(|name| name.ends_with(".egg-info"))
}

pub const RUN_1: &str = "run-1";

// The commit `candidate` names exported whole to `export`, written fresh,
// and every path it tracks.
#[expect(clippy::disallowed_types, reason = "the eval unpacks the export with the host's `tar`")]
pub fn export(candidate: &Candidate, export: &Path) -> io::Result<Vec<String>> {
    let (repo, tip) = (candidate.repository.as_path(), candidate.commit.as_str());
    if export.exists() {
        fs::remove_dir_all(export)?;
    }
    fs::create_dir_all(export)?;
    let archive = PathBuf::from(format!("{}.tar", export.display()));
    git(repo, &["archive", "--format=tar", "-o", &archive.display().to_string(), tip])?;
    let untar = std::process::Command::new("tar")
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(export)
        .output()?;
    fs::remove_file(&archive)?;
    if !untar.status.success() {
        return Err(io::Error::other(format!(
            "tar over the exported tree: {}",
            String::from_utf8_lossy(&untar.stderr).trim()
        )));
    }
    Ok(git(repo, &["ls-tree", "-r", "--name-only", tip])?.lines().map(str::to_owned).collect())
}
