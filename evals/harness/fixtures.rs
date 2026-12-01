//! The eval's reference oracle: every recorded fixture of the reference
//! guest driven through this guest's compiled component. Written by the
//! eval into the exported tree and removed with it.

#![expect(clippy::print_stdout, reason = "prints oracle lines read by the eval runner")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use bytes::Bytes;
use http::{Method, Response};
use jiff::{SignedDuration, Timestamp};
use omnia::wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use omnia::{
    Backends as RuntimeBackends, DeploymentBuilder, GuestEntry, LevelFilter, Manifest, Mode,
    Provides, Runtime, SourceSpec, Stdio,
};
use omnia_test::host::{Backends, FixedIdentity, HandleError, MatchedHttp, Sink, deliver, precompiled};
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
use serde_json::Value;

const BASE_URL: &str = "http://api.test";
const CAPTURE_BYTES: usize = 4 << 20;
const LOGGED_CHARS: usize = 240;
const ORACLE_JSON: &str = include_str!("../oracle/oracle.json");

// Strips ANSI CSI escape sequences and extracts the last guest `WARN` or
// `ERROR` line written to WASI stderr.
fn last_logged(stderr: &[u8]) -> Option<String> {
    let text = strip_ansi(&String::from_utf8_lossy(stderr));
    let line = text.lines().map(str::trim).rfind(|line| !line.is_empty())?;
    let trimmed = line
        .find(" WARN ")
        .or_else(|| line.find(" ERROR "))
        .map_or(line, |at| line[at + 1..].trim_start());
    Some(trimmed.to_owned())
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            let _ = chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

// A logged line as a reason reads it: one line, within the quote length,
// with the separators the oracle's lines are split on spelled otherwise.
fn quoted(line: &str) -> String {
    let mut flat: String = line
        .replace('\n', " ")
        .replace(" | ", " / ")
        .replace("; ", ", ")
        .chars()
        .take(LOGGED_CHARS)
        .collect();
    if line.chars().count() > LOGGED_CHARS {
        flat.push('…');
    }
    flat
}

fn link_hosts<B>(deployment: &mut omnia::Deployment<B>) -> anyhow::Result<()>
where
    B: RuntimeBackends
        + Provides<WasiBlobStore>
        + Provides<WasiConfig>
        + Provides<WasiDocStore>
        + Provides<WasiHttp>
        + Provides<WasiIdentity>
        + Provides<WasiKeyValue>
        + Provides<WasiMessaging>
        + Provides<WasiOtel>
        + Provides<WasiSql>
        + Provides<WasiVault>
        + Provides<WasiWebSocket>,
{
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
}

async fn boot<B>(guest: &SourceSpec, backends: B) -> (Runtime<B>, MemoryOutputPipe)
where
    B: RuntimeBackends
        + Provides<WasiBlobStore>
        + Provides<WasiConfig>
        + Provides<WasiDocStore>
        + Provides<WasiHttp>
        + Provides<WasiIdentity>
        + Provides<WasiKeyValue>
        + Provides<WasiMessaging>
        + Provides<WasiOtel>
        + Provides<WasiSql>
        + Provides<WasiVault>
        + Provides<WasiWebSocket>,
{
    let stdout = MemoryOutputPipe::new(CAPTURE_BYTES);
    let stderr = MemoryOutputPipe::new(CAPTURE_BYTES);
    let manifest = Manifest::default().guest(GuestEntry::new("guest", guest.clone()));
    let mut deployment = DeploymentBuilder::new()
        .manifest(manifest)
        .mode(Mode::Command)
        .level(LevelFilter::WARN)
        .stdio(Stdio::new(stdout, stderr.clone()))
        .build::<B>()
        .await
        .expect("deployment builds");
    link_hosts(&mut deployment).expect("hosts link");
    let runtime = deployment.assemble(backends).await.expect("runtime boots");
    (runtime, stderr)
}

fn is_unhandled(error: &HandleError) -> bool {
    match error {
        HandleError::Unavailable(_) => true,
        HandleError::Released { reason, .. } => {
            reason.contains("unhandled-topic") || reason.contains("no route for topic")
        }
        _ => false,
    }
}

#[tokio::test]
async fn reference_fixtures() {
    run().await;
}

async fn run() {
    let wasm = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(option_env!("CARGO_TARGET_DIR").unwrap_or("target"))
        .join("wasm32-wasip3/debug/__CRATE__.wasm");
    let guest = precompiled(&wasm).expect("guest component precompiles");
    let settings: Value = serde_json::from_str(ORACLE_JSON).expect("oracle.json parses");
    let config: Vec<(String, String)> = settings["config"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), value.as_str().unwrap_or("").to_owned()))
        .collect();
    let candidates: Vec<String> = settings["inbound"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();

    // the inbound topic: the first candidate the guest component consumes
    let probe_backends = Backends::defaults()
        .await
        .config(config.iter().cloned())
        .identity(FixedIdentity::new("test-token"));
    let (probe_runtime, _) = boot(&guest, probe_backends).await;
    let mut inbound = None;
    for topic in &candidates {
        let outcome = deliver(&probe_runtime, topic, Vec::new()).await;
        if !matches!(&outcome, Err(error) if is_unhandled(error)) {
            inbound = Some(topic.clone());
            break;
        }
    }
    probe_runtime.shutdown();
    let Some(inbound) = inbound else {
        println!("oracle-none no inbound topic consumed among: {}", candidates.join(", "));
        return;
    };
    println!("oracle-inbound {inbound}");

    // every fixture, in path order, over the recordings they share
    let fixtures: Vec<(String, Value)> = settings["fixtures"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            (
                entry["name"].as_str().unwrap_or("?").to_owned(),
                entry["fixture"].clone(),
            )
        })
        .collect();
    let shared = shared_recording(&fixtures);
    let mut outbound = BTreeSet::new();
    let mut answered_shared = BTreeSet::new();
    for (name, fixture) in &fixtures {
        let driven = drive(&guest, &inbound, &config, fixture, &shared).await;
        outbound.extend(driven.topics);
        answered_shared.extend(driven.shared);
        if driven.reasons.is_empty() {
            println!("oracle {name} | {} | pass", driven.expected);
        } else {
            println!("oracle {name} | {} | fail: {}", driven.expected, driven.reasons.join("; "));
        }
    }
    let outbound: Vec<String> = outbound.into_iter().collect();
    println!("oracle-outbound {}", outbound.join(", "));
    let answered_shared: Vec<String> = answered_shared.into_iter().collect();
    println!("oracle-shared {}", answered_shared.join(", "));
}

