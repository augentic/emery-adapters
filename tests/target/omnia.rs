#[path = "omnia/checks.rs"]
mod checks;
#[path = "omnia/gate.rs"]
mod gate;
#[path = "omnia/routes.rs"]
mod routes;
#[path = "omnia/scaffold.rs"]
mod scaffold;
#[path = "omnia/serial.rs"]
mod serial;
#[path = "omnia/shapes.rs"]
mod shapes;
#[path = "omnia/topics.rs"]
mod topics;
#[path = "omnia/types.rs"]
mod types;

use super::{DesignType, OMNIA, Scenario, Scratch, Slice, routed, scratch, slice_for, text};

// The report of the routed slice's turn: the handler and the test the
// adapter scaffolded, filled, and the topic table the turn added a constant to.
const OMNIA_REPORT: &str = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs", "crates/common/src/topic.rs"]}"#;
// The marker the adapter scaffolds for the default slice's requirement, which
// states no route, and the body a turn puts in its place.
const OMNIA_FUNCTION_MARKER: &str =
    "    todo!(\"REQ-001 orders.get-id.return-order: the behaviour\")\n";
const OMNIA_FUNCTION_FILLED: &str = "    Ok(())\n";
// The handler and test markers the adapter scaffolds for the routed slice, each
// the block the brief quotes for the edit's `find`, and the bodies a turn puts
// in their place, the test's `#[ignore]` line gone and its act lines kept.
const OMNIA_HANDLER_MARKER: &str =
    "    let _ = &id;\n    todo!(\"REQ-001 orders.read: the handler\")\n";
const OMNIA_HANDLER_FILLED: &str = "    let _ = (&id, common::topic::ORDER_PLACED);\n    let _ = \
                                    omnia_sdk::keyvalue::default().await?.read(\"orders.42\").await?;\n    \
                                    Ok(Json(ReadOutput {}))\n";
const OMNIA_TEST_MARKER: &str = "#[ignore = \"REQ-001 An order is returned by its id: \
                                 unfilled\"]\nasync fn an_order_is_returned_by_its_id() {\n    \
                                 let id = \"<id>\";\n    let runtime = \
                                 boot(backends().await).await;\n    let request = \
                                 Request::get(format!(\"/orders/{id}\")).body(Bytes::new()).\
                                 expect(\"request\");\n    let (status, body) = call(&runtime, \
                                 request).await;\n    runtime.shutdown();\n    let _ = (&status, \
                                 &body);\n    todo!(\"REQ-001 An order is returned by its id: \
                                 arrange, act, assert\")\n}\n";
const OMNIA_TEST_FILLED: &str = "async fn an_order_is_returned_by_its_id() {\n    let runtime = \
                                 boot(backends().await).await;\n    let request = \
                                 Request::get(\"/orders/42\").body(Bytes::new()).\
                                 expect(\"request\");\n    let (status, _body) = call(&runtime, \
                                 request).await;\n    runtime.shutdown();\n    assert_eq!(status, \
                                 StatusCode::OK);\n}\n";
// The lines the omnia slice adds to the seed's lists, each after the anchor
// the seeded file holds: the topic table's constant at its end, the stem's
// `handlers()` under the comment heading the root router's array, which
// keeps the array one entry per line, and the stem's crate after
// `omnia-sdk.workspace = true` in the root manifest.
const OMNIA_TABLE_LINE: &str =
    "\n/// An order was placed.\npub const ORDER_PLACED: &str = \"order-placed\";\n";
const OMNIA_ROOT_ANCHOR: &str = "    Handlers::from([\n        // one `<stem>::handlers(),` per \
                                 stem, each added at the end\n    ])\n    .into_router()\n";
const OMNIA_ROOT_LINE: &str = "    Handlers::from([\n        // one `<stem>::handlers(),` per \
                               stem, each added at the end\n        orders::handlers(),\n    \
                               ])\n    .into_router()\n";
const OMNIA_PATH_CRATE_ANCHOR: &str = "omnia-sdk.workspace = true\n";
const OMNIA_PATH_CRATE_LINE: &str = "orders = { path = \"crates/orders\" }\n";
const OMNIA_FAILED: &str = r#"{"passed": false, "failures": ["check 2 (cargo test --workspace): crates/orders/tests/reading.rs — `an_order_with_no_items_is_refused` fails: expected `bad_request`, got Ok"]}"#;
// A pin of the root manifest and the edit a turn might put to it.
const OMNIA_PIN: &str = "omnia-sdk = \"0.38.1\"\n";
const OMNIA_PIN_EDITED: &str = "omnia-sdk = \"0.39.0\"\n";

