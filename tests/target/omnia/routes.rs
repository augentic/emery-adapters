use super::{
    OMNIA_ENTRY, OMNIA_MANIFEST, assert_parses, omnia_function_entry, omnia_seed, omnia_tree,
    omnia_work, scaffold_work, scenario,
};
use crate::{ErrorKind, OMNIA, ScriptedModel, files_under, symlink, text, work_for};

// A repair that removed the last part leaves a held entry with no `pub mod` line; the next work
// inserts its `pub mod` before the first `use`.
#[tokio::test]
async fn modless_entry() {
    let project = omnia_tree().await;
    project.write("crates/orders/Cargo.toml", OMNIA_MANIFEST);
    let entry = omnia_function_entry().replace("pub mod orders;\n\n", "");
    project.write("crates/orders/src/lib.rs", &entry);

    let brief = scaffold_work(&project, &omnia_work()).await;

    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        OMNIA_ENTRY,
        "the part's `pub mod` line is placed before the first `use` and its handlers entry in \
         the array"
    );
    let cited = "- `crates/orders/src/lib.rs`: held, `pub mod orders;` and `orders::handlers()` \
                 added to its lists.";
    assert!(brief.contains(cited), "the brief carries `{cited}`: {brief}");
}

#[tokio::test]
async fn symlink_path() {
    let project = omnia_tree().await;
    project.write("elsewhere/.keep", "");
    std::fs::create_dir_all(project.path().join("crates/orders")).expect("the stem's directory");
    symlink("../../elsewhere", project.path().join("crates/orders/src"))
        .expect("planting the link");
    let before = files_under(project.path());
    let model = ScriptedModel::default();

    let refusal = OMNIA
        .build_work(&project, &model, &omnia_work())
        .await
        .expect_err("a link on the way is refused");
    model.assert_exhausted();

    assert_eq!(
        refusal.kind(),
        ErrorKind::BadRequest,
        "refused with the wrong class: {}",
        refusal.description()
    );
    assert_eq!(
        refusal.description(),
        "adapter `adapter`: `crates/orders/src/lib.rs` leads through the symlink \
         `crates/orders/src`, where the build's scaffold writes a file",
        "the refusal names the path and the link"
    );
    assert_eq!(files_under(project.path()), before, "nothing is written before the refusal");
    assert!(model.seen().is_empty(), "no turn is spent");
}

// Routes come from a contract applying to the requirement alone, never from routes spelled in prose, and
// methods axum has no router fn for (`HEAD`) fall back to functions.
#[tokio::test]
async fn route_typed() {
    let project = omnia_tree().await;
    let mut work = work_for(&["orders.items", "orders.lines", "orders.sum"]);
    work.requirements[0].statement =
        "Adding an item from the body appends it to the order.".to_owned();
    work.route(0, "POST", "/orders/{id}/items");
    work.requirements[0].scenarios =
        vec![scenario(&["an order 42"], "an item is added with a sku", "the item is appended")];
    work.requirements[1].statement =
        "PATCH /orders/:orderId/lines/:lineId changes a line's quantity.".to_owned();
    work.requirements[2].statement = "Sums the order.".to_owned();
    work.route(2, "HEAD", "/orders/{id}/sum");

    scaffold_work(&project, &work).await;

    let module = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        "pub(crate) const ORDERS_ID_ITEMS: &str = \"/orders/{id}/items\";\n",
        "    Handlers::new().route(ORDERS_ID_ITEMS, post(items))\n",
        "/// The input of `POST /orders/{id}/items`.\n#[derive(Debug, Deserialize)]\npub struct \
         ItemsInput {}\n",
        "pub(crate) async fn items(\n    Path(id): Path<String>, Json(input): Json<ItemsInput>,\n) \
         -> Result<Json<ItemsOutput>> {\n    let _ = (&id, &input);\n",
        "pub fn lines() -> Result<()> {\n    todo!(\"REQ-002 orders.lines: the behaviour\")\n}\n",
        "pub fn sum() -> Result<()> {\n    todo!(\"REQ-003 orders.sum: the behaviour\")\n}\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    for absent in ["ORDERS_ORDER_ID_LINES_LINE_ID", "ORDERS_ID_SUM", "patch("] {
        assert!(!module.contains(absent), "`{absent}` is read from no text: {module}");
    }
}

