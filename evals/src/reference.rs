//! Compares `omnia` builds against a case's reference: a vendored guest with its
//! replay fixtures, or the source's behaviour recorded as HTTP scenarios.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter, Write as _};
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fidelity::{HostCheck, files_under, host_check};

// The reference a case names, located under the repository root.
pub struct Reference {
    dir: PathBuf,
    name: String,
    kind: Kind,
}
impl Reference {
    // The reference `named` relative to `root`, where its tree exists; one
    // the root lacks is reported and left out, since a reference is
    // vendored beside its fixture and may be absent.
    pub fn locate(root: &Path, named: Option<&str>) -> Option<Self> {
        let name = named?;
        let dir = root.join(name);
        if !dir.is_dir() {
            eprintln!("eval: reference `{name}` is not a directory; nothing compared");
            return None;
        }
        let kind = match fs::read_to_string(dir.join(SPEC)) {
            Ok(text) => match Spec::parse(&text) {
                Ok(spec) => Kind::Scenarios(spec),
                Err(why) => {
                    eprintln!("eval: reference `{name}`: {SPEC} {why}; nothing compared");
                    return None;
                }
            },
            Err(_) => Kind::Guest,
        };
        Some(Self {
            dir,
            name: name.to_owned(),
            kind,
        })
    }

    // The built tree at `export` measured against a reference guest, and
    // the reference's fixtures or scenarios driven through the built guest.
    pub fn compare(&self, export: &Path) -> io::Result<Comparison> {
        let built = Shape::read(export)?;
        let (measures, staged) = match &self.kind {
            Kind::Guest => {
                let reference = Shape::read(&self.dir)?;
                (built.against(&reference), self.stage(export, &built)?)
            }
            Kind::Scenarios(spec) => (Vec::new(), self.stage_scenarios(export, &built, spec)?),
        };
        let (oracle, log) = match staged {
            Ok(fixtures) => {
                let compiled = host_check(export, "cargo build", &["--target", "wasm32-wasip3"]);
                if compiled.passed() {
                    let check = host_check(
                        export,
                        "cargo test",
                        &["--test", HARNESS, "--", "--nocapture", "--test-threads=1"],
                    );
                    (Oracle::read(&check, fixtures), check.output)
                } else {
                    (Oracle::read(&compiled, fixtures), compiled.output)
                }
            }
            Err(why) => (Oracle::not_run(why), String::new()),
        };
        Ok(Comparison {
            name: self.name.clone(),
            measures,
            oracle,
            log,
        })
    }

    // Every recorded fixture of the reference, as `<group>/<name>` and its
    // path, the groups being `static` and `replay` under any crate's `data/`.
    fn fixtures(&self) -> io::Result<Vec<(String, PathBuf)>> {
        let mut found = Vec::new();
        let crates = self.dir.join("crates");
        for entry in fs::read_dir(&crates).into_iter().flatten() {
            let data = entry?.path().join("data");
            for group in GROUPS {
                let Ok(entries) = fs::read_dir(data.join(group)) else {
                    continue;
                };
                for entry in entries {
                    let path = entry?.path();
                    if path.extension().is_some_and(|extension| extension == "json")
                        && let Some(stem) = path.file_stem()
                    {
                        found.push((format!("{group}/{}", stem.to_string_lossy()), path));
                    }
                }
            }
        }
        found.sort();
        Ok(found)
    }

    // The harness written into the export: the fixtures copied under
    // `oracle/`, the settings the harness reads, the dev-dependencies it
    // needs, and the test itself; `Err` names why it cannot run there.
    fn stage(&self, export: &Path, built: &Shape) -> io::Result<Result<usize, String>> {
        let fixtures = self.fixtures()?;
        if fixtures.is_empty() {
            return Ok(Err(format!(
                "`{}` holds no fixtures under `crates/*/data/{{static,replay}}/`",
                self.name
            )));
        }
        let manifest = match Manifest::read(export, &[])? {
            Ok(manifest) => manifest,
            Err(why) => return Ok(Err(why)),
        };

        // the fixtures and the settings
        let oracle = export.join("oracle");
        for group in GROUPS {
            fs::create_dir_all(oracle.join(group))?;
        }
        let mut loaded = Vec::with_capacity(fixtures.len());
        for (name, path) in &fixtures {
            fs::copy(path, oracle.join(format!("{name}.json")))?;
            let fixture: Value = serde_json::from_str(&fs::read_to_string(path)?)
                .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))?;
            loaded.push(serde_json::json!({
                "name": name,
                "fixture": fixture,
            }));
        }
        let config = config_seed(&built.config);
        let settings = serde_json::json!({
            "inbound": inbound_candidates(&built.topics, &config),
            "config": config,
            "fixtures": loaded,
        });
        fs::write(oracle.join("oracle.json"), serde_json::to_string_pretty(&settings)?)?;

        manifest.write_harness(export, FIXTURE_HARNESS)?;
        Ok(Ok(fixtures.len()))
    }

    // Every recorded scenario of the reference, as `<group>/<name>` and its
    // JSON, in path order: `scenarios/<group>/<name>.json`.
    fn scenarios(&self) -> io::Result<Vec<(String, Value)>> {
        let mut found = Vec::new();
        for group in fs::read_dir(self.dir.join("scenarios")).into_iter().flatten() {
            let group = group?.path();
            if !group.is_dir() {
                continue;
            }
            let group_name = group.file_name().map(|name| name.to_string_lossy().into_owned());
            for entry in fs::read_dir(&group)? {
                let path = entry?.path();
                if path.extension().is_some_and(|extension| extension == "json")
                    && let Some(stem) = path.file_stem()
                {
                    let scenario: Value = serde_json::from_str(&fs::read_to_string(&path)?)
                        .map_err(|error| {
                            io::Error::other(format!("{}: {error}", path.display()))
                        })?;
                    found.push((
                        format!(
                            "{}/{}",
                            group_name.clone().unwrap_or_default(),
                            stem.to_string_lossy()
                        ),
                        scenario,
                    ));
                }
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(found)
    }

    // The scenario harness written into the export: `oracle/oracle.json`
    // carrying the scenarios, the schema and seeds of the store, the
    // upstream answers, and the configuration, with the dev-dependencies
    // the harness reads and the test itself; `Err` names why it cannot run.
    fn stage_scenarios(
        &self, export: &Path, built: &Shape, spec: &Spec,
    ) -> io::Result<Result<usize, String>> {
        let scenarios = self.scenarios()?;
        if scenarios.is_empty() {
            return Ok(Err(format!(
                "`{}` holds no scenarios under `scenarios/<group>/`",
                self.name
            )));
        }
        for (name, scenario) in &scenarios {
            if let Err(why) = check_scenario(scenario) {
                return Ok(Err(format!("scenario `{name}` {why}")));
            }
        }
        let manifest = match Manifest::read(export, &SCENARIO_DEPENDENCIES)? {
            Ok(manifest) => manifest,
            Err(why) => return Ok(Err(why)),
        };

        // the store's schema and seeds, and the upstream's default answers
        let schema = read_or_empty(&self.dir.join("schema.sql"));
        let mut tables = serde_json::Map::new();
        for entry in fs::read_dir(self.dir.join("seed/tables")).into_iter().flatten() {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "json")
                && let Some(table) = path.file_stem()
            {
                let rows: Value = serde_json::from_str(&fs::read_to_string(&path)?)
                    .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))?;
                tables.insert(table.to_string_lossy().into_owned(), rows);
            }
        }
        let http: Value = match fs::read_to_string(self.dir.join("seed/http.json")) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|error| io::Error::other(format!("seed/http.json: {error}")))?,
            Err(_) => Value::Object(serde_json::Map::new()),
        };

        // the settings
        let oracle = export.join("oracle");
        fs::create_dir_all(&oracle)?;
        let settings = serde_json::json!({
            "config": scenario_config(&spec.config, &spec.auth.token, &built.config),
            "auth": spec.auth,
            "schema": schema,
            "tables": tables,
            "http": http,
            "scenarios": scenarios
                .iter()
                .map(|(name, scenario)| {
                    serde_json::json!({
                        "name": name,
                        "seed": scenario.get("seed").cloned().unwrap_or(Value::Null),
                        "steps": scenario["steps"],
                    })
                })
                .collect::<Vec<Value>>(),
        });
        fs::write(oracle.join("oracle.json"), serde_json::to_string_pretty(&settings)?)?;

        manifest.write_harness(export, SCENARIO_HARNESS)?;
        Ok(Ok(scenarios.len()))
    }
}
pub struct Comparison {
    name: String,
    measures: Vec<Measure>,
    oracle: Oracle,
    log: String,
}

