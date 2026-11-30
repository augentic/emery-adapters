//! Tests each shipped target adapter component against a scripted model.

#![cfg(not(target_arch = "wasm32"))]

mod support;

use std::collections::BTreeSet;
use std::marker::PhantomData;
use std::os::unix::fs::symlink;
use std::path::Path;

use emery_sdk::target::{
    DesignType, Grant, Report, Requirement, Scenario, Slice, TargetAdapter, Verdict, capability,
};
use emery_sdk::{Doc, Error, Route, Trigger, body};
use omnia::ExitStatus;
use omnia_sdk::{ErrorBody, ErrorKind};
use omnia_test::SeenWorker;
use omnia_test::host::{Scratch, ScriptedModel, scratch};

const PASSED: &str = r#"{"passed": true, "failures": []}"#;

const TYPESCRIPT_REPORT: &str = r#"{"covered": ["REQ-001"], "written": ["src/orders/reading/package.json", "src/orders/reading/index.ts", "src/orders/index.ts", "src/index.ts", "test/orders/reading.test.ts"]}"#;
const TYPESCRIPT_FAILED: &str = r#"{"passed": false, "failures": ["check 3 (npm test): 1 failing: an order with no items is refused"]}"#;

// The files the one scripted `write_files` call writes for the TypeScript
// target: a part of the `orders` stem in its own directory, with its
// manifest, its line in the stem's list and the stem's in the entry, and its
// test beside the stem's.
const TYPESCRIPT_WRITTEN: [(&str, &str); 5] = [
    ("src/orders/reading/package.json", "{ \"name\": \"@app/orders-reading\" }\n"),
    ("src/orders/reading/index.ts", "export function getOrder() {}\n"),
    ("src/orders/index.ts", "export * as reading from \"./reading/index.ts\";\n"),
    ("src/index.ts", "export * as orders from \"./orders/index.ts\";\n"),
    ("test/orders/reading.test.ts", "import { test } from \"node:test\";\n"),
];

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
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
const OMNIA_FAILED: &str = r#"{"passed": false, "failures": ["check 2 (cargo test --workspace): crates/orders/tests/reading.rs — `an_order_with_no_items_is_refused` fails: expected `bad_request`, got Ok"]}"#;
// A pin of the root manifest and the edit a turn might put to it.
const OMNIA_PIN: &str = "omnia-sdk = \"0.38.1\"\n";
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
const OMNIA_PIN_EDITED: &str = "omnia-sdk = \"0.39.0\"\n";

// A reference table's element type and the table itself as a TypeScript
// source declares them, the table's third row spelled in single quotes
// with an apostrophe escaped.
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
const OMNIA_ZONE_SIGNATURE: &str = "export interface DeliveryZone {\n  from: string;\n  to: \
                                     string;\n  zone: string;\n  courier: string;\n  minDays: \
                                     number;\n  rural: boolean;\n}";
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
const OMNIA_ZONES_TABLE: &str = "export const ZONES: readonly DeliveryZone[] = [\n  { from: \
                                 \"0110\", to: \"0139\", zone: \"northland-kerikeri\", courier: \
                                 \"nzpost\", minDays: 2, rural: false },\n  { from: \"0140\", to: \
                                 \"0149\", zone: \"northland-warkworth\", courier: \"nzpost\", \
                                 minDays: 3, rural: true },\n  { from: '0150', to: '0199', zone: \
                                 'o\\'hara', courier: \"nzpost\", minDays: 3, rural: true },\n];";
// The table's data module as the adapter lays it, the rows one object per
// line in one constant.
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
const OMNIA_ZONES_DATA: &str = "[\n  {\"from\": \"0110\", \"to\": \"0139\", \"zone\": \
                                \"northland-kerikeri\", \"courier\": \"nzpost\", \"minDays\": 2, \
                                \"rural\": false},\n  {\"from\": \"0140\", \"to\": \"0149\", \
                                \"zone\": \"northland-warkworth\", \"courier\": \"nzpost\", \
                                \"minDays\": 3, \"rural\": true},\n  {\"from\": \"0150\", \"to\": \
                                \"0199\", \"zone\": \"o'hara\", \"courier\": \"nzpost\", \
                                \"minDays\": 3, \"rural\": true}\n]\n";
// The fn reading the table, as the adapter lays it.
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
const OMNIA_GATE: &str = "/// The gate every route under `/api` passes first, as the design's \
                          rules state it.\n///\n/// # Errors\n///\n/// [`GateError::Unauthorized`] \
                          where the request carries no accepted credential.\npub async fn \
                          authenticate(headers: &HeaderMap) -> std::result::Result<(), GateError> \
                          {\n    let _ = headers;\n    todo!(\"authenticate: the gate under \
                          /api\")\n}\n";

