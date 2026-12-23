//! Reference oracle harness driving recorded messaging fixtures through the compiled guest component.

#![expect(clippy::print_stdout, reason = "prints oracle lines read by the eval runner")]

#[path = "../oracle/guest.rs"]
#[expect(dead_code, reason = "the scenario harness alone boots under `scenarios`")]
mod guest;
#[path = "../oracle/support.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use jiff::{SignedDuration, Timestamp};
use omnia::SourceSpec;
use omnia_test::host::{Backends, FixedIdentity, HandleError, MatchedHttp, Sink, deliver};
use omnia_wasi_messaging::Message;
use serde_json::Value;

use self::support::{
    BASE_URL, boot, config_entries, guest, http_method, json_response, last_logged, oracle_json,
    print_outcome, quoted, value_text,
};

struct Fixture {
    name: String,
    data: Value,
}

impl Fixture {
    fn from_json(entry: &Value) -> Self {
        Self {
            name: entry["name"].as_str().unwrap_or("?").to_owned(),
            data: entry["fixture"].clone(),
        }
    }
}

struct SeenRequest {
    count: usize,
    request: Value,
}

struct Driven {
    expected: String,
    reasons: Vec<String>,
    topics: BTreeSet<String>,
    shared: BTreeSet<String>,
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

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct EventKey {
    external_id: String,
    latitude: String,
    longitude: String,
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
    let guest = guest();
    let settings = oracle_json();
    let config = config_entries(&settings);
    let candidates: Vec<String> = settings["inbound"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();

    // probe for the first inbound topic the guest component consumes
    let probe_backends = Backends::defaults()
        .await
        .http(MatchedHttp::default())
        .config(config.iter().cloned())
        .identity(FixedIdentity::new("test-token"));
    let probe = boot(guest::fixtures(guest.clone()), probe_backends).await;
    let mut inbound = None;
    for topic in &candidates {
        let outcome = deliver(&probe.runtime, topic, Vec::new()).await;
        if !matches!(&outcome, Err(error) if is_unhandled(error)) {
            inbound = Some(topic.clone());
            break;
        }
    }
    probe.shutdown();
    let Some(inbound) = inbound else {
        println!("oracle-none no inbound topic consumed among: {}", candidates.join(", "));
        return;
    };
    println!("oracle-inbound {inbound}");

    // drive every fixture in path order over the recordings they share
    let fixtures: Vec<Fixture> =
        settings["fixtures"].as_array().into_iter().flatten().map(Fixture::from_json).collect();
    let shared = shared_recording(&fixtures);
    let mut outbound = BTreeSet::new();
    let mut answered_shared = BTreeSet::new();
    for fixture in &fixtures {
        let driven = drive(&guest, &inbound, &config, &fixture.data, &shared).await;
        outbound.extend(driven.topics);
        answered_shared.extend(driven.shared);
        print_outcome(&fixture.name, &driven.expected, &driven.reasons);
    }
    println!("oracle-outbound {}", joined(outbound));
    println!("oracle-shared {}", joined(answered_shared));
}

fn joined(items: BTreeSet<String>) -> String {
    items.into_iter().collect::<Vec<_>>().join(", ")
}

// GET exchanges recorded by two or more fixtures supply cache-aside table reads
// that a fixture recorded over a warm cache never fetched itself.
fn shared_recording(fixtures: &[Fixture]) -> Vec<Value> {
    let mut seen: BTreeMap<String, SeenRequest> = BTreeMap::new();
    for fixture in fixtures {
        let mut recorded = BTreeSet::new();
        for request in fixture.data["http_requests"].as_array().into_iter().flatten() {
            if request["method"].as_str().is_some_and(|method| method != "GET") {
                continue;
            }
            let key = request_key(request);
            if !recorded.insert(key.clone()) {
                continue;
            }
            let entry = seen.entry(key).or_insert_with(|| SeenRequest {
                count: 0,
                request: request.clone(),
            });
            entry.count += 1;
        }
    }
    seen.into_values().filter(|seen| seen.count >= 2).map(|seen| seen.request).collect()
}

fn request_key(request: &Value) -> String {
    let path = request["path"].as_str().unwrap_or("/");
    let query = request["request"].as_str().map_or_default(|query| format!("?{query}"));
    format!("{path}{query}")
}

// Both the queried URL and the bare path `seed_exchange` registers.
fn urls_of(requests: &[&Value]) -> BTreeSet<String> {
    let mut urls = BTreeSet::new();
    for request in requests {
        let path = request["path"].as_str().unwrap_or("/");
        urls.insert(format!("{BASE_URL}{}", request_key(request)));
        urls.insert(format!("{BASE_URL}{path}"));
    }
    urls
}

async fn drive(
    guest: &SourceSpec, inbound: &str, config: &[(String, String)], fixture: &Value,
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
    let http = matched_http(own.iter().copied().chain(fallback.iter().copied()));
    let sink = Sink::default();
    let backends = Backends::defaults()
        .await
        .config(config.iter().cloned())
        .http(http.clone())
        .identity(FixedIdentity::new("test-token"))
        .messaging(sink.clone())
        .websocket(sink.clone());
    let booted = boot(guest::fixtures(guest.clone()), backends).await;
    let result = deliver(&booted.runtime, inbound, xml.into_bytes()).await;
    let stderr = booted.stderr();
    booted.shutdown();

    let sent = sink.sent();
    let topics: BTreeSet<String> = sent.iter().map(|message| message.topic.clone()).collect();
    let own_urls = urls_of(&own);
    let fallback_urls = urls_of(&fallback);
    let answered: BTreeSet<String> = http
        .requests()
        .iter()
        .map(|request| request.uri.to_string())
        .filter(|url| fallback_urls.contains(url) && !own_urls.contains(url))
        .map(|url| url.strip_prefix(BASE_URL).unwrap_or(&url).to_owned())
        .collect();

    let mut reasons = BTreeSet::new();
    if let Err(HandleError::Trapped(trap)) = &result {
        reasons.insert(format!("trapped: {}", trap.replace('\n', " ")));
    }
    match &expected {
        Expected::Refusal => {
            if result.is_ok() && !sent.is_empty() {
                reasons.insert(format!(
                    "published {} events where a refusal was recorded",
                    sent.len()
                ));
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

    // guest diagnostics on failure, since a handler that logs and answers `Ok(())` is silent
    if !reasons.is_empty()
        && let Some(last) = last_logged(&stderr)
    {
        reasons.insert(format!("logged: {}", quoted(&last)));
    }
    Driven {
        expected: expected.label(),
        reasons: reasons.into_iter().collect(),
        topics,
        shared: answered,
    }
}

fn compare_published_events(events: &[Value], sent: &[Message], reasons: &mut BTreeSet<String>) {
    let parsed: Vec<Option<Value>> =
        sent.iter().map(|message| serde_json::from_slice(&message.payload).ok()).collect();
    let mut got: Vec<Value> = parsed.iter().flatten().cloned().collect();
    if got.len() != sent.len() {
        reasons.insert(format!(
            "{} of {} payloads are not JSON",
            sent.len() - got.len(),
            sent.len()
        ));
    }

    // compare sorted events, deduplicating when counts differ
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
    check_key_headers(sent, &parsed, reasons);
}

fn check_key_headers(sent: &[Message], parsed: &[Option<Value>], reasons: &mut BTreeSet<String>) {
    for (message, event) in sent.iter().zip(parsed) {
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

// Accepts either camelCase or snake_case at each path segment.
fn at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = value;
    for segment in path {
        let snake = snake_case(segment);
        current = current.get(segment).or_else(|| current.get(&snake))?;
    }
    Some(current)
}

fn snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_uppercase() {
            out.push('_');
            out.extend(ch.to_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn text_at(value: &Value, path: &[&str]) -> Option<String> {
    at(value, path).map(value_text)
}

fn number_at(value: &Value, path: &[&str]) -> Option<f64> {
    at(value, path).and_then(|field| match field {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    })
}

fn event_key(event: &Value) -> EventKey {
    let coordinate =
        |path: &[&str]| number_at(event, path).map_or_default(|value| format!("{value:.6}"));
    EventKey {
        external_id: text_at(event, &["remoteData", "externalId"]).unwrap_or_default(),
        latitude: coordinate(&["locationData", "latitude"]),
        longitude: coordinate(&["locationData", "longitude"]),
    }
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

fn matched_http<'a>(requests: impl IntoIterator<Item = &'a Value>) -> MatchedHttp {
    requests.into_iter().fold(MatchedHttp::default(), seed_exchange)
}

// Registers the exact URL, the bare path when queried, and the TypeScript
// `{ all: [{ vehicleLabel }] }` shape for `/allocations/trips` label arrays.
fn seed_exchange(mut http: MatchedHttp, request: &Value) -> MatchedHttp {
    let method = http_method(request);
    let path = request["path"].as_str().unwrap_or("/");
    let query = request["request"].as_str().map_or_default(|query| format!("?{query}"));
    let status =
        u16::try_from(request["response"]["status"].as_u64().unwrap_or(200)).unwrap_or(200);
    let body = &request["response"]["body"];
    let answer = |payload: &Value| json_response(status, payload.to_string());
    http = http.on(method.clone(), format!("{BASE_URL}{path}{query}"), answer(body));
    if !query.is_empty() {
        http = http.on(method.clone(), format!("{BASE_URL}{path}"), answer(body));
    }
    if path == "/allocations/trips"
        && let Some(labels) = body.as_array()
        && labels.iter().all(Value::is_string)
    {
        let all: Vec<Value> =
            labels.iter().map(|label| serde_json::json!({ "vehicleLabel": label })).collect();
        let shaped = serde_json::json!({ "all": all });
        http = http.on(
            method,
            format!("{BASE_URL}{path}{query}&closestTrip=true&include_filtered_routes=true"),
            answer(&shaped),
        );
    }
    http
}

// Re-anchors `fechaCreacion` and the first change's actual timestamp to `delay`
// seconds before now in `Pacific/Auckland`, matching the reference fixture loader.
fn shifted(xml: &str, delay: i64) -> String {
    let zone = jiff::tz::TimeZone::get("Pacific/Auckland").expect("Pacific/Auckland");
    let event = (Timestamp::now() - SignedDuration::from_secs(delay)).to_zoned_datetime(zone);
    let date = event.strftime("%d/%m/%Y").to_string();
    let seconds = (i32::from(event.hour()) * 3_600
        + i32::from(event.minute()) * 60
        + i32::from(event.second()))
    .to_string();
    let mut xml = with_text(xml, "fechaCreacion", &date);
    if let Some(span) = inner_span(&xml, "pasoTren") {
        let change = &xml[span.clone()];
        let edited = if text_of(change, "haSalido") == Some("true") {
            Some(with_text(change, "horaSalidaReal", &seconds))
        } else if text_of(change, "haEntrado") == Some("true") {
            Some(with_text(change, "horaEntradaReal", &seconds))
        } else {
            None
        };
        if let Some(edited) = edited {
            xml.replace_range(span, &edited);
        }
    }
    xml
}

fn inner_span(xml: &str, element: &str) -> Option<Range<usize>> {
    let open = format!("<{element}>");
    let close = format!("</{element}>");
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&close)?;
    Some(start..end)
}

fn text_of<'a>(xml: &'a str, element: &str) -> Option<&'a str> {
    inner_span(xml, element).map(|span| &xml[span])
}

fn with_text(xml: &str, element: &str, text: &str) -> String {
    inner_span(xml, element).map_or_else(
        || xml.to_owned(),
        |span| format!("{}{text}{}", &xml[..span.start], &xml[span.end..]),
    )
}