// The GET exchanges two or more fixtures record, by path and query, each
// under the first recording: the tables a guest reads cache-aside, which a
// fixture recorded over a warm cache never saw fetched.
fn shared_recording(fixtures: &[(String, Value)]) -> Vec<Value> {
    let mut seen: BTreeMap<String, (usize, Value)> = BTreeMap::new();
    for (_, fixture) in fixtures {
        let mut recorded = BTreeSet::new();
        for request in fixture["http_requests"].as_array().into_iter().flatten() {
            if request["method"].as_str().is_some_and(|method| method != "GET") {
                continue;
            }
            let key = request_key(request);
            if !recorded.insert(key.clone()) {
                continue;
            }
            let entry = seen.entry(key).or_insert_with(|| (0, request.clone()));
            entry.0 += 1;
        }
    }
    seen.into_values().filter(|(fixtures, _)| *fixtures >= 2).map(|(_, request)| request).collect()
}

fn request_key(request: &Value) -> String {
    let path = request["path"].as_str().unwrap_or("/");
    let query = request["request"].as_str().map_or_default(|query| format!("?{query}"));
    format!("{path}{query}")
}

// Every URL `matched_http_into` answers the requests at: each with its
// query, and bare where it carries one.
fn urls_of(requests: &[&Value]) -> BTreeSet<String> {
    let mut urls = BTreeSet::new();
    for request in requests {
        let path = request["path"].as_str().unwrap_or("/");
        urls.insert(format!("{BASE_URL}{}", request_key(request)));
        urls.insert(format!("{BASE_URL}{path}"));
    }
    urls
}

