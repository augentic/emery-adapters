use super::{
    OMNIA_GATE, OMNIA_GATE_ERROR, OMNIA_GATED_DESIGN, OMNIA_MANIFEST, OMNIA_MODULE,
    OMNIA_PATH_CRATE_ANCHOR, assert_parses, line_of, omnia_slice, omnia_tree,
};
use crate::{
    Edit, OMNIA, Scenario, ScriptedModel, Slice, correction, edit_files, routed, slice_for, text,
};

// The slice a gated design lays over: a read and a create under `/api`,
// the create stating a body and a `201`, and a liveness route outside the
// prefix.
fn gated_slice() -> Slice {
    let mut slice = slice_for("orders-reading", &["orders.read", "orders.create", "health.live"]);
    slice.requirements[0].statement = vec!["Answers the order by its id.".to_owned()];
    slice.requirements[0].trigger = Some(routed("GET", "/api/orders/{id}"));
    slice.requirements[0].scenarios = vec![Scenario {
        name: "An order is returned by its id".to_owned(),
        given: vec!["an order 42".to_owned()],
        when: "GET /api/orders/42 is called".to_owned(),
        then: "the order is answered".to_owned(),
        and: Vec::new(),
    }];
    slice.requirements[1].statement = vec!["Creates the order the body states.".to_owned()];
    slice.requirements[1].trigger = Some(routed("POST", "/api/orders"));
    slice.requirements[1].scenarios = vec![Scenario {
        name: "An order is created".to_owned(),
        given: vec!["no order".to_owned()],
        when: "POST /api/orders is called with the order in the body".to_owned(),
        then: "the status is 201".to_owned(),
        and: Vec::new(),
    }];
    slice.requirements[2].statement = vec!["Answers that the process is live.".to_owned()];
    slice.requirements[2].trigger = Some(routed("GET", "/health/live"));
    slice.requirements[2].scenarios = vec![Scenario {
        name: "Liveness is answered".to_owned(),
        given: Vec::new(),
        when: "GET /health/live is called".to_owned(),
        then: "the status is 200".to_owned(),
        and: Vec::new(),
    }];
    OMNIA_GATED_DESIGN.clone_into(&mut slice.design);
    slice.brief = vec!["Reads and creates orders.".to_owned()];
    slice
}

