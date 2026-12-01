use std::collections::BTreeSet;
use std::fs;

use super::scratch;
use crate::build::Integrated;
use crate::fidelity::{
    Fidelity, HostCheck, MountedRoute, Named, Route, Scenario, Target, cargo_test_counts,
    declared_rust_tests, declared_tests, named_by, reexported, routes, scenarios_of, tap_counts,
    unrun,
};

fn check(name: &str, exit: Option<i32>) -> HostCheck {
    HostCheck {
        name: name.to_owned(),
        exit,
        output: String::new(),
        note: String::new(),
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Fidelity host checks and runner summaries share one test"
)]
fn host_checks() {
    let mut fidelity = Fidelity {
        file: "run-1.fidelity.md".to_owned(),
        tree: "the label `emery/feb4bd36`".to_owned(),
        target: Target::Node,
        checks: vec![
            check("npm install", Some(0)),
            check("npx tsc", Some(0)),
            check("node --test", Some(0)),
        ],
        passed: 12,
        failed: 0,
        tests: 12,
        scenarios: vec![
            Scenario {
                stem: "orders".to_owned(),
                unknown: false,
                named: Some(Named::Exact),
            },
            Scenario {
                stem: "orders".to_owned(),
                unknown: true,
                named: None,
            },
            Scenario {
                stem: "start".to_owned(),
                unknown: false,
                named: Some(Named::Fuzzy),
            },
        ],
        unreached: vec!["src/orders/index.ts".to_owned()],
        routes: vec![
            Route {
                module: "crates/orders/src/reading.rs".to_owned(),
                method: "GET".to_owned(),
                path: "/orders/{id}".to_owned(),
                probe: false,
            },
            Route {
                module: "crates/architecture/src/layering.rs".to_owned(),
                method: "GET".to_owned(),
                path: "/architecture/layering".to_owned(),
                probe: true,
            },
        ],
        outside: vec!["scripts/check.mjs".to_owned()],
        wrote: Vec::new(),
        reference: None,
    };
    assert!(fidelity.clean());
    assert_eq!(fidelity.host_cell(), "ok 12/12");
    assert_eq!(fidelity.scenarios_cell(), "2/3 (66%) · 1 outside · 1 unreached · 1 probes");
    assert!(fidelity.to_string().contains("- 1 modules no list names:\n  - `src/orders/index.ts`"));

    fidelity.checks[1].exit = Some(2);
    fidelity.checks[2].exit = Some(1);
    fidelity.failed = 2;
    assert!(!fidelity.clean());
    assert_eq!(fidelity.host_cell(), "npx tsc ✗ · tests 12/14");

    fidelity.checks[0].exit = Some(1);
    fidelity.checks[1] = unrun("npx tsc", "the install failed");
    fidelity.checks[2] = unrun("node --test", "the install failed");
    assert_eq!(fidelity.host_cell(), "npm install ✗ · npx tsc unrun · node --test unrun");

    let mut fidelity = Fidelity {
        file: "run-1.fidelity.md".to_owned(),
        tree: "the label `emery/feb4bd36`".to_owned(),
        target: Target::Omnia,
        checks: vec![
            check("cargo clippy", Some(0)),
            check("cargo test", Some(0)),
            check("cargo build", Some(0)),
        ],
        passed: 7,
        failed: 0,
        tests: 7,
        scenarios: Vec::new(),
        unreached: Vec::new(),
        routes: Vec::new(),
        outside: Vec::new(),
        wrote: Vec::new(),
        reference: None,
    };
    assert!(fidelity.clean());
    assert_eq!(fidelity.host_cell(), "ok 7/7");
    assert_eq!(fidelity.scenarios_cell(), "0/0 (0%) · 0 outside · 0 unreached · 0 probes");

    fidelity.checks[1].exit = Some(101);
    fidelity.checks[2] = unrun("cargo build", "the tests failed");
    fidelity.failed = 1;
    assert!(!fidelity.clean());
    assert_eq!(fidelity.host_cell(), "tests 7/8 · cargo build unrun");

    let note = "TAP version 13\nok 1 - a\nnot ok 2 - b\n# tests 2\n# pass 1\n# fail 1\n";
    assert_eq!(tap_counts(note), (1, 1));
    assert_eq!(tap_counts("not run: the install failed"), (0, 0));

    let output = "     Running tests/reading.rs\n\
                              test an_order_is_returned_by_its_id ... ok\n\
                              test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; \
                              finished in 0.00s\n\
                              \n     Running tests/placing.rs\n\
                              test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered \
                              out; finished in 0.01s\n";
    assert_eq!(cargo_test_counts(output), (3, 1));
    assert_eq!(cargo_test_counts("not run: the lint failed"), (0, 0));
    let runner = HostCheck {
        name: "cargo test".to_owned(),
        exit: Some(101),
        output: output.to_owned(),
        note: String::new(),
    };
    assert_eq!(runner.summary(), "3 passed · 1 failed");
}

