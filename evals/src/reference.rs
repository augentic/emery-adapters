//! Compares `omnia` builds against a case's reference: a vendored guest with its
//! replay fixtures, or the source's behaviour recorded as HTTP scenarios.

pub mod manifest;
pub mod oracle;
pub mod shape;
pub mod spec;

use std::collections::BTreeMap;
use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use self::manifest::{HARNESS, HarnessKind, Manifest, StageError};
use self::oracle::Oracle;
use self::shape::{Measure, Shape, config_seed, inbound_candidates, read_or_empty};
use self::spec::{Auth, SPEC, Spec, check_scenario};
use crate::fidelity::host_check;

const GROUPS: [&str; 2] = ["static", "replay"];

pub struct Reference {
    dir: PathBuf,
    name: String,
    kind: Kind,
}

impl Reference {
    // Missing reference directories are skipped with a warning because
    // vendored references are optional alongside a case's fixture.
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

    pub fn compare(&self, root: &Path, export: &Path) -> io::Result<Comparison> {
        let built = Shape::read(export)?;
        let (measures, staged) = match &self.kind {
            Kind::Guest => {
                let reference = Shape::read(&self.dir)?;
                (built.against(&reference), self.stage(export, &built))
            }
            Kind::Scenarios(spec) => (Vec::new(), self.stage_scenarios(export, &built, spec)),
        };
        let (oracle, log) = match staged {
            Ok(fixtures) => {
                let compiled =
                    host_check(root, export, "cargo build", &["--target", "wasm32-wasip3"]);
                if compiled.passed() {
                    let check = host_check(
                        root,
                        export,
                        "cargo test",
                        &["--test", HARNESS, "--", "--nocapture", "--test-threads=1"],
                    );
                    (Oracle::read(&check, fixtures), check.output)
                } else {
                    (Oracle::read(&compiled, fixtures), compiled.output)
                }
            }
            Err(StageError::Unstaged(why)) => (Oracle::not_run(why), String::new()),
            Err(StageError::Io(error)) => return Err(error),
        };
        Ok(Comparison {
            name: self.name.clone(),
            measures,
            oracle,
            log,
        })
    }

    fn fixtures(&self) -> io::Result<Vec<FixtureFile>> {
        let mut found = Vec::new();
        let crates = self.dir.join("crates");
        for entry in fs::read_dir(&crates).into_iter().flatten() {
            let data = entry?.path().join("data");
            for group in GROUPS {
                for file in json_files(&data.join(group))? {
                    found.push(FixtureFile {
                        name: format!("{group}/{}", file.stem),
                        path: file.path,
                    });
                }
            }
        }
        found.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(found)
    }

    fn stage(&self, export: &Path, built: &Shape) -> Result<usize, StageError> {
        let fixtures = self.fixtures()?;
        if fixtures.is_empty() {
            return Err(StageError::unstaged(format!(
                "`{}` holds no fixtures under `crates/*/data/{{static,replay}}/`",
                self.name
            )));
        }
        let manifest = Manifest::read(export, HarnessKind::Fixtures)?;

        // copy recorded fixtures and write oracle settings
        let oracle = export.join("oracle");
        for group in GROUPS {
            fs::create_dir_all(oracle.join(group))?;
        }
        let count = fixtures.len();
        let mut loaded = Vec::with_capacity(count);
        for file in fixtures {
            fs::copy(&file.path, oracle.join(format!("{}.json", file.name)))?;
            loaded.push(StagedFixture {
                name: file.name,
                fixture: read_json(&file.path)?,
            });
        }
        let config = config_seed(&built.config);
        let settings = FixtureOracle {
            inbound: inbound_candidates(&built.topics, &config),
            config,
            fixtures: loaded,
        };
        write_oracle_json(&oracle, &settings)?;

        manifest.write_harness(export)?;
        Ok(count)
    }

    // Every scenario the reference records, as `<group>/<name>` in order;
    // none for a reference guest, whose fixtures are no scenarios.
    pub fn scenario_names(&self) -> io::Result<Vec<String>> {
        match self.kind {
            Kind::Guest => Ok(Vec::new()),
            Kind::Scenarios(_) => {
                Ok(self.scenarios()?.into_iter().map(|scenario| scenario.name).collect())
            }
        }
    }