// A reference table's element type and the table itself as a TypeScript
// source declares them, the table's third row spelled in single quotes
// with an apostrophe escaped.
const OMNIA_ZONE_SIGNATURE: &str = "export interface DeliveryZone {\n  from: string;\n  to: \
                                     string;\n  zone: string;\n  courier: string;\n  minDays: \
                                     number;\n  rural: boolean;\n}";
const OMNIA_ZONES_TABLE: &str = "export const ZONES: readonly DeliveryZone[] = [\n  { from: \
                                 \"0110\", to: \"0139\", zone: \"northland-kerikeri\", courier: \
                                 \"nzpost\", minDays: 2, rural: false },\n  { from: \"0140\", to: \
                                 \"0149\", zone: \"northland-warkworth\", courier: \"nzpost\", \
                                 minDays: 3, rural: true },\n  { from: '0150', to: '0199', zone: \
                                 'o\\'hara', courier: \"nzpost\", minDays: 3, rural: true },\n];";
// The table's data module as the adapter lays it, the rows one object per
// line in one constant.
const OMNIA_ZONES_DATA: &str = "[\n  {\"from\": \"0110\", \"to\": \"0139\", \"zone\": \
                                \"northland-kerikeri\", \"courier\": \"nzpost\", \"minDays\": 2, \
                                \"rural\": false},\n  {\"from\": \"0140\", \"to\": \"0149\", \
                                \"zone\": \"northland-warkworth\", \"courier\": \"nzpost\", \
                                \"minDays\": 3, \"rural\": true},\n  {\"from\": \"0150\", \"to\": \
                                \"0199\", \"zone\": \"o'hara\", \"courier\": \"nzpost\", \
                                \"minDays\": 3, \"rural\": true}\n]\n";
// The fn reading the table, as the adapter lays it.
const OMNIA_ZONES_READER: &str = "/// The design type `orders.ZONES`, its rows the file \
                                  `data/zones.json`.\n///\n/// ```text\n/// export const ZONES: \
                                  readonly DeliveryZone[] = [\n/// ```\n///\n/// # \
                                  Errors\n///\n/// A row of the file that `DeliveryZone` does \
                                  not read.\npub fn zones() -> Result<Vec<DeliveryZone>> {\n    \
                                  serde_json::from_str(include_str!(\"../data/zones.json\"))\n        \
                                  .map_err(|error| Error::server_error(\"data\", \
                                  error.to_string()))\n}\n";
// A consumer of `order-placed` as a turn fills one, writing the delivery's
// order under its id.
const OMNIA_PLACED_CONSUMER: &str = "/// A delivery of `order-placed`.\n#[derive(Debug, \
                                     Deserialize)]\npub struct OnPlacedInput {\n    /// The \
                                     order's id.\n    pub id: String,\n}\n\npub(crate) async fn \
                                     on_placed(input: OnPlacedInput) -> Result<()> {\n    \
                                     omnia_sdk::keyvalue::default()\n        .await?\n        \
                                     .write(&format!(\"orders.{}\", input.id), b\"placed\", \
                                     None)\n        .await?;\n    Ok(())\n}\n";
// A design whose rules gate the routes under `/api`: the prefix spelled in
// its gate sentences more often than `/health`, the keys the gate reads, and
// the code it refuses with, beside a store paragraph that names no gate.
const OMNIA_GATED_DESIGN: &str = "# Design\n\n## APIs and integrations\n\nInbound HTTP surfaces \
                                  (from typescript): GET /health/live (REQ-003); GET \
                                  /api/orders/{id} (REQ-001); POST /api/orders (REQ-002). \
                                  Authenticate mounts only under /api.\n\nStore role: a SQL \
                                  database over DATABASE_URL (required). Authentication for \
                                  the store is [unknown].\n\n## Technical logic\n\nBearer \
                                  authentication gates /api: a missing or unknown token yields \
                                  401 (REQ-001, REQ-002). Typed failures map to not-found, \
                                  invalid-request, unauthorized, or conflict responses. \
                                  Liveness lives under /health (REQ-003).\n\nauthenticate \
                                  reads the authorization header, requires BEARER_PREFIX \
                                  \"Bearer \", trims the remainder, and accepts it only when it \
                                  is in API_TOKENS; otherwise it answers 401 { error: \
                                  \"unauthorized\" }. Mounted only under /api.\n";
