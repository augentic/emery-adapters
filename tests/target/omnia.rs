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

use std::fmt::Write as _;

use emery_sdk::target::{Item, Operation};

use super::support::toolchain::{self as toolchain, OMNIA_LINT, OMNIA_NIGHTLY, OMNIA_TEST};
use super::{
    Assignment, Edit, OMNIA, Provenance, Requirement, Scenario, Scratch, ScriptedModel, Status,
    Toolchain, Work, edit_files, exit, recorded_example, replays, scratch, stimulus, text,
    work_for,
};

// The loop passing, with no nightly formatter installed, then each test file
// of `project` holding a scenario marker run alone, reporting every marked
// test `ok`. The guest build leaves its component, as a passing one does.
pub fn passing(project: &Scratch) -> Toolchain {
    project.write(GUEST_WASM, "\0asm");
    marked_files(project).into_iter().fold(
        Toolchain::omnia_loop(),
        |toolchain, (package, target, tests)| {
            let tests: Vec<&str> = tests.iter().map(String::as_str).collect();
            toolchain.test_file(&package, &target, &tests)
        },
    )
}

// Each stem's test file holding a scenario marker, in crate and file order,
// then the root package's startup file: its package, its target, and the
// tests the markers name.
pub fn marked_files(project: &Scratch) -> Vec<(String, String, Vec<String>)> {
    let sorted = |dir: &std::path::Path| {
        let mut paths: Vec<_> = std::fs::read_dir(dir).map_or_else(
            |_| Vec::new(),
            |entries| entries.flatten().map(|entry| entry.path()).collect(),
        );
        paths.sort();
        paths
    };
    let mut found = Vec::new();
    for crate_dir in sorted(&project.path().join("crates")) {
        if crate_dir.file_name().is_some_and(|name| name == "common") {
            continue;
        }
        let manifest = std::fs::read_to_string(crate_dir.join("Cargo.toml")).unwrap_or_default();
        let Some(package) =
            manifest.lines().find_map(|line| line.strip_prefix("name = \"")?.strip_suffix('"'))
        else {
            continue;
        };
        for file in sorted(&crate_dir.join("tests")) {
            if file.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let tests = marked_tests(&text);
            if !tests.is_empty() {
                let target = file.file_stem().expect("a file stem").to_string_lossy().into_owned();
                found.push((package.to_owned(), target, tests));
            }
        }
    }
    let tests = project
        .read(START_TESTS)
        .map_or_default(|bytes| marked_tests(&String::from_utf8_lossy(&bytes)));
    if !tests.is_empty() {
        found.push(("guest".to_owned(), "start".to_owned(), tests));
    }
    found
}

// The test each scenario marker of `text` names.
fn marked_tests(text: &str) -> Vec<String> {
    let mut tests = Vec::new();
    let mut pending = false;
    for line in text.lines().map(str::trim) {
        if (line.starts_with("// REQ-") && line.contains(": SCN-"))
            || line.starts_with("#[ignore = \"REQ-")
        {
            pending = true;
        } else if pending && let Some(at) = line.find("fn ") {
            let name: String = line[at + 3..]
                .chars()
                .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
                .collect();
            tests.push(name);
            pending = false;
        }
    }
    tests
}

// The root package's startup suite.
const START_TESTS: &str = "tests/start.rs";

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
const OMNIA_SUPPORT: &str = r#"//! The component under test, booted over the backends a suite seeds.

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

/// Boots the component under test over `backends`, with every host it imports.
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

    // the handler and the scenarios' tests filled and run, since an ignored
    // test shows nothing
    fill(&project);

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

// A scenario whose test is still ignored never ran, so the adapter's code
// fails it, and decides everything with no model turn.
#[tokio::test]
async fn ignored_scenario() {
    let project = omnia_tree().await;
    let model = ScriptedModel::answering([EMPTY_REPORT]);
    OMNIA.build_work(&project, &model, &omnia_work()).await.expect("a turn filling nothing");
    let assignment = uncontracted(omnia_work().assignment());

    let model = ScriptedModel::default();
    let verdict = OMNIA
        .verify_assignment(&project, &model, assignment.clone())
        .await
        .expect("a failed verdict is an answer");

    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    let [check] = verdict.checks.as_slice() else {
        panic!("one check: {:?}", verdict.checks);
    };
    assert_eq!(
        (check.obligation.as_str(), check.scenario.as_deref(), check.status, check.provenance),
        ("REQ-001", Some("SCN-001"), Status::Failed, Provenance::Code)
    );
    assert!(
        check.output.contains("`get_orders_42_is_called`") && check.output.contains("is ignored"),
        "the check names the ignored test: {}",
        check.output
    );
    assert_eq!(verdict.unmet(&assignment).len(), 1, "the ignored scenario is unmet");
}

