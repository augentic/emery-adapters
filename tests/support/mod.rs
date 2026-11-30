//! Shared runtime test harness for component and probe suites.

#![expect(dead_code, reason = "shared by suites that each use a subset")]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use omnia::{ExitStatus, FutureResult, SourceSpec, Telemetry};
use omnia_test::host::{Backends, Deployment, Run, Scratch, ScriptedModel, precompiled};
use omnia_wasi_model::{Answer, Error, Limits, ModelClient, Request, ToolHost, WasiModel};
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

    fn serialised(&self) -> Error {
        Error::Unavailable(format!(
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

    async fn drive<M: Strict>(
        self, adapter: &str, project: &Scratch, args: &[&str], model: M,
    ) -> M {
        let backends = Backends::defaults().await.model(model.clone());
        let status = self
            .deployment(adapter, project, args)
            .run_host::<WasiModel, _>(backends)
            .await
            .expect("the caller runs");
        assert_eq!(status, ExitStatus::SUCCESS, "the driver's checks failed against `{adapter}`");
        model.script().assert_exhausted();
        model
    }

    async fn captured<M: Strict>(
        self, adapter: &str, project: &Scratch, args: &[&str], model: M,
    ) -> Run {
        let backends = Backends::defaults().await.model(model);
        self.deployment(adapter, project, args)
            .captured()
            .run_host::<WasiModel, _>(backends)
            .await
            .expect("the caller runs")
    }
}

pub async fn run<M: Strict>(adapter: &str, project: &Scratch, args: &[&str], model: M) -> M {
    Driver::Source.drive(adapter, project, args, model).await
}

pub async fn run_captured<M: Strict>(
    adapter: &str, project: &Scratch, args: &[&str], model: M,
) -> Run {
    Driver::Source.captured(adapter, project, args, model).await
}

pub async fn build<M: Strict>(adapter: &str, project: &Scratch, args: &[&str], model: M) -> M {
    Driver::Target.drive(adapter, project, args, model).await
}

pub async fn build_captured<M: Strict>(
    adapter: &str, project: &Scratch, args: &[&str], model: M,
) -> Run {
    Driver::Target.captured(adapter, project, args, model).await
}

// Guest tracing lines precede the fatal JSON envelope on stderr.
#[must_use]
pub fn envelope(stderr: &str) -> &str {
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
