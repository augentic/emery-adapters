//! Replays one recorded example against the candidate's guest component.
//!
//! The `omnia` target adapter writes this program beneath the candidate's
//! ignored `target/emery-replay/` and runs it once per example, in a fresh
//! process, through the host's confined toolchain. It takes the guest's
//! path and one stimulus as JSON: the example's `given` and `when`, the
//! records to read back by store and key, and whether to capture the
//! messages sent. What must follow never reaches it.
//!
//! It boots the guest over in-memory backends and recording doubles, seeds
//! the records, sends the request or delivers the message, and prints one
//! JSON line: `{"observed": ..}` or `{"unavailable": "<why>"}`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use bytes::Bytes;
use omnia::wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use omnia::{
    Connect as _, DeploymentBuilder, Grants, GuestEntry, LevelFilter, Manifest, Mode, Stdio,
};
use omnia_test::host::{Backends, Sink, deliver, precompiled, send};
use omnia_wasi_blobstore::WasiBlobStore;
use omnia_wasi_config::WasiConfig;
use omnia_wasi_docstore::WasiDocStore;
use omnia_wasi_http::WasiHttp;
use omnia_wasi_identity::WasiIdentity;
use omnia_wasi_keyvalue::{
    Bucket, ConnectOptions, FutureResult, KeyValueClient, KeyValueDefault, Lifetime, WasiKeyValue,
};
use omnia_wasi_messaging::WasiMessaging;
use omnia_wasi_otel::WasiOtel;
use omnia_wasi_sql::WasiSql;
use omnia_wasi_websocket::WasiWebSocket;
use serde::Deserialize;
use serde_json::{Map, Value, json};

// The WASI interfaces an omnia guest imports, then the omnia interfaces the
// replay serves in memory. No host is granted, so the guest reaches no
// network.
const INTERFACES: [&str; 13] = [
    "wasi:cli",
    "wasi:clocks",
    "wasi:http",
    "wasi:random",
    "omnia:blobstore",
    "omnia:config",
    "omnia:docstore",
    "omnia:identity",
    "omnia:keyvalue",
    "omnia:messaging",
    "omnia:otel",
    "omnia:sql",
    "omnia:websocket",
];

// The longest one stimulus may take.
const STIMULUS: Duration = Duration::from_secs(60);