// What one fixture driven through the guest showed.
struct Driven {
    expected: String,
    reasons: Vec<String>,
    topics: Vec<String>,
    shared: Vec<String>,
}

// One fixture through the guest: what it recorded, every difference in
// the guest's answer, the topics the guest published to, and the shared
// reads the fixture's own recording lacked that answered the guest.
async fn drive(
    guest: &SourceSpec,
    inbound: &str,
    config: &[(String, String)],
    fixture: &Value,
    shared: &[Value],
) -> Driven {
    let expected = Expected::of(fixture);
    let mut xml = fixture["input"].as_str().unwrap_or("").to_owned();
    if let Some(delay) = fixture["params"]["delay"].as_i64() {
        xml = shifted(&xml, delay);
    }
    let own: Vec<&Value> = fixture["http_requests"].as_array().into_iter().flatten().collect();
    let own_keys: BTreeSet<String> = own.iter().map(|request| request_key(request)).collect();
    let fallback: Vec<&Value> =
        shared.iter().filter(|request| !own_keys.contains(&request_key(request))).collect();
    let mut http = matched_http(&fixture["http_requests"]);
    for request in &fallback {
        http = matched_http_into(http, request);
    }
    let sink = Sink::default();
    let backends = Backends::defaults()
        .await
        .config(config.iter().cloned())
        .http(http.clone())
        .identity(FixedIdentity::new("test-token"))
        .messaging(sink.clone())
        .websocket(sink.clone());
    let (runtime, stderr) = boot(guest, backends).await;
    let result = deliver(&runtime, inbound, xml.into_bytes()).await;
    runtime.shutdown();

    let sent = sink.sent();
    let topics: BTreeSet<String> = sent.iter().map(|message| message.topic.clone()).collect();
    let own_urls = urls_of(&own);
    let answered: BTreeSet<String> = http
        .requests()
        .iter()
        .map(|request| request.uri.to_string())
        .filter(|url| urls_of(&fallback).contains(url) && !own_urls.contains(url))
        .map(|url| url.trim_start_matches(BASE_URL).to_owned())
        .collect();

    let mut reasons = BTreeSet::new();
    if let Err(HandleError::Trapped(trap)) = &result {
        reasons.insert(format!("trapped: {}", trap.replace('\n', " ")));
    }
    match &expected {
        Expected::Refusal => {
            if result.is_ok() && !sent.is_empty() {
                reasons.insert(format!("published {} events where a refusal was recorded", sent.len()));
            }
        }
        Expected::Events(events) => {
            if let Err(error) = &result
                && !matches!(error, HandleError::Trapped(_))
            {
                reasons.insert(format!("refused: {}", error.to_string().replace('\n', " ")));
            }
            compare_published_events(events, &sent, &mut reasons);
        }
    }
    // what the guest said as it failed, since a handler that logs and
    // answers `Ok(())` is otherwise silent
    if !reasons.is_empty()
        && let Some(last) = last_logged(&stderr.contents())
    {
        reasons.insert(format!("logged: {}", quoted(&last)));
    }
    Driven {
        expected: expected.label(),
        reasons: reasons.into_iter().collect(),
        topics: topics.into_iter().collect(),
        shared: answered.into_iter().collect(),
    }
}

