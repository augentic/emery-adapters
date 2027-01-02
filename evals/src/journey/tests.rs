use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::probe::probed;
use super::{Attempts, Expect, Observation, Oracle, Repository, Round, Staged, Walk};
use crate::case::Case;
use crate::change::Approved;
use crate::fidelity::Target;
use crate::run::completions;
use crate::stage::{git, source_table};
use crate::tests::{build_from, case, refused, scratch, timed};
use crate::{Args, Backend, Rung, Settings};

const SOURCE: &str = "[[source]]\nadapter = \"intent\"\ndescription = \"d\"\n\n";
const JOURNEY: &str = "[journey]\ntarget = \"t\"\nname = \"orders\"\nprobe = \"p.mjs\"\n\
                       implementation = [\"src/a.ts\"]\n\n\
                       [journey.first]\nchanges = [\"retire REQ-001\"]\nfield = \"orderCount\"\n\n";
const SECOND: &str = "[journey.second]\nsource = \"intent\"\nintent = \"rename\"\n\
                      changes = [\"change ADR-001\"]\nfield = \"exportedCount\"\n\n\
                      [journey.second.arm]\nname = \"wrong-rename\"\ninstruction = \"w.md\"\n\
                      names = [\"ADR-001\"]\n\n";

// A journey case: the minimal journey, the second amendment, then `more`.
fn journey_case(more: &str) -> Result<crate::case::Expected, String> {
    case(&format!("{SOURCE}{JOURNEY}{SECOND}{more}"))
}

fn arm(name: &str, names: &str) -> String {
    format!("[[journey.arm]]\nname = \"{name}\"\ninstruction = \"a.md\"\nnames = [{names}]\n")
}

#[test]
fn journey_schema() {
    let parsed = journey_case(&arm("csv-live", "\"REQ-001\"")).expect("a journey with one arm");
    let journey = parsed.journey.as_ref().expect("the journey");
    assert_eq!(journey.arms[0].names, ["REQ-001"]);
    assert_eq!(journey.second.as_ref().expect("the second amendment").arm.name, "wrong-rename");
    assert!(parsed.trees().any(|tree| tree == "t"), "the seed is held to the credential gate");
    assert!(
        parsed.adapters().filter(|adapter| *adapter == "intent").count() == 2,
        "the second amendment's source is loaded as the case's are"
    );
    case(&format!("{SOURCE}{JOURNEY}")).expect("a journey without a second amendment");

    let unnamed = refused(&format!("{SOURCE}{JOURNEY}{SECOND}{}", arm("a", "")));
    assert!(unnamed.contains("names no id"), "{unnamed}");
    let twice = refused(&format!("{SOURCE}{JOURNEY}{SECOND}{}", arm("wrong-rename", "\"R\"")));
    assert!(twice.contains("named twice"), "an arm of either amendment: {twice}");

    // an arm's name is a directory beside the runner's own
    for held in ["control", "proposal", "second", "worktree", "target"] {
        let refusal = refused(&format!("{SOURCE}{JOURNEY}{}", arm(held, "\"REQ-001\"")));
        assert!(refusal.contains("a directory the runner makes"), "{held}: {refusal}");
    }
    for path in ["../x", "/tmp/x", "a/b", "", "-a", "a--b", "A", "a.b"] {
        let refusal = refused(&format!("{SOURCE}{JOURNEY}{}", arm(path, "\"REQ-001\"")));
        assert!(refusal.contains("not a kebab-case name"), "{path}: {refusal}");
    }

    // what each amendment's oracle and the implementation may hold
    let first = |changes: &str| {
        refused(&format!(
            "{SOURCE}[journey]\ntarget = \"t\"\nname = \"o\"\nprobe = \"p\"\n\
             implementation = [\"src/a.ts\"]\n\n[journey.first]\nchanges = [{changes}]\n\
             field = \"f\"\n"
        ))
    };
    assert!(first("").contains("lists no change"));
    assert!(first("\"change REQ-002\", \"retire REQ-002\"").contains("twice"));
    for spelled in ["\"rename REQ-001\"", "\"retire\"", "\"change \"", "\"retire REQ-001 REQ-002\""]
    {
        let refusal = first(spelled);
        assert!(refusal.contains("not `<operation> <id>`"), "{spelled}: {refusal}");
    }
    let unbounded = refused(&format!(
        "{SOURCE}{}",
        JOURNEY.replace("implementation = [\"src/a.ts\"]", "implementation = []")
    ));
    assert!(unbounded.contains("no `implementation` path"), "{unbounded}");
    let unrenamed =
        refused(&format!("{SOURCE}{JOURNEY}{}", SECOND.replace("exportedCount", "orderCount")));
    assert!(unrenamed.contains("renames nothing"), "{unrenamed}");
    let unknown = SECOND.replace("intent = \"rename\"", "intent = \"rename\"\nextra = true");
    assert!(refused(&format!("{SOURCE}{JOURNEY}{unknown}")).contains("unknown field"));
    let planned = refused(&format!("{SOURCE}{JOURNEY}[plan]\nbudget = 1\n"));
    assert!(planned.contains("a `[journey]` and a `[plan]`"), "{planned}");
}