// The three root files the node target's initialisation scaffolds, as the crate
// embeds them.
const NODE_SEED: [(&str, &str); 3] = [
    (".gitignore", include_str!("../adapters/node/seed/.gitignore")),
    ("package.json", include_str!("../adapters/node/seed/package.json")),
    ("tsconfig.json", include_str!("../adapters/node/seed/tsconfig.json")),
];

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
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
const OMNIA_PART: &str = "//! Reads orders.\n\nuse axum::Json;\nuse axum::extract::Path;\nuse \
                          axum::routing::get;\nuse common::topic;\nuse omnia_sdk::{Handlers, \
                          Result};\n\npub(crate) const ORDER: &str = \
                          \"/orders/{id}\";\n\npub(crate) fn handlers() -> Handlers {\n    \
                          Handlers::new().route(ORDER, get(get_order)).topic(topic::ORDER_PLACED, \
                          on_placed)\n}\n\npub(crate) async fn get_order(Path(id): Path<String>) \
                          -> Result<Json<Order>> {\n    todo!()\n}\n\npub(crate) async fn \
                          on_placed(input: Order) -> Result<()> {\n    todo!()\n}\n";

// A shipped target adapter: its name, its built component, the prose its turns
// open under, and the native `Adapter` whose `grants` its turns lower.
struct Shipped<A> {
    name: &'static str,
    component: &'static str,
    docs: &'static [Doc],
    adapter: PhantomData<fn() -> A>,
}

impl<A: TargetAdapter> Shipped<A> {
    const fn new(name: &'static str, component: &'static str, docs: &'static [Doc]) -> Self {
        Self {
            name,
            component,
            docs,
            adapter: PhantomData,
        }
    }

    // One `task` over `project`, through the component's export.
    async fn call(
        &self, project: &Scratch, task: &capability::Task, model: &ScriptedModel,
    ) -> Result<String, Error> {
        let json = serde_json::to_string(task).expect("task serialises");
        let run =
            support::build_captured(self.component, project, &["scenario", &json], model.clone())
                .await;
        if run.status == ExitStatus::SUCCESS {
            Ok(run.stdout)
        } else {
            assert!(run.stdout.is_empty(), "a failure writes nothing to stdout: {}", run.stdout);
            let body: ErrorBody = serde_json::from_str(support::envelope(&run.stderr))
                .unwrap_or_else(|err| {
                    panic!("error envelope JSON (status {:?}): {err}: {}", run.status, run.stderr)
                });
            let kind = match run.status.code_u8() {
                1 => ErrorKind::BadRequest,
                2 => ErrorKind::NotFound,
                3 => ErrorKind::ServerError,
                4 => ErrorKind::BadGateway,
                5 => ErrorKind::Conflict,
                code => panic!("unexpected exit code {code}: {}", run.stderr),
            };
            Err(Error::new(kind, body.error, body.message))
        }
    }

    // One initialisation of `project`, as the component's export puts it
    // before any slice builds into the tree.
    async fn init(&self, project: &Scratch) -> Result<(), Error> {
        let stdout = self.call(project, &capability::Task::Init, &ScriptedModel::default()).await?;
        assert!(stdout.is_empty(), "an init writes nothing to stdout: {stdout}");
        Ok(())
    }

    // One build of the slice into `project`, as the component's export puts it.
    async fn build(&self, project: &Scratch, model: &ScriptedModel) -> Result<Report, Error> {
        self.build_slice(project, model, &slice()).await
    }

    // One build of `slice` into `project`, for a scenario over a slice of its own.
    async fn build_slice(
        &self, project: &Scratch, model: &ScriptedModel, slice: &Slice,
    ) -> Result<Report, Error> {
        let stdout = self.call(project, &capability::Task::Build(slice.clone()), model).await?;
        Ok(serde_json::from_str(&stdout)
            .unwrap_or_else(|err| panic!("report JSON: {err}: {stdout}")))
    }

    // One verification of `project`, as the component's export puts it.
    async fn verify(&self, project: &Scratch, model: &ScriptedModel) -> Result<Verdict, Error> {
        let stdout = self.call(project, &capability::Task::Verify, model).await?;
        Ok(serde_json::from_str(&stdout)
            .unwrap_or_else(|err| panic!("verdict JSON: {err}: {stdout}")))
    }

    // The grant the adapter's `grants` put on a turn, as the script records it.
    fn granted() -> Option<SeenWorker> {
        let grants = A::metadata().grants;
        assert_eq!(Grant::findings(&grants), Vec::<String>::new());
        Grant::union(&grants).map(|grant| SeenWorker {
            egress: grant.egress,
            read: grant.read,
            env: grant.env,
        })
    }

