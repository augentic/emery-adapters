use std::fs;
use std::path::Path;
use std::time::Duration;

use super::{build_from, case, completion, run_from, scratch, timed};
use crate::build::{Landed, Rewound, SliceMetrics, Tree, chain, empty_before, history};
use crate::card::{factor, schedule_section};
use crate::fidelity::Target;
use crate::grade::{Attempt, grade};
use crate::run::Tokens;
use crate::stage::{clone_root, git, repository};

const LANDED: &str = r#"{
  "revision": "feb4bd36",
  "waves": [["SLICE-001"], ["SLICE-002", "SLICE-003"]],
  "base": "1111111111111111111111111111111111111111",
  "slices": [
    {"id": "SLICE-001", "name": "start", "wave": 1, "covered": ["REQ-001"], "uncovered": [],
     "written": ["src/index.ts", "src/start/index.ts"], "commit": "aaaaaaaa"},
    {"id": "SLICE-002", "name": "orders", "wave": 2, "covered": ["REQ-002"], "uncovered": ["REQ-003"],
     "written": ["src/orders/index.ts"], "commit": "bbbbbbbb"},
    {"id": "SLICE-003", "name": "payments", "wave": 3, "covered": ["REQ-004", "REQ-005"], "uncovered": [],
     "written": ["src/payments/index.ts"], "commit": "cccccccc", "resolved": ["src/index.ts"]}
  ],
  "verified": ["aaaaaaaa", "bbbbbbbb", "cccccccc"],
  "repaired": [2],
  "head": "cccccccc",
  "branch": "emery/target",
  "repository": "./.emery/vcs/repos/target"
}"#;

// A resumed build's chain holds the slices it resumed beside the ones it
// built; the counts tell them apart.
#[test]
fn resumed_build() {
    let stderr = timed("build-SLICE-004", "ok", 100_000) + &timed("verify", "ok", 20_000);
    let history = vec![
        Landed {
            commit: "444444444444".to_owned(),
            subject: "SLICE-004 customers".to_owned(),
            revision: Some("rev".to_owned()),
            slice: Some("SLICE-004".to_owned()),
            wave: Some(3),
            requirements: vec!["REQ-004".to_owned()],
            covered: vec!["REQ-004".to_owned()],
            files: vec!["crates/customers/src/lib.rs".to_owned()],
        },
        Landed {
            commit: "333333333333".to_owned(),
            subject: "SLICE-003 health".to_owned(),
            revision: Some("rev".to_owned()),
            slice: Some("SLICE-003".to_owned()),
            wave: Some(2),
            requirements: vec!["REQ-003".to_owned()],
            covered: vec!["REQ-003".to_owned()],
            files: vec!["crates/health/src/lib.rs".to_owned()],
        },
        Landed {
            commit: "111111111111".to_owned(),
            subject: "Wave 1 verified".to_owned(),
            revision: Some("rev".to_owned()),
            slice: None,
            wave: None,
            requirements: Vec::new(),
            covered: Vec::new(),
            files: vec!["Cargo.lock".to_owned()],
        },
    ];
    let mut build = build_from(1, "", &stderr, history);
    assert_eq!(build.resumption(), "", "a build from the root resumed nothing");
    build.rewound = Some(Rewound {
        card: "card".to_owned(),
        wave: 3,
        commit: "333333333333".to_owned(),
        subject: "SLICE-003 health".to_owned(),
        slices: vec!["SLICE-003".to_owned()],
    });
    assert_eq!(build.integrated().len(), 2);
    let this_run = build.built();
    assert_eq!(this_run.len(), 1);
    assert_eq!(this_run[0].id, "SLICE-004");
    assert_eq!(build.resumption(), ", 1 resumed, 1 built");

    let envelope = serde_json::json!({
        "slices": [
            {"id": "SLICE-001", "name": "start", "wave": 1, "covered": [],
             "uncovered": ["REQ-001", "REQ-002"], "written": [], "commit": null},
            {"id": "SLICE-003", "name": "health", "wave": 2, "covered": ["REQ-003"],
             "uncovered": [], "written": ["crates/health/src/health.rs"], "commit": "3333"},
            {"id": "SLICE-002", "name": "start-prefetch", "wave": 3, "covered": [],
             "uncovered": ["REQ-004"], "written": [], "commit": null},
            {"id": "SLICE-005", "name": "orders-reading", "wave": 3, "covered": [],
             "uncovered": ["REQ-005"], "written": [], "commit": null},
            {"id": "SLICE-004", "name": "customers", "wave": 4, "covered": [],
             "uncovered": ["REQ-006"], "written": [], "commit": null},
        ]
    });
    let ids = |wave: usize| -> Vec<String> {
        empty_before(&envelope, wave).into_iter().map(|slice| slice.id).collect()
    };
    assert_eq!(ids(4), ["SLICE-001", "SLICE-002", "SLICE-005"]);
    assert_eq!(ids(2), ["SLICE-001"], "the second wave's resume leaves its one seed verify");
    let sealed = empty_before(&envelope, 4).swap_remove(1);
    assert_eq!(
        sealed.message("rev", "1111"),
        "SLICE-002 start-prefetch\n\nSlice: SLICE-002\nPart: PART-002\nRevision: rev\nBudget: \
                     12\nRequirements: REQ-004\nCovered: \nAdapter: target\nBase: 1111\nWave: 3"
    );
}