// Two recorded examples of the requirement replayed over the built guest
// beside its scenario's passing test: the adapter's code decides all three,
// so no model turn opens. A wrong count fails its own replay alone, though
// the candidate's test still passes.
#[tokio::test]
async fn recorded_examples() {
    let project = replay_tree().await;
    let mut assignment = uncontracted(omnia_work().assignment());
    for (id, example) in [("CON-002", READ_EXAMPLE), ("CON-003", MISSING_EXAMPLE)] {
        assignment.specification.contracts.push(recorded_example(id, "REQ-001", example));
        assignment.operations.push(Operation::Add { id: id.to_owned() });
    }
    let observed = |count: u32| {
        [
            format!(
                r#"{{"observed": {{"response": {{"status": 200, "headers": {{"content-type": "application/json"}}, "body": {{"id": "42", "itemCount": {count}}}}}, "records": [{{"store": "orders", "key": "42", "value": {{"id": "42", "items": 2}}}}]}}}}"#
            ),
            r#"{"observed": {"response": {"status": 404, "headers": {"content-type": "application/json", "content-length": "4"}, "body": null}}}"#.to_owned(),
        ]
    };

    // the candidate counts the order's two items
    let toolchain = replayed(&project, &assignment, &observed(2));
    let model = ScriptedModel::default();
    let verdict = OMNIA
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("the verdict is an answer");

    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    assert_eq!(verdict.unmet(&assignment), Vec::<String>::new(), "the verdict passes");
    assert_eq!(
        replays(&verdict),
        [
            ("CON-002", Status::Passed, Provenance::Code, "observed as recorded"),
            ("CON-003", Status::Passed, Provenance::Code, "observed as recorded"),
        ]
    );
    let ordinary = &verdict.checks[0];
    assert_eq!(
        (
            ordinary.obligation.as_str(),
            ordinary.scenario.as_deref(),
            ordinary.example.as_deref(),
            ordinary.status,
            ordinary.provenance,
            ordinary.command.as_str(),
            ordinary.output.as_str(),
        ),
        (
            "REQ-001",
            Some("SCN-001"),
            None,
            Status::Passed,
            Provenance::Code,
            "cargo test -p orders --test orders",
            "test get_orders_42_is_called ... ok",
        ),
        "the scenario's test decides it"
    );
    for check in verdict.checks.iter().filter(|check| check.example.is_some()) {
        assert!(
            check.command.starts_with(
                "cargo run --quiet --manifest-path target/emery-replay/Cargo.toml --target-dir \
                 target -- target/wasm32-wasip3/debug/guest.wasm {"
            ),
            "the replay names the driver's command: {}",
            check.command
        );
    }
    for (path, body) in [
        (
            "target/emery-replay/Cargo.toml",
            include_str!("../../adapters/omnia/replay/manifest.toml"),
        ),
        ("target/emery-replay/main.rs", include_str!("../../adapters/omnia/replay/main.rs")),
    ] {
        assert_eq!(project.read(path).as_deref(), Some(body.as_bytes()), "the driver's `{path}`");
    }

    // the candidate counts one item too many, and its test still passes
    let toolchain = replayed(&project, &assignment, &observed(3));
    let model = ScriptedModel::default();
    let verdict = OMNIA
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("a failed verdict is an answer");

    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    assert_eq!(
        replays(&verdict),
        [
            (
                "CON-002",
                Status::Failed,
                Provenance::Code,
                r#"response body: expected {"id":"42","itemCount":2}, observed {"id":"42","itemCount":3}"#
            ),
            ("CON-003", Status::Passed, Provenance::Code, "observed as recorded"),
        ]
    );
    assert_eq!(verdict.checks[0].status, Status::Passed, "the candidate's test still passes");
    let unmet = verdict.unmet(&assignment);
    assert!(
        matches!(unmet.as_slice(), [line] if line.contains("CON-002")),
        "the wrong count's replay alone is unmet: {unmet:?}"
    );
}

// The driver's answers are scripted here, since only the real confined host
// runs it: the read before the denial stands for what the driver reports
// when the guest sends a request no reply records.
#[tokio::test]
async fn upstream_replay() {
    let project = replay_tree().await;
    let mut assignment = uncontracted(omnia_work().assignment());
    for (id, example) in
        [("CON-002", OWNER_EXAMPLE), ("CON-003", OTHER_EXAMPLE), ("CON-004", DENIED_EXAMPLE)]
    {
        assignment.specification.contracts.push(recorded_example(id, "REQ-001", example));
        assignment.operations.push(Operation::Add { id: id.to_owned() });
    }
    let exported = |orders: &str, count: u32| {
        format!(
            r#"{{"observed": {{"response": {{"status": 200, "headers": {{"content-type": "application/json"}}, "body": {{"orders": {orders}, "orderCount": {count}}}}}}}}}"#
        )
    };
    let denied = r#"{"observed": {"response": {"status": 403, "headers": {}}}}"#.to_owned();
    let read = r#"{"unavailable": "the guest sent `GET https://orders.example.test/visible/anonymous`, which the example records no reply to"}"#.to_owned();
    let two = r#"[{"id": "a"}, {"id": "b"}]"#;

    // the candidate exports each operator's orders and reads nothing for a denial
    let toolchain = replayed(&project, &assignment, &[exported(two, 2), exported("[]", 0), denied]);
    let model = ScriptedModel::default();
    let verdict = OMNIA
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("the verdict is an answer");

    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    assert_eq!(verdict.unmet(&assignment), Vec::<String>::new(), "the verdict passes");
    assert_eq!(
        replays(&verdict),
        [
            ("CON-002", Status::Passed, Provenance::Code, "observed as recorded"),
            ("CON-003", Status::Passed, Provenance::Code, "observed as recorded"),
            ("CON-004", Status::Passed, Provenance::Code, "observed as recorded"),
        ]
    );
    let handed: Vec<String> = toolchain
        .ran()
        .iter()
        .filter(|ran| runs_driver(&ran.argv))
        .map(|ran| ran.argv.last().cloned().unwrap_or_default())
        .collect();
    let replies: Vec<serde_json::Value> = handed
        .iter()
        .map(|stimulus| {
            let stimulus: serde_json::Value =
                serde_json::from_str(stimulus).expect("the stimulus is JSON");
            stimulus["given"]["http"].clone()
        })
        .collect();
    assert_eq!(
        replies,
        [
            serde_json::json!([{"method": "GET", "url": "https://orders.example.test/visible/owner",
                "response": {"status": 200, "body": [{"id": "a"}, {"id": "b"}]}}]),
            serde_json::json!([{"method": "GET", "url": "https://orders.example.test/visible/other",
                "response": {"status": 200, "body": []}}]),
            serde_json::Value::Null,
        ],
        "the driver is handed each example's replies"
    );
    assert!(
        handed.iter().all(|stimulus| !stimulus.contains("orderCount")),
        "what must follow never reaches the driver: {handed:?}"
    );
    let transcript = text(&project, "target/emery-verify/replay-CON-002.txt");
    assert!(
        transcript.contains("visible/owner") && transcript.contains("orderCount\": 2"),
        "the replay's transcript is kept: {transcript}"
    );

    // the candidate counts one order too many, and reads before denying
    let toolchain = replayed(&project, &assignment, &[exported(two, 3), exported("[]", 0), read]);
    let model = ScriptedModel::default();
    let verdict = OMNIA
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("a failed verdict is an answer");

    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    assert_eq!(
        replays(&verdict),
        [
            (
                "CON-002",
                Status::Failed,
                Provenance::Code,
                r#"response body: expected {"orderCount":2,"orders":[{"id":"a"},{"id":"b"}]}, observed {"orderCount":3,"orders":[{"id":"a"},{"id":"b"}]}"#
            ),
            ("CON-003", Status::Passed, Provenance::Code, "observed as recorded"),
            (
                "CON-004",
                Status::Skipped,
                Provenance::Code,
                "the guest sent `GET https://orders.example.test/visible/anonymous`, which the \
                 example records no reply to"
            ),
        ]
    );
    assert_eq!(verdict.checks[0].status, Status::Passed, "the candidate's test still passes");
    let unmet = verdict.unmet(&assignment);
    assert!(
        matches!(unmet.as_slice(), [count, read] if count.contains("CON-002") && read.contains("CON-004")),
        "the wrong count and the read before the denial are unmet: {unmet:?}"
    );
}

