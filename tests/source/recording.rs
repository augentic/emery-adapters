use super::{
    Claim, ClaimKind, Evidence, Input, RECORDING, ScriptedModel, check_evidence, decision,
    declared, scratch, signature,
};

// The recording the example's source reads: the screen `items`, two
// scenarios a toolkit recorded and one live capture, its lines the anchors
// below cite.
const FIXTURE: &str = include_str!("../../examples/recording/recordings/items/behaviour.json");
const FILE: &str = "items/behaviour.json";

// A sign-in over several steps whose submit leaves the screen for the home
// page, and one refused on the screen.
const SIGN_IN: &str = include_str!("../../examples/recording/recordings/sign-in/behaviour.json");

// A screen reached after signing in as `lee4`: its own requests under a path
// holding the user's name, beside a session check sent on every page, a
// refresh sent as a page loads, and polling while the user types.
const NOTES: &str = include_str!("../../examples/recording/recordings/notes/behaviour.json");

// The hashes the recorder keeps of `lee4`: the value hash it compares values
// by and the exact hash of a masked name.
const USER_VALUE: &str = "e17b2dd037a5e7d5";
const USER_EXACT: &str = "c79aa74a99d9fa5e";

// The value hash of the plain word `notes`, a fixed segment of the path.
const WORD_VALUE: &str = "f1e5c871f93c58a7";

// The operation the fixture's first scenario records, anchored at the step
// that sent its request.
fn added() -> String {
    serde_json::json!({
        "claims": [
            {
                "kind": "requirement",
                "id": "items.add-item",
                "statement": "A user adds an item by entering its name.",
                "path": "items/behaviour.json#L282-L416",
            },
            {
                "kind": "criterion",
                "id": "items.add-item.added",
                "criterion": "Given the table \"Items\" shows 2 rows, when the user fills the \
                              textbox \"Name\" with a name and clicks the button \"Add item\", \
                              then the table shows one row more.",
                "path": "items/behaviour.json#L282-L416",
            },
        ]
    })
    .to_string()
}

// The worked example's operations, each cited at the steps that sent its
// requests, with a `contract` of the model's own copied from the lines it
// cites.
fn operations() -> String {
    let requirement = |id: &str, statement: &str, path: &str| serde_json::json!({ "kind": "requirement", "id": id, "statement": statement, "path": path });
    let criterion = |id: &str, criterion: &str, path: &str| serde_json::json!({ "kind": "criterion", "id": id, "criterion": criterion, "path": path });
    serde_json::json!({
        "claims": [
            requirement(
                "items.list-items",
                "Opening the screen lists the items in the workspace.",
                "items/behaviour.json#L25-L155",
            ),
            criterion(
                "items.list-items.listed",
                "Given the screen is not yet open, when the user opens `/items`, then the screen \
                 shows the table \"Items\" with the headers Name, Status, and Due.",
                "items/behaviour.json#L25-L155",
            ),
            requirement(
                "items.add-item",
                "A user adds an item by entering its name.",
                "items/behaviour.json#L282-L416",
            ),
            criterion(
                "items.add-item.added",
                "Given the table \"Items\" shows 2 rows, when the user fills the textbox \"Name\" \
                 with a name and clicks the button \"Add item\", then the table shows one row more \
                 and the text \"Item added.\" appears.",
                "items/behaviour.json#L282-L416",
            ),
            criterion(
                "items.add-item.saving-fails",
                "Given the table \"Items\" shows 2 rows, when the user fills the textbox \"Name\" \
                 with a name and clicks the button \"Add item\", then the table still shows 2 rows \
                 and the text \"The item could not be saved.\" appears.",
                "items/behaviour.json#L682-L816",
            ),
            requirement(
                "items.remove-item",
                "A user removes an item from the table.",
                "items/behaviour.json#L963-L1101",
            ),
            criterion(
                "items.remove-item.removed",
                "Given the table \"Items\" shows 2 rows, when the user clicks the unnamed button in \
                 its first row, then the table shows one row fewer and the text \"Item removed.\" \
                 appears.",
                "items/behaviour.json#L963-L1101",
            ),
            {
                "kind": "contract",
                "id": "items.saved-item",
                "path": "items/behaviour.json#L404-L414",
                "content": "\"method\": \"POST\",",
                "requirements": ["items.add-item"],
            },
        ]
    })
    .to_string()
}

// The same operation unanchored, as an inline value's answer must be.
fn unanchored() -> String {
    serde_json::json!({
        "claims": [{
            "kind": "requirement",
            "id": "items.add-item",
            "statement": "A user adds an item by entering its name.",
        }]
    })
    .to_string()
}

// Each `endpoint` claim's route, anchor, and synopsis, in the evidence's order.
fn routes(evidence: &Evidence) -> Vec<(&str, Option<&str>, Option<&str>)> {
    evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Endpoint)
        .map(|claim| {
            let route = claim.extra(Claim::ROUTE).expect("an endpoint carries its route");
            (route, claim.path.as_deref(), claim.synopsis.as_deref())
        })
        .collect()
}

