use emery_sdk::spec::{Contract, Decision, Requirement, Scenario, Specification};
use emery_sdk::target::{Assignment, Item, Operation};
use omnia_sdk::ErrorKind;
use omnia_test::host::{Scratch, ScriptedModel};

use super::{
    BASE, Edit, File, NODE, correction, edit_files, files_under, numbered, passed,
    recorded_example, scratch, symlink, work, write_files,
};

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

// An added requirement with a recorded example: a model reads its
// scenarios, and the replay its code does not run yet is reported skipped.
#[tokio::test]
async fn unreplayed_example() {
    let project = orders_tree(EXPORTS);
    let mut assignment = Assignment {
        operations: vec![
            Operation::Add {
                id: "REQ-002".to_owned(),
            },
            Operation::Add {
                id: "CON-002".to_owned(),
            },
        ],
        ..order_export()
    };
    assignment.specification.contracts = vec![recorded_example("CON-002", "REQ-002")];

    NODE.unreplayed(&project, assignment, "CON-002").await;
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
// every check, refused `bad_request` by the adapter's check, with no write
// tool declared. Answers the refusal.
async fn verify_refused(project: &Scratch, assignment: Assignment) -> String {
    let model = ScriptedModel::answering([passed(&assignment).as_str()]);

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