#[tokio::test]
async fn upstream_unavailable() {
    let project = replay_tree().await;
    let mut assignment = uncontracted(omnia_work().assignment());
    for (id, example) in [("CON-002", OWNER_EXAMPLE), ("CON-003", OTHER_EXAMPLE)] {
        assignment.specification.contracts.push(recorded_example(id, "REQ-001", example));
        assignment.operations.push(Operation::Add { id: id.to_owned() });
    }
    let toolchain = replayed_exits(&project, &assignment, &[(101, ""), (0, "replay: booted")]);
    let model = ScriptedModel::default();

    let verdict = OMNIA
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("an unmet verdict is an answer");

    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    let replayed = replays(&verdict);
    assert_eq!(
        replayed.iter().map(|(id, status, by, _)| (*id, *status, *by)).collect::<Vec<_>>(),
        [
            ("CON-002", Status::Skipped, Provenance::Code),
            ("CON-003", Status::Skipped, Provenance::Code)
        ]
    );
    for ((_, _, _, output), reason) in replayed
        .iter()
        .zip(["the replay did not run: exited 101", "the replay answered no observation"])
    {
        assert!(output.contains(reason), "the skip says `{reason}`: {output}");
    }
    assert_eq!(verdict.unmet(&assignment).len(), 2, "each unrun replay is unmet");
    let runs = toolchain.ran().iter().filter(|ran| runs_driver(&ran.argv)).count();
    assert_eq!(runs, 2, "each replay runs in its own process");
}

// The lean build settings ride in the grant, so no command's words or
// transcript change.
#[tokio::test]
async fn lean_commands() {
    let project = replay_tree().await;
    let mut assignment = uncontracted(omnia_work().assignment());
    assignment.specification.contracts.push(recorded_example("CON-002", "REQ-001", READ_EXAMPLE));
    assignment.operations.push(Operation::Add {
        id: "CON-002".to_owned(),
    });
    let observed = r#"{"observed": {"response": {"status": 200, "headers": {}, "body": {"id": "42", "itemCount": 2}}, "records": [{"store": "orders", "key": "42", "value": {"id": "42", "items": 2}}]}}"#;
    let toolchain = replayed(&project, &assignment, &[observed.to_owned()]);
    let model = ScriptedModel::default();

    let verdict = OMNIA
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("the verdict is an answer");

    let ran = toolchain.ran();
    assert_eq!(ran.len(), 7, "the loop, the probe, the test file, the driver and one replay ran");
    for ran in &ran {
        let (_, _, env) = &ran.grant;
        for lean in [("CARGO_INCREMENTAL", "0"), ("CARGO_PROFILE_DEV_DEBUG", "0")] {
            assert!(
                env.iter().any(|(name, value)| (name.as_str(), value.as_str()) == lean),
                "`{}` runs with `{}={}`: {env:?}",
                ran.argv.join(" "),
                lean.0,
                lean.1
            );
        }
    }
    assert_eq!(verdict.unmet(&assignment), Vec::<String>::new(), "the verdict passes");
    for check in &verdict.checks {
        assert!(
            check.command.starts_with("cargo "),
            "the check names the command as it was spelled: {}",
            check.command
        );
    }
}

