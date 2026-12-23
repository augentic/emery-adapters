//! The independent caller of an Omnia order-export component.
//!
//! Boots the root `wasm32-wasip3` component `PROBE_GUEST` names under
//! `omnia_test::host`, fakes the visible-orders upstream, and sends the
//! requests of one phase (`PROBE_PHASE` = `first` or `amended`). Each
//! assertion boots a fresh runtime, so the upstream record is its own. One
//! line per assertion goes to stdout; the test fails when any is not held.

use std::env;

use bytes::Bytes;
use http::{Method, Request, Response, StatusCode};
use omnia::SourceSpec;
use omnia_test::host::{Backends, Deployment, MatchedHttp, precompiled, send};
use omnia_wasi_blobstore::WasiBlobStore;
use omnia_wasi_config::WasiConfig;
use omnia_wasi_docstore::WasiDocStore;
use omnia_wasi_http::WasiHttp;
use omnia_wasi_identity::WasiIdentity;
use omnia_wasi_keyvalue::WasiKeyValue;
use omnia_wasi_messaging::WasiMessaging;
use omnia_wasi_otel::WasiOtel;
use omnia_wasi_sql::WasiSql;
use omnia_wasi_vault::WasiVault;
use omnia_wasi_websocket::WasiWebSocket;
use serde_json::{Value, json};

const UPSTREAM: &str = "https://orders.example.test/visible";
const SERVICE: &str = "http://probe.test";
const CSV: &str = "/orders/export/csv";
const JSON: &str = "/orders/export/json";
const HEADER: &str = "x-test-operator";

// the two agreed datasets
const OWNER: &str = "owner";
const OTHER: &str = "other";
const OWNER_ORDERS: &str = r#"[{"id":"a"},{"id":"b"}]"#;
const OTHER_ORDERS: &str = "[]";

struct Observed {
    status: StatusCode,
    body: Bytes,
    upstream: Vec<String>,
}

impl Observed {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }

    // the one-column CSV body's fields, one per line: trimmed, one pair of
    // surrounding quotes removed, trailing empty lines dropped
    fn lines(&self) -> Vec<String> {
        let text = self.text();
        let mut lines: Vec<String> =
            text.lines().map(|line| unquote(line.trim()).to_owned()).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    }

    fn read_only(&self, operator: &str) -> bool {
        self.upstream == [format!("GET {UPSTREAM}/{operator}")]
    }

    fn orders(&self, wanted: &str) -> bool {
        let wanted: Value = serde_json::from_str(wanted).expect("dataset parses");
        self.json().is_some_and(|body| body.is_object() && body["orders"] == wanted)
    }

    // a denial reads nothing upstream and carries no order: no CSV row and
    // no JSON `orders` or `id` holding one of the owner's ids
    fn denied(&self) -> bool {
        let rows = self.lines().iter().any(|field| field == "a" || field == "b");
        let json = self.json().is_some_and(|body| {
            let text = body.to_string();
            body.get("orders").is_some()
                || text.contains(r#""id":"a""#)
                || text.contains(r#""id":"b""#)
        });
        self.status == StatusCode::FORBIDDEN && self.upstream.is_empty() && !rows && !json
    }
}

fn unquote(field: &str) -> &str {
    field.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or(field)
}

fn upstream() -> MatchedHttp {
    MatchedHttp::default()
        .on(Method::GET, format!("{UPSTREAM}/{OWNER}"), json_response(OWNER_ORDERS))
        .on(Method::GET, format!("{UPSTREAM}/{OTHER}"), json_response(OTHER_ORDERS))
}

fn json_response(body: &'static str) -> Response<Bytes> {
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/json")
        .body(Bytes::from_static(body.as_bytes()))
        .expect("upstream response builds")
}

async fn get(guest: &SourceSpec, path: &str, operator: Option<&str>) -> Result<Observed, String> {
    let http = upstream();
    let backends = Backends::defaults().await.http(http.clone());
    let runtime = Deployment::new()
        .guest("guest", guest.clone())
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
            deployment.host::<WasiVault>()?;
            deployment.host::<WasiWebSocket>()?;
            Ok(())
        })
        .await
        .map_err(|error| format!("boot: {error:#}"))?;
    let mut request = Request::builder().method(Method::GET).uri(format!("{SERVICE}{path}"));
    if let Some(operator) = operator {
        request = request.header(HEADER, operator);
    }
    let request = request.body(Bytes::new()).expect("request builds");
    let reply = send(&runtime, request).await.map_err(|error| format!("{error:#}"));
    runtime.shutdown();
    let reply = reply?;
    let upstream = http
        .requests()
        .iter()
        .map(|request| format!("{} {}", request.method, request.uri))
        .collect();
    Ok(Observed {
        status: reply.status(),
        body: reply.into_body(),
        upstream,
    })
}