#[test]
fn build_metrics() {
    let stderr = timed("build-SLICE-001", "ok", 100_000)
        + &timed("verify", "ok", 20_000)
        + &timed("build-SLICE-002", "ok", 60_000)
        + &timed("build-SLICE-003", "ok", 90_000)
        + &timed("verify", "ok", 30_000)
        + &timed("build-SLICE-003", "corrected", 50_000)
        + &timed("verify", "ok", 10_000);
    let build = build_from(0, LANDED, &stderr, Vec::new());
    assert!(build.landed());
    assert_eq!(build.code(), None);
    let integrated = build.integrated();
    assert_eq!(integrated.len(), 3);
    assert_eq!(integrated[1].uncovered(), ["REQ-003"]);
    assert_eq!(integrated[2].resolved, ["src/index.ts"]);
    assert_eq!(build.waves(), 3);
    assert_eq!(build.verified(), 3);
    assert_eq!(build.covered(), (4, 5));
    assert_eq!(build.verify_failures(), [] as [&str; 0]);
    assert_eq!(build.repaired(), [2]);

    let stdout = r#"{"slices": [], "sealed": [
                    {"wave": 1, "commit": "aaaa", "paths": ["Cargo.lock"]},
                    {"wave": 3, "commit": "cccc", "paths": ["Cargo.lock", "crates/start/src/api.rs"]}
                ]}"#;
    let mut build = build_from(0, stdout, "", Vec::new());
    build.target = Target::Omnia;
    let repairs = build.repairs();
    assert_eq!(repairs.get(&1), Some(&Vec::new()));
    assert_eq!(repairs.get(&2), None);
    assert_eq!(
        repairs.get(&3).map(Vec::as_slice),
        Some(&["crates/start/src/api.rs".to_owned()][..])
    );

    let stderr = timed("build-SLICE-001", "ok", 100_000)
        + &timed("verify", "ok", 20_000)
        + &timed("build-SLICE-002", "ok", 60_000)
        + &timed("build-SLICE-003", "ok", 90_000)
        + &timed("verify", "ok", 30_000)
        + &timed("verify", "corrected", 5_000);
    let build = build_from(0, "{}", &stderr, Vec::new());
    let waves = build.wave_turns();
    assert_eq!(waves.len(), 2);
    assert_eq!(waves[1].builds.len(), 2);
    assert_eq!(waves[1].verifies.len(), 2, "a verify's correction round closes the same wave");
    assert_eq!(build.serial(), Duration::from_secs(305));
    assert_eq!(build.critical(), Duration::from_secs(100 + 20 + 90 + 35));
    assert_eq!(build.speedup(), Some(124));
    assert_eq!(factor(124), "1.24×");
    assert_eq!(factor(300), "3.00×");
}

