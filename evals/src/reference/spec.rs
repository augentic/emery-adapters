//! Scenario reference specification (`oracle.toml`), step validation, and config seeding.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::shape::BASE_URL;

pub const SPEC: &str = "oracle.toml";

// Declared by `oracle.toml` for a scenario reference.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    kind: String,
    pub auth: Auth,
    #[serde(default)]
    pub config: BTreeMap<String, String>,
}

impl Spec {
    pub fn parse(text: &str) -> Result<Self, String> {
        let spec: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        if spec.kind != "http" {
            return Err(format!("declares `kind = \"{}\"`, and `http` is the one kind", spec.kind));
        }
        if !spec.auth.guarded.starts_with('/') {
            return Err("declares a guarded prefix that is no path".to_owned());
        }
        Ok(spec)
    }

    pub fn config_seed(&self, keys: &BTreeSet<String>) -> BTreeMap<String, String> {
        scenario_config(&self.config, &self.auth.token, keys)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Auth {
    header: String,
    token: String,
    pub guarded: String,
}

// Validates that every step is either an HTTP request with an expected status
// or a SQL statement, and that every `{name}` placeholder was captured earlier
// or is built into the harness.
pub fn check_scenario(scenario: &Value) -> Result<(), String> {
    const PLACEHOLDERS: [&str; 3] = ["uuid", "timestamp", "any"];
    let Some(steps) = scenario["steps"].as_array().filter(|steps| !steps.is_empty()) else {
        return Err("has no `steps`".to_owned());
    };
    for entry in scenario["seed"]["http"].as_array().into_iter().flatten() {
        if entry["path"].as_str().is_none_or(|path| !path.starts_with('/')) {
            return Err("seeds an upstream answer with no `path`".to_owned());
        }
    }
    let mut captured: BTreeSet<String> = PLACEHOLDERS.into_iter().map(str::to_owned).collect();
    for (index, step) in steps.iter().enumerate() {
        let at = index + 1;
        let mut spelled = BTreeSet::new();
        match (step.get("request"), step.get("sql")) {
            (Some(request), None) => {
                if request["method"].as_str().is_none() {
                    return Err(format!("step {at} has no `request.method`"));
                }
                if request["path"].as_str().is_none_or(|path| !path.starts_with('/')) {
                    return Err(format!("step {at} has no `request.path`"));
                }
                if step["expect"]["status"].as_u64().is_none() {
                    return Err(format!("step {at} has no `expect.status`"));
                }
                placeholders(request, &mut spelled);
                for (name, path) in step["capture"].as_object().into_iter().flatten() {
                    if path.as_str().is_none() {
                        return Err(format!("step {at} captures `{name}` from no path"));
                    }
                    captured.insert(name.clone());
                }
                placeholders(&step["expect"], &mut spelled);
            }
            (None, Some(sql)) => {
                let Some(sql) = sql.as_str() else {
                    return Err(format!("step {at} has a `sql` that is no string"));
                };
                placeholders_in_str(sql, &mut spelled);
            }
            _ => {
                return Err(format!(
                    "step {at} has one of `request` and `sql`, not both or neither"
                ));
            }
        }
        if let Some(unknown) = spelled.iter().find(|name| !captured.contains(*name)) {
            return Err(format!(
                "step {at} spells `{{{unknown}}}`, which no earlier step captures"
            ));
        }
    }
    Ok(())
}

fn placeholders(value: &Value, names: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => placeholders_in_str(text, names),
        Value::Array(items) => items.iter().for_each(|item| placeholders(item, names)),
        Value::Object(fields) => fields.values().for_each(|field| placeholders(field, names)),
        _ => {}
    }
}

fn placeholders_in_str(text: &str, names: &mut BTreeSet<String>) {
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else { break };
        let name = &rest[open + 1..open + close];
        if !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
            names.insert(name.to_owned());
        }
        rest = &rest[open + close + 1..];
    }
}

// Seeds the reference's config table plus any built setting matched by longest
// `_`-suffix (`ORDERS_GST_RATE` -> `GST_RATE`) or by name pattern, leaving
// unmatched keys unset so the guest's missing-key behaviour is exercised.
pub fn scenario_config(
    table: &BTreeMap<String, String>, token: &str, keys: &BTreeSet<String>,
) -> BTreeMap<String, String> {
    let mut seed = table.clone();
    for key in keys {
        if seed.contains_key(key) {
            continue;
        }
        let upper = key.to_uppercase();
        let value = table
            .get(&upper)
            .map(String::as_str)
            .or_else(|| {
                upper
                    .match_indices('_')
                    .find_map(|(at, _)| table.get(&upper[at + 1..]).map(String::as_str))
            })
            .or_else(|| generic_seed(&upper, token));
        if let Some(value) = value {
            seed.insert(key.clone(), value.to_owned());
        }
    }
    seed
}

fn generic_seed<'a>(upper: &str, token: &'a str) -> Option<&'a str> {
    const PATTERNS: [(&[&str], &str); 8] = [
        (&["URL", "HOST", "ENDPOINT", "BASE"], BASE_URL),
        (&["API_KEY", "SECRET", "PASSWORD"], "secret"),
        (&["TTL", "SECONDS", "TIMEOUT", "INTERVAL"], "60"),
        (&["PAGE_SIZE", "LIMIT"], "20"),
        (&["PORT"], "3000"),
        (&["LEVEL"], "info"),
        (&["PREFIX"], ""),
        (&["ENV"], "dev"),
    ];
    if upper.contains("TOKEN") {
        return Some(token);
    }
    PATTERNS
        .iter()
        .find(|(patterns, _)| patterns.iter().any(|pattern| upper.contains(pattern)))
        .map(|(_, value)| *value)
}
