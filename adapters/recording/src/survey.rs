//! Reads the recordings of a source and cuts them into mining seams.
//!
//! A path segment holding the user's own value is templated first, a date
//! or time the screen showed is masked as the moment the pass ran, and each
//! request is told as its step's own or as background, which repeats
//! whatever the steps did. A seam covers the scenarios with a step that
//! sent a request of its own on the screen: every such scenario of a
//! recording within the inline budget, else one scenario. Such a step's
//! lines are the anchors a claim may cite. The `endpoint` and `type` claims
//! are the recordings' own, stated once across the source, and so is the
//! `contract` of each request an operation the model claims owns.

mod causes;
mod claims;
mod dates;
mod digest;
mod recording;
mod requests;
mod spans;
mod values;

use std::fs;
use std::path::Path;

use emery_sdk::serde_json::{self, Value};
use emery_sdk::survey::{Lines, Survey};
use emery_sdk::workspace::Entry;
use emery_sdk::{
    Claim, Error, Evidence, INLINE_BYTES, Seam, SourceContent, SourceInput, bad_request, kebab,
    push_unique, server_error,
};

use self::causes::Cause;
use self::recording::{Call, Recording, SCHEMA, Step};
use self::requests::{Act, Request};
use self::spans::Spans;

// What the recordings hold before any turn: the seams to mine, the `type`
// and `endpoint` claims, and each route requested and each pass's acting
// steps, for the `contract` claims the answers' operations decide.
pub struct Recorded {
    pub survey: Survey,
    requests: Vec<Request>,
    passes: Vec<Vec<Act>>,
}

impl Recorded {
    // Returns `evidence` with the recordings' `type`, `endpoint`, and
    // `contract` claims in place of the model's, and any date or time the
    // model still wrote into a requirement or criterion masked.
    pub fn join(self, mut evidence: Evidence) -> Evidence {
        for claim in &mut evidence.claims {
            for key in [Claim::CRITERION, Claim::STATEMENT] {
                let masked = claim.extra(key).and_then(dates::scrub);
                if let Some(masked) = masked {
                    let told = masked.replace(dates::DATE, "a date").replace(dates::TIME, "a time");
                    claim.extras.insert(key.to_owned(), Value::String(told));
                }
            }
        }
        requests::join(&self.requests, &self.passes, self.survey.join(evidence))
    }
}

pub fn survey(input: &SourceInput) -> Result<Recorded, Error> {
    let source = &input.name;
    let mut reads = match &input.content {
        SourceContent::Value(value) => vec![Read::inline(source, value)?],
        SourceContent::Workspace(root) => workspace(source, root)?,
    };
    values::template(&mut reads);
    dates::mask(&mut reads);
    causes::mark(&mut reads);

    let mut survey = Survey::default();
    for read in &reads {
        survey.seams.extend(read.seams());
        for claim in read.bodies() {
            let held = survey.types.iter().any(|held| {
                held.type_name() == claim.type_name() && held.signature() == claim.signature()
            });
            if !held {
                survey.types.push(claim);
            }
        }
    }
    let requests = requests(&reads);
    survey.endpoints = requests
        .iter()
        .filter_map(|route| claims::endpoint(&route.route, &route.statuses(), route.anchor.clone()))
        .collect();

    if survey.seams.is_empty() {
        return Err(bad_request!(
            "`{source}`: no step of its recordings sent a request of its own on the screen, so \
             they show no operation to claim"
        ));
    }
    let passes = reads.iter().flat_map(Read::passes).collect();
    Ok(Recorded {
        survey,
        requests,
        passes,
    })
}

// Every JSON file of the tree naming the schema is a recording. Any other
// JSON file is left out, but one naming another version of the schema is
// refused, as a recording this adapter cannot read.
fn workspace(source: &str, root: &str) -> Result<Vec<Read>, Error> {
    let files = emery_sdk::workspace::list(root, |entry| match entry {
        Entry::Dir(_) => !entry.hidden() && entry.name() != "node_modules",
        Entry::File(_) => !entry.hidden() && entry.extension() == Some("json"),
    })?;

    let mut reads = Vec::new();
    for file in files {
        let path = Path::new(root).join(&file);
        let text = fs::read_to_string(&path)
            .map_err(|err| server_error!("reading `{}`: {err}", path.display()))?;
        let value = match serde_json::from_str::<Value>(&text) {
            Ok(value) => value,
            Err(err) if file.ends_with("behaviour.json") => {
                return Err(bad_request!("`{file}` is no JSON: {err}"));
            }
            Err(_) => continue,
        };
        match schema(&value) {
            Some(SCHEMA) => {}
            Some(other) if other.starts_with("behaviour-recorder/behaviour@") => {
                return Err(bad_request!(
                    "`{file}` is a `{other}` recording, and this adapter reads `{SCHEMA}`"
                ));
            }
            _ => continue,
        }
        let recording = Recording::read(&value)
            .map_err(|err| bad_request!("`{file}` is no readable `{SCHEMA}` recording: {err}"))?;
        let spans =
            spans::read(&text).ok_or_else(|| server_error!("locating the steps of `{file}`"))?;
        reads.push(Read::new(Some(file), &text, recording, spans));
    }
    if reads.is_empty() {
        return Err(bad_request!(
            "`{source}` holds no `{SCHEMA}` recording, the `behaviour.json` that \
             `behaviour-recorder collect behaviour` writes"
        ));
    }
    Ok(reads)
}

fn schema(value: &Value) -> Option<&str> {
    value.get("schema")?.as_str()
}