// A kept requirement's request and message examples whose replay cannot
// run: no guest was built, the driver did not build, the request's run
// failed and the message was not handled, or the driver answered no
// observation. Each replay is skipped with its reason, the verdict stays
// unmet, and no model turn opens, since code decides the kept requirement:
// failed where the guest build left no component, else passed by its test.
#[tokio::test]
async fn replay_unavailable() {
    let project = replay_tree().await;
    let mut assignment = uncontracted(omnia_work().assignment());
    assignment.operations.clear();
    assignment.keep = vec!["REQ-001".to_owned()];
    for (id, example) in [("CON-002", READ_EXAMPLE), ("CON-004", CANCELLED_EXAMPLE)] {
        assignment.specification.contracts.push(recorded_example(id, "REQ-001", example));
        assignment.operations.push(Operation::Add { id: id.to_owned() });
    }
    let refused = r#"{"unavailable": "the delivery was not handled: rejected: no route for topic `order-cancelled`"}"#;
    let unbuilt = "error[E0432]: unresolved import `omnia_test::host::deliver`";
    let garbled = r#"{"observed": {"response": {"status": "two hundred"}}}"#;
    let cases = [
        // no component under `target/`, so the driver is never built
        (
            false,
            passing(&project),
            ["the guest build left no component under `target/wasm32-wasip3/debug/`"; 2],
        ),
        // the driver does not compile
        (true, passing(&project).answering(&DRIVER_BUILD, exit(101, "", unbuilt)), [unbuilt; 2]),
        // the request's run panics, and the message is refused
        (
            true,
            replayed_exits(&project, &assignment, &[(101, ""), (0, refused)]),
            [
                "the replay did not run: exited 101",
                "the delivery was not handled: rejected: no route for topic `order-cancelled`",
            ],
        ),
        // the driver answers no observation, then nothing at all
        (
            true,
            replayed_exits(&project, &assignment, &[(0, garbled), (0, "replay: booted")]),
            ["the replay answered no observation"; 2],
        ),
    ];
    for (built, toolchain, reasons) in cases {
        if built {
            project.write(GUEST_WASM, "\0asm");
        } else {
            std::fs::remove_file(project.path().join(GUEST_WASM)).expect("the guest stands");
        }
        let model = ScriptedModel::default();
        let verdict = OMNIA
            .verify_scripted(&project, &model, &toolchain, assignment.clone())
            .await
            .expect("an unmet verdict is an answer");

        assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
        let kept = &verdict.checks[0];
        let status = if built { Status::Passed } else { Status::Failed };
        assert_eq!(
            (kept.obligation.as_str(), kept.scenario.as_deref(), kept.status, kept.provenance),
            ("REQ-001", None, status, Provenance::Code),
            "code decides the kept requirement: {}",
            kept.output
        );
        assert_eq!(
            kept.output.contains("left no component"),
            !built,
            "a guest build leaving no component fails it: {}",
            kept.output
        );
        let replayed = replays(&verdict);
        assert_eq!(
            replayed.iter().map(|(id, status, by, _)| (*id, *status, *by)).collect::<Vec<_>>(),
            [
                ("CON-002", Status::Skipped, Provenance::Code),
                ("CON-004", Status::Skipped, Provenance::Code),
            ]
        );
        for ((_, _, _, output), reason) in replayed.iter().zip(reasons) {
            assert!(output.contains(reason), "the skip says `{reason}`: {output}");
        }
        assert_eq!(
            verdict.unmet(&assignment).len(),
            if built { 2 } else { 3 },
            "each unrun replay is unmet"
        );
    }
}

// A message example whose replay captures what the candidate sent: the
// exact ordered messages pass, and the same messages in another order fail
// that replay alone. An example expecting no message passes over an empty
// capture and fails over one holding a message.
#[tokio::test]
async fn message_capture() {
    let project = replay_tree().await;
    let mut assignment = uncontracted(omnia_work().assignment());
    assignment.specification.contracts.push(recorded_example("CON-005", "REQ-001", VOIDED_EXAMPLE));
    assignment.operations.push(Operation::Add {
        id: "CON-005".to_owned(),
    });
    let voided = r#"{"topic": "order-voided", "payload": {"id": "42"}}"#;
    let audited = r#"{"topic": "order-audited", "payload": {"id": "42"}}"#;

    for (example, sent, status) in [
        (VOIDED_EXAMPLE, format!("[{voided}, {audited}]"), Status::Passed),
        (VOIDED_EXAMPLE, format!("[{audited}, {voided}]"), Status::Failed),
        (CANCELLED_EXAMPLE, "[]".to_owned(), Status::Passed),
        (CANCELLED_EXAMPLE, format!("[{voided}]"), Status::Failed),
    ] {
        assignment.specification.contracts.pop();
        assignment.specification.contracts.push(recorded_example("CON-005", "REQ-001", example));
        let observed = format!(r#"{{"observed": {{"messages": {sent}}}}}"#);
        let toolchain = replayed(&project, &assignment, &[observed]);
        let model = ScriptedModel::default();
        let verdict = OMNIA
            .verify_scripted(&project, &model, &toolchain, assignment.clone())
            .await
            .expect("the verdict is an answer");

        assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
        let replayed = replays(&verdict);
        assert_eq!(
            replayed.iter().map(|(id, status, by, _)| (*id, *status, *by)).collect::<Vec<_>>(),
            [("CON-005", status, Provenance::Code)],
            "{replayed:?}"
        );
        assert_eq!(verdict.checks[0].status, Status::Passed, "the scenario's test still passes");
    }
}

// A header the guest sent more than once has no one value: an example
// naming it is skipped, one naming other headers alone still compares, and
// the same header sent once compares as usual.
#[tokio::test]
async fn repeated_headers() {
    let project = replay_tree().await;
    let mut assignment = uncontracted(omnia_work().assignment());
    for (id, example) in [("CON-006", COOKIED_EXAMPLE), ("CON-007", TYPED_EXAMPLE)] {
        assignment.specification.contracts.push(recorded_example(id, "REQ-001", example));
        assignment.operations.push(Operation::Add { id: id.to_owned() });
    }
    let repeated = r#"{"observed": {"response": {"status": 200, "headers": {"content-type": "application/json"}, "repeated-headers": ["set-cookie"], "body": {}}}}"#;
    let single = r#"{"observed": {"response": {"status": 200, "headers": {"content-type": "application/json", "set-cookie": "b=2"}, "body": {}}}}"#;

    for (answer, cookied) in [(repeated, Status::Skipped), (single, Status::Passed)] {
        let toolchain = replayed(&project, &assignment, &[answer.to_owned(), answer.to_owned()]);
        let model = ScriptedModel::default();
        let verdict = OMNIA
            .verify_scripted(&project, &model, &toolchain, assignment.clone())
            .await
            .expect("the verdict is an answer");

        assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
        let replayed = replays(&verdict);
        assert_eq!(
            replayed.iter().map(|(id, status, by, _)| (*id, *status, *by)).collect::<Vec<_>>(),
            [("CON-006", cookied, Provenance::Code), ("CON-007", Status::Passed, Provenance::Code)],
            "{replayed:?}"
        );
        if cookied == Status::Skipped {
            assert!(
                replayed[0].3.contains("sent the `set-cookie` header more than once"),
                "the skip names the repeated header: {}",
                replayed[0].3
            );
        }
    }
}

// An order read setting one cookie.
const COOKIED_EXAMPLE: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/42"}},
 "then": {"response": {"status": 200, "headers": {"Set-Cookie": "b=2"}, "body": {}}}}"#;

