use std::collections::BTreeMap;
use std::path::Path;

use emery_sdk::spec::{Contract, Decision, Requirement, Scenario, Specification};
use emery_sdk::target::{Assignment, Item, Operation};
use omnia_sdk::ErrorKind;
use omnia_test::host::{Scratch, ScriptedModel};

use super::support::toolchain::{NODE_COMPILE, NODE_INSTALL, NODE_TEST};
use super::{
    BASE, Edit, File, NODE, Provenance, Status, Toolchain, correction, edit_files, exit,
    files_under, numbered, passed, recorded_example, scratch, symlink, work, write_files,
};

// The verification's three steps passing, its test run reporting `ok` for
// every scenario test titled in a `test/**/*.test.ts` file of `project`.
pub fn passing(project: &Scratch) -> Toolchain {
    let titles = titles(project);
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    Toolchain::node_loop(&titles)
}

// Each `REQ-NNN SCN-NNN: ..` test title in a file `npm test` runs.
fn titles(project: &Scratch) -> Vec<String> {
    fn walk(dir: &Path, titles: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                walk(&path, titles);
            } else if path.to_string_lossy().ends_with(".test.ts") {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                for (at, _) in text.match_indices("test(\"REQ-") {
                    let title = &text[at + 6..];
                    if let Some(end) = title.find('"') {
                        titles.push(title[..end].to_owned());
                    }
                }
            }
        }
    }
    let mut titles = Vec::new();
    walk(&project.path().join("test"), &mut titles);
    titles
}

const TYPESCRIPT_REPORT: &str = r#"{"covered": ["REQ-001"], "written": ["src/orders/package.json", "src/orders/index.ts", "src/index.ts", "test/orders.test.ts"]}"#;
const TYPESCRIPT_FAILED: &str = r#"{"checks": [{"name": "REQ-001 orders.get-id.return-order", "obligation": "REQ-001", "command": "npm test", "status": "failed", "output": "1 failing: an order is returned by its id"}]}"#;

// The three root files the node target's initialisation scaffolds, as the crate
// embeds them.
const NODE_SEED: [(&str, &str); 3] = [
    (".gitignore", include_str!("../../adapters/node/seed/.gitignore")),
    ("package.json", include_str!("../../adapters/node/seed/package.json")),
    ("tsconfig.json", include_str!("../../adapters/node/seed/tsconfig.json")),
];

// The three root files are scaffolded by the initialisation, before the
// build's turn, and the build writes the stem's directory and its entry line
// beside them, reporting none of the root.
#[tokio::test]
async fn node() {
    let written = [
        File::new("src/orders/package.json", "{ \"name\": \"@app/orders\" }\n"),
        File::new("src/orders/index.ts", "export function getOrder() {}\n"),
        File::new("src/index.ts", "export * as orders from \"./orders/index.ts\";\n"),
        File::new("test/orders.test.ts", "import { test } from \"node:test\";\n"),
    ];
    let project = NODE.built(&work(), &written, &[], TYPESCRIPT_REPORT).await;

    for (path, content) in NODE_SEED {
        assert_eq!(
            project.read(path).as_deref(),
            Some(content.as_bytes()),
            "the tree holds `{path}` as the initialisation scaffolded it"
        );
    }
    assert_eq!(
        project.read("src/index.ts").as_deref(),
        Some("export * as orders from \"./orders/index.ts\";\n".as_bytes()),
        "the entry holds the stem's one line"
    );
}

// The initialisation scaffolds each root file the tree lacks and nothing over
// what it holds: a held manifest stands as it is, a link at a root path is
// left standing, and a tree initialised once is changed by nothing after.
#[tokio::test]
async fn init() {
    let project = scratch();
    project.write("package.json", "{ \"name\": \"held\" }\n");
    symlink("../outside", project.path().join(".gitignore")).expect("planting the link");

    NODE.init(&project).await.expect("init over the held tree");

    assert_eq!(
        project.read("tsconfig.json").as_deref(),
        Some(NODE_SEED[2].1.as_bytes()),
        "the file the tree lacked is scaffolded as the crate embeds it"
    );
    assert_eq!(
        project.read("package.json").as_deref(),
        Some(b"{ \"name\": \"held\" }\n".as_slice()),
        "a held manifest stands"
    );
    assert_eq!(
        std::fs::read_link(project.path().join(".gitignore")).expect("the link stands").to_str(),
        Some("../outside"),
        "a link at a root path is left standing"
    );
    assert_eq!(
        files_under(project.path()),
        ["package.json", "tsconfig.json"].map(str::to_owned).into()
    );

    NODE.init(&project).await.expect("init over the initialised tree");
    assert_eq!(
        files_under(project.path()),
        ["package.json", "tsconfig.json"].map(str::to_owned).into()
    );
}

