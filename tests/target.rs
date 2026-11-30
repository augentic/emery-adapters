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
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
const OMNIA_FAILED: &str = r#"{"passed": false, "failures": ["check 2 (cargo test --workspace): crates/orders/tests/reading.rs — `an_order_with_no_items_is_refused` fails: expected `bad_request`, got Ok"]}"#;
// A pin of the root manifest and the edit a turn might put to it.
const OMNIA_PIN: &str = "omnia-sdk = \"0.38.1\"\n";
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
const OMNIA_PIN_EDITED: &str = "omnia-sdk = \"0.39.0\"\n";

// A reference table's element type and the table itself as a TypeScript
// source declares them, the table's third row spelled in single quotes
// with an apostrophe escaped.
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
const OMNIA_ZONE_SIGNATURE: &str = "export interface DeliveryZone {\n  from: string;\n  to: \
                                     string;\n  zone: string;\n  courier: string;\n  minDays: \
                                     number;\n  rural: boolean;\n}";
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
const OMNIA_ZONES_TABLE: &str = "export const ZONES: readonly DeliveryZone[] = [\n  { from: \
                                 \"0110\", to: \"0139\", zone: \"northland-kerikeri\", courier: \
                                 \"nzpost\", minDays: 2, rural: false },\n  { from: \"0140\", to: \
                                 \"0149\", zone: \"northland-warkworth\", courier: \"nzpost\", \
                                 minDays: 3, rural: true },\n  { from: '0150', to: '0199', zone: \
                                 'o\\'hara', courier: \"nzpost\", minDays: 3, rural: true },\n];";
// The table's data module as the adapter lays it, the rows one object per
// line in one constant.
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
const OMNIA_ZONES_DATA: &str = "[\n  {\"from\": \"0110\", \"to\": \"0139\", \"zone\": \
                                \"northland-kerikeri\", \"courier\": \"nzpost\", \"minDays\": 2, \
                                \"rural\": false},\n  {\"from\": \"0140\", \"to\": \"0149\", \
                                \"zone\": \"northland-warkworth\", \"courier\": \"nzpost\", \
                                \"minDays\": 3, \"rural\": true},\n  {\"from\": \"0150\", \"to\": \
                                \"0199\", \"zone\": \"o'hara\", \"courier\": \"nzpost\", \
                                \"minDays\": 3, \"rural\": true}\n]\n";
// The fn reading the table, as the adapter lays it.
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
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
#[expect(dead_code, reason = "used by scenarios ported in B16–B18")]
fn delete_files(paths: &[&str]) -> (&'static str, String) {
    ("write_files", serde_json::json!({ "delete": paths }).to_string())
}

// The correction the adapter's check put to the model: the one `check`
// exchange the script refused.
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

fn line_of(text: &str, needle: &str) -> usize {
    text.lines()
        .position(|line| line.contains(needle))
        .map_or_else(|| panic!("`{needle}` is a line of:\n{text}"), |index| index + 1)
}

// A `write_files` entry naming a file the adapter scaffolded is refused by
// the tool when its content drops what the skeleton holds, the requirement
// id and the function the scaffold named, the call changing nothing, and
// the turn fills the marker through `edit_files` instead; a whole write of
// a list that drops a line the list holds is refused the same, naming the
// lines.
#[tokio::test]
async fn omnia_guarded_drop() {
    let project = omnia_tree().await;
    let overwritten = [("crates/orders/src/reading.rs", "//! Written over.\n")];
    let cut = [("crates/orders/src/lib.rs", "//! # orders\n\npub mod reading;\n")];
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let model = ScriptedModel::answering([report])
        .calling(0, [write_files(&overwritten), write_files(&cut), edit_files(&[fill_function()])]);

    let report = OMNIA.build(&project, &model).await.expect("the edited tree is accepted");
    model.assert_exhausted();

    let writes: Vec<_> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "write_files")
        .map(|exchange| exchange.outcome.expect_err("a write dropping the skeleton is refused"))
        .collect();
    assert_eq!(
        writes[0],
        "write_files: nothing written: `crates/orders/src/reading.rs` was scaffolded before this \
         turn and this content drops what the skeleton holds: `REQ-001`, `fn \
         get_id_return_order`; change the file through `edit_files`, or send the whole file with \
         those kept",
        "the refusal names the id, the function, and the two ways on"
    );
    assert!(
        writes[1].starts_with(
            "write_files: nothing written: `crates/orders/src/lib.rs` was scaffolded before this \
             turn and this content drops what the skeleton holds: `//! The `orders` stem.`, \
             `use omnia_sdk::Handlers;`, `/// The stem's handlers, merged onto the root \
             router.`, `pub fn handlers() -> Handlers {`, `Handlers::from([])`, `}`; change the \
             file through `edit_files`"
        ),
        "a list keeps every line it holds: {}",
        writes[1]
    );
    assert_eq!(report.covered, ["REQ-001"]);
    assert_eq!(
        text(&project, "crates/orders/src/reading.rs"),
        OMNIA_FUNCTION_MODULE.replace(OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_FILLED),
        "the skeleton stands, its marker filled through the edit"
    );
    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        omnia_function_entry(),
        "the entry stands"
    );
}