// The gate's error as the adapter lays it under `/api` and the design's code.
const OMNIA_GATE_ERROR: &str = "/// Why the gate under `/api` refused a request.\n#[derive(Debug, \
                                thiserror::Error)]\npub enum GateError {\n    /// The request \
                                carried no accepted credential.\n    \
                                #[error(\"unauthorized\")]\n    Unauthorized,\n    /// The \
                                settings or a capability failed.\n    \
                                #[error(transparent)]\n    Host(#[from] \
                                omnia_sdk::Error),\n}\n\nimpl From<anyhow::Error> for GateError \
                                {\n    fn from(error: anyhow::Error) -> Self {\n        \
                                Self::Host(error.into())\n    }\n}\n\nimpl IntoResponse for \
                                GateError {\n    fn into_response(self) -> Response {\n        \
                                match self {\n            Self::Unauthorized => {\n                \
                                let body = serde_json::json!({ \"error\": \"unauthorized\" \
                                });\n                (StatusCode::UNAUTHORIZED, \
                                Json(body)).into_response()\n            }\n            \
                                Self::Host(inner) => inner.into_response(),\n        }\n    \
                                }\n}\n";
// The gate's function as the adapter lays it: the signature every handler
// under the prefix calls, over the marker the turn fills.
const OMNIA_GATE: &str = "/// The gate every route under `/api` passes first, as the design's \
                          rules state it.\n///\n/// # Errors\n///\n/// [`GateError::Unauthorized`] \
                          where the request carries no accepted credential.\npub async fn \
                          authenticate(headers: &HeaderMap) -> std::result::Result<(), GateError> \
                          {\n    let _ = headers;\n    todo!(\"authenticate: the gate under \
                          /api\")\n}\n";

// The `orders` stem's manifest as the adapter scaffolds it for the stem's first
// slice: the layout's one text, its `[dependencies]` the four fixed lines.
const OMNIA_MANIFEST: &str = "[package]\nname = \"orders\"\ndescription = \"The `orders` \
                              stem\"\npublish.workspace = true\nedition.workspace = \
                              true\nrust-version.workspace = true\nversion.workspace = \
                              true\n\n[lints]\nworkspace = true\n\n[[example]]\nname = \
                              \"orders-guest\"\npath = \"guest.rs\"\ncrate-type = \
                              [\"cdylib\"]\n\n[build-dependencies]\nomnia-test = { workspace = \
                              true, features = [\"build\"] }\n\n# Target-gated so the guest's \
                              wasm32 dependency graph never sees the host.\n[target.'cfg(not(\
                              target_arch = \"wasm32\"))'.dev-dependencies]\nbytes.workspace = \
                              true\nomnia.workspace = true\nomnia-test = { workspace = true, \
                              features = [\"host\"] }\nomnia-wasi-blobstore.workspace = \
                              true\nomnia-wasi-config.workspace = \
                              true\nomnia-wasi-docstore.workspace = \
                              true\nomnia-wasi-http.workspace = \
                              true\nomnia-wasi-identity.workspace = \
                              true\nomnia-wasi-keyvalue.workspace = \
                              true\nomnia-wasi-messaging.workspace = \
                              true\nomnia-wasi-otel.workspace = \
                              true\nomnia-wasi-sql.workspace = \
                              true\nomnia-wasi-websocket.workspace = true\ntokio.workspace = \
                              true\n\n# One line per crate the stem's files use, each added at \
                              the end.\n[dependencies]\naxum.workspace = true\nomnia-sdk.\
                              workspace = true\nserde.workspace = true\nserde_json.workspace = \
                              true\n";
const OMNIA_BUILD: &str = "//! Compiles `guest.rs`, the stem's handlers as one component, to\n\
                           //! `wasm32-wasip3` for the suites under `tests/`, and generates \
                           `gen.rs`\n//! with its path constant (`ORDERS_GUEST`) for them to \
                           `include!`.\n\nfn main() {\n    \
                           omnia_test::build::Components::in_workspace(\"../..\")\n        \
                           .package(\"orders\")\n        .examples([\"orders-guest\"])\n        \
                           // `Cargo.lock` is outside the dep-info the nested build emits.\n        \
                           .track([\"Cargo.lock\"])\n        .build()\n        \
                           .write_gen(\"gen.rs\");\n}\n";