    // The prompt at `path` as this build compiled it in.
    fn prompt(&self, path: &str) -> &'static str {
        body(self.docs, path).unwrap_or_else(|| panic!("`{path}` is in `{}`'s PROSE", self.name))
    }

    // One initialisation of an empty tree, then one build of `slice` writing
    // `written` through one `write_files` call where there is any, then the
    // `edits` through one `edit_files` call, and answering `report`, then
    // one verify passing, with what every target shares asserted: the init
    // puts no turn; the build turn opens under the embedded `build.md` with
    // the tree lent and both write tools beside the reference tools, its
    // brief carrying the slice; what the model wrote through the tools is
    // what the tree holds and the report names; the verify turn opens under
    // `verify.md` over the same tree, both tools declared for its repairs;
    // each turn carries the adapter's worker grant. Answers the tree, for
    // what the target's own layout must hold.
    async fn built(
        &self, slice: &Slice, written: &[(&str, &str)], edits: &[(&str, &str, &str)], report: &str,
    ) -> Scratch {
        let project = scratch();
        self.init(&project).await.expect("init over the empty tree");
        let mut calls = Vec::new();
        if !written.is_empty() {
            calls.push(write_files(written));
        }
        if !edits.is_empty() {
            calls.push(edit_files(edits));
        }
        let calls_made = calls.len();
        let model = ScriptedModel::answering([report, PASSED]).calling(0, calls);

        let report =
            self.build_slice(&project, &model, slice).await.expect("build over the lent tree");
        let verdict = self.verify(&project, &model).await.expect("verify over the built tree");
        model.assert_exhausted();

        let findings = report.findings(slice);
        assert!(findings.is_empty(), "report gate findings:\n{}", findings.join("\n"));
        assert_eq!(report.covered, ["REQ-001"], "the slice's one requirement is covered");
        assert!(verdict.passed, "the scripted verdict passes");

        let seen = model.seen();
        assert_eq!(seen.len(), 2, "the init opens none, the build one completion, the verify one");
        let build = &seen[0];
        assert!(
            build
                .system
                .as_deref()
                .is_some_and(|system| system.starts_with(self.prompt("build.md"))),
            "the compiled-in build prompt leads the system"
        );
        assert_eq!(build.workspace.as_deref(), Some(""), "the tree is lent to the build");
        for tool in ["write_files", "edit_files"] {
            assert!(
                build.tools.iter().any(|declared| declared == tool),
                "the build writes through `{tool}`: {:?}",
                build.tools
            );
        }
        assert_eq!(build.worker, Self::granted(), "the build's worker carries the adapter's grant");
        for carried in [
            "SLICE-001",
            "PART-001",
            "orders-reading",
            "REQ-001",
            "0123456789abcdef0123456789abcdef01234567",
            "## Type: Order",
        ] {
            assert!(
                build.messages[0].contains(carried),
                "the brief carries `{carried}`: {}",
                build.messages[0]
            );
        }

        let verify = &seen[1];
        assert!(
            verify
                .system
                .as_deref()
                .is_some_and(|system| system.starts_with(self.prompt("verify.md"))),
            "the compiled-in verify prompt leads the system"
        );
        assert_eq!(
            verify.workspace.as_deref(),
            Some(""),
            "the integrated tree is lent to the verify"
        );
        assert_eq!(
            model.lent(),
            [Some(project.path().to_path_buf()), Some(project.path().to_path_buf())],
            "the scratch tree is lent to both turns"
        );
        for tool in ["write_files", "edit_files"] {
            assert!(
                verify.tools.iter().any(|declared| declared == tool),
                "a verify turn repairs through `{tool}`: {:?}",
                verify.tools
            );
        }
        assert_eq!(verify.worker, Self::granted(), "the verify's worker carries the same grant");

        let calls: Vec<_> = model
            .exchanges()
            .into_iter()
            .filter(|exchange| exchange.tool == "write_files" || exchange.tool == "edit_files")
            .collect();
        assert_eq!(calls.len(), calls_made, "every scripted call reached its tool: {calls:?}");
        assert!(calls.iter().all(|call| call.outcome.is_ok()), "every call landed: {calls:?}");
        for (path, _) in written {
            assert!(project.read(path).is_some(), "the tree holds `{path}` from the one call");
            assert!(report.written.iter().any(|named| named == path), "the report names `{path}`");
        }
        for (path, _, _) in edits {
            assert!(report.written.iter().any(|named| named == path), "the report names `{path}`");
        }
        project
    }

    // One verify over `project`, answering `failed`: a verdict that fails is
    // the adapter's answer, carried whole to the caller.
    async fn failed(&self, project: &Scratch, failed: &str) {
        let model = ScriptedModel::answering([failed]);

        let verdict = self
            .verify(project, &model)
            .await
            .expect("a failed verdict is an answer, not an error");
        model.assert_exhausted();

        let findings = verdict.findings();
        assert!(findings.is_empty(), "verdict gate findings:\n{}", findings.join("\n"));
        assert!(!verdict.passed, "the checks failed");
        assert_eq!(verdict.failures.len(), 1, "the failure the checks found is listed");
        let seen = model.seen();
        assert_eq!(seen.len(), 1, "one verify turn");
        assert!(
            seen[0]
                .system
                .as_deref()
                .is_some_and(|system| system.starts_with(self.prompt("verify.md"))),
            "the compiled-in verify prompt leads the system"
        );
        for tool in ["write_files", "edit_files"] {
            assert!(
                seen[0].tools.iter().any(|declared| declared == tool),
                "a verify turn repairs through `{tool}`: {:?}",
                seen[0].tools
            );
        }
    }
}

