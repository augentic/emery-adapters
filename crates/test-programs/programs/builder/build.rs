//! Guest driver exercising a target adapter's `metadata` and `run` exports.

#![cfg(target_arch = "wasm32")]

use std::path::Path;

use emery_sdk::spec::{Contract, Decision, Requirement, Scenario, Specification};
use emery_sdk::target::capability::{self, Task};
use emery_sdk::target::{Assignment, Operation, Outcome, Report, Verdict};
use emery_sdk::{Standing, standing};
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

// One requirement under the `orders` stem, served at the route a contract
// fixes and its statement does not spell, a decision, and the contract, all
// added to a new target.
fn first() -> Assignment {
    Assignment {
        proposal: "proposal-1".to_owned(),
        base: "89abcdef0123456789abcdef0123456789abcdef".to_owned(),
        operations: ["REQ-001", "ADR-001", "CON-001"]
            .map(|id| Operation::Add { id: id.to_owned() })
            .into(),
        keep: Vec::new(),
        specification: Specification {
            requirements: vec![create()],
            decisions: vec![Decision {
                id: "ADR-001".to_owned(),
                title: "Order storage".to_owned(),
                context: "Orders outlive a request.".to_owned(),
                decision: "Orders are kept in the key-value store.".to_owned(),
                consequences: Vec::new(),
            }],
            contracts: vec![route_contract("CON-001", "REQ-001", "POST /orders")],
        },
    }
}

// A later proposal over the first build's commit, adding a read beside the
// create the tree already holds. It adds a contract, so it keeps the decision.
fn amended() -> Assignment {
    let mut specification = first().specification;
    specification.requirements.push(Requirement {
        id: "REQ-002".to_owned(),
        subject: "orders.read".to_owned(),
        statement: "Reads an order by its id.".to_owned(),
        scenarios: vec![order_scenario(
            "Read an order",
            "an order 42",
            "an order is read by its id",
        )],
    });
    specification.contracts.push(route_contract("CON-002", "REQ-002", "GET /orders/{id}"));
    Assignment {
        proposal: "proposal-2".to_owned(),
        base: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        operations: ["REQ-002", "CON-002"].map(|id| Operation::Add { id: id.to_owned() }).into(),
        keep: vec!["ADR-001".to_owned()],
        specification,
    }
}

fn create() -> Requirement {
    Requirement {
        id: "REQ-001".to_owned(),
        subject: "orders.create".to_owned(),
        statement: "Creates an order from at least one item in the body.".to_owned(),
        scenarios: vec![order_scenario("Place an order", "an item", "an order is placed with it")],
    }
}

fn order_scenario(name: &str, given: &str, when: &str) -> Scenario {
    Scenario {
        id: "SCN-001".to_owned(),
        name: name.to_owned(),
        given: vec![given.to_owned()],
        when: when.to_owned(),
        then: vec!["the order is answered".to_owned()],
    }
}

// The contract fixing `route` for `requirement`, spelled as the `omnia`
// adapter reads it.
fn route_contract(id: &str, requirement: &str, route: &str) -> Contract {
    Contract {
        id: id.to_owned(),
        name: format!("The route of {requirement}"),
        description: "The HTTP route the requirement is served at.".to_owned(),
        requirements: vec![requirement.to_owned()],
        content: format!("Route: {route}"),
    }
}
