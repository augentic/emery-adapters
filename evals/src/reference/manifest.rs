//! Root `Cargo.toml` dev-dependency additions and oracle harness staging.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{fs, io};

pub const HARNESS: &str = "reference_oracle";
pub const HARNESS_PATH: &str = "tests/reference_oracle.rs";

const HARNESS_GUEST: &str = include_str!("../../harness/guest.rs");
const HARNESS_SUPPORT: &str = include_str!("../../harness/support.rs");
const FIXTURE_HARNESS: &str = include_str!("../../harness/fixtures.rs");
const SCENARIO_HARNESS: &str = include_str!("../../harness/scenarios.rs");

#[derive(Clone, Copy)]
pub enum HarnessKind {
    Fixtures,
    Scenarios,
}

pub enum StageError {
    Io(io::Error),
    Unstaged(String),
}

impl StageError {
    pub fn unstaged(why: impl Into<String>) -> Self {
        Self::Unstaged(why.into())
    }
}

impl From<io::Error> for StageError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub struct Manifest {
    path: PathBuf,
    text: String,
    package: String,
    additions: String,
    kind: HarnessKind,
}

impl Manifest {
    pub fn read(export: &Path, kind: HarnessKind) -> Result<Self, StageError> {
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
            return Err(StageError::unstaged(
                "the built tree's root `Cargo.toml` declares no package",
            ));
        };
        let additions = dev_dependency_additions(&table, kind).map_err(StageError::unstaged)?;
        Ok(Self {
            path,
            text,
            package: package.to_owned(),
            additions,
            kind,
        })
    }

    pub fn write_harness(&self, export: &Path) -> io::Result<()> {
        if !self.additions.is_empty() {
            fs::write(&self.path, format!("{}\n{}", self.text, self.additions))?;
        }
        let crate_name = self.package.replace('-', "_");
        fs::create_dir_all(export.join("oracle"))?;
        fs::write(export.join("oracle/guest.rs"), HARNESS_GUEST)?;
        fs::write(
            export.join("oracle/support.rs"),
            HARNESS_SUPPORT.replace("__CRATE__", &crate_name),
        )?;
        let source = match self.kind {
            HarnessKind::Fixtures => FIXTURE_HARNESS,
            HarnessKind::Scenarios => SCENARIO_HARNESS,
        };
        fs::create_dir_all(export.join("tests"))?;
        fs::write(export.join(HARNESS_PATH), source.replace("__CRATE__", &crate_name))
    }
}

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

const OMNIA_VERSION: &str = "0.40.0";

const SHARED_DEPENDENCIES: [Dependency; 18] = [
    Dependency::plain("anyhow", "1"),
    Dependency::plain("bytes", "1"),
    Dependency::plain("http", "1"),
    Dependency::plain("jiff", "1"),
    Dependency::plain("omnia", OMNIA_VERSION),
    Dependency {
        name: "omnia-test",
        version: OMNIA_VERSION,
        features: &["host"],
    },
    Dependency::plain("omnia-wasi-blobstore", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-config", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-docstore", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-http", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-identity", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-keyvalue", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-messaging", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-otel", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-sql", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-vault", OMNIA_VERSION),
    Dependency::plain("omnia-wasi-websocket", OMNIA_VERSION),
    Dependency::plain("serde_json", "1"),
];

const SCENARIO_DEPENDENCIES: [Dependency; 1] = [Dependency {
    name: "rusqlite",
    version: "0.44",
    features: &["bundled", "column_decltype", "functions"],
}];

// `omnia-sdk` and `tokio` belong to the guest layout and are required rather
// than appended, keeping the tree's own versions and feature flags intact.
pub fn dev_dependency_additions(
    manifest: &toml::Table, kind: HarnessKind,
) -> Result<String, String> {
    const NATIVE: &str = "target.'cfg(not(target_arch = \"wasm32\"))'.dev-dependencies";

    let present = package_dependency_names(manifest);
    for (required, section) in [("omnia-sdk", "dependency"), ("tokio", "dev-dependency")] {
        if !present.contains(required) {
            return Err(format!("the built tree's root package has no `{required}` {section}"));
        }
    }
    let workspace: BTreeSet<&str> = manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(toml::Value::as_table)
        .map_or_default(|table| table.keys().map(String::as_str).collect());
    let extra: &[Dependency] = match kind {
        HarnessKind::Fixtures => &[],
        HarnessKind::Scenarios => &SCENARIO_DEPENDENCIES,
    };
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

// Optional dependencies behind inactive features do not serve an integration test.
pub fn package_dependency_names(manifest: &toml::Table) -> BTreeSet<String> {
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
                entry.as_table().and_then(|dep| dep.get("optional")).and_then(toml::Value::as_bool)
                    != Some(true)
            })
            .map(|(name, _)| name.clone())
            .collect()
    })
}

pub fn table_keys(value: Option<&toml::Value>) -> BTreeSet<String> {
    value.and_then(toml::Value::as_table).map_or_default(|table| table.keys().cloned().collect())
}