// A `#[test]` or `#[tokio::test]` fn is a scenario with its underscores
// as spaces; a helper fn, and an attribute between, are passed over.
#[test]
fn scenario_matching() {
    let text = "fn app() -> Router {}\n\
                    \n#[tokio::test]\n\
                    async fn an_order_with_no_items_is_refused() {}\n\
                    \n#[test]\n#[should_panic]\nfn a_paid_order_ships() {}\n\
                    \n#[tokio::test(flavor = \"current_thread\")]\n\
                    async fn the_service_reports_it_is_up<T>() {}\n";
    let names = declared_rust_tests(text);
    assert_eq!(
        names,
        ["an order with no items is refused", "a paid order ships", "the service reports it is up"]
    );
    assert_eq!(named_by("An order with no items is refused", &names), Some(Named::Exact));
    assert_eq!(named_by("a paid order ships to the address", &names), Some(Named::Fuzzy));
    assert_eq!(named_by("an order is cancelled", &names), None);

    let slice = |name: &str, requirements: &[&str], covered: &[&str]| Integrated {
        id: format!("SLICE-{name}"),
        name: name.to_owned(),
        wave: 1,
        requirements: requirements.iter().map(|id| (*id).to_owned()).collect(),
        covered: covered.iter().map(|id| (*id).to_owned()).collect(),
        files: Vec::new(),
        commit: None,
        resolved: Vec::new(),
    };
    let integrated = [
        slice("start", &["REQ-001", "REQ-002"], &["REQ-002"]),
        slice("orders", &["REQ-003"], &["REQ-003"]),
    ];
    let spec = serde_json::json!([
        {"id": "REQ-001", "subject": "start.connect-brokers",
         "scenarios": [{"name": "The brokers are connected", "then": "[unknown]"}]},
        {"id": "REQ-002", "subject": "start.read-settings",
         "scenarios": [{"name": "The settings are read", "then": "they are held"}]},
        {"id": "REQ-003", "subject": "orders.read",
         "scenarios": [
             {"name": "An order is answered", "then": "200"},
             {"name": "A missing order is refused", "then": "404"},
         ]},
        {"id": "REQ-004", "subject": "payments.charge",
         "scenarios": [{"name": "A card is charged", "then": "200"}]},
    ]);
    let names = vec!["the settings are read".to_owned(), "an order is answered".to_owned()];

    let counted = scenarios_of(spec.as_array().unwrap(), &integrated, &names);
    let stems: Vec<&str> = counted.iter().map(|scenario| scenario.stem.as_str()).collect();
    assert_eq!(stems, ["start", "orders", "orders"]);
    let found: Vec<Option<Named>> = counted.iter().map(|scenario| scenario.named).collect();
    assert_eq!(found, [Some(Named::Exact), Some(Named::Exact), None]);
    assert!(counted.iter().all(|scenario| !scenario.unknown));

    let every = scenarios_of(spec.as_array().unwrap(), &[], &names);
    assert_eq!(every.len(), 5, "nothing merged counts every requirement's scenarios");
    assert_eq!(every.iter().filter(|scenario| scenario.unknown).count(), 1);

    let text = "import { test } from \"node:test\";\n\
                            test(\"an order with no items is refused\", () => {});\n\
                            it('a paid order ships', () => {});\n\
                            subtest(\"not a test\", () => {});\n\
                            test(`a template ${name}`, () => {});\n";
    let names = declared_tests(text);
    assert_eq!(names, ["an order with no items is refused", "a paid order ships"]);
    assert_eq!(named_by("An order with no items is refused", &names), Some(Named::Exact));
    assert_eq!(named_by("a paid order ships to the address", &names), Some(Named::Fuzzy));
    assert_eq!(named_by("ships", &names), None);
    assert_eq!(named_by("an order is cancelled", &names), None);

    let names = vec!["per_probe_budget_is_enforced".to_owned(), "orders__are_paid".to_owned()];
    assert_eq!(named_by("Per-probe budget is enforced", &names), Some(Named::Exact));
    assert_eq!(named_by("Orders are paid, then shipped", &names), Some(Named::Fuzzy));
    assert_eq!(named_by("Per-probe", &names), None);
}

