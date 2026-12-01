use super::{
    OMNIA_ENTRY, OMNIA_MANIFEST, assert_parses, omnia_function_entry, omnia_seed, omnia_slice,
    omnia_tree, scaffold_slice, scenario,
};
use crate::{ErrorKind, OMNIA, ScriptedModel, files_under, routed, slice_for, symlink, text};

// A repair that removed the last part leaves a held entry with no `pub mod` line; the next slice
// inserts its `pub mod` before the first `use`.
#[tokio::test]
async fn modless_entry() {
    let project = omnia_tree().await;
    project.write("crates/orders/Cargo.toml", OMNIA_MANIFEST);
    let entry = omnia_function_entry().replace("pub mod reading;\n\n", "");
    project.write("crates/orders/src/lib.rs", &entry);

    let brief = scaffold_slice(&project, &omnia_slice()).await;

    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        OMNIA_ENTRY,
        "the part's `pub mod` line is placed before the first `use` and its handlers entry in \
         the array"
    );
    let cited = "- `crates/orders/src/lib.rs`: held, `pub mod reading;` and `reading::handlers()` \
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
        .build_slice(&project, &model, &omnia_slice())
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
         `crates/orders/src`, where the slice's scaffold writes a file",
        "the refusal names the path and the link"
    );
    assert_eq!(files_under(project.path()), before, "nothing is written before the refusal");
    assert!(model.seen().is_empty(), "no turn is spent");
}

// Routes come from the requirement's typed trigger alone, never from routes spelled in prose, and
// methods axum has no router fn for (`HEAD`) fall back to functions.
#[tokio::test]
async fn route_typed() {
    let project = omnia_tree().await;
    let mut slice = slice_for("orders-items", &["orders.items", "orders.lines", "orders.sum"]);
    slice.requirements[0].statement =
        vec!["Adding an item from the body appends it to the order.".to_owned()];
    slice.requirements[0].trigger = Some(routed("POST", "/orders/{id}/items"));
    slice.requirements[0].scenarios = vec![scenario(
        "An item is added",
        &["an order 42"],
        "an item is added with a sku",
        "the item is appended",
    )];
    slice.requirements[1].statement =
        vec!["PATCH /orders/:orderId/lines/:lineId changes a line's quantity.".to_owned()];
    slice.requirements[2].statement = vec!["Sums the order.".to_owned()];
    slice.requirements[2].trigger = Some(routed("HEAD", "/orders/{id}/sum"));

    scaffold_slice(&project, &slice).await;

    let module = text(&project, "crates/orders/src/items.rs");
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

// A `POST` whose requirements and scenarios state no body omits `Json` so axum does not reject
// empty requests with `415`, while a sibling stating a payload keeps its input struct.
#[tokio::test]
async fn bodiless_post() {
    let project = omnia_tree().await;
    let mut slice = slice_for("orders-settling", &["orders.pay", "orders.amend"]);
    slice.requirements[0].statement = vec!["Settles the order by its id.".to_owned()];
    slice.requirements[0].trigger = Some(routed("POST", "/orders/{id}/pay"));
    slice.requirements[0].scenarios = vec![scenario(
        "An order is paid",
        &["an order 42"],
        "POST /orders/42/pay is called",
        "the order is paid",
    )];
    slice.requirements[1].statement = vec!["Amends the order's lines.".to_owned()];
    slice.requirements[1].trigger = Some(routed("POST", "/orders/{id}/amend"));
    slice.requirements[1].scenarios = vec![scenario(
        "An order is amended",
        &["an order 42"],
        "POST /orders/42/amend is called with the lines as its payload",
        "the lines are replaced",
    )];

    let brief = scaffold_slice(&project, &slice).await;

    let module = text(&project, "crates/orders/src/settling.rs");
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
    let tests = text(&project, "crates/orders/tests/settling.rs");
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
    let mut slice = slice_for("orders-lines", &["orders.lines.read"]);
    slice.requirements[0].trigger = Some(routed("GET", "/orders/{id}/lines/{line_id}"));
    slice.requirements[0].scenarios = vec![scenario(
        "A line is read",
        &["an order 42 with a line 7"],
        "GET /orders/42/lines/7 is called",
        "the line is answered",
    )];

    let brief = scaffold_slice(&project, &slice).await;

    let module = text(&project, "crates/orders/src/lines.rs");
    for carried in [
        "pub(crate) const ORDERS_ID_LINES_LINE_ID: &str = \"/orders/{id}/lines/{line_id}\";\n",
        "    Handlers::new().route(ORDERS_ID_LINES_LINE_ID, get(lines_read))\n",
        "pub(crate) async fn lines_read(\n    Path((id, line_id)): Path<(String, String)>,\n) -> \
         Result<Json<LinesReadOutput>> {\n    let _ = (&id, &line_id);\n    todo!(\"REQ-001 \
         orders.lines.read: the handler\")\n}\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    let tests = text(&project, "crates/orders/tests/lines.rs");
    assert!(
        tests.contains(
            "async fn a_line_is_read() {\n    let id = \"<id>\";\n    let line_id = \
             \"<line_id>\";\n    let runtime = boot(backends().await).await;\n    let request =\n        \
             Request::get(format!(\"/orders/{id}/lines/{line_id}\")).body(Bytes::new()).expect(\"request\");\n    \
             let (status, body) = call(&runtime, request).await;\n"
        ),
        "the test binds each parameter and formats the path from them: {tests}"
    );
    assert_parses(&project, &["crates/orders/src/lines.rs", "crates/orders/tests/lines.rs"]);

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
    let mut slice = slice_for(
        "start",
        &["start.health-live", "start.common-info", "start.refuse-without-secret"],
    );
    slice.requirements[0].statement = vec!["Answers that the process is live.".to_owned()];
    slice.requirements[0].trigger = Some(routed("GET", "/health/live"));
    slice.requirements[1].statement = vec!["Answers the build's common metadata.".to_owned()];
    slice.requirements[1].trigger = Some(routed("GET", "/common/info"));

    let brief = scaffold_slice(&project, &slice).await;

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
    let module = text(&project, "crates/health/src/start.rs");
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
        text(&project, "crates/common-stem/src/start.rs")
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
        "Stem `health`, part `start`:",
        "Stem `common`, part `start`:",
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
