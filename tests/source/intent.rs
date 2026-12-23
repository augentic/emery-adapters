use super::{ClaimKind, INTENT, Input, KEY, ScriptedModel, check_evidence, scratch, withdrawals};

const BRIEF: &str = "Let users reset passwords by email.";

// The engine's own output and the dot entries an editor or `git` leaves
// beside the brief are not files of the tree, so the tree is still one file.
#[tokio::test]
async fn intent() {
    let project = scratch();
    project.write("brief/intent.md", BRIEF);
    project.write("brief/.gitkeep", "");
    project.write(".DS_Store", "");
    project.write("spec.md", "# Spec");
    project.write("design.md", "# Design");
    project.write(".emery/store.json", "{}");

    let model = INTENT.extract(&project, 1).await;

    let turns = INTENT.prompted(&model, 1);
    assert!(turns[0].contains(BRIEF), "the brief read through the mount is the seam: {}", turns[0]);
    assert!(!turns[0].contains("# Spec"), "the projection is not the brief: {}", turns[0]);
}

#[tokio::test]
async fn not_one_file() {
    let empty = scratch();
    let model = INTENT.refused(&empty, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on an empty tree");

    let several = scratch();
    several.write("one.md", "first");
    several.write("two.md", "second");
    let model = INTENT.refused(&several, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a tree of several files");
}

// A brief that prescribes a technology: the requirement that names it is
// refused, and the answer that states the behaviour by role and carries the
// prescription as a `decision` is accepted, the decision reaching the
// evidence unanchored and without an id, over the tree and the value alike.
#[tokio::test]
async fn decision() {
    const DIRECTIVE: &str = "Publish each order event to Kafka.";
    let project = scratch();
    project.write("intent.md", DIRECTIVE);
    let named = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": DIRECTIVE },
            {
                "kind": "requirement",
                "id": "orders.publish-events",
                "statement": "Each order event is published to Kafka.",
            },
        ]
    })
    .to_string();
    let decided = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": DIRECTIVE },
            {
                "kind": "requirement",
                "id": "orders.publish-events",
                "statement": "Each order event is published to the outbound stream.",
            },
            { "kind": "decision", "decision": DIRECTIVE },
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&named, &decided, &decided]);

    let evidence = INTENT.accepted(Input::Workspace(&project), &model).await;
    check_evidence(&evidence);
    let inline = INTENT.accepted(Input::Value(DIRECTIVE), &model).await;
    check_evidence(&inline);
    model.assert_exhausted();

    INTENT.prompted(&model, 2);
    let exchanges = model.exchanges();
    let finding = exchanges[0].outcome.as_ref().expect_err("the statement naming it is refused");
    assert!(
        finding.contains("- claim 1: `statement` names the technology `kafka`;"),
        "the finding names the claim and the technology: {finding}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the decided answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "and over the value");
    for evidence in [&evidence, &inline] {
        let kinds: Vec<ClaimKind> = evidence.claims.iter().map(|claim| claim.kind).collect();
        assert_eq!(kinds, [ClaimKind::Intent, ClaimKind::Requirement, ClaimKind::Decision]);
        let decision = &evidence.claims[2];
        assert_eq!(
            decision.decision(),
            Some(DIRECTIVE),
            "the decision carries the directive verbatim"
        );
        assert_eq!(decision.id, None, "a decision carries no id");
        assert_eq!(decision.path, None, "an intent claim has no file");
    }
}

