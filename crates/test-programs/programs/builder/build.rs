//! Guest driver exercising a target adapter's `metadata` and `run` exports.

#![cfg(target_arch = "wasm32")]

use std::path::Path;

use emery_sdk::target::capability::{self, Task};
use emery_sdk::target::{
    DesignType, MergeRule, MergeStrategy, Outcome, Report, Requirement, Scenario, Slice, Verdict,
};
use emery_sdk::{Standing, Trigger, standing};
use omnia_sdk::command::{Failure, Format, Response};
use test_programs::{ADAPTER, WORKSPACE, arguments, check_version};

omnia_sdk::command::export!(scenario);

async fn scenario() -> Response {
    let metadata = capability::metadata(ADAPTER);
    check_version(metadata.emery_version.as_deref());

    let args = arguments();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => {
            assert_eq!(
                run(&Task::Init).await,
                Outcome::Initialised,
                "an init answers an initialised tree"
            );

            let slice = slice();
            let outcome = run(&Task::Build(slice.clone())).await;
            let Outcome::Built(report) = outcome else {
                panic!("a build answers a report, not {outcome}");
            };
            check_report(&report, &slice);

            let outcome = run(&Task::Verify).await;
            let Outcome::Verified(verdict) = outcome else {
                panic!("a verify answers a verdict, not {outcome}");
            };
            check_verdict(&verdict);
            Response::success(Vec::new())
        }
        ["serial"] => {
            assert_eq!(
                run(&Task::Init).await,
                Outcome::Initialised,
                "an init answers an initialised tree"
            );

            for slice in [first_serial_slice(), second_serial_slice()] {
                let outcome = run(&Task::Build(slice.clone())).await;
                let Outcome::Built(report) = outcome else {
                    panic!("a build answers a report, not {outcome}");
                };
                check_report(&report, &slice);
            }

            let outcome = run(&Task::Verify).await;
            let Outcome::Verified(verdict) = outcome else {
                panic!("a verify answers a verdict, not {outcome}");
            };
            check_verdict(&verdict);
            Response::success(Vec::new())
        }
        ["scenario", json] => {
            let task: Task =
                serde_json::from_str(json).unwrap_or_else(|err| panic!("task JSON: {err}: {json}"));
            match capability::run(ADAPTER, WORKSPACE, &task).await {
                Ok(outcome) => {
                    assert!(
                        outcome.answers(&task),
                        "`{task}` answered with mismatched outcome `{outcome}`"
                    );
                    let bytes = match outcome {
                        Outcome::Initialised => Vec::new(),
                        Outcome::Built(report) => {
                            serde_json::to_vec(&report).expect("report serialises")
                        }
                        Outcome::Verified(verdict) => {
                            serde_json::to_vec(&verdict).expect("verdict serialises")
                        }
                    };
                    Response::success(bytes)
                }
                Err(error) => {
                    let failure = Failure::from(error);
                    Response::failure(Format::Json.encode(&failure).bytes, failure.exit_code())
                }
            }
        }
        ["metadata", expected @ ..] => {
            let declared: Vec<String> = metadata
                .budget
                .map(|budget| format!("budget={budget}"))
                .into_iter()
                .chain(metadata.merge_rules.iter().map(format_rule))
                .collect();
            assert_eq!(
                declared, expected,
                "the budget and merge rules the metadata declares, in order"
            );
            Response::success(Vec::new())
        }
        other => {
            panic!(
                "no argument, `serial`, `scenario <task-json>`, or `metadata [budget=<n>] \
                 <glob>=<strategy>..`; got {other:?}"
            )
        }
    }
}

async fn run(task: &Task) -> Outcome {
    capability::run(ADAPTER, WORKSPACE, task)
        .await
        .unwrap_or_else(|err| panic!("{task} over the lent workspace failed: {err}"))
}

fn check_report(report: &Report, slice: &Slice) {
    let findings = report.findings(slice);
    assert!(findings.is_empty(), "report gate findings:\n{}", findings.join("\n"));
    for path in &report.written {
        assert_eq!(
            standing(Path::new(WORKSPACE), path).ok(),
            Some(Standing::File),
            "`{path}` is reported written and the tree holds it"
        );
    }
}

fn check_verdict(verdict: &Verdict) {
    let findings = verdict.findings();
    assert!(findings.is_empty(), "verdict gate findings:\n{}", findings.join("\n"));
    assert!(verdict.passed, "the scripted verdict passes");
}

fn format_rule(rule: &MergeRule) -> String {
    let strategy = match rule.strategy {
        MergeStrategy::Union => "union",
        MergeStrategy::Ours => "ours",
        MergeStrategy::Theirs => "theirs",
    };
    format!("{}={strategy}", rule.paths)
}

// One requirement under the `orders` stem, served at a typed route its
// statement does not spell.
fn slice() -> Slice {
    Slice {
        id: "SLICE-001".to_owned(),
        part: "PART-001".to_owned(),
        name: "orders".to_owned(),
        index: 1,
        count: 1,
        base: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        requirements: vec![Requirement {
            id: "REQ-001".to_owned(),
            subject: "orders.create".to_owned(),
            statement: vec!["Creates an order from at least one item in the body.".to_owned()],
            scenarios: vec![Scenario {
                name: "An order is created".to_owned(),
                given: vec!["an item".to_owned()],
                when: "an order is placed with it".to_owned(),
                then: "the order is answered".to_owned(),
                and: Vec::new(),
            }],
            trigger: Some(Trigger::http("POST /orders").expect("valid route")),
        }],
        types: vec![DesignType {
            key: "orders.Order".to_owned(),
            signature: "interface Order { id: string; items: string[] }".to_owned(),
        }],
        brief: vec!["Create an order from its items.".to_owned()],
        spec: "# Specification\n\n## Requirement: orders.create\n\nID: REQ-001\n\nPOST /orders \
               creates an order from at least one item in the body.\n"
            .to_owned(),
        design: "# Design\n\n## Type: orders.Order\n\nAn id and its items.\n".to_owned(),
        plan: "## Part: orders\n\nID: PART-001\nRequirements: REQ-001\nTypes: orders.Order\n\
               Depends on: none\n"
            .to_owned(),
    }
}

fn first_serial_slice() -> Slice {
    let mut slice = slice();
    slice.count = 2;
    slice
}

fn second_serial_slice() -> Slice {
    Slice {
        id: "SLICE-002".to_owned(),
        part: "PART-001".to_owned(),
        name: "orders".to_owned(),
        index: 2,
        count: 2,
        base: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        requirements: vec![Requirement {
            id: "REQ-002".to_owned(),
            subject: "orders.read".to_owned(),
            statement: vec!["Reads an order by its id.".to_owned()],
            scenarios: vec![Scenario {
                name: "An order is read".to_owned(),
                given: vec!["an order 42".to_owned()],
                when: "GET /orders/42 is called".to_owned(),
                then: "the order is answered".to_owned(),
                and: Vec::new(),
            }],
            trigger: Some(Trigger::http("GET /orders/{id}").expect("valid route")),
        }],
        types: Vec::new(),
        brief: vec!["Create and read an order.".to_owned()],
        spec: "# Specification\n\n## Requirement: orders.read\n\nID: REQ-002\n\nGET /orders/{id} \
               reads an order by its id.\n"
            .to_owned(),
        design: "# Design\n\n## Type: orders.Order\n\nAn id and its items.\n".to_owned(),
        plan: "## Part: orders\n\nID: PART-001\nRequirements: REQ-001, REQ-002\nTypes: \
               orders.Order\nDepends on: none\n"
            .to_owned(),
    }
}