const OMNIA_GUEST: &str = "//! The stem's handlers as one component, for the suites under \
                           `tests/`.\n\n#![cfg(target_arch = \"wasm32\")]\n\nuse \
                           omnia_sdk::{Router, http, messaging};\n\nfn router() -> Router {\n    \
                           orders::handlers().into_router()\n}\n\nhttp::export!(router);\n\
                           messaging::export!(router);\n";
const OMNIA_SUPPORT: &str = "//! The stem's component, booted over the backends a suite \
                             seeds.\n\nuse omnia::{Provides, Runtime};\nuse \
                             omnia_test::host::{Backends, Deployment, precompiled};\nuse \
                             omnia_wasi_blobstore::WasiBlobStore;\nuse \
                             omnia_wasi_config::WasiConfig;\nuse \
                             omnia_wasi_docstore::WasiDocStore;\nuse \
                             omnia_wasi_http::WasiHttp;\nuse \
                             omnia_wasi_identity::WasiIdentity;\nuse \
                             omnia_wasi_keyvalue::WasiKeyValue;\nuse \
                             omnia_wasi_messaging::WasiMessaging;\nuse \
                             omnia_wasi_otel::WasiOtel;\nuse omnia_wasi_sql::WasiSql;\nuse \
                             omnia_wasi_websocket::WasiWebSocket;\n\ninclude!(concat!(env!(\
                             \"OUT_DIR\"), \"/gen.rs\"));\n\nconst _: () = {\n    let _ = \
                             boot::<Backends>;\n};\n\n/// Boots the stem's component over \
                             `backends`, with every host it imports.\npub async fn \
                             boot<B>(backends: B) -> Runtime<B>\nwhere\n    B: \
                             Provides<WasiBlobStore>\n        + Provides<WasiConfig>\n        + \
                             Provides<WasiDocStore>\n        + Provides<WasiHttp>\n        + \
                             Provides<WasiIdentity>\n        + Provides<WasiKeyValue>\n        + \
                             Provides<WasiMessaging>\n        + Provides<WasiOtel>\n        + \
                             Provides<WasiSql>\n        + Provides<WasiWebSocket>,\n{\n    let \
                             guest = precompiled(ORDERS_GUEST).expect(\"guest precompiles\");\n    \
                             Deployment::new()\n        .guest(\"orders\", guest)\n        \
                             .boot(backends, |deployment| {\n            \
                             deployment.host::<WasiBlobStore>()?;\n            \
                             deployment.host::<WasiConfig>()?;\n            \
                             deployment.host::<WasiDocStore>()?;\n            \
                             deployment.host::<WasiHttp>()?;\n            \
                             deployment.host::<WasiIdentity>()?;\n            \
                             deployment.host::<WasiKeyValue>()?;\n            \
                             deployment.host::<WasiMessaging>()?;\n            \
                             deployment.host::<WasiOtel>()?;\n            \
                             deployment.host::<WasiSql>()?;\n            \
                             deployment.host::<WasiWebSocket>()?;\n            Ok(())\n        \
                             })\n        .await\n        .expect(\"runtime boots\")\n}\n";
// The line a consuming stem's manifest carries among the four, naming the
// crate whose topic table the part's registration reads.
const OMNIA_TOPIC_DEPENDENCY: &str = "common.workspace = true\n";
// The `orders` stem's entry as the adapter scaffolds it for the routed slice: the
// part's line, then the `handlers()` the root router lists, the part's
// handlers its one entry.
const OMNIA_ENTRY: &str = "//! # orders\n//!\n//! The `orders` stem.\n\npub mod reading;\n\nuse \
                           omnia_sdk::Handlers;\n\n/// The stem's handlers, merged onto the root \
                           router.\npub fn handlers() -> Handlers {\n    \
                           Handlers::from([reading::handlers()])\n}\n";
