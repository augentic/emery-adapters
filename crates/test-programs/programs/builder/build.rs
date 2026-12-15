//! Guest driver exercising a target adapter's `metadata` and `run` exports.

#![cfg(target_arch = "wasm32")]

use std::path::Path;

use emery_sdk::target::capability::{self, Task};
use emery_sdk::target::{
    Assignment, Decision, Operation, Outcome, Report, Requirement, Scenario, Verdict,
};
use emery_sdk::{Standing, Trigger, standing};
use omnia_sdk::command::Response;
use test_programs::{ADAPTER, Arguments, WORKSPACE, check_version, failure};

omnia_sdk::command::export!(scenario);

async fn scenario() -> Response {
    let metadata = capability::metadata(ADAPTER);
    check_version(metadata.emery_version.as_deref());

    let args = Arguments::read();
    match &*args.slices() {
        [] => exercise(&[first()]).await,
        ["amended"] => exercise(&[first(), amended()]).await,
        ["scenario", json] => {
            let task: Task =
                serde_json::from_str(json).unwrap_or_else(|err| panic!("task JSON: {err}: {json}"));
            return match capability::run(ADAPTER, WORKSPACE, &task).await {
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
                Err(error) => failure(error),
            };
        }
        other => panic!("no argument, `amended`, or `scenario <task-json>`; got {other:?}"),
    }
    Response::success(Vec::new())
}

// The init, then each assignment built and verified in the engine's order.
async fn exercise(assignments: &[Assignment]) {
    assert_eq!(run(&Task::Init).await, Outcome::Initialised, "an init answers an initialised tree");

    for assignment in assignments {
        let task = Task::Build {
            assignment: assignment.clone(),
            failures: Vec::new(),
        };
        let outcome = run(&task).await;
        let Outcome::Built(report) = outcome else {
            panic!("a build answers a report, not {outcome}");
        };
        check_report(&report, assignment);

        let outcome = run(&Task::Verify(assignment.clone())).await;
        let Outcome::Verified(verdict) = outcome else {
            panic!("a verify answers a verdict, not {outcome}");
        };
        check_verdict(&verdict, assignment);
    }
}

async fn run(task: &Task) -> Outcome {
    capability::run(ADAPTER, WORKSPACE, task)
        .await
        .unwrap_or_else(|err| panic!("{task} over the lent workspace failed: {err}"))
}

fn check_report(report: &Report, assignment: &Assignment) {
    let findings = report.findings(assignment);
    assert!(findings.is_empty(), "report gate findings:\n{}", findings.join("\n"));
    for path in &report.written {
        assert_eq!(
            standing(Path::new(WORKSPACE), path).ok(),
            Some(Standing::File),
            "`{path}` is reported written and the tree holds it"
        );
    }
}

fn check_verdict(verdict: &Verdict, assignment: &Assignment) {
    let findings = verdict.findings(assignment);
    assert!(findings.is_empty(), "verdict gate findings:\n{}", findings.join("\n"));
    let unmet = verdict.unmet(assignment);
    assert!(unmet.is_empty(), "the scripted verdict meets the assignment:\n{}", unmet.join("\n"));
}

// One requirement under the `orders` stem, served at a typed route its
// statement does not spell, and the decision that governs it, both added to a
// new target.
fn first() -> Assignment {
    Assignment {
        proposal: "proposal-1".to_owned(),
        base: "89abcdef0123456789abcdef0123456789abcdef".to_owned(),
        operations: vec![
            Operation::Add {
                id: "REQ-001".to_owned(),
            },
            Operation::Add {
                id: "ADR-001".to_owned(),
            },
        ],
        keep: Vec::new(),
        requirements: vec![create()],
        decisions: vec![Decision {
            id: "ADR-001".to_owned(),
            title: "Order storage".to_owned(),
            requirements: vec!["REQ-001".to_owned()],
            context: "Orders outlive a request.".to_owned(),
            decision: "Orders are kept in the key-value store.".to_owned(),
        }],
    }
}

// A later proposal over the first build's commit, adding a read beside the
// create the tree already holds.
fn amended() -> Assignment {
    Assignment {
        proposal: "proposal-2".to_owned(),
        base: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        operations: vec![Operation::Add {
            id: "REQ-002".to_owned(),
        }],
        requirements: vec![
            create(),
            Requirement {
                id: "REQ-002".to_owned(),
                subject: "orders.read".to_owned(),
                statement: "Reads an order by its id.".to_owned(),
                trigger: Some(Trigger::http("GET /orders/{id}").expect("valid route")),
                scenarios: vec![Scenario {
                    given: vec!["an order 42".to_owned()],
                    when: "an order is read by its id".to_owned(),
                    then: "the order is answered".to_owned(),
                }],
            },
        ],
        ..first()
    }
}

fn create() -> Requirement {
    Requirement {
        id: "REQ-001".to_owned(),
        subject: "orders.create".to_owned(),
        statement: "Creates an order from at least one item in the body.".to_owned(),
        trigger: Some(Trigger::http("POST /orders").expect("valid route")),
        scenarios: vec![Scenario {
            given: vec!["an item".to_owned()],
            when: "an order is placed with it".to_owned(),
            then: "the order is answered".to_owned(),
        }],
    }
}
