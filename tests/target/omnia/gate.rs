use super::{
    OMNIA_HANDLER_MARKER, OMNIA_MANIFEST, OMNIA_MODULE, OMNIA_PATH_CRATE_ANCHOR, assert_parses,
    line_of, omnia_slice, omnia_tree, scaffold_slice, scenario,
};
use crate::{Edit, OMNIA, ScriptedModel, Slice, correction, edit_files, routed, slice_for, text};

// Spells `/api` in its gate sentences more often than `/health`, beside a store paragraph naming
// no gate.
const GATED_DESIGN: &str = r#"# Design

## APIs and integrations

Inbound HTTP surfaces (from typescript): GET /health/live (REQ-003); GET /api/orders/{id} (REQ-001); POST /api/orders (REQ-002). Authenticate mounts only under /api.

Store role: a SQL database over DATABASE_URL (required). Authentication for the store is [unknown].

## Technical logic

Bearer authentication gates /api: a missing or unknown token yields 401 (REQ-001, REQ-002). Typed failures map to not-found, invalid-request, unauthorized, or conflict responses. Liveness lives under /health (REQ-003).

authenticate reads the authorization header, requires BEARER_PREFIX "Bearer ", trims the remainder, and accepts it only when it is in API_TOKENS; otherwise it answers 401 { error: "unauthorized" }. Mounted only under /api.
"#;

