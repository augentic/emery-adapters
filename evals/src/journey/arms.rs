//! Builds experimental adapters from a snapshot of the operator's tree.

use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::Settings;
use crate::case::{ARM_TARGET, ARM_WORKTREE, Arm};
use crate::stage::git;

const BUILD_PROMPT: &str = "adapters/node/prose/build.md";
// Each arm's component, built from a snapshot of this tree, uncommitted
// changes included, with the arm's instruction appended to the build
// prompt, under `target/eval/arms/<arm>/`. The worktree is added with
// `--force`, since deleting `target/` takes its directory and leaves Git's
// record of it, and that overrides the record for this one path alone.
#[expect(
    clippy::disallowed_types,
    reason = "the eval builds its arms with the host's `cargo` and `git`"
)]
pub fn build(settings: &Settings, arms: &[&Arm]) -> io::Result<Vec<PathBuf>> {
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
    let written = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("write-tree")
        .env("GIT_INDEX_FILE", &index)
        .output()?;
    fs::remove_file(&index)?;
    if !written.status.success() {
        return Err(io::Error::other(format!(
            "git write-tree: {}",
            String::from_utf8_lossy(&written.stderr)
        )));
    }
    let tree = String::from_utf8_lossy(&written.stdout).trim().to_owned();
    let snapshot = git(root, &["commit-tree", &tree, "-p", "HEAD", "-m", "eval arm snapshot"])?;

    let worktree = base.join(ARM_WORKTREE);
    let mut built = Vec::new();
    for arm in arms {
        eprintln!("eval: building arm `{}` from {}", arm.name, &snapshot[..12]);
        if worktree.exists() {
            let _ = git(root, &["worktree", "remove", "--force", &worktree.display().to_string()]);
        }
        git(
            root,
            &["worktree", "add", "--force", "--detach", &worktree.display().to_string(), &snapshot],
        )?;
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
pub fn sha256(path: &Path) -> io::Result<String> {
    let output = std::process::Command::new("shasum").args(["-a", "256"]).arg(path).output()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let digest = text.split_whitespace().next().unwrap_or_default();
    if !output.status.success()
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(io::Error::other(format!(
            "digesting {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(digest.to_owned())
}
