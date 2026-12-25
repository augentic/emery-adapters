use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{binary_crate, build_from, case, scratch, script, settings, timed};
use crate::build::{Build, Candidate, Missing, build};
use crate::case::Case;
use crate::change::Approved;
use crate::stage::git;

const LANDED: &str = r#"{
  "change": 1,
  "proposal": "5e1f9a0c",
  "target": "run-1",
  "repository": "./.emery/vcs/repos/run-1",
  "branch": "emery/run-1",
  "changes": [{"operation": "add", "id": "REQ-001"}, {"operation": "add", "id": "REQ-002"},
              {"operation": "add", "id": "ADR-001"}],
  "covered": ["REQ-001", "ADR-001"],
  "uncovered": ["REQ-002"],
  "written": ["src/orders/index.ts", "test/orders.test.ts"],
  "outcome": "published",
  "result": "7c1d2e3f7c1d2e3f7c1d2e3f7c1d2e3f7c1d2e3f",
  "checks": [
    {"name": "an order is created", "obligation": "REQ-001", "scenario": "SCN-001",
     "command": "npm test", "status": "passed", "output": "ok 1"},
    {"name": "the store is the key-value one", "obligation": "ADR-001",
     "command": "npm test", "status": "passed", "output": "ok 2"}
  ]
}"#;

// The binary a working copy builds, run in place as the engine's confined
// build runs it, into the copy's own `target/`; what it printed.
#[expect(clippy::disallowed_types, reason = "the test builds a working copy with the host's cargo")]
fn run_in_place(copy: &Path) -> String {
    let output = std::process::Command::new("cargo")
        .args(["run", "--quiet"])
        .current_dir(copy)
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

// Every file beneath `dir` outside a `target` directory, with its bytes; a
// link by what it names.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let kind = fs::symlink_metadata(&path).unwrap().file_type();
        if kind.is_symlink() {
            found.insert(
                path.clone(),
                fs::read_link(&path).unwrap().into_os_string().into_encoded_bytes(),
            );
        } else if kind.is_dir() {
            if path.file_name().is_some_and(|name| name != "target") {
                found.extend(files(&path));
            }
        } else {
            found.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    found
}

// The engine confines each build to its working copy, so the build directory
// sits among the results until the runner removes it. One copy's build
// directory cannot be removed, which costs the run neither its build nor the
// other copies' cleanup. The second build fails to keep its log, after the
// engine has run.
#[test]
fn worktree_builds_removed() {
    let root = scratch(
        "worktree-builds",
        &[("elsewhere/held.txt", "held\n"), ("away/target/held.txt", "held\n")],
    );
    let project = root.join("project");
    let worktrees = project.join(".emery/vcs/worktrees");
    let kept = worktrees.join("run-1.1");
    binary_crate(&kept, "kept");
    fs::write(kept.join("notes.txt"), "left for inspection\n").unwrap();
    let linked = worktrees.join("run-2.1");
    fs::create_dir_all(&linked).unwrap();
    std::os::unix::fs::symlink(root.join("elsewhere"), linked.join("target")).unwrap();
    std::os::unix::fs::symlink(root.join("away"), worktrees.join("run-3.1")).unwrap();
    let locked = worktrees.join("run-4.1/target/locked");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join("held"), "").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let first = run_in_place(&kept);
    assert!(kept.join("target").is_dir());
    let before = files(&worktrees);

    script(&root.join("emery"), "exit 1");
    let mut settings = settings(&root, BTreeMap::new());
    settings.build = true;
    let brief = Case {
        name: "brief".to_owned(),
        expected: case("[[source]]\nadapter = \"intent\"\ndescription = \"d\"\n").unwrap(),
    };
    let approved = Approved {
        change: 1,
        proposal: "p".to_owned(),
    };
    build(&project, &settings, &brief, "run-1", &approved, None).unwrap();

    assert!(!kept.join("target").exists());
    assert_eq!(files(&worktrees), before);
    assert!(fs::symlink_metadata(linked.join("target")).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(root.join("elsewhere/held.txt")).unwrap(), "held\n");
    assert_eq!(fs::read_to_string(root.join("away/target/held.txt")).unwrap(), "held\n");
    assert!(locked.join("held").is_file(), "the directory that cannot go is left");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(run_in_place(&kept), first);
    assert!(kept.join("target").is_dir());

    fs::create_dir_all(project.join("run-2.build.stderr")).unwrap();
    assert!(build(&project, &settings, &brief, "run-2", &approved, None).is_err());
    assert!(!kept.join("target").exists());
    fs::remove_dir_all(root).unwrap();
}

// A build that landed is read from its envelope: what it covered against what
// it was assigned, the paths it wrote, the checks its verdict carried, and the
// turns it spent by label.
#[test]
fn build_landed() {
    let stderr = timed("build", "corrected", 40_000)
        + &timed("build", "ok", 30_000)
        + &timed("verify", "ok", 10_000);
    let build = build_from(0, LANDED, &stderr);

    assert!(build.landed());
    assert_eq!(build.code(), None);
    assert_eq!(build.covered(), (2, 3));
    assert_eq!(build.uncovered(), ["REQ-002"]);
    assert_eq!(build.written(), ["src/orders/index.ts", "test/orders.test.ts"]);
    assert_eq!(build.checks().len(), 2);
    assert_eq!(build.spent("build"), Duration::from_secs(70));
    assert_eq!(build.spent("verify"), Duration::from_secs(10));
    assert_eq!(build.turns("build").count(), 2);
    assert_eq!(build.summary(), "ok in 0s, covered 2/3, 2 checks");
    assert_eq!(build.verify_failures(), Vec::<&str>::new());
}