const GATE_ERROR: &str = r#"/// Why the gate under `/api` refused a request.
#[derive(Debug, thiserror::Error)]
pub enum GateError {
    /// The request carried no accepted credential.
    #[error("unauthorized")]
    Unauthorized,
    /// The settings or a capability failed.
    #[error(transparent)]
    Host(#[from] omnia_sdk::Error),
}

impl From<anyhow::Error> for GateError {
    fn from(error: anyhow::Error) -> Self {
        Self::Host(error.into())
    }
}

impl IntoResponse for GateError {
    fn into_response(self) -> Response {
        match self {
            Self::Unauthorized => {
                let body = serde_json::json!({ "error": "unauthorized" });
                (StatusCode::UNAUTHORIZED, Json(body)).into_response()
            }
            Self::Host(inner) => inner.into_response(),
        }
    }
}
"#;

const GATE: &str = r#"/// The gate every route under `/api` passes first, as the design's rules state it.
///
/// # Errors
///
/// [`GateError::Unauthorized`] where the request carries no accepted credential.
pub async fn authenticate(headers: &HeaderMap) -> std::result::Result<(), GateError> {
    let _ = headers;
    todo!("authenticate: the gate under /api")
}
"#;

fn gated_slice() -> Slice {
    let mut slice = slice_for("orders-reading", &["orders.read", "orders.create", "health.live"]);
    slice.requirements[0].statement = vec!["Answers the order by its id.".to_owned()];
    slice.requirements[0].trigger = Some(routed("GET", "/api/orders/{id}"));
    slice.requirements[0].scenarios = vec![scenario(
        "An order is returned by its id",
        &["an order 42"],
        "GET /api/orders/42 is called",
        "the order is answered",
    )];
    slice.requirements[1].statement = vec!["Creates the order the body states.".to_owned()];
    slice.requirements[1].trigger = Some(routed("POST", "/api/orders"));
    slice.requirements[1].scenarios = vec![scenario(
        "An order is created",
        &["no order"],
        "POST /api/orders is called with the order in the body",
        "the status is 201",
    )];
    slice.requirements[2].statement = vec!["Answers that the process is live.".to_owned()];
    slice.requirements[2].trigger = Some(routed("GET", "/health/live"));
    slice.requirements[2].scenarios = vec![scenario(
        "Liveness is answered",
        &[],
        "GET /health/live is called",
        "the status is 200",
    )];
    GATED_DESIGN.clone_into(&mut slice.design);
    slice.brief = vec!["Reads and creates orders.".to_owned()];
    slice
}

fn gated_orders_manifest() -> String {
    format!(
        "{}thiserror.workspace = true\n",
        OMNIA_MANIFEST.replace(
            "[dependencies]\naxum.workspace = true\n",
            "[dependencies]\nanyhow.workspace = true\naxum.workspace = true\n",
        )
    )
}

fn assert_gate_brief(brief: &str) {
    for carried in [
        "- `crates/orders/Cargo.toml`: scaffolded, `anyhow.workspace = true` among its \
         `[dependencies]` for the gate's error type and `thiserror.workspace = true` among its \
         `[dependencies]` for the gate's error type. One `<crate>.workspace = true` line at the \
         end of `[dependencies]` for each crate your code uses beyond the six it holds;",
        "1. The gate `authenticate` in `crates/orders/src/reading.rs`, key `authenticate: the \
         gate under /api`: replace this block with the body, the rule as the design states it \
         over `GateSettings::load().await?` and the request's headers, `Ok(())` for an accepted \
         credential and `Err(GateError::Unauthorized)` for a missing or unknown one; keep the \
         signature, which every handler under `/api` calls.\n\n```rust\n    let _ = headers;\n    \
         todo!(\"authenticate: the gate under /api\")\n```\n",
        "2. The handler `read` of `GET /api/orders/{id}` in `crates/orders/src/reading.rs`",
        "The gate under `/api` the design's rules spell is laid in `crates/orders/src/reading.rs`: \
         `pub async fn authenticate(headers: &HeaderMap) -> std::result::Result<(), GateError>` \
         beside `GateError` (its `Unauthorized` answering `401 {\"error\": \"unauthorized\"}`, \
         its `Host` passing the host's error through) and `GateSettings` over `API_TOKENS` and \
         `BEARER_PREFIX`, which `backends()` seeds in every test file under `/api`. Fill the \
         gate's marker, listed under the stem, with the rule as the design states it, \
         `Err(GateError::Unauthorized)` where the credential is missing or unknown, and every \
         handler of this slice under `/api` takes `headers: HeaderMap`, calls \
         `authenticate(&headers).await?` before anything else, and answers \
         `std::result::Result<_, GateError>`, as laid; its tests send `AUTHORIZATION` from `let \
         authorization = \"<authorization>\";`, which you fill with a credential the seeded \
         settings accept. Write no second gate: a later stem imports this one.\n",
        "From `references/handlers.md`, under \"A gate\":\n\n",
        "From `references/handlers.md`, under \"A status of its own\":\n\n",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// The first stem of the slice with a route under the design's prefix owns the laid gate, while a
// route outside the prefix stays ungated.
#[tokio::test]
async fn gate() {
    let project = omnia_tree().await;
    let brief = scaffold_slice(&project, &gated_slice()).await;

    let reading = text(&project, "crates/orders/src/reading.rs");
    for carried in [
        "use axum::http::{HeaderMap, StatusCode};\nuse axum::response::{IntoResponse, \
         Response};\nuse axum::routing::{get, post};\nuse omnia_sdk::{Handlers, Settings};\n",
        "// The settings the gate reads: `API_TOKENS`, `BEARER_PREFIX`.\n#[derive(Debug, \
         Settings)]\npub(crate) struct GateSettings {\n    api_tokens: String,\n    \
         bearer_prefix: String,\n}\n",
        GATE_ERROR,
        GATE,
        "// REQ-001 orders.read: Answers the order by its id.\npub(crate) async fn read(\n    \
         headers: HeaderMap, Path(id): Path<String>,\n) -> std::result::Result<Json<ReadOutput>, \
         GateError> {\n    authenticate(&headers).await?;\n    let _ = &id;\n    todo!(\"REQ-001 \
         orders.read: the handler\")\n}\n",
        "pub(crate) async fn create(\n    headers: HeaderMap, Json(input): Json<CreateInput>,\n) \
         -> std::result::Result<(StatusCode, Json<CreateOutput>), GateError> {\n    \
         authenticate(&headers).await?;\n    let _ = &input;\n",
    ] {
        assert!(reading.contains(carried), "the part carries `{carried}`: {reading}");
    }
    let health = text(&project, "crates/health/src/orders_reading.rs");
    assert!(
        health.contains(
            "pub(crate) async fn live() -> Result<Json<LiveOutput>> {\n    todo!(\"REQ-003 \
             health.live: the handler\")\n}\n"
        ),
        "a route outside the prefix is laid as any handler: {health}"
    );
    for absent in ["HeaderMap", "authenticate", "GateError"] {
        assert!(!health.contains(absent), "no `{absent}` outside the prefix: {health}");
    }
    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        gated_orders_manifest(),
        "the gating stem's manifest names the error crates among the four"
    );
    assert_eq!(
        text(&project, "crates/health/Cargo.toml"),
        OMNIA_MANIFEST.replace("orders", "health"),
        "a stem outside the prefix names the four alone"
    );

    let tests = text(&project, "crates/orders/tests/reading.rs");
    for carried in [
        "use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};\n",
        "use omnia_test::host::{Backends, send};\n",
        "    Backends::defaults().await.config([(\"API_TOKENS\", \"<value>\"), (\"BEARER_PREFIX\", \
         \"<value>\")])\n",
        "    let id = \"<id>\";\n    let authorization = \"<authorization>\";\n    let runtime = \
         boot(backends().await).await;\n    let request = \
         Request::get(format!(\"/api/orders/{id}\"))\n        .header(AUTHORIZATION, \
         authorization)\n        .body(Bytes::new())\n        .expect(\"request\");\n",
        "    let authorization = \"<authorization>\";\n    let runtime = \
         boot(backends().await).await;\n    let request = Request::post(\"/api/orders\")\n        \
         .header(AUTHORIZATION, authorization)\n        .header(CONTENT_TYPE, \
         \"application/json\")\n        .body(Bytes::from(\"{}\"))\n        \
         .expect(\"request\");\n",
    ] {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }
    let health_tests = text(&project, "crates/health/tests/orders_reading.rs");
    for absent in ["AUTHORIZATION", "authorization", ".config(", "<value>"] {
        assert!(!health_tests.contains(absent), "no `{absent}` outside the prefix: {health_tests}");
    }
    assert_parses(
        &project,
        &[
            "crates/orders/src/reading.rs",
            "crates/orders/tests/reading.rs",
            "crates/health/src/orders_reading.rs",
            "crates/health/tests/orders_reading.rs",
        ],
    );
    assert_gate_brief(&brief);
}

// When the gate sentences name no path, the reader falls back to sentences spelling `bearer` to
// find the prefix.
#[tokio::test]
async fn gate_bearer() {
    let project = omnia_tree().await;
    let mut slice = gated_slice();
    slice.design = r"# Design

The program is an HTTP service: health probes without API authentication, bearer-protected order APIs, and a SQL store. The API layer applies bearer token checks on `/api` routes (REQ-001, REQ-002).

## Technical logic

HTTP middleware stack: health at /health without auth; bearer auth on /api; order routers under /api; global error handler mapping ValidationError to 400 invalid-request, UnauthorizedError to 401 unauthorized, NotFoundError to 404 not-found.
"
    .to_owned();

    scaffold_slice(&project, &slice).await;

    let reading = text(&project, "crates/orders/src/reading.rs");
    for carried in [
        GATE_ERROR,
        "pub(crate) async fn read(\n    headers: HeaderMap, Path(id): Path<String>,\n) -> \
         std::result::Result<Json<ReadOutput>, GateError> {\n    authenticate(&headers).await?;\n",
    ] {
        assert!(reading.contains(carried), "the part carries `{carried}`: {reading}");
    }
    assert!(!reading.contains("GateSettings"), "no key is spelled, so no settings: {reading}");
    let health = text(&project, "crates/health/src/orders_reading.rs");
    assert!(!health.contains("authenticate"), "the gate stays under `/api`: {health}");
}

fn customers_slice() -> Slice {
    let mut slice = slice_for("customers-reading", &["customers.read"]);
    slice.requirements[0].trigger = Some(routed("GET", "/api/customers/{id}"));
    slice.requirements[0].scenarios = vec![scenario(
        "A customer is returned by its id",
        &["a customer 7"],
        "GET /api/customers/7 is called",
        "the customer is answered",
    )];
    GATED_DESIGN.clone_into(&mut slice.design);
    slice.brief = vec!["Reads customers.".to_owned()];
    slice
}

// A later stem under the prefix imports `GateError` and `authenticate` from the crate that owns
// the gate instead of laying a second one.
#[tokio::test]
async fn gate_existing() {
    let project = omnia_tree().await;
    let mut first = slice_for("orders-reading", &["orders.read"]);
    first.requirements[0].trigger = Some(routed("GET", "/api/orders/{id}"));
    first.design = GATED_DESIGN.to_owned();
    first.brief = vec!["Reads orders.".to_owned()];
    scaffold_slice(&project, &first).await;

    let brief = scaffold_slice(&project, &customers_slice()).await;

    let module = text(&project, "crates/customers/src/reading.rs");
    for carried in [
        "use axum::http::HeaderMap;\nuse axum::routing::get;\nuse omnia_sdk::Handlers;\nuse \
         orders::reading::{GateError, authenticate};\nuse serde::Serialize;\n",
        "pub(crate) async fn read(\n    headers: HeaderMap, Path(id): Path<String>,\n) -> \
         std::result::Result<Json<ReadOutput>, GateError> {\n    authenticate(&headers).await?;\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    for absent in ["enum GateError", "fn authenticate", "GateSettings", "thiserror"] {
        assert!(!module.contains(absent), "the gate is imported, not laid again: {module}");
    }
    assert_eq!(
        text(&project, "crates/customers/Cargo.toml"),
        OMNIA_MANIFEST.replace("orders", "customers").replace(
            OMNIA_PATH_CRATE_ANCHOR,
            "omnia-sdk.workspace = true\norders = { path = \"../orders\" }\n",
        ),
        "the importing stem's manifest names the gate's crate by path where it sorts"
    );
    let tests = text(&project, "crates/customers/tests/reading.rs");
    for carried in [
        "use axum::http::header::AUTHORIZATION;\n",
        "    Backends::defaults().await.config([(\"API_TOKENS\", \"<value>\"), (\"BEARER_PREFIX\", \
         \"<value>\")])\n",
        "    let authorization = \"<authorization>\";\n    let runtime = \
         boot(backends().await).await;\n    let request = \
         Request::get(format!(\"/api/customers/{id}\"))\n        .header(AUTHORIZATION, \
         authorization)\n",
    ] {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }
    assert_parses(
        &project,
        &["crates/customers/src/reading.rs", "crates/customers/tests/reading.rs"],
    );
    for carried in [
        "- `crates/customers/Cargo.toml`: scaffolded, `orders = { path = \"../orders\" }` among \
         its `[dependencies]` for the gate it imports.",
        "The gate under `/api` is `orders::reading::authenticate` in \
         `crates/orders/src/reading.rs`, imported into `crates/customers/src/reading.rs`, \
         `orders = { path = \"../orders\" }` under its `[dependencies]`, and every handler of \
         this slice under `/api` takes `headers: HeaderMap`, calls `authenticate(&headers).await?` \
         before anything else,",
        "Write no second gate.\n",
        "From `references/handlers.md`, under \"A gate\":\n\n",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    assert!(!brief.contains("The gate `authenticate` in"), "no gate marker to fill: {brief}");
}

// An existing exported function taking `HeaderMap` outside the laid gate shape is named in the
// brief rather than called by generated code.
#[tokio::test]
async fn gate_named() {
    let project = omnia_tree().await;
    scaffold_slice(&project, &omnia_slice()).await;
    project.write(
        "crates/orders/src/reading.rs",
        format!(
            "{OMNIA_MODULE}\n/// Whether the headers carry an accepted bearer.\npub fn \
             check_bearer(headers: &axum::http::HeaderMap) -> bool {{\n    \
             headers.contains_key(\"authorization\")\n}}\n"
        ),
    );
    let brief = scaffold_slice(&project, &customers_slice()).await;

    let module = text(&project, "crates/customers/src/reading.rs");
    for absent in ["HeaderMap", "authenticate", "GateError", "check_bearer"] {
        assert!(!module.contains(absent), "nothing of the gate is laid: {module}");
    }
    assert_eq!(
        text(&project, "crates/customers/Cargo.toml"),
        OMNIA_MANIFEST.replace("orders", "customers"),
        "no crate is named for a gate the laid code does not call"
    );
    assert!(
        brief.contains(
            "The tree already holds a function taking the request's headers, \
             `orders::reading::check_bearer` in `crates/orders/src/reading.rs`, outside the laid \
             shape, so no gate was laid and the handlers of this slice under `/api` take no \
             `HeaderMap` yet: give each `headers: HeaderMap` and call it before anything else, \
             send `AUTHORIZATION` from each test under `/api`, and write no second gate.\n"
        ),
        "the brief names the function: {brief}"
    );
}

// A later serial slice of the module that owns the gate appends handlers calling it without
// re-laying or importing it.
#[tokio::test]
async fn gate_held() {
    let project = omnia_tree().await;
    let mut first = slice_for("orders-reading", &["orders.read"]);
    first.requirements[0].trigger = Some(routed("GET", "/api/orders/{id}"));
    first.count = 2;
    first.design = GATED_DESIGN.to_owned();
    first.brief = vec!["Reads orders.".to_owned()];
    scaffold_slice(&project, &first).await;
    let held = text(&project, "crates/orders/src/reading.rs");

    let mut second = slice_for("orders-reading", &["orders.create"]);
    second.requirements[0].id = "REQ-002".to_owned();
    second.requirements[0].statement = vec!["Creates the order the body states.".to_owned()];
    second.requirements[0].trigger = Some(routed("POST", "/api/orders"));
    second.index = 2;
    second.count = 2;
    second.design = GATED_DESIGN.to_owned();
    second.brief = vec!["Reads orders.".to_owned()];
    let brief = scaffold_slice(&project, &second).await;

    let module = text(&project, "crates/orders/src/reading.rs");
    for kept in [GATE_ERROR, GATE] {
        assert!(held.contains(kept) && module.contains(kept), "the held gate stands: {module}");
    }
    for carried in [
        "use axum::routing::post;\n",
        "Handlers::new().route(API_ORDERS_ID, get(read)).route(API_ORDERS, post(create))\n",
        "pub(crate) async fn create(\n    headers: HeaderMap, Json(input): Json<CreateInput>,\n) \
         -> std::result::Result<Json<CreateOutput>, GateError> {\n    \
         authenticate(&headers).await?;\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    assert_eq!(module.matches("fn authenticate").count(), 1, "one gate: {module}");
    assert_eq!(module.matches("enum GateError").count(), 1, "one error: {module}");
    assert_eq!(module.matches("use axum::http::{HeaderMap, StatusCode};").count(), 1, "{module}");
    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        gated_orders_manifest(),
        "the held manifest already names the error crates"
    );
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
    assert!(
        brief.contains(
            "The gate under `/api` stands in `crates/orders/src/reading.rs` from an earlier \
             slice, and every handler of this slice under `/api` takes `headers: HeaderMap`,"
        ),
        "the brief says the gate stands: {brief}"
    );
    assert!(!brief.contains("The gate `authenticate` in"), "no gate marker to fill: {brief}");
}

// Filling a handler under the prefix while `authenticate` still holds its `todo!` would panic on
// every request, so the check refuses the candidate until the gate is filled.
#[tokio::test]
async fn gate_unfilled() {
    let project = omnia_tree().await;
    let mut slice = slice_for("orders-reading", &["orders.read"]);
    slice.requirements[0].statement = vec!["Answers the order by its id.".to_owned()];
    slice.requirements[0].trigger = Some(routed("GET", "/api/orders/{id}"));
    slice.design = GATED_DESIGN.to_owned();
    slice.brief = vec!["Reads orders.".to_owned()];
    let handler_filled = "    let _ = &id;\n    Ok(Json(ReadOutput {}))\n";
    let gate_marker = "    let _ = headers;\n    todo!(\"authenticate: the gate under /api\")\n";
    let gate_filled = r"    let settings = GateSettings::load().await?;
    let bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix(settings.bearer_prefix.as_str()))
        .ok_or(GateError::Unauthorized)?;
    if settings.api_tokens.split(',').any(|token| token == bearer) {
        Ok(())
    } else {
        Err(GateError::Unauthorized)
    }
";
    let report = r#"{"covered": [], "written": ["crates/orders/src/reading.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([Edit::new(
                "crates/orders/src/reading.rs",
                OMNIA_HANDLER_MARKER,
                handler_filled,
            )])],
        )
        .calling(
            1,
            [edit_files([Edit::new("crates/orders/src/reading.rs", gate_marker, gate_filled)])],
        );

    OMNIA.build_slice(&project, &model, &slice).await.expect("the filled gate is accepted");
    model.assert_exhausted();

    let module = text(&project, "crates/orders/src/reading.rs");
    assert!(module.contains(gate_filled), "the gate is filled: {module}");
    assert!(!module.contains("todo!"), "no stub stands: {module}");
    let correction = correction(&model);
    let gate_at = line_of(&module, "pub async fn authenticate(");
    let finding = format!(
        "crates/orders/src/reading.rs:{gate_at}: `authenticate` holds its `todo!` while a \
         handler calling it is filled"
    );
    for carried in [
        "a handler under the gate's prefix is filled while the gate it calls first is still \
         the scaffold's stub, so every request to it would panic at the gate: fill \
         `authenticate` in `crates/orders/src/reading.rs` through `edit_files` under its \
         marker key, `authenticate: the gate under <prefix>`,",
        &finding,
    ] {
        assert!(correction.contains(carried), "the correction carries `{carried}`: {correction}");
    }
}