    fn scenarios(&self) -> io::Result<Vec<ScenarioFile>> {
        let mut found = Vec::new();
        for group in fs::read_dir(self.dir.join("scenarios")).into_iter().flatten() {
            let group = group?.path();
            if !group.is_dir() {
                continue;
            }
            let group_name = group.file_name().map_or_default(|name| name.to_string_lossy());
            for file in json_files(&group)? {
                found.push(ScenarioFile {
                    name: format!("{group_name}/{}", file.stem),
                    value: read_json(&file.path)?,
                });
            }
        }
        found.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(found)
    }

    fn stage_scenarios(
        &self, export: &Path, built: &Shape, spec: &Spec,
    ) -> Result<usize, StageError> {
        let scenarios = self.scenarios()?;
        if scenarios.is_empty() {
            return Err(StageError::unstaged(format!(
                "`{}` holds no scenarios under `scenarios/<group>/`",
                self.name
            )));
        }
        for scenario in &scenarios {
            check_scenario(&scenario.value).map_err(|why| {
                StageError::unstaged(format!("scenario `{}` {why}", scenario.name))
            })?;
        }
        let manifest = Manifest::read(export, HarnessKind::Scenarios)?;

        // store schema, seed tables, and default upstream responses
        let schema = read_or_empty(&self.dir.join("schema.sql"));
        let mut tables = serde_json::Map::new();
        for file in json_files(&self.dir.join("seed/tables"))? {
            tables.insert(file.stem, read_json(&file.path)?);
        }
        let http_path = self.dir.join("seed/http.json");
        let http =
            if http_path.is_file() { read_json(&http_path)? } else { serde_json::Map::new() };

        // write oracle settings and harness
        let count = scenarios.len();
        let staged = scenarios
            .into_iter()
            .map(|mut scenario| StagedScenario {
                name: scenario.name,
                seed: scenario.value.get_mut("seed").map_or(Value::Null, Value::take),
                steps: scenario.value["steps"].take(),
            })
            .collect();
        let oracle = export.join("oracle");
        fs::create_dir_all(&oracle)?;
        let settings = ScenarioOracle {
            config: spec.config_seed(&built.config),
            auth: &spec.auth,
            schema,
            tables,
            http,
            scenarios: staged,
        };
        write_oracle_json(&oracle, &settings)?;

        manifest.write_harness(export)?;
        Ok(count)
    }
}

pub struct Comparison {
    pub name: String,
    pub measures: Vec<Measure>,
    pub oracle: Oracle,
    pub log: String,
}

impl Comparison {
    pub fn log(&self) -> &str {
        &self.log
    }

    pub fn finding(&self) -> String {
        let measures: Vec<String> = self
            .measures
            .iter()
            .filter_map(|measure| {
                let label = measure.kind.finding_label()?;
                Some(format!("{label} {} vs {}", measure.built, measure.reference))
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
                measure.kind,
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

struct JsonFile {
    stem: String,
    path: PathBuf,
}

struct FixtureFile {
    name: String,
    path: PathBuf,
}

struct ScenarioFile {
    name: String,
    value: Value,
}

#[derive(Serialize)]
struct FixtureOracle {
    inbound: Vec<String>,
    config: BTreeMap<String, String>,
    fixtures: Vec<StagedFixture>,
}

#[derive(Serialize)]
struct StagedFixture {
    name: String,
    fixture: Value,
}

#[derive(Serialize)]
struct ScenarioOracle<'a> {
    config: BTreeMap<String, String>,
    auth: &'a Auth,
    schema: String,
    tables: serde_json::Map<String, Value>,
    http: serde_json::Map<String, Value>,
    scenarios: Vec<StagedScenario>,
}

#[derive(Serialize)]
struct StagedScenario {
    name: String,
    seed: Value,
    steps: Value,
}

fn json_files(dir: &Path) -> io::Result<Vec<JsonFile>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension() == Some("json".as_ref())
            && let Some(stem) = path.file_stem()
        {
            files.push(JsonFile {
                stem: stem.to_string_lossy().into_owned(),
                path,
            });
        }
    }
    Ok(files)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let text = fs::read_to_string(path)?;
    serde_json::from_str(&text)
        .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))
}

fn write_oracle_json(oracle_dir: &Path, settings: &impl Serialize) -> io::Result<()> {
    let json = serde_json::to_string_pretty(settings)?;
    fs::write(oracle_dir.join("oracle.json"), json)
}

fn spelled(names: &[String]) -> String {
    let spelled: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    spelled.join(", ")
}