// The routed slice's part as the adapter scaffolds it: the module doc from the
// plan's brief, the imports its handler needs, the path constant and the
// `handlers()` over it, the owned design type laid from its signature with
// the signature fenced in its doc, the handler's output over the route, and
// the handler under its requirement, its path parameter extracted and its
// body the marker.
const OMNIA_MODULE: &str = "//! Reads an order by its id.\n\nuse axum::Json;\nuse \
                            axum::extract::Path;\nuse axum::routing::get;\nuse \
                            omnia_sdk::{Handlers, Result};\nuse serde::{Deserialize, \
                            Serialize};\n\n// The paths the part serves.\npub(crate) const \
                            ORDERS_ID: &str = \"/orders/{id}\";\n\npub(crate) fn handlers() -> \
                            Handlers {\n    Handlers::new().route(ORDERS_ID, get(read))\n}\n\n/// \
                            The design type `orders.Order`.\n///\n/// ```text\n/// interface \
                            Order {\n///   id: string;\n/// }\n/// ```\n#[derive(Debug, Clone, \
                            PartialEq, Eq, Serialize, Deserialize)]\npub struct Order {\n    /// \
                            The `id` field.\n    pub id: String,\n}\n\n/// The output of `GET \
                            /orders/{id}`.\n#[derive(Debug, Serialize)]\npub struct ReadOutput \
                            {}\n\n// REQ-001 orders.read: Answers the order by its \
                            id.\npub(crate) async fn read(Path(id): Path<String>) -> \
                            Result<Json<ReadOutput>> {\n    let _ = &id;\n    todo!(\"REQ-001 \
                            orders.read: the handler\")\n}\n";
// The routed slice's tests as the adapter scaffolds them: the prelude over the
// host backends with `support::boot` and the request helper the routed scenario
// calls through, then one ignored test per scenario, the scenario's steps in a
// comment above it and its request laid from the typed route before its
// marker.
const OMNIA_TESTS: &str = "//! The acceptance scenarios of the `reading` part of the `orders` \
                           stem, over the host backends.\n\nmod support;\n\nuse \
                           axum::http::{Request, StatusCode};\nuse bytes::Bytes;\nuse \
                           omnia::{Provides, Runtime};\nuse omnia_test::host::{Backends, \
                           send};\nuse omnia_wasi_http::WasiHttp;\nuse serde_json::Value;\nuse \
                           support::boot;\n\n// The backends every scenario starts from: set a \
                           setting or a double on them in the arrangement.\nasync fn backends() \
                           -> Backends {\n    Backends::defaults().await\n}\n\n// One request \
                           through the stem's component, answered as its status and its body as \
                           JSON:\n// `Value::Null` for an empty body, the text as a \
                           `Value::String` where it is not JSON.\nasync fn call<B: \
                           Provides<WasiHttp>>(\n    runtime: &Runtime<B>, request: \
                           Request<Bytes>,\n) -> (StatusCode, Value) {\n    let response = \
                           send(runtime, request).await.expect(\"request served\");\n    let \
                           status = response.status();\n    let body = response.into_body();\n    \
                           let body = if body.is_empty() {\n        Value::Null\n    } else {\n        \
                           serde_json::from_slice(&body)\n            .unwrap_or_else(|_| \
                           Value::String(String::from_utf8_lossy(&body).into_owned()))\n    };\n    \
                           (status, body)\n}\n\n// REQ-001 orders.read: An order is returned by \
                           its id\n//   Given an order 42\n//   When GET /orders/42 is called\n//   \
                           Then the order is answered\n#[tokio::test]\n#[ignore = \"REQ-001 An \
                           order is returned by its id: unfilled\"]\nasync fn \
                           an_order_is_returned_by_its_id() {\n    let id = \"<id>\";\n    let \
                           runtime = boot(backends().await).await;\n    let request = \
                           Request::get(format!(\"/orders/{id}\")).body(Bytes::new()).\
                           expect(\"request\");\n    let (status, body) = call(&runtime, \
                           request).await;\n    runtime.shutdown();\n    let _ = (&status, \
                           &body);\n    todo!(\"REQ-001 An order is returned by its id: arrange, \
                           act, assert\")\n}\n";
// The default slice's part as the adapter scaffolds it: its requirement states no
// route, so the part is one `pub fn` with a marker and no `handlers()`.
const OMNIA_FUNCTION_MODULE: &str = "//! The `reading` part of the `orders` stem.\n\nuse \
                                     omnia_sdk::Result;\n\n// REQ-001 \
                                     orders.get-id.return-order: The behaviour \
                                     `orders.get-id.return-order` states.\n/// The behaviour \
                                     `orders.get-id.return-order` states.\n///\n/// # \
                                     Errors\n///\n/// As the requirement states.\npub fn \
                                     get_id_return_order() -> Result<()> {\n    todo!(\"REQ-001 \
                                     orders.get-id.return-order: the behaviour\")\n}\n";