const NODE: Shipped<emery_node::Adapter> =
    Shipped::new("node", test_programs::TARGET_EMERY_NODE, emery_node::PROSE);

const OMNIA: Shipped<emery_omnia::Adapter> =
    Shipped::new("omnia", test_programs::TARGET_EMERY_OMNIA, emery_omnia::PROSE);

// The slice every build is handed: one requirement under the `orders` stem,
// stating no route, in a slice named for a part of it.
fn slice() -> Slice {
    slice_for("orders-reading", &["orders.get-id.return-order"])
}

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

// A slice named `name` over one requirement per subject, `REQ-001` on, each
// stating the behaviour and no route, with no scenario, its specification
// cut rendering each under its heading as the engine does.
fn slice_for(name: &str, subjects: &[&str]) -> Slice {
    let requirements: Vec<Requirement> = subjects
        .iter()
        .enumerate()
        .map(|(index, subject)| Requirement {
            id: format!("REQ-{:03}", index + 1),
            subject: (*subject).to_owned(),
            statement: vec![format!("The behaviour `{subject}` states.")],
            scenarios: Vec::new(),
            trigger: None,
        })
        .collect();
    let spec = requirements
        .iter()
        .map(|requirement| {
            format!(
                "\n### Requirement: {}\n\nID: {}\n\n{}\n",
                requirement.subject, requirement.id, requirement.statement[0]
            )
        })
        .fold("# Specification\n".to_owned(), |spec, block| spec + &block);
    let ids: Vec<&str> = requirements.iter().map(|requirement| requirement.id.as_str()).collect();
    Slice {
        id: "SLICE-001".to_owned(),
        part: "PART-001".to_owned(),
        name: name.to_owned(),
        index: 1,
        count: 1,
        base: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        spec,
        design: "# Design\n\n## Type: Order\n\nAn id and its items.\n".to_owned(),
        plan: format!(
            "## Part: {name}\n\nID: PART-001\nRequirements: [{}]\nTypes: [Order]\n",
            ids.join(", ")
        ),
        requirements,
        types: Vec::new(),
        brief: Vec::new(),
    }
}

// The typed route a requirement carries, as the engine lowers it.
fn routed(method: &str, path: &str) -> Trigger {
    Trigger::Http(Route {
        method: method.to_owned(),
        path: path.to_owned(),
    })
}

// The edit that fills the function the adapter scaffolded for the default slice.
const fn fill_function() -> (&'static str, &'static str, &'static str) {
    ("crates/orders/src/reading.rs", OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_FILLED)
}

// One `edit_files` call declaring a second module a turn writes under `stem`
// in the entry the scaffold wrote with the slice's one `pub mod` line, `part`'s.
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
fn declare_module(stem: &str, part: &str, module: &str) -> (&'static str, String) {
    let edit = serde_json::json!({
        "path": format!("crates/{stem}/src/lib.rs"),
        "find": format!("pub mod {part};\n"),
        "replace": format!("pub mod {module};\npub mod {part};\n"),
    });
    ("edit_files", serde_json::json!({ "edits": [edit] }).to_string())
}

// One `write_files` call writing `files`, as the model would put it.
fn write_files(files: &[(&str, &str)]) -> (&'static str, String) {
    let files: Vec<_> = files
        .iter()
        .map(|(path, content)| serde_json::json!({ "path": path, "content": content }))
        .collect();
    ("write_files", serde_json::json!({ "files": files }).to_string())
}

// One `edit_files` call putting `replace` where `find` stands in each file,
// as the model would put it.
fn edit_files(edits: &[(&str, &str, &str)]) -> (&'static str, String) {
    let edits: Vec<_> = edits
        .iter()
        .map(|(path, find, replace)| {
            serde_json::json!({ "path": path, "find": find, "replace": replace })
        })
        .collect();
    ("edit_files", serde_json::json!({ "edits": edits }).to_string())
}