#[tokio::test]
async fn verify() {
    let project = scratch();
    project.write("package.json", "{}");
    NODE.failed(&project, &work(), TYPESCRIPT_FAILED).await;
}

// The order-export handler as a tree holds it once CSV is retired.
const EXPORTS: &str = "\
// The two export routes the handler answers.
export const ROUTES = [
  \"/orders/export/json\",
];
";

const ORDERS_TEST: &str = "\
import { test } from \"node:test\";

test(\"REQ-002 SCN-001: the JSON export carries the visible orders and their count\", () => {});
test(\"REQ-002 SCN-002: the JSON export counts zero orders\", () => {});
test(\"REQ-003 SCN-001: a denied operator reads no orders\", () => {});
";

// The first build keeps `REQ-003`, which its tests must name by scenario too:
// a report covering it over a test titled otherwise gets one correction.
#[tokio::test]
async fn first_build() {
    let project = scratch();
    let assignment = Assignment {
        operations: Vec::new(),
        keep: vec!["REQ-003".to_owned()],
        ..order_export()
    };
    let report =
        r#"{"covered": ["REQ-003"], "written": ["src/orders/index.ts", "test/orders.test.ts"]}"#;
    let untitled = "test(\"REQ-003: deny the export before reading orders\", () => {});\n";
    let titled = "test(\"REQ-003 SCN-001: a denied operator reads no orders\", () => {});\n";
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [write_files(&[
                File::new("src/orders/index.ts", EXPORTS),
                File::new("test/orders.test.ts", untitled),
            ])],
        )
        .calling(1, [edit_files(&[Edit::new("test/orders.test.ts", untitled, titled)])]);

    NODE.build_assignment(&project, &model, assignment).await.expect("the titled test is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    let untested =
        "`REQ-003` scenario `SCN-001` has no test titled `REQ-003 SCN-001: <what it shows>`";
    assert!(correction.contains(untested), "the correction names the kept scenario: {correction}");
}

// An ADR-only build answers for the decision alone: the requirements it
// speaks to stand as they were, so their untitled tests draw no correction.
#[tokio::test]
async fn decision() {
    let project = orders_tree(EXPORTS);
    let old = Decision {
        decision: "Return a JSON object with an orders array.".to_owned(),
        ..count_decision()
    };
    let assignment = Assignment {
        operations: vec![Operation::Change {
            old: Item::Decision(old),
        }],
        ..order_export()
    };
    let edited = "export const COUNT = \"orderCount\";\n";
    let report = r#"{"covered": ["ADR-001"], "written": ["src/orders/index.ts"]}"#;
    let model = ScriptedModel::answering([report]).calling(
        0,
        [edit_files(&[Edit::new(
            "src/orders/index.ts",
            "// The two export routes the handler answers.\n",
            edited,
        )])],
    );

    let report =
        NODE.build_assignment(&project, &model, assignment).await.expect("the decision is built");
    model.assert_exhausted();

    assert_eq!(report.covered, ["ADR-001"]);
    assert!(
        model
            .exchanges()
            .iter()
            .all(|exchange| exchange.tool != "check" || exchange.outcome.is_ok()),
        "no candidate is refused"
    );
}

// A verification over a tree lacking a scenario's test is refused, however
// green its checks.
#[tokio::test]
async fn verify_untested() {
    let project = orders_tree(EXPORTS);
    project.write(
        "test/orders.test.ts",
        ORDERS_TEST.replace("REQ-002 SCN-002: the JSON export counts zero orders", "zero"),
    );
    let assignment = Assignment {
        operations: vec![Operation::Change {
            old: Item::Requirement(json_export(vec![scenario("they receive their orders")])),
        }],
        ..order_export()
    };

    let error = verify_refused(&project, assignment).await;
    let untested =
        "`REQ-002` scenario `SCN-002` has no test titled `REQ-002 SCN-002: <what it shows>`";
    assert!(error.contains(untested), "the refusal names the untested scenario: {error}");
}

// A scenario named in a comment, or titled in a file `npm test` never runs,
// has no test: the verification is refused as over a tree lacking it.
#[tokio::test]
async fn verify_unrun() {
    let project = orders_tree(EXPORTS);
    project.write(
        "test/orders.test.ts",
        ORDERS_TEST.replace(
            "test(\"REQ-002 SCN-002: the JSON export counts zero orders\", () => {});",
            "// REQ-002 SCN-002: the JSON export counts zero orders",
        ),
    );
    project.write("test/counts.ts", "test(\"REQ-002 SCN-002: counted elsewhere\", () => {});\n");
    let assignment = Assignment {
        operations: vec![Operation::Change {
            old: Item::Requirement(json_export(vec![scenario("they receive their orders")])),
        }],
        ..order_export()
    };

    let error = verify_refused(&project, assignment).await;
    let untested =
        "`REQ-002` scenario `SCN-002` has no test titled `REQ-002 SCN-002: <what it shows>`";
    assert!(error.contains(untested), "the refusal names the unrun scenario: {error}");
}

// A contract edit keeps the requirement the contract applies to and every
// decision, and judges each kept scenario against the contract. The kept
// scenarios are `SCN-002` and `SCN-004`, left after earlier withdrawals, so
// a test titled by a scenario's place in its requirement is no test of it.
#[tokio::test]
async fn contract_checks() {
    let project = scratch();
    project.write("src/orders/index.ts", EXPORTS);
    project.write(
        "test/orders.test.ts",
        "import { test } from \"node:test\";\n\n\
         test(\"REQ-002 SCN-002: the JSON export carries the visible orders and their count\", \
         () => {});\n\
         test(\"REQ-002 SCN-004: the JSON export counts zero orders\", () => {});\n",
    );
    let mut assignment = order_export();
    let scenarios = &mut assignment.specification.requirements[0].scenarios;
    scenarios[0].id = "SCN-002".to_owned();
    scenarios[1].id = "SCN-004".to_owned();
    assignment.specification.contracts =
        vec![export_response("An object with an `orders` array and an integer `orderCount`.")];
    assignment.operations = vec![Operation::Change {
        old: Item::Contract(export_response("An object with an `orders` array.")),
    }];
    assignment.keep = vec!["REQ-002".to_owned(), "ADR-001".to_owned()];

    NODE.contract_checked(&project, assignment, "CON-001").await;
}

// Two recorded examples of the JSON export replayed against the application
// its module registers, beside its scenarios' passing tests, whose
// assertions a model still reads. A wrong count fails its own replay alone,
// though the candidate's tests still pass.
#[tokio::test]
async fn recorded_examples() {
    let project = orders_tree(EXPORTS);
    project.write("src/index.ts", "export * as orders from \"./orders/index.ts\";\n");
    let assignment = with_examples(
        Assignment {
            operations: vec![Operation::Add {
                id: "REQ-002".to_owned(),
            }],
            ..order_export()
        },
        &[("CON-010", "REQ-002", TWO_ORDERS), ("CON-011", "REQ-002", NO_ORDERS)],
    );
    let answered = |count: u32| {
        [
            responded(
                200,
                &[("content-type", "application/json; charset=utf-8")],
                Some(&format!(
                    r#"{{"orders": [{{"id": "a"}}, {{"id": "b"}}], "orderCount": {count}}}"#
                )),
            ),
            responded(200, &[], Some(r#"{"orders": [], "orderCount": 0}"#)),
        ]
    };
    let reading = passed(&assignment);

    // the candidate counts the two orders
    let toolchain = replayed(&project, &assignment, &answered(2));
    let model = ScriptedModel::answering([reading.as_str()]);
    let verdict = NODE
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("the verdict is an answer");
    model.assert_exhausted();

    assert_eq!(verdict.unmet(&assignment), Vec::<String>::new(), "the verdict passes");
    assert_eq!(
        super::replays(&verdict),
        [
            ("CON-010", Status::Passed, Provenance::Code, "observed as recorded"),
            ("CON-011", Status::Passed, Provenance::Code, "observed as recorded"),
        ]
    );
    let ordinary: Vec<_> = verdict.checks.iter().filter(|check| check.example.is_none()).collect();
    assert!(
        ordinary.len() == 2
            && ordinary.iter().all(
                |check| check.provenance == Provenance::Model && check.status == Status::Passed
            ),
        "a model read each passing test's assertion: {ordinary:?}"
    );
    for check in verdict.checks.iter().filter(|check| check.example.is_some()) {
        assert!(
            check.command.starts_with("node node_modules/.emery-replay/replay.mjs {"),
            "the replay names the driver's command: {}",
            check.command
        );
    }
    let seen = model.seen();
    NODE.assert_turn(&seen[0], "verify.md");
    for judged in assignment.judged() {
        assert_eq!(
            seen[0].messages[0].contains(&judged.to_string()),
            judged.example.is_none(),
            "the brief lists {judged} only where it is no replay"
        );
    }
    assert_eq!(
        project.read("node_modules/.emery-replay/replay.mjs").as_deref(),
        Some(include_bytes!("../../adapters/node/replay/replay.mjs").as_slice()),
        "the driver is written beneath the ignored `node_modules/`"
    );

    // the candidate counts one order too many, and its tests still pass
    let toolchain = replayed(&project, &assignment, &answered(3));
    let model = ScriptedModel::answering([reading.as_str()]);
    let verdict = NODE
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("a failed verdict is an answer");
    model.assert_exhausted();

    assert_eq!(
        super::replays(&verdict),
        [
            (
                "CON-010",
                Status::Failed,
                Provenance::Code,
                r#"response body: expected {"orderCount":2,"orders":[{"id":"a"},{"id":"b"}]}, observed {"orderCount":3,"orders":[{"id":"a"},{"id":"b"}]}"#
            ),
            ("CON-011", Status::Passed, Provenance::Code, "observed as recorded"),
        ]
    );
    let unmet = verdict.unmet(&assignment);
    assert!(
        matches!(unmet.as_slice(), [line] if line.contains("CON-010")),
        "the wrong count's replay alone is unmet: {unmet:?}"
    );
}

// Replays the layout cannot reach, or whose run answers no observation, are
// skipped with their reason and leave the verdict unmet: an example seeding a
// store, a message delivered, an example recording upstream replies beside a
// seeded store, whose skip names the upstream replies, and a kept
// requirement's example whose tree registers nothing on an application.
#[tokio::test]
async fn replay_unavailable() {
    let project = orders_tree(EXPORTS);
    project.write("src/index.ts", "export * as orders from \"./orders/index.ts\";\n");
    let assignment = with_examples(
        Assignment {
            operations: vec![Operation::Add {
                id: "REQ-002".to_owned(),
            }],
            keep: vec!["REQ-003".to_owned()],
            ..order_export()
        },
        &[
            ("CON-012", "REQ-002", SEEDED_ORDERS),
            ("CON-013", "REQ-002", PLACED_MESSAGE),
            ("CON-015", "REQ-002", UPSTREAM_ORDERS),
            ("CON-014", "REQ-003", DENIED),
        ],
    );
    let unregistered =
        r#"{"unavailable": "no module the entry exports registers on an application"}"#;
    let denied = super::stimulus(&assignment.specification.contracts[3]);
    let argv = replay_argv(&denied);
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    let toolchain = passing(&project).answering(&argv, exit(0, unregistered, ""));
    let model = ScriptedModel::answering([passed(&assignment).as_str()]);

    let verdict = NODE
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("an unmet verdict is an answer");
    model.assert_exhausted();

    let replayed = super::replays(&verdict);
    assert_eq!(
        replayed.iter().map(|(id, status, by, _)| (*id, *status, *by)).collect::<Vec<_>>(),
        [
            ("CON-012", Status::Skipped, Provenance::Code),
            ("CON-013", Status::Skipped, Provenance::Code),
            ("CON-015", Status::Skipped, Provenance::Code),
            ("CON-014", Status::Skipped, Provenance::Code),
        ]
    );
    for ((_, _, _, output), reason) in replayed.iter().zip([
        "the layout gives a replay no store to seed or read",
        "the layout gives a replay no consumer to deliver the example's message to",
        "the layout gives a replay no way to answer the service's upstream requests",
        "no module the entry exports registers on an application",
    ]) {
        assert!(output.contains(reason), "the skip says `{reason}`: {output}");
    }
    assert_eq!(verdict.unmet(&assignment).len(), 4, "each unrun replay is unmet");
}

// A tree that does not compile fails each scenario and skips each replay
// in code, so no model turn opens.
#[tokio::test]
async fn decided_failure() {
    let project = orders_tree(EXPORTS);
    let assignment = with_examples(
        Assignment {
            operations: vec![Operation::Add {
                id: "REQ-002".to_owned(),
            }],
            ..order_export()
        },
        &[("CON-010", "REQ-002", TWO_ORDERS)],
    );
    let unbuilt = "src/orders/index.ts(3,1): error TS2304: Cannot find name 'orders'.";
    let toolchain = Toolchain::new()
        .answering(&NODE_INSTALL, exit(0, "", ""))
        .answering(&NODE_COMPILE, exit(2, unbuilt, ""))
        .answering(&NODE_TEST, exit(1, "", ""));
    let model = ScriptedModel::default();

    let verdict = NODE
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("a failed verdict is an answer");

    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    let statuses: Vec<_> = verdict
        .checks
        .iter()
        .map(|check| {
            (check.scenario.as_deref(), check.example.as_deref(), check.status, check.provenance)
        })
        .collect();
    assert_eq!(
        statuses,
        [
            (Some("SCN-001"), None, Status::Failed, Provenance::Code),
            (Some("SCN-002"), None, Status::Failed, Provenance::Code),
            (None, Some("CON-010"), Status::Skipped, Provenance::Code),
        ]
    );
    assert!(
        verdict.checks.iter().all(|check| check.output.contains(unbuilt)),
        "each check carries the compiler's error: {:?}",
        verdict.checks
    );
}

// A request and a response whose JSON no JavaScript number holds exactly
// replay as recorded: the request's body sent as its exact text, a body
// that came back exact matching, one rounded failing, and one that is no
// JSON skipped rather than read as a string.
#[tokio::test]
async fn replay_fidelity() {
    let project = orders_tree(EXPORTS);
    project.write("src/index.ts", "export * as orders from \"./orders/index.ts\";\n");
    let assignment = with_examples(
        Assignment {
            operations: vec![Operation::Add {
                id: "REQ-002".to_owned(),
            }],
            ..order_export()
        },
        &[("CON-015", "REQ-002", PRICED), ("CON-016", "REQ-002", ACKNOWLEDGED)],
    );
    let argv = replay_argv(&super::stimulus(&assignment.specification.contracts[0]));
    assert!(
        argv[3].contains(r#""body-text":"{\"id\":9007199254740993,\"price\":1.0}""#),
        "the request's body reaches the driver as its exact text: {}",
        argv[3]
    );

    for (priced, status) in [
        (r#"{"id":9007199254740993,"price":1.0}"#, Status::Passed),
        (r#"{"id":9007199254740992,"price":1}"#, Status::Failed),
    ] {
        let answers = [responded(200, &[], Some(priced)), responded(200, &[], Some("ok"))];
        let toolchain = replayed(&project, &assignment, &answers);
        let model = ScriptedModel::answering([passed(&assignment).as_str()]);
        let verdict = NODE
            .verify_scripted(&project, &model, &toolchain, assignment.clone())
            .await
            .expect("the verdict is an answer");
        model.assert_exhausted();

        let replayed = super::replays(&verdict);
        assert_eq!(
            replayed.iter().map(|(id, status, by, _)| (*id, *status, *by)).collect::<Vec<_>>(),
            [("CON-015", status, Provenance::Code), ("CON-016", Status::Skipped, Provenance::Code)],
            "{replayed:?}"
        );
        assert!(
            replayed[1].3.contains("the response body is no JSON"),
            "an unquoted body is no JSON string: {}",
            replayed[1].3
        );
    }
}

// What the test run cannot show unambiguously fails in code: two tests
// titled for one scenario, one failing, and another scenario's test
// skipped; a cut run, though it shows each scenario's test passing, since
// the cut may hide a duplicate skipped or failed; and a command the host
// refuses.
#[tokio::test]
async fn ambiguous_tests() {
    let project = orders_tree(EXPORTS);
    let assignment = Assignment {
        operations: vec![Operation::Add {
            id: "REQ-002".to_owned(),
        }],
        ..order_export()
    };
    let duplicated = "ok 1 - REQ-002 SCN-001: counts the orders\nnot ok 2 - REQ-002 SCN-001: \
                      counts again\nok 3 - REQ-002 SCN-002: no orders # SKIP";
    let passing = "ok 1 - REQ-002 SCN-001: counts the orders\nok 2 - REQ-002 SCN-002: no orders";
    let refused = "the program `npm` is not admitted";
    let tested = |run| {
        Toolchain::new()
            .answering(&NODE_INSTALL, exit(0, "", ""))
            .answering(&NODE_COMPILE, exit(0, "", ""))
            .answering(&NODE_TEST, run)
    };
    let cases = [
        (
            tested(exit(1, duplicated, "")),
            [
                "not ok 2 - REQ-002 SCN-001: counts again",
                "ok 3 - REQ-002 SCN-002: no orders # SKIP",
            ],
        ),
        (
            tested(super::support::toolchain::truncated(exit(0, passing, ""))),
            ["the run's output was cut"; 2],
        ),
        (
            Toolchain::new()
                .refusing(&NODE_INSTALL, refused)
                .answering(&NODE_COMPILE, exit(0, "", ""))
                .answering(&NODE_TEST, exit(0, "", "")),
            [refused; 2],
        ),
    ];
    for (toolchain, reasons) in cases {
        let model = ScriptedModel::default();
        let verdict = NODE
            .verify_scripted(&project, &model, &toolchain, assignment.clone())
            .await
            .expect("a failed verdict is an answer");

        assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
        assert_eq!(
            verdict
                .checks
                .iter()
                .map(|check| (check.scenario.as_deref(), check.status, check.provenance))
                .collect::<Vec<_>>(),
            [
                (Some("SCN-001"), Status::Failed, Provenance::Code),
                (Some("SCN-002"), Status::Failed, Provenance::Code),
            ]
        );
        for (check, reason) in verdict.checks.iter().zip(reasons) {
            assert!(check.output.contains(reason), "the check says `{reason}`: {}", check.output);
        }
    }
}

// A header the response sent more than once has no one value: an example
// naming it is skipped rather than compared with one of them, while an
// example naming only other headers still compares, and the same header
// sent once compares as usual.
#[tokio::test]
async fn repeated_headers() {
    let project = orders_tree(EXPORTS);
    project.write("src/index.ts", "export * as orders from \"./orders/index.ts\";\n");
    let assignment = with_examples(
        Assignment {
            operations: vec![Operation::Add {
                id: "REQ-002".to_owned(),
            }],
            ..order_export()
        },
        &[("CON-017", "REQ-002", COOKIED), ("CON-018", "REQ-002", TYPED)],
    );
    let repeated = r#"{"observed": {"response": {"status": 200, "headers": {"content-type": "application/json"}, "repeated-headers": ["set-cookie"], "body-text": "{}"}}}"#;
    let single = r#"{"observed": {"response": {"status": 200, "headers": {"content-type": "application/json", "set-cookie": "b=2"}, "body-text": "{}"}}}"#;

    for (answer, cookied) in [(repeated, Status::Skipped), (single, Status::Passed)] {
        let toolchain = replayed(&project, &assignment, &[answer.to_owned(), answer.to_owned()]);
        let model = ScriptedModel::answering([passed(&assignment).as_str()]);
        let verdict = NODE
            .verify_scripted(&project, &model, &toolchain, assignment.clone())
            .await
            .expect("the verdict is an answer");
        model.assert_exhausted();

        let replayed = super::replays(&verdict);
        assert_eq!(
            replayed.iter().map(|(id, status, by, _)| (*id, *status, *by)).collect::<Vec<_>>(),
            [("CON-017", cookied, Provenance::Code), ("CON-018", Status::Passed, Provenance::Code)],
            "{replayed:?}"
        );
        if cookied == Status::Skipped {
            assert!(
                replayed[0].3.contains("sent the `set-cookie` header more than once"),
                "the skip names the repeated header: {}",
                replayed[0].3
            );
        }
    }
}

// A response setting one cookie.
const COOKIED: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/export/json"}},
 "then": {"response": {"status": 200, "headers": {"Set-Cookie": "b=2"}, "body": {}}}}"#;

// A response naming its content type alone.
const TYPED: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/export/json"}},
 "then": {"response": {"status": 200, "headers": {"Content-Type": "application/json"}, "body": {}}}}"#;

// A priced order posted, answered exactly.
const PRICED: &str = r#"{"when": {"request": {"method": "POST", "path": "/orders/export/json", "body": {"id": 9007199254740993, "price": 1.0}}},
 "then": {"response": {"status": 200, "body": {"id": 9007199254740993, "price": 1.0}}}}"#;

// A response whose body is the JSON string `ok`.
const ACKNOWLEDGED: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/export/json"}},
 "then": {"response": {"status": 200, "body": "ok"}}}"#;

// How long the adapter gives a command: two minutes for one replay, and
// fifteen for any other step.
pub fn timeout_ms(argv: &[String]) -> u32 {
    if argv.get(1).is_some_and(|program| program == "node") { 120_000 } else { 900_000 }
}

const TWO_ORDERS: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/export/json", "headers": {"X-Operator": "ada"}}},
 "then": {"response": {"status": 200, "headers": {"Content-Type": "application/json; charset=utf-8"}, "body": {"orders": [{"id": "a"}, {"id": "b"}], "orderCount": 2}}}}"#;

const NO_ORDERS: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/export/json", "headers": {"X-Operator": "bo"}}},
 "then": {"response": {"status": 200, "body": {"orders": [], "orderCount": 0}}}}"#;

const SEEDED_ORDERS: &str = r#"{"given": {"records": [{"store": "orders", "key": "ada", "value": [{"id": "a"}]}]},
 "when": {"request": {"method": "GET", "path": "/orders/export/json"}},
 "then": {"response": {"status": 200, "body": {"orders": [{"id": "a"}], "orderCount": 1}}}}"#;

const PLACED_MESSAGE: &str = r#"{"when": {"message": {"topic": "order-placed", "payload": {"id": "a"}}},
 "then": {"messages": []}}"#;

