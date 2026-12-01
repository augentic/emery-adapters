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

use super::{
    DesignType, Edit, OMNIA, Scenario, Scratch, ScriptedModel, Slice, edit_files, routed, scratch,
    slice_for, text,
};

const EMPTY_REPORT: &str = r#"{"covered": [], "written": []}"#;
const OMNIA_REPORT: &str = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs", "crates/common/src/topic.rs"]}"#;
const OMNIA_FUNCTION_MARKER: &str =
    "    todo!(\"REQ-001 orders.get-id.return-order: the behaviour\")\n";
const OMNIA_FUNCTION_FILLED: &str = "    Ok(())\n";
const OMNIA_HANDLER_MARKER: &str = r#"    let _ = &id;
    todo!("REQ-001 orders.read: the handler")
"#;
const OMNIA_HANDLER_FILLED: &str = r#"    let _ = (&id, common::topic::ORDER_PLACED);
    let _ = omnia_sdk::keyvalue::default().await?.read("orders.42").await?;
    Ok(Json(ReadOutput {}))
"#;
const OMNIA_TEST_MARKER: &str = r#"#[ignore = "REQ-001 An order is returned by its id: unfilled"]
async fn an_order_is_returned_by_its_id() {
    let id = "<id>";
    let runtime = boot(backends().await).await;
    let request = Request::get(format!("/orders/{id}")).body(Bytes::new()).expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    let _ = (&status, &body);
    todo!("REQ-001 An order is returned by its id: arrange, act, assert")
}
"#;
const OMNIA_TEST_FILLED: &str = r#"async fn an_order_is_returned_by_its_id() {
    let runtime = boot(backends().await).await;
    let request = Request::get("/orders/42").body(Bytes::new()).expect("request");
    let (status, _body) = call(&runtime, request).await;
    runtime.shutdown();
    assert_eq!(status, StatusCode::OK);
}
"#;
const OMNIA_TABLE_LINE: &str = r#"
/// An order was placed.
pub const ORDER_PLACED: &str = "order-placed";
"#;
const OMNIA_ROOT_ANCHOR: &str = r"    Handlers::from([
        // one `<stem>::handlers(),` per stem, each added at the end
    ])
    .into_router()
";
const OMNIA_ROOT_LINE: &str = r"    Handlers::from([
        // one `<stem>::handlers(),` per stem, each added at the end
        orders::handlers(),
    ])
    .into_router()
";
const OMNIA_PATH_CRATE_ANCHOR: &str = "omnia-sdk.workspace = true\n";
const OMNIA_PATH_CRATE_LINE: &str = "orders = { path = \"crates/orders\" }\n";
const OMNIA_FAILED: &str = r#"{"passed": false, "failures": ["check 2 (cargo test --workspace): crates/orders/tests/reading.rs — `an_order_with_no_items_is_refused` fails: expected `bad_request`, got Ok"]}"#;
const OMNIA_PIN: &str = "omnia-sdk = \"0.38.1\"\n";
const OMNIA_PIN_EDITED: &str = "omnia-sdk = \"0.39.0\"\n";

const OMNIA_PLACED_CONSUMER: &str = r#"/// A delivery of `order-placed`.
#[derive(Debug, Deserialize)]
pub struct OnPlacedInput {
    /// The order's id.
    pub id: String,
}

pub(crate) async fn on_placed(input: OnPlacedInput) -> Result<()> {
    omnia_sdk::keyvalue::default()
        .await?
        .write(&format!("orders.{}", input.id), b"placed", None)
        .await?;
    Ok(())
}
"#;
const OMNIA_MANIFEST: &str = r#"[package]
name = "orders"
description = "The `orders` stem"
publish.workspace = true
edition.workspace = true
rust-version.workspace = true
version.workspace = true

[lints]
workspace = true

[[example]]
name = "orders-guest"
path = "guest.rs"
crate-type = ["cdylib"]

[build-dependencies]
omnia-test = { workspace = true, features = ["build"] }

# Target-gated so the guest's wasm32 dependency graph never sees the host.
[target.'cfg(not(target_arch = "wasm32"))'.dev-dependencies]
bytes.workspace = true
omnia.workspace = true
omnia-test = { workspace = true, features = ["host"] }
omnia-wasi-blobstore.workspace = true
omnia-wasi-config.workspace = true
omnia-wasi-docstore.workspace = true
omnia-wasi-http.workspace = true
omnia-wasi-identity.workspace = true
omnia-wasi-keyvalue.workspace = true
omnia-wasi-messaging.workspace = true
omnia-wasi-otel.workspace = true
omnia-wasi-sql.workspace = true
omnia-wasi-websocket.workspace = true
tokio.workspace = true

# One line per crate the stem's files use, each added at the end.
[dependencies]
axum.workspace = true
omnia-sdk.workspace = true
serde.workspace = true
serde_json.workspace = true
"#;
const OMNIA_BUILD: &str = r#"//! Compiles `guest.rs`, the stem's handlers as one component, to
//! `wasm32-wasip3` for the suites under `tests/`, and generates `gen.rs`
//! with its path constant (`ORDERS_GUEST`) for them to `include!`.