// A requirement no contract fixes a route for is laid as a function and a test acting through the
// backends alone, whatever route its scenarios spell, so the turn chooses the entry point.
#[tokio::test]
async fn routes_unspecified() {
    let project = omnia_tree().await;
    let mut work = work_for(&["orders.read"]);
    work.requirements[0].statement = "Answers the order by its id.".to_owned();
    work.requirements[0].scenarios =
        vec![scenario(&["an order 42"], "GET /orders/42 is called", "the order is answered")];

    let brief = scaffold_work(&project, &work).await;

    let module = text(&project, "crates/orders/src/orders.rs");
    let function =
        "pub fn read() -> Result<()> {\n    todo!(\"REQ-001 orders.read: the behaviour\")\n}\n";
    assert!(module.contains(function), "the part carries `{function}`: {module}");
    for absent in ["pub(crate) const", ".route(", "async fn", "Json<"] {
        assert!(!module.contains(absent), "no handler is laid, so no `{absent}`: {module}");
    }
    let tests = text(&project, "crates/orders/tests/orders.rs");
    for carried in
        ["#[ignore = \"REQ-001 scenario 1: unfilled\"]\n", "    let backends = backends().await;\n"]
    {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }
    assert!(!tests.contains("Request::"), "no request is laid: {tests}");
    let cited = "key `REQ-001 orders.read: the behaviour`, since no contract fixes a route or a \
                 message for the requirement:";
    assert!(brief.contains(cited), "the brief carries `{cited}`: {brief}");
}

// The `Route:` line of a contract's definition fixes the route of each requirement it applies to,
// whatever prose surrounds it and however a code span quotes it.
#[tokio::test]
async fn routes_contracted() {
    let project = omnia_tree().await;
    let mut work = work_for(&["orders.read"]);
    work.requirements[0].statement = "Answers the order by its id.".to_owned();
    work.requirements[0].scenarios =
        vec![scenario(&["an order 42"], "the order is read", "the order is answered")];
    work.contract(
        0,
        "The read is a single resource.\n\n- Route: `GET /orders/{id}`\n- Answers JSON.",
    );

    let brief = scaffold_work(&project, &work).await;

    let module = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        "pub(crate) const ORDERS_ID: &str = \"/orders/{id}\";\n",
        "    Handlers::new().route(ORDERS_ID, get(read))\n",
        "pub(crate) async fn read(Path(id): Path<String>) -> Result<Json<ReadOutput>> {\n",
        "todo!(\"REQ-001 orders.read: the handler\")",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    let tests = text(&project, "crates/orders/tests/orders.rs");
    let request = "Request::get(format!(\"/orders/{id}\"))";
    assert!(tests.contains(request), "the test requests the route: {tests}");
    let cited = "key `REQ-001 orders.read: the handler`";
    assert!(brief.contains(cited), "the brief carries `{cited}`: {brief}");
}