const UPSTREAM_ORDERS: &str = r#"{"given": {"records": [{"store": "operators", "key": "ada", "value": true}], "http": [{"method": "GET", "url": "https://orders.example.test/visible/ada", "response": {"status": 200, "body": [{"id": "a"}]}}]},
 "when": {"request": {"method": "GET", "path": "/orders/export/json", "headers": {"X-Operator": "ada"}}},
 "then": {"response": {"status": 200, "body": {"orders": [{"id": "a"}], "orderCount": 1}}}}"#;

const DENIED: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/export/json"}},
 "then": {"response": {"status": 403, "body": null}}}"#;

// `assignment` adding each recorded example `(id, requirement, json)`.
fn with_examples(mut assignment: Assignment, examples: &[(&str, &str, &str)]) -> Assignment {
    for &(id, requirement, example) in examples {
        assignment.specification.contracts.push(recorded_example(id, requirement, example));
        assignment.operations.push(Operation::Add { id: id.to_owned() });
    }
    assignment
}

// The driver's line for a response with `status`, `headers`, and the body's
// exact text.
fn responded(status: u16, headers: &[(&str, &str)], body: Option<&str>) -> String {
    let mut response = serde_json::json!({
        "status": status,
        "headers": headers.iter().copied().collect::<BTreeMap<&str, &str>>(),
    });
    if let Some(body) = body {
        response["body-text"] = serde_json::Value::String(body.to_owned());
    }
    serde_json::json!({ "observed": { "response": response } }).to_string()
}