// A brief that withdraws a behaviour: the `retire` whose statement names
// the technology is refused, since the technology gate reaches the kind, and
// the answer that states the withdrawal by role beside a `decision` carrying
// the directive is accepted, the withdrawal reaching the evidence under the
// id of the behaviour withdrawn, with no requirement stating the negative,
// over the tree and the value alike.
#[tokio::test]
async fn retire() {
    const DIRECTIVE: &str = "Stop publishing order events to Kafka.";
    const WITHDRAWAL: &str = "Order events are no longer published to the outbound stream.";
    let project = scratch();
    project.write("intent.md", DIRECTIVE);
    let named = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": DIRECTIVE },
            {
                "kind": "retire",
                "id": "orders.publish-events",
                "statement": "Order events are no longer published to Kafka.",
            },
        ]
    })
    .to_string();
    let retired = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": DIRECTIVE },
            {
                "kind": "retire",
                "id": "orders.publish-events",
                "statement": WITHDRAWAL,
            },
            { "kind": "decision", "decision": DIRECTIVE },
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&named, &retired, &retired]);

    let evidence = INTENT.accepted(Input::Workspace(&project), &model).await;
    check_evidence(&evidence);
    let inline = INTENT.accepted(Input::Value(DIRECTIVE), &model).await;
    check_evidence(&inline);
    model.assert_exhausted();

    INTENT.prompted(&model, 2);
    let exchanges = model.exchanges();
    let finding = exchanges[0].outcome.as_ref().expect_err("the statement naming it is refused");
    assert!(
        finding.contains("- claim 1: `statement` names the technology `kafka`;"),
        "the finding names the claim and the technology: {finding}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the retired answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "and over the value");
    for evidence in [&evidence, &inline] {
        let kinds: Vec<ClaimKind> = evidence.claims.iter().map(|claim| claim.kind).collect();
        assert_eq!(kinds, [ClaimKind::Intent, ClaimKind::Retire, ClaimKind::Decision]);
        let retire = &evidence.claims[1];
        assert_eq!(
            retire.id.as_deref(),
            Some("orders.publish-events"),
            "the id names the behaviour withdrawn"
        );
        assert_eq!(retire.statement(), WITHDRAWAL, "the statement carries the withdrawal by role");
        assert_eq!(retire.path, None, "an intent claim has no file");
    }
}

// A brief that keeps behaviours: each kept behaviour reaches the evidence
// as a `requirement` still marked `keep-only`, over the tree and the value
// alike, so the engine reads the keep rather than a statement to adopt.
#[tokio::test]
async fn keep() {
    const DIRECTIVE: &str = "Keep JSON export and its authorization.";
    let project = scratch();
    project.write("intent.md", DIRECTIVE);
    let kept = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": DIRECTIVE },
            {
                "kind": "requirement",
                "id": "orders.json-export",
                "statement": "The JSON order export stays as it is.",
                "keep-only": true,
            },
            {
                "kind": "requirement",
                "id": "orders.json-export-authorization",
                "statement": "The authorization of the JSON order export stays as it is.",
                "keep-only": true,
            },
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&kept, &kept]);

    let evidence = INTENT.accepted(Input::Workspace(&project), &model).await;
    check_evidence(&evidence);
    let inline = INTENT.accepted(Input::Value(DIRECTIVE), &model).await;
    check_evidence(&inline);
    model.assert_exhausted();

    for evidence in [&evidence, &inline] {
        let kept: Vec<(Option<&str>, Option<&serde_json::Value>)> = evidence
            .claims
            .iter()
            .filter(|claim| claim.kind == ClaimKind::Requirement)
            .map(|claim| (claim.id.as_deref(), claim.extras.get("keep-only")))
            .collect();
        let marked = Some(&serde_json::Value::Bool(true));
        assert_eq!(
            kept,
            [
                (Some("orders.json-export"), marked),
                (Some("orders.json-export-authorization"), marked),
            ],
            "each keep crosses the boundary marked"
        );
    }
}

