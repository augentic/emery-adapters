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

/// A [`ScriptedModel`] that answers a completion only once `parties` are pending.
///
/// Concurrent requests pass the barrier together. A serial host reaches the
/// bounded [`HOLD`] timeout instead, which identifies the missing party, and
/// every completion after that fails at once. A party the guest fills late
/// proves nothing about what the host ran together, since the SDK puts a
/// seam whose turn failed upstream once more. The barrier resets for each
/// party.
#[derive(Clone, Debug)]
pub struct Barrier {
    inner: ScriptedModel,
    gate: Arc<tokio::sync::Barrier>,
    parties: usize,
    expired: Arc<AtomicBool>,
}

impl Barrier {
    /// Holds each of `model`'s completions until `parties` are pending.
    #[must_use]
    pub fn new(model: ScriptedModel, parties: usize) -> Self {
        Self {
            inner: model,
            gate: Arc::new(tokio::sync::Barrier::new(parties)),
            parties,
            expired: Arc::default(),
        }
    }

    // The diagnostic once a hold has expired.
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

/// A host model the runner holds to its script.
///
/// Every scripted turn is consumed, and none is requested past it.
pub trait Strict: ModelClient + Clone {
    /// Returns the script and its consumption record.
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

/// Guest spans exported during one traced adapter run.
#[derive(Clone, Debug, Default)]
pub struct Recording {
    traces: Arc<Mutex<Vec<ExportTraceServiceRequest>>>,
}

impl Recording {
    /// Returns every exported span name in arrival order.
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

/// Runs the source driver in the mode `args` names against `adapter`.
///
/// `project` is mounted read-only as `.`. A clean exit and an exactly
/// consumed script are required; the model's record is returned.
///
/// # Panics
///
/// Panics when deployment fails, the driver exits unsuccessfully, or the
/// model script is not consumed exactly.
pub async fn run<M: Strict>(adapter: &str, project: &Scratch, args: &[&str], model: M) -> M {
    drive(test_programs::SOURCE_EXTRACT, adapter, project, false, args, model).await
}

/// Runs the source driver with captured streams and returns the [`Run`].
///
/// `project` is mounted read-only as `.`. Neither the exit status nor the
/// model script is asserted, so the caller inspects refusals or shares one
/// [`ScriptedModel`] across invocations.
///
/// # Panics
///
/// Panics when deployment fails or the guest traps.
pub async fn run_captured<M: ModelClient + Clone + 'static>(
    adapter: &str, project: &Scratch, args: &[&str], model: M,
) -> Run {
    let backends = Backends::defaults().await.model(model);
    deployment(test_programs::SOURCE_EXTRACT, adapter, project, false, args)
        .captured()
        .run_host::<WasiModel, _>(backends)
        .await
        .expect("the caller runs")
}

/// Runs the target driver in the mode `args` names against `adapter`.
///
/// `project` is mounted writable as `.`, since an init scaffolds the layout in
/// the lent tree and a build writes it through the adapter's `write_files`
/// tool. A clean exit and an exactly consumed script are required; the
/// model's record is returned.
///
/// # Panics
///
/// Panics when deployment fails, the driver exits unsuccessfully, or the
/// model script is not consumed exactly.
pub async fn build<M: Strict>(adapter: &str, project: &Scratch, args: &[&str], model: M) -> M {
    drive(test_programs::BUILDER_BUILD, adapter, project, true, args, model).await
}

/// Runs the target driver with captured streams and returns the [`Run`].
///
/// `project` is mounted writable as `.`. Neither the exit status nor the
/// model script is asserted, so the caller inspects refusals or shares one
/// [`ScriptedModel`] across invocations.
///
/// # Panics
///
/// Panics when deployment fails or the guest traps.
pub async fn build_captured<M: ModelClient + Clone + 'static>(
    adapter: &str, project: &Scratch, args: &[&str], model: M,
) -> Run {
    let backends = Backends::defaults().await.model(model);
    deployment(test_programs::BUILDER_BUILD, adapter, project, true, args)
        .captured()
        .run_host::<WasiModel, _>(backends)
        .await
        .expect("the caller runs")
}

async fn drive<M: Strict>(
    driver: &str, adapter: &str, project: &Scratch, writable: bool, args: &[&str], model: M,
) -> M {
    let backends = Backends::defaults().await.model(model.clone());
    let status = deployment(driver, adapter, project, writable, args)
        .run_host::<WasiModel, _>(backends)
        .await
        .expect("the caller runs");
    assert_eq!(status, ExitStatus::SUCCESS, "the driver's checks failed against `{adapter}`");
    model.script().assert_exhausted();
    model
}

/// Extracts the trailing JSON failure envelope from `stderr` past guest tracing lines.
#[must_use]
pub fn envelope(stderr: &str) -> &str {
    for marker in ["\n{\n  \"error\"", "\n{\"error\"", "{\n  \"error\"", "{\"error\""] {
        if let Some(idx) = stderr.rfind(marker) {
            let start = idx + usize::from(marker.starts_with('\n'));
            return &stderr[start..];
        }
    }
    stderr.rfind('{').map_or(stderr, |start| &stderr[start..])
}

// No level is named: command mode's `info` default is the shipped runtime's on a bare run.
fn deployment(
    driver: &str, adapter: &str, project: &Scratch, writable: bool, args: &[&str],
) -> Deployment {
    Deployment::new()
        .guest("caller", cached(driver))
        .guest(test_programs::ADAPTER, cached(adapter))
        .command("caller")
        .mount(project.mount(writable))
        .args(args.iter().copied())
}

fn cached(wasm: &str) -> SourceSpec {
    static CACHE: Mutex<BTreeMap<String, SourceSpec>> = Mutex::new(BTreeMap::new());
    let hit = CACHE.lock().expect("precompiled cache").get(wasm).cloned();
    if let Some(spec) = hit {
        return spec;
    }
    let spec = precompiled(wasm).expect("component precompiles");
    CACHE.lock().expect("precompiled cache").insert(wasm.to_owned(), spec.clone());
    spec
}

/// Runs an adapter under recording telemetry and returns its model and spans.
///
/// Host telemetry is installed here, once per test process. The host grafts
/// a guest's spans onto its own live span and drops them without one, so the
/// run is driven inside a host span. `cargo nextest` gives every test its own
/// process, and a second call in one process fails at the install.
///
/// # Panics
///
/// Panics when telemetry installation or deployment fails, the driver exits
/// unsuccessfully, or the model script is not consumed exactly.
pub async fn traced<M: Strict>(
    adapter: &str, project: &Scratch, args: &[&str], model: M,
) -> (M, Recording) {
    Telemetry::new("adapter-tests").filter("info").build().expect("host telemetry installs");

    let otel = Recording::default();
    let backends = Backends::defaults().await.model(model.clone()).otel(otel.clone());
    let status = deployment(test_programs::SOURCE_EXTRACT, adapter, project, false, args)
        .run_host::<WasiModel, _>(backends)
        .instrument(tracing::info_span!("adapter_test"))
        .await
        .expect("the caller runs");
    assert_eq!(status, ExitStatus::SUCCESS, "the driver's checks failed against `{adapter}`");
    model.script().assert_exhausted();
    (model, otel)
}