// The command replaying `example`: its state and its stimulus alone, a
// request's body as its exact JSON text.
fn replay_argv(example: &emery_sdk::spec::Example) -> Vec<String> {
    let mut when = serde_json::json!(example.when);
    if let Some(request) = when.get_mut("request").and_then(serde_json::Value::as_object_mut)
        && let Some(body) = request.remove("body")
    {
        request.insert("body-text".to_owned(), serde_json::Value::String(body.to_string()));
    }
    let stimulus = serde_json::json!({ "given": example.given, "when": when });
    ["env", "node", "node_modules/.emery-replay/replay.mjs"]
        .map(str::to_owned)
        .into_iter()
        .chain([stimulus.to_string()])
        .collect()
}

// The checks over `project` passing, then each of `assignment`'s examples
// replayed answering `stdouts` in turn.
fn replayed(project: &Scratch, assignment: &Assignment, stdouts: &[String]) -> Toolchain {
    let mut toolchain = passing(project);
    let examples =
        assignment.specification.contracts.iter().filter(|contract| contract.is_example());
    for (contract, stdout) in examples.zip(stdouts) {
        let argv = replay_argv(&super::stimulus(contract));
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        toolchain = toolchain.answering(&argv, exit(0, stdout, ""));
    }
    toolchain
}