// A refused build is read from the failure envelope among its log lines: its
// code, the checks a `verify-failed` quotes, and the candidate it names.
#[test]
fn build_failures() {
    let stderr = timed("build", "ok", 1_000)
        + &timed("verify", "ok", 1_000)
        + "2026-10-09T03:53:16Z  INFO emery_engine::build: committed candidate=aaaa\n\
           {\n  \"error\": \"verify-failed\",\n  \"message\": \"the verification of proposal \
           `p` did not pass:\\n- `REQ-001` scenario `SCN-001`: `count` failed\\n- `ADR-001` has \
           no check\\n\\ncandidate `aaaaaaaa` in repository `.emery/vcs/worktrees/run-1.1`\",\n  \
           \"exit-code\": 1\n}\n\
           2026-10-09T03:53:17Z  INFO omnia_core::runtime::command: wasi:cli/run exited code=1\n";
    let build = build_from(1, "", &stderr);

    assert!(!build.landed());
    assert_eq!(build.code(), Some("verify-failed"));
    assert_eq!(
        build.verify_failures(),
        ["`REQ-001` scenario `SCN-001`: `count` failed", "`ADR-001` has no check"]
    );
    assert_eq!(build.covered(), (0, 0), "a refused build reports no coverage");
    assert_eq!(build.summary(), "exit 1 `verify-failed` after 0s");
    let message = &build.failure.as_ref().unwrap().message;
    assert_eq!(
        Candidate::named(Path::new("/p"), message),
        Some(Candidate {
            repository: Path::new("/p/.emery/vcs/worktrees/run-1.1").to_path_buf(),
            commit: "aaaaaaaa".to_owned(),
        })
    );
    assert_eq!(Candidate::named(Path::new("/p"), "refused before any commit"), None);
    assert_eq!(Candidate::repaired(message), None, "a first verdict repaired nothing");
}

// A failed repair names the repair's candidate, then the one it repaired;
// the build's candidate is the first, not the last named.
#[test]
fn repair_failed() {
    let message = "the verification of proposal `p` did not pass:\n- `ADR-001`: `rename` \
                   failed: the old candidate `orderCount` stays\n\ncandidate `bbbbbbbb` in \
                   repository `.`, which repaired candidate `aaaaaaaa`";

    assert_eq!(
        Candidate::named(Path::new("/p"), message),
        Some(Candidate {
            repository: Path::new("/p/.").to_path_buf(),
            commit: "bbbbbbbb".to_owned(),
        })
    );
    assert_eq!(Candidate::repaired(message), Some("aaaaaaaa"));
}

// A candidate is read where its repository still holds it: the one a landed
// envelope names as published, or the one a failure names. An
// `already-published` envelope names none, since that build built nothing.
#[test]
fn candidate_left() {
    let project = scratch("candidate", &[("repo/README.md", "# kept\n")]);
    let repo = project.join("repo");
    git(&repo, &["init", "--quiet"]).unwrap();
    git(&repo, &["add", "README.md"]).unwrap();
    git(&repo, &["commit", "--quiet", "-m", "Build proposal 5e1f9a0c"]).unwrap();
    let commit = git(&repo, &["rev-parse", "HEAD"]).unwrap();

    let envelope = |commit: &str| {
        format!(
            r#"{{"repository": "./repo", "outcome": "published", "result": "{commit}", "covered": [], "checks": []}}"#
        )
    };
    let landed = build_from(0, &envelope(&commit), "");
    let left = Candidate::left(&project, &landed).expect("the repository holds the candidate");
    assert_eq!(left.commit, commit);
    assert_eq!(left.to_string(), format!("the candidate `{}`", &commit[..8]));

    let unheld = build_from(0, &envelope("0123456789abcdef0123456789abcdef01234567"), "");
    assert!(matches!(
        Candidate::left(&project, &unheld),
        Err(Missing::Unheld { candidate, .. }) if candidate.repository == repo
    ));

    let unnamed = build_from(
        0,
        &format!(
            r#"{{"repository": "./repo", "outcome": "already-published", "result": "{commit}"}}"#
        ),
        "",
    );
    assert!(matches!(Candidate::left(&project, &unnamed), Err(Missing::Unnamed)));

    let stderr = format!(
        "{{\n  \"error\": \"verify-failed\",\n  \"message\": \"unmet\\n\\ncandidate `{commit}` in \
         repository `repo`\",\n  \"exit-code\": 1\n}}\n"
    );
    let failed: Build = build_from(1, "", &stderr);
    assert_eq!(Candidate::left(&project, &failed).ok().map(|left| left.commit), Some(commit));
    fs::remove_dir_all(project).unwrap();
}
