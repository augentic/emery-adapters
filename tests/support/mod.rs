//! Shared runtime test harness for component and probe suites.

#![expect(dead_code, reason = "shared by suites that each use a subset")]

pub mod toolchain;

use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emery_sdk::target::Grant;
use emery_sdk::{Doc, Error, body};
use omnia::{ExitStatus, FutureResult, SourceSpec, Telemetry};
use omnia_sdk::{ErrorBody, ErrorKind};
use omnia_test::host::{Backends, Deployment, Run, Scratch, ScriptedModel, precompiled};
use omnia_test::{Seen, SeenWorker};
use omnia_wasi_model::{self, Answer, Limits, ModelClient, Request, ToolHost, WasiModel};
use omnia_wasi_otel::OtelClient;
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use tracing::Instrument as _;

// Generous on a loaded CI box; paid only when the host serialises what the
// guest issued together.
const HOLD: Duration = Duration::from_secs(5);

// A party filled late proves nothing about concurrent execution once the SDK
// retries a failed seam, so an expired hold fails every completion after it.
#[derive(Clone, Debug)]
pub struct Barrier {
    inner: ScriptedModel,
    gate: Arc<tokio::sync::Barrier>,
    parties: usize,
    expired: Arc<AtomicBool>,
}

impl Barrier {
    #[must_use]
    pub fn new(model: ScriptedModel, parties: usize) -> Self {
        Self {
            inner: model,
            gate: Arc::new(tokio::sync::Barrier::new(parties)),
            parties,
            expired: Arc::default(),
        }
    }

    fn serialised(&self) -> omnia_wasi_model::Error {
        omnia_wasi_model::Error::Unavailable(format!(
            "completion held {HOLD:?} without {} pending at once: the host serialises one \
             guest's completions",
            self.parties
        ))
    }
}

impl ModelClient for Barrier {
    fn complete(&self, request: Request, tool_host: Arc<dyn ToolHost>) -> FutureResult<Answer> {
        let this = self.clone();
        Box::pin(async move {
            if this.expired.load(Ordering::SeqCst) {
                return Err(this.serialised().into());
            }
            if tokio::time::timeout(HOLD, this.gate.wait()).await.is_err() {
                this.expired.store(true, Ordering::SeqCst);
                return Err(this.serialised().into());
            }
            this.inner.complete(request, tool_host).await
        })
    }

    fn limits(&self) -> Limits {
        // HACK: the inherent `limits(self, Limits)` builder shadows the trait method
        ModelClient::limits(&self.inner)
    }
}

pub trait Strict: ModelClient + Clone {
    fn script(&self) -> &ScriptedModel;
}

impl Strict for ScriptedModel {
    fn script(&self) -> &ScriptedModel {
        self
    }
}

impl Strict for Barrier {
    fn script(&self) -> &ScriptedModel {
        &self.inner
    }
}

#[derive(Clone, Debug, Default)]
pub struct Recording {
    traces: Arc<Mutex<Vec<ExportTraceServiceRequest>>>,
}

impl Recording {
    #[must_use]
    pub fn span_names(&self) -> Vec<String> {
        self.traces
            .lock()
            .expect("traces lock")
            .iter()
            .flat_map(|request| &request.resource_spans)
            .flat_map(|resource| &resource.scope_spans)
            .flat_map(|scope| &scope.spans)
            .map(|span| span.name.clone())
            .collect()
    }
}

impl OtelClient for Recording {
    fn export_traces(&self, request: ExportTraceServiceRequest) -> FutureResult<()> {
        self.traces.lock().expect("traces lock").push(request);
        Box::pin(async { Ok(()) })
    }

    fn export_metrics(&self, _request: ExportMetricsServiceRequest) -> FutureResult<()> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Copy)]
enum Driver {
    Source,
    Target,
}