// One `write_files` call removing `paths`, as the model would put it.
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
fn delete_files(paths: &[&str]) -> (&'static str, String) {
    ("write_files", serde_json::json!({ "delete": paths }).to_string())
}

// The correction the adapter's check put to the model: the one `check`
// exchange the script refused.
#[expect(dead_code, reason = "used by scenarios ported in B15–B18")]
fn correction(model: &ScriptedModel) -> String {
    let refused: Vec<String> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "check")
        .filter_map(|exchange| exchange.outcome.err())
        .collect();
    let [correction] = refused.as_slice() else {
        panic!("one candidate is refused: {refused:?}");
    };
    correction.clone()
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

// Every regular file beneath `root`, root-relative, in path order; a link
// is none.
fn files_under(root: &Path) -> BTreeSet<String> {
    fn walk(root: &Path, dir: &Path, files: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).expect("a readable directory") {
            let path = entry.expect("a readable entry").path();
            let kind = std::fs::symlink_metadata(&path).expect("a readable entry").file_type();
            if kind.is_dir() {
                walk(root, &path, files);
            } else if kind.is_file() {
                let relative = path.strip_prefix(root).expect("beneath the root");
                files.insert(relative.to_str().expect("a UTF-8 path").to_owned());
            }
        }
    }
    let mut files = BTreeSet::new();
    walk(root, root, &mut files);
    files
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

// The three root files are scaffolded by the initialisation, before the
// slice's turn, and the slice writes its own directory and lines beside them,
// reporting none of the root.
#[tokio::test]
async fn node() {
    let project = NODE.built(&slice(), &TYPESCRIPT_WRITTEN, &[], TYPESCRIPT_REPORT).await;

    for (path, content) in NODE_SEED {
        assert_eq!(
            project.read(path).as_deref(),
            Some(content.as_bytes()),
            "the tree holds `{path}` as the initialisation scaffolded it"
        );
    }
    assert_eq!(
        project.read("src/index.ts").as_deref(),
        Some("export * as orders from \"./orders/index.ts\";\n".as_bytes()),
        "the entry holds the stem's one line"
    );
    assert_eq!(
        project.read("src/orders/index.ts").as_deref(),
        Some("export * as reading from \"./reading/index.ts\";\n".as_bytes()),
        "the stem's list holds the part's one line"
    );
}

// The initialisation scaffolds each root file the tree lacks and nothing over
// what it holds: a held manifest stands as it is, a link at a root path is
// left standing, and a tree initialised once is changed by nothing after.
#[tokio::test]
async fn node_init() {
    let project = scratch();
    project.write("package.json", "{ \"name\": \"held\" }\n");
    symlink("../outside", project.path().join(".gitignore")).expect("planting the link");

    NODE.init(&project).await.expect("init over the held tree");

    assert_eq!(
        project.read("tsconfig.json").as_deref(),
        Some(NODE_SEED[2].1.as_bytes()),
        "the file the tree lacked is scaffolded as the crate embeds it"
    );
    assert_eq!(
        project.read("package.json").as_deref(),
        Some(b"{ \"name\": \"held\" }\n".as_slice()),
        "a held manifest stands"
    );
    assert_eq!(
        std::fs::read_link(project.path().join(".gitignore")).expect("the link stands").to_str(),
        Some("../outside"),
        "a link at a root path is left standing"
    );
    assert_eq!(
        files_under(project.path()),
        ["package.json", "tsconfig.json"].map(str::to_owned).into()
    );

    NODE.init(&project).await.expect("init over the initialised tree");
    assert_eq!(
        files_under(project.path()),
        ["package.json", "tsconfig.json"].map(str::to_owned).into()
    );
}

#[tokio::test]
async fn node_verify() {
    let project = scratch();
    project.write("package.json", "{}");
    NODE.failed(&project, TYPESCRIPT_FAILED).await;
}