// A retired requirement whose route the tree still serves fails on the
// model's reading, which no code decision overrides.
#[tokio::test]
async fn retired_served() {
    let project = scratch();
    project.write("package.json", "{}");
    let mut work = work();
    work.retired = vec![Requirement {
        id: "REQ-009".to_owned(),
        subject: "orders.export-csv".to_owned(),
        statement: "An operator can download their orders as CSV.".to_owned(),
        scenarios: vec![scenario("they receive a CSV file")],
    }];

    NODE.retired_served(&project, &work, "REQ-009").await;
}

// The JSON export's response contract, applying to `REQ-002`, whose
// definition is `content`.
fn export_response(content: &str) -> Contract {
    Contract {
        id: "CON-001".to_owned(),
        name: "JSON order export response".to_owned(),
        description: "What the JSON export answers.".to_owned(),
        requirements: vec!["REQ-002".to_owned()],
        content: content.to_owned(),
    }
}

// One verify of `assignment` over `project` answering a verdict that passes
// every check code leaves, refused `bad_request` by the adapter's check, with
// no write tool declared. The test run shows no test of `REQ-002`'s
// `SCN-002`, so code fails it and the reading leaves it out. Answers the
// refusal.
async fn verify_refused(project: &Scratch, assignment: Assignment) -> String {
    let reading = super::reading_without(&assignment, &[("REQ-002", Some("SCN-002"))]);
    let model = ScriptedModel::answering([reading.as_str()]);

    let error = NODE
        .verify_assignment(project, &model, assignment)
        .await
        .expect_err("the adapter's check refuses the tree");
    model.assert_exhausted();

    assert_eq!(error.kind(), ErrorKind::BadRequest, "{error}");
    let seen = model.seen();
    assert_eq!(seen.len(), 1, "one verify turn");
    NODE.assert_turn(&seen[0], "verify.md");
    error.to_string()
}