// A handler module is reached through its stem's entry, which lists its
// `handlers()`, and its stem through the root router, which lists the
// stem's `handlers()`, whatever the stem's spelling; a crate the root
// lists nothing of and its own tests alone name is unreached, a topic
// constant no module names is unreached, and a module with no handler
// is passed over.
#[test]
fn unreached_modules() {
    let root = scratch(
        "omnia-unreached",
        &[
            (
                "src/lib.rs",
                "pub fn router() -> Router {\n    \
                     Handlers::from([order_items::handlers(), health::handlers()])\n        \
                     .into_router()\n}\n",
            ),
            (
                "crates/common/src/topic.rs",
                "//! Topics.\n\n/// Placed.\npub const ITEM_PLACED: &str = \"items-placed.v1\";\n\
                     /// Shipped.\npub const ITEM_SHIPPED: &str = \"items-shipped.v1\";\n\
                     /// Unwired.\npub const ITEM_LOST: &str = \"items-lost.v1\";\n",
            ),
            ("crates/order-items/Cargo.toml", "[package]\nname = \"order-items\"\n"),
            (
                "crates/order-items/src/lib.rs",
                "pub mod fulfilment;\npub mod placing;\npub mod reading;\n\n\
                     pub fn handlers() -> Handlers {\n    \
                     Handlers::from([reading::handlers(), fulfilment::handlers()])\n}\n",
            ),
            ("crates/key-vault/Cargo.toml", "[package]\nname = \"key-vault\"\n"),
            ("crates/key-vault/src/lib.rs", "pub mod secrets;\n"),
            ("crates/key-vault/src/secrets.rs", "pub async fn fetch() -> Result<String> {}\n"),
            (
                "crates/key-vault/tests/secrets.rs",
                "use key_vault::secrets::fetch;\n#[tokio::test]\nasync fn fetches() {}\n",
            ),
            (
                "crates/order-items/src/reading.rs",
                "pub(crate) async fn list() -> Result<Json<Vec<Item>>> {}\n",
            ),
            (
                "crates/order-items/src/fulfilment.rs",
                "pub(crate) async fn on_placed(_ctx: Context, input: Item) -> Result<()> {\n    \
                     let _ = topic::ITEM_SHIPPED;\n    let _ = topic::ITEM_PLACED;\n}\n",
            ),
            (
                "crates/order-items/src/placing.rs",
                "pub(crate) async fn place(Json(input): Json<Place>) -> Result<Json<Item>> {}\n",
            ),
            ("crates/order-items/src/types.rs", "pub struct Item;\n"),
            ("crates/health/Cargo.toml", "[package]\nname = \"health\"\n"),
            ("crates/health/src/lib.rs", "pub mod health;\n"),
            ("crates/health/src/health.rs", "pub(crate) async fn live() -> Result<()> {}\n"),
        ],
    );
    let unreached = Target::Omnia.unreached(&root).unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        unreached,
        [
            "crates/common/src/topic.rs#ITEM_LOST",
            "crates/health/src/health.rs",
            "crates/key-vault/",
            "crates/order-items/src/placing.rs",
        ],
        "a crate its own tests alone name is unreached"
    );

    let root = scratch(
        "typescript-unreached",
        &[
            (
                "src/index.ts",
                "export * as orders from \"./orders/index.ts\";\n\
                             export * as start from './start/index.ts';\n",
            ),
            ("src/orders/index.ts", "export * as reading from \"./reading/index.ts\";\n"),
            ("src/orders/reading/index.ts", "export const read = 1;\n"),
            ("src/orders/placing/index.ts", "export const place = 1;\n"),
            ("src/orders/shared/types.ts", "export type Order = {};\n"),
            ("src/start/index.ts", "export const main = () => {};\n"),
            ("src/health/index.ts", "export const register = () => {};\n"),
            ("src/main.ts", "import { main } from \"./start/index.ts\";\nawait main();\n"),
        ],
    );
    let unreached = Target::Node.unreached(&root).unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(unreached, ["src/health/index.ts", "src/orders/placing/index.ts"]);
    assert!(reexported("export * as a from \"./a\";", "a"));
    assert!(!reexported("export { main } from \"./bootstrap/index.ts\";", "bootstrap"));
}

