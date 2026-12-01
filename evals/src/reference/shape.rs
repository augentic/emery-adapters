//! Structural comparison of guest trees, setting and topic readers, and fixture seeding.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};
use std::path::Path;
use std::{fs, io};

use super::manifest::{HARNESS_PATH, table_keys};
use crate::fidelity::files_under;

pub const BASE_URL: &str = "http://api.test";

pub struct Shape {
    crates: BTreeSet<String>,
    files: usize,
    lines: usize,
    dependencies: BTreeSet<String>,
    pub config: BTreeSet<String>,
    pub topics: BTreeSet<String>,
}

impl Shape {
    // Excludes staged `oracle/` and `tests/reference_oracle.rs` files so a
    // kept export measures identically on repeated runs.
    pub fn read(root: &Path) -> io::Result<Self> {
        let mut paths = Vec::new();
        files_under(root, root, "target", &mut paths)?;
        paths.retain(|path| !path.starts_with("oracle/") && path != HARNESS_PATH);
        paths.sort();

        // crates, Rust sources, and per-part settings
        let crates = paths
            .iter()
            .filter_map(|path| path.strip_prefix("crates/"))
            .filter_map(|rest| rest.split_once('/'))
            .map(|(name, _)| name.to_owned())
            .collect();
        let common = root.join("crates/common/src");
        let mut config = str_consts(&read_or_empty(&common.join("config.rs")));
        let mut files = 0;
        let mut lines = 0;
        for path in &paths {
            if !Path::new(path)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("rs"))
            {
                continue;
            }
            files += 1;
            let text = fs::read_to_string(root.join(path))?;
            lines += text.lines().filter(|line| !line.trim().is_empty()).count();
            if path.starts_with("crates/") {
                config.extend(setting_consts(&text));
                config.extend(setting_fields(&text));
            }
        }

        // external dependencies, excluding workspace member packages
        let mut packages = BTreeSet::new();
        let mut named = BTreeSet::new();
        for path in paths.iter().filter(|path| path.rsplit('/').next() == Some("Cargo.toml")) {
            let table: toml::Table = fs::read_to_string(root.join(path))?
                .parse()
                .map_err(|error| io::Error::other(format!("{path}: {error}")))?;
            if let Some(name) = table
                .get("package")
                .and_then(|package| package.get("name"))
                .and_then(toml::Value::as_str)
            {
                packages.insert(name.to_owned());
            }
            named.extend(dependency_names(&table));
        }
        let dependencies = named.difference(&packages).cloned().collect();

        // topic table across current and legacy `common` layouts
        let mut topics = str_consts(&read_or_empty(&common.join("topic.rs")));
        if topics.is_empty() {
            topics = str_consts(&read_or_empty(&common.join("routes/topic.rs")));
        }
        if topics.is_empty() {
            topics = str_consts(&module_block(&read_or_empty(&common.join("routes.rs")), "topic"));
        }

        Ok(Self {
            crates,
            files,
            lines,
            dependencies,
            config,
            topics,
        })
    }

    pub fn against(&self, reference: &Self) -> Vec<Measure> {
        vec![
            Measure::names(Metric::Crates, &self.crates, &reference.crates),
            Measure::count(Metric::Files, self.files, reference.files),
            Measure::count(Metric::Lines, self.lines, reference.lines),
            Measure::names(Metric::Dependencies, &self.dependencies, &reference.dependencies),
            Measure::names(Metric::ConfigKeys, &self.config, &reference.config),
            Measure::names(Metric::Topics, &self.topics, &reference.topics),
        ]
    }
}