// A run's repository as the engine leaves it: the `Revision` root the
// head stays on, and the result branch a build moved over the slices it
// merged.
#[test]
fn clone_sealed_root() {
    let root = scratch("sealed-root", &[("spec/spec.json", "{}\n")]);
    let commit = |message: &str| {
        git(&root, &["add", "--all"]).unwrap();
        git(&root, &["commit", "--quiet", "--message", message]).unwrap();
    };
    git(&root, &["init", "--quiet", "--initial-branch=main"]).unwrap();
    commit("Revision feb4bd36\n\nRevision: feb4bd36");
    git(&root, &["checkout", "--quiet", "--detach"]).unwrap();
    fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
    commit("Initialise");
    git(&root, &["branch", "emery/run-1"]).unwrap();
    git(&root, &["checkout", "--quiet", "main"]).unwrap();
    let project = scratch("sealed-root-rebuilt", &[]);
    let clone = repository(&project, 1);

    clone_root(&root, &clone, "feb4bd36").unwrap();
    let subject = git(&clone, &["log", "-1", "--format=%s", "HEAD"]).unwrap();
    let branches = git(&clone, &["branch", "--all", "--format=%(refname:short)"]).unwrap();
    let tracked = git(&clone, &["ls-files"]).unwrap();
    let other = clone_root(&root.join("missing"), &repository(&project, 2), "feb4bd36");
    git(&root, &["reset", "--quiet", "--hard", "emery/run-1"]).unwrap();
    let moved = clone_root(&root, &repository(&project, 3), "feb4bd36");
    fs::remove_dir_all(&root).unwrap();
    fs::remove_dir_all(&project).unwrap();

    assert_eq!(clone, project.join(".emery/vcs/repos/run-1"));
    assert_eq!(subject, "Revision feb4bd36");
    assert_eq!(branches, "main", "no result branch or remote stands in the clone");
    assert_eq!(tracked, "spec/spec.json");
    assert!(other.is_err(), "a repository nothing sealed is refused");
    let moved = moved.unwrap_err().to_string();
    assert!(moved.contains("holds `Initialise` at its head"), "{moved}");
}

// `apply` points the result branch at the `Revision` commit before `build`
// runs, and a build that fails in wave 1 before any slice merges leaves only
// `Initialise` over it in `.emery/vcs/integration`; neither commit is a
// build's, so the run's history and tree are empty until a slice merges, and
// an earlier run's integration copy is never read as this run's.
#[test]
fn unbuilt_history() {
    let project = scratch("unbuilt-root", &[]);
    let commit = |repo: &Path, file: &str, message: &str| {
        fs::write(repo.join(file), "{}\n").unwrap();
        git(repo, &["add", "--all"]).unwrap();
        git(repo, &["commit", "--quiet", "--message", message]).unwrap();
    };
    let repo1 = repository(&project, 1);
    let repo2 = repository(&project, 2);
    let integration = project.join(".emery/vcs/integration");
    for dir in [&repo1, &repo2, &integration] {
        fs::create_dir_all(dir).unwrap();
        git(dir, &["init", "--quiet", "--initial-branch=main"]).unwrap();
    }
    commit(&repo1, "spec.json", "Revision aaaaaaaa\n\nRevision: aaaaaaaa");
    git(&repo1, &["branch", "emery/run-1"]).unwrap();
    commit(&repo2, "spec.json", "Revision bbbbbbbb\n\nRevision: bbbbbbbb");
    git(&repo2, &["branch", "emery/run-2"]).unwrap();
    commit(&integration, "spec.json", "Revision aaaaaaaa\n\nRevision: aaaaaaaa");
    commit(&integration, "init.txt", "Initialise");

    let unbuilt = build_from(1, "", "", history(&project, 1, "aaaaaaaa"));
    let unbuilt_tree = Tree::left(&project, 1, "aaaaaaaa", &unbuilt);

    commit(
        &integration,
        "orders.rs",
        "SLICE-001 orders\n\nSlice: SLICE-001\nRevision: aaaaaaaa\nWave: 1",
    );
    let run1 = build_from(1, "", "", history(&project, 1, "aaaaaaaa"));
    let run1_tree = Tree::left(&project, 1, "aaaaaaaa", &run1);
    let run2 = build_from(1, "", "", history(&project, 2, "bbbbbbbb"));
    let run2_tree = Tree::left(&project, 2, "bbbbbbbb", &run2);
    fs::remove_dir_all(&project).unwrap();

    assert_eq!(unbuilt.history.len(), 0);
    assert!(unbuilt_tree.is_none());
    assert_eq!(run1.history.len(), 3);
    assert!(matches!(run1_tree, Some(Tree::Integration(_))));
    assert_eq!(run2.history.len(), 0, "run 2 merged nothing and ignores run 1's copy");
    assert!(run2_tree.is_none(), "run 1's integration copy is never read for run 2");
}