// An order read naming its content type alone.
const TYPED_EXAMPLE: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/42"}},
 "then": {"response": {"status": 200, "headers": {"Content-Type": "application/json"}, "body": {}}}}"#;

// What the runs cannot show unambiguously fails in code: a workspace test
// run failing though the scenario's own file passes, its failed test an
// unjudged namesake of the scenario's in another target or another test
// altogether, a command the host refuses, a cut run though it shows the
// test passing, and a test whose name another function in its file shares.
#[tokio::test]
async fn decided_failure() {
    let project = replay_tree().await;
    let assignment = uncontracted(omnia_work().assignment());
    let own = || Toolchain::new().test_file("orders", "orders", &["get_orders_42_is_called"]);
    let workspace_failing = |stdout: &str| {
        Toolchain::new()
            .answering(&OMNIA_LINT, exit(0, "", ""))
            .answering(&OMNIA_TEST, exit(101, stdout, ""))
            .answering(&toolchain::OMNIA_GUEST, exit(0, "", ""))
            .answering(&OMNIA_NIGHTLY, exit(1, "", ""))
            .chain(&own())
    };
    let cut = Toolchain::new().answering(
        &["env", "cargo", "test", "-p", "orders", "--test", "orders"],
        toolchain::truncated(exit(0, "test get_orders_42_is_called ... ok", "")),
    );
    let cases = [
        (
            workspace_failing("test merges ... FAILED\n\nfailures:\n    merges"),
            "the workspace's tests failed",
        ),
        (
            workspace_failing(
                "test get_orders_42_is_called ... ok\ntest get_orders_42_is_called ... FAILED",
            ),
            "the workspace's tests failed",
        ),
        (
            Toolchain::new()
                .refusing(&OMNIA_LINT, "egress to example.test is not granted")
                .answering(&OMNIA_TEST, exit(0, "", ""))
                .answering(&toolchain::OMNIA_GUEST, exit(0, "", ""))
                .answering(&OMNIA_NIGHTLY, exit(1, "", ""))
                .chain(&own()),
            "the host did not run it",
        ),
        (Toolchain::omnia_loop().chain(&cut), "the run's output was cut"),
    ];
    for (toolchain, reason) in cases {
        let model = ScriptedModel::default();
        let verdict = OMNIA
            .verify_scripted(&project, &model, &toolchain, assignment.clone())
            .await
            .expect("a failed verdict is an answer");

        assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
        let [check] = verdict.checks.as_slice() else {
            panic!("one check: {:?}", verdict.checks);
        };
        assert_eq!((check.status, check.provenance), (Status::Failed, Provenance::Code));
        assert!(check.output.contains(reason), "the check says `{reason}`: {}", check.output);
    }

    // another function in the test file shares the scenario test's name
    let tests = text(&project, "crates/orders/tests/orders.rs");
    project.write(
        "crates/orders/tests/orders.rs",
        format!("{tests}\nmod other {{\n    #[tokio::test]\n    async fn get_orders_42_is_called() {{}}\n}}\n"),
    );
    let model = ScriptedModel::default();
    let verdict = OMNIA
        .verify_assignment(&project, &model, assignment.clone())
        .await
        .expect("a failed verdict is an answer");
    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    let [check] = verdict.checks.as_slice() else {
        panic!("one check: {:?}", verdict.checks);
    };
    assert_eq!((check.status, check.provenance), (Status::Failed, Provenance::Code));
    assert!(
        check.output.contains("2 functions in `crates/orders/tests/orders.rs` are named"),
        "the check names the shared name: {}",
        check.output
    );
}