impl Comparison {
    // What `cargo test` printed as the harness ran, the guest's own events
    // among it; empty where the harness could not run.
    pub fn log(&self) -> &str {
        &self.log
    }

    // The one line the card's build findings carry.
    pub fn finding(&self) -> String {
        let measures: Vec<String> = self
            .measures
            .iter()
            .filter(|measure| {
                matches!(measure.name, "crates" | "Rust lines (non-blank)" | "dependencies")
            })
            .map(|measure| {
                let name = if measure.name == "Rust lines (non-blank)" {
                    "Rust lines"
                } else {
                    measure.name
                };
                format!("{name} {} vs {}", measure.built, measure.reference)
            })
            .collect();
        let oracle = format!("reference oracle {}", self.oracle.cell());
        if measures.is_empty() { oracle } else { format!("{oracle}; {}", measures.join(", ")) }
    }
}

impl Display for Comparison {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.measures.is_empty() {
            writeln!(
                f,
                "\n## Reference comparison\n\nAgainst `{}`, the source's behaviour recorded as \
                 scenarios, each driven through the built guest over one fresh store.",
                self.name
            )?;
            return write!(f, "{}", self.oracle);
        }
        writeln!(
            f,
            "\n## Reference comparison\n\nAgainst `{}`, the hand-written guest of the same \
             behaviour; a count is the tree's, a name one side alone spells.\n",
            self.name
        )?;
        writeln!(
            f,
            "| measure | built | reference | only built | only reference |\n| --- | --- | --- | \
             --- | --- |"
        )?;
        for measure in &self.measures {
            writeln!(
                f,
                "| {} | {} | {} | {} | {} |",
                measure.name,
                measure.built,
                measure.reference,
                spelled(&measure.only_built),
                spelled(&measure.only_reference)
            )?;
        }
        write!(f, "{}", self.oracle)
    }
}
enum Kind {
    Guest,
    Scenarios(Spec),
}

// What `oracle.toml` declares over a reference of recorded scenarios: the
// bearer its guarded paths take, and the configuration the scenarios were
// recorded under.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    kind: String,
    auth: Auth,
    #[serde(default)]
    config: BTreeMap<String, String>,
}

impl Spec {
    fn parse(text: &str) -> Result<Self, String> {
        let spec: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        if spec.kind != "http" {
            return Err(format!("declares `kind = \"{}\"`, and `http` is the one kind", spec.kind));
        }
        if !spec.auth.guarded.starts_with('/') {
            return Err("declares a guarded prefix that is no path".to_owned());
        }
        Ok(spec)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Auth {
    header: String,
    token: String,
    guarded: String,
}

// What a scenario must hold to be driven: steps, each one request with its
// expected status or one statement, and every `{name}` a step spells
// captured by an earlier one or one of the harness's own placeholders.
fn check_scenario(scenario: &Value) -> Result<(), String> {
    const PLACEHOLDERS: [&str; 3] = ["uuid", "timestamp", "any"];
    let Some(steps) = scenario["steps"].as_array().filter(|steps| !steps.is_empty()) else {
        return Err("has no `steps`".to_owned());
    };
    for entry in scenario["seed"]["http"].as_array().into_iter().flatten() {
        if entry["path"].as_str().is_none_or(|path| !path.starts_with('/')) {
            return Err("seeds an upstream answer with no `path`".to_owned());
        }
    }
    let mut captured: BTreeSet<String> =
        PLACEHOLDERS.iter().map(|name| (*name).to_owned()).collect();
    for (index, step) in steps.iter().enumerate() {
        let at = index + 1;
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
                let mut spelled = BTreeSet::new();
                placeholders(request, &mut spelled);
                for (name, path) in step["capture"].as_object().into_iter().flatten() {
                    if path.as_str().is_none() {
                        return Err(format!("step {at} captures `{name}` from no path"));
                    }
                    captured.insert(name.clone());
                }
                placeholders(&step["expect"], &mut spelled);
                if let Some(unknown) = spelled.iter().find(|name| !captured.contains(*name)) {
                    return Err(format!(
                        "step {at} spells `{{{unknown}}}`, which no earlier step captures"
                    ));
                }
            }
            (None, Some(sql)) => {
                let Some(sql) = sql.as_str() else {
                    return Err(format!("step {at} has a `sql` that is no string"));
                };
                let mut spelled = BTreeSet::new();
                placeholders(&Value::String(sql.to_owned()), &mut spelled);
                if let Some(unknown) = spelled.iter().find(|name| !captured.contains(*name)) {
                    return Err(format!(
                        "step {at} spells `{{{unknown}}}`, which no earlier step captures"
                    ));
                }
            }
            _ => {
                return Err(format!(
                    "step {at} has one of `request` and `sql`, not both or neither"
                ));
            }
        }
    }
    Ok(())
}