impl Driver {
    // No level is named: command mode's `info` default is the shipped runtime's on a bare run.
    fn deployment(self, adapter: &str, project: &Scratch, args: &[&str]) -> Deployment {
        let (wasm, writable) = match self {
            Self::Source => (test_programs::SOURCE_EXTRACT, false),
            Self::Target => (test_programs::BUILDER_BUILD, true),
        };
        Deployment::new()
            .guest("caller", cached(wasm))
            .guest(test_programs::ADAPTER, cached(adapter))
            .command("caller")
            .mount(project.mount(writable))
            .args(args.iter().copied())
    }

    // The model and telemetry hosts every caller imports, and for a target's
    // caller the scripted toolchain its adapter runs commands through.
    fn link<B>(self) -> impl FnOnce(&mut omnia::Deployment<B>) -> omnia::anyhow::Result<()>
    where
        B: omnia::Backends
            + omnia::Provides<WasiModel>
            + omnia::Provides<omnia_wasi_otel::WasiOtel>,
    {
        move |deployment| {
            deployment.host::<WasiModel>()?;
            deployment.host::<omnia_wasi_otel::WasiOtel>()?;
            if matches!(self, Self::Target) {
                deployment.host::<toolchain::Scripted>()?;
            }
            Ok(())
        }
    }

    async fn drive<M: Strict>(
        self, adapter: &str, project: &Scratch, args: &[&str], model: M,
    ) -> M {
        let backends = Backends::defaults().await.model(model.clone());
        let status = self
            .deployment(adapter, project, args)
            .run(backends, self.link())
            .await
            .expect("the caller runs");
        assert_eq!(status, ExitStatus::SUCCESS, "the driver's checks failed against `{adapter}`");
        model.script().assert_exhausted();
        model
    }

    async fn captured<M: Strict>(
        self, adapter: &str, project: &Scratch, args: &[&str], model: M,
    ) -> Result<String, Error> {
        let backends = Backends::defaults().await.model(model);
        let run = self
            .deployment(adapter, project, args)
            .captured()
            .run(backends, self.link())
            .await
            .expect("the caller runs");
        decode(run)
    }
}

#[derive(Clone, Copy)]
pub struct Adapter {
    pub name: &'static str,
    pub component: &'static str,
    pub docs: &'static [Doc],
}

impl Adapter {
    #[must_use]
    pub const fn new(name: &'static str, component: &'static str, docs: &'static [Doc]) -> Self {
        Self {
            name,
            component,
            docs,
        }
    }

    pub fn leads(&self, request: &Seen, prompt: &str) {
        leads(request, self.docs, prompt);
    }
}

pub fn leads(request: &Seen, docs: &[Doc], prompt: &str) {
    let body =
        body(docs, prompt).unwrap_or_else(|| panic!("`{prompt}` is in the adapter's `PROSE`"));
    let system = request.system.as_deref().expect("a system prompt");
    assert!(system.starts_with(body), "the compiled-in `{prompt}` leads the system");
}

#[must_use]
pub fn granted(grants: &[Grant]) -> Option<SeenWorker> {
    let findings = Grant::findings(grants);
    assert!(findings.is_empty(), "worker grant findings:\n{}", findings.join("\n"));
    Grant::union(grants).map(|grant| SeenWorker {
        egress: grant.egress,
        read: grant.read,
        env: grant.env,
    })
}

#[derive(Clone, Debug)]
pub struct File {
    pub path: String,
    pub content: String,
}