// A failed lint or guest build stands against every scenario: cargo stops
// building a failed crate's dependents, so an error located in `common`, or
// in another stem, says nothing of this stem. A failed formatter check
// stands against the stems its diffs are in, and against every one where a
// diff is at the root, it also failed to parse a file, or it ended other than
// with its own failure, exit code 1. The scenario's own test passes
// throughout.
#[tokio::test]
async fn located_failures() {
    let project = replay_tree().await;
    let assignment = uncontracted(omnia_work().assignment());
    let own = || Toolchain::new().test_file("orders", "orders", &["get_orders_42_is_called"]);
    let progress = "    Checking common v0.1.0 (/ws/crates/common)\n";
    let error = |at: &str| {
        format!("error[E0432]: unresolved import `x`\n  --> {at}\n   |\n3  | use x;\n   |\n")
    };
    let lint = |stderr: String| {
        Toolchain::new()
            .answering(&OMNIA_LINT, exit(101, "", &stderr))
            .answering(&OMNIA_TEST, exit(0, "", ""))
            .answering(&toolchain::OMNIA_GUEST, exit(0, "", ""))
            .answering(&OMNIA_NIGHTLY, exit(1, "", ""))
            .chain(&own())
    };
    let guest = |stderr: String| {
        Toolchain::new()
            .answering(&OMNIA_LINT, exit(0, "", ""))
            .answering(&OMNIA_TEST, exit(0, "", ""))
            .answering(&toolchain::OMNIA_GUEST, exit(101, "", &stderr))
            .answering(&OMNIA_NIGHTLY, exit(1, "", ""))
            .chain(&own())
    };
    let format = |ended| {
        Toolchain::new()
            .answering(&OMNIA_LINT, exit(0, "", ""))
            .answering(&OMNIA_TEST, exit(0, "", ""))
            .answering(&toolchain::OMNIA_GUEST, exit(0, "", ""))
            .answering(&OMNIA_NIGHTLY, exit(0, "rustfmt 1.9.0-nightly", ""))
            .answering(&["env", "cargo", "+nightly", "fmt", "--all", "--", "--check"], ended)
            .chain(&own())
    };
    let ended = |code, stdout: &str| {
        let mut ended = exit(1, stdout, "");
        ended.code = code;
        ended
    };
    let lend = "/p/.emery/vcs/worktrees/fixture.1";
    let other_diff = format!("Diff in {lend}/crates/other/src/lib.rs:1:\n-use  x;\n+use x;\n");
    let closing = |crate_: &str| {
        format!("error: could not compile `{crate_}` (lib) due to 1 previous error\n")
    };
    for (toolchain, status) in [
        // a lint error in `common`, which the stem depends on
        (
            lint(format!(
                "{progress}{}{}",
                error("crates/common/src/topic.rs:3:5"),
                closing("common")
            )),
            Status::Failed,
        ),
        // a lint error in another stem
        (
            lint(format!("{progress}{}{}", error("crates/other/src/lib.rs:3:5"), closing("other"))),
            Status::Failed,
        ),
        // a guest build error in another stem
        (
            guest(format!("{}{}", error("crates/other/src/lib.rs:3:5"), closing("other"))),
            Status::Failed,
        ),
        // a formatter diff at the root
        (format(exit(1, &format!("Diff in {lend}/src/lib.rs:3:\n-a\n+b\n"), "")), Status::Failed),
        // a formatter diff in this stem
        (
            format(exit(
                1,
                &format!("Diff in {lend}/crates/orders/src/orders.rs:3:\n-a\n+b\n"),
                "",
            )),
            Status::Failed,
        ),
        // another stem's diff beside a file the formatter could not parse
        (
            format(exit(
                1,
                &other_diff,
                &format!(
                    "error: this file contains an unclosed delimiter\n --> {lend}/crates/orders/src/lib.rs:1:18\n"
                ),
            )),
            Status::Failed,
        ),
        // another stem's diff, then the check ended by a signal
        (format(ended(None, &other_diff)), Status::Failed),
        // another stem's diff, then the check ended with another code
        (format(ended(Some(101), &other_diff)), Status::Failed),
        // another stem's formatter diff alone
        (format(exit(1, &other_diff, "")), Status::Passed),
    ] {
        let model = ScriptedModel::default();
        let verdict = OMNIA
            .verify_scripted(&project, &model, &toolchain, assignment.clone())
            .await
            .expect("the verdict is an answer");
        assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
        let [check] = verdict.checks.as_slice() else {
            panic!("one check: {:?}", verdict.checks);
        };
        assert_eq!(
            (check.status, check.provenance),
            (status, Provenance::Code),
            "a failed step decides it: {}",
            check.output
        );
    }
}

// How long the adapter gives a command: a minute for the formatter probe,
// five for one replay, and thirty for any other step.
pub fn timeout_ms(argv: &[String]) -> u32 {
    match argv.get(1..3) {
        Some([program, _]) if program == "rustup" => 60_000,
        Some([program, verb]) if program == "cargo" && verb == "run" => 300_000,
        _ => 1_800_000,
    }
}

// The built guest the adapter replays over, as `cargo build --target
// wasm32-wasip3` leaves the root package's component.
const GUEST_WASM: &str = "target/wasm32-wasip3/debug/guest.wasm";

const DRIVER_BUILD: [&str; 8] = [
    "env",
    "cargo",
    "build",
    "--quiet",
    "--manifest-path",
    "target/emery-replay/Cargo.toml",
    "--target-dir",
    "target",
];

// An order read whose response counts its items, with the record it reads
// named after it.
const READ_EXAMPLE: &str = r#"{"given": {"records": [{"store": "orders", "key": "42", "value": {"id": "42", "items": 2}}]},
 "when": {"request": {"method": "GET", "path": "/orders/42"}},
 "then": {"response": {"status": 200, "body": {"id": "42", "itemCount": 2}},
          "records": [{"store": "orders", "key": "42", "value": {"id": "42", "items": 2}}]}}"#;

// A missing order: an explicit `null` body under a header named in another
// case.
const MISSING_EXAMPLE: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/7", "headers": {"Accept": "application/json"}}},
 "then": {"response": {"status": 404, "headers": {"Content-Type": "application/json"}, "body": null}}}"#;

// A cancellation delivered, after which the order is voided and audited, in
// that order.
const VOIDED_EXAMPLE: &str = r#"{"when": {"message": {"topic": "order-cancelled", "payload": {"id": "42"}}},
 "then": {"messages": [{"topic": "order-voided", "payload": {"id": "42"}}, {"topic": "order-audited", "payload": {"id": "42"}}]}}"#;

// The owner's export, the upstream answering their two visible orders.
const OWNER_EXAMPLE: &str = r#"{"given": {"http": [{"method": "GET", "url": "https://orders.example.test/visible/owner", "response": {"status": 200, "body": [{"id": "a"}, {"id": "b"}]}}]},
 "when": {"request": {"method": "GET", "path": "/orders/export/json", "headers": {"x-test-operator": "owner"}}},
 "then": {"response": {"status": 200, "body": {"orders": [{"id": "a"}, {"id": "b"}], "orderCount": 2}}}}"#;