// The `orders` stem's entry for a stem whose parts register nothing: the
// `handlers()` array empty.
fn omnia_function_entry() -> String {
    OMNIA_ENTRY.replace("reading::handlers()", "")
}

// A marker is filled by an `edit_files` edit whose `find` is the key the
// brief quotes beside it, alone: the handler's stub, the test's ignored
// block, and a design type's empty marker each go, the edit's `replace`
// standing in the block's place, so the turn copies none of the block's
// lines; a key of one file names nothing in another.
#[tokio::test]
async fn omnia_scaffold_keyed() {
    let project = omnia_tree().await;
    let mut slice = omnia_slice();
    slice.types.push(DesignType {
        key: "orders.OrderRef".to_owned(),
        signature: "export type OrderRef = { id: string } | { code: string };".to_owned(),
    });
    let laid = "pub struct OrderRef {\n    /// The order id.\n    pub id: Option<String>,\n}";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
    let model = ScriptedModel::answering([report]).calling(
        0,
        [
            edit_files(&[(
                "crates/orders/tests/reading.rs",
                "REQ-001 orders.read: the handler",
                OMNIA_HANDLER_FILLED.trim_end(),
            )]),
            edit_files(&[
                ("crates/orders/src/reading.rs", "orders.OrderRef", laid),
                (
                    "crates/orders/src/reading.rs",
                    "REQ-001 orders.read: the handler",
                    OMNIA_HANDLER_FILLED.trim_end(),
                ),
                (
                    "crates/orders/tests/reading.rs",
                    "REQ-001 An order is returned by its id: arrange, act, assert",
                    OMNIA_TEST_FILLED.trim_end(),
                ),
            ]),
        ],
    );

    let report = OMNIA.build_slice(&project, &model, &slice).await.expect("the keyed edits land");
    model.assert_exhausted();

    let edits: Vec<_> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "edit_files")
        .map(|exchange| exchange.outcome)
        .collect();
    assert_eq!(edits.len(), 2, "both calls reached the tool");
    let refused = edits[0].clone().expect_err("a key names nothing in another file");
    assert!(
        refused.contains(
            "`crates/orders/tests/reading.rs`: `find` matches nothing in the file; no line holds \
             its first line; the file has"
        ),
        "the handler's key is plain text in the test file: {refused}"
    );
    assert!(edits[1].is_ok(), "the keyed edits land: {:?}", edits[1]);
    assert_eq!(report.covered, ["REQ-001"]);
    let module = text(&project, "crates/orders/src/reading.rs");
    assert!(
        module.contains(&format!("{OMNIA_HANDLER_FILLED}}}\n")),
        "the handler's body stands where its stub was: {module}"
    );
    assert!(
        module.contains(&format!("Deserialize)]\n{laid}\n")),
        "the design type stands where its marker was: {module}"
    );
    for gone in [OMNIA_HANDLER_MARKER, "pub struct OrderRef {}", "todo!("] {
        assert!(!module.contains(gone), "`{gone}` is gone: {module}");
    }
    assert_eq!(
        text(&project, "crates/orders/tests/reading.rs"),
        OMNIA_TESTS.replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        "the test stands filled, its `#[ignore]` line gone"
    );
}