// Every `{name}` the strings of `value` spell, at any depth.
fn placeholders(value: &Value, names: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => {
            let mut rest = text.as_str();
            while let Some(open) = rest.find('{') {
                let Some(close) = rest[open..].find('}') else { break };
                let name = &rest[open + 1..open + close];
                if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    names.insert(name.to_owned());
                }
                rest = &rest[open + close + 1..];
            }
        }
        Value::Array(items) => items.iter().for_each(|item| placeholders(item, names)),
        Value::Object(fields) => fields.values().for_each(|field| placeholders(field, names)),
        _ => {}
    }
}

// The configuration a scenarios reference seeds the guest with: the
// reference's table whole, then every key of the built tree's settings the
// table lacks, by its longest `_`-suffix in the table (`ORDERS_GST_RATE`
// from `GST_RATE`), else by the generic pattern its name holds; a key
// neither reads is left unset so the guest's own reading of it shows.
fn scenario_config(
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
            .cloned()
            .or_else(|| {
                upper.match_indices('_').find_map(|(at, _)| table.get(&upper[at + 1..]).cloned())
            })
            .or_else(|| generic_seed(&upper, token));
        if let Some(value) = value {
            seed.insert(key.clone(), value);
        }
    }
    seed
}

// The value a key of no recorded name is seeded by the pattern its
// upper-cased name holds: an endpoint reaches the harness's upstream, a
// token is the bearer, and a window or a size is a plausible default.
fn generic_seed(upper: &str, token: &str) -> Option<String> {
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
        return Some(token.to_owned());
    }
    PATTERNS
        .iter()
        .find(|(patterns, _)| patterns.iter().any(|pattern| upper.contains(pattern)))
        .map(|(_, value)| (*value).to_owned())
}

const GROUPS: [&str; 2] = ["static", "replay"];

const HARNESS: &str = "reference_oracle";
const HARNESS_SUPPORT: &str = include_str!("../harness/support.rs");
const FIXTURE_HARNESS: &str = include_str!("../harness/fixtures.rs");
const SCENARIO_HARNESS: &str = include_str!("../harness/scenarios.rs");

const SPEC: &str = "oracle.toml";

fn harness_path() -> String {
    format!("tests/{HARNESS}.rs")
}

// The built tree's root manifest as the harness is staged into it: the
// package whose router the harness drives, and the dev-dependencies to
// append for the harness to compile.
struct Manifest {
    path: PathBuf,
    text: String,
    package: String,
    additions: String,
}

impl Manifest {
    // The root manifest read with the additions `extra` and the shared list
    // need; `Err` names why no harness can run over it.
    fn read(export: &Path, extra: &[Dependency]) -> io::Result<Result<Self, String>> {
        let path = export.join("Cargo.toml");
        let text = fs::read_to_string(&path)?;
        let table: toml::Table = text
            .parse()
            .map_err(|error| io::Error::other(format!("the built tree's Cargo.toml: {error}")))?;
        let Some(package) = table
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
        else {
            return Ok(Err("the built tree's root `Cargo.toml` declares no package".to_owned()));
        };
        let additions = match dev_dependency_additions(&table, extra) {
            Ok(additions) => additions,
            Err(why) => return Ok(Err(why)),
        };
        Ok(Ok(Self {
            path,
            text,
            package: package.to_owned(),
            additions,
        }))
    }

    // The harness `source` written as the root package's test, over the
    // dev-dependencies appended to the manifest.
    fn write_harness(&self, export: &Path, source: &str) -> io::Result<()> {
        if !self.additions.is_empty() {
            fs::write(&self.path, format!("{}\n{}", self.text, self.additions))?;
        }
        let crate_name = self.package.replace('-', "_");
        fs::create_dir_all(export.join("oracle"))?;
        fs::write(
            export.join("oracle/support.rs"),
            HARNESS_SUPPORT.replace("__CRATE__", &crate_name),
        )?;
        fs::create_dir_all(export.join("tests"))?;
        fs::write(export.join(harness_path()), source.replace("__CRATE__", &crate_name))
    }
}

// A crate a harness reads: its name, the version taken where the workspace
// pins none, and the features it needs.
struct Dependency {
    name: &'static str,
    version: &'static str,
    features: &'static [&'static str],
}

impl Dependency {
    const fn plain(name: &'static str, version: &'static str) -> Self {
        Self {
            name,
            version,
            features: &[],
        }
    }
}

// What every harness reads.
const SHARED_DEPENDENCIES: [Dependency; 18] = [
    Dependency::plain("anyhow", "1"),
    Dependency::plain("bytes", "1"),
    Dependency::plain("http", "1"),
    Dependency::plain("jiff", "1"),
    Dependency::plain("omnia", "0.38.1"),
    Dependency {
        name: "omnia-test",
        version: "0.38.1",
        features: &["host"],
    },
    Dependency::plain("omnia-wasi-blobstore", "0.38.1"),
    Dependency::plain("omnia-wasi-config", "0.38.1"),
    Dependency::plain("omnia-wasi-docstore", "0.38.1"),
    Dependency::plain("omnia-wasi-http", "0.38.1"),
    Dependency::plain("omnia-wasi-identity", "0.38.1"),
    Dependency::plain("omnia-wasi-keyvalue", "0.38.1"),
    Dependency::plain("omnia-wasi-messaging", "0.38.1"),
    Dependency::plain("omnia-wasi-otel", "0.38.1"),
    Dependency::plain("omnia-wasi-sql", "0.38.1"),
    Dependency::plain("omnia-wasi-vault", "0.38.1"),
    Dependency::plain("omnia-wasi-websocket", "0.38.1"),
    Dependency::plain("serde_json", "1"),
];

// What the scenario harness reads besides: the in-memory database its
// table store runs the guest's statements against, the declared column
// types read back through `column_decltype`, and `now()` registered
// through `functions`.
const SCENARIO_DEPENDENCIES: [Dependency; 1] = [Dependency {
    name: "rusqlite",
    version: "0.43",
    features: &["bundled", "column_decltype", "functions"],
}];

