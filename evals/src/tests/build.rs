use std::fs;
use std::path::Path;
use std::time::Duration;

use super::{build_from, scratch, timed};
use crate::build::{Build, Candidate, Missing};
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
