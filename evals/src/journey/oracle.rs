//! Checks a committed pair against the operations expected over its base.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use emery_sdk::target::Action;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::case::Amendment;
use crate::stage::git;

pub struct Oracle<'a> {
    pub amendment: &'a Amendment,
    pub previous: Option<&'a str>,
}

#[derive(Default)]
pub struct Reading {
    pub ids: Vec<String>,
    pub misses: Vec<String>,
}

const DOCUMENTS: [(&str, &str, &str); 3] = [
    ("spec/contracts.json", "contracts", "CON-"),
    ("spec/design.json", "decisions", "ADR-"),
    ("spec/spec.json", "requirements", "REQ-"),
];

impl Oracle<'_> {
    pub fn documents(&self) -> Vec<&'static str> {
        DOCUMENTS
            .into_iter()
            .filter(|(_, _, prefix)| {
                self.amendment.changes.iter().any(|c| c.id.starts_with(prefix))
            })
            .map(|(path, _, _)| path)
            .collect()
    }

    pub fn read(&self, project: &Path, base: &str, commit: &str) -> io::Result<Reading> {
        let mut reading = Reading::default();
        for (path, key, prefix) in DOCUMENTS {
            let before = git(project, &["show", &format!("{base}:{path}")])?;
            let after = git(project, &["show", &format!("{commit}:{path}")])?;
            if let Err(error) = self.document(&before, &after, key, prefix, &mut reading) {
                reading.misses.push(format!("`{path}`: {error}"));
            }
        }
        Ok(reading)
    }

    fn document(
        &self, base: &str, candidate: &str, key: &str, prefix: &str, reading: &mut Reading,
    ) -> Result<(), String> {
        let before = records(base, key)?;
        let after = records(candidate, key)?;
        reading.ids.extend(after.keys().cloned());
        let changes: BTreeMap<_, _> = self
            .amendment
            .changes
            .iter()
            .filter(|change| change.id.starts_with(prefix))
            .map(|change| (&change.id, change.operation))
            .collect();
        let ids: BTreeSet<_> =
            before.keys().chain(after.keys()).chain(changes.keys().copied()).collect();
        for id in ids {
            let old = before.get(id);
            let new = after.get(id);
            let operation = changes.get(id).copied();
            let misses = &mut reading.misses;
            match (operation, old, new) {
                (Some(Action::Retire), Some(_), None) => continue,
                (Some(Action::Add), None, Some(_)) => {}
                (Some(Action::Change), Some(old), Some(new)) => {
                    if old.value == new.value {
                        misses.push(format!("`{id}` did not change"));
                    }
                }
                (Some(action), _, _) => {
                    misses.push(format!(
                        "cannot {action} `{id}`: present before {}, after {}",
                        old.is_some(),
                        new.is_some()
                    ));
                    continue;
                }
                (None, Some(old), Some(new)) if old.raw == new.raw => continue,
                (None, None, _) => {
                    misses.push(format!("unexpected `{id}`"));
                    continue;
                }
                (None, _, _) => {
                    misses.push(format!("`{id}` is not carried byte for byte"));
                    continue;
                }
            }
            if let Some(record) = new {
                if prefix == "ADR-" {
                    self.decision(id, &record.value, misses);
                } else if self.amendment.count_requirement.as_ref() == Some(id)
                    && !counted(&record.value)
                {
                    misses.push(format!(
                        "`{id}` states no export count in its statement or outcomes"
                    ));
                }
            }
        }
        Ok(())
    }

    fn decision(&self, id: &str, record: &Value, misses: &mut Vec<String>) {
        let Some(text) = record["decision"].as_str() else {
            misses.push(format!("`{id}` has no decision text"));
            return;
        };
        let names = |field: &str| {
            text.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == field)
        };
        let field = &self.amendment.field;
        if !names(field) {
            misses.push(format!("`{id}` does not name `{field}`"));
        }
        if let Some(previous) = self.previous.filter(|field| names(field)) {
            misses.push(format!("`{id}` still names `{previous}`"));
        }
    }
}

// Live proposals paraphrase the count. Its exact values are checked over HTTP.
fn counted(record: &Value) -> bool {
    let outcomes = record["scenarios"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|scenario| scenario["then"].as_array())
        .flatten();
    std::iter::once(&record["statement"]).chain(outcomes).filter_map(Value::as_str).any(|text| {
        let lower = text.to_lowercase();
        lower.contains("how many")
            || lower.contains("number of")
            || lower
                .split(|c: char| !c.is_alphabetic())
                .any(|word| matches!(word, "count" | "total" | "quantity"))
    })
}

// Changed records are compared as JSON, kept records as the original bytes.
struct Record<'a> {
    raw: &'a str,
    value: Value,
}

fn records<'a>(text: &'a str, key: &str) -> Result<BTreeMap<String, Record<'a>>, String> {
    let parsed: BTreeMap<String, &RawValue> =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    let list = parsed.get(key).ok_or_else(|| format!("missing `{key}`"))?;
    let list: Vec<&RawValue> =
        serde_json::from_str(list.get()).map_err(|error| error.to_string())?;
    let mut records = BTreeMap::new();
    for item in list {
        let raw = item.get();
        let value: Value = serde_json::from_str(raw).map_err(|error| error.to_string())?;
        let id = value["id"].as_str().ok_or("a record has no `id`")?.to_owned();
        if records.insert(id.clone(), Record { raw, value }).is_some() {
            return Err(format!("duplicate `{id}`"));
        }
    }
    Ok(records)
}