pub fn read_or_empty(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn dependency_names(manifest: &toml::Table) -> BTreeSet<String> {
    let mut names = table_keys(manifest.get("dependencies"));
    names.extend(table_keys(
        manifest.get("workspace").and_then(|workspace| workspace.get("dependencies")),
    ));
    for target in manifest.get("target").and_then(toml::Value::as_table).into_iter().flatten() {
        names.extend(table_keys(target.1.get("dependencies")));
    }
    names
}

pub fn str_consts(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter(|line| line.contains("const ") && line.contains("&str"))
        .filter_map(|line| line.split_once("= \""))
        .filter_map(|(_, rest)| rest.split_once('"'))
        .map(|(literal, _)| literal.to_owned())
        .collect()
}

pub fn setting_consts(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| line.split_once("const "))
        .filter_map(|(_, rest)| rest.split_once(':'))
        .filter_map(|(name, rest)| {
            let literal = rest.split_once("= \"")?.1.split_once('"')?.0;
            (literal == name.trim()).then(|| literal.to_owned())
        })
        .collect()
}

pub fn setting_fields(text: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("#[derive(") {
        let start = from + at + "#[derive(".len();
        let Some(close) = text[start..].find(")]") else { break };
        from = start + close;
        if !text[start..from].split(',').any(|name| name.trim() == "Settings") {
            continue;
        }
        let Some(open) = text[from..].find('{') else { break };
        let Some(end) = text[from + open..].find('}') else { break };
        let prefix = setting_attribute(&text[from..from + open], "prefix").unwrap_or_default();
        let mut explicit = None;
        for line in text[from + open + 1..from + open + end].lines().map(str::trim) {
            if let Some(key) = setting_attribute(line, "key") {
                explicit = Some(key);
            } else if !line.starts_with("//")
                && !line.starts_with('#')
                && let Some((field, _)) = line.split_once(':')
            {
                let field = field.rsplit(' ').next().unwrap_or(field);
                keys.insert(
                    explicit
                        .take()
                        .unwrap_or_else(|| format!("{prefix}{}", field.to_ascii_uppercase())),
                );
            }
        }
        from += open + end;
    }
    keys
}

fn setting_attribute(text: &str, name: &str) -> Option<String> {
    let lead = format!("{name} = \"");
    let at = text.find(&lead)? + lead.len();
    text[at..].split_once('"').map(|(value, _)| value.to_owned())
}

pub fn module_block(text: &str, name: &str) -> String {
    let Some(start) = text.find(&format!("mod {name}")) else {
        return String::new();
    };
    let Some(open) = text[start..].find('{') else {
        return String::new();
    };
    let body = &text[start + open + 1..];
    let mut depth = 1usize;
    for (offset, ch) in body.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return body[..offset].to_owned();
                }
            }
            _ => {}
        }
    }
    body.to_owned()
}

pub fn config_seed(keys: &BTreeSet<String>) -> BTreeMap<String, String> {
    const FIXED: [(&str, &str); 12] = [
        ("ENV", "dev"),
        ("CC_STATIC_URL", BASE_URL),
        ("GTFS_CC_STATIC_URL", BASE_URL),
        ("BLOCK_MGT_URL", BASE_URL),
        ("BLOCK_MANAGEMENT_URL", BASE_URL),
        ("AZURE_IDENTITY", "block-mgt"),
        ("APP_MANIFEST_CLIENT_ID", "block-mgt"),
        ("IS_LOCAL", "true"),
        ("STATIONS", "0,19,40"),
        ("TIMEZONE", "Pacific/Auckland"),
        ("MAX_MESSAGE_DELAY_IN_SECONDS", "60"),
        ("MIN_MESSAGE_DELAY_IN_SECONDS", "-30"),
    ];
    let mut seed: BTreeMap<String, String> =
        FIXED.into_iter().map(|(key, value)| (key.to_owned(), value.to_owned())).collect();
    for key in keys {
        if !seed.contains_key(key)
            && let Some(value) = seed_for(key)
        {
            seed.insert(key.clone(), value.to_owned());
        }
    }
    seed
}