// Each `contract` claim's id, anchor, requirements, and definition, in the
// evidence's order.
fn contracts(evidence: &Evidence) -> Vec<(&str, Option<&str>, Vec<&str>, &str)> {
    evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Contract)
        .map(|claim| {
            (
                claim.id.as_deref().expect("a contract carries its id"),
                claim.path.as_deref(),
                claim.requirements().expect("a contract lists its requirements"),
                claim.content().expect("a contract carries its definition"),
            )
        })
        .collect()
}

// The anchor of the `type` claim declaring `name`.
fn declared_at<'e>(evidence: &'e Evidence, name: &str) -> Option<&'e str> {
    let claim = evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Type)
        .find(|claim| claim.type_name() == Some(name))
        .unwrap_or_else(|| panic!("`{name}` is declared"));
    claim.path.as_deref()
}

// The notes recording with the user's name shown only the ways asked: typed
// into a field, as a masked control's name, or among the values the screen
// showed. `words` joins those values.
fn notes_holding(typed: bool, masked: bool, held: bool, words: &[&str]) -> String {
    let mut recording: serde_json::Value = serde_json::from_str(NOTES).expect("the fixture parses");
    let scenarios = recording["scenarios"].as_array_mut().expect("scenarios");
    for step in scenarios
        .iter_mut()
        .flat_map(|scenario| scenario["steps"].as_array_mut().expect("steps").iter_mut())
    {
        if !typed && step["action"]["value"]["exact_hash"] == USER_EXACT {
            step["action"]["value"] =
                serde_json::json!({ "kind": "placeholder", "placeholder": "username" });
        }
        if !masked {
            for control in step["controls"].as_array_mut().expect("controls") {
                control.as_object_mut().expect("a control").remove("name_hash");
            }
        }
    }
    let hashes = recording["value_hashes"].as_array_mut().expect("value hashes");
    if !held {
        hashes.retain(|hash| hash != USER_VALUE);
    }
    hashes.extend(words.iter().map(|word| serde_json::json!(word)));
    serde_json::to_string_pretty(&recording).expect("the recording serialises")
}

// The fixture past the inline budget, padded with hashes after its shapes,
// so no step, request, or shape moves off the lines it is anchored at.
fn oversized() -> String {
    let budget = usize::try_from(emery_sdk::INLINE_BYTES).expect("fits");
    let hash = |n: usize| format!("    \"{n:064x}\",\n");
    let count = budget / hash(0).len() + 1;
    let padding: String = (0..count).map(hash).collect();
    let list = "  \"value_hashes\": [\n";
    assert!(FIXTURE.contains(list), "the fixture lists its value hashes");
    FIXTURE.replacen(list, &format!("{list}{padding}"), 1)
}

