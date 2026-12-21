//! Opens a numbered change, reads its review, and builds the proposal that review approves.

use std::io;
use std::path::Path;
use std::process::Output;

use serde_json::Value;

use crate::{Rung, Settings, Turns, emery};

// The change number an `emery change` envelope reports opening; none where
// the run opened nothing, as a refusal or an `unchanged` outcome does.
pub fn opened(stdout: &[u8]) -> Option<u64> {
    let envelope: Value = serde_json::from_slice(stdout).ok()?;
    if envelope["outcome"] != "opened" {
        return None;
    }
    envelope["change"].as_u64()
}

// One `emery show change <number>`, which reads the store and asks no model.
pub fn show(
    project: &Path, settings: &Settings, rust_log: &str, rung: Rung, change: u64,
) -> io::Result<Output> {
    let number = change.to_string();
    emery(project, settings, rust_log, rung, &["show", "change", &number], Turns::None)
}

// A numbered change and the proposal its review showed, which a build names
// as approved so the engine builds that proposal and no other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approved {
    pub change: u64,
    pub proposal: String,
}

impl Approved {
    // The `emery build` argv of exactly this proposal.
    pub fn build(&self) -> [String; 5] {
        [
            "build".to_owned(),
            "--change".to_owned(),
            self.change.to_string(),
            "--proposal".to_owned(),
            self.proposal.clone(),
        ]
    }
}

// What `emery show change` reviewed: the proposal its `revision` names, and
// the document holding the base, the changes, the citations, and the three
// proposed documents.
pub struct Review {
    pub approved: Approved,
    pub document: Value,
}

impl Review {
    pub fn decode(change: u64, stdout: &[u8]) -> Result<Self, String> {
        let envelope: Value = serde_json::from_slice(stdout)
            .map_err(|error| format!("the review of change {change} is not JSON: {error}"))?;
        let proposal = envelope["revision"]
            .as_str()
            .filter(|proposal| !proposal.trim().is_empty())
            .ok_or_else(|| format!("the review of change {change} names no proposal"))?;
        let document = envelope["document"].clone();
        if !document.is_object() {
            return Err(format!("the review of change {change} holds no document"));
        }
        Ok(Self {
            approved: Approved {
                change,
                proposal: proposal.to_owned(),
            },
            document,
        })
    }
}