fn main() {
    omnia_test::build::Components::in_workspace("../..")
        .package("orders")
        .examples(["orders-guest"])
        // `Cargo.lock` is outside the dep-info the nested build emits.
        .track(["Cargo.lock"])
        .build()
        .write_gen("gen.rs");
}
"#;
const OMNIA_GUEST: &str = r#"//! The stem's handlers as one component, for the suites under `tests/`.

#![cfg(target_arch = "wasm32")]

use omnia_sdk::{Router, http, messaging};

fn router() -> Router {
    orders::handlers().into_router()
}

http::export!(router);
messaging::export!(router);
"#;
const OMNIA_SUPPORT: &str = r#"//! The stem's component, booted over the backends a suite seeds.

use omnia::{Provides, Runtime};
use omnia_test::host::{Backends, Deployment, precompiled};
use omnia_wasi_blobstore::WasiBlobStore;
use omnia_wasi_config::WasiConfig;
use omnia_wasi_docstore::WasiDocStore;
use omnia_wasi_http::WasiHttp;
use omnia_wasi_identity::WasiIdentity;
use omnia_wasi_keyvalue::WasiKeyValue;
use omnia_wasi_messaging::WasiMessaging;
use omnia_wasi_otel::WasiOtel;
use omnia_wasi_sql::WasiSql;
use omnia_wasi_websocket::WasiWebSocket;

include!(concat!(env!("OUT_DIR"), "/gen.rs"));

const _: () = {
    let _ = boot::<Backends>;
};

/// Boots the stem's component over `backends`, with every host it imports.
pub async fn boot<B>(backends: B) -> Runtime<B>
where
    B: Provides<WasiBlobStore>
        + Provides<WasiConfig>
        + Provides<WasiDocStore>
        + Provides<WasiHttp>
        + Provides<WasiIdentity>
        + Provides<WasiKeyValue>
        + Provides<WasiMessaging>
        + Provides<WasiOtel>
        + Provides<WasiSql>
        + Provides<WasiWebSocket>,
{
    let guest = precompiled(ORDERS_GUEST).expect("guest precompiles");
    Deployment::new()
        .guest("orders", guest)
        .boot(backends, |deployment| {
            deployment.host::<WasiBlobStore>()?;
            deployment.host::<WasiConfig>()?;
            deployment.host::<WasiDocStore>()?;
            deployment.host::<WasiHttp>()?;
            deployment.host::<WasiIdentity>()?;
            deployment.host::<WasiKeyValue>()?;
            deployment.host::<WasiMessaging>()?;
            deployment.host::<WasiOtel>()?;
            deployment.host::<WasiSql>()?;
            deployment.host::<WasiWebSocket>()?;
            Ok(())
        })
        .await
        .expect("runtime boots")
}
"#;
const OMNIA_TOPIC_DEPENDENCY: &str = "common.workspace = true\n";
const OMNIA_ENTRY: &str = r"//! # orders
//!
//! The `orders` stem.

pub mod reading;

use omnia_sdk::Handlers;

/// The stem's handlers, merged onto the root router.
pub fn handlers() -> Handlers {
    Handlers::from([reading::handlers()])
}
";
const OMNIA_MODULE: &str = r#"//! Reads an order by its id.

use axum::Json;
use axum::extract::Path;
use axum::routing::get;
use omnia_sdk::{Handlers, Result};
use serde::{Deserialize, Serialize};

// The paths the part serves.
pub(crate) const ORDERS_ID: &str = "/orders/{id}";

pub(crate) fn handlers() -> Handlers {
    Handlers::new().route(ORDERS_ID, get(read))
}

/// The design type `orders.Order`.
///
/// ```text
/// interface Order {
///   id: string;
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    /// The `id` field.
    pub id: String,
}

/// The output of `GET /orders/{id}`.
#[derive(Debug, Serialize)]
pub struct ReadOutput {}

// REQ-001 orders.read: Answers the order by its id.
pub(crate) async fn read(Path(id): Path<String>) -> Result<Json<ReadOutput>> {
    let _ = &id;
    todo!("REQ-001 orders.read: the handler")
}
"#;
const OMNIA_TESTS: &str = r#"//! The acceptance scenarios of the `reading` part of the `orders` stem, over the host backends.

mod support;

use axum::http::{Request, StatusCode};
use bytes::Bytes;
use omnia::{Provides, Runtime};
use omnia_test::host::{Backends, send};
use omnia_wasi_http::WasiHttp;
use serde_json::Value;
use support::boot;

// The backends every scenario starts from: set a setting or a double on them in the arrangement.
async fn backends() -> Backends {
    Backends::defaults().await
}