fn seed_for(key: &str) -> Option<&'static str> {
    const PATTERNS: [(&[&str], &str); 13] = [
        (&["MAX_MESSAGE_DELAY", "MAX_DELAY"], "60"),
        (&["MIN_MESSAGE_DELAY", "MIN_DELAY"], "-30"),
        (&["SOURCE_TOPIC", "TOPIC_IN", "INBOUND_TOPIC", "CONSUME_TOPIC"], "realtime-train.v1"),
        (
            &["DEST_TOPIC", "DEST_VP_TOPIC", "TOPIC_OUT", "OUTBOUND_TOPIC", "PUBLISH_TOPIC"],
            "realtime-train-positions.v1",
        ),
        (&["URL", "HOST", "ENDPOINT", "BASE"], BASE_URL),
        (&["IDENTITY", "CLIENT_ID"], "block-mgt"),
        (&["STATION"], "0,19,40"),
        (&["TIMEZONE", "TIME_ZONE"], "Pacific/Auckland"),
        (&["DATE_FORMAT"], "DD/MM/YYYY"),
        (&["PREFIX"], ""),
        (&["DORMANT"], "false"),
        (&["LOCAL"], "true"),
        (&["KEY_VAULT", "VAULT"], "kv-test"),
    ];
    let upper = key.to_uppercase();
    if upper == "ENV" || upper == "ENVIRONMENT" {
        return Some("dev");
    }
    PATTERNS
        .iter()
        .find(|(patterns, _)| patterns.iter().any(|pattern| upper.contains(pattern)))
        .map(|(_, value)| *value)
}

pub fn inbound_candidates(
    topics: &BTreeSet<String>, config: &BTreeMap<String, String>,
) -> Vec<String> {
    let seeded = config
        .iter()
        .filter(|(key, _)| key.to_uppercase().contains("TOPIC"))
        .map(|(_, value)| value.as_str());
    let mut candidates: Vec<String> = Vec::new();
    for suffix in topics.iter().map(String::as_str).chain(seeded).chain(["realtime-train.v1"]) {
        if suffix.is_empty() {
            continue;
        }
        for candidate in [format!("dev-{suffix}"), suffix.to_owned()] {
            if !candidates.contains(&candidate) {
                candidates.push(candidate);
            }
        }
    }
    // rank source topics ahead of outbound position topics
    let (train, rest): (Vec<String>, Vec<String>) = candidates
        .into_iter()
        .partition(|topic| topic.contains("train") && !topic.contains("position"));
    train.into_iter().chain(rest).collect()
}

#[derive(Clone, Copy)]
pub enum Metric {
    Crates,
    Files,
    Lines,
    Dependencies,
    ConfigKeys,
    Topics,
}

impl Metric {
    pub const fn finding_label(self) -> Option<&'static str> {
        match self {
            Self::Crates => Some("crates"),
            Self::Lines => Some("Rust lines"),
            Self::Dependencies => Some("dependencies"),
            Self::Files | Self::ConfigKeys | Self::Topics => None,
        }
    }
}

impl Display for Metric {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Crates => "crates",
            Self::Files => "Rust files",
            Self::Lines => "Rust lines (non-blank)",
            Self::Dependencies => "dependencies",
            Self::ConfigKeys => "config keys",
            Self::Topics => "topics",
        })
    }
}

pub struct Measure {
    pub kind: Metric,
    pub built: usize,
    pub reference: usize,
    pub only_built: Vec<String>,
    pub only_reference: Vec<String>,
}

impl Measure {
    pub const fn count(kind: Metric, built: usize, reference: usize) -> Self {
        Self {
            kind,
            built,
            reference,
            only_built: Vec::new(),
            only_reference: Vec::new(),
        }
    }

    pub fn names(kind: Metric, built: &BTreeSet<String>, reference: &BTreeSet<String>) -> Self {
        Self {
            kind,
            built: built.len(),
            reference: reference.len(),
            only_built: built.difference(reference).cloned().collect(),
            only_reference: reference.difference(built).cloned().collect(),
        }
    }
}