// A whole write of a scaffolded file that keeps the requirement id and the
// function the scaffold named lands, and the report covers the requirement
// over it, so a model that rewrites the file whole is not sent to
// `edit_files` for what it kept; one keeping them and adding a line to the
// stem's entry lands the same.
#[tokio::test]
async fn omnia_guarded_keep() {
    let project = omnia_tree().await;
    let filled = OMNIA_FUNCTION_MODULE.replace(OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_FILLED);
    let extended =
        omnia_function_entry().replace("pub mod reading;\n", "pub mod reading;\npub mod shared;\n");
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let model = ScriptedModel::answering([report]).calling(
        0,
        [write_files(&[
            ("crates/orders/src/reading.rs", &filled),
            ("crates/orders/src/lib.rs", &extended),
            ("crates/orders/src/shared.rs", "//! Shared.\n"),
        ])],
    );

    let report = OMNIA.build(&project, &model).await.expect("the rewritten tree is accepted");
    model.assert_exhausted();

    let write = model
        .exchanges()
        .into_iter()
        .find(|exchange| exchange.tool == "write_files")
        .expect("the write reached its tool");
    assert!(write.outcome.is_ok(), "a whole write keeping the skeleton lands: {:?}", write.outcome);
    assert_eq!(report.covered, ["REQ-001"]);
    assert_eq!(
        report.written,
        ["crates/orders/src/lib.rs", "crates/orders/src/reading.rs", "crates/orders/src/shared.rs"]
    );
    assert_eq!(text(&project, "crates/orders/src/reading.rs"), filled);
    assert_eq!(text(&project, "crates/orders/src/lib.rs"), extended);
}