// The seed is scaffolded by the initialisation and the slice's skeleton by
// the adapter, both before the slice's turn, and neither is the turn's: the
// turn fills the handler and the test the adapter scaffolded and adds the
// constant of a topic the adapter does not derive to the seeded table, the
// stem's lines standing in the root router's array and the root manifest's
// list as the adapter added them, every other file of the seed as the
// template spells it.
#[tokio::test]
async fn omnia() {
    let table = omnia_seed("crates/common/src/topic.rs");
    let edits = [
        ("crates/orders/src/reading.rs", OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
        ("crates/orders/tests/reading.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        ("crates/common/src/topic.rs", &*table, &*format!("{table}{OMNIA_TABLE_LINE}")),
    ];
    let project = OMNIA.built(&omnia_slice(), &[], &edits, OMNIA_REPORT).await;

    let lists = ["Cargo.toml", "src/lib.rs", "crates/common/src/topic.rs"];
    for entry in omnia_template::ENTRIES {
        let held = project.read(entry.path);
        if lists.contains(&entry.path) {
            assert!(held.is_some(), "the tree holds the seeded list `{}`", entry.path);
        } else {
            assert_eq!(
                held.as_deref(),
                Some(entry.body.as_bytes()),
                "the tree holds the seed `{}` as the template spells it",
                entry.path
            );
        }
    }
    for (path, expected) in [
        ("crates/orders/Cargo.toml", OMNIA_MANIFEST),
        ("crates/orders/build.rs", OMNIA_BUILD),
        ("crates/orders/guest.rs", OMNIA_GUEST),
        ("crates/orders/src/lib.rs", OMNIA_ENTRY),
        ("crates/orders/tests/support/mod.rs", OMNIA_SUPPORT),
    ] {
        assert_eq!(text(&project, path), expected, "`{path}` stands as the adapter scaffolded it");
    }
    assert_eq!(
        text(&project, "crates/orders/src/reading.rs"),
        OMNIA_MODULE.replace(OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
        "the part stands as the adapter scaffolded it with the handler filled"
    );
    assert_eq!(
        text(&project, "crates/orders/tests/reading.rs"),
        OMNIA_TESTS.replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        "the tests stand as the adapter scaffolded them with the one test filled and run"
    );
    assert_eq!(
        text(&project, "crates/common/src/topic.rs"),
        format!("{table}{OMNIA_TABLE_LINE}"),
        "the topic table holds the topic's constant after its doc"
    );
    assert_eq!(
        text(&project, "src/lib.rs"),
        omnia_root_with_orders(),
        "the root router's array holds the stem's one entry"
    );
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders(),
        "the root manifest holds the stem's one line after its anchor"
    );
    for rule in ["target/", ".emery/"] {
        assert!(
            omnia_seed(".gitignore").lines().any(|line| line == rule),
            "the template's ignore file holds `{rule}`"
        );
    }

    let manifest = omnia_seed("Cargo.toml");
    let omnia_line = |name: &str| {
        name == "omnia"
            || name == "omnia-sdk"
            || name == "omnia-test"
            || name.starts_with("omnia-wasi-")
    };
    let pins: Vec<(&str, &str)> = manifest
        .lines()
        .filter(|line| line.split_once([' ', '.']).is_some_and(|(name, _)| omnia_line(name)))
        .filter_map(|line| {
            let (name, rest) = line.split_once(" = ")?;
            let version = rest
                .split_once("version = \"")
                .map(|(_, version)| version)
                .or_else(|| rest.strip_prefix('"'))?;
            let (version, _) = version.split_once('"')?;
            Some((name.trim(), version))
        })
        .collect();
    assert!(pins.len() >= 2, "the seed pins the sdk and the host crates: {pins:?}");
    let versions: BTreeSet<&str> = pins.iter().map(|(_, version)| *version).collect();
    assert_eq!(versions.len(), 1, "every omnia pin in the seed is one version: {pins:?}");
    assert!(manifest.contains(OMNIA_PIN), "the scenarios edit the pin the seed holds");
}

fn text(project: &Scratch, path: &str) -> String {
    let bytes = project.read(path).unwrap_or_else(|| panic!("the tree holds `{path}`"));
    String::from_utf8(bytes).expect("UTF-8")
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

// A tree that already holds a file of the seed keeps it, the root ignore
// file included, since the initialisation scaffolds what the tree lacks and
// nothing over what it holds; a slice built over it has its stem's lines
// added where the held file holds the list's anchor and nowhere else, the
// brief naming each line the adapter could not place for the turn to add,
// and its report names no file of the seed it did not edit. A held module
// is a comment, since one that does not parse is a finding of the build.
#[tokio::test]
async fn omnia_init_held() {
    let project = scratch();
    let held = |path: &str| {
        if Path::new(path).extension().is_some_and(|ext| ext == "rs") {
            "// held\n"
        } else {
            "# held\n"
        }
    };
    for entry in omnia_template::ENTRIES {
        if entry.path == "Cargo.toml" {
            project.write(entry.path, entry.body.as_bytes());
        } else {
            project.write(entry.path, held(entry.path));
        }
    }

    OMNIA.init(&project).await.expect("init over the held tree");

    for entry in omnia_template::ENTRIES {
        let expected = if entry.path == "Cargo.toml" {
            entry.body.as_bytes()
        } else {
            held(entry.path).as_bytes()
        };
        assert_eq!(
            project.read(entry.path).as_deref(),
            Some(expected),
            "`{}` stands as the tree held it",
            entry.path
        );
    }

    let report =
        r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "src/lib.rs"]}"#;
    let root = "// held\nfn router() {\n    Handlers::from([orders::handlers()])\n}\n";
    let model = ScriptedModel::answering([report])
        .calling(0, [edit_files(&[fill_function(), ("src/lib.rs", "// held\n", root)])]);
    let report = OMNIA.build(&project, &model).await.expect("build over the held tree");
    model.assert_exhausted();
    assert_eq!(
        report.written,
        ["crates/orders/src/reading.rs", "src/lib.rs"],
        "the report names the module the turn filled and the list it added to, no other seed \
         file"
    );
    assert_eq!(text(&project, ".gitignore"), "# held\n", "the build writes no file of the seed");
    assert_eq!(
        text(&project, "src/lib.rs"),
        root,
        "a held list without its anchor takes no line from the adapter, the turn's alone"
    );
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders(),
        "the held root manifest takes the stem's line at its anchor"
    );
    let brief = &model.seen()[0].messages[0];
    let carried = "`src/lib.rs` holds no anchor for `orders::handlers()`, so the line was not \
                   added";
    assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
}