// A recording within the inline budget is one seam, the file inlined whole:
// the brief names the screen's stem, the shell seen at every step once, and
// the anchor of each step that sent a request of its own on the screen, and
// none of the step that left it to load another page.
#[tokio::test]
async fn recording() {
    let project = scratch();
    project.write(FILE, FIXTURE);
    let model = ScriptedModel::answering([added()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    model.assert_exhausted();
    let seen = model.seen();
    assert_eq!(seen.len(), 1, "one recording within the budget is one turn");
    RECORDING.leads(&seen[0], "extract.md");
    assert!(model.lent()[0].is_some(), "the mount is lent to the turn");
    let turn = &seen[0].messages[0];
    for needle in [
        "The recording `items/behaviour.json` of the screen `items`.",
        "Ids lead with `items`, the screen's stem.",
        "On screen at every step of every scenario: navigation \"Main\"; link \"Home\"; link \
         \"Items\"; link \"Settings\"; button \"Account\".",
        "Scenario `b1/s01`: Add an item (recorded by behaviour-toolkit)",
        "1. open `/items` — anchor `items/behaviour.json#L25-L155`",
        "2. fill textbox \"Name\" with the value `{{item_name}}`\n",
        "3. click button \"Add item\" — anchor `items/behaviour.json#L282-L416`",
        "   requests: `POST /api/items` answered 201",
        "   requests: `POST /api/items` answered 500",
        "2. click the element at `tbody tr:first-child button.remove` — anchor \
         `items/behaviour.json#L963-L1101`",
        "3. click link \"Settings\" (leaves the screen's scope)\n",
        "   loads the page it reached: `GET /api/settings` answered 200\n",
        "### `items/behaviour.json` (",
    ] {
        assert!(turn.contains(needle), "the brief carries `{needle}`: {turn}");
    }
    let kinds: Vec<ClaimKind> = evidence
        .claims
        .iter()
        .map(|claim| claim.kind)
        .filter(|kind| matches!(kind, ClaimKind::Requirement | ClaimKind::Criterion))
        .collect();
    assert_eq!(kinds, [ClaimKind::Requirement, ClaimKind::Criterion], "the answer's claims");
}

// One `endpoint` per route the screen requested, in the order first
// requested, with every status it answered, anchored at its first request;
// the route loading the page a step left for is not the screen's.
#[tokio::test]
async fn endpoints() {
    let project = scratch();
    project.write(FILE, FIXTURE);
    let model = ScriptedModel::answering([added()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    assert_eq!(
        routes(&evidence),
        [
            (
                "GET /api/items",
                Some("items/behaviour.json#L143-L153"),
                Some("requested by the screen, answered 200"),
            ),
            (
                "POST /api/items",
                Some("items/behaviour.json#L404-L414"),
                Some("requested by the screen, answered 201, 500"),
            ),
            (
                "DELETE /api/items/{id}",
                Some("items/behaviour.json#L1084-L1099"),
                Some("requested by the screen, answered 204"),
            ),
        ]
    );
}

// One `type` per response body the screen received with fields, spelled
// from the recorded field names and anchored at the shape; a body with no
// fields and one loading the page a step left for state none.
#[tokio::test]
async fn types() {
    let project = scratch();
    project.write(FILE, FIXTURE);
    let model = ScriptedModel::answering([added()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    assert_eq!(
        declared(&evidence),
        ["GET /api/items 200", "POST /api/items 201", "POST /api/items 500"]
    );
    for (name, anchor) in [
        ("GET /api/items 200", "items/behaviour.json#L1190-L1234"),
        ("POST /api/items 201", "items/behaviour.json#L1251-L1276"),
        ("POST /api/items 500", "items/behaviour.json#L1277-L1292"),
    ] {
        assert_eq!(declared_at(&evidence, name), Some(anchor), "`{name}` at its shape");
    }
    assert_eq!(
        signature(&evidence, "GET /api/items 200"),
        "[\n  {\n    due?: string\n    id: string\n    name: string\n    status: string\n  }\n]"
    );
}

// One `contract` per route an operation sent, in the order first
// requested and anchored at its first request: the method and path, every
// status answered, and the fields of the body received with each, applying
// to the requirement whose claims cite a step that sent it. The model's own
// `contract` gives way, and the route loading the page a step left for
// states none.
#[tokio::test]
async fn requests() {
    let project = scratch();
    project.write(FILE, FIXTURE);
    let model = ScriptedModel::answering([operations()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    model.assert_exhausted();
    assert_eq!(
        contracts(&evidence),
        [
            (
                "items.request.get-api-items",
                Some("items/behaviour.json#L143-L153"),
                vec!["items.list-items"],
                "```text\nGET /api/items\n  answers 200 with [\n    {\n      due?: string\n      \
                 id: string\n      name: string\n      status: string\n    }\n  ]\n```",
            ),
            (
                "items.request.post-api-items",
                Some("items/behaviour.json#L404-L414"),
                vec!["items.add-item"],
                "```text\nPOST /api/items\n  answers 201 with {\n    id: string\n    name: \
                 string\n    status: string\n  }\n  answers 500 with {\n    message: string\n  \
                 }\n```",
            ),
            (
                "items.request.delete-api-items-id",
                Some("items/behaviour.json#L1084-L1099"),
                vec!["items.remove-item"],
                "```text\nDELETE /api/items/{id}\n  answers 204\n```",
            ),
        ]
    );
    let criteria = evidence.claims.iter().filter(|claim| claim.kind == ClaimKind::Criterion);
    assert_eq!(criteria.count(), 4, "the criteria stand beside the contracts");
}

// Two operations that sent one route share its `contract`, which lists the
// keys of its query; a route no claim cites states none.
#[tokio::test]
async fn shared_request() {
    let project = scratch();
    let queried = FIXTURE.replacen("\"query\": [],", "\"query\": [{ \"key\": \"page\" }],", 3);
    project.write(FILE, queried);
    let answer = serde_json::json!({
        "claims": [
            {
                "kind": "requirement",
                "id": "items.add-item",
                "statement": "A user adds an item by entering its name.",
                "path": "items/behaviour.json#L282-L416",
            },
            {
                "kind": "requirement",
                "id": "items.retry-item",
                "statement": "A user tries again to add an item.",
                "path": "items/behaviour.json#L682-L816",
            },
        ]
    });
    let model = ScriptedModel::answering([answer.to_string()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    let stated = contracts(&evidence);
    assert_eq!(stated.len(), 1, "no claim cites the steps that sent the other routes");
    let (id, _, requirements, content) = &stated[0];
    assert_eq!(*id, "items.request.post-api-items");
    assert_eq!(*requirements, ["items.add-item", "items.retry-item"]);
    assert!(content.contains("POST /api/items\n  query keys: page\n"), "{content}");
}

// A recording past the inline budget is cut by acting scenario: each seam
// carries its own scenario's steps and anchors alone, and the file is
// listed by path for the model to read through the mount.
#[tokio::test]
async fn scenarios() {
    let project = scratch();
    project.write(FILE, oversized());
    let model = ScriptedModel::answering([decision(), decision(), decision()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    model.assert_exhausted();
    let seen = model.seen();
    assert_eq!(seen.len(), 3, "one turn per acting scenario");
    assert!(model.lent().iter().all(Option::is_some), "the mount is lent to every turn");
    for (scenario, own, others) in [
        ("b1/s01", "#L282-L416", ["#L682-L816", "#L963-L1101"]),
        ("b1/s02", "#L682-L816", ["#L282-L416", "#L963-L1101"]),
        ("b2/s01", "#L963-L1101", ["#L282-L416", "#L682-L816"]),
    ] {
        let label =
            format!("Scenario `{scenario}` of the recording `items/behaviour.json` of the screen");
        let turns: Vec<&String> = seen
            .iter()
            .map(|request| &request.messages[0])
            .filter(|turn| turn.contains(&label))
            .collect();
        assert_eq!(turns.len(), 1, "`{scenario}` is one seam's alone");
        let turn = turns[0];
        assert!(turn.contains(own), "`{scenario}` carries its anchor: {turn}");
        for other in others {
            assert!(!turn.contains(other), "`{scenario}` carries no other anchor: {turn}");
        }
        assert!(!turn.contains("### `items/behaviour.json` ("), "past the budget: {turn}");
    }
    assert_eq!(routes(&evidence).len(), 3, "the endpoints are stated once across the seams");
}

// Two screens' recordings are two seams under two stems, and a route or
// body both recorded is stated once, anchored in the first file.
#[tokio::test]
async fn screens() {
    let project = scratch();
    project.write(FILE, FIXTURE);
    project.write(
        "orders/behaviour.json",
        FIXTURE.replacen("\"screen\": \"items\"", "\"screen\": \"orders\"", 1),
    );
    let model = ScriptedModel::answering([decision(), decision()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    let seen = model.seen();
    let turns: Vec<&String> = seen.iter().map(|request| &request.messages[0]).collect();
    for stem in ["items", "orders"] {
        let needle = format!("Ids lead with `{stem}`, the screen's stem.");
        let leading = turns.iter().filter(|turn| turn.contains(&needle)).count();
        assert_eq!(leading, 1, "`{stem}` leads one seam's ids");
    }
    let anchors: Vec<Option<&str>> = routes(&evidence).iter().map(|route| route.1).collect();
    assert_eq!(
        anchors,
        [
            Some("items/behaviour.json#L143-L153"),
            Some("items/behaviour.json#L404-L414"),
            Some("items/behaviour.json#L1084-L1099"),
        ]
    );
    assert_eq!(declared(&evidence).len(), 3, "a body both recorded is declared once");
}

// An inline recording is one seam with nothing to cite: the brief names no
// anchor, the adapter's `endpoint` and `type` claims are unanchored, and no
// claim ties an operation to a request for a `contract`.
#[tokio::test]
async fn inline() {
    let model = ScriptedModel::answering([unanchored()]);

    let evidence = RECORDING.accepted(Input::Value(FIXTURE), &model).await;

    check_evidence(&evidence);
    let seen = model.seen();
    assert_eq!(seen.len(), 1, "the value is one turn");
    assert!(model.lent()[0].is_none(), "an inline value lends nothing");
    let turn = &seen[0].messages[0];
    assert!(turn.contains("The inline recording of the screen `items`."), "labelled: {turn}");
    assert!(!turn.contains("anchor `"), "a value has no lines to cite: {turn}");
    assert_eq!(routes(&evidence).len(), 3, "the value's routes");
    assert_eq!(declared(&evidence).len(), 3, "the value's bodies");
    for claim in evidence
        .claims
        .iter()
        .filter(|claim| matches!(claim.kind, ClaimKind::Endpoint | ClaimKind::Type))
    {
        assert_eq!(claim.path, None, "a value has no file");
    }
    assert!(contracts(&evidence).is_empty(), "claims citing no step send no request");
}

// Nothing to read as a recording is refused before any turn: an empty
// tree, a tree of other JSON, and an inline value that is no recording.
#[tokio::test]
async fn not_a_recording() {
    let empty = scratch();
    let model = RECORDING.refused(&empty, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on an empty tree");

    let other = scratch();
    other.write("package.json", r#"{ "name": "items" }"#);
    other.write("notes.json", "not JSON");
    other.write("items/notes.md", "# Items");
    let model = RECORDING.refused(&other, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a tree of no recording");

    let model =
        RECORDING.refused(&empty, Some("Ship the orders API."), ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on prose");
}

// A recording this adapter cannot read is refused before any turn rather
// than left out: another version of the schema, one missing what the
// schema requires, and a `behaviour.json` that is no JSON.
#[tokio::test]
async fn unread_recording() {
    for (case, text) in [
        (
            "another version",
            FIXTURE.replacen("behaviour-recorder/behaviour@1", "behaviour-recorder/behaviour@2", 1),
        ),
        (
            "no scenarios",
            r#"{ "schema": "behaviour-recorder/behaviour@1", "screen": "items" }"#.to_owned(),
        ),
        ("no JSON", FIXTURE[..FIXTURE.len() / 2].to_owned()),
    ] {
        let project = scratch();
        project.write(FILE, text);
        let model = RECORDING.refused(&project, None, ScriptedModel::default()).await;
        assert!(model.seen().is_empty(), "no turn is spent on {case}");
    }
}

// The recording the format's page spells by hand is read: its requests, the
// body one received, and the step that sent the other, cited by its lines.
#[tokio::test]
async fn hand_written() {
    let page = include_str!("../../adapters/recording/README.md");
    let (_, fenced) = page.split_once("```json\n").expect("the page holds an example");
    let (example, _) = fenced.split_once("```").expect("the example is closed");
    let project = scratch();
    project.write(FILE, example);
    let answer = serde_json::json!({
        "claims": [{
            "kind": "requirement",
            "id": "items.add-item",
            "statement": "A user adds an item by entering its name.",
            "path": "items/behaviour.json#L34-L54",
        }]
    });
    let model = ScriptedModel::answering([answer.to_string()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    let routes: Vec<&str> = routes(&evidence).into_iter().map(|(route, ..)| route).collect();
    assert_eq!(routes, ["GET /api/items", "POST /api/items"]);
    assert_eq!(
        signature(&evidence, "GET /api/items 200"),
        "[\n  {\n    id: string\n    name: string\n  }\n]"
    );
    let contracts = contracts(&evidence);
    let [(_, _, requirements, definition)] = contracts.as_slice() else {
        panic!("the operation claimed owns one request");
    };
    assert_eq!(*requirements, ["items.add-item"]);
    assert_eq!(
        *definition,
        "```text\nPOST /api/items\n  sends {\n    name: string\n  }\n  answers 201\n```"
    );
}

// A recording none of whose steps sent a request of its own on the screen
// shows no operation, so it is refused before any turn.
#[tokio::test]
async fn no_operation() {
    let project = scratch();
    project.write(FILE, FIXTURE.replace("\"in_scope\": true", "\"in_scope\": false"));
    let model = RECORDING.refused(&project, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a recording of no operation");
}

// A sign-in over several steps, whose submit leaves the screen: the submit
// keeps its anchor, and the requirement cited at the first step alone still
// owns the request the submit sent. The session check sent on every page and
// what loads the page reached state no contract.
#[tokio::test]
async fn sign_in() {
    let project = scratch();
    project.write("sign-in/behaviour.json", SIGN_IN);
    let answer = serde_json::json!({
        "claims": [
            {
                "kind": "requirement",
                "id": "sign-in.sign-in",
                "statement": "A user signs in with a username and a password.",
                "path": "sign-in/behaviour.json#L25-L98",
            },
            {
                "kind": "criterion",
                "id": "sign-in.sign-in.signed-in",
                "criterion": "Given the screen is not yet open, when the user opens `/login`, fills \
                              the textbox \"Username\" with a name and the textbox \"Password\" \
                              with a value, and clicks the button \"Sign in\", then the screen \
                              shows the heading \"Home\".",
                "path": "sign-in/behaviour.json#L25-L98",
            },
            {
                "kind": "criterion",
                "id": "sign-in.sign-in.wrong-password",
                "criterion": "Given the textbox \"Username\" and the textbox \"Password\", when \
                              the user fills them and clicks the button \"Sign in\", then the \
                              text \"Wrong username or password.\" appears.",
                "path": "sign-in/behaviour.json#L459-L515",
            },
        ]
    });
    let model = ScriptedModel::answering([answer.to_string()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    model.assert_exhausted();
    let turn = &model.seen()[0].messages[0];
    for needle in [
        "4. click button \"Sign in\" (leaves the screen's scope) — anchor \
         `sign-in/behaviour.json#L195-L280`\n   now at `/`\n   requests: `POST /api/session` \
         answered 200\n   loads the page it reached: `GET /api/avatar/{value}` answered 200; \
         `GET /api/notifications` answered 200\n   background: `GET /api/me` answered 200\n",
        "4. click button \"Sign in\" — anchor `sign-in/behaviour.json#L459-L515`\n",
    ] {
        assert!(turn.contains(needle), "the brief carries `{needle}`: {turn}");
    }
    assert_eq!(
        contracts(&evidence),
        [(
            "sign-in.request.post-api-session",
            Some("sign-in/behaviour.json#L238-L248"),
            vec!["sign-in.sign-in"],
            "```text\nPOST /api/session\n  answers 200 with {\n    expires_at: string\n  }\n  \
             answers 401 with {\n    message: string\n  }\n```",
        )]
    );
}

// Requests repeated whatever the step did state no contract: a check sent on
// every page, a refresh sent as a page loads, and polling while the user
// types. A step that sent nothing else carries no anchor, and each operation
// owns the requests it sent of its own.
#[tokio::test]
async fn background() {
    let project = scratch();
    project.write("notes/behaviour.json", NOTES);
    let requirement = |id: &str, statement: &str, path: &str| serde_json::json!({ "kind": "requirement", "id": id, "statement": statement, "path": path });
    let answer = serde_json::json!({
        "claims": [
            requirement(
                "notes.list-notes",
                "Opening the screen lists the user's notes.",
                "notes/behaviour.json#L281-L464",
            ),
            requirement(
                "notes.add-note",
                "A user adds a note by entering its title.",
                "notes/behaviour.json#L606-L746",
            ),
            requirement(
                "notes.remove-note",
                "A user removes a note from the table.",
                "notes/behaviour.json#L1195-L1323",
            ),
        ]
    });
    let model = ScriptedModel::answering([answer.to_string()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    model.assert_exhausted();
    let turn = &model.seen()[0].messages[0];
    for needle in [
        "5. open `/notes` — anchor `notes/behaviour.json#L281-L464`\n   now at `/notes`\n   \
         requests: `GET /api/users/{value}/notes` answered 200\n   background: `GET /api/config` \
         answered 200; `POST /api/token/refresh` answered 200; `GET /api/me` answered 200; `GET \
         /api/avatar/{value}` answered 200; `GET /api/notifications` answered 200; `GET \
         /api/inbox/count` answered 200\n",
        "6. fill textbox \"Title\" with a value shaped `Aaa aaaa`\n   no request of its own\n   \
         background: `GET /api/inbox/count` answered 200; `GET /api/notifications` answered 200\n",
    ] {
        assert!(turn.contains(needle), "the brief carries `{needle}`: {turn}");
    }
    let stated: Vec<(&str, Option<&str>, Vec<&str>)> = contracts(&evidence)
        .into_iter()
        .map(|(id, anchor, requirements, _)| (id, anchor, requirements))
        .collect();
    assert_eq!(
        stated,
        [
            (
                "notes.request.get-api-users-value-notes",
                Some("notes/behaviour.json#L452-L462"),
                vec!["notes.list-notes"],
            ),
            (
                "notes.request.post-api-users-value-notes",
                Some("notes/behaviour.json#L723-L733"),
                vec!["notes.add-note"],
            ),
            (
                "notes.request.delete-api-notes-id",
                Some("notes/behaviour.json#L1302-L1310"),
                vec!["notes.remove-note"],
            ),
        ]
    );
}

// A path segment holding the user's own value is templated whichever way the
// recording shows the value as theirs: typed into a field, as a control's
// masked name, or as an identifier among the values the screen showed. A
// plain word the screen showed stays as sent, and so does the name where the
// recording shows it no way.
#[tokio::test]
async fn user_value() {
    for (case, typed, masked, held) in [
        ("typed", true, false, false),
        ("masked", false, true, false),
        ("held", false, false, true),
    ] {
        let project = scratch();
        project.write("notes/behaviour.json", notes_holding(typed, masked, held, &[WORD_VALUE]));
        let model = ScriptedModel::answering([decision()]);

        let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

        let routes: Vec<&str> = routes(&evidence).into_iter().map(|route| route.0).collect();
        for templated in ["GET /api/users/{value}/notes", "POST /api/users/{value}/notes"] {
            assert!(routes.contains(&templated), "{case}: {routes:?}");
        }
        assert!(!routes.iter().any(|route| route.contains("lee4")), "{case}: {routes:?}");
        let declared = declared(&evidence);
        assert!(declared.contains(&"GET /api/users/{value}/notes 200"), "{case}: {declared:?}");
    }

    let project = scratch();
    project.write("notes/behaviour.json", notes_holding(false, false, false, &[]));
    let model = ScriptedModel::answering([decision()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    let routes: Vec<&str> = routes(&evidence).into_iter().map(|route| route.0).collect();
    assert!(routes.contains(&"GET /api/users/lee4/notes"), "{routes:?}");
}

// A request sent by a step of a synthetic recording, with the key of the
// shape of its body received and the fields of the body it sent.
fn call(method: &str, path: &str, status: u16, sent: Option<&[&str]>) -> serde_json::Value {
    let mut call = serde_json::json!({
        "method": method,
        "path": path,
        "query": [],
        "status": status,
        "request_headers": [],
        "response_headers": ["content-type"],
        "shape": format!("{method} {path} {status}"),
    });
    if let Some(fields) = sent {
        let fields: Vec<serde_json::Value> = fields
            .iter()
            .map(|field| serde_json::json!({ "path": format!("/{field}"), "type": "string", "required": true }))
            .collect();
        call["request_body"] = serde_json::json!({ "root": "object", "fields": fields });
    }
    call
}

// The shape of a body received, an item of a list a record and every other
// field a string.
fn shape(method: &str, path: &str, status: u16, root: &str, fields: &[&str]) -> serde_json::Value {
    let fields: Vec<serde_json::Value> = fields
        .iter()
        .map(|field| {
            let kind = if field.ends_with('*') { "object" } else { "string" };
            serde_json::json!({ "path": field, "type": kind, "required": true })
        })
        .collect();
    serde_json::json!({
        "key": format!("{method} {path} {status}"),
        "method": method,
        "path": path,
        "status": status,
        "root": root,
        "fields": fields,
        "enums": [],
        "samples": 1,
    })
}

// A step at `route`, out of the screen's scope at `/`, showing `controls` as `(role, name)`, a table when given
// as its name and headers, and `texts`.
fn step(
    n: u32, action: serde_json::Value, route: &str, controls: &[(&str, &str)],
    table: Option<(&str, &[&str])>, texts: &[&str], calls: Vec<serde_json::Value>,
) -> serde_json::Value {
    let controls: Vec<serde_json::Value> = controls
        .iter()
        .map(|(role, name)| serde_json::json!({ "role": role, "name": name, "states": [] }))
        .collect();
    let tables: Vec<serde_json::Value> = table
        .into_iter()
        .map(|(name, headers)| {
            let columns: Vec<serde_json::Value> = headers
                .iter()
                .map(|header| serde_json::json!({ "header": header, "kind": "text", "distinct": 2, "empty": 0 }))
                .collect();
            serde_json::json!({ "name": name, "headers": headers, "row_count": 2, "columns": columns })
        })
        .collect();
    let mut step = serde_json::json!({
        "n": n,
        "route": route,
        "in_scope": route != "/",
        "controls": controls,
        "tables": tables,
        "texts": texts,
    });
    step["action"] = action;
    step["calls"] = serde_json::Value::Array(calls);
    step
}

// A recording of `screen` holding one scenario of `steps`.
fn recorded(
    screen: &str, title: &str, steps: Vec<serde_json::Value>, shapes: Vec<serde_json::Value>,
) -> String {
    let mut recording = serde_json::json!({
        "schema": "behaviour-recorder/behaviour@1",
        "screen": screen,
        "inputs": [{ "ref": "b1", "adapter": "live", "path": format!("{screen}.json"), "records": 1 }],
        "scenarios": [{ "ref": "b1/s01", "input": "b1", "adapter": "live", "title_masked": title }],
        "value_hashes": [],
    });
    recording["scenarios"][0]["steps"] = serde_json::Value::Array(steps);
    recording["shapes"] = serde_json::Value::Array(shapes);
    serde_json::to_string_pretty(&recording).expect("a recording serialises")
}

// A board recorded as one scenario of one page: opening it reads its cards
// beside the user, their settings, notifications, and counts, and adding a
// card sends the title the user typed beside a refresh of the counts. The
// screen shows the last sync as a date and a time.
fn board() -> String {
    let controls = [("heading", "Board"), ("textbox", "Title"), ("button", "Add card")];
    let table: Option<(&str, &[&str])> = Some(("Cards", &["Title", "Owner"]));
    let synced = "Last synced Wednesday, {n} December {n} at {n}:{n} am";
    let reads = || {
        vec![
            call("GET", "/api/board/cards", 200, None),
            call("GET", "/api/me", 200, None),
            call("GET", "/api/settings", 200, None),
            call("GET", "/api/notifications", 200, None),
            call("GET", "/api/stats", 200, None),
        ]
    };
    let steps = vec![
        step(
            1,
            serde_json::json!({ "kind": "goto", "path": "/board" }),
            "/board",
            &controls,
            table,
            &[synced],
            reads(),
        ),
        step(
            2,
            serde_json::json!({ "kind": "fill", "target": { "role": "textbox", "name": "Title" }, "value": { "kind": "placeholder", "placeholder": "card_title" } }),
            "/board",
            &controls,
            table,
            &[synced],
            vec![],
        ),
        step(
            3,
            serde_json::json!({ "kind": "click", "target": { "role": "button", "name": "Add card" } }),
            "/board",
            &controls,
            table,
            &["Card added.", synced],
            vec![
                call("POST", "/api/board/cards", 201, Some(&["title"])),
                call("POST", "/api/events", 204, None),
                call("GET", "/api/board/cards", 200, None),
                call("GET", "/api/stats", 200, None),
            ],
        ),
    ];
    let shapes = vec![
        shape("GET", "/api/board/cards", 200, "array", &["/*", "/*/title", "/*/owner"]),
        shape("GET", "/api/me", 200, "object", &["/id", "/email", "/display_name"]),
        shape("GET", "/api/settings", 200, "object", &["/theme", "/locale"]),
        shape("GET", "/api/notifications", 200, "array", &["/*", "/*/message", "/*/read"]),
        shape("GET", "/api/stats", 200, "object", &["/open_count", "/done_count"]),
        shape("POST", "/api/board/cards", 201, "object", &["/id", "/title"]),
        shape("POST", "/api/events", 204, "object", &[]),
    ];
    recorded("board", "Add a card on Wednesday, {n} December {n}", steps, shapes)
}

// A sign-in recorded as one scenario: the submit sends the email and the
// password the user typed and leaves for the home page, beside a token
// refresh and a read of the user as that page loads.
fn signing_in() -> String {
    let controls = [("textbox", "Email"), ("textbox", "Password"), ("button", "Sign in")];
    let fill = |name: &str, placeholder: &str| serde_json::json!({ "kind": "fill", "target": { "role": "textbox", "name": name }, "value": { "kind": "placeholder", "placeholder": placeholder } });
    let steps = vec![
        step(
            1,
            serde_json::json!({ "kind": "goto", "path": "/login" }),
            "/login",
            &controls,
            None,
            &[],
            vec![],
        ),
        step(2, fill("Email", "email"), "/login", &controls, None, &[], vec![]),
        step(3, fill("Password", "password"), "/login", &controls, None, &[], vec![]),
        step(
            4,
            serde_json::json!({ "kind": "click", "target": { "role": "button", "name": "Sign in" } }),
            "/",
            &[("heading", "Welcome back")],
            None,
            &[],
            vec![
                call("POST", "/api/login", 200, Some(&["email", "password"])),
                call("POST", "/api/token/refresh", 200, None),
                call("GET", "/api/me", 200, None),
            ],
        ),
    ];
    let shapes = vec![
        shape("POST", "/api/login", 200, "object", &["/access"]),
        shape("POST", "/api/token/refresh", 200, "object", &["/access"]),
        shape("GET", "/api/me", 200, "object", &["/id", "/email"]),
    ];
    recorded("login", "Sign in", steps, shapes)
}

// On a recording of one scenario of one page no read repeats across pages,
// so a read is the page's when the screen shows a field of its body, and the
// reads beside it that it does not show are background. A change is the
// step's when it sends a field the user filled, and the changes beside it are
// background. The contract carries the fields of the body sent, never their
// values, and a date or time the screen showed is masked.
#[tokio::test]
async fn one_page() {
    let project = scratch();
    project.write("board/behaviour.json", board());
    let answer = serde_json::json!({
        "claims": [
            {
                "kind": "requirement",
                "id": "board.list-cards",
                "statement": "Opening the board lists its cards.",
                "path": "board/behaviour.json#L16-L125",
            },
            {
                "kind": "requirement",
                "id": "board.add-card",
                "statement": "A user adds a card by entering its title.",
                "path": "board/behaviour.json#L187-L299",
            },
            {
                "kind": "criterion",
                "id": "board.add-card.added",
                "criterion": "Given the table \"Cards\" shows 2 rows on 23 December 2026, when the user \
                              adds a card, then the text \"Card added.\" appears.",
                "path": "board/behaviour.json#L187-L299",
            },
        ]
    });
    let model = ScriptedModel::answering([answer.to_string()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    model.assert_exhausted();
    let turn = &model.seen()[0].messages[0];
    for needle in [
        "Scenario `b1/s01`: Add a card on {date} (recorded by live)\n",
        "1. open `/board` — anchor `board/behaviour.json#L16-L125`\n   requests: `GET \
         /api/board/cards` answered 200\n   background: `GET /api/me` answered 200; `GET \
         /api/settings` answered 200; `GET /api/notifications` answered 200; `GET /api/stats` \
         answered 200\n   shows: table \"Cards\" (Title | Owner), 2 rows; text \"Last synced \
         {date} at {time}\"\n",
        "3. click button \"Add card\" — anchor `board/behaviour.json#L187-L299`\n   requests: \
         `POST /api/board/cards` answered 201; `GET /api/board/cards` answered 200\n   \
         background: `POST /api/events` answered 204; `GET /api/stats` answered 200\n",
    ] {
        assert!(turn.contains(needle), "the brief carries `{needle}`: {turn}");
    }
    let digest = turn.split("`$SOURCE_DIR`").next().unwrap_or_default();
    assert!(!digest.contains("Wednesday"), "no weekday of the run reaches the digest: {digest}");
    assert_eq!(
        contracts(&evidence),
        [
            (
                "board.request.get-api-board-cards",
                Some("board/behaviour.json#L22-L32"),
                vec!["board.list-cards"],
                "```text\nGET /api/board/cards\n  answers 200 with [\n    {\n      title: string\n      \
                 owner: string\n    }\n  ]\n```",
            ),
            (
                "board.request.post-api-board-cards",
                Some("board/behaviour.json#L196-L216"),
                vec!["board.add-card"],
                "```text\nPOST /api/board/cards\n  sends {\n    title: string\n  }\n  answers 201 \
                 with {\n    id: string\n    title: string\n  }\n```",
            ),
        ]
    );
    let criterion = evidence
        .claims
        .iter()
        .find_map(|claim| claim.extra(Claim::CRITERION))
        .expect("the criterion is kept");
    assert_eq!(
        criterion,
        "Given the table \"Cards\" shows 2 rows on a date, when the user adds a card, then the \
         text \"Card added.\" appears."
    );
}

// A sign-in's submit owns the change that sends the fields the user filled,
// and its contract names them with their types alone. The token refresh
// sent beside it and the read of the user are background.
#[tokio::test]
async fn sign_in_sends() {
    let project = scratch();
    project.write("login/behaviour.json", signing_in());
    let answer = serde_json::json!({
        "claims": [
            {
                "kind": "requirement",
                "id": "login.sign-in",
                "statement": "A user signs in with an email and a password.",
                "path": "login/behaviour.json#L117-L187",
            },
        ]
    });
    let model = ScriptedModel::answering([answer.to_string()]);

    let evidence = RECORDING.accepted(Input::Workspace(&project), &model).await;

    check_evidence(&evidence);
    model.assert_exhausted();
    let turn = &model.seen()[0].messages[0];
    let needle = "4. click button \"Sign in\" (leaves the screen's scope) — anchor \
                  `login/behaviour.json#L117-L187`\n   now at `/`\n   requests: `POST /api/login` \
                  answered 200\n   loads the page it reached: `GET /api/me` answered 200\n   \
                  background: `POST /api/token/refresh` answered 200\n";
    assert!(turn.contains(needle), "the brief carries `{needle}`: {turn}");
    assert_eq!(
        contracts(&evidence),
        [(
            "login.request.post-api-login",
            Some("login/behaviour.json#L126-L151"),
            vec!["login.sign-in"],
            "```text\nPOST /api/login\n  sends {\n    email: string\n    password: string\n  }\n  \
             answers 200 with {\n    access: string\n  }\n```",
        )]
    );
}