// One request through the stem's component, answered as its status and its body as JSON:
// `Value::Null` for an empty body, the text as a `Value::String` where it is not JSON.
async fn call<B: Provides<WasiHttp>>(
    runtime: &Runtime<B>, request: Request<Bytes>,
) -> (StatusCode, Value) {
    let response = send(runtime, request).await.expect("request served");
    let status = response.status();
    let body = response.into_body();
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()))
    };
    (status, body)
}

// REQ-001 orders.read: An order is returned by its id
//   Given an order 42
//   When GET /orders/42 is called
//   Then the order is answered
#[tokio::test]
#[ignore = "REQ-001 An order is returned by its id: unfilled"]
async fn an_order_is_returned_by_its_id() {
    let id = "<id>";
    let runtime = boot(backends().await).await;
    let request = Request::get(format!("/orders/{id}")).body(Bytes::new()).expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    let _ = (&status, &body);
    todo!("REQ-001 An order is returned by its id: arrange, act, assert")
}
"#;
const OMNIA_FUNCTION_MODULE: &str = r#"//! The `reading` part of the `orders` stem.

use omnia_sdk::Result;

// REQ-001 orders.get-id.return-order: The behaviour `orders.get-id.return-order` states.
/// The behaviour `orders.get-id.return-order` states.
///
/// # Errors
///
/// As the requirement states.
pub fn get_id_return_order() -> Result<()> {
    todo!("REQ-001 orders.get-id.return-order: the behaviour")
}
"#;
const OMNIA_PART: &str = r#"//! Reads orders.

use axum::Json;
use axum::extract::Path;
use axum::routing::get;
use common::topic;
use omnia_sdk::{Handlers, Result};

pub(crate) const ORDER: &str = "/orders/{id}";

pub(crate) fn handlers() -> Handlers {
    Handlers::new().route(ORDER, get(get_order)).topic(topic::ORDER_PLACED, on_placed)
}

pub(crate) async fn get_order(Path(id): Path<String>) -> Result<Json<Order>> {
    todo!()
}

pub(crate) async fn on_placed(input: Order) -> Result<()> {
    todo!()
}
"#;

// Typed route unmentioned in the statement, proving routes come from the typed trigger alone.
fn omnia_slice() -> Slice {
    let mut slice = slice_for("orders-reading", &["orders.read"]);
    slice.requirements[0].statement = vec!["Answers the order by its id.".to_owned()];
    slice.requirements[0].trigger = Some(routed("GET", "/orders/{id}"));
    slice.requirements[0].scenarios = vec![scenario(
        "An order is returned by its id",
        &["an order 42"],
        "GET /orders/42 is called",
        "the order is answered",
    )];
    slice.types = vec![design_type("orders.Order", "interface Order {\n  id: string;\n}")];
    slice.brief = vec!["Reads an order by its id.".to_owned()];
    slice
}

fn scenario(name: &str, given: &[&str], when: &str, then: &str) -> Scenario {
    Scenario {
        name: name.to_owned(),
        given: given.iter().map(|step| (*step).to_owned()).collect(),
        when: when.to_owned(),
        then: then.to_owned(),
        and: Vec::new(),
    }
}

fn design_type(key: &str, signature: &str) -> DesignType {
    DesignType {
        key: key.to_owned(),
        signature: signature.to_owned(),
    }
}

// Runs a build turn that edits nothing over `project` and `slice`, answering the brief it saw.
async fn scaffold_slice(project: &Scratch, slice: &Slice) -> String {
    let model = ScriptedModel::answering([EMPTY_REPORT]);
    OMNIA.build_slice(project, &model, slice).await.expect("a turn filling nothing");
    model.assert_exhausted();
    model.seen().swap_remove(0).messages.swap_remove(0)
}

fn fill_function() -> Edit {
    Edit::new("crates/orders/src/reading.rs", OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_FILLED)
}

fn declare_module(stem: &str, part: &str, module: &str) -> (String, String) {
    edit_files([Edit::new(
        format!("crates/{stem}/src/lib.rs"),
        format!("pub mod {part};\n"),
        format!("pub mod {module};\npub mod {part};\n"),
    )])
}

async fn omnia_tree() -> Scratch {
    let project = scratch();
    OMNIA.init(&project).await.expect("init over the empty tree");
    project
}

fn omnia_seed(path: &str) -> String {
    omnia_template::entry(path).unwrap_or_else(|| panic!("the seed holds `{path}`")).body.to_owned()
}

fn omnia_manifest_with_orders() -> String {
    omnia_seed("Cargo.toml").replace(
        OMNIA_PATH_CRATE_ANCHOR,
        &format!("{OMNIA_PATH_CRATE_ANCHOR}{OMNIA_PATH_CRATE_LINE}"),
    )
}

fn omnia_root_with_orders() -> String {
    omnia_seed("src/lib.rs").replace(OMNIA_ROOT_ANCHOR, OMNIA_ROOT_LINE)
}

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

fn omnia_function_entry() -> String {
    OMNIA_ENTRY.replace("reading::handlers()", "")
}