// The slice's skeleton is the adapter's, scaffolded from the typed slice before
// the turn and with no turn spent on it: the stem's manifest, its harness
// files, its entry listing the part, the part with the design type, the route,
// the handler over its input and output, and its marker, the test file with one
// ignored test per scenario, and the stem's lines in the seed's lists, each
// byte for byte, the brief naming each file and marker under the SDK's
// heading; a turn that writes nothing covers nothing and reports no file.
#[tokio::test]
async fn omnia_scaffold() {
    let project = omnia_tree().await;
    let before = files_under(project.path());
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    let report =
        OMNIA.build_slice(&project, &model, &omnia_slice()).await.expect("a turn filling nothing");
    model.assert_exhausted();

    assert!(report.covered.is_empty() && report.written.is_empty(), "nothing is reported");
    let scaffolded: Vec<String> =
        files_under(project.path()).difference(&before).cloned().collect();
    assert_eq!(
        scaffolded,
        [
            "crates/orders/Cargo.toml",
            "crates/orders/build.rs",
            "crates/orders/guest.rs",
            "crates/orders/src/lib.rs",
            "crates/orders/src/reading.rs",
            "crates/orders/tests/reading.rs",
            "crates/orders/tests/support/mod.rs",
        ],
        "the adapter scaffolds the stem's seven files and nothing else"
    );
    for (path, expected) in [
        ("crates/orders/Cargo.toml", OMNIA_MANIFEST),
        ("crates/orders/build.rs", OMNIA_BUILD),
        ("crates/orders/guest.rs", OMNIA_GUEST),
        ("crates/orders/src/lib.rs", OMNIA_ENTRY),
        ("crates/orders/src/reading.rs", OMNIA_MODULE),
        ("crates/orders/tests/reading.rs", OMNIA_TESTS),
        ("crates/orders/tests/support/mod.rs", OMNIA_SUPPORT),
    ] {
        assert_eq!(
            text(&project, path),
            expected,
            "`{path}` is scaffolded as the layout spells it"
        );
    }
    assert_parses(
        &project,
        &[
            "crates/orders/build.rs",
            "crates/orders/guest.rs",
            "crates/orders/src/lib.rs",
            "crates/orders/src/reading.rs",
            "crates/orders/tests/reading.rs",
            "crates/orders/tests/support/mod.rs",
        ],
    );
    assert_eq!(text(&project, "Cargo.toml"), omnia_manifest_with_orders());
    assert_eq!(
        text(&project, "src/lib.rs"),
        omnia_root_with_orders(),
        "the root router's array lists the stem's handlers under its comment"
    );
    assert_eq!(
        text(&project, "crates/common/src/topic.rs"),
        omnia_seed("crates/common/src/topic.rs"),
        "the adapter derives no topic, so the table stands"
    );
    assert_omnia_scaffold_brief(&model.seen()[0].messages[0]);
}