// The TOML the harness's dev-dependencies are appended to the built tree's
// root manifest as, one table per crate the root package depends on under
// no table: the workspace's pin where it carries one, a version otherwise.
// `omnia-sdk` and `tokio` are the layout's own and are never added, since
// their versions and features are the tree's to pin.
fn dev_dependency_additions(
    manifest: &toml::Table, extra: &[Dependency],
) -> Result<String, String> {
    const NATIVE: &str = "target.'cfg(not(target_arch = \"wasm32\"))'.dev-dependencies";

    let present = package_dependency_names(manifest);
    for (required, kind) in [("omnia-sdk", "dependency"), ("tokio", "dev-dependency")] {
        if !present.contains(required) {
            return Err(format!("the built tree's root package has no `{required}` {kind}"));
        }
    }
    let workspace: BTreeSet<&str> = manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(toml::Value::as_table)
        .map_or_default(|table| table.keys().map(String::as_str).collect());
    let mut additions = String::new();
    for dependency in SHARED_DEPENDENCIES.iter().chain(extra) {
        if present.contains(dependency.name) {
            continue;
        }
        let mut entry = if workspace.contains(dependency.name) {
            "workspace = true".to_owned()
        } else {
            format!("version = \"{}\"", dependency.version)
        };
        if !dependency.features.is_empty() {
            let features: Vec<String> =
                dependency.features.iter().map(|feature| format!("\"{feature}\"")).collect();
            let _ = write!(entry, "\nfeatures = [{}]", features.join(", "));
        }
        let _ = write!(additions, "[{NATIVE}.{}]\n{entry}\n\n", dependency.name);
    }
    Ok(additions)
}

// Every crate the manifest's package unconditionally depends on, as a
// non-optional dependency or a dev-dependency, under any target; optional
// dependencies behind inactive features do not serve an integration test.
fn package_dependency_names(manifest: &toml::Table) -> BTreeSet<String> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    names.extend(non_optional_keys(manifest.get("dependencies")));
    names.extend(table_keys(manifest.get("dev-dependencies")));
    for target in manifest.get("target").and_then(toml::Value::as_table).into_iter().flatten() {
        names.extend(non_optional_keys(target.1.get("dependencies")));
        names.extend(table_keys(target.1.get("dev-dependencies")));
    }
    names
}

fn non_optional_keys(value: Option<&toml::Value>) -> BTreeSet<String> {
    value.and_then(toml::Value::as_table).map_or_default(|table| {
        table
            .iter()
            .filter(|(_, entry)| {
                entry.as_table().and_then(|t| t.get("optional")).and_then(toml::Value::as_bool)
                    != Some(true)
            })
            .map(|(name, _)| name.clone())
            .collect()
    })
}

fn table_keys(value: Option<&toml::Value>) -> BTreeSet<String> {
    value.and_then(toml::Value::as_table).map_or_default(|table| table.keys().cloned().collect())
}

// What a guest's tree spells, measured alike on both sides: the crates
// under `crates/`, its Rust files and their non-blank lines, the external
// crates its manifests depend on, and the configuration keys and topic
// suffixes of its `common` crate's catalogs.
struct Shape {
    crates: BTreeSet<String>,
    files: usize,
    lines: usize,
    dependencies: BTreeSet<String>,
    config: BTreeSet<String>,
    topics: BTreeSet<String>,
}

impl Shape {
    // The tree read less what an earlier comparison staged into it, so an
    // export kept and compared again measures the same.
    fn read(root: &Path) -> io::Result<Self> {
        let mut paths = Vec::new();
        files_under(root, root, "target", &mut paths)?;
        paths.retain(|path| !path.starts_with("oracle/") && *path != harness_path());
        paths.sort();

        // the crates and the Rust sources
        let crates = paths
            .iter()
            .filter_map(|path| path.strip_prefix("crates/"))
            .filter_map(|rest| rest.split_once('/'))
            .map(|(name, _)| name.to_owned())
            .collect();
        let rust: Vec<&String> = paths
            .iter()
            .filter(|path| {
                Path::new(path)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("rs"))
            })
            .collect();
        let mut lines = 0;
        for path in &rust {
            lines += fs::read_to_string(root.join(path))?
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count();
        }

        // the dependencies, less the tree's own packages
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

        // the settings: the catalog where a tree keeps one, the per-part
        // constants spelled as their own names, and the keys of each part's
        // settings struct
        let common = root.join("crates/common/src");
        let mut config = str_consts(&read_or_empty(&common.join("config.rs")));
        for path in rust.iter().filter(|path| path.starts_with("crates/")) {
            let text = fs::read_to_string(root.join(path))?;
            config.extend(setting_consts(&text));
            config.extend(setting_fields(&text));
        }

        // the topic table, wherever the tree's shape keeps it
        let mut topics = str_consts(&read_or_empty(&common.join("topic.rs")));
        if topics.is_empty() {
            topics = str_consts(&read_or_empty(&common.join("routes/topic.rs")));
        }
        if topics.is_empty() {
            topics = str_consts(&module_block(&read_or_empty(&common.join("routes.rs")), "topic"));
        }

        Ok(Self {
            crates,
            files: rust.len(),
            lines,
            dependencies,
            config,
            topics,
        })
    }

    // Each measure of this tree beside the reference guest's.
    fn against(&self, reference: &Self) -> Vec<Measure> {
        vec![
            Measure::names("crates", &self.crates, &reference.crates),
            Measure::count("Rust files", self.files, reference.files),
            Measure::count("Rust lines (non-blank)", self.lines, reference.lines),
            Measure::names("dependencies", &self.dependencies, &reference.dependencies),
            Measure::names("config keys", &self.config, &reference.config),
            Measure::names("topics", &self.topics, &reference.topics),
        ]
    }
}

fn read_or_empty(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

// The crates a manifest depends on at run time: its `[dependencies]`, the
// workspace's, and every target's.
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

// The string literal of every `const NAME: &str = "..."` line of `text`.
fn str_consts(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter(|line| line.contains("const ") && line.contains("&str"))
        .filter_map(|line| line.split_once("= \""))
        .filter_map(|(_, rest)| rest.split_once('"'))
        .map(|(literal, _)| literal.to_owned())
        .collect()
}

// The name of every `const NAME: &str = "NAME";` line of `text`: a setting
// as a part declares it, its value its own name.
fn setting_consts(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| line.split_once("const "))
        .filter_map(|(_, rest)| rest.split_once(':'))
        .filter_map(|(name, rest)| {
            let literal = rest.split_once("= \"")?.1.split_once('"')?.0;
            (literal == name.trim()).then(|| literal.to_owned())
        })
        .collect()
}

