use std::collections::{BTreeMap, BTreeSet};

use omnia::SourceSpec;

use crate::fidelity::HostCheck;
use crate::reference::Comparison;
use crate::reference::manifest::{HarnessKind, dev_dependency_additions, package_dependency_names};
use crate::reference::oracle::{GroupSummary, Oracle, OracleKind};
use crate::reference::shape::{
    BASE_URL, Measure, Metric, config_seed, inbound_candidates, module_block, setting_consts,
    setting_fields, str_consts,
};
use crate::reference::spec::{Spec, check_scenario, scenario_config};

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
    assert!(oracle.to_string().contains("- not run: no inbound topic consumed among: dev-a, a"));

    let check = HostCheck {
        name: "cargo test".to_owned(),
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
omnia = \"0.40.0\"
omnia-sdk = \"0.40.0\"
omnia-test = \"0.40.0\"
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
        additions.contains(".dev-dependencies.omnia-wasi-sql]\nversion = \"0.40.0\""),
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
            ".dev-dependencies.rusqlite]\nversion = \"0.44\"\nfeatures = [\"bundled\", \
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
omnia-sdk = \"0.40.0\"
[dev-dependencies]
tokio = \"1\"
"
    .parse()
    .unwrap();
    assert!(
        !dev_dependency_additions(&depending, HarnessKind::Fixtures).unwrap().contains("anyhow")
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
    let kind =
        Spec::parse("kind = \"grpc\"\n[auth]\nheader = \"a\"\ntoken = \"t\"\nguarded = \"/\"\n")
            .unwrap_err();
    assert!(kind.contains("`http` is the one kind"), "{kind}");
    let guarded =
        Spec::parse("kind = \"http\"\n[auth]\nheader = \"a\"\ntoken = \"t\"\nguarded = \"api\"\n")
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
    assert!(text.contains("| crates | 2 | 2 | `train-update` | `position-adapter` |"), "{text}");
    assert!(text.contains("| Rust lines (non-blank) | 900 | 1200 |  |  |"), "{text}");
}

#[path = "../../harness/guest.rs"]
mod guest;

// What both oracle policies grant: the packages an omnia guest imports for its
// handlers and the doubles serve.
const HANDLER_PACKAGES: [&str; 9] = [
    "wasi:cli",
    "wasi:clocks",
    "wasi:http",
    "wasi:random",
    "omnia:config",
    "omnia:keyvalue",
    "omnia:messaging",
    "omnia:otel",
    "omnia:sql",
];

// What neither policy grants: real capabilities and packages no double serves.
const REFUSED_PACKAGES: [&str; 10] = [
    "wasi:sockets",
    "wasi:filesystem",
    "omnia:blobstore",
    "omnia:docstore",
    "omnia:vault",
    "omnia:websocket",
    "omnia:vcs",
    "omnia:model",
    "omnia:plugins",
    "emery:toolchain",
];

// The harness boots each built guest under one of these manifests. The
// deployment refuses a guest with no policy, and the policy is all the guest
// reaches: the oracle's own doubles, never the host.
fn oracle_grants(manifest: &omnia::Manifest) -> &omnia::Grants {
    let [entry] = manifest.guests.as_slice() else {
        panic!("one guest in the oracle's manifest");
    };
    let grants = entry.grants.as_ref().expect("the oracle's guest carries a grant policy");
    grants
        .validate(&[], &[])
        .expect("the policy fits a deployment with no mounts or inherited variables");
    for package in HANDLER_PACKAGES {
        assert!(grants.allows_interface(package), "{package} refused");
    }
    for package in REFUSED_PACKAGES {
        assert!(!grants.allows_interface(package), "{package} granted");
    }
    assert!(grants.allows_host("api.test"));
    assert!(!grants.allows_host("example.com"));
    assert!(!grants.allows_host("127.0.0.1"));
    assert!(!grants.allows_env("HOME"));
    assert!(!grants.allows_mount("data"));
    assert!(!grants.allows_guest("guest"));
    grants
}

#[test]
fn oracle_guest_grants() {
    let scenarios = guest::scenarios(SourceSpec::Path("guest.wasm".into()));
    assert!(!oracle_grants(&scenarios).allows_interface("omnia:identity"));

    let fixtures = guest::fixtures(SourceSpec::Path("guest.wasm".into()));
    assert!(oracle_grants(&fixtures).allows_interface("omnia:identity"));

    assert_eq!(guest::BASE_URL, "http://api.test");
    assert_eq!(guest::BASE_URL, BASE_URL);
}