// A contract spelling two routes for two requirements fixes neither, so each is laid as a function
// for the turn rather than both under the first route.
#[tokio::test]
async fn routes_ambiguous() {
    let project = omnia_tree().await;
    let mut work = work_for(&["orders.create", "orders.read"]);
    work.contract(0, "- Route: POST /orders\n- Route: GET /orders/{id}");
    work.contract(1, "- Route: POST /orders\n- Route: GET /orders/{id}");

    scaffold_work(&project, &work).await;

    let module = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        "pub fn create() -> Result<()> {\n    todo!(\"REQ-001 orders.create: the behaviour\")\n}\n",
        "pub fn read() -> Result<()> {\n    todo!(\"REQ-002 orders.read: the behaviour\")\n}\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    assert!(!module.contains(".route("), "no route is fixed: {module}");
}

// One contract applying to requirements in two stems lays its route once, in the stem its resource
// names; the other stem's requirement gets a function. A message, with no resource, goes to the
// stem of the contract's first requirement.
#[tokio::test]
async fn routes_shared() {
    let project = omnia_tree().await;
    let mut work = work_for(&["inventory.reserve", "orders.create"]);
    work.contract_for(&[0, 1], "Route: POST /orders");

    scaffold_work(&project, &work).await;

    let orders = text(&project, "crates/orders/src/orders.rs");
    assert!(orders.contains(".route(ORDERS, post(create))"), "orders serves the route: {orders}");
    let inventory = text(&project, "crates/inventory/src/inventory.rs");
    let function = "pub fn reserve() -> Result<()> {\n    todo!(\"REQ-001 inventory.reserve: the behaviour\")\n}\n";
    assert!(inventory.contains(function), "inventory gets a function: {inventory}");
    assert!(!inventory.contains(".route("), "inventory lays no route: {inventory}");

    let project = omnia_tree().await;
    let mut work = work_for(&["inventory.on-placed", "orders.on-placed"]);
    work.contract_for(&[0, 1], "Message: order-placed");

    scaffold_work(&project, &work).await;

    let inventory = text(&project, "crates/inventory/src/inventory.rs");
    assert!(inventory.contains(".topic(topic::ORDER_PLACED,"), "inventory consumes: {inventory}");
    let orders = text(&project, "crates/orders/src/orders.rs");
    assert!(!orders.contains(".topic("), "orders lays no consumer: {orders}");

    // a `start` requirement first owns nothing, since no crate serves it
    let project = omnia_tree().await;
    let mut work = work_for(&["start.listen", "orders.on-placed"]);
    work.contract_for(&[0, 1], "Message: order-placed");

    scaffold_work(&project, &work).await;

    let orders = text(&project, "crates/orders/src/orders.rs");
    assert!(orders.contains(".topic(topic::ORDER_PLACED,"), "orders consumes: {orders}");
}

// A `POST` whose requirements and scenarios state no body omits `Json` so axum does not reject
// empty requests with `415`, while a sibling stating a payload keeps its input struct.
#[tokio::test]
async fn bodiless_post() {
    let project = omnia_tree().await;
    let mut work = work_for(&["orders.pay", "orders.amend"]);
    work.requirements[0].statement = "Settles the order by its id.".to_owned();
    work.route(0, "POST", "/orders/{id}/pay");
    work.requirements[0].scenarios =
        vec![scenario(&["an order 42"], "POST /orders/42/pay is called", "the order is paid")];
    work.requirements[1].statement = "Amends the order's lines.".to_owned();
    work.route(1, "POST", "/orders/{id}/amend");
    work.requirements[1].scenarios = vec![scenario(
        &["an order 42"],
        "POST /orders/42/amend is called with the lines as its payload",
        "the lines are replaced",
    )];

    let brief = scaffold_work(&project, &work).await;

    let module = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        "use serde::{Deserialize, Serialize};\n",
        "pub(crate) async fn pay(Path(id): Path<String>) -> Result<Json<PayOutput>> {\n    let _ = \
         &id;\n",
        "/// The input of `POST /orders/{id}/amend`.\n#[derive(Debug, Deserialize)]\npub struct \
         AmendInput {}\n",
        "pub(crate) async fn amend(\n    Path(id): Path<String>, Json(input): Json<AmendInput>,\n) \
         -> Result<Json<AmendOutput>> {\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    assert!(!module.contains("PayInput"), "no input is laid for the bodiless route: {module}");
    let tests = text(&project, "crates/orders/tests/orders.rs");
    for carried in [
        "use axum::http::header::CONTENT_TYPE;\n",
        "    let request = Request::post(format!(\"/orders/{id}/pay\")).body(Bytes::new())\
         .expect(\"request\");\n",
        "    let request = Request::post(format!(\"/orders/{id}/amend\"))\n        \
         .header(CONTENT_TYPE, \"application/json\")\n        .body(Bytes::from(\"{}\"))\n        \
         .expect(\"request\");\n",
    ] {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }

    for carried in [
        "key `REQ-001 orders.pay: the handler`: fill `PayOutput` with the wire's fields, then \
         replace this block with the body.",
        "No input struct was laid, since no requirement or scenario of `POST /orders/{id}/pay` \
         states a body, and its tests send none: a bodiless `POST` takes no `Json` extractor, \
         which would refuse the request with `415`; where a scenario's wire does carry a body, \
         add a `#[derive(Debug, Deserialize)]` input struct and the `Json(input): Json<..>` \
         extractor, and send it from the test with `CONTENT_TYPE` set.",
        "key `REQ-002 orders.amend: the handler`: fill `AmendInput` and `AmendOutput` with the \
         wire's fields",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    assert_eq!(
        brief.matches("No input struct was laid").count(),
        1,
        "the hint is the bodiless handler's alone: {brief}"
    );
}

#[tokio::test]
async fn path_params() {
    let project = omnia_tree().await;
    let mut work = work_for(&["orders.lines.read"]);
    work.route(0, "GET", "/orders/{id}/lines/{line_id}");
    work.requirements[0].scenarios = vec![scenario(
        &["an order 42 with a line 7"],
        "GET /orders/42/lines/7 is called",
        "the line is answered",
    )];

    let brief = scaffold_work(&project, &work).await;

    let module = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        "pub(crate) const ORDERS_ID_LINES_LINE_ID: &str = \"/orders/{id}/lines/{line_id}\";\n",
        "    Handlers::new().route(ORDERS_ID_LINES_LINE_ID, get(lines_read))\n",
        "pub(crate) async fn lines_read(\n    Path((id, line_id)): Path<(String, String)>,\n) -> \
         Result<Json<LinesReadOutput>> {\n    let _ = (&id, &line_id);\n    todo!(\"REQ-001 \
         orders.lines.read: the handler\")\n}\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    let tests = text(&project, "crates/orders/tests/orders.rs");
    assert!(
        tests.contains(
            "async fn get_orders_42_lines_7_is_called() {\n    let id = \"<id>\";\n    let line_id = \
             \"<line_id>\";\n    let runtime = boot(backends().await).await;\n    let request =\n        \
             Request::get(format!(\"/orders/{id}/lines/{line_id}\")).body(Bytes::new()).expect(\"request\");\n    \
             let (status, body) = call(&runtime, request).await;\n"
        ),
        "the test binds each parameter and formats the path from them: {tests}"
    );
    assert_parses(&project, &["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]);

    assert!(
        brief.contains(
            " Each path parameter is extracted as a `String`; where the design keys it as an \
             integer, extract it typed, `Path<i64>`, and let axum answer `400` for a malformed \
             one."
        ),
        "the brief says how a typed parameter is extracted: {brief}"
    );
}

// A `start` requirement with a route lands under the crate its route's resource names, using
// `crates/common-stem/` when the resource is `common` so the seeded `crates/common/` stands.
#[tokio::test]
async fn routed_start() {
    let project = omnia_tree().await;
    let mut work =
        work_for(&["start.health-live", "start.common-info", "start.refuse-without-secret"]);
    work.requirements[0].statement = "Answers that the process is live.".to_owned();
    work.route(0, "GET", "/health/live");
    work.requirements[1].statement = "Answers the build's common metadata.".to_owned();
    work.route(1, "GET", "/common/info");

    let brief = scaffold_work(&project, &work).await;

    assert!(project.read("crates/start/Cargo.toml").is_none(), "no `start` crate is scaffolded");
    assert_eq!(
        text(&project, "crates/health/Cargo.toml"),
        OMNIA_MANIFEST.replace("orders", "health"),
        "the route's stem has its crate"
    );
    assert_eq!(
        text(&project, "crates/common-stem/Cargo.toml"),
        OMNIA_MANIFEST
            .replace("name = \"orders\"", "name = \"common-stem\"")
            .replace("orders-guest", "common-stem-guest")
            .replace("The `orders` stem", "The `common` stem"),
        "a `common` resource lands in `crates/common-stem/`"
    );
    assert_eq!(
        text(&project, "crates/common/Cargo.toml"),
        omnia_seed("crates/common/Cargo.toml"),
        "the shared `common` manifest stands"
    );
    assert_eq!(
        text(&project, "crates/common/src/lib.rs"),
        omnia_seed("crates/common/src/lib.rs"),
        "the shared `common` entry stands"
    );
    let module = text(&project, "crates/health/src/health.rs");
    for carried in [
        "pub(crate) const HEALTH_LIVE: &str = \"/health/live\";\n",
        "    Handlers::new().route(HEALTH_LIVE, get(health_live))\n",
        "// REQ-001 start.health-live: Answers that the process is live.\npub(crate) async fn \
         health_live() -> Result<Json<HealthLiveOutput>> {\n    todo!(\"REQ-001 \
         start.health-live: the handler\")\n}\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    assert!(
        !module.contains("refuse_without_secret"),
        "the unrouted `start` requirement is scaffolded nowhere: {module}"
    );
    assert!(
        text(&project, "crates/common-stem/src/common.rs")
            .contains("pub(crate) const COMMON_INFO: &str = \"/common/info\";\n"),
        "the `common-stem` part carries the route"
    );
    let root = text(&project, "src/lib.rs");
    for merged in ["health::handlers()", "common_stem::handlers()"] {
        assert!(root.contains(merged), "the root's array lists `{merged}`: {root}");
    }
    let manifest = text(&project, "Cargo.toml");
    for listed in [
        "health = { path = \"crates/health\" }\n",
        "common-stem = { path = \"crates/common-stem\" }\n",
    ] {
        assert!(manifest.contains(listed), "the root manifest lists `{listed}`: {manifest}");
    }
    for carried in [
        "Stem `health`:",
        "Stem `common`:",
        "The `start` stem (REQ-003): the seed and the host are `start`, so nothing was scaffolded \
         for it",
        "REQ-001 (`GET /health/live`), stated under `start`, is laid under `crates/health/`, the \
         stem its route's resource names, since a stated route is its own stem's and never \
         `start`'s.",
        "REQ-002 (`GET /common/info`), stated under `start`, is laid under \
         `crates/common-stem/`, the stem its route's resource names, since a stated route is its \
         own stem's and never `start`'s.",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}