// A tree holding the `orders` stem with `exports` as its module and the
// tests of the proposed JSON and permission scenarios.
fn orders_tree(exports: &str) -> Scratch {
    let project = scratch();
    project.write("src/orders/index.ts", exports);
    project.write("test/orders.test.ts", ORDERS_TEST);
    project
}

// The order-export proposal's whole specification: JSON with its count, the
// permission rule, and the decision naming the count. Each test sets the
// operations and kept records it builds.
fn order_export() -> Assignment {
    Assignment {
        proposal: "order-export".to_owned(),
        base: BASE.to_owned(),
        operations: Vec::new(),
        keep: Vec::new(),
        specification: Specification {
            requirements: vec![
                json_export(vec![
                    scenario("they receive their visible orders and their integer count"),
                    scenario("they receive no orders and a count of zero"),
                ]),
                Requirement {
                    id: "REQ-003".to_owned(),
                    subject: "orders.export-permission".to_owned(),
                    statement: "Only an operator with export permission may download an order \
                                export."
                        .to_owned(),
                    scenarios: vec![scenario(
                        "the request is denied without disclosing any orders",
                    )],
                },
            ],
            decisions: vec![count_decision()],
            contracts: Vec::new(),
        },
    }
}

fn json_export(scenarios: Vec<Scenario>) -> Requirement {
    numbered(Requirement {
        id: "REQ-002".to_owned(),
        subject: "orders.export-json".to_owned(),
        statement: "An authorized operator can download their visible orders as JSON.".to_owned(),
        scenarios,
    })
}

fn count_decision() -> Decision {
    Decision {
        id: "ADR-001".to_owned(),
        title: "JSON order export response".to_owned(),
        context: "Clients consume the orders included in a single export.".to_owned(),
        decision: "Return a JSON object with an orders array and an integer orderCount.".to_owned(),
        consequences: Vec::new(),
    }
}

fn scenario(then: &str) -> Scenario {
    Scenario {
        id: "SCN-001".to_owned(),
        name: "Download the export".to_owned(),
        given: vec!["an operator has export permission".to_owned()],
        when: "the operator downloads the export".to_owned(),
        then: vec![then.to_owned()],
    }
}