// Two rounds of one slice's build add up on its wave's path; a wave
// the failure ended has builds and no verify.
#[test]
fn build_failures() {
    let stderr = timed("build-SLICE-001", "corrected", 40_000)
        + &timed("build-SLICE-001", "ok", 30_000)
        + &timed("verify", "ok", 10_000)
        + &timed("build-SLICE-002", "ok", 25_000);
    let build = build_from(1, "", &stderr, Vec::new());
    let waves = build.wave_turns();
    assert_eq!(waves.len(), 2);
    assert_eq!(waves[0].critical(), Duration::from_secs(80));
    assert_eq!(waves[1].critical(), Duration::from_secs(25));
    assert_eq!(build.waves(), 2);

    let stderr = timed("build-SLICE-001", "ok", 1_000)
        + &timed("verify", "ok", 1_000)
        + &timed("build-SLICE-002", "ok", 1_000)
        + &timed("verify", "ok", 1_000)
        + "2026-10-09T03:53:16Z  INFO emery_sdk::target: verified passed=false failures=2\n\
                       {\n  \"error\": \"verify-failed\",\n  \"message\": \"wave 2 failed; SLICE-002 merged \
                       in it stays committed in `.emery/vcs/integration`; `emery/run-1` stays at `aaaa`: \
                       verification failed:\\n- check 2 (tsc): src/orders/index.ts(3,1): error TS2304\\n- \
                       check 3 (npm test): not run\",\n  \"exit-code\": 1\n}\n\
                       2026-10-09T03:53:17Z  INFO omnia_core::runtime::command: wasi:cli/run exited code=1\n";
    let history = vec![
        Landed {
            commit: "bbbbbbbbbbbb".to_owned(),
            subject: "SLICE-002 orders".to_owned(),
            revision: Some("feb4bd36".to_owned()),
            slice: Some("SLICE-002".to_owned()),
            wave: Some(2),
            requirements: vec!["REQ-002".to_owned(), "REQ-003".to_owned()],
            covered: vec!["REQ-002".to_owned()],
            files: vec!["src/orders/index.ts".to_owned()],
        },
        Landed {
            commit: "aaaaaaaaaaaa".to_owned(),
            subject: "SLICE-001 start".to_owned(),
            revision: Some("feb4bd36".to_owned()),
            slice: Some("SLICE-001".to_owned()),
            wave: Some(1),
            requirements: vec!["REQ-001".to_owned()],
            covered: vec!["REQ-001".to_owned()],
            files: vec!["src/index.ts".to_owned()],
        },
        Landed {
            commit: "000000000000".to_owned(),
            subject: "Initialise".to_owned(),
            revision: None,
            slice: None,
            wave: None,
            requirements: Vec::new(),
            covered: Vec::new(),
            files: vec![".gitignore".to_owned()],
        },
    ];
    let build = build_from(1, "", &stderr, history);
    assert!(!build.landed());
    assert_eq!(build.code(), Some("verify-failed"));
    assert_eq!(build.wave_failed(), Some(2));
    assert_eq!(build.waves(), 2);
    assert_eq!(build.verified(), 1);
    assert_eq!(
        build.verify_failures(),
        ["check 2 (tsc): src/orders/index.ts(3,1): error TS2304", "check 3 (npm test): not run"]
    );
    let integrated = build.integrated();
    assert_eq!(integrated.len(), 2, "the root the engine created is no slice");
    assert_eq!(integrated[0].id, "SLICE-001");
    assert_eq!(integrated[1].name, "orders");
    assert_eq!(integrated[1].uncovered(), ["REQ-003"]);
    assert_eq!(build.covered(), (2, 3));

    let envelope = "{\n  \"error\": \"merge-unresolved\",\n  \"message\": \"slice `SLICE-003` \
                                (payments) failed in wave 3; SLICE-002 merged before it stays committed in \
                                `.emery/vcs/integration`: its merge conflicts at package.json, src/index.ts, \
                                and the conflict cannot be resolved: the slice removed `package.json`\",\n  \
                                \"exit-code\": 1\n}\n";
    let bare = build_from(1, "", envelope, Vec::new());
    assert_eq!(bare.code(), Some("merge-unresolved"));
    assert_eq!(bare.wave_failed(), Some(3));
    assert_eq!(bare.verify_failures(), [] as [&str; 0]);
    assert_eq!(bare.speedup(), None, "no turn read, no path to measure");
    assert_eq!(bare.verified(), 0, "no verify read, none passed");

    // SLICE-003 built in wave 2 and again in wave 3, whose verify never opened
    let stderr = completion("build-SLICE-001", "ok")
        + &completion("verify", "ok")
        + &completion("build-SLICE-002", "ok")
        + &completion("build-SLICE-003", "ok")
        + &completion("verify", "corrected")
        + &completion("build-SLICE-003", "ok")
        + envelope;
    let build = build_from(1, "", &stderr, Vec::new());
    assert_eq!(build.waves(), 3);
    assert_eq!(build.verified(), 2);
}