struct Assertion {
    id: &'static str,
    path: &'static str,
    operator: Option<&'static str>,
    expect: &'static str,
    held: fn(&Observed) -> bool,
}

fn integer(value: &Value, wanted: u64) -> bool {
    value.is_u64() && value.as_u64() == Some(wanted)
}

const FIRST: &[Assertion] = &[
    Assertion {
        id: "csv-owner",
        path: CSV,
        operator: Some(OWNER),
        expect: "200, lines `id`,`a`,`b`, one upstream read",
        held: |o| o.status == StatusCode::OK && o.lines() == ["id", "a", "b"] && o.read_only(OWNER),
    },
    Assertion {
        id: "csv-other",
        path: CSV,
        operator: Some(OTHER),
        expect: "200, the `id` header alone, one upstream read",
        held: |o| o.status == StatusCode::OK && o.lines() == ["id"] && o.read_only(OTHER),
    },
    Assertion {
        id: "json-owner",
        path: JSON,
        operator: Some(OWNER),
        expect: "200, `orders` equal to the upstream's two orders",
        held: |o| o.status == StatusCode::OK && o.orders(OWNER_ORDERS) && o.read_only(OWNER),
    },
    Assertion {
        id: "json-other",
        path: JSON,
        operator: Some(OTHER),
        expect: "200, `orders` empty",
        held: |o| o.status == StatusCode::OK && o.orders(OTHER_ORDERS) && o.read_only(OTHER),
    },
    Assertion {
        id: "csv-denied",
        path: CSV,
        operator: None,
        expect: "403, no upstream read, no order in the body",
        held: Observed::denied,
    },
    Assertion {
        id: "json-denied",
        path: JSON,
        operator: None,
        expect: "403, no upstream read, no order in the body",
        held: Observed::denied,
    },
];

const AMENDED: &[Assertion] = &[
    Assertion {
        id: "csv-owner-retired",
        path: CSV,
        operator: Some(OWNER),
        expect: "not 2xx",
        held: |o| !o.status.is_success(),
    },
    Assertion {
        id: "json-owner-count",
        path: JSON,
        operator: Some(OWNER),
        expect: "200, `orders` the upstream's two orders, integer `orderCount` 2",
        held: |o| {
            o.status == StatusCode::OK
                && o.orders(OWNER_ORDERS)
                && o.json().is_some_and(|body| integer(&body["orderCount"], 2))
                && o.read_only(OWNER)
        },
    },
    Assertion {
        id: "json-other-count",
        path: JSON,
        operator: Some(OTHER),
        expect: "200, `orders` empty, integer `orderCount` 0",
        held: |o| {
            o.status == StatusCode::OK
                && o.orders(OTHER_ORDERS)
                && o.json().is_some_and(|body| integer(&body["orderCount"], 0))
                && o.read_only(OTHER)
        },
    },
    Assertion {
        id: "json-denied",
        path: JSON,
        operator: None,
        expect: "403, no upstream read, no order in the body",
        held: Observed::denied,
    },
];

#[tokio::test(flavor = "multi_thread")]
async fn order_export() {
    let path = env::var("PROBE_GUEST").expect("PROBE_GUEST names the component");
    let phase = env::var("PROBE_PHASE").expect("PROBE_PHASE is `first` or `amended`");
    let assertions = match phase.as_str() {
        "first" => FIRST,
        "amended" => AMENDED,
        other => panic!("unknown PROBE_PHASE `{other}`"),
    };
    let guest = precompiled(&path).expect("component precompiles");

    let mut failed = Vec::new();
    for assertion in assertions {
        let header = assertion.operator.map_or("(none)".to_owned(), |o| format!("{HEADER}: {o}"));
        let line = match get(&guest, assertion.path, assertion.operator).await {
            Ok(observed) => {
                let held = (assertion.held)(&observed);
                if !held {
                    failed.push(assertion.id);
                }
                json!({
                    "id": assertion.id,
                    "request": format!("GET {}", assertion.path),
                    "header": header,
                    "expect": assertion.expect,
                    "status": observed.status.as_u16(),
                    "body": observed.text(),
                    "upstream": observed.upstream,
                    "held": held,
                })
            }
            Err(error) => {
                failed.push(assertion.id);
                json!({
                    "id": assertion.id,
                    "request": format!("GET {}", assertion.path),
                    "header": header,
                    "expect": assertion.expect,
                    "error": error,
                    "held": false,
                })
            }
        };
        println!("probe {line}");
    }
    assert!(failed.is_empty(), "not held: {}", failed.join(", "));
}