const CAPTURE_BYTES: usize = 4 << 20;

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Stimulus {
    #[serde(default)]
    given: Given,
    when: When,
    #[serde(default)]
    read: Vec<Key>,
    #[serde(default)]
    messages: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Given {
    #[serde(default)]
    records: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Record {
    store: String,
    key: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Key {
    store: String,
    key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum When {
    Request(Request),
    Message(Message),
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Request {
    method: String,
    path: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "present")]
    body: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Message {
    topic: String,
    payload: Value,
}

// Every store a guest opens, by name, each empty until seeded. The default
// backend serves only the buckets a deployment declares, and a replay cannot
// know which a candidate opens.
#[derive(Clone, Debug, Default)]
struct Stores {
    opened: Arc<Mutex<BTreeMap<String, KeyValueDefault>>>,
}

impl KeyValueClient for Stores {
    fn open_bucket(&self, identifier: String) -> FutureResult<Arc<dyn Bucket>> {
        let stores = self.clone();
        Box::pin(async move {
            let held = stores.opened.lock().expect("stores lock").get(&identifier).cloned();
            let store = match held {
                Some(store) => store,
                None => {
                    let options = ConnectOptions { buckets: vec![identifier.clone()] };
                    let store = KeyValueDefault::connect_with(options).await?;
                    let mut opened = stores.opened.lock().expect("stores lock");
                    opened.entry(identifier.clone()).or_insert(store).clone()
                }
            };
            store.open_bucket(identifier).await
        })
    }
}

// A body given as `null` is a body: only an absent one is none.
fn present<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(input).map(Some)
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let line = match replay().await {
        Ok(observed) => json!({ "observed": observed }),
        Err(error) => json!({ "unavailable": format!("{error:#}") }),
    };
    println!("{line}");

    // HACK: the host's background tasks hold the runtime's shutdown for a
    // minute, and the answer is already out
    let _ = std::io::Write::flush(&mut std::io::stdout());
    std::process::exit(0);
}

async fn replay() -> Result<Value> {
    let mut args = std::env::args().skip(1);
    let (Some(guest), Some(stimulus), None) = (args.next(), args.next(), args.next()) else {
        bail!("usage: emery-replay <guest.wasm> <stimulus-json>");
    };
    let stimulus: Stimulus = serde_json::from_str(&stimulus).context("reading the stimulus")?;

    let started = Instant::now();

    // fresh backends: every store empty but the records seeded, and a sink
    // recording every message sent
    let keyvalue = Stores::default();
    for record in &stimulus.given.records {
        let bucket = keyvalue.open_bucket(record.store.clone()).await?;
        let bytes = serde_json::to_vec(&record.value)?;
        bucket
            .set(record.key.clone(), bytes, Lifetime::Replace(None), None)
            .await?
            .map_err(|_| anyhow!("seeding `{}` in `{}` was refused", record.key, record.store))?;
    }
    let sink = Sink::default();
    let backends = Backends::defaults()
        .await
        .keyvalue(keyvalue.clone())
        .messaging(sink.clone())
        .websocket(sink.clone());

    // the guest, routed every path and the example's topic alone
    let compiled = precompiled(&guest).context("loading the guest")?;
    eprintln!("replay: guest loaded after {:?}", started.elapsed());
    let mut entry = GuestEntry::new("guest", compiled)
        .grants(Grants::none().interfaces(INTERFACES))
        .route_http("/");
    if let When::Message(message) = &stimulus.when {
        entry = entry.route_messaging(message.topic.clone());
    }
    let stderr = MemoryOutputPipe::new(CAPTURE_BYTES);
    let mut deployment = DeploymentBuilder::new()
        .manifest(Manifest::default().guest(entry))
        .mode(Mode::Command)
        .level(LevelFilter::WARN)
        .stdio(Stdio::new(MemoryOutputPipe::new(CAPTURE_BYTES), stderr.clone()))
        .build()
        .await
        .context("building the deployment")?;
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
    let runtime = deployment.assemble(backends).await.context("booting the guest")?;
    eprintln!("replay: booted after {:?}", started.elapsed());

    // the one stimulus
    let mut observed = Map::new();
    let outcome = tokio::time::timeout(STIMULUS, async {
        match &stimulus.when {
            When::Request(request) => {
                let response = send(&runtime, http_request(request)?)
                    .await
                    .context("the request trapped or failed")?;
                observed.insert("response".to_owned(), observed_response(&response)?);
            }
            When::Message(message) => {
                let payload = serde_json::to_vec(&message.payload)?;
                deliver(&runtime, &message.topic, payload)
                    .await
                    .map_err(|error| anyhow!("the delivery was not handled: {error}"))?;
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await;
    eprintln!("replay: stimulus settled after {:?}", started.elapsed());
    let settled = match outcome {
        Ok(result) => result,
        Err(_) => Err(anyhow!("no outcome within {STIMULUS:?}")),
    };
    if let Err(error) = settled {
        runtime.shutdown();
        let logged = String::from_utf8_lossy(&stderr.contents()).trim().to_owned();
        let tail: String = logged.chars().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect();
        bail!("{error:#}{}", if tail.is_empty() { String::new() } else { format!("; the guest logged: {tail}") });
    }

    // what followed: the records named, and every message sent
    let mut records = Vec::new();
    for key in &stimulus.read {
        let bucket = keyvalue.open_bucket(key.store.clone()).await?;
        if let Some(entry) = bucket.get(key.key.clone()).await? {
            let what = format!("the record `{}` in `{}`", key.key, key.store);
            records.push(json!({
                "store": key.store,
                "key": key.key,
                "value": value_of(&entry.value, &what)?,
            }));
        }
    }
    if !records.is_empty() {
        observed.insert("records".to_owned(), Value::Array(records));
    }
    if stimulus.messages {
        let mut sent = Vec::new();
        for message in sink.sent() {
            let what = format!("a message sent to `{}`", message.topic);
            sent.push(json!({ "topic": message.topic, "payload": value_of(&message.payload, &what)? }));
        }
        observed.insert("messages".to_owned(), Value::Array(sent));
    }
    runtime.shutdown();
    Ok(Value::Object(observed))
}

fn http_request(request: &Request) -> Result<http::Request<Bytes>> {
    let mut builder = http::Request::builder()
        .method(request.method.as_str())
        .uri(format!("http://localhost{}", request.path));
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    let typed = request.headers.keys().any(|name| name.eq_ignore_ascii_case("content-type"));
    let body = match &request.body {
        Some(body) => {
            if !typed {
                builder = builder.header("content-type", "application/json");
            }
            Bytes::from(serde_json::to_vec(body)?)
        }
        None => Bytes::new(),
    };
    builder.body(body).context("building the request")
}

fn observed_response(response: &http::Response<Bytes>) -> Result<Value> {
    let mut headers = Map::new();
    for name in response.headers().keys() {
        let mut values = Vec::new();
        for value in response.headers().get_all(name) {
            let text = value
                .to_str()
                .map_err(|_| anyhow!("the response header `{name}` is not visible ASCII"))?;
            values.push(text);
        }
        headers.insert(name.as_str().to_owned(), Value::String(values.join(", ")));
    }
    let mut observed = Map::new();
    observed.insert("status".to_owned(), json!(response.status().as_u16()));
    observed.insert("headers".to_owned(), Value::Object(headers));
    if !response.body().is_empty() {
        observed.insert("body".to_owned(), value_of(response.body(), "the response body")?);
    }
    Ok(Value::Object(observed))
}

// The JSON value `bytes` hold exactly. Bytes that are no JSON are no
// observation, never their text, since an example's values compare as JSON.
fn value_of(bytes: &[u8], what: &str) -> Result<Value> {
    serde_json::from_slice(bytes).map_err(|error| {
        let text = String::from_utf8_lossy(bytes);
        let excerpt: String = text.chars().take(200).collect();
        anyhow!("{what} is no JSON ({error}): {excerpt}")
    })
}