// The key of every field of a `#[derive(.., Settings)]` struct of `text`,
// as the derive reads it: the field's name upper-cased behind the struct's
// `#[setting(prefix = "..")]`, or the field's own `#[setting(key = "..")]`.
fn setting_fields(text: &str) -> BTreeSet<String> {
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

// The string a `#[setting(<name> = "..")]` attribute in `text` spells.
fn setting_attribute(text: &str, name: &str) -> Option<String> {
    let lead = format!("{name} = \"");
    let at = text.find(&lead)? + lead.len();
    text[at..].split_once('"').map(|(value, _)| value.to_owned())
}

// The body of `mod <name> { ... }` in `text`, braces balanced; empty where
// the text declares no such module.
fn module_block(text: &str, name: &str) -> String {
    let Some(start) = text.find(&format!("mod {name}")) else {
        return String::new();
    };
    let Some(open) = text[start..].find('{') else {
        return String::new();
    };
    let body = &text[start + open + 1..];
    let mut depth = 1usize;
    for (offset, c) in body.char_indices() {
        match c {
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

// Every outbound URL the fixtures record is relative to this base; every
// endpoint the guest reads from its configuration is seeded to it.
const BASE_URL: &str = "http://api.test";

// The configuration the fixtures were recorded under: the reference's keys
// and the TypeScript source's, then every key of the built tree's catalog a
// pattern reads a value into, so a guest that spelled its own keys still
// finds its endpoints, identity, and window set.
fn config_seed(keys: &BTreeSet<String>) -> BTreeMap<String, String> {
    const FIXED: [(&str, &str); 11] = [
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
    ];
    let mut seed: BTreeMap<String, String> =
        FIXED.into_iter().map(|(key, value)| (key.to_owned(), value.to_owned())).collect();
    seed.insert("MIN_MESSAGE_DELAY_IN_SECONDS".to_owned(), "-30".to_owned());
    for key in keys {
        if !seed.contains_key(key)
            && let Some(value) = seed_for(key)
        {
            seed.insert(key.clone(), value.to_owned());
        }
    }
    seed
}

// The value a configuration key is seeded by its spelling: the first
// pattern its upper-cased name holds decides, a key no pattern reads left
// unset so the guest's own reading of a missing key shows.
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

// The topics the built guest may consume a fixture's message under, the
// likeliest first: every topic constant of its table and every topic its
// configuration was seeded with, bare and under the `dev-` prefix the
// layout's `topic_for` puts, then the TypeScript source's defaults.
fn inbound_candidates(topics: &BTreeSet<String>, config: &BTreeMap<String, String>) -> Vec<String> {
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
    // the consumer's topic names the source before the destination
    let (train, rest): (Vec<String>, Vec<String>) = candidates
        .into_iter()
        .partition(|topic| topic.contains("train") && !topic.contains("position"));
    train.into_iter().chain(rest).collect()
}

// The built tree beside the reference: each measure on both sides, what
// the oracle found, and everything the harness printed as it ran.

// One measure on both sides: its count on each, and the names one side
// alone spells where the measure is of names.
struct Measure {
    name: &'static str,
    built: usize,
    reference: usize,
    only_built: Vec<String>,
    only_reference: Vec<String>,
}

impl Measure {
    const fn count(name: &'static str, built: usize, reference: usize) -> Self {
        Self {
            name,
            built,
            reference,
            only_built: Vec::new(),
            only_reference: Vec::new(),
        }
    }

    fn names(name: &'static str, built: &BTreeSet<String>, reference: &BTreeSet<String>) -> Self {
        Self {
            name,
            built: built.len(),
            reference: reference.len(),
            only_built: built.difference(reference).cloned().collect(),
            only_reference: reference.difference(built).cloned().collect(),
        }
    }
}

fn spelled(names: &[String]) -> String {
    let spelled: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    spelled.join(", ")
}

// What the harness answered: each fixture's or scenario's outcome, the topic
// the guest consumed the messages under, the topics it published to, the
// table paths a fixture read that another fixture's recording answered, or
// why it ran nothing.
struct Oracle {
    outcomes: Vec<Outcome>,
    // `scenarios` where the harness drove recorded requests, else fixtures
    kind: Option<String>,
    inbound: Option<String>,
    outbound: Vec<String>,
    shared: Vec<String>,
    note: Option<String>,
}

impl Oracle {
    const fn not_run(why: String) -> Self {
        Self {
            outcomes: Vec::new(),
            kind: None,
            inbound: None,
            outbound: Vec::new(),
            shared: Vec::new(),
            note: Some(why),
        }
    }

    // The harness's answer read from what `cargo test` printed; a run that
    // printed no outcome and named no cause, a compile failure, is noted
    // with the check's tail.
    fn read(check: &HostCheck, fixtures: usize) -> Self {
        let mut oracle = Self::parse(&check.output);
        if oracle.outcomes.is_empty() && oracle.note.is_none() {
            let exit =
                check.exit.map_or_else(|| "killed".to_owned(), |code| format!("exit {code}"));
            let tail = check.note.lines().last().unwrap_or("").trim();
            oracle.note = Some(format!("the harness answered nothing ({exit}): {tail}"));
        } else if oracle.outcomes.len() < fixtures && oracle.note.is_none() {
            oracle.note = Some(format!(
                "the harness answered {} of {fixtures} fixtures",
                oracle.outcomes.len()
            ));
        }
        oracle
    }

    // The lines the harness prints: `oracle <fixture> | <expected> | pass`,
    // `oracle <fixture> | <expected> | fail: <reason>; <reason>`,
    // `oracle-kind scenarios`, `oracle-inbound <topic>`,
    // `oracle-outbound <topic>, <topic>`, `oracle-shared <path>, <path>`,
    // and `oracle-none <why>`.
    fn parse(output: &str) -> Self {
        let mut oracle = Self {
            outcomes: Vec::new(),
            kind: None,
            inbound: None,
            outbound: Vec::new(),
            shared: Vec::new(),
            note: None,
        };
        for line in output.lines().map(str::trim) {
            if let Some(rest) = marked(line, "oracle-kind ") {
                oracle.kind = Some(rest.to_owned());
            } else if let Some(rest) = marked(line, "oracle-inbound ") {
                oracle.inbound = Some(rest.to_owned());
            } else if let Some(rest) = marked(line, "oracle-outbound ") {
                oracle.outbound =
                    rest.split(", ").filter(|topic| !topic.is_empty()).map(str::to_owned).collect();
            } else if let Some(rest) = marked(line, "oracle-shared ") {
                oracle.shared =
                    rest.split(", ").filter(|path| !path.is_empty()).map(str::to_owned).collect();
            } else if let Some(rest) = marked(line, "oracle-none ") {
                oracle.note = Some(rest.to_owned());
            } else if let Some(rest) = marked(line, "oracle ") {
                let mut parts = rest.splitn(3, " | ");
                let (Some(fixture), Some(expected), Some(verdict)) =
                    (parts.next(), parts.next(), parts.next())
                else {
                    continue;
                };
                let reasons = verdict.strip_prefix("fail: ").map_or_else(Vec::new, |reasons| {
                    reasons.split("; ").map(str::to_owned).collect()
                });
                oracle.outcomes.push(Outcome {
                    fixture: fixture.to_owned(),
                    expected: expected.to_owned(),
                    reasons,
                });
            }
        }
        oracle
    }

    fn passed(&self) -> usize {
        self.outcomes.iter().filter(|outcome| outcome.reasons.is_empty()).count()
    }

    // The passes over the total per group, in the groups' order.
    fn groups(&self) -> Vec<(String, usize, usize)> {
        let mut groups: Vec<(String, usize, usize)> = Vec::new();
        for outcome in &self.outcomes {
            let group = outcome.fixture.split('/').next().unwrap_or("");
            let index = groups.iter().position(|(name, _, _)| name == group).unwrap_or_else(|| {
                groups.push((group.to_owned(), 0, 0));
                groups.len() - 1
            });
            groups[index].1 += usize::from(outcome.reasons.is_empty());
            groups[index].2 += 1;
        }
        groups
    }

    // The passes over the total, `not run` where the harness answered
    // nothing.
    fn cell(&self) -> String {
        if self.outcomes.is_empty() {
            return "not run".to_owned();
        }
        format!("{}/{}", self.passed(), self.outcomes.len())
    }
}

impl Display for Oracle {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(f, "\n### Oracle\n")?;
        if self.outcomes.is_empty() {
            return writeln!(
                f,
                "- not run: {}",
                self.note.as_deref().unwrap_or("the reference records no fixtures")
            );
        }
        let groups: Vec<String> = self
            .groups()
            .into_iter()
            .map(|(group, passed, total)| format!("{passed}/{total} {group}"))
            .collect();
        let scenarios = self.kind.as_deref() == Some("scenarios");
        if scenarios {
            writeln!(
                f,
                "- {}/{} scenarios pass: {}.",
                self.passed(),
                self.outcomes.len(),
                groups.join(", ")
            )?;
        } else {
            let inbound = self.inbound.as_deref().unwrap_or("none");
            let outbound = if self.outbound.is_empty() {
                "nothing".to_owned()
            } else {
                spelled(&self.outbound)
            };
            writeln!(
                f,
                "- {}/{} fixtures pass: {}; consumed under `{inbound}`, published to {outbound}.",
                self.passed(),
                self.outcomes.len(),
                groups.join(", ")
            )?;
        }
        if let Some(note) = &self.note {
            writeln!(f, "- {note}")?;
        }
        if !self.shared.is_empty() {
            writeln!(
                f,
                "- {} answered from another fixture's recording where the fixture driven \
                 recorded no such read: a table read cache-aside on a miss.",
                spelled(&self.shared)
            )?;
        }
        if scenarios {
            writeln!(f, "\n| scenario | steps | outcome |\n| --- | --- | --- |")?;
        } else {
            writeln!(f, "\n| fixture | recorded | outcome |\n| --- | --- | --- |")?;
        }
        for outcome in &self.outcomes {
            let verdict = if outcome.reasons.is_empty() {
                "pass".to_owned()
            } else {
                format!("fail: {}", outcome.reasons.join("; "))
            };
            writeln!(f, "| `{}` | {} | {verdict} |", outcome.fixture, outcome.expected)?;
        }
        Ok(())
    }
}

// The text after `marker` where the line opens with it, or where the test
// runner's `test <name> ... ` opened the line the harness printed first.
fn marked<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.strip_prefix(marker)
        .or_else(|| line.split_once("... ").and_then(|(_, rest)| rest.strip_prefix(marker)))
}

// One fixture or scenario driven through the guest: what it recorded, and
// every way the guest's answer differed, none for a pass.
struct Outcome {
    fixture: String,
    expected: String,
    reasons: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_output() {
        let output = "\
   Compiling guest v0.1.0
test reference_fixtures ... oracle-inbound dev-realtime-train.v1
oracle static/0001 | 2 events | pass
oracle static/0006 | a refusal | fail: published 2 events where a refusal was recorded
oracle replay/0304 | 4 events | fail: refused: config key `X` is not set; published 0 events, 4 recorded
oracle-outbound dev-realtime-train-positions.v1
test reference_fixtures ... ok
";
        let oracle = Oracle::parse(output);
        assert_eq!(oracle.inbound.as_deref(), Some("dev-realtime-train.v1"));
        assert_eq!(oracle.outbound, ["dev-realtime-train-positions.v1"]);
        assert_eq!(oracle.passed(), 1);
        assert_eq!(oracle.cell(), "1/3");
        assert_eq!(oracle.groups(), [("static".to_owned(), 1, 2), ("replay".to_owned(), 0, 1)]);
        assert_eq!(oracle.outcomes[2].reasons.len(), 2);
        assert_eq!(oracle.outcomes[1].expected, "a refusal");
        let text = oracle.to_string();
        assert!(text.contains("- 1/3 fixtures pass: 1/2 static, 0/1 replay"), "{text}");
        assert!(text.contains("| `static/0006` | a refusal | fail: published 2 events"), "{text}");

        let output = "\
        oracle-inbound dev-orders.v1
        oracle static/0001 | 2 events | fail: published 0 events, 2 recorded; logged: WARN orders::inbound: rates missing route=12
        oracle replay/4247 | 0 events | pass
        oracle-outbound dev-order-positions.v1
        oracle-shared /stops, /routes?all=true
        ";
        let oracle = Oracle::parse(output);
        assert_eq!(oracle.shared, ["/stops", "/routes?all=true"]);
        assert_eq!(
            oracle.outcomes[0].reasons[1],
            "logged: WARN orders::inbound: rates missing route=12"
        );
        let text = oracle.to_string();
        assert!(
            text.contains("- `/stops`, `/routes?all=true` answered from another fixture's"),
            "{text}"
        );
        assert_eq!(Oracle::parse("oracle-outbound \n").shared, Vec::<String>::new());

        let oracle = Oracle::parse("oracle-none no inbound topic consumed among: dev-a, a\n");
        assert_eq!(oracle.cell(), "not run");
        assert!(
            oracle.to_string().contains("- not run: no inbound topic consumed among: dev-a, a")
        );

        let check = HostCheck {
            name: "cargo test",
            exit: Some(101),
            output: "error[E0433]: failed to resolve\n".to_owned(),
            note: "error[E0433]: failed to resolve".to_owned(),
        };
        let oracle = Oracle::read(&check, 22);
        assert_eq!(
            oracle.note.as_deref(),
            Some("the harness answered nothing (exit 101): error[E0433]: failed to resolve")
        );
        assert_eq!(oracle.cell(), "not run");

        let output = "\
        oracle-kind scenarios
        oracle orders/place-standard | 2 steps to 201 | pass
        oracle orders/cancel-shipped | 4 steps to 409 | fail: step 3 of 4: status 200, 409 expected (answered {}); sql: no such column: foo in `SELECT foo`
        oracle start/missing-bearer | 1 steps to 401 | fail: step 1 of 1: status 201, 401 expected
        ";
        let oracle = Oracle::parse(output);
        assert_eq!(oracle.kind.as_deref(), Some("scenarios"));
        assert_eq!(oracle.cell(), "1/3");
        assert_eq!(oracle.groups(), [("orders".to_owned(), 1, 2), ("start".to_owned(), 0, 1)]);
        assert_eq!(oracle.outcomes[1].reasons.len(), 2);
        let text = oracle.to_string();
        assert!(text.contains("- 1/3 scenarios pass: 1/2 orders, 0/1 start."), "{text}");
        assert!(text.contains("| scenario | steps | outcome |"), "{text}");
        assert!(!text.contains("consumed under"), "{text}");
    }

    #[test]
    fn config_and_topics() {
        let text = "pub const ENV: &str = \"ENV\";\n/// doc\npub const URL: &str = \"BLOCK_MGT_URL\";\npub const N: u32 = 3;\n";
        let consts = str_consts(text);
        assert_eq!(consts.into_iter().collect::<Vec<_>>(), ["BLOCK_MGT_URL", "ENV"]);

        let text = "// Where the upstream answers.\npub(crate) const RATES_URL: &str = \"RATES_URL\";\npub(crate) const ORDERS: &str = \"/orders\";\nconst TTL: u64 = 600;\npub const KEY: &str = \"orders/rates\";\n";
        let consts = setting_consts(text);
        assert_eq!(consts.into_iter().collect::<Vec<_>>(), ["RATES_URL"]);

        let text = "// The settings the part reads: `ORDERS_RATE_URL`, `ORDERS_TYPE`.\n\
                            #[derive(Debug, Settings)]\n#[setting(prefix = \"ORDERS_\")]\n\
                            pub(crate) struct PlacingSettings {\n    // Where the rates are: the upstream.\n    \
                            rate_url: String,\n    #[setting(key = \"ORDERS_TYPE\")]\n    type_: String,\n    \
                            ttl_secs: u64,\n}\n\n#[derive(Debug, Deserialize)]\npub struct Order {\n    \
                            pub id: String,\n}\n\n#[derive(Settings)]\nstruct Probe {\n    pub(crate) \
                            deadline_ms: u64,\n}\n";
        let keys = setting_fields(text);
        assert_eq!(
            keys.into_iter().collect::<Vec<_>>(),
            ["DEADLINE_MS", "ORDERS_RATE_URL", "ORDERS_TTL_SECS", "ORDERS_TYPE"]
        );

        let text = "pub mod http {}\n\npub mod topic {\n    pub const TRAIN: &str = \"realtime-train.v1\";\n    pub mod inner { pub const X: &str = \"x\"; }\n}\npub const OUT: &str = \"outside\";\n";
        let topics = str_consts(&module_block(text, "topic"));
        assert_eq!(topics.into_iter().collect::<Vec<_>>(), ["realtime-train.v1", "x"]);
        assert_eq!(module_block(text, "absent"), "");

        let keys: BTreeSet<String> = [
            "ENV",
            "GTFS_URL",
            "BLOCK_MGT_IDENTITY",
            "STATION_FILTER",
            "UNRELATED",
            "KAFKA_SOURCE_TOPIC",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let seed = config_seed(&keys);
        assert_eq!(seed["ENV"], "dev");
        assert_eq!(seed["GTFS_URL"], BASE_URL);
        assert_eq!(seed["BLOCK_MGT_IDENTITY"], "block-mgt");
        assert_eq!(seed["STATION_FILTER"], "0,19,40");
        assert_eq!(seed["KAFKA_SOURCE_TOPIC"], "realtime-train.v1");
        assert_eq!(seed["MIN_MESSAGE_DELAY_IN_SECONDS"], "-30");
        assert!(!seed.contains_key("UNRELATED"));

        let topics: BTreeSet<String> = ["realtime-train-positions.v1", "realtime-train.v1"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let config = config_seed(&BTreeSet::new());
        let candidates = inbound_candidates(&topics, &config);
        assert_eq!(candidates[0], "dev-realtime-train.v1");
        assert_eq!(candidates[1], "realtime-train.v1");
        assert!(candidates.contains(&"dev-realtime-train-positions.v1".to_owned()));
        let distinct: BTreeSet<&String> = candidates.iter().collect();
        assert_eq!(distinct.len(), candidates.len());

        let table: BTreeMap<String, String> = [
            ("GST_RATE", "0.15"),
            ("SHIPPING_API_URL", "http://api.test"),
            ("API_TOKENS", "test-token"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
        let keys: BTreeSet<String> = [
            "ORDERS_GST_RATE",
            "RATES_SHIPPING_API_URL",
            "START_API_TOKENS",
            "ORDERS_CACHE_TTL_SECONDS",
            "HEALTH_DEADLINE_MS",
            "START_BEARER_TOKEN",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let seed = scenario_config(&table, "test-token", &keys);
        assert_eq!(seed["GST_RATE"], "0.15");
        assert_eq!(seed["ORDERS_GST_RATE"], "0.15");
        assert_eq!(seed["RATES_SHIPPING_API_URL"], "http://api.test");
        assert_eq!(seed["START_API_TOKENS"], "test-token");
        assert_eq!(seed["ORDERS_CACHE_TTL_SECONDS"], "60");
        assert_eq!(seed["START_BEARER_TOKEN"], "test-token");
        assert!(!seed.contains_key("HEALTH_DEADLINE_MS"));
    }

    // A prefixed struct's fields read under its prefix, a field's own key
    // over it, an unprefixed struct's bare; a struct deriving no `Settings`
    // and a field comment spelling a colon add nothing.

    #[test]
    fn dev_dependencies() {
        let manifest: toml::Table = "\
[package]
name = \"guest\"
[dependencies]
omnia-sdk.workspace = true
[workspace.dependencies]
jiff = { version = \"1\", features = [\"serde\"] }
omnia = \"0.38.1\"
omnia-sdk = \"0.38.1\"
omnia-test = \"0.38.1\"
serde_json = \"1\"
[target.'cfg(not(target_arch = \"wasm32\"))'.dependencies]
omnia = { workspace = true, optional = true }
[target.'cfg(not(target_arch = \"wasm32\"))'.dev-dependencies]
tokio = { workspace = true }
serde_json.workspace = true
"
        .parse()
        .unwrap();
        let additions = dev_dependency_additions(&manifest, &[]).unwrap();
        assert!(additions.contains(".dev-dependencies.jiff]\nworkspace = true"), "{additions}");
        assert!(
            additions.contains(".dev-dependencies.omnia]\nworkspace = true"),
            "optional target dependency is added as non-optional dev-dependency: {additions}"
        );
        assert!(
            additions
                .contains(".dev-dependencies.omnia-test]\nworkspace = true\nfeatures = [\"host\"]"),
            "{additions}"
        );
        assert!(
            additions.contains(".dev-dependencies.omnia-wasi-sql]\nversion = \"0.38.1\""),
            "{additions}"
        );
        assert!(!additions.contains("serde_json"), "{additions}");
        assert!(!additions.contains("rusqlite"), "{additions}");
        let appended: toml::Table =
            format!("{}\n{additions}", toml::to_string(&manifest).unwrap()).parse().unwrap();
        assert_eq!(package_dependency_names(&appended).len(), 20);
        assert!(dev_dependency_additions(&appended, &[]).unwrap().is_empty(), "added once");

        // the scenario harness adds its database with the features it reads
        let scenario = dev_dependency_additions(&manifest, &SCENARIO_DEPENDENCIES).unwrap();
        assert!(
            scenario.contains(
                ".dev-dependencies.rusqlite]\nversion = \"0.43\"\nfeatures = [\"bundled\", \
                 \"column_decltype\", \"functions\"]\n"
            ),
            "{scenario}"
        );

        // a crate the package unconditionally depends on already serves its tests
        let depending: toml::Table = "\
[package]
name = \"guest\"
[dependencies]
anyhow = \"1\"
omnia-sdk = \"0.38.1\"
[dev-dependencies]
tokio = \"1\"
"
        .parse()
        .unwrap();
        assert!(!dev_dependency_additions(&depending, &[]).unwrap().contains("anyhow"));

        let bare: toml::Table = "[package]\nname = \"guest\"\n".parse().unwrap();
        assert_eq!(
            dev_dependency_additions(&bare, &[]).unwrap_err(),
            "the built tree's root package has no `omnia-sdk` dependency"
        );
    }

    #[test]
    fn oracle_spec() {
        let spec = Spec::parse(
            "kind = \"http\"\n[auth]\nheader = \"authorization\"\ntoken = \"t\"\nguarded = \
             \"/api\"\n[config]\nGST_RATE = \"0.15\"\n",
        )
        .unwrap();
        assert_eq!(spec.auth.guarded, "/api");
        assert_eq!(spec.config["GST_RATE"], "0.15");
        let kind = Spec::parse(
            "kind = \"grpc\"\n[auth]\nheader = \"a\"\ntoken = \"t\"\nguarded = \"/\"\n",
        )
        .unwrap_err();
        assert!(kind.contains("`http` is the one kind"), "{kind}");
        let guarded = Spec::parse(
            "kind = \"http\"\n[auth]\nheader = \"a\"\ntoken = \"t\"\nguarded = \"api\"\n",
        )
        .unwrap_err();
        assert!(guarded.contains("no path"), "{guarded}");
        Spec::parse("kind = \"http\"\nextra = 1\n").unwrap_err();
    }

    #[test]
    fn scenario_schema() {
        let sound = serde_json::json!({
            "seed": { "http": [{ "path": "/rates", "query": { "zone": "z" } }] },
            "steps": [
                {
                    "request": { "method": "POST", "path": "/api/orders", "body": { "n": 1 } },
                    "capture": { "order": "id" },
                    "expect": { "status": 201, "headers": { "location": "/api/orders/{order}" },
                                "body": { "id": "{uuid}", "createdAt": "{timestamp}" } }
                },
                { "sql": "UPDATE orders SET state = 'paid' WHERE id = '{order}'" },
                { "request": { "method": "GET", "path": "/api/orders/{order}" },
                  "expect": { "status": 200, "body": { "total": "{any}" } } }
            ]
        });
        check_scenario(&sound).unwrap();

        let unknown = serde_json::json!({
            "steps": [{ "request": { "method": "GET", "path": "/api/orders/{order}" },
                        "expect": { "status": 200 } }]
        });
        assert_eq!(
            check_scenario(&unknown).unwrap_err(),
            "step 1 spells `{order}`, which no earlier step captures"
        );
        let both = serde_json::json!({
            "steps": [{ "request": { "method": "GET", "path": "/" }, "sql": "SELECT 1",
                        "expect": { "status": 200 } }]
        });
        assert!(check_scenario(&both).unwrap_err().contains("not both or neither"));
        let status = serde_json::json!({
            "steps": [{ "request": { "method": "GET", "path": "/" }, "expect": {} }]
        });
        assert_eq!(check_scenario(&status).unwrap_err(), "step 1 has no `expect.status`");
        let empty = serde_json::json!({ "steps": [] });
        assert_eq!(check_scenario(&empty).unwrap_err(), "has no `steps`");
        let seed = serde_json::json!({
            "seed": { "http": [{ "query": {} }] },
            "steps": [{ "request": { "method": "GET", "path": "/" }, "expect": { "status": 200 } }]
        });
        assert!(check_scenario(&seed).unwrap_err().contains("no `path`"));
    }

    // The table's own keys stand; a built key the table lacks takes the
    // value of its longest suffix in the table, else the pattern seed, and
    // is left unset where neither reads it.

    #[test]
    fn comparison_summary() {
        let comparison = Comparison {
            name: "evals/cases/express-orders/oracle".to_owned(),
            measures: Vec::new(),
            oracle: Oracle::parse(
                "oracle-kind scenarios\noracle orders/place-standard | 2 steps to 201 | pass\n",
            ),
            log: String::new(),
        };
        assert_eq!(comparison.finding(), "reference oracle 1/1");
        let text = comparison.to_string();
        assert!(text.contains("recorded as scenarios"), "{text}");
        assert!(!text.contains("| measure |"), "{text}");

        let built: BTreeSet<String> =
            ["common", "train-update"].into_iter().map(str::to_owned).collect();
        let reference: BTreeSet<String> =
            ["common", "position-adapter"].into_iter().map(str::to_owned).collect();
        let comparison = Comparison {
            name: "evals/cases/train/reference".to_owned(),
            measures: vec![
                Measure::names("crates", &built, &reference),
                Measure::count("Rust lines (non-blank)", 900, 1200),
                Measure::names("dependencies", &built, &built),
            ],
            oracle: Oracle::parse("oracle static/0001 | 2 events | pass\n"),
            log: String::new(),
        };
        assert_eq!(
            comparison.finding(),
            "reference oracle 1/1; crates 2 vs 2, Rust lines 900 vs 1200, dependencies 2 vs 2"
        );
        let text = comparison.to_string();
        assert!(
            text.contains("| crates | 2 | 2 | `train-update` | `position-adapter` |"),
            "{text}"
        );
        assert!(text.contains("| Rust lines (non-blank) | 900 | 1200 |  |  |"), "{text}");
    }
}