// A stem the tree already holds from an earlier slice keeps its manifest,
// with the dependency the earlier turn added, and its entry, the part's
// `pub mod` line and `handlers()` entry added to the entry's lists, the
// module and the tests scaffolded fresh beside the held part, and the root
// lists, which already name the stem, left as they stand; the brief says
// which file was held and which scaffolded.
#[tokio::test]
async fn omnia_held_stem() {
    let project = omnia_tree().await;
    let first = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &first, &omnia_slice()).await.expect("the first slice's turn");
    first.assert_exhausted();
    let manifest_edited = format!("{OMNIA_MANIFEST}tracing.workspace = true\n");
    project.write("crates/orders/Cargo.toml", manifest_edited.as_bytes());
    let module_edited = OMNIA_MODULE.replace(
        "    let _ = &id;\n",
        "    tracing::debug!(%id, \"reading\");\n    let _ = &id;\n",
    );
    project.write("crates/orders/src/reading.rs", module_edited.as_bytes());
    let before = files_under(project.path());
    let root_lists = ["Cargo.toml", "src/lib.rs"].map(|path| text(&project, path));

    let mut slice = omnia_slice();
    slice.name = "orders-paying".to_owned();
    slice.requirements[0].subject = "orders.pay".to_owned();
    slice.requirements[0].statement =
        vec!["Settles the order from the payment in the body.".to_owned()];
    slice.requirements[0].trigger = Some(routed("POST", "/orders/{id}/pay"));
    slice.requirements[0].scenarios[0].name = "An order is paid".to_owned();
    slice.types = Vec::new();
    slice.brief = vec!["Pays an order.".to_owned()];
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &model, &slice).await.expect("the second slice's turn");
    model.assert_exhausted();

    let scaffolded: Vec<String> =
        files_under(project.path()).difference(&before).cloned().collect();
    assert_eq!(
        scaffolded,
        ["crates/orders/src/paying.rs", "crates/orders/tests/paying.rs"],
        "the second part is scaffolded beside the held one"
    );
    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        manifest_edited,
        "the held manifest stands as the earlier slice left it"
    );
    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        OMNIA_ENTRY
            .replace("pub mod reading;\n", "pub mod paying;\npub mod reading;\n")
            .replace("reading::handlers()", "reading::handlers(), paying::handlers()"),
        "the held entry takes the part's `pub mod` line where the formatter sorts it and its \
         handlers entry at the end of the array"
    );
    assert_eq!(
        text(&project, "crates/orders/src/reading.rs"),
        module_edited,
        "the earlier part stands as the earlier slice left it"
    );
    let paying = text(&project, "crates/orders/src/paying.rs");
    for carried in [
        "//! Pays an order.\n",
        "use axum::Json;\nuse axum::extract::Path;\nuse axum::routing::post;\nuse \
         omnia_sdk::{Handlers, Result};\nuse serde::{Deserialize, Serialize};\n",
        "pub(crate) const ORDERS_ID_PAY: &str = \"/orders/{id}/pay\";\n",
        "    Handlers::new().route(ORDERS_ID_PAY, post(pay))\n",
        "/// The input of `POST /orders/{id}/pay`.\n#[derive(Debug, Deserialize)]\npub struct \
         PayInput {}\n",
        "pub(crate) async fn pay(\n    Path(id): Path<String>, Json(input): Json<PayInput>,\n) \
         -> Result<Json<PayOutput>> {\n    let _ = (&id, &input);\n    todo!(\"REQ-001 \
         orders.pay: the handler\")\n}\n",
    ] {
        assert!(paying.contains(carried), "the part carries `{carried}`: {paying}");
    }
    assert!(!paying.contains("pub struct Order"), "the type is the first slice's: {paying}");
    for (path, held) in ["Cargo.toml", "src/lib.rs"].iter().zip(root_lists) {
        assert_eq!(text(&project, path), held, "`{path}` already names the stem and stands");
    }
    let tests = text(&project, "crates/orders/tests/paying.rs");
    for carried in [
        "use axum::http::header::CONTENT_TYPE;\n",
        "    let id = \"<id>\";\n    let runtime = boot(backends().await).await;\n    let \
         request = Request::post(format!(\"/orders/{id}/pay\"))\n        .header(CONTENT_TYPE, \
         \"application/json\")\n        .body(Bytes::from(\"{}\"))\n        \
         .expect(\"request\");\n    let (status, body) = call(&runtime, request).await;\n",
    ] {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }

    let brief = &model.seen()[0].messages[0];
    for carried in [
        "- `crates/orders/Cargo.toml`: held.",
        "- `crates/orders/build.rs`, `crates/orders/guest.rs`, \
         `crates/orders/tests/support/mod.rs`: held, the stem's component harness \
         (`boot(backends)`); leave them as they stand.",
        "- `crates/orders/src/lib.rs`: held, `pub mod paying;` and `paying::handlers()` added \
         to its lists.",
        "- `crates/orders/src/paying.rs`: scaffolded. Fill its markers, listed below, through \
         `edit_files`.",
        "- `Cargo.toml`, `src/lib.rs`: the stem's lines already held:",
        "fill `PayInput` and `PayOutput` with the wire's fields, then replace this block with \
         the body. Its `Ok` is answered `200` as JSON; for another status, change the return \
         type to `Result<(StatusCode, Json<PayOutput>)>` and answer the pair, as the handlers \
         reference shows.",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// A stem's lines in the root lists are each one line added under the
// list's anchor and nothing else of the seed changed, so two stems first
// listed in one wave each add their line and the engine's union keeps both;
// the router's array stays one entry per line under the comment that heads
// it, however few entries it holds, and a second stem lands under the first.
#[tokio::test]
async fn omnia_second_stem() {
    let project = omnia_tree().await;
    let seed = omnia_seed("src/lib.rs");
    let first = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &first, &omnia_slice()).await.expect("the first stem's turn");
    first.assert_exhausted();
    let after_orders = text(&project, "src/lib.rs");

    let mut slice = slice_for("billing", &["billing.charge"]);
    slice.requirements[0].trigger = Some(routed("POST", "/charges"));
    slice.brief = vec!["Takes charges.".to_owned()];
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &model, &slice).await.expect("the second stem's turn");
    model.assert_exhausted();

    let added = |held: &str, now: &str| -> Vec<String> {
        now.lines()
            .filter(|line| !held.lines().any(|kept| kept == *line))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(
        added(&seed, &after_orders),
        ["        orders::handlers(),"],
        "the first stem's entry is one line added to the seed's array"
    );
    let root = text(&project, "src/lib.rs");
    assert_eq!(
        added(&after_orders, &root),
        ["        billing::handlers(),"],
        "the second stem's entry is one line added under the first"
    );
    assert_eq!(
        root,
        omnia_root_with_orders().replace(
            "        orders::handlers(),\n",
            "        orders::handlers(),\n        billing::handlers(),\n"
        ),
        "the array stays one entry per line under its comment"
    );
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders().replace(
            OMNIA_PATH_CRATE_ANCHOR,
            &format!("{OMNIA_PATH_CRATE_ANCHOR}billing = {{ path = \"crates/billing\" }}\n")
        ),
        "the root manifest's list holds the second stem's line where it sorts"
    );
    let brief = &model.seen()[0].messages[0];
    assert!(
        brief.contains(
            "- `Cargo.toml`, `src/lib.rs`: the stem's lines added: `billing = { path = \
             \"crates/billing\" }` in `Cargo.toml`, `billing::handlers()` in `src/lib.rs`."
        ),
        "the brief names the second stem's lines as added: {brief}"
    );
}

