//! Compares `omnia` builds against a case's reference: a vendored guest with its
//! replay fixtures, or the source's behaviour recorded as HTTP scenarios.

mod manifest;
mod oracle;
mod shape;
mod spec;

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

    pub fn compare(&self, export: &Path) -> io::Result<Comparison> {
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
    name: String,
    measures: Vec<Measure>,
    oracle: Oracle,
    log: String,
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::manifest::{dev_dependency_additions, package_dependency_names};
    use super::oracle::{GroupSummary, OracleKind};
    use super::shape::{
        BASE_URL, Metric, module_block, setting_consts, setting_fields, str_consts,
    };
    use super::spec::scenario_config;
    use super::*;
    use crate::fidelity::HostCheck;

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
        assert_eq!(
            oracle.groups(),
            [GroupSummary::new("static", 1, 2), GroupSummary::new("replay", 0, 1)]
        );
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
        assert_eq!(oracle.kind, OracleKind::Scenarios);
        assert_eq!(oracle.cell(), "1/3");
        assert_eq!(
            oracle.groups(),
            [GroupSummary::new("orders", 1, 2), GroupSummary::new("start", 0, 1)]
        );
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
        let additions = dev_dependency_additions(&manifest, HarnessKind::Fixtures).unwrap();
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
        assert!(
            dev_dependency_additions(&appended, HarnessKind::Fixtures).unwrap().is_empty(),
            "added once"
        );

        // scenario harness adds its database crate and features
        let scenario = dev_dependency_additions(&manifest, HarnessKind::Scenarios).unwrap();
        assert!(
            scenario.contains(
                ".dev-dependencies.rusqlite]\nversion = \"0.43\"\nfeatures = [\"bundled\", \
                 \"column_decltype\", \"functions\"]\n"
            ),
            "{scenario}"
        );

        // unconditional package dependencies already serve integration tests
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
        assert!(
            !dev_dependency_additions(&depending, HarnessKind::Fixtures)
                .unwrap()
                .contains("anyhow")
        );

        let bare: toml::Table = "[package]\nname = \"guest\"\n".parse().unwrap();
        assert_eq!(
            dev_dependency_additions(&bare, HarnessKind::Fixtures).unwrap_err(),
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
                Measure::names(Metric::Crates, &built, &reference),
                Measure::count(Metric::Lines, 900, 1200),
                Measure::names(Metric::Dependencies, &built, &built),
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