// A design whose gate sentences name the prefix the gate mounts under, the
// keys it reads, and the code it refuses with lays the gate by code in the
// first stem of the slice with a route under the prefix: the settings, the
// error answering `401` under the code, and the function over a marker;
// every handler under the prefix takes the headers and calls it first,
// answering the gate's error, while one outside the prefix is laid as any
// handler; the tests seed the gate's keys and send the credential from a
// placeholder; and the manifest names the error crates.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "gate scaffold and brief assertions share one build turn"
)]
async fn gate() {
    let project = omnia_tree().await;
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &gated_slice()).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let reading = text(&project, "crates/orders/src/reading.rs");
    for carried in [
        "use axum::http::{HeaderMap, StatusCode};\nuse axum::response::{IntoResponse, \
         Response};\nuse axum::routing::{get, post};\nuse omnia_sdk::{Handlers, Settings};\n",
        "// The settings the gate reads: `API_TOKENS`, `BEARER_PREFIX`.\n#[derive(Debug, \
         Settings)]\npub(crate) struct GateSettings {\n    api_tokens: String,\n    \
         bearer_prefix: String,\n}\n",
        OMNIA_GATE_ERROR,
        OMNIA_GATE,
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
        OMNIA_MANIFEST.replace(
            "[dependencies]\naxum.workspace = true\n",
            "[dependencies]\nanyhow.workspace = true\naxum.workspace = true\n"
        ) + "thiserror.workspace = true\n",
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

    let brief = &model.seen()[0].messages[0];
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

// A design whose gate sentences name no path — the gate word in a preamble
// sentence and in the error mapping — spells the prefix in its bearer
// sentences, `bearer token checks on /api routes` and `bearer auth on
// /api`, which the reader falls to, so the gate is laid under `/api` as
// before, with no settings where those sentences spell no key.
#[tokio::test]
async fn gate_bearer() {
    let project = omnia_tree().await;
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    let mut slice = gated_slice();
    slice.design = "# Design\n\nThe program is an HTTP service: health probes without API \
                    authentication, bearer-protected order APIs, and a SQL store. The API layer \
                    applies bearer token checks on `/api` routes (REQ-001, REQ-002).\n\n## \
                    Technical logic\n\nHTTP middleware stack: health at /health without auth; \
                    bearer auth on /api; order routers under /api; global error handler mapping \
                    ValidationError to 400 invalid-request, UnauthorizedError to 401 \
                    unauthorized, NotFoundError to 404 not-found.\n"
        .to_owned();

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let reading = text(&project, "crates/orders/src/reading.rs");
    for carried in [
        OMNIA_GATE_ERROR,
        "pub(crate) async fn read(\n    headers: HeaderMap, Path(id): Path<String>,\n) -> \
         std::result::Result<Json<ReadOutput>, GateError> {\n    authenticate(&headers).await?;\n",
    ] {
        assert!(reading.contains(carried), "the part carries `{carried}`: {reading}");
    }
    assert!(!reading.contains("GateSettings"), "no key is spelled, so no settings: {reading}");
    let health = text(&project, "crates/health/src/orders_reading.rs");
    assert!(!health.contains("authenticate"), "the gate stays under `/api`: {health}");
}

// A second stem's slice with one route under `/api`, built after the stem
// that holds the gate.
fn customers_slice() -> Slice {
    let mut slice = slice_for("customers-reading", &["customers.read"]);
    slice.requirements[0].trigger = Some(routed("GET", "/api/customers/{id}"));
    slice.requirements[0].scenarios = vec![Scenario {
        name: "A customer is returned by its id".to_owned(),
        given: vec!["a customer 7".to_owned()],
        when: "GET /api/customers/7 is called".to_owned(),
        then: "the customer is answered".to_owned(),
        and: Vec::new(),
    }];
    OMNIA_GATED_DESIGN.clone_into(&mut slice.design);
    slice.brief = vec!["Reads customers.".to_owned()];
    slice
}

// A stem whose routes fall under a prefix another stem's gate already
// guards imports that gate: the module takes `GateError` and `authenticate`
// from the holding crate, its manifest names that crate by path, its
// handlers call the gate as laid, its tests seed the gate's keys and send
// the credential, and nothing of the gate is laid again.
#[tokio::test]
async fn gate_existing() {
    let project = omnia_tree().await;
    let mut first = slice_for("orders-reading", &["orders.read"]);
    first.requirements[0].trigger = Some(routed("GET", "/api/orders/{id}"));
    first.design = OMNIA_GATED_DESIGN.to_owned();
    first.brief = vec!["Reads orders.".to_owned()];
    let laid = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &laid, &first).await.expect("the gating stem's turn");
    laid.assert_exhausted();

    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &model, &customers_slice()).await.expect("the importing turn");
    model.assert_exhausted();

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
            "omnia-sdk.workspace = true\norders = { path = \
                                              \"../orders\" }\n"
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
    let brief = &model.seen()[0].messages[0];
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

// A stem crate exporting a function over the headers outside the laid
// shape is named to the turn instead of a gate: nothing of the gate is laid
// or imported, the handlers are laid ungated, and the brief says what to
// call.
#[tokio::test]
async fn gate_named() {
    let project = omnia_tree().await;
    let plain = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &plain, &omnia_slice()).await.expect("the first stem's turn");
    plain.assert_exhausted();
    project.write(
        "crates/orders/src/reading.rs",
        format!(
            "{OMNIA_MODULE}\n/// Whether the headers carry an accepted bearer.\npub fn \
             check_bearer(headers: &axum::http::HeaderMap) -> bool {{\n    \
             headers.contains_key(\"authorization\")\n}}\n"
        )
        .as_bytes(),
    );
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &model, &customers_slice()).await.expect("the named gate's turn");
    model.assert_exhausted();

    let module = text(&project, "crates/customers/src/reading.rs");
    for absent in ["HeaderMap", "authenticate", "GateError", "check_bearer"] {
        assert!(!module.contains(absent), "nothing of the gate is laid: {module}");
    }
    assert_eq!(
        text(&project, "crates/customers/Cargo.toml"),
        OMNIA_MANIFEST.replace("orders", "customers"),
        "no crate is named for a gate the laid code does not call"
    );
    let brief = &model.seen()[0].messages[0];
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