// A rule every route obeys that the plan's brief hands to `start`, or the
// design states as a gate or an error mapping, is the slice's to apply, so
// the brief says so, quotes the design's paragraphs on it, and lists the
// `pub fn`s the stems already in the tree export for it; a heading, a type
// block, and a paragraph naming a bearer alone are no rule.
#[tokio::test]
async fn omnia_start_rules() {
    let project = omnia_tree().await;
    let first = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &first, &omnia_slice()).await.expect("the first stem's turn");
    first.assert_exhausted();
    let module_edited = format!(
        "{OMNIA_MODULE}\n/// Checks the bearer against the deployment's token.\n///\n/// # \
         Errors\n///\n/// `unauthorized` for a bearer the deployment does not hold.\npub fn \
         authenticate(bearer: Option<&str>) -> Result<()> {{\n    let _ = bearer;\n    Ok(())\n}}\
         \n\nfn private_helper() {{}}\n"
    );
    project.write("crates/orders/src/reading.rs", module_edited.as_bytes());

    let mut slice = slice_for("payments", &["payments.charge"]);
    slice.requirements[0].trigger = Some(routed("POST", "/charges"));
    slice.brief = vec![
        "Takes charges. Assumes bearer authentication and the error mapping from `start`."
            .to_owned(),
    ];
    slice.design = "# Design\n\n## Authentication\n\nEvery route authenticates the request by \
                    its bearer before it reads the body.\n\n## Errors\n\nAn error answers \
                    `invalid-request` as 400, `not-found` as 404, and `conflict` as 409.\n\n## \
                    Data types\n\nType: payments.Charge\n```\ninterface Charge {\n  // an error \
                    here is 400 or 409\n  amount: number;\n}\n```\n\n## Transport\n\nThe bearer \
                    is read from the `Authorization` header.\n"
        .to_owned();
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &model, &slice).await.expect("the second stem's turn");
    model.assert_exhausted();

    let brief = &model.seen()[0].messages[0];
    for carried in [
        "The rules every route obeys are this part's to apply: there is no `start` crate, so a \
         gate on the request or a mapping of failures to wire codes that the plan or the design \
         says `start` applies to this part's routes is written here. A gate is one `pub fn` of \
         the first stem that needs it, called at the top of each handler it guards; a later \
         stem depends on that crate (`<stem> = { path = \"../<stem>\" }` under its \
         `[dependencies]`) and calls it rather than writing its own.",
        "`Error::bad_request(\"<code>\", ..)` over the macro, which spells the default; a \
         status the host's `Error` lacks (`401`) is the part's own error type",
        "since axum's own rejection answers `422`, or a plain `400`, for a field that is missing \
         or malformed.\n\nThe design says of them:\n\n> Every route authenticates the request by \
         its bearer before it reads the body.\n\n> An error answers `invalid-request` as 400, \
         `not-found` as 404, and `conflict` as 409.\n\nExported by the stems already in the \
         tree, to call rather than write again:\n\n- `orders::reading::authenticate` \
         (`crates/orders/src/reading.rs:",
        "): `pub fn authenticate(bearer: Option<&str>) -> Result<()>` — Checks the bearer against \
         the deployment's token.\n\nThe check:",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    for absent in
        ["> ## ", "> Type: ", "> interface Charge", "> The bearer is read", "private_helper"]
    {
        assert!(!brief.contains(absent), "no `{absent}` among the rules: {brief}");
    }
    assert!(!brief.contains("The gate under"), "a rule naming no prefix lays no gate: {brief}");
}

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
async fn omnia_gate() {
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
async fn omnia_gate_bearer() {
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
async fn omnia_gate_existing() {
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
async fn omnia_gate_named() {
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
async fn omnia_gate_held() {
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
async fn omnia_gate_unfilled() {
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
            [edit_files(&[("crates/orders/src/reading.rs", handler_marker, handler_filled)])],
        )
        .calling(1, [edit_files(&[("crates/orders/src/reading.rs", gate_marker, gate_filled)])]);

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

// A handler whose scenarios state a status other than `200` answers the
// `(StatusCode, Json<Output>)` pair, so the status is the handler's own
// expression, and the brief's hint says which to answer; a design naming a
// database and a cache selects the store host interfaces, their doubles
// whole, and the testing table's rows for them.
#[tokio::test]
async fn omnia_status() {
    let project = omnia_tree().await;
    let mut slice = omnia_slice();
    slice.requirements[0].scenarios.push(Scenario {
        name: "An unknown order is refused".to_owned(),
        given: vec!["no order 7".to_owned()],
        when: "GET /orders/7 is called".to_owned(),
        then: "the status is 404".to_owned(),
        and: vec!["the body names `not_found`".to_owned()],
    });
    slice.design = "# Design\n\n## Type: Order\n\nAn id and its items.\n\n## APIs and \
                    integrations\n\nStore (PostgreSQL): orders are read from the database. \
                    Cache (Redis): an order is cached under a TTL.\n"
        .to_owned();
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let reading = text(&project, "crates/orders/src/reading.rs");
    for carried in [
        "use axum::http::StatusCode;\n",
        "Handlers::new().route(ORDERS_ID, get(read))\n",
        "pub(crate) async fn read(Path(id): Path<String>) -> Result<(StatusCode, Json<ReadOutput>)> {\n",
    ] {
        assert!(reading.contains(carried), "the part carries `{carried}`: {reading}");
    }
    assert!(!reading.contains("Result<Json<ReadOutput>>"), "the pair takes the place of the JSON");
    assert_parses(&project, &["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]);

    let brief = &model.seen()[0].messages[0];
    for carried in [
        "Its `Ok` is a `(StatusCode, Json<ReadOutput>)` pair, since a scenario states a status: \
         answer the status the outcome earns, `StatusCode::CREATED` for a creation, \
         `StatusCode::SERVICE_UNAVAILABLE` where a probe found its store down; an error status, \
         a `404`, is the error the errors passage maps to it.",
        "From `references/handlers.md`, under \"A status of its own\":\n\n",
        "pub mod keyvalue {\n",
        "pub mod sql {\n",
        "    pub struct Row { pub fields: Vec<Field> }\n    impl Row {\n",
        "    pub struct Field { pub name: String, pub value: Value }\n    pub enum Value {",
        "// omnia_wasi_keyvalue: seeding `STATE_BUCKET` before a call\n",
        "impl ScriptedTables {   // Default: unmatched statements fail with `sql::Error::Invalid`;",
        "    pub fn on_query(self, matches: impl Fn(&str, &[sql::Value]) -> bool + Send + Sync + \
         'static, rows: Vec<sql::Row>) -> Self\n",
        "pub struct Executed { pub binding: String, pub sql: String, pub params: Vec<sql::Value> }\n",
        "| `keyvalue` |",
        "| `sql` |",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }

    {
        let project = omnia_tree().await;
        let mut slice = slice_for("orders-writing", &["orders.create", "orders.read"]);
        slice.requirements[0].trigger = Some(routed("POST", "/orders"));
        slice.requirements[0].scenarios = vec![Scenario {
            name: "An order is created".to_owned(),
            given: vec!["no order".to_owned()],
            when: "POST /orders is called with the order in the body".to_owned(),
            then: "the order is created".to_owned(),
            and: vec!["the status is 201".to_owned()],
        }];
        slice.requirements[1].trigger = Some(routed("GET", "/orders/{id}"));
        slice.requirements[1].scenarios = vec![Scenario {
            name: "An order is read".to_owned(),
            given: vec!["an order 42 of 640 lines".to_owned()],
            when: "GET /orders/42 is called".to_owned(),
            then: "the status is 200".to_owned(),
            and: vec!["the body holds 640 lines".to_owned()],
        }];
        let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

        OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
        model.assert_exhausted();

        let module = text(&project, "crates/orders/src/writing.rs");
        for carried in [
            "use axum::http::StatusCode;\n",
            "    Handlers::new().route(ORDERS, post(create)).route(ORDERS_ID, get(read))\n",
            "pub(crate) async fn create(\n    Json(input): Json<CreateInput>,\n) -> \
             Result<(StatusCode, Json<CreateOutput>)> {\n",
            "pub(crate) async fn read(Path(id): Path<String>) -> Result<Json<ReadOutput>> {\n",
        ] {
            assert!(module.contains(carried), "the part carries `{carried}`: {module}");
        }
        assert_eq!(module.matches("StatusCode").count(), 2, "one import, one pair: {module}");
        assert_parses(
            &project,
            &["crates/orders/src/writing.rs", "crates/orders/tests/writing.rs"],
        );

        let brief = &model.seen()[0].messages[0];
        for carried in [
            "Its `Ok` is a `(StatusCode, Json<CreateOutput>)` pair, since a scenario states a status: \
             answer the status the outcome earns, `StatusCode::CREATED` for a creation,",
            "Its `Ok` is answered `200` as JSON; for another status, change the return type to \
             `Result<(StatusCode, Json<ReadOutput>)>` and answer the pair, as the handlers \
             reference shows.",
            "From `references/handlers.md`, under \"A status of its own\":\n\n",
        ] {
            assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
        }
    }
}

// A slice whose text spells `SCREAMING_SNAKE` keys lays the part's settings
// struct: one private `String` field per key under the prefix every key
// shares, the key spelled on a field the derive would not read it off, the
// derive imported, the tests' `backends()` seeding each key with a
// placeholder, the brief saying how to load and narrow them, and the
// settings passage quoted; a status name and the part's path constant are
// no key. A turn covering the requirement with the seeds unfilled is
// refused with each seed's line named, fills them, and is accepted.
#[tokio::test]
async fn omnia_settings_laid() {
    let project = omnia_tree().await;
    let mut slice = omnia_slice();
    slice.requirements[0].statement = vec![
        "Answers the order by its id, priced through the rates service at `ORDERS_RATE_URL` \
         under the order type `ORDERS_TYPE`."
            .to_owned(),
    ];
    slice.requirements[0].scenarios[0].and =
        vec!["the status is `OK` and the rate came from `ORDERS_RATE_URL`".to_owned()];
    let seeds = "    Backends::defaults().await.config([(\"ORDERS_RATE_URL\", \"<value>\"), \
                 (\"ORDERS_TYPE\", \"<value>\")])\n";
    let seeded = "    Backends::defaults().await.config([(\"ORDERS_RATE_URL\", \"http://rates\"), \
                  (\"ORDERS_TYPE\", \"retail\")])\n";
    let loaded = "    let settings = ReadingSettings::load().await?;\n    let _ = (&id, \
                  &settings);\n    Ok(Json(ReadOutput {}))\n";
    let scaffolded_use = "use omnia_sdk::{Handlers, Result, Settings};\n";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files(&[
                ("crates/orders/src/reading.rs", OMNIA_HANDLER_MARKER, loaded),
                ("crates/orders/tests/reading.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
            ])],
        )
        .calling(1, [edit_files(&[("crates/orders/tests/reading.rs", seeds, seeded)])]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("the seeded tree is accepted");
    model.assert_exhausted();

    let module = text(&project, "crates/orders/src/reading.rs");
    for carried in [
        scaffolded_use,
        "// The settings the part reads: `ORDERS_RATE_URL`, `ORDERS_TYPE`.\n#[derive(Debug, \
         Settings)]\n#[setting(prefix = \"ORDERS_\")]\npub(crate) struct ReadingSettings {\n    \
         rate_url: String,\n    #[setting(key = \"ORDERS_TYPE\")]\n    type_: String,\n}\n",
        loaded,
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    for absent in ["ok: String", "id: String,\n    #[setting"] {
        assert!(!module.contains(absent), "`{absent}` is no setting: {module}");
    }
    let tests = text(&project, "crates/orders/tests/reading.rs");
    for carried in [
        "use omnia_test::host::{Backends, send};\n",
        "// The backends every scenario starts from, the part's settings seeded: give each its\n\
         // value for the scenarios, and set a double on the backends in the arrangement.\nasync \
         fn backends() -> Backends {\n",
        seeded,
    ] {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }
    assert!(!tests.contains("<value>"), "the seeds are filled: {tests}");
    assert_parses(&project, &["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]);

    let correction = correction(&model);
    let seeds_at = line_of(&tests, "Backends::defaults().await.config(");
    for line in [
        "each `\"<value>\"` the file's `backends()` seeds a setting with replaced with the \
         value the scenarios run under"
            .to_owned(),
        format!(
            "crates/orders/tests/reading.rs:{seeds_at}: REQ-001 is covered and `backends()` \
             seeds the placeholder `\"<value>\"`"
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    assert!(!correction.contains("unfilled"), "the filled test is no finding: {correction}");

    let brief = &model.seen()[0].messages[0];
    for carried in [
        "The settings `ReadingSettings` in `crates/orders/src/reading.rs` read `ORDERS_RATE_URL` \
         and `ORDERS_TYPE`, as the slice spells them: load them with \
         `ReadingSettings::load().await?` where a body needs one, narrow each field from \
         `String` to the type its value parses as, drop a field the slice spells for something \
         other than a setting, and give each key its value in place of `\"<value>\"` in the \
         tests' `backends()`.\n",
        "From `references/omnia-api.md`, under \"Settings — `omnia_sdk::Settings`\":",
        "| `config` | `.config([(\"RATES_URL\", \"https://rates.example/v1\")])` |",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// A `GET` handler of a slice whose words call for the probe idiom is laid
// as any handler, answering `Json<Output>` since its scenarios state no
// status, and the brief quotes the probe's section, whose handler shows the
// pair a probe answers; the stem's manifest holds the four fixed lines and
// no crate for the rows the quoted tests arrange, since `Row` is the SDK's.
#[tokio::test]
async fn omnia_probe() {
    let project = omnia_tree().await;
    let mut slice = omnia_slice();
    slice.requirements[0].subject = "health.ready".to_owned();
    slice.requirements[0].statement =
        vec!["Answers whether the store answers a probe within its deadline.".to_owned()];
    slice.requirements[0].trigger = Some(routed("GET", "/health/ready"));
    slice.requirements[0].scenarios[0].when = "GET /health/ready is called".to_owned();
    slice.requirements[0].scenarios[0].then = "the store's readiness is answered".to_owned();
    slice.name = "health".to_owned();
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#])
        .calling(0, [write_files(&[("crates/health/src/health.rs", "//! Written over.\n")])]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let health = text(&project, "crates/health/src/health.rs");
    for carried in [
        "Handlers::new().route(HEALTH_READY, get(ready))\n",
        "pub(crate) async fn ready() -> Result<Json<ReadyOutput>> {\n    todo!(\"REQ-001 \
         health.ready: the handler\")\n}\n",
    ] {
        assert!(health.contains(carried), "the part carries `{carried}`: {health}");
    }
    assert!(!health.contains("StatusCode"), "a probe stating no status answers JSON: {health}");
    assert_parses(&project, &["crates/health/src/health.rs", "crates/health/tests/health.rs"]);
    assert_eq!(
        text(&project, "crates/health/Cargo.toml"),
        OMNIA_MANIFEST.replace("orders", "health"),
        "the probe's manifest holds the four fixed lines alone"
    );

    let brief = &model.seen()[0].messages[0];
    assert!(
        brief.contains(
            "Its `Ok` is answered `200` as JSON; for another status, change the return type to \
             `Result<(StatusCode, Json<ReadyOutput>)>` and answer the pair"
        ),
        "the hint names the pair: {brief}"
    );
    assert!(
        brief.contains("From `references/handlers.md`, under \"A probe\":\n\n"),
        "the probe idiom is quoted: {brief}"
    );
    let manifest_cited = "- `crates/health/Cargo.toml`: scaffolded. One `<crate>.workspace = \
                          true` line at the end of `[dependencies]` for each crate your code \
                          uses beyond the four it holds;";
    assert!(brief.contains(manifest_cited), "the brief carries `{manifest_cited}`: {brief}");
    let write = model
        .exchanges()
        .into_iter()
        .find(|exchange| exchange.tool == "write_files")
        .expect("the write reached its tool");
    let refusal = write.outcome.expect_err("a write dropping the skeleton is refused");
    assert!(
        refusal.contains(
            "`REQ-001`, `fn ready`, `struct ReadyOutput`, `const HEALTH_READY`, `struct Order`, \
             `fn handlers`"
        ),
        "the guard keeps the id and every item the scaffold named: {refusal}"
    );

    {
        let project = omnia_tree().await;
        let held = OMNIA_MANIFEST.replace("orders", "health");
        project.write("crates/health/Cargo.toml", &held);
        let mut slice = omnia_slice();
        slice.requirements[0].subject = "health.ready".to_owned();
        slice.requirements[0].statement =
            vec!["Answers whether the store answers a probe within its deadline.".to_owned()];
        slice.requirements[0].trigger = Some(routed("GET", "/health/ready"));
        slice.name = "health".to_owned();
        let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#])
            .calling(0, [write_files(&[("crates/health/Cargo.toml", &held)])]);

        OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
        model.assert_exhausted();

        assert_eq!(text(&project, "crates/health/Cargo.toml"), held, "the held manifest stands");
        let brief = &model.seen()[0].messages[0];
        let cited = "- `crates/health/Cargo.toml`: held. One `<crate>.workspace = true` line at the \
                     end of `[dependencies]` for each crate your code uses beyond the four it holds;";
        assert!(brief.contains(cited), "the brief carries `{cited}`: {brief}");
        let write = model
            .exchanges()
            .into_iter()
            .find(|exchange| exchange.tool == "write_files")
            .expect("the write reached its tool");
        write.outcome.expect("a write of the manifest as held passes");
    }
}