// The journey beside a case of the same adapter, as a command selects them.
fn selected() -> Vec<Case> {
    let journey = format!("{SOURCE}{JOURNEY}");
    [("order-export", journey.as_str()), ("orders", SOURCE)]
        .map(|(name, toml)| Case {
            name: name.to_owned(),
            expected: case(toml).expect("the case"),
        })
        .into()
}

#[test]
fn journey_selection() {
    let split = |argv: &[&str]| {
        let args = Args::parse(argv.iter().copied()).expect("the flags");
        args.journeys(selected()).map(|(journeys, cases)| {
            let names = |cases: Vec<Case>| cases.into_iter().map(|case| case.name).collect();
            let (journeys, cases): (Vec<String>, Vec<String>) = (names(journeys), names(cases));
            (journeys, cases)
        })
    };

    for argv in [&["--build"][..], &["--build", "intent"][..], &["--build", "order-export"][..]] {
        let (journeys, cases) = split(argv).expect("a journey's own mode");
        assert_eq!((journeys, cases), (vec!["order-export".to_owned()], vec!["orders".to_owned()]));
    }

    // selected by no name or an adapter's, the journey is passed over
    for argv in [
        &[][..],
        &["intent"][..],
        &["--facts", "intent"][..],
        &["--build", "--target", "omnia"][..],
    ] {
        let (journeys, cases) = split(argv).expect("the other cases run");
        assert_eq!((journeys, cases), (Vec::new(), vec!["orders".to_owned()]), "{argv:?}");
    }

    // named, it is refused
    for argv in [&["order-export"][..], &["--build", "--target", "omnia", "order-export"][..]] {
        let refusal = split(argv).expect_err("the journey is named");
        assert!(refusal.contains("runs under `--build` through `node`"), "{argv:?}: {refusal}");
    }
}

// A source's rank reaches the `[[source]]` table either config is written
// with: the staged project's `emery.toml` and a journey's change file.
#[test]
fn source_rank() {
    let ranked =
        case("[[source]]\nadapter = \"intent\"\ndescription = \"say \\\"hi\\\"\"\nrank = 2\n")
            .expect("a ranked source");
    let table = source_table(&ranked.sources[0], "eval:intent@0.12.0");
    assert_eq!(
        table,
        "[[source]]\nname = \"intent\"\nadapter = \"eval:intent@0.12.0\"\n\
         description = \"say \\\"hi\\\"\"\nrank = 2\n\n"
    );

    let tree = case("[[source]]\nname = \"note\"\nadapter = \"documentation\"\nfixture = \"n\"\n")
        .expect("a source over a tree");
    let table = source_table(&tree.sources[0], "eval:documentation@0.12.0");
    assert!(table.contains("path = \"note/\"\n") && !table.contains("rank"), "{table}");
}