// The brief of `omnia_scaffold`'s turn: each file named with its text, the
// lines added to the lists, the markers with their blocks, the one check
// command, and the passages the slice's shapes select.
fn assert_omnia_scaffold_brief(brief: &str) {
    let (_, scaffolded) = brief
        .split_once("What the adapter scaffolded for this slice before this turn:\n\n")
        .expect("the brief carries the scaffold section after the design");
    // the module's doc holds a three-backtick fence, so the brief fences it
    // with four
    let module_text = format!("Its text:\n\n````rust\n{OMNIA_MODULE}````\n");
    let tests_text = format!("Its text:\n\n```rust\n{OMNIA_TESTS}```\n");
    let markers = format!(
        "The design types `Order` (`orders.Order`) in `crates/orders/src/reading.rs` are \
         scaffolded as their signatures spell, each field and variant documented and the wire's \
         names kept through `serde(rename)`; they are finished, so change a field only where a \
         scenario's wire shape or the check requires it.\n\nMarkers, in fill order, each one \
         `edit_files` edit whose `find` is the key quoted beside it, alone, and whose `replace` \
         is the whole text that takes the quoted block's place, its lines indented as the \
         block's are:\n\n1. The handler `read` of `GET /orders/{{id}}` in \
         `crates/orders/src/reading.rs`, key `REQ-001 orders.read: the handler`: \
         fill `ReadOutput` with the wire's fields, then replace this block with the body. Its \
         `Ok` is answered `200` as JSON; for another status, change the return type to \
         `Result<(StatusCode, Json<ReadOutput>)>` and answer the pair, as the handlers reference \
         shows. Each path parameter is extracted as a `String`; where the design keys it as an \
         integer, extract it typed, `Path<i64>`, and let axum answer `400` for a malformed \
         one.\n\n```rust\n{OMNIA_HANDLER_MARKER}```\n\n2. The test \
         `an_order_is_returned_by_its_id` in `crates/orders/tests/reading.rs`, key `REQ-001 An \
         order is returned by its id: arrange, act, assert`: replace this block with the filled \
         test, its `#[ignore = ..]` line gone: the arrangement over `backends()`, the act as \
         laid, and the assertions the scenario states.\n\n```rust\n{OMNIA_TEST_MARKER}```\n"
    );
    for carried in [
        "Stem `orders`, part `reading`:\n\n- `crates/orders/Cargo.toml`: scaffolded. One \
         `<crate>.workspace = true` line at the end of `[dependencies]` for each crate your code \
         uses beyond the four it holds",
        "- `crates/orders/build.rs`, `crates/orders/guest.rs`, \
         `crates/orders/tests/support/mod.rs`: scaffolded, the stem's component harness \
         (`boot(backends)`); leave them as they stand.",
        "- `crates/orders/src/lib.rs`: scaffolded, `pub mod reading;` and `reading::handlers()` \
         in its lists.",
        "- `crates/orders/src/reading.rs`: scaffolded. Fill its markers, listed below, through \
         `edit_files`. Its text:",
        &module_text,
        "- `crates/orders/tests/reading.rs`: scaffolded, the prelude and one ignored test per \
         scenario, each sending the request or the delivery its requirement carries. Fill each \
         test through `edit_files`, replacing the block listed below. Its text:",
        &tests_text,
        "- `Cargo.toml`, `src/lib.rs`: the stem's lines added: `orders = { path = \
         \"crates/orders\" }` in `Cargo.toml`, `orders::handlers()` in `src/lib.rs`.",
        &markers,
        "The check: once your edits are in, run `cargo clippy -p orders --all-targets -- -D \
         warnings && cargo test -p orders && cargo check --target wasm32-wasip3 && cargo +nightly \
         fmt --all -- --check` in `$WORKSPACE`",
        "From `references/omnia-api.md`, under \"Routing — `Handlers::route`\":\n\nOne \
         `.route(PATH, method(handler))` per route",
        "From `references/omnia-api.md`, under \"The handler — `omnia_sdk`\":\n\n```rust\npub \
         struct Context {",
        "From `references/omnia-api.md`, under \"Host interfaces — `omnia_sdk`\":\n\n```rust\npub \
         mod config {",
        "From `references/omnia-api.md`, under \"The host harness — `omnia_test::host`\":\n\n\
         ```rust\npub const STATE_BUCKET: &str = \"default\";",
        "From `references/testing.md`, under \"The doubles\":\n\n| Interface | Set with | Read \
         back |\n| --- | --- | --- |\n| `config` |",
        "From `references/translation.md`, under \"The table\":\n\n| The specification or design \
         says |",
    ] {
        assert!(
            scaffolded.contains(carried),
            "the scaffold section carries `{carried}`: {scaffolded}"
        );
    }
    for absent in [
        "`start`",
        "Messaging — `Handlers::topic`",
        "under \"Settings",
        "From `references/handlers.md`, under \"A status of its own\"",
        "pub mod keyvalue",
        "pub async fn deliver",
        "a message is consumed",
        "under \"A probe\"",
        "under \"A cache-aside read\"",
        "The rules every route obeys",
    ] {
        assert!(
            !scaffolded.contains(absent),
            "no `{absent}` for a routed slice with no `start` id, no consumer, no status, no \
             setting, a design naming no store or rule, and text calling for no idiom: \
             {scaffolded}"
        );
    }
    assert!(
        brief.contains(
            "The files the adapter scaffolded for this slice are filled in place: change one \
             through `edit_files`, or send the whole file through `write_files` with every \
             marker and name the skeleton holds still in it; an entry that drops one is refused \
             whole naming what it dropped"
        ),
        "the brief says the skeleton is filled in place: {brief}"
    );
}