// The engine's own reader judges the withdrawals, since an engine before
// augentic/emery#650 kept the same statement and read it as withdrawing the
// whole requirement.
#[tokio::test]
async fn scenario_withdrawal() {
    const SCENARIO: &str = "Withdraw REQ-017/SCN-004.";
    const DECISION: &str = "Withdraw ADR-009; see REQ-017/SCN-004.";
    let brief = format!("{SCENARIO} {DECISION}");
    let project = scratch();
    project.write("intent.md", &brief);
    let withdrawn = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": brief },
            { "kind": "retire", "id": "orders.export-csv", "statement": SCENARIO },
            { "kind": "retire", "id": "orders.export-csv-layout", "statement": DECISION },
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&withdrawn, &withdrawn]);

    let evidence = INTENT.accepted(Input::Workspace(&project), &model).await;
    check_evidence(&evidence);
    let inline = INTENT.accepted(Input::Value(&brief), &model).await;
    check_evidence(&inline);
    model.assert_exhausted();

    INTENT.prompted(&model, 1);
    for evidence in [&evidence, &inline] {
        let kinds: Vec<ClaimKind> = evidence.claims.iter().map(|claim| claim.kind).collect();
        assert_eq!(kinds, [ClaimKind::Intent, ClaimKind::Retire, ClaimKind::Retire]);
        assert_eq!(evidence.claims[0].statement(), brief, "the brief is echoed whole");
        assert_eq!(
            withdrawals(evidence),
            [
                ("orders.export-csv", SCENARIO.to_owned(), vec!["REQ-017/SCN-004".to_owned()]),
                ("orders.export-csv-layout", DECISION.to_owned(), vec!["ADR-009".to_owned()]),
            ],
            "each withdrawal names its one record, the cited scenario no second target"
        );
        assert!(
            evidence.claims.iter().all(|claim| claim.path.is_none()),
            "an intent claim has no file"
        );
    }
}

#[tokio::test]
async fn route_replacement() {
    const ROUTES: &str = "Replace ADR-006: the only order export route is GET /orders/export/json.";
    const REVISED: &str = "An authorized operator can download their visible orders as JSON only.";
    const KEPT: &str = "Keep the existing authorization rules for order export.";
    let brief = format!("{ROUTES} {REVISED} {KEPT}");
    let project = scratch();
    project.write("intent.md", &brief);
    let replaced = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": brief },
            { "kind": "decision", "decision": ROUTES },
            { "kind": "requirement", "id": "orders.export", "statement": REVISED },
            {
                "kind": "requirement",
                "id": "orders.export-authorization",
                "statement": "The authorization rules for order export stay as they are.",
                "keep-only": true,
            },
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&replaced, &replaced]);

    let evidence = INTENT.accepted(Input::Workspace(&project), &model).await;
    check_evidence(&evidence);
    let inline = INTENT.accepted(Input::Value(&brief), &model).await;
    check_evidence(&inline);
    model.assert_exhausted();

    INTENT.prompted(&model, 1);
    for evidence in [&evidence, &inline] {
        let kinds: Vec<ClaimKind> = evidence.claims.iter().map(|claim| claim.kind).collect();
        assert_eq!(
            kinds,
            [
                ClaimKind::Intent,
                ClaimKind::Decision,
                ClaimKind::Requirement,
                ClaimKind::Requirement
            ],
            "no endpoint, contract, or retirement is inferred from the replacement"
        );
        let decision = &evidence.claims[1];
        assert_eq!(decision.decision(), Some(ROUTES), "the replacement is carried verbatim");
        assert_eq!(decision.id, None, "a decision carries no id");
        assert!(!decision.extras.contains_key("route"), "the route is no extra");
        let marks: Vec<(Option<&str>, Option<&serde_json::Value>)> = evidence.claims[2..]
            .iter()
            .map(|claim| (claim.id.as_deref(), claim.extras.get("keep-only")))
            .collect();
        assert_eq!(
            marks,
            [
                (Some("orders.export"), None),
                (Some("orders.export-authorization"), Some(&serde_json::Value::Bool(true))),
            ],
            "the revised behaviour is unmarked and the keep marked"
        );
        assert_eq!(evidence.claims[2].statement(), REVISED, "the revision is the brief's own");
        assert!(
            evidence.claims.iter().all(|claim| claim.path.is_none()),
            "an intent claim has no file"
        );
    }
}

// An intent source is never legitimately empty.
#[tokio::test]
async fn empty_brief() {
    let project = scratch();
    project.write("intent.md", "\n\t \n");
    let model = INTENT.refused(&project, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a blank file");

    let none = scratch();
    let model = INTENT.refused(&none, Some("  \n"), ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a blank value");
}