// Each `.route(` of a part's `handlers()` is one entry per method its
// second argument spells, attributed to the part's module, the path read
// from the constant the module declares or a literal, a method router of
// the part's own spelling no method, a `.topic(` or `.topic_with(` no
// route; a route is a probe when the slice owning the module, found by
// the module's spelling of its name, has no requirement carrying a typed
// HTTP trigger, and a module no merged slice owns is no probe.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Omnia route extraction and probe filtering share one test"
)]
fn omnia_routes() {
    let root = scratch(
        "omnia-routes",
        &[
            (
                "crates/orders/src/reading.rs",
                "pub(crate) const ORDER: &str = \"/orders/{id}\";\n\
                     pub(crate) const ORDERS: &str = \"/orders\";\n\n\
                     pub(crate) fn handlers() -> Handlers {\n    \
                     Handlers::new()\n        .route(ORDER, get(get_order))\n        \
                     .route(ORDER, delete(cancel_order))\n        \
                     .route(ORDERS, get(list_orders))\n}\n",
            ),
            (
                "crates/orders/src/placing.rs",
                "pub(crate) const ORDERS: &str = \"/orders\";\n\
                     pub(crate) const ORDER_NOTES: &str = \"/orders/{id}/notes\";\n\n\
                     pub(crate) fn handlers() -> Handlers {\n    \
                     Handlers::new()\n        .route(ORDERS, post(place_order))\n        \
                     .route(ORDER_NOTES, notes())\n        \
                     .topic(topic::ORDER_PLACED, on_placed)\n        \
                     .topic_with(topic::ORDER_SHIPPED, on_shipped, decode)\n}\n",
            ),
            (
                "crates/architecture/src/architecture.rs",
                "pub(crate) const LAYERING: &str = \"/architecture/layering\";\n\n\
                     pub(crate) fn handlers() -> Handlers {\n    \
                     Handlers::new().route(LAYERING, get(describe))\n}\n",
            ),
            (
                "crates/health/src/health.rs",
                "pub(crate) fn handlers() -> Handlers {\n    \
                     Handlers::new().route(\"/health/ready\", get(ready))\n}\n",
            ),
        ],
    );
    let routes_read = Target::Omnia.routes(&root);
    fs::remove_dir_all(&root).unwrap();
    let owned = |name: &str, requirements: &[&str]| Integrated {
        id: format!("SLICE-{name}"),
        name: name.to_owned(),
        wave: 1,
        requirements: requirements.iter().map(|id| (*id).to_owned()).collect(),
        covered: Vec::new(),
        files: Vec::new(),
        commit: None,
        resolved: Vec::new(),
    };
    let slices = [
        owned("orders-reading", &["REQ-001"]),
        owned("orders-placing", &["REQ-002"]),
        owned("architecture", &["REQ-003"]),
    ];
    let spec = serde_json::json!([
        {"id": "REQ-001", "trigger": {"http": {"method": "GET", "path": "/orders/{id}"}}},
        {"id": "REQ-002", "trigger": {"http": {"method": "POST", "path": "/orders"}}},
        {"id": "REQ-003", "trigger": null},
    ]);
    let requirements = spec.as_array().unwrap();
    let read = routes(routes_read, &slices, requirements);
    let expected: Vec<Route> = [
        ("crates/architecture/src/architecture.rs", "GET", "/architecture/layering", true),
        ("crates/health/src/health.rs", "GET", "/health/ready", false),
        ("crates/orders/src/placing.rs", "POST", "/orders", false),
        ("crates/orders/src/placing.rs", "?", "/orders/{id}/notes", false),
        ("crates/orders/src/reading.rs", "GET", "/orders/{id}", false),
        ("crates/orders/src/reading.rs", "DELETE", "/orders/{id}", false),
        ("crates/orders/src/reading.rs", "GET", "/orders", false),
    ]
    .into_iter()
    .map(|(module, method, path, probe)| Route {
        module: module.to_owned(),
        method: method.to_owned(),
        path: path.to_owned(),
        probe,
    })
    .collect();
    assert_eq!(read, expected);

    let slices = [
        Integrated {
            id: "SLICE-001".to_owned(),
            name: "start".to_owned(),
            wave: 1,
            requirements: vec!["REQ-001".to_owned()],
            covered: Vec::new(),
            files: Vec::new(),
            commit: None,
            resolved: Vec::new(),
        },
        Integrated {
            id: "SLICE-002".to_owned(),
            name: "start".to_owned(),
            wave: 2,
            requirements: vec!["REQ-002".to_owned()],
            covered: vec!["REQ-002".to_owned()],
            files: vec!["crates/health/src/start.rs".to_owned()],
            commit: Some("aaaa".to_owned()),
            resolved: Vec::new(),
        },
    ];
    let spec_doc = serde_json::json!([
        {"id": "REQ-001", "body": ["DATABASE_URL is required."], "trigger": null},
        {"id": "REQ-002", "body": ["Liveness probe."],
         "trigger": {"http": {"method": "GET", "path": "/health/live"}}},
    ]);
    let mounted = vec![MountedRoute::new("crates/health/src/start.rs", "GET", "/health/live")];
    let checked = routes(mounted, &slices, spec_doc.as_array().unwrap());
    assert_eq!(checked.len(), 1);
    assert!(!checked[0].probe, "the second serial slice of `start` carries the route trigger");
}