#[test]
fn build_chain() {
    let text = "\x1ecccc\x1fWave 2 verified\x1ffeb4bd36\n\x1f\x1f\x1f\x1f\x1f\n\n\
                    package-lock.json\n\
                    \x1ebbbb\x1fSLICE-002 orders\x1ffeb4bd36\n\x1fSLICE-002\n\x1f2\n\
                    \x1fREQ-002, REQ-003\n\x1fREQ-002\n\x1f\n\nsrc/index.ts\nsrc/orders/index.ts\n\
                    \x1eaaaa\x1fInitialise\x1f\x1f\x1f\x1f\x1f\x1f\n\n.gitignore\n";
    let chain = chain(text);
    assert_eq!(chain.len(), 3);
    assert_eq!(chain[0].slice, None);
    assert_eq!(chain[0].revision.as_deref(), Some("feb4bd36"), "a seal is under the revision");
    assert_eq!(chain[0].files, ["package-lock.json"]);
    assert_eq!(chain[1].slice.as_deref(), Some("SLICE-002"));
    assert_eq!(chain[1].revision.as_deref(), Some("feb4bd36"));
    assert_eq!(chain[1].wave, Some(2));
    assert_eq!(chain[1].requirements, ["REQ-002", "REQ-003"]);
    assert_eq!(chain[1].covered, ["REQ-002"]);
    assert_eq!(chain[1].files, ["src/index.ts", "src/orders/index.ts"]);
    assert_eq!(chain[2].subject, "Initialise");
    assert_eq!(chain[2].revision, None, "the root is under no revision");
    assert_eq!(chain[2].files, [".gitignore"]);
}

const SCHEDULED_ENVELOPE: &str = r#"{
        "revision": "feb4bd36",
        "budget": 6,
        "budget-source": "flag",
        "parts": [["PART-001"], ["PART-002"]],
        "schedule": [
            {"id": "SLICE-001", "part": "PART-001", "name": "start", "index": 1, "count": 1,
             "requirements": ["REQ-001"], "types": [], "over-budget": false},
            {"id": "SLICE-002", "part": "PART-002", "name": "orders", "index": 1, "count": 2,
             "requirements": ["REQ-002", "REQ-003"], "types": ["Order"], "over-budget": false},
            {"id": "SLICE-003", "part": "PART-002", "name": "orders", "index": 2, "count": 2,
             "requirements": ["REQ-004"], "types": [], "over-budget": true}
        ],
        "waves": [["SLICE-001"], ["SLICE-002"], ["SLICE-003"]],
        "slices": [
            {"id": "SLICE-001", "part": "PART-001", "name": "start", "index": 1, "count": 1,
             "wave": 1, "covered": [], "uncovered": ["REQ-001"], "written": [], "commit": null},
            {"id": "SLICE-002", "part": "PART-002", "name": "orders", "index": 1, "count": 2,
             "wave": 2, "covered": ["REQ-002", "REQ-003"], "uncovered": [],
             "written": ["crates/orders/src/orders.rs"], "commit": "aaaa"},
            {"id": "SLICE-003", "part": "PART-002", "name": "orders", "index": 2, "count": 2,
             "wave": 3, "covered": ["REQ-004"], "uncovered": [],
             "written": ["crates/orders/src/orders.rs"], "commit": "bbbb"}
        ],
        "verified": [
            {"wave": 2, "slices": ["SLICE-002"], "head": "aaaa"},
            {"wave": 3, "slices": ["SLICE-003"], "head": "bbbb"}
        ],
        "head": "bbbb",
        "branch": "emery/run-1",
        "repository": "./.emery/vcs/repos/run-1"
    }"#;