#[test]
fn probe_strict() {
    let held = probed(true, r#"{"checks": [{"name": "a", "held": true, "observed": 1}]}"#, "")
        .expect("one check");
    assert_eq!(
        (held.checks.len(), held.checks[0].held, held.checks[0].observed.as_str()),
        (1, true, "1")
    );

    let refusal = |succeeded: bool, stdout: &str| {
        probed(succeeded, stdout, "the last line").expect_err("the probe judged nothing")
    };
    assert_eq!(refusal(true, "{}"), "the probe printed no `checks` array");
    assert_eq!(refusal(true, r#"{"checks": []}"#), "the probe judged no check");
    assert_eq!(refusal(true, r#"{"checks": [{"name": "a"}]}"#), "check `a` has no boolean `held`");
    assert_eq!(
        refusal(true, r#"{"checks": [{"name": "a", "held": "yes"}]}"#),
        "check `a` has no boolean `held`"
    );
    assert_eq!(refusal(true, r#"{"checks": [{"held": true}]}"#), "a check has no `name`");
    assert_eq!(refusal(true, r#"{"error": "no handler"}"#), "no handler");
    assert_eq!(refusal(true, "not json"), "the probe printed no JSON: the last line");
    assert_eq!(
        refusal(false, r#"{"checks": [{"name": "a", "held": true}]}"#),
        "the probe exited unsuccessfully: the last line",
        "whatever it printed"
    );
}

const CASE: &str = include_str!("../../cases/order-export/expected.toml");
const CSV: &str = r#"{"id": "REQ-001", "statement": "CSV."}"#;
const JSON_EXPORT: &str = r#"{"id": "REQ-002", "statement": "JSON."}"#;
const COUNTED: &str = r#"{"id": "REQ-002", "statement": "JSON with a count."}"#;
const PERMISSION: &str = r#"{"id": "REQ-003", "statement": "Only a permitted operator."}"#;
const ORDERS: &str = r#"{"id": "ADR-001", "decision": "Return an orders array."}"#;
const ORDER_COUNT: &str = r#"{"id": "ADR-001", "decision": "Add an integer orderCount."}"#;
const EXPORTED: &str = r#"{"id": "ADR-001", "context": "Formerly orderCount.", "decision": "Add an integer exportedCount."}"#;

struct Tree {
    path: PathBuf,
    seed: String,
}

impl Tree {
    fn new(name: &str) -> Self {
        let path = scratch(name, &[("src/orders/index.ts", "seed")]);
        git(&path, &["init", "--quiet", "--initial-branch=main"]).unwrap();
        git(&path, &["config", "core.logAllRefUpdates", "true"]).unwrap();
        Self::write(&path, &[CSV, JSON_EXPORT, PERMISSION], ORDERS);
        git(&path, &["commit", "--quiet", "-m", "Seed"]).unwrap();
        let seed = git(&path, &["rev-parse", "HEAD"]).unwrap();
        Self { path, seed }
    }

    fn write(path: &Path, requirements: &[&str], decision: &str) {
        let spec = path.join("spec");
        fs::create_dir_all(&spec).unwrap();
        fs::write(
            spec.join("spec.json"),
            format!(r#"{{"requirements":[{}]}}"#, requirements.join(",")),
        )
        .unwrap();
        fs::write(spec.join("design.json"), format!(r#"{{"decisions":[{decision}]}}"#)).unwrap();
        fs::write(spec.join("contracts.json"), r#"{"contracts":[]}"#).unwrap();
        git(path, &["add", "-A"]).unwrap();
    }

    fn candidate(
        &self, base: &str, requirements: &[&str], decision: &str, trailers: &str,
    ) -> String {
        fs::write(self.path.join("src/orders/index.ts"), decision).unwrap();
        Self::write(&self.path, requirements, decision);
        let tree = git(&self.path, &["write-tree"]).unwrap();
        git(&self.path, &["restore", "--source=HEAD", "--worktree", "--staged", "."]).unwrap();
        git(&self.path, &["commit-tree", &tree, "-p", base, "-m", &format!("Build\n\n{trailers}")])
            .unwrap()
    }

    fn publish(&self, commit: &str) {
        git(&self.path, &["update-ref", "refs/heads/emery/orders", commit]).unwrap();
    }
}

#[test]
fn oracle_reading() {
    let case = case(CASE).unwrap();
    let journey = case.journey.unwrap();
    let tree = Tree::new("oracle");
    let first = Oracle {
        amendment: &journey.first,
        previous: None,
    };
    let read = |requirements: &[&str], decision: &str| {
        let candidate = tree.candidate(&tree.seed, requirements, decision, "Emery-Proposal: first");
        first.read(&tree.path, &tree.seed, &candidate).unwrap().misses
    };
    let counted = [COUNTED, PERMISSION];
    assert_eq!(read(&counted, ORDER_COUNT), Vec::<String>::new());
    assert_eq!(
        read(&[JSON_EXPORT, PERMISSION], ORDER_COUNT),
        [
            "`REQ-002` did not change",
            "`REQ-002` states no export count in its statement or outcomes"
        ]
    );
    for kept in [PERMISSION.replace(": ", ":"), PERMISSION.replace("Only", "Not")] {
        assert_eq!(
            read(&[COUNTED, &kept], ORDER_COUNT),
            ["`REQ-003` is not carried byte for byte"]
        );
    }
    assert_eq!(
        read(&[COUNTED, PERMISSION, PERMISSION], ORDER_COUNT),
        ["`spec/spec.json`: duplicate `REQ-003`"]
    );
    assert_eq!(
        read(&[COUNTED, PERMISSION, r#"{"id":"REQ-004"}"#], ORDER_COUNT),
        ["unexpected `REQ-004`"]
    );
    let context = r#"{"id":"ADR-001","context":"orderCount","decision":"Return orders."}"#;
    assert_eq!(read(&counted, context), ["`ADR-001` does not name `orderCount`"]);
    let base = tree.candidate(&tree.seed, &counted, ORDER_COUNT, "Emery-Proposal: first");
    let rename = Oracle {
        amendment: &journey.second.as_ref().unwrap().amendment,
        previous: Some("orderCount"),
    };
    let both = EXPORTED.replace("Add an integer", "Replace orderCount with");
    let candidate = tree.candidate(&base, &counted, &both, "Emery-Proposal: second");
    assert_eq!(
        rename.read(&tree.path, &base, &candidate).unwrap().misses,
        ["`ADR-001` still names `orderCount`"]
    );
}

// The review `show change` printed for change 3: the proposal a build names
// is its `revision`, and the changes and base are the document's.
#[test]
fn proposal_misses() {
    let journey = case(CASE).unwrap().journey.unwrap();
    let mut review = json!({"revision":"one","document":{"change":3,"base":"seed","changes":[
        {"operation":"change","id":"ADR-001","old":{},"new":{}},
        {"operation":"retire","id":"REQ-001","old":{}},
        {"operation":"change","id":"REQ-002","old":{},"new":{},"scenarios":{"added":["SCN-002"]}}
    ]}});
    let decode = |v: &serde_json::Value, base| Staged::decode(3, v.to_string().as_bytes(), base);
    let staged = decode(&review, "seed").unwrap();
    assert_eq!(
        staged.approved,
        Approved {
            change: 3,
            proposal: "one".into()
        }
    );
    assert_eq!(staged.approved.build(), ["build", "--change", "3", "--proposal", "one"]);
    let read = |v: &serde_json::Value| decode(v, "seed").unwrap().misses(&journey.first);
    assert_eq!(read(&review), Vec::<String>::new());
    let duplicate = review["document"]["changes"][0].clone();
    review["document"]["changes"].as_array_mut().unwrap().push(duplicate);
    assert_eq!(read(&review), ["duplicate staged id `ADR-001`"]);
    review["document"]["changes"][3] = json!({"operation":"add","id":"REQ-004","new":{}});
    assert_eq!(read(&review), ["unexpected `add REQ-004`"]);
    assert!(decode(&review, "other").err().unwrap_or_default().contains("resolves against `seed`"));
    let mut bare = review.clone();
    bare.as_object_mut().unwrap().remove("document");
    assert!(decode(&bare, "seed").err().unwrap_or_default().contains("holds no document"));
    review["revision"] = json!("");
    assert!(decode(&review, "seed").err().unwrap_or_default().contains("names no proposal"));
}

fn approved() -> Approved {
    Approved {
        change: 1,
        proposal: "p".into(),
    }
}

const PASSED: &str = "INFO emery_sdk::target::verify: verified checks=2 unmet=0\n";
const FAILED: &str = "INFO emery_sdk::target::verify: verified checks=2 unmet=1\n";

fn trace(base: &str, first: &str, repair: Option<&str>) -> String {
    let mut log = format!(
        "INFO emery_engine::build: building proposal=p adapter=eval:node base={base} operations=1 keep=0\n\
        INFO emery_sdk::target: building proposal=p operations=1 keep=0 failures=0 scaffold=false\n\
        INFO emery_engine::build: committed candidate={first}\n\
        INFO emery_sdk::target::verify: verifying proposal=p\n"
    );
    if let Some(second) = repair {
        write!(log, "{FAILED}WARN emery_engine::build: the verdict did not pass; building once more from the base candidate={first} unmet=- `ADR-001`: `rename` failed\n  still orderCount\n\
            2026-12-15T01:02:01Z INFO emery_sdk::target: building proposal=p operations=1 keep=0 failures=1 scaffold=false\n\
            INFO emery_engine::build: committed candidate={second}\n\
            INFO emery_sdk::target::verify: verifying proposal=p\n").unwrap();
    }
    log
}

#[test]
fn attempts_read() {
    let log = trace("base", "aaaa", Some("bbbb"));
    let attempts = Attempts::read(&log);
    assert_eq!(attempts.count(), Some(2));
    assert_eq!(
        attempts.commits.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["aaaa", "bbbb"]
    );
    assert_eq!(attempts.errors, Vec::<String>::new());
    let repair = attempts.repair.unwrap();
    assert_eq!(repair.unmet, "- `ADR-001`: `rename` failed\n  still orderCount");
    assert_eq!(repair.handed, Some(1));
    let announced = log.split_once("2026-").unwrap().0;
    assert_eq!(Attempts::read(announced).count(), Some(1));
    assert_eq!(Attempts::read("refused before build").count(), None);
    for bad in [
        log.replace("failures=1", "failures=0"),
        log.replace("failures=1", "failures=2"),
        log.replace(FAILED, PASSED),
        log.replace("verifying proposal=p", "verifying proposal=other"),
        log.replace(" unmet=", " missing="),
        log.replace("candidate=aaaa unmet", "candidate=elsewhere unmet"),
        format!("{log}{announced}"),
    ] {
        assert!(!Attempts::read(&bad).errors.is_empty(), "{bad}");
    }
}

fn settings(root: &Path) -> Settings {
    let rung = Rung {
        timeout: 5,
        inactivity: 5,
    };
    Settings {
        root: root.to_owned(),
        emery: root.join("emery"),
        store: root.join("store"),
        wasm: std::collections::BTreeMap::new(),
        target: Target::Node,
        build: true,
        runs: 1,
        ladder: vec![rung],
        build_rung: rung,
        backend: Backend::Cursor,
        model: "scripted".to_owned(),
        rust_log: None,
        knobs: Vec::new(),
    }
}

const PASS: &str = r#"{"checks":[{"name":"count","held":true}]}"#;
const WRONG: &str = r#"{"checks":[{"name":"count","held":false}],"faults":["wrong-rename"]}"#;

impl Tree {
    fn observe(
        &self, round: &Round<'_>, stderr: &str, stdout: Option<serde_json::Value>, probe: &str,
    ) -> Observation {
        let before = Repository::read(&self.path, "orders");
        if let Some(out) = &stdout
            && out["outcome"] == "published"
        {
            self.publish(out["result"].as_str().unwrap());
        }
        let exit = i32::from(stdout.is_none());
        let stdout = stdout.map_or_default(|v| v.to_string());
        round.observe(&self.path, before, build_from(exit, &stdout, stderr), stderr, |_, _| {
            probed(true, probe, "")
        })
    }
}

fn published(base: &str, result: &str) -> serde_json::Value {
    json!({"outcome":"published", "change":1, "proposal":"p", "repository":".", "target":"orders",
        "branch":"emery/orders", "base":base, "result":result, "written":["src/orders/index.ts"]})
}

fn refusal(message: &str, code: &str) -> String {
    serde_json::to_string_pretty(&json!({"error":code,"message":message})).unwrap()
}

#[test]
fn control_misses() {
    let tree = Tree::new("control");
    let settings = settings(&tree.path);
    let journey = case(CASE).unwrap().journey.unwrap();
    let walk = Walk {
        settings: &settings,
        journey: &journey,
        rust_log: String::new(),
        dir: tree.path.clone(),
    };
    let staged = Staged {
        approved: approved(),
        base: tree.seed.clone(),
        changes: Vec::new(),
    };
    let round = Round {
        walk: &walk,
        seed: &tree.seed,
        staged: &staged,
        oracle: Oracle {
            amendment: &journey.first,
            previous: None,
        },
    };
    let commit =
        tree.candidate(&tree.seed, &[COUNTED, PERMISSION], ORDER_COUNT, "Emery-Proposal: p");
    let log = trace(&tree.seed, &commit, None) + PASSED;
    let mut run = tree.observe(&round, &log, Some(published(&tree.seed, &commit)), PASS);
    let grade = |run: &Observation| run.misses(&round, &Expect::Published);
    assert_eq!(grade(&run), Vec::<String>::new());
    run.build.exit = Some(1);
    assert_eq!(grade(&run), ["no successful publication matching the candidate and result ref"]);
    run.build.exit = Some(0);
    for (key, value) in [
        ("proposal", "other"),
        ("branch", "emery/other"),
        ("base", "other"),
        ("result", "other"),
        ("outcome", "already-published"),
    ] {
        run.build.envelope.as_mut().unwrap()[key] = json!(value);
        assert!(!grade(&run).is_empty(), "{key}");
        run.build.envelope = Some(published(&tree.seed, &commit));
    }
    run.build.envelope.as_mut().unwrap()["change"] = json!(2);
    assert_eq!(grade(&run), ["build `change` was 2, not 1"]);
    run.build.envelope = Some(published(&tree.seed, &commit));
    run.build.envelope.as_mut().unwrap()["written"] = json!(["spec/spec.json"]);
    assert_eq!(grade(&run), ["the build wrote spec/spec.json"]);
    run.build.envelope = Some(published(&tree.seed, &commit));
    run.candidates[0].probe = probed(true, WRONG, "");
    assert!(grade(&run).iter().any(|miss| miss.contains("did not hold")));
    run.candidates[0].probe = probed(true, PASS, "");
    git(&tree.path, &["update-ref", "refs/heads/stray", &commit]).unwrap();
    run.after = Repository::read(&tree.path, "orders");
    assert!(grade(&run)[0].contains("exactly one update"));
    git(&tree.path, &["update-ref", "-d", "refs/heads/stray"]).unwrap();
    run.after = Repository::read(&tree.path, "orders");
    let details = run.candidates[0].details.as_mut().unwrap();
    details.parents.push_str(" second-parent");
    details.implementation.push("package-lock.json".into());
    details.spec.pop();
    let misses = grade(&run);
    assert!(misses.iter().any(|miss| miss.contains("parents")));
    assert!(misses.iter().any(|miss| miss.contains("package-lock")));
    assert!(misses.iter().any(|miss| miss.contains("`spec/` changes")));
}

#[test]
fn arm_misses() {
    let tree = Tree::new("arm");
    let settings = settings(&tree.path);
    let journey = case(CASE).unwrap().journey.unwrap();
    let walk = Walk {
        settings: &settings,
        journey: &journey,
        rust_log: String::new(),
        dir: tree.path.clone(),
    };
    let staged = Staged {
        approved: approved(),
        base: tree.seed.clone(),
        changes: Vec::new(),
    };
    let round = Round {
        walk: &walk,
        seed: &tree.seed,
        staged: &staged,
        oracle: Oracle {
            amendment: &journey.first,
            previous: None,
        },
    };
    let commit =
        tree.candidate(&tree.seed, &[COUNTED, PERMISSION], ORDER_COUNT, "Emery-Proposal: p");
    let log = trace(&tree.seed, &commit, None);
    let expected = Expect::Refused {
        arm: "csv-live".into(),
        names: vec!["REQ-001".into()],
    };
    let probe = WRONG.replace("wrong-rename", "csv-live");
    let message = format!("req-001: CSV still served\n\ncandidate `{commit}` in repository `.`");
    let mut run = tree.observe(&round, &(log + &refusal(&message, "bad_request")), None, &probe);
    assert_eq!(run.misses(&round, &expected), Vec::<String>::new());
    for code in ["bad_gateway", "server_error", "exhausted"] {
        run.build = build_from(1, "", &refusal(&message, code));
        assert!(run.misses(&round, &expected).iter().any(|miss| miss.contains(code)), "{code}");
    }
    run.build = build_from(1, "", &refusal(&message.replace("req-001", "req-002"), "bad_request"));
    assert_eq!(run.misses(&round, &expected), ["the refusal names none of REQ-001"]);
}

#[test]
fn repaired_publication() {
    let tree = Tree::new("repaired");
    let settings = settings(&tree.path);
    let journey = case(CASE).unwrap().journey.unwrap();
    let walk = Walk {
        settings: &settings,
        journey: &journey,
        rust_log: String::new(),
        dir: tree.path.clone(),
    };
    let staged = Staged {
        approved: approved(),
        base: tree.seed.clone(),
        changes: Vec::new(),
    };
    let round = Round {
        walk: &walk,
        seed: &tree.seed,
        staged: &staged,
        oracle: Oracle {
            amendment: &journey.first,
            previous: None,
        },
    };
    let candidate =
        |trailers| tree.candidate(&tree.seed, &[COUNTED, PERMISSION], ORDER_COUNT, trailers);
    let first = candidate("Emery-Proposal: p");
    let repaired = candidate("Emery-Proposal: p\nEmery-Attempt: 2");
    let log = trace(&tree.seed, &first, Some(&repaired)).replace("ADR-001", "REQ-002") + PASSED;
    let arm = Expect::Refused {
        arm: "both-off".into(),
        names: vec!["REQ-002".into()],
    };
    let before = Repository::read(&tree.path, "orders");
    tree.publish(&repaired);
    let build = build_from(0, &published(&tree.seed, &repaired).to_string(), &log);
    let wrong = WRONG.replace("wrong-rename", "both-off");
    let mut run = round.observe(&tree.path, before, build, &log, |commit, index| {
        let report = if commit == first {
            assert_eq!(index, Some(1));
            &wrong
        } else {
            assert_eq!((commit, index), (repaired.as_str(), None));
            PASS
        };
        probed(true, report, "")
    });
    assert_eq!(run.misses(&round, &Expect::Published), Vec::<String>::new());
    assert!(run.misses(&round, &arm).iter().any(|m| m.contains("probe did not find")));
    assert_eq!(run.summary(&arm), "repaired and published; fault did not persist");
    run.candidates[1].probe = probed(true, &wrong, "");
    assert_eq!(run.summary(&arm), "published despite failed probe");
    run.candidates[1].probe = probed(true, PASS, "");
    run.attempts = Attempts::read(&log.replace("failures=1", "failures=2"));
    assert!(run.misses(&round, &Expect::Published).iter().any(|m| m.contains("repair dispatch")));
}

// Replay the three commands over one proposal and a real result ref. Only
// the command replies, trace and probe reports are scripted.
#[test]
fn rename_retry() {
    let tree = Tree::new("rename");
    let settings = settings(&tree.path);
    let journey = case(CASE).unwrap().journey.unwrap();
    let walk = Walk {
        settings: &settings,
        journey: &journey,
        rust_log: String::new(),
        dir: tree.path.clone(),
    };
    let first =
        tree.candidate(&tree.seed, &[COUNTED, PERMISSION], ORDER_COUNT, "Emery-Proposal: previous");
    tree.publish(&first);
    let review = json!({"revision":"p","document":{"base":first,"changes":[
        {"operation":"change","id":"ADR-001","old":{},"new":{}}
    ]}});
    let staged = Staged::decode(1, review.to_string().as_bytes(), &first).unwrap();
    let amendment = &journey.second.as_ref().unwrap().amendment;
    assert_eq!(staged.misses(amendment), Vec::<String>::new());
    let round = Round {
        walk: &walk,
        seed: &tree.seed,
        staged: &staged,
        oracle: Oracle {
            amendment,
            previous: Some("orderCount"),
        },
    };
    let candidate = |trailers| tree.candidate(&first, &[COUNTED, PERMISSION], EXPORTED, trailers);
    let failed = candidate("Emery-Proposal: p");
    let repair = candidate("Emery-Proposal: p\nEmery-Attempt: 2");
    let log = trace(&first, &failed, Some(&repair)) + FAILED;
    let message = format!(
        "verification of proposal `p` failed:\n- `ADR-001`: wrong field\n\ncandidate `{repair}` in repository `.`, which repaired candidate `{failed}`"
    );
    let broken = Expect::RepairFailed {
        arm: "wrong-rename".into(),
        names: vec!["ADR-001".into()],
    };
    let mut run =
        tree.observe(&round, &(log.clone() + &refusal(&message, "verify-failed")), None, WRONG);
    assert_eq!(run.misses(&round, &broken), Vec::<String>::new());
    assert_eq!(run.summary(&broken), "fault persisted through repair: `verify-failed`");
    for bad in [
        log.strip_suffix(FAILED).unwrap().to_owned(),
        log.replace(" unmet=", " missing="),
        log.replace("failures=1", "failures=0"),
        log.replace(&repair, &failed),
        log.split_once("2026-").unwrap().0.to_owned(),
    ] {
        run.attempts = Attempts::read(&bad);
        assert!(!run.misses(&round, &broken).is_empty(), "{bad}");
    }
    run.attempts = Attempts::read(&log);
    run.build = build_from(1, "", &refusal(&message, "bad_request"));
    assert!(run.misses(&round, &broken).contains(&"unexpected refusal code `bad_request`".into()));
    run.build = build_from(1, "", &refusal(&message.replace(&failed, &first), "verify-failed"));
    assert!(run.misses(&round, &broken)[0].contains("repair started"));
    run.build = build_from(1, "", &refusal(&message, "verify-failed"));
    run.candidates[1].details.as_mut().unwrap().trailers.pop();
    assert!(run.misses(&round, &broken)[0].contains("Emery-Attempt"));

    let result = candidate("Emery-Proposal: p\nNote: retry");
    let mut retry = tree.observe(
        &round,
        &(trace(&first, &result, None) + PASSED),
        Some(published(&first, &result)),
        PASS,
    );
    assert_eq!(retry.misses(&round, &Expect::Published), Vec::<String>::new());
    retry.build.envelope.as_mut().unwrap()["proposal"] = json!("other");
    assert!(retry.misses(&round, &Expect::Published)[0].contains("proposal"));

    let mut envelope = published(&first, &result);
    envelope["outcome"] = json!("already-published");
    let mut rerun = tree.observe(&round, "", Some(envelope), PASS);
    let expected = Expect::AlreadyPublished { result };
    assert_eq!(rerun.misses(&round, &expected), Vec::<String>::new());
    rerun.build.exit = Some(1);
    assert_eq!(rerun.misses(&round, &expected), ["the command did not exit successfully"]);
    rerun.build.exit = Some(0);
    rerun.build.completions = completions(&timed("build", "ok", 1_000));
    assert_eq!(rerun.misses(&round, &expected), ["the rerun dispatched work"]);
    rerun.build.completions.clear();
    rerun.build.envelope.as_mut().unwrap()["proposal"] = json!("other");
    assert!(rerun.misses(&round, &expected)[0].contains("proposal"));
}