#[test]
fn within_layout() {
    let stems: BTreeSet<&str> = ["orders", "start"].into_iter().collect();
    for path in [
        "package.json",
        "src/index.ts",
        "src/main.ts",
        "src/orders/index.ts",
        "src/orders/reading/package.json",
        "test/orders.test.ts",
        "test/orders/reading.test.ts",
        "spec/spec.json",
        "spec/plan.json",
    ] {
        assert!(Target::Node.within_layout(path, &stems), "`{path}` is within the layout");
    }
    for path in [
        "README.md",
        "scripts/check.mjs",
        "src/orders-reading/index.ts",
        "test/helpers.ts",
        "src/x.ts",
        "src/spec/spec.json",
        "spec.json",
    ] {
        assert!(!Target::Node.within_layout(path, &stems), "`{path}` is outside the layout");
    }

    let stems: BTreeSet<&str> = ["orders", "start"].into_iter().collect();
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "Makefile",
        "rust-toolchain.toml",
        "clippy.toml",
        "deny.toml",
        ".gitignore",
        "src/lib.rs",
        "tests/routes.rs",
        "tests/messaging.rs",
        "examples/runtime.rs",
        ".github/workflows/ci.yaml",
        "supply-chain/config.toml",
        "crates/common/Cargo.toml",
        "crates/common/src/lib.rs",
        "crates/common/src/topic.rs",
        "crates/orders/Cargo.toml",
        "crates/orders/build.rs",
        "crates/orders/guest.rs",
        "crates/orders/src/reading.rs",
        "crates/orders/tests/reading.rs",
        "crates/orders/tests/support/mod.rs",
        "crates/start/src/lib.rs",
        "spec/design.json",
    ] {
        assert!(Target::Omnia.within_layout(path, &stems), "`{path}` is within the layout");
    }
    for path in [
        "README.md",
        "src/main.rs",
        "src/routes.rs",
        "src/messaging.rs",
        "app/src/lib.rs",
        "tests/orders.rs",
        "crates/common/src/config.rs",
        "crates/common/src/orders.rs",
        "crates/payments/src/lib.rs",
        "scripts/check.sh",
        "package.json",
    ] {
        assert!(!Target::Omnia.within_layout(path, &stems), "`{path}` is outside the layout");
    }
}