// The other operator's export, the upstream answering no orders.
const OTHER_EXAMPLE: &str = r#"{"given": {"http": [{"method": "GET", "url": "https://orders.example.test/visible/other", "response": {"status": 200, "body": []}}]},
 "when": {"request": {"method": "GET", "path": "/orders/export/json", "headers": {"x-test-operator": "other"}}},
 "then": {"response": {"status": 200, "body": {"orders": [], "orderCount": 0}}}}"#;

// An export with no operator, denied with no upstream reply recorded.
const DENIED_EXAMPLE: &str = r#"{"when": {"request": {"method": "GET", "path": "/orders/export/json"}},
 "then": {"response": {"status": 403}}}"#;

// A cancellation delivered, after which no message is sent.
const CANCELLED_EXAMPLE: &str = r#"{"when": {"message": {"topic": "order-cancelled", "payload": {"id": "42"}}},
 "then": {"messages": []}}"#;

// The tree `omnia_work` builds, its scenario's test filled and run, and the
// guest built where the adapter replays it.
async fn replay_tree() -> Scratch {
    let project = omnia_tree().await;
    let model = ScriptedModel::answering([EMPTY_REPORT]);
    OMNIA.build_work(&project, &model, &omnia_work()).await.expect("a turn filling nothing");
    fill(&project);
    project.write(GUEST_WASM, "\0asm");
    project
}

// `assignment` with its route contract standing but not edited, so its
// scenarios are judged against no contract.
fn uncontracted(mut assignment: Assignment) -> Assignment {
    assignment
        .operations
        .retain(|operation| !matches!(operation, Operation::Add { id } if id == "CON-001"));
    assignment
}

// The handler `omnia_work`'s scaffold lays, answering order 42 and no other.
const OMNIA_HANDLER_ANSWERS: &str = r#"    if id == "42" {
        Ok(Json(ReadOutput {}))
    } else {
        Err(omnia_sdk::not_found!("no order {id}"))
    }
"#;

// Fills the scaffold's handler and its scenario tests as a build would: each
// test unignored, requesting the path its `When` names and asserting the
// status its `Then` states, `404` for a missing order and else `200` with the
// empty order.
fn fill(project: &Scratch) {
    let module = text(project, "crates/orders/src/orders.rs");
    assert!(module.contains(OMNIA_HANDLER_MARKER), "the scaffold lays the handler:\n{module}");
    project.write(
        "crates/orders/src/orders.rs",
        module.replace(OMNIA_HANDLER_MARKER, OMNIA_HANDLER_ANSWERS),
    );

    let tests = text(project, "crates/orders/tests/orders.rs");
    let mut filled = String::new();
    let (mut path, mut missing, mut unfilled) = (None, false, false);
    for line in tests.lines() {
        let trimmed = line.trim();
        if let Some(when) = trimmed.strip_prefix("//   When GET ") {
            path = when.strip_suffix(" is called").map(str::to_owned);
        }
        if let Some(then) = trimmed.strip_prefix("//   Then ") {
            missing = then.contains("no order");
        }
        if trimmed.starts_with("#[ignore") {
            continue;
        }
        if trimmed == r#"let id = "<id>";"# {
            let path = path.take().expect("each scenario's `When` names its path");
            let assertion = if missing {
                "    assert_eq!(status, StatusCode::NOT_FOUND);\n    let _ = body;\n".to_owned()
            } else {
                "    assert_eq!(status, StatusCode::OK);\n    assert_eq!(body, serde_json::json!({}));\n"
                    .to_owned()
            };
            write!(
                filled,
                "    let runtime = boot(backends().await).await;\n    let request = \
                 Request::get(\"{path}\").body(Bytes::new()).expect(\"request\");\n    let \
                 (status, body) = call(&runtime, request).await;\n    \
                 runtime.shutdown();\n{assertion}"
            )
            .expect("writing to a string");
            unfilled = true;
            continue;
        }
        if unfilled {
            unfilled = !trimmed.starts_with("todo!(");
            continue;
        }
        filled.push_str(line);
        filled.push('\n');
    }
    assert!(!filled.contains("todo!") && !filled.contains("<id>"), "every test filled:\n{filled}");
    syn::parse_file(&filled)
        .unwrap_or_else(|err| panic!("the filled tests parse: {err}\n{filled}"));
    project.write("crates/orders/tests/orders.rs", filled);
}

// The command replaying `contract`'s example: its state, its stimulus, the
// records it names, and whether it names messages.
fn replay_argv(contract: &emery_sdk::spec::Contract) -> Vec<String> {
    let example = stimulus(contract);
    let read: Vec<_> = example
        .then
        .records
        .iter()
        .map(|record| serde_json::json!({ "store": record.store, "key": record.key }))
        .collect();
    let stimulus = serde_json::json!({
        "given": example.given,
        "when": example.when,
        "read": read,
        "messages": example.then.messages.is_some(),
    });
    [
        "env",
        "cargo",
        "run",
        "--quiet",
        "--manifest-path",
        "target/emery-replay/Cargo.toml",
        "--target-dir",
        "target",
        "--",
        GUEST_WASM,
    ]
    .map(str::to_owned)
    .into_iter()
    .chain([stimulus.to_string()])
    .collect()
}

fn runs_driver(argv: &[String]) -> bool {
    matches!(argv.get(1..3), Some([program, verb]) if program == "cargo" && verb == "run")
}

