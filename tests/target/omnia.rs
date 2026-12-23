#[path = "omnia/amended.rs"]
mod amended;
#[path = "omnia/checks.rs"]
mod checks;
#[path = "omnia/gate.rs"]
mod gate;
#[path = "omnia/routes.rs"]
mod routes;
#[path = "omnia/scaffold.rs"]
mod scaffold;
#[path = "omnia/shapes.rs"]
mod shapes;
#[path = "omnia/topics.rs"]
mod topics;

use emery_sdk::target::{Item, Operation};

use super::{
    Edit, OMNIA, Requirement, Scenario, Scratch, ScriptedModel, Work, recorded_example, scratch,
    text, work_for,
};

const EMPTY_REPORT: &str = r#"{"covered": [], "written": []}"#;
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
const OMNIA_TEST_MARKER: &str = r#"#[ignore = "REQ-001 SCN-001: unfilled"]
async fn get_orders_42_is_called() {
    let id = "<id>";
    let runtime = boot(backends().await).await;
    let request = Request::get(format!("/orders/{id}")).body(Bytes::new()).expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    let _ = (&status, &body);
    todo!("REQ-001 SCN-001: arrange, act, assert")
}
"#;
const OMNIA_TEST_FILLED: &str = r#"async fn get_orders_42_is_called() {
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
const OMNIA_PIN: &str = "omnia-sdk = \"0.40.0\"\n";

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
const OMNIA_ENTRY: &str = r"//! # orders
//!
//! The `orders` stem.

pub mod orders;

use omnia_sdk::Handlers;

/// The stem's handlers, merged onto the root router.
pub fn handlers() -> Handlers {
    Handlers::from([orders::handlers()])
}
";
const OMNIA_MODULE: &str = r#"//! The behaviour of the `orders` stem.

use axum::Json;
use axum::extract::Path;
use axum::routing::get;
use omnia_sdk::{Handlers, Result};
use serde::Serialize;

// The paths the part serves.
pub(crate) const ORDERS_ID: &str = "/orders/{id}";

pub(crate) fn handlers() -> Handlers {
    Handlers::new().route(ORDERS_ID, get(read))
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
const OMNIA_TESTS: &str = r#"//! The acceptance scenarios of the `orders` stem, over the host backends.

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

// REQ-001 orders.read: SCN-001
//   Given an order 42
//   When GET /orders/42 is called
//   Then the order is answered
#[tokio::test]
#[ignore = "REQ-001 SCN-001: unfilled"]
async fn get_orders_42_is_called() {
    let id = "<id>";
    let runtime = boot(backends().await).await;
    let request = Request::get(format!("/orders/{id}")).body(Bytes::new()).expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    let _ = (&status, &body);
    todo!("REQ-001 SCN-001: arrange, act, assert")
}
"#;
const OMNIA_FUNCTION_MODULE: &str = r#"//! The behaviour of the `orders` stem.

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

// A contract edit keeps the requirement it applies to and judges each of
// its scenarios against the contract. The scenarios are `SCN-002` and
// `SCN-004`, left after earlier withdrawals: the scaffold lays each test
// under its own id, and the verdict names the contract on each.
#[tokio::test]
async fn contract_checks() {
    let project = omnia_tree().await;
    let mut work = omnia_work();
    work.requirements[0].scenarios.push(scenario(
        &[],
        "GET /orders/7 is called",
        "no order is found",
    ));
    let mut assignment = work.assignment();
    let scenarios = &mut assignment.specification.requirements[0].scenarios;
    scenarios[0].id = "SCN-002".to_owned();
    scenarios[1].id = "SCN-004".to_owned();
    let model = ScriptedModel::answering([EMPTY_REPORT]);
    OMNIA
        .build_assignment(&project, &model, assignment.clone())
        .await
        .expect("a turn filling nothing");
    model.assert_exhausted();

    let tests = text(&project, "crates/orders/tests/orders.rs");
    for laid in [
        "// REQ-001 orders.read: SCN-002\n",
        "#[ignore = \"REQ-001 SCN-002: unfilled\"]\n",
        "todo!(\"REQ-001 SCN-004: arrange, act, assert\")",
    ] {
        assert!(tests.contains(laid), "the scaffold lays `{laid}`:\n{tests}");
    }

    let old = assignment.specification.contracts[0].clone();
    assignment.specification.contracts[0]
        .content
        .push_str("\nAnswers the order as `{ \"id\": <id>, \"total\": <cents> }`.");
    assignment.operations = vec![Operation::Change {
        old: Item::Contract(old),
    }];
    assignment.keep = vec!["REQ-001".to_owned()];
    OMNIA.contract_checked(&project, assignment, "CON-001").await;
}

// An added requirement with a recorded example: a model reads its scenario,
// and the replay its code does not run yet is reported skipped.
#[tokio::test]
async fn unreplayed_example() {
    let project = omnia_tree().await;
    let mut assignment = omnia_work().assignment();
    assignment.specification.contracts.push(recorded_example("CON-002", "REQ-001"));
    assignment.operations.push(Operation::Add {
        id: "CON-002".to_owned(),
    });

    OMNIA.unreplayed(&project, assignment, "CON-002").await;
}

// A retired requirement whose route the tree still serves fails on the
// model's reading, which no code decision overrides.
#[tokio::test]
async fn retired_served() {
    let project = omnia_tree().await;
    let mut work = work_for(&["orders.get-id.return-order"]);
    work.retired = vec![Requirement {
        id: "REQ-009".to_owned(),
        subject: "orders.export-csv".to_owned(),
        statement: "An operator can download their orders as CSV.".to_owned(),
        scenarios: vec![scenario(&[], "GET /orders/export/csv is called", "a CSV file")],
    }];

    OMNIA.retired_served(&project, &work, "REQ-009").await;
}

// A contracted route unmentioned in the statement, proving routes come from contracts alone.
fn omnia_work() -> Work {
    let mut work = work_for(&["orders.read"]);
    work.requirements[0].statement = "Answers the order by its id.".to_owned();
    work.route(0, "GET", "/orders/{id}");
    work.requirements[0].scenarios =
        vec![scenario(&["an order 42"], "GET /orders/42 is called", "the order is answered")];
    work
}

fn scenario(given: &[&str], when: &str, then: &str) -> Scenario {
    Scenario {
        id: "SCN-001".to_owned(),
        name: when.to_owned(),
        given: given.iter().map(|step| (*step).to_owned()).collect(),
        when: when.to_owned(),
        then: vec![then.to_owned()],
    }
}

// Runs a build turn that edits nothing over `project` and `work`, answering the brief it saw.
async fn scaffold_work(project: &Scratch, work: &Work) -> String {
    let model = ScriptedModel::answering([EMPTY_REPORT]);
    OMNIA.build_work(project, &model, work).await.expect("a turn filling nothing");
    model.assert_exhausted();
    model.seen().swap_remove(0).messages.swap_remove(0)
}

// The brief a build over `project` and `work` opens with, whether or not the
// layout's rules accept the tree a turn filling nothing leaves.
async fn brief_of(project: &Scratch, work: &Work) -> String {
    let model = ScriptedModel::answering([EMPTY_REPORT]);
    let _ = OMNIA.build_work(project, &model, work).await;
    model.seen().swap_remove(0).messages.swap_remove(0)
}

fn fill_function() -> Edit {
    Edit::new("crates/orders/src/orders.rs", OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_FILLED)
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
    OMNIA_ENTRY.replace("orders::handlers()", "")
}
