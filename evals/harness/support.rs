//! Shared host runtime and formatting helpers for the eval's reference oracle harnesses.

use std::path::Path;

use bytes::Bytes;
use http::{Method, Response};
use omnia::wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use omnia::{
    Backends as RuntimeBackends, DeploymentBuilder, GuestEntry, LevelFilter, Manifest, Mode,
    Provides, Runtime, SourceSpec, Stdio,
};
use omnia_test::host::precompiled;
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

pub const BASE_URL: &str = "http://api.test";

const CAPTURE_BYTES: usize = 4 << 20;
const QUOTED_CHARS: usize = 240;
const ORACLE_JSON: &str = include_str!("oracle.json");

pub struct Booted<B: RuntimeBackends> {
    pub runtime: Runtime<B>,
    stderr: MemoryOutputPipe,
}

impl<B: RuntimeBackends> Booted<B> {
    pub fn stderr(&self) -> Bytes {
        self.stderr.contents()
    }

    pub fn shutdown(self) {
        self.runtime.shutdown();
    }
}

pub fn guest() -> SourceSpec {
    let wasm = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(option_env!("CARGO_TARGET_DIR").unwrap_or("target"))
        .join("wasm32-wasip3/debug/__CRATE__.wasm");
    precompiled(&wasm).expect("guest component precompiles")
}

pub fn oracle_json() -> Value {
    serde_json::from_str(ORACLE_JSON).expect("oracle.json parses")
}

pub fn config_entries(oracle: &Value) -> Vec<(String, String)> {
    oracle["config"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), value.as_str().unwrap_or("").to_owned()))
        .collect()
}

pub fn http_method(entry: &Value) -> Method {
    let method = entry["method"].as_str().unwrap_or("GET");
    Method::from_bytes(method.as_bytes()).unwrap_or(Method::GET)
}

pub fn json_response(status: u16, body: impl Into<Bytes>) -> Response<Bytes> {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(body.into())
        .expect("json response builds")
}

pub fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

pub fn print_outcome(name: &str, expected: &str, reasons: &[String]) {
    if reasons.is_empty() {
        println!("oracle {name} | {expected} | pass");
    } else {
        println!("oracle {name} | {expected} | fail: {}", reasons.join("; "));
    }
}

pub fn last_logged(stderr: &[u8]) -> Option<String> {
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

// Replaces `|` and `;` separators so `Oracle::parse` keeps the reason intact.
pub fn quoted(line: &str) -> String {
    shortened(&flat(line), QUOTED_CHARS)
}

pub fn flat(text: &str) -> String {
    text.replace('\n', " ").replace(" | ", " / ").replace("; ", ", ")
}

pub fn shortened(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let mut short: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        short.push('…');
    }
    short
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

pub async fn boot<B>(guest: &SourceSpec, backends: B) -> Booted<B>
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
    Booted { runtime, stderr }
}