// The loop over `project` passing and the driver building, then each of
// `assignment`'s examples replayed exiting with `stdouts` in turn.
fn replayed(project: &Scratch, assignment: &Assignment, stdouts: &[String]) -> Toolchain {
    let exits: Vec<(i32, &str)> = stdouts.iter().map(|stdout| (0, stdout.as_str())).collect();
    replayed_exits(project, assignment, &exits)
}

fn replayed_exits(project: &Scratch, assignment: &Assignment, exits: &[(i32, &str)]) -> Toolchain {
    let mut toolchain = passing(project).answering(&DRIVER_BUILD, exit(0, "", ""));
    let examples =
        assignment.specification.contracts.iter().filter(|contract| contract.is_example());
    for (contract, (code, stdout)) in examples.zip(exits) {
        let argv = replay_argv(contract);
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        toolchain = toolchain.answering(&argv, exit(*code, stdout, "thread 'main' panicked"));
    }
    toolchain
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

// A build of `start` requirements alone, no contract fixing a route: one
// the component cannot show, one it answers.
fn startup_work() -> Work {
    let mut work = work_for(&["start.refuse-without-secret", "start.not-found"]);
    work.requirements[0].scenarios =
        vec![scenario(&["no signing secret is set"], "the service starts", "it refuses to run")];
    work.requirements[1].scenarios =
        vec![scenario(&[], "GET /nothing-here is requested", "the status is 404")];
    work
}

// The startup suite a fresh scaffold lays for `startup_work`.
const START_SUITE: &str = r#"//! The startup scenarios, over the root package's compiled component.

mod support;

use omnia_test::host::Backends;
use support::boot;

// The backends every scenario starts from: set a setting or a double on them in the arrangement.
async fn backends() -> Backends {
    Backends::defaults().await
}

// REQ-001 start.refuse-without-secret: SCN-001
//   Given no signing secret is set
//   When the service starts
//   Then it refuses to run
#[tokio::test]
#[ignore = "REQ-001 SCN-001: unfilled"]
async fn the_service_starts() {
    let runtime = boot(backends().await).await;
    runtime.shutdown();
    todo!("REQ-001 SCN-001: arrange, act, assert")
}

// REQ-002 start.not-found: SCN-001
//   When GET /nothing-here is requested
//   Then the status is 404
#[tokio::test]
#[ignore = "REQ-002 SCN-001: unfilled"]
async fn get_nothing_here_is_requested() {
    let runtime = boot(backends().await).await;
    runtime.shutdown();
    todo!("REQ-002 SCN-001: arrange, act, assert")
}
"#;

// `REQ-002`'s test as the scaffold lays it, and filled: an unknown path
// sent through the compiled component.
const START_NOT_FOUND_MARKER: &str = r#"#[ignore = "REQ-002 SCN-001: unfilled"]
async fn get_nothing_here_is_requested() {
    let runtime = boot(backends().await).await;
    runtime.shutdown();
    todo!("REQ-002 SCN-001: arrange, act, assert")
}
"#;
const START_NOT_FOUND_FILLED: &str = r#"async fn get_nothing_here_is_requested() {
    let runtime = boot(backends().await).await;
    let request = Request::get("/nothing-here").body(Bytes::new()).expect("request");
    let response = send(&runtime, request).await.expect("request served");
    runtime.shutdown();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
"#;
const START_IMPORTS: &str = "use omnia_test::host::Backends;\n";
const START_IMPORTS_FILLED: &str = "use axum::http::{Request, StatusCode};\nuse bytes::Bytes;\nuse omnia_test::host::{Backends, send};\n";

// The edits filling `REQ-002`'s startup test.
fn fill_start_not_found() -> Vec<Edit> {
    vec![
        Edit::new(START_TESTS, START_IMPORTS, START_IMPORTS_FILLED),
        Edit::new(START_TESTS, START_NOT_FOUND_MARKER, START_NOT_FOUND_FILLED),
    ]
}

// The root build script booting the root package's own component.
const START_BUILD: &str = r#"//! Compiles this package to a `wasm32-wasip3` component for `tests/start.rs`
//! and generates `gen.rs` with its path constant (`COMPONENT_GUEST`) for the
//! suite to `include!`.
//!
//! The nested build compiles this same package for `wasm32`, running this
//! script again; `Components` is a no-op under that target, so the recursion
//! stops there.

fn main() {
    omnia_test::build::Components::in_workspace(".")
        .packages(["guest"])
        .group("component")
        // `Cargo.lock` is outside the dep-info the nested build emits.
        .track(["Cargo.lock"])
        .build()
        .write_gen("gen.rs");
}
"#;

// The root manifest's harness lines, after the last line of its target-gated
// dev-dependencies table.
const START_HARNESS: &str = r#"tower.workspace = true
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
serde_json.workspace = true

[build-dependencies]
omnia-test = { workspace = true, features = ["build"] }
"#;
const START_HARNESS_ANCHOR: &str = "tower.workspace = true\n";

// The template's root manifest with the startup harness lines.
fn start_manifest() -> String {
    omnia_seed("Cargo.toml").replace(START_HARNESS_ANCHOR, START_HARNESS)
}

// The stems' shared test support, booting the root package's component.
fn start_support() -> String {
    OMNIA_SUPPORT.replace("ORDERS_GUEST", "COMPONENT_GUEST").replace("\"orders\"", "\"guest\"")
}

// The startup suite laid, and `REQ-002`'s test filled and covered.
async fn startup_tree() -> Scratch {
    let project = omnia_tree().await;
    let report = r#"{"covered": ["REQ-002"], "written": ["tests/start.rs"]}"#;
    let model = ScriptedModel::answering([report]).calling(0, [edit_files(fill_start_not_found())]);
    OMNIA
        .build_work(&project, &model, &startup_work())
        .await
        .expect("the filled suite is accepted");
    model.assert_exhausted();
    project
}