// The part behind the entry: its path as a `pub(crate)` constant, its
// `handlers()` over a route and a topic, and its handlers, `pub(crate)` so
// one the stem never registers is the compiler's to refuse.
const OMNIA_PART: &str = "//! Reads orders.\n\nuse axum::Json;\nuse axum::extract::Path;\nuse \
                          axum::routing::get;\nuse common::topic;\nuse omnia_sdk::{Handlers, \
                          Result};\n\npub(crate) const ORDER: &str = \
                          \"/orders/{id}\";\n\npub(crate) fn handlers() -> Handlers {\n    \
                          Handlers::new().route(ORDER, get(get_order)).topic(topic::ORDER_PLACED, \
                          on_placed)\n}\n\npub(crate) async fn get_order(Path(id): Path<String>) \
                          -> Result<Json<Order>> {\n    todo!()\n}\n\npub(crate) async fn \
                          on_placed(input: Order) -> Result<()> {\n    todo!()\n}\n";

// The slice the omnia scaffold is asserted over: one requirement under the
// `orders` stem served at a typed route its statement does not spell, with
// one scenario, owning one design type, with a one-paragraph brief.
fn omnia_slice() -> Slice {
    let mut slice = slice_for("orders-reading", &["orders.read"]);
    slice.requirements[0].statement = vec!["Answers the order by its id.".to_owned()];
    slice.requirements[0].trigger = Some(routed("GET", "/orders/{id}"));
    slice.requirements[0].scenarios = vec![Scenario {
        name: "An order is returned by its id".to_owned(),
        given: vec!["an order 42".to_owned()],
        when: "GET /orders/42 is called".to_owned(),
        then: "the order is answered".to_owned(),
        and: Vec::new(),
    }];
    slice.types = vec![DesignType {
        key: "orders.Order".to_owned(),
        signature: "interface Order {\n  id: string;\n}".to_owned(),
    }];
    slice.brief = vec!["Reads an order by its id.".to_owned()];
    slice
}

// The edit that fills the function the adapter scaffolded for the default slice.
const fn fill_function() -> (&'static str, &'static str, &'static str) {
    ("crates/orders/src/reading.rs", OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_FILLED)
}

// One `edit_files` call declaring a second module a turn writes under `stem`
// in the entry the scaffold wrote with the slice's one `pub mod` line, `part`'s.
fn declare_module(stem: &str, part: &str, module: &str) -> (&'static str, String) {
    let edit = serde_json::json!({
        "path": format!("crates/{stem}/src/lib.rs"),
        "find": format!("pub mod {part};\n"),
        "replace": format!("pub mod {module};\npub mod {part};\n"),
    });
    ("edit_files", serde_json::json!({ "edits": [edit] }).to_string())
}

// A tree holding every file of the seed, as the engine's holds it once the
// adapter has initialised the repository and before any slice builds.
async fn omnia_tree() -> Scratch {
    let project = scratch();
    OMNIA.init(&project).await.expect("init over the empty tree");
    project
}

fn omnia_seed(path: &str) -> String {
    omnia_template::entry(path).unwrap_or_else(|| panic!("the seed holds `{path}`")).body.to_owned()
}

// The seed's root manifest with the `orders` stem's line after its anchor.
fn omnia_manifest_with_orders() -> String {
    omnia_seed("Cargo.toml").replace(
        OMNIA_PATH_CRATE_ANCHOR,
        &format!("{OMNIA_PATH_CRATE_ANCHOR}{OMNIA_PATH_CRATE_LINE}"),
    )
}

// The seed's root entry with the `orders` stem's handlers as the one entry
// of the router's array, under the comment that heads it.
fn omnia_root_with_orders() -> String {
    omnia_seed("src/lib.rs").replace(OMNIA_ROOT_ANCHOR, OMNIA_ROOT_LINE)
}

// Every file at `paths` parses as Rust, so the skeleton a turn edits is
// one the compiler reads.
fn assert_parses(project: &Scratch, paths: &[&str]) {
    for path in paths {
        let source = text(project, path);
        if let Err(err) = syn::parse_file(&source) {
            panic!("`{path}` does not parse as Rust: {err}\n{source}");
        }
    }
}

fn line_of(text: &str, needle: &str) -> usize {
    text.lines()
        .position(|line| line.contains(needle))
        .map_or_else(|| panic!("`{needle}` is a line of:\n{text}"), |index| index + 1)
}

// The `orders` stem's entry for a stem whose parts register nothing: the
// `handlers()` array empty.
fn omnia_function_entry() -> String {
    OMNIA_ENTRY.replace("reading::handlers()", "")
}
