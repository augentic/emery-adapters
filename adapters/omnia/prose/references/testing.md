# Testing

One test per acceptance scenario, in the stem's `tests/<part>.rs` as the [layout](layout.md) places it, driving the stem's precompiled WebAssembly component in process over `omnia_test::host::Backends` (`support::boot(backends).await`), with nothing of the network and nothing live. A stem's tests drive the component with an HTTP request through `omnia_test::host::send` and with a delivery through `omnia_test::host::deliver`, so every route and topic is asserted across the component boundary; the two root rungs (`tests/routes.rs`, `tests/messaging.rs`) build the merged router natively and check that it refuses an unknown path or topic, and nothing of a stem's goes in them. A build whose requirements are all `start`, with no route a contract fixes and no stem to own them, has its scenarios tested in the root package's `tests/start.rs` instead, through the root package's own component, as [the startup suite](#the-startup-suite) spells it.

## The file

`crates/<stem>/tests/<part>.rs` boots the stem's component over `Backends` through `support::boot` and sends it one request or delivery per scenario. The adapter scaffolds the file before the turn: `mod support;`, the prelude, and one ignored test per scenario over the act its requirement carries. Filled, the file reads:

```rust
//! The acceptance scenarios of the `placing` part of the `orders` stem, over the host backends.

mod support;

use axum::http::header::CONTENT_TYPE;
use axum::http::{Request, StatusCode};
use bytes::Bytes;
use common::topic;
use omnia::{Provides, Runtime};
use omnia_test::host::{Backends, Sink, send};
use omnia_wasi_http::WasiHttp;
use orders::placing::Placed;
use serde_json::Value;
use support::boot;

// The backends every scenario starts from, the part's settings seeded: give each its
// value for the scenarios, and set a double on the backends in the arrangement.
async fn backends() -> Backends {
    Backends::defaults().await.config([("ORDERS_LIMIT", "2")])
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

// REQ-030 orders.place: An order within the limit is placed
//   Given a limit of two lines
//   When an order of two lines is placed
//   Then it is answered and published once
#[tokio::test]
async fn an_order_within_the_limit_is_placed() {
    let sink = Sink::default();
    let runtime = boot(backends().await.messaging(sink.clone())).await;
    let request = Request::post("/orders")
        .header(CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"lines": ["tea", "cake"]}"#))
        .expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    assert_eq!(status, StatusCode::OK, "{body}");
    let placed: Placed = serde_json::from_value(body).expect("a placement");
    assert_eq!(placed.lines, 2);
    let sent = sink.sent();
    assert_eq!(sent.len(), 1, "the placement is published once");
    assert_eq!(sent[0].topic, topic::ORDER_PLACED);
}

// REQ-030 orders.place: An order past the limit is refused
//   Given a limit of two lines
//   When an order of three lines is placed
//   Then it is refused and nothing is published
#[tokio::test]
async fn an_order_past_the_limit_is_refused() {
    let sink = Sink::default();
    let runtime = boot(backends().await.messaging(sink.clone())).await;
    let request = Request::post("/orders")
        .header(CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"lines": ["tea", "cake", "jam"]}"#))
        .expect("request");
    let (status, _body) = call(&runtime, request).await;
    runtime.shutdown();
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(sink.sent().is_empty(), "nothing is published");
}
```

- One `#[tokio::test]` per scenario, named by the scenario in snake_case: `an_order_with_no_items_is_refused`. The adapter scaffolds each before the turn, under `#[ignore = "<id> <scenario>: unfilled"]`, with the scenario's `GIVEN`, `WHEN`, and `THEN` in a comment above it and its act laid from the requirement's route or message — `boot(backends().await).await` and `call(&runtime, request)` over `Bytes::from("{}")` or `Bytes::new()`, a path parameter bound above it by `let <param> = "<param>";`; a delivery through `deliver(&runtime, topic::<NAME>, b"{}")`; a module with no route or topic over `backends().await` alone — followed by `runtime.shutdown();` and `todo!("<id> <scenario>: arrange, act, assert")`. Fill the test as one edit over the block the brief quotes: the `#[ignore = ..]` line gone, the parameter, body, or payload the scenario states in place of the placeholders, and the `let _ = ..;` line replaced by the assertions. A scenario the specification gives you is a test; invent none, and delete none.
- The `WHEN` is the request — its method, path, headers, and body — and the state the backends start in; the `THEN` is the response's status and body, and what the doubles hold after. A handler's `Ok` is `200` with the output as JSON, or the status it names; its `Err` is the class's status, `400` for `bad_request`, `404` for `not_found`, `409` for `conflict`, `500` for `server_error`, `502` for `bad_gateway`. Assert the status and the reason the scenario states in the body's `error`, `message` or optional `detail` field. When a scenario's `THEN` is `[unknown]`, leave the requirement out of `covered` unless its statement settles the outcome. Only then derive the assertion from the statement (for example, `StatusCode::BAD_REQUEST` when the requirement states an input is rejected on validation failure, or asserting the returned value or published messages), and include the requirement in `covered`.
- The prelude is the adapter's, rendered with the functions the part's tests use and nothing more: `backends()`, the host bundle every scenario starts from, each setting the part's `Settings` struct reads seeded under its key with a `"<value>"` placeholder the turn replaces with the value the scenarios run under; and `call(&runtime, request)`, one request through the booted component answered as `(StatusCode, serde_json::Value)`, the body read as JSON so an assertion is over a field, `body["status"]`, or a typed read, `serde_json::from_value(body)`, and never over the bytes of a literal. A delivery is `deliver(&runtime, topic::NAME, payload)` from `omnia_test::host`, the topic the table's constant. `Backends` and its doubles share state across clones: clone `backends` or a double into `boot(backends.clone()).await`, run the calls, shut the runtime down with `runtime.shutdown()`, and read what was stored or recorded from the original handle. A setting one scenario alone changes is set in its arrangement by building the config whole, `backends().await.config([("ORDERS_LIMIT", "3")])`, since `.config(..)` replaces the map rather than merging into it, so every key the part reads goes with it; an upstream double is `.http(http.clone())` on the same bundle. A `GET` is `Request::get("/orders/42").body(Bytes::new())`, a query `Request::get("/orders?status=open").body(Bytes::new())`, as the laid act spells it.
- Supply only the caller headers and configuration the approved records call for. Never add a test header to pass an invented gate, or seed a key to supply a fixed address. Match the upstream double against the stated address instead.
- The file declares nothing `pub`: the workspace lints want a doc on every public item, a test file included, and a helper is a private `fn`.
- The tests reach the stem's `pub` types and pure helpers as `<stem>::<part>::<Type>`; what a handler stored in `keyvalue` is read back from `backends.state("orders.order.42").await` (under the portable `.`-separated key, or a `pub fn order_key` the module shares with its readers).
- A consumer is driven through the stem's component with `deliver`: the delivery's `topic` the table's constant and its `payload` the wire's bytes:

```rust
use common::topic;
use omnia_test::host::deliver;

// REQ-032 orders.count: Placements are counted
//   Given two placements
//   When each is delivered
//   Then the count is their lines
#[tokio::test]
async fn placements_are_counted() {
    let backends = backends().await;
    let runtime = boot(backends.clone()).await;
    for lines in [1, 2] {
        let payload = serde_json::to_vec(&Placed { lines }).expect("a placement");
        deliver(&runtime, topic::ORDER_PLACED, payload).await.expect("a placement is counted");
    }
    runtime.shutdown();
    assert_eq!(
        backends.state("orders.lines-placed").await.as_deref(),
        Some(b"3".as_slice()),
        "the placements are counted"
    );
}
```

  A delivery the decoder fails on or the handler rejects with `BadRequest` or `Conflict` is `Err(HandleError::Rejected(..))`, `expect_err` and `matches!` over it; one that fails with `NotFound`, `ServerError`, or `BadGateway` is `Err(HandleError::Released { .. })`, `HandleError` from `omnia_test::host`.

- Where a handler or a helper deserializes an XML payload or an upstream JSON response, the test feeds the exact root wire format — `<Envelope><ShipmentNotice><primaryRef>5226</primaryRef>...` for XML, a top-level JSON array `[{"facility_code":"WH-101",...}]` or a root object `{"all":[{"carrierId":"..."}]}` without an outer `{"data":...}` wrapper for `MatchedHttp` — and asserts that the parsed fields (`primary_ref`, `secondary_ref`, `issue_date`, `legs`) and the published message's nested wire fields (`eventType`, `receivedAt`, `messageData.timestamp`, `remoteData.externalId`, `locationData.latitude`) match.
- A module with no route or topic whose `pub fn`s are pure (calling no `omnia_sdk` host interface) tests those functions directly, each scenario a call and an assertion over its result; any code reaching an `omnia_sdk` host interface traps off `wasm32` (`unreachable!`), so it is always driven through `boot(backends).await`.
- A rule another stem exports and your handler calls at its top — `auth::authentication::authenticate` — is asserted where the call stands: `a_request_without_a_token_is_refused` is a test of the stem whose route it is, driven through that stem's component over the settings or `FixedIdentity` the rule reads; the rule's own stem tests the function where it stands.
- The stem's manifest already carries `[[example]]` (`<stem>-guest`), `[build-dependencies]` (`omnia-test` with `["build"]`), and `[target.'cfg(not(target_arch = "wasm32"))'.dev-dependencies]` (`bytes`, `omnia`, `omnia-test` with `["host"]`, the ten `omnia-wasi-*` crates, and `tokio`), and the adapter scaffolds `build.rs`, `guest.rs`, and `tests/support/mod.rs` beside it. Never edit those sections or files: a crate an arrangement needs beyond them (`http` where `axum::http` is not used, `jiff`, `uuid`) is one line in the stem's `[dependencies]`, never an extra dev-dependency. No mocking crate, no test framework, no fixture file.

## The doubles

`Backends::defaults().await` provides in-memory host backends for every interface; each is configured or replaced with a builder method on `Backends`, and shares state across clones so a test clones a double into `boot(..).await` and inspects it after `runtime.shutdown()`. The prelude's `backends()` seeds every key the part's `Settings` struct reads. The builders and readers of each double, with their full signatures, are in [the omnia API](omnia-api.md); the ones a scenario reaches for:

| Interface | Set with | Read back |
| --- | --- | --- |
| `config` | `.config([("RATES_URL", "https://rates.example/v1")])` | — |
| `keyvalue` | `backends.keyvalue.open_bucket(STATE_BUCKET.to_owned()).await`, then `bucket.set(key.into(), bytes, Lifetime::Replace(None), None).await` | `backends.state(key).await` |
| `blobstore` | `backends.blobstore.create_container(name.into()).await`, then `container.write_data(obj.into(), bytes).await` | `backends.object(container, obj).await` |
| `docstore` | `.docstore(docs.clone())` over `DocStoreDefault::connect_with(ConnectOptions { collections: vec![..] }).await`, `docs.put(col, Document { id, data }).await` | `docs.get(col, id).await` |
| `sql` | `.sql(tables.clone())` over `ScriptedTables::default().on_query(matches, ResultSet { columns, rows }).on_exec(matches, affected)` with `omnia_test::host::sql::ResultSet` (name columns even for zero rows) | `tables.statements()`, `tables.transactions()` |
| `http` | `.http(http.clone())` over `MatchedHttp::default().on(Method::GET, "https://rates.example/v1/NZD", response)`, `response` an `http::Response<Bytes>` | `http.requests()` |
| `identity` | `.identity(id.clone())` over `FixedIdentity::new("token")` | `id.asked()` |
| `messaging` | `.messaging(sink.clone())` over `Sink::default()` | `sink.sent()`, each `{ topic, payload, metadata, .. }` |
| `websocket` | `.websocket(sink.clone())` over `Sink::default()` | `sink.broadcasts()` |

An arrangement over an upstream and a topic:

```rust
let upstream = Response::builder()
    .status(200)
    .body(Bytes::from_static(br#"{"currency":"NZD","rate":1.62}"#))
    .expect("response");
let http = MatchedHttp::default().on(Method::GET, "https://rates.example/v1/NZD", upstream);
let sink = Sink::default();
let runtime = boot(
    backends()
        .await
        .config([("RATES_URL", "https://rates.example/v1")])
        .http(http.clone())
        .messaging(sink.clone()),
)
.await;

let request = Request::get("/rates/NZD").body(Bytes::new()).expect("request");
let (status, body) = call(&runtime, request).await;
runtime.shutdown();

assert_eq!(status, StatusCode::OK, "{body}");
let seen: Rate = serde_json::from_value(body).expect("a rate");
assert_eq!(seen.currency, "NZD");
assert_eq!(http.requests().len(), 1);
assert_eq!(sink.sent()[0].topic, topic::RATE_SEEN);
```

An unmatched request on `MatchedHttp` returns `502 Bad Gateway` naming the method and URL, and an unmatched statement on `ScriptedTables` fails with `sql::Error::Invalid` (while `Backends::defaults()` without `.sql(..)` runs a private `:memory:` SQLite database), so the arrangement scripts every upstream or table call the handler makes; a scenario of an upstream that fails is a scripted `503` response on `MatchedHttp`.

## The root rungs

`tests/routes.rs` builds `guest::router()` natively and sends it a path no stem serves; `tests/messaging.rs` builds it and delivers a topic no stem consumes. Both are static: they prove the composition builds, which is where two stems serving one path under one method, or consuming one topic, panic with the path or the topic named, and that the router refuses what no stem claims. Neither takes a line of a slice's, and neither stands in for a scenario of the stem's.

## The startup suite

Where a build's requirements are all `start`, with no route a contract fixes and no stem crate in the tree, the adapter lays `tests/start.rs` in the root package `guest`, beside the two rungs: `mod support;`, the prelude, and one test per scenario under `#[ignore = "<REQ-NNN> <SCN-NNN>: unfilled"]`, each booting the root package's component and shutting it down over a marker. Its harness is the root `build.rs`, which compiles the package itself to `wasm32-wasip3`, `tests/support/mod.rs`, whose `boot(backends)` boots that component over `Backends`, and the lines after `tower.workspace = true` in the root `Cargo.toml` naming the host crates and `omnia-test`; the adapter lays all three and none is edited. A test is filled as a stem's is: the request or the delivery the scenario states, sent with `omnia_test::host::send` or `omnia_test::host::deliver`, and the status and body it states asserted, importing what it uses (`axum::http::{Request, StatusCode}`, `bytes::Bytes`). The component holds the router and nothing else of `start`, so a test can show what the router and the host do with no stem, such as an unknown path answered `404`; a scenario only a later stem's route or the host's start-up would show keeps its ignored test, and its requirement stays out of `covered`. A later build keeps the file as it stands and its tests passing; verification runs it alone, `cargo test -p guest --test start`, and decides each scenario its test shows.

## What a test never does

- Listen on a port, open a socket, or connect to anything: the stem's component is driven in process with `send` and `deliver`, and a service the tree does not run is a double on `Backends`, never a live connection.
- Read a file, an environment variable, or the host clock for its arrangement: the test's data is in the test.
- Call a handler or helper that reaches an `omnia_sdk` host interface directly in native Rust: off `wasm32`, every host import panics with `unreachable!`, so drive it through `support::boot(backends).await`.
- Edit `build.rs`, `guest.rs`, or `tests/support/mod.rs`, a stem's or the root's.
- Sleep, retry, or wait on a timer.
- Keep its `#[ignore = ..]` line once filled, or pass by asserting nothing: a scenario the module does not yet satisfy keeps the ignored test the adapter scaffolded, as scaffolded, and its requirement stays out of `covered`; a filled test runs and asserts what the scenario states.