// A later serial slice of the part whose held module declares the gate
// appends its handlers calling it, imports nothing of it again, lays no
// second gate, and keeps the held settings and error; the brief says the
// gate stands from the earlier slice.
#[tokio::test]
async fn gate_held() {
    let project = omnia_tree().await;
    let mut first = slice_for("orders-reading", &["orders.read"]);
    first.requirements[0].trigger = Some(routed("GET", "/api/orders/{id}"));
    first.index = 1;
    first.count = 2;
    first.design = OMNIA_GATED_DESIGN.to_owned();
    first.brief = vec!["Reads orders.".to_owned()];
    let laid = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &laid, &first).await.expect("the first slice's turn");
    laid.assert_exhausted();
    let held = text(&project, "crates/orders/src/reading.rs");

    let mut second = slice_for("orders-reading", &["orders.create"]);
    second.requirements[0].id = "REQ-002".to_owned();
    second.requirements[0].statement = vec!["Creates the order the body states.".to_owned()];
    second.requirements[0].trigger = Some(routed("POST", "/api/orders"));
    second.index = 2;
    second.count = 2;
    second.design = OMNIA_GATED_DESIGN.to_owned();
    second.brief = vec!["Reads orders.".to_owned()];
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &model, &second).await.expect("the second slice's turn");
    model.assert_exhausted();

    let module = text(&project, "crates/orders/src/reading.rs");
    for kept in [OMNIA_GATE_ERROR, OMNIA_GATE] {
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
        OMNIA_MANIFEST.replace(
            "[dependencies]\naxum.workspace = true\n",
            "[dependencies]\nanyhow.workspace = true\naxum.workspace = true\n"
        ) + "thiserror.workspace = true\n",
        "the held manifest already names the error crates"
    );
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
    let brief = &model.seen()[0].messages[0];
    assert!(
        brief.contains(
            "The gate under `/api` stands in `crates/orders/src/reading.rs` from an earlier \
             slice, and every handler of this slice under `/api` takes `headers: HeaderMap`,"
        ),
        "the brief says the gate stands: {brief}"
    );
    assert!(!brief.contains("The gate `authenticate` in"), "no gate marker to fill: {brief}");
}

// A turn that fills a handler behind the gate while the gate itself still
// holds its stub is refused with the gate's line named, since every request
// to the handler would panic there; the turn that fills the gate is
// accepted.
#[tokio::test]
async fn gate_unfilled() {
    let project = omnia_tree().await;
    let mut slice = slice_for("orders-reading", &["orders.read"]);
    slice.requirements[0].statement = vec!["Answers the order by its id.".to_owned()];
    slice.requirements[0].trigger = Some(routed("GET", "/api/orders/{id}"));
    slice.design = OMNIA_GATED_DESIGN.to_owned();
    slice.brief = vec!["Reads orders.".to_owned()];
    let handler_marker = "    let _ = &id;\n    todo!(\"REQ-001 orders.read: the handler\")\n";
    let handler_filled = "    let _ = &id;\n    Ok(Json(ReadOutput {}))\n";
    let gate_marker = "    let _ = headers;\n    todo!(\"authenticate: the gate under /api\")\n";
    let gate_filled = "    let settings = GateSettings::load().await?;\n    let bearer = headers\n        \
                       .get(axum::http::header::AUTHORIZATION)\n        .and_then(|value| \
                       value.to_str().ok())\n        .and_then(|value| \
                       value.strip_prefix(settings.bearer_prefix.as_str()))\n        \
                       .ok_or(GateError::Unauthorized)?;\n    if \
                       settings.api_tokens.split(',').any(|token| token == bearer) {\n        \
                       Ok(())\n    } else {\n        Err(GateError::Unauthorized)\n    }\n";
    let report = r#"{"covered": [], "written": ["crates/orders/src/reading.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([Edit::new(
                "crates/orders/src/reading.rs",
                handler_marker,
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
    for carried in [
        "a handler under the gate's prefix is filled while the gate it calls first is still \
         the scaffold's stub, so every request to it would panic at the gate: fill \
         `authenticate` in `crates/orders/src/reading.rs` through `edit_files` under its \
         marker key, `authenticate: the gate under <prefix>`,"
            .to_owned(),
        format!(
            "crates/orders/src/reading.rs:{gate_at}: `authenticate` holds its `todo!` while a \
             handler calling it is filled"
        ),
    ] {
        assert!(correction.contains(&carried), "the correction carries `{carried}`: {correction}");
    }
}