impl File {
    #[must_use]
    pub fn new(path: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            content: content.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Edit {
    pub path: String,
    pub find: String,
    pub replace: String,
}

impl Edit {
    #[must_use]
    pub fn new(
        path: impl Into<String>, find: impl Into<String>, replace: impl Into<String>,
    ) -> Self {
        Self {
            path: path.into(),
            find: find.into(),
            replace: replace.into(),
        }
    }
}

#[must_use]
pub fn write_files(files: impl IntoIterator<Item = impl Borrow<File>>) -> (String, String) {
    let files: Vec<_> = files
        .into_iter()
        .map(|file| {
            let file = file.borrow();
            serde_json::json!({ "path": file.path, "content": file.content })
        })
        .collect();
    ("write_files".to_owned(), serde_json::json!({ "files": files }).to_string())
}

#[must_use]
pub fn edit_files(edits: impl IntoIterator<Item = impl Borrow<Edit>>) -> (String, String) {
    let edits: Vec<_> = edits
        .into_iter()
        .map(|edit| {
            let edit = edit.borrow();
            serde_json::json!({ "path": edit.path, "find": edit.find, "replace": edit.replace })
        })
        .collect();
    ("edit_files".to_owned(), serde_json::json!({ "edits": edits }).to_string())
}

#[must_use]
pub fn delete_files(paths: impl IntoIterator<Item = impl AsRef<str>>) -> (String, String) {
    let paths: Vec<_> = paths.into_iter().map(|path| path.as_ref().to_owned()).collect();
    ("write_files".to_owned(), serde_json::json!({ "delete": paths }).to_string())
}

#[must_use]
pub fn text(project: &Scratch, path: &str) -> String {
    let bytes = project.read(path).unwrap_or_else(|| panic!("the tree holds `{path}`"));
    String::from_utf8(bytes).expect("UTF-8")
}

pub async fn run<M: Strict>(adapter: &str, project: &Scratch, args: &[&str], model: M) -> M {
    Driver::Source.drive(adapter, project, args, model).await
}

pub async fn run_captured<M: Strict>(
    adapter: &str, project: &Scratch, args: &[&str], model: M,
) -> Result<String, Error> {
    Driver::Source.captured(adapter, project, args, model).await
}

pub async fn build<M: Strict>(adapter: &str, project: &Scratch, args: &[&str], model: M) -> M {
    Driver::Target.drive(adapter, project, args, model).await
}

pub async fn build_captured<M: Strict>(
    adapter: &str, project: &Scratch, args: &[&str], model: M,
) -> Result<String, Error> {
    Driver::Target.captured(adapter, project, args, model).await
}

fn decode(run: Run) -> Result<String, Error> {
    if run.status == ExitStatus::SUCCESS {
        return Ok(run.stdout);
    }
    assert!(run.stdout.is_empty(), "a failure writes nothing to stdout: {}", run.stdout);
    let body: ErrorBody = serde_json::from_str(envelope(&run.stderr)).unwrap_or_else(|err| {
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

// Guest tracing lines precede the fatal JSON envelope on stderr.
fn envelope(stderr: &str) -> &str {
    stderr.rfind("\n{").map_or(stderr, |idx| &stderr[idx + 1..])
}

fn cached(wasm: &str) -> SourceSpec {
    static CACHE: Mutex<BTreeMap<String, SourceSpec>> = Mutex::new(BTreeMap::new());
    let mut cache = CACHE.lock().expect("precompiled cache");
    if let Some(spec) = cache.get(wasm) {
        return spec.clone();
    }
    let spec = precompiled(wasm).expect("component precompiles");
    cache.insert(wasm.to_owned(), spec.clone());
    spec
}

// Host telemetry grafts a guest's spans onto its own live span and drops them
// without one; a second install in one process fails, and nextest gives every
// test its own process.
pub async fn traced<M: Strict>(
    adapter: &str, project: &Scratch, args: &[&str], model: M,
) -> (M, Recording) {
    Telemetry::new("adapter-tests").filter("info").build().expect("host telemetry installs");

    let otel = Recording::default();
    let backends = Backends::defaults().await.model(model.clone()).otel(otel.clone());
    let status = Driver::Source
        .deployment(adapter, project, args)
        .run_host::<WasiModel, _>(backends)
        .instrument(tracing::info_span!("adapter_test"))
        .await
        .expect("the caller runs");
    assert_eq!(status, ExitStatus::SUCCESS, "the driver's checks failed against `{adapter}`");
    model.script().assert_exhausted();
    (model, otel)
}