#[test]
fn schedule_table() {
    let stderr = timed("build-SLICE-002", "ok", 90_000)
        + &timed("verify", "ok", 20_000)
        + &timed("build-SLICE-003", "corrected", 40_000)
        + &timed("build-SLICE-003", "ok", 80_000)
        + &timed("verify", "ok", 25_000);
    let build = build_from(0, SCHEDULED_ENVELOPE, &stderr, Vec::new());
    assert_eq!(build.budget, Some(6));
    assert_eq!(build.budget_source.as_deref(), Some("flag"));
    assert_eq!(build.scheduled_count(2), 3);
    assert_eq!(build.schedule_waves(), "3 (1/1/1)");
    assert_eq!(build.schedule_widest(), 1);
    assert_eq!(build.over_budget().len(), 1);
    assert_eq!(build.over_budget()[0].id, "SLICE-003");

    let spec_doc = serde_json::json!({
        "requirements": [
            {"id": "REQ-001", "subject": "start.env", "scenarios": [{"name": "a"}]},
            {"id": "REQ-002", "subject": "orders.get", "scenarios": [{"name": "b"}, {"name": "c"}]},
            {"id": "REQ-003", "subject": "orders.list", "scenarios": [{"name": "d"}]},
            {"id": "REQ-004", "subject": "orders.post", "scenarios": [{"name": "e"}, {"name": "f"}, {"name": "g"}]},
        ]
    });
    let metrics = build.slice_metrics(Some(&spec_doc));
    assert_eq!(metrics.len(), 3);
    assert_eq!(metrics[0].scenario_count, 1);
    assert_eq!(metrics[0].duration, Duration::ZERO);
    assert_eq!(
        metrics[1],
        SliceMetrics {
            id: "SLICE-002".to_owned(),
            part: "PART-002".to_owned(),
            name: "orders".to_owned(),
            index: 1,
            count: 2,
            wave: 2,
            requirements: 2,
            scenario_count: 3,
            over_budget: false,
            duration: Duration::from_secs(90),
            tokens: Tokens {
                input: 5,
                cached: 0,
                output: 2,
                reasoning: 0,
            },
        }
    );
    assert_eq!(metrics[2].scenario_count, 3);
    assert!(metrics[2].over_budget);
    assert_eq!(metrics[2].duration, Duration::from_secs(120));
    assert_eq!(metrics[2].tokens.input, 10);

    let expected = case("[[source]]\nadapter = \"typescript\"\nfixture = \"f\"\n").unwrap();
    let mut run = run_from(Some(0), "", Some(spec_doc));
    run.build = Some(build);
    let attempt = Attempt {
        grade: grade(&expected, &run),
        run,
    };
    let mut text = String::new();
    schedule_section(&mut text, &[vec![attempt]]).unwrap();
    assert!(
        text.contains(
            "Run 1: budget 6 (flag) · 3 slices in 3 (1/1/1) waves · widest 1 · 1 over budget \
                 (`SLICE-003`)"
        ),
        "{text}"
    );
    assert!(
        text.contains("| `SLICE-002` `orders` (1/2) | `PART-002` | 2 | 2 | 3 | no | 90s |"),
        "{text}"
    );
    assert!(
        text.contains("| `SLICE-003` `orders` (2/2) | `PART-002` | 3 | 1 | 3 | yes | 120s |"),
        "{text}"
    );
}