// Each route the screens requested, in the order first requested and
// anchored at its first request, with every status it answered and the
// body received with each.
fn requests(reads: &[Read]) -> Vec<Request> {
    let mut requests: Vec<Request> = Vec::new();
    for read in reads {
        for (scenario, steps) in read.recording.scenarios.iter().enumerate() {
            for (step, held) in steps.steps.iter().enumerate() {
                for (index, call) in held.requested() {
                    let route = call.route();
                    let at =
                        requests.iter().position(|held| held.route == route).unwrap_or_else(|| {
                            let anchor = read.anchor(read.spans.call(scenario, step, index));
                            requests.push(Request::new(route, read.stem.clone(), anchor));
                            requests.len() - 1
                        });
                    requests[at].add(call, read.body(call));
                }
            }
        }
    }
    requests
}

// One recording and where it was read from: its path beneath the root, or
// none for an inline value, which no claim may cite.
struct Read {
    file: Option<String>,
    bytes: usize,
    stem: Option<String>,
    recording: Recording,
    spans: Spans,
}

impl Read {
    fn new(file: Option<String>, text: &str, recording: Recording, spans: Spans) -> Self {
        Self {
            file,
            bytes: text.len(),
            stem: kebab(&recording.screen),
            recording,
            spans,
        }
    }

    fn inline(source: &str, value: &str) -> Result<Self, Error> {
        let parsed = serde_json::from_str::<Value>(value).ok();
        let Some(parsed) = parsed.filter(|parsed| schema(parsed) == Some(SCHEMA)) else {
            return Err(bad_request!(
                "`{source}`: an inline value must be one `{SCHEMA}` recording"
            ));
        };
        let recording = Recording::read(&parsed)
            .map_err(|err| bad_request!("`{source}` is no readable `{SCHEMA}` recording: {err}"))?;
        Ok(Self::new(None, value, recording, Spans::default()))
    }

    // The anchor of `lines` in the recording's file.
    fn anchor(&self, lines: Option<Lines>) -> Option<String> {
        Some(format!("{}#{}", self.file.as_deref()?, lines?.anchor()))
    }

    // Every acting scenario in one seam when the file fits the inline
    // budget, else one seam per acting scenario, whose brief carries it
    // whole where the file is listed by path alone.
    fn seams(&self) -> Vec<Seam> {
        let scenarios = &self.recording.scenarios;
        let acting: Vec<usize> = (0..scenarios.len()).filter(|&at| scenarios[at].acts()).collect();
        if acting.is_empty() {
            return Vec::new();
        }
        let screen = &self.recording.screen;
        let Some(file) = &self.file else {
            return vec![
                self.seam(&format!("The inline recording of the screen `{screen}`."), &acting),
            ];
        };
        if u64::try_from(self.bytes).is_ok_and(|bytes| bytes <= INLINE_BYTES) {
            return vec![
                self.seam(&format!("The recording `{file}` of the screen `{screen}`."), &acting),
            ];
        }
        acting
            .iter()
            .map(|&index| {
                let label = format!(
                    "Scenario `{}` of the recording `{file}` of the screen `{screen}`.",
                    scenarios[index].reference
                );
                self.seam(&label, &[index])
            })
            .collect()
    }

    fn seam(&self, label: &str, scenarios: &[usize]) -> Seam {
        let mut anchors = Vec::new();
        for &index in scenarios {
            let steps = self.recording.scenarios[index].steps.iter().enumerate();
            for (step, _) in steps.filter(|(_, step)| step.acts()) {
                anchors.extend(self.anchor(self.spans.step(index, step)));
            }
        }
        Seam {
            text: digest::brief(self, label, scenarios),
            files: self.file.iter().cloned().collect(),
            stems: self.stem.iter().cloned().collect(),
            anchors,
            ..Seam::default()
        }
    }

    // The shape of the body `call` received, spelled from its fields.
    fn body(&self, call: &Call) -> Option<String> {
        let key = call.shape.as_deref()?;
        let shape = self.recording.shapes.iter().find(|shape| shape.key == key)?;
        claims::signature(shape)
    }

    // A `type` per response body the screen received, once per key, which
    // a templated path can share.
    fn bodies(&self) -> Vec<Claim> {
        let steps = self.recording.scenarios.iter().flat_map(|scenario| &scenario.steps);
        let received: Vec<&str> =
            steps.flat_map(Step::requested).filter_map(|(_, call)| call.shape.as_deref()).collect();
        let mut keys: Vec<&str> = Vec::new();
        let shapes = self.recording.shapes.iter().enumerate();
        shapes
            .filter(|(_, shape)| received.contains(&shape.key.as_str()))
            .filter(|(_, shape)| {
                let first = !keys.contains(&shape.key.as_str());
                keys.push(&shape.key);
                first
            })
            .filter_map(|(index, shape)| claims::body(shape, self.anchor(self.spans.shape(index))))
            .collect()
    }

    // Each scenario's steps that sent a request of their own, in order. An
    // inline recording has none, since no claim may cite it.
    fn passes(&self) -> Vec<Vec<Act>> {
        let Some(file) = &self.file else { return Vec::new() };
        let scenarios = self.recording.scenarios.iter().enumerate();
        scenarios
            .map(|(scenario, held)| {
                let steps = held.steps.iter().enumerate().filter(|(_, step)| step.acts());
                steps
                    .filter_map(|(index, step)| {
                        let lines = self.spans.step(scenario, index)?;
                        let (mut reads, mut changes) = (Vec::new(), Vec::new());
                        for (_, call) in step.caused(Cause::Own) {
                            let sent = if call.changes() { &mut changes } else { &mut reads };
                            push_unique(sent, call.route());
                        }
                        Some(Act {
                            file: file.clone(),
                            lines,
                            reads,
                            changes,
                        })
                    })
                    .collect()
            })
            .collect()
    }
}