fn compare_published_events(
    events: &[Value],
    sent: &[omnia_wasi_messaging::Message],
    reasons: &mut BTreeSet<String>,
) {
    let mut got: Vec<Value> = sent
        .iter()
        .filter_map(|message| serde_json::from_slice(&message.payload).ok())
        .collect();
    if got.len() != sent.len() {
        reasons.insert(format!(
            "{} of {} payloads are not JSON",
            sent.len() - got.len(),
            sent.len()
        ));
    }
    // the events compared in sorted order, the distinct ones where
    // the counts differ, so a guest publishing each once is still
    // told what its events hold
    let mut recorded = events.to_vec();
    recorded.sort_by_key(event_key);
    got.sort_by_key(event_key);
    if got.len() != recorded.len() {
        reasons.insert(format!("published {} events, {} recorded", got.len(), recorded.len()));
        recorded.dedup_by_key(|event| event_key(event));
        got.dedup_by_key(|event| event_key(event));
    }
    if got.len() == recorded.len() {
        for (want, have) in recorded.iter().zip(&got) {
            compare_event(want, have, reasons);
        }
    } else {
        reasons.insert(format!(
            "{} distinct events published, {} recorded",
            got.len(),
            recorded.len()
        ));
    }
    for message in sent {
        let event: Option<Value> = serde_json::from_slice(&message.payload).ok();
        let id = event.as_ref().and_then(|event| text_at(event, &["remoteData", "externalId"]));
        let key = message.metadata.as_ref().and_then(|meta| meta.get("key"));
        match (key, id) {
            (None, Some(id)) => {
                reasons.insert(format!("no `key` header on the message for `{id}`"));
            }
            (Some(key), Some(id)) if *key != id => {
                reasons.insert(format!("`key` header `{key}` on the message for `{id}`"));
            }
            _ => {}
        }
    }
}

enum Expected {
    Refusal,
    Events(Vec<Value>),
}

impl Expected {
    fn of(fixture: &Value) -> Self {
        let output = &fixture["output"];
        if output.get("failure").is_some() {
            return Self::Refusal;
        }
        Self::Events(output["success"].as_array().cloned().unwrap_or_default())
    }

    fn label(&self) -> String {
        match self {
            Self::Refusal => "a refusal".to_owned(),
            Self::Events(events) => format!("{} events", events.len()),
        }
    }
}

// A field of an event under its camelCase path, or the snake_case
// spelling of each segment.
fn at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = value;
    for segment in path {
        let snake = snake_case(segment);
        current = current.get(segment).or_else(|| current.get(&snake))?;
    }
    Some(current)
}

fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() {
            out.push('_');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn text_at(value: &Value, path: &[&str]) -> Option<String> {
    at(value, path).map(|field| match field {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    })
}

fn number_at(value: &Value, path: &[&str]) -> Option<f64> {
    at(value, path).and_then(|field| match field {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    })
}

fn event_key(event: &Value) -> (String, String, String) {
    let coordinate = |path: &[&str]| number_at(event, path).map_or_default(|n| format!("{n:.6}"));
    (
        text_at(event, &["remoteData", "externalId"]).unwrap_or_default(),
        coordinate(&["locationData", "latitude"]),
        coordinate(&["locationData", "longitude"]),
    )
}

fn compare_event(want: &Value, have: &Value, reasons: &mut BTreeSet<String>) {
    let id = text_at(want, &["remoteData", "externalId"]).unwrap_or_default();
    for path in [&["eventType"][..], &["remoteData", "externalId"][..]] {
        let wanted = text_at(want, path).unwrap_or_default();
        let got = text_at(have, path);
        if got.as_deref() != Some(wanted.as_str()) {
            reasons.insert(format!(
                "`{}` is {} for `{id}`, `{wanted}` recorded",
                path.join("."),
                got.map_or_else(|| "absent".to_owned(), |got| format!("`{got}`"))
            ));
        }
    }
    for field in ["latitude", "longitude", "speed", "gpsAccuracy"] {
        let path = ["locationData", field];
        let wanted = number_at(want, &path);
        let got = number_at(have, &path);
        let agrees = match (wanted, got) {
            (Some(wanted), Some(got)) => (wanted - got).abs() < 1e-6,
            (None, None) => true,
            _ => false,
        };
        if !agrees {
            reasons.insert(format!(
                "`locationData.{field}` is {} for `{id}`, {} recorded",
                got.map_or_else(|| "absent".to_owned(), |got| got.to_string()),
                wanted.map_or_else(|| "absent".to_owned(), |wanted| wanted.to_string())
            ));
        }
    }
}

// The fixture's recorded requests answered at their exact URL, at the bare
// path, and, for a trip allocation answered as labels, at the URL and in
// the shape the TypeScript source reads.
fn matched_http(requests: &Value) -> MatchedHttp {
    let mut http = MatchedHttp::default();
    for request in requests.as_array().into_iter().flatten() {
        http = matched_http_into(http, request);
    }
    http
}

fn matched_http_into(http: MatchedHttp, request: &Value) -> MatchedHttp {
    let mut http = http;
    let method = request["method"].as_str().unwrap_or("GET");
    let method = Method::from_bytes(method.as_bytes()).unwrap_or(Method::GET);
    let path = request["path"].as_str().unwrap_or("/");
    let query = request["request"].as_str().map_or_default(|query| format!("?{query}"));
    let status = u16::try_from(request["response"]["status"].as_u64().unwrap_or(200)).unwrap_or(200);
    let body = &request["response"]["body"];
    let answer = |body: &Value| {
        Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(Bytes::from(body.to_string()))
            .expect("fixture response")
    };
    http = http.on(method.clone(), format!("{BASE_URL}{path}{query}"), answer(body));
    if !query.is_empty() {
        http = http.on(method.clone(), format!("{BASE_URL}{path}"), answer(body));
    }
    if path == "/allocations/trips"
        && let Some(labels) = body.as_array()
        && labels.iter().all(Value::is_string)
    {
        let all: Vec<Value> = labels
            .iter()
            .map(|label| serde_json::json!({ "vehicleLabel": label }))
            .collect();
        let shaped = serde_json::json!({ "all": all });
        http = http.on(
            method,
            format!("{BASE_URL}{path}{query}&closestTrip=true&include_filtered_routes=true"),
            answer(&shaped),
        );
    }
    http
}

// The message's creation date and its first change's actual time
// re-anchored to `delay` seconds before now in the source's timezone, as
// the reference's fixture loader re-anchors them.
fn shifted(xml: &str, delay: i64) -> String {
    let zone = jiff::tz::TimeZone::get("Pacific/Auckland").expect("Pacific/Auckland");
    let event = (Timestamp::now() - SignedDuration::from_secs(delay)).to_zoned_datetime(zone);
    let date = event.strftime("%d/%m/%Y").to_string();
    let seconds = (i32::from(event.hour()) * 3_600
        + i32::from(event.minute()) * 60
        + i32::from(event.second()))
    .to_string();
    let mut xml = with_text(xml, "fechaCreacion", &date);
    if let Some((start, end)) = inner_span(&xml, "pasoTren") {
        let change = xml[start..end].to_owned();
        let departed = text_of(&change, "haSalido") == Some("true");
        let arrived = text_of(&change, "haEntrado") == Some("true");
        let edited = if departed {
            with_text(&change, "horaSalidaReal", &seconds)
        } else if arrived {
            with_text(&change, "horaEntradaReal", &seconds)
        } else {
            change
        };
        xml.replace_range(start..end, &edited);
    }
    xml
}

fn inner_span(xml: &str, element: &str) -> Option<(usize, usize)> {
    let open = format!("<{element}>");
    let close = format!("</{element}>");
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&close)?;
    Some((start, end))
}

fn text_of<'a>(xml: &'a str, element: &str) -> Option<&'a str> {
    inner_span(xml, element).map(|(start, end)| &xml[start..end])
}

fn with_text(xml: &str, element: &str, text: &str) -> String {
    match inner_span(xml, element) {
        Some((start, end)) => format!("{}{text}{}", &xml[..start], &xml[end..]),
        None => xml.to_owned(),
    }
}
