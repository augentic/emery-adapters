use super::{
    EMPTY_REPORT, GUEST_WASM, OMNIA_ENTRY, OMNIA_FUNCTION_MARKER, OMNIA_HANDLER_FILLED,
    OMNIA_HANDLER_MARKER, OMNIA_MANIFEST, OMNIA_MODULE, OMNIA_PATH_CRATE_ANCHOR,
    OMNIA_PATH_CRATE_LINE, OMNIA_PIN, OMNIA_ROOT_ANCHOR, OMNIA_TABLE_LINE, OMNIA_TEST_FILLED,
    OMNIA_TEST_MARKER, OMNIA_TESTS, START_BUILD, START_HARNESS, START_HARNESS_ANCHOR,
    START_IMPORTS, START_IMPORTS_FILLED, START_NOT_FOUND_FILLED, START_NOT_FOUND_MARKER,
    START_SUITE, START_TESTS, fill_function, line_of, omnia_manifest_with_orders,
    omnia_root_with_orders, omnia_seed, omnia_tree, omnia_work, scaffold_work, scenario,
    start_manifest, start_support, startup_tree, startup_work,
};
use crate::support::toolchain::{OMNIA_GUEST, OMNIA_LINT, OMNIA_NIGHTLY, OMNIA_TEST};
use crate::{
    Edit, ErrorKind, File, OMNIA, Provenance, Scratch, ScriptedModel, Status, Toolchain, Work,
    correction, delete_files, edit_files, exit, files_under, no_work, recorded_example, text, work,
    work_for, write_files,
};

const FAILED: &str = r#"{"checks": [{"name": "REQ-001 orders.get-id.return-order", "obligation": "REQ-001", "command": "cargo test --workspace", "status": "failed", "output": "crates/orders/tests/orders.rs: `an_order_with_no_items_is_refused` fails: expected `bad_request`, got Ok"}]}"#;
const PIN_EDITED: &str = "omnia-sdk = \"0.0.0\"\n";
const PART: &str = r#"//! Reads orders.

use axum::Json;
use axum::extract::Path;
use axum::routing::get;
use common::topic;
use omnia_sdk::{Handlers, Result};

pub(crate) const ORDER: &str = "/orders/{id}";

pub(crate) fn handlers() -> Handlers {
    Handlers::new().route(ORDER, get(get_order)).topic(topic::ORDER_PLACED, on_placed)
}

pub(crate) async fn get_order(Path(id): Path<String>) -> Result<Json<Order>> {
    todo!()
}

pub(crate) async fn on_placed(input: Order) -> Result<()> {
    todo!()
}
"#;

fn declare_module(stem: &str, part: &str, module: &str) -> (String, String) {
    edit_files([Edit::new(
        format!("crates/{stem}/src/lib.rs"),
        format!("pub mod {part};\n"),
        format!("pub mod {module};\npub mod {part};\n"),
    )])
}

pub fn corrections(model: &ScriptedModel) -> Vec<String> {
    model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "check")
        .filter_map(|exchange| exchange.outcome.err())
        .collect()
}

// A build laying nothing over `project`, whose first report the layout's
// rules refuse and whose second, after `repair`, they accept, answering the
// one correction.
async fn build_repaired(
    project: &Scratch, repair: impl IntoIterator<Item = (String, String)>,
) -> String {
    let model = ScriptedModel::answering([EMPTY_REPORT, EMPTY_REPORT]).calling(1, repair);
    OMNIA.build_work(project, &model, &no_work()).await.expect("the repaired tree is accepted");
    model.assert_exhausted();
    correction(&model)
}

// Covering a requirement whose `todo!` marker still stands is refused; an
// uncovered requirement keeps its marker without refusal.
#[tokio::test]
async fn marker_left() {
    let project = omnia_tree().await;
    let work = work_for(&["orders.get-id.return-order", "orders.count"]);
    let first = r#"{"covered": ["REQ-001", "REQ-002"], "written": []}"#;
    let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs"]}"#;
    let model =
        ScriptedModel::answering([first, repaired]).calling(1, [edit_files([fill_function()])]);

    let report =
        OMNIA.build_work(&project, &model, &work).await.expect("the filled tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "a covered requirement is implemented, so no marker of its stands",
        "crates/orders/src/orders.rs:12: REQ-001 is covered and its marker stands",
        "crates/orders/src/orders.rs:22: REQ-002 is covered and its marker stands",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    assert_eq!(report.covered, ["REQ-001"], "the requirement left out keeps its marker");
    assert!(
        text(&project, "crates/orders/src/orders.rs").contains("todo!(\"REQ-002 orders.count"),
        "the uncovered requirement's marker stands"
    );
}

// Covered requirements must have runnable, attributed scenario tests with no
// remaining markers or path-parameter placeholders.
#[tokio::test]
async fn scenario_check() {
    let project = omnia_tree().await;
    let half_filled = r#"#[ignore = "REQ-001 SCN-001: unfilled"]
async fn get_orders_42_is_called() {
    assert_eq!(1 + 1, 2);
}
"#;
    let first = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs"]}"#;
    let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]}"#;
    let model = ScriptedModel::answering([first, first, repaired])
        .calling(
            0,
            [edit_files([Edit::new(
                "crates/orders/src/orders.rs",
                OMNIA_HANDLER_MARKER,
                OMNIA_HANDLER_FILLED,
            )])],
        )
        .calling(
            1,
            [edit_files([Edit::new(
                "crates/orders/tests/orders.rs",
                OMNIA_TEST_MARKER,
                half_filled,
            )])],
        )
        .calling(
            2,
            [edit_files([Edit::new(
                "crates/orders/tests/orders.rs",
                half_filled,
                OMNIA_TEST_FILLED,
            )])],
        );

    let report = OMNIA
        .build_work(&project, &model, &omnia_work())
        .await
        .expect("the filled tree is accepted");
    model.assert_exhausted();

    let refused = corrections(&model);
    let [scaffolded, half] = refused.as_slice() else {
        panic!("two candidates are refused: {refused:?}");
    };
    let ignored = "crates/orders/tests/orders.rs:41: REQ-001 is covered and the test \
                   `get_orders_42_is_called` of its scenario SCN-001 is ignored";
    let marker = "crates/orders/tests/orders.rs:48: REQ-001 is covered and the test \
                  `get_orders_42_is_called` of its scenario SCN-001 holds its marker";
    for correction in [scaffolded, half] {
        assert!(
            correction.contains("a covered requirement's scenarios are tests that run and pass")
                && correction.contains(ignored),
            "the correction carries `{ignored}`: {correction}"
        );
    }
    assert!(scaffolded.contains(marker), "the scaffolded test holds its marker: {scaffolded}");
    assert!(!half.contains("holds its marker"), "the half-filled test has none: {half}");
    assert_eq!(report.covered, ["REQ-001"]);
    assert_eq!(
        text(&project, "crates/orders/tests/orders.rs"),
        OMNIA_TESTS.replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        "the test runs"
    );

    // missing #[tokio::test] attribute
    let attributed_marker = format!("#[tokio::test]\n{OMNIA_TEST_MARKER}");
    let attributed_filled = format!("#[tokio::test]\n{OMNIA_TEST_FILLED}");
    let fix = repair_scenario_test(&attributed_marker, OMNIA_TEST_FILLED, &attributed_filled).await;
    let unattributed = "crates/orders/tests/orders.rs:39: REQ-001 is covered and the test \
                        `get_orders_42_is_called` of its scenario SCN-001 carries no `#[tokio::test]`";
    assert!(fix.contains(unattributed), "the correction carries `{unattributed}`: {fix}");
    assert!(!fix.contains("is ignored"), "the filled test is not ignored: {fix}");
    assert!(!fix.contains("holds its marker"), "the filled test holds none: {fix}");

    // unfilled path-parameter placeholder
    let with_placeholder = r#"async fn get_orders_42_is_called() {
    let id = "<id>";
    let runtime = boot(backends().await).await;
    let request = Request::get(format!("/orders/{id}"))
        .body(Bytes::new())
        .expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], "42");
}
"#;
    let fix = repair_scenario_test(OMNIA_TEST_MARKER, with_placeholder, OMNIA_TEST_FILLED).await;
    let placeholder = "crates/orders/tests/orders.rs:41: REQ-001 is covered and the test \
                       `get_orders_42_is_called` of its scenario SCN-001 leaves the placeholder `\"<id>\"` unfilled";
    assert!(fix.contains(placeholder), "the correction carries `{placeholder}`: {fix}");
}

async fn repair_scenario_test(find: &str, bad: &str, good: &str) -> String {
    let project = omnia_tree().await;
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([
                Edit::new(
                    "crates/orders/src/orders.rs",
                    OMNIA_HANDLER_MARKER,
                    OMNIA_HANDLER_FILLED,
                ),
                Edit::new("crates/orders/tests/orders.rs", find, bad),
            ])],
        )
        .calling(1, [edit_files([Edit::new("crates/orders/tests/orders.rs", bad, good)])]);

    let report = OMNIA
        .build_work(&project, &model, &omnia_work())
        .await
        .expect("the repaired test is accepted");
    model.assert_exhausted();

    let fix = correction(&model);
    assert!(
        fix.contains("a covered requirement's scenarios are tests that run and pass"),
        "the correction carries the scenario check header: {fix}"
    );
    assert_eq!(report.covered, ["REQ-001"]);
    assert_eq!(
        text(&project, "crates/orders/tests/orders.rs"),
        OMNIA_TESTS.replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        "the test stands filled under its attribute"
    );
    fix
}

// Files written outside the build's crates and lists are refused as strays,
// while declared sibling modules and `Cargo.lock` pass.
#[tokio::test]
async fn stray_files() {
    let project = omnia_tree().await;
    let written = [
        File::new("NOTES.md", "# Working notes\n"),
        File::new("crates/common/src/orders.rs", "//! Misplaced.\n"),
        File::new("crates/orders/src/pricing.rs", "//! Prices an order.\n"),
        File::new("Cargo.lock", "# generated\n"),
    ];
    let first = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "crates/orders/src/pricing.rs", "NOTES.md", "crates/common/src/orders.rs"]}"#;
    let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "crates/orders/src/pricing.rs"]}"#;
    let model = ScriptedModel::answering([first, repaired])
        .calling(
            0,
            [
                write_files(written),
                edit_files([fill_function()]),
                declare_module("orders", "orders", "pricing"),
            ],
        )
        .calling(1, [delete_files(["NOTES.md", "crates/common/src/orders.rs"])]);

    let report = OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "a build lands in the stem crates and the lines it adds to the lists, and nothing \
         beside them",
        "NOTES.md: written beside the build's crates",
        "crates/common/src/orders.rs: written beside the build's crates",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["crates/orders/src/pricing.rs:", "Cargo.lock"] {
        assert!(!correction.contains(absent), "`{absent}` is no stray: {correction}");
    }
    assert!(project.read("NOTES.md").is_none(), "the stray is removed");
    assert_eq!(report.covered, ["REQ-001"]);
    assert_eq!(
        report.written,
        [
            "Cargo.lock",
            "crates/orders/src/lib.rs",
            "crates/orders/src/orders.rs",
            "crates/orders/src/pricing.rs"
        ],
        "the report names what the tools wrote and the tree holds"
    );
}

// A build of `start` requirements carrying no route lays no crate and no
// route, only the startup suite, and its turn is told the seed and the host
// are `start`. A turn covering nothing is accepted and claims nothing.
#[tokio::test]
async fn start_only() {
    let project = omnia_tree().await;
    let mut work = work_for(&["start.refuse-without-secret", "start.listen-port"]);
    work.requirements[1].scenarios =
        vec![scenario(&[], "the service starts", "it listens on the configured port")];
    let before = files_under(project.path());
    let model = ScriptedModel::answering([EMPTY_REPORT]);

    let report = OMNIA.build_work(&project, &model, &work).await.expect("built laying the suite");
    model.assert_exhausted();

    let brief = &model.seen()[0].messages[0];
    assert!(
        brief.contains("The `start` stem (REQ-001, REQ-002): the seed and the host are `start`"),
        "the brief says the seed and the host are `start`: {brief}"
    );
    assert!(report.covered.is_empty(), "nothing is covered: {:?}", report.covered);
    assert!(report.written.is_empty(), "the turn wrote nothing: {:?}", report.written);
    let mut laid = before;
    laid.extend(["build.rs", START_TESTS, "tests/support/mod.rs"].map(str::to_owned));
    assert_eq!(files_under(project.path()), laid, "the startup suite alone is laid");
    let suite = text(&project, START_TESTS);
    assert_eq!(
        suite.matches("#[tokio::test]").count(),
        1,
        "one test, for the one scenario, still ignored: {suite}"
    );
    assert!(suite.contains("#[ignore = \"REQ-002 SCN-001: unfilled\"]"), "{suite}");
    assert!(!suite.contains("REQ-001"), "a requirement stating no scenario has no test");
    assert_eq!(text(&project, "Cargo.toml"), start_manifest(), "the harness lines and no other");
    assert_eq!(
        text(&project, "crates/common/src/topic.rs"),
        omnia_seed("crates/common/src/topic.rs"),
        "the topic table stands"
    );
}

// A build of `start` requirements alone, with no route a contract fixes and
// no stem to own them, lays one marked test per scenario in the root
// package's `tests/start.rs` and the harness booting the package's own
// compiled component, and leaves the static rungs and the topic table as
// they stand. Verification runs that file alone and decides each scenario
// in code: the filled one passes, the one left ignored fails.
#[tokio::test]
async fn startup_scenarios() {
    let project = omnia_tree().await;
    let before = files_under(project.path());
    let report = r#"{"covered": ["REQ-002"], "written": ["tests/start.rs"]}"#;
    let model =
        ScriptedModel::answering([report]).calling(0, [edit_files(super::fill_start_not_found())]);

    let built = OMNIA
        .build_work(&project, &model, &startup_work())
        .await
        .expect("the filled suite is accepted");
    model.assert_exhausted();

    assert_eq!(built.covered, ["REQ-002"]);
    assert!(built.written.iter().any(|path| path == START_TESTS), "{:?}", built.written);
    assert_eq!(
        text(&project, START_TESTS),
        START_SUITE
            .replace(START_IMPORTS, START_IMPORTS_FILLED)
            .replace(START_NOT_FOUND_MARKER, START_NOT_FOUND_FILLED),
        "one marked test per scenario, the filled one as the turn wrote it"
    );
    assert_eq!(text(&project, "build.rs"), START_BUILD, "the root build script");
    assert_eq!(text(&project, "tests/support/mod.rs"), start_support(), "the root harness");
    assert_eq!(text(&project, "Cargo.toml"), start_manifest(), "the harness lines and no other");
    let mut added = before.clone();
    added.extend(["build.rs", START_TESTS, "tests/support/mod.rs"].map(str::to_owned));
    assert_eq!(files_under(project.path()), added, "no stem crate, `start` crate, or route");
    for path in
        ["tests/routes.rs", "tests/messaging.rs", "crates/common/src/topic.rs", "src/lib.rs"]
    {
        assert_eq!(text(&project, path), omnia_seed(path), "`{path}` stands");
    }
    let brief = &model.seen()[0].messages[0];
    for carried in [
        "The `start` stem (REQ-001, REQ-002): the seed and the host are `start`, and no stem of \
         the build owns its requirements, so their scenarios are tests of the root package \
         `guest`, run over its own compiled component:",
        "- `tests/start.rs`: scaffolded.",
        "- `build.rs`, `tests/support/mod.rs`: scaffolded, the root component harness",
        "- `Cargo.toml`: the harness lines after `tower.workspace = true` added",
        "1. The test `the_service_starts` in `tests/start.rs`, key `REQ-001 SCN-001: arrange, \
         act, assert`",
        "2. The test `get_nothing_here_is_requested` in `tests/start.rs`, key `REQ-002 SCN-001: \
         arrange, act, assert`",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }

    let model = ScriptedModel::default();
    let assignment = startup_work().assignment();
    let toolchain = super::passing(&project);
    let verdict = OMNIA
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("a failed verdict is an answer");

    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    assert!(
        toolchain.argvs().contains(
            &["env", "cargo", "test", "-p", "guest", "--test", "start"].map(str::to_owned).to_vec()
        ),
        "the root package's startup target ran alone: {:?}",
        toolchain.argvs()
    );
    let [refuse, not_found] = verdict.checks.as_slice() else {
        panic!("one check per scenario: {:?}", verdict.checks);
    };
    assert_eq!(
        (not_found.obligation.as_str(), not_found.scenario.as_deref(), not_found.status),
        ("REQ-002", Some("SCN-001"), Status::Passed)
    );
    assert_eq!(not_found.provenance, Provenance::Code);
    assert_eq!(not_found.command, "cargo test -p guest --test start");
    assert_eq!(
        (refuse.obligation.as_str(), refuse.status, refuse.provenance),
        ("REQ-001", Status::Failed, Provenance::Code)
    );
    assert!(
        refuse.output.contains("`the_service_starts` in `tests/start.rs` is ignored"),
        "{}",
        refuse.output
    );
    assert_eq!(verdict.unmet(&assignment).len(), 1, "the unobservable scenario stays unmet");
}

// A startup scenario whose test is missing, ignored, or failing fails in
// code, and a marked test in `tests/start.rs` stands for no requirement
// outside `start` and for no `start` requirement a contracted route relays
// under a stem. A file outside the build's packages and any file under
// `crates/start/` are still refused.
#[tokio::test]
async fn startup_failures() {
    let project = omnia_tree().await;
    let mut work = work_for(&[
        "start.refuse-without-secret",
        "start.not-found",
        "orders.read",
        "start.health-live",
    ]);
    work.requirements[0].scenarios = vec![
        scenario(&[], "the secret is missing", "it refuses to run"),
        super::Scenario {
            id: "SCN-002".to_owned(),
            ..scenario(&[], "the secret is empty", "it refuses to run")
        },
    ];
    work.requirements[1].scenarios =
        vec![scenario(&[], "GET /nothing-here is requested", "the status is 404")];
    work.requirements[2].scenarios =
        vec![scenario(&[], "GET /orders/42 is requested", "the order is answered")];
    work.requirements[3].scenarios =
        vec![scenario(&[], "GET /health/live is requested", "the process is live")];
    let mut startup = work.clone();
    startup.requirements.truncate(2);
    work.route(3, "GET", "/health/live");

    refuse_strays(&project, &startup).await;

    // one test failing, one ignored, one missing, and one each for `orders.read`
    // and the routed `start.health-live`
    let laid = text(&project, START_TESTS);
    let failing = "async fn the_secret_is_missing() {\n    let runtime = boot(backends().await).await;\n    runtime.shutdown();\n    assert!(false);\n}\n";
    let suite = laid
        .replace(
            "#[ignore = \"REQ-001 SCN-001: unfilled\"]\nasync fn the_secret_is_missing() {\n    let runtime = boot(backends().await).await;\n    runtime.shutdown();\n    todo!(\"REQ-001 SCN-001: arrange, act, assert\")\n}\n",
            failing,
        )
        .replace("get_nothing_here_is_requested", "unknown_path")
        .replace("// REQ-002 start.not-found: SCN-001\n", "")
        .replace("#[ignore = \"REQ-002 SCN-001: unfilled\"]\n", "");
    let suite = format!(
        "{suite}\n// REQ-003 orders.read: SCN-001\n#[tokio::test]\nasync fn get_orders_42() {{}}\n\n// \
         REQ-004 start.health-live: SCN-001\n#[tokio::test]\nasync fn health_live() {{}}\n"
    );
    assert!(suite.contains(failing) && suite.contains("#[ignore = \"REQ-001 SCN-002"), "{suite}");
    project.write(START_TESTS, &suite);
    let toolchain = failing_loop(&project, "the_secret_is_missing", &[]).answering(
        &["env", "cargo", "test", "-p", "guest", "--test", "start"],
        exit(
            101,
            "test the_secret_is_missing ... FAILED\ntest the_secret_is_empty ... ignored\ntest \
             unknown_path ... ok\ntest get_orders_42 ... ok\ntest health_live ... ok",
            "",
        ),
    );
    let model = ScriptedModel::default();
    let assignment = super::uncontracted(work.assignment());
    let verdict = OMNIA
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("a failed verdict is an answer");

    assert!(model.seen().is_empty(), "code decided every obligation: {:?}", model.seen());
    let outcome = |requirement: &str, scenario: &str| {
        let check = verdict
            .checks
            .iter()
            .find(|check| {
                check.obligation == requirement && check.scenario.as_deref() == Some(scenario)
            })
            .unwrap_or_else(|| panic!("a check of {requirement} {scenario}: {:?}", verdict.checks));
        assert_eq!(
            (check.status, check.provenance),
            (Status::Failed, Provenance::Code),
            "{check:?}"
        );
        check.output.clone()
    };
    assert!(outcome("REQ-001", "SCN-001").contains("test the_secret_is_missing ... FAILED"));
    assert!(
        outcome("REQ-001", "SCN-002")
            .contains("`the_secret_is_empty` in `tests/start.rs` is ignored")
    );
    for (requirement, scenario) in
        [("REQ-002", "SCN-001"), ("REQ-003", "SCN-001"), ("REQ-004", "SCN-001")]
    {
        let output = outcome(requirement, scenario);
        assert!(output.contains(&format!("is marked {requirement} {scenario}")), "{output}");
    }
    assert_eq!(verdict.unmet(&assignment).len(), 5, "every scenario is unmet");
}

// A `start`-only build over `project` whose turn writes a stray root file
// and a `start` crate, refused and then removed.
async fn refuse_strays(project: &Scratch, work: &Work) {
    let strays = [
        File::new("tests/other.rs", "//! Stray.\n"),
        File::new("crates/start/Cargo.toml", "[package]\nname = \"start\"\n"),
        File::new("crates/start/src/lib.rs", "//! The `start` stem.\n"),
    ];
    let removed = ["tests/other.rs", "crates/start/Cargo.toml", "crates/start/src/lib.rs"];
    let model = ScriptedModel::answering([EMPTY_REPORT, EMPTY_REPORT])
        .calling(0, [write_files(strays)])
        .calling(1, [delete_files(removed)]);
    OMNIA.build_work(project, &model, work).await.expect("the repaired tree is accepted");
    model.assert_exhausted();
    let refused = correction(&model);
    for line in [
        "tests/other.rs: written beside the build's crates",
        "`crates/start/` is written for `start`, which the seed and the host are",
    ] {
        assert!(refused.contains(line), "the correction carries `{line}`: {refused}");
    }
}

// The loop over `project` with its workspace tests reporting `failed` failed,
// then each of `files`, `(package, target, output)`, run alone and passing.
pub fn failing_loop(project: &Scratch, failed: &str, files: &[(&str, &str, &str)]) -> Toolchain {
    project.write(GUEST_WASM, "\0asm");
    let toolchain = Toolchain::new()
        .answering(&OMNIA_LINT, exit(0, "", ""))
        .answering(&OMNIA_TEST, exit(101, &format!("test {failed} ... FAILED"), ""))
        .answering(&OMNIA_GUEST, exit(0, "", ""))
        .answering(&OMNIA_NIGHTLY, exit(1, "", "error: toolchain 'nightly' is not installed"));
    files.iter().fold(toolchain, |toolchain, (package, target, output)| {
        toolchain.answering(
            &["env", "cargo", "test", "-p", package, "--test", target],
            exit(0, output, ""),
        )
    })
}

// The root manifest's startup harness lines are no drift while the suite
// stands and they stand whole where the adapter lays them, beside a stem's
// line too; tampered, misplaced, partial, or joined by any other edit, or
// with no suite, the manifest drifts and is refused, and while the suite
// stands the refusal says to keep or restore them, dropped ones included. A
// later `start`-only build lays no second copy over harness lines that stand
// in another form.
#[tokio::test]
async fn startup_manifest() {
    let harness_lines = START_HARNESS.strip_prefix(START_HARNESS_ANCHOR).expect("anchored");
    let tampered = tampered_manifest();
    let misplaced = format!("{}\n{harness_lines}", omnia_seed("Cargo.toml").trim_end());
    let partial = start_manifest().replace("serde_json.workspace = true\n", "");
    let unrelated = start_manifest().replace(OMNIA_PIN, "omnia-sdk = \"0.0.0\"\n");
    // the template's blank line after the harness moved down, the harness whole
    let shifted = start_manifest()
        .replacen(
            "features = [\"build\"] }\n\n[dependencies]\n",
            "features = [\"build\"] }\n[dependencies]\n",
            1,
        )
        .replacen("\n[workspace]\n", "\n\n[workspace]\n", 1);
    assert_ne!(shifted, start_manifest(), "the blank line moved");
    for (case, manifest, suite) in [
        ("tampered", tampered, true),
        ("misplaced", misplaced, true),
        ("partial", partial, true),
        ("unrelated", unrelated.clone(), true),
        ("shifted", shifted, true),
        ("dropped", omnia_seed("Cargo.toml"), true),
        ("without its suite", start_manifest(), false),
    ] {
        let project = startup_tree().await;
        if !suite {
            std::fs::remove_file(project.path().join(START_TESTS)).expect("the suite is laid");
        }
        project.write("Cargo.toml", &manifest);
        let restored = if suite { start_manifest() } else { omnia_seed("Cargo.toml") };

        let refused =
            build_repaired(&project, [write_files([File::new("Cargo.toml", &restored)])]).await;

        let refusal = if case == "dropped" {
            "the root `Cargo.toml` lacks the startup suite's harness lines"
        } else {
            "the root `Cargo.toml` changed outside its stem list"
        };
        assert!(refused.contains(refusal), "the {case} manifest is refused: {refused}");
        assert_eq!(
            refused.contains("`tests/start.rs` stands, so its harness lines stand too")
                && refused.contains(harness_lines.trim_end()),
            suite,
            "the harness is named to keep or restore while the suite stands, {case}: {refused}"
        );
    }

    // no second copy over harness lines standing in another form
    let project = startup_tree().await;
    project.write("Cargo.toml", tampered_manifest());
    let brief = super::brief_of(&project, &startup_work()).await;
    assert_eq!(
        text(&project, "Cargo.toml"),
        tampered_manifest(),
        "the manifest is left for the check"
    );
    assert!(
        brief.contains(
            "- `Cargo.toml`: the harness lines after `tower.workspace = true` not added, since \
             the manifest holds some of them in another form; put them back whole where the \
             check's finding spells them."
        ),
        "the brief says the harness is to be restored: {brief}"
    );

    // a later stem's line beside the harness is no drift
    let project = startup_tree().await;
    scaffold_work(&project, &work()).await;
    assert_eq!(
        text(&project, "Cargo.toml"),
        start_manifest().replace(
            OMNIA_PATH_CRATE_ANCHOR,
            &format!("{OMNIA_PATH_CRATE_ANCHOR}{OMNIA_PATH_CRATE_LINE}")
        ),
        "the harness lines and the stem's line"
    );
}

// The harness lines with one dependency's features changed.
fn tampered_manifest() -> String {
    start_manifest().replace("features = [\"build\"]", "features = [\"build\", \"host\"]")
}

#[tokio::test]
async fn verify() {
    OMNIA.failed(&omnia_tree().await, &work(), FAILED).await;
}

// A verification over a tree the layout's rules refuse is refused whole,
// since a verification may not repair the tree it judges.
#[tokio::test]
async fn verify_refuses_drift() {
    let project = omnia_tree().await;
    project.write("crates/common/src/lib.rs", "//! Edited.\n");
    let model = ScriptedModel::answering([work().passed().as_str()]);

    let error = OMNIA.verify(&project, &model, &work()).await.expect_err("the drift refuses");
    model.assert_exhausted();

    assert_eq!(error.kind(), ErrorKind::BadRequest, "{error}");
    assert!(
        error.to_string().contains("`crates/common/src/lib.rs` is a static file of the template"),
        "the refusal names the drift: {error}"
    );
}

// A build refuses modified or missing static template files with a diff for
// edits and the full body for deletions.
#[tokio::test]
async fn static_drift() {
    let project = omnia_tree().await;
    std::fs::remove_file(project.path().join("examples/runtime.rs"))
        .expect("the seed scaffolded it");
    let common = omnia_seed("crates/common/src/lib.rs");
    let first = common.lines().next().expect("the common entry opens with a line");
    let runtime = omnia_seed("examples/runtime.rs");
    let model = ScriptedModel::answering([EMPTY_REPORT, EMPTY_REPORT])
        .calling(
            0,
            [edit_files([Edit::new("crates/common/src/lib.rs", first, "//! Edited by a repair.")])],
        )
        .calling(
            1,
            [
                write_files([File::new("examples/runtime.rs", &runtime)]),
                edit_files([Edit::new(
                    "crates/common/src/lib.rs",
                    "//! Edited by a repair.",
                    first,
                )]),
            ],
        );

    OMNIA.build_work(&project, &model, &no_work()).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "`crates/common/src/lib.rs` is a static file of the template and differs from how the \
         template spells it",
        &format!("- {first}"),
        "+ //! Edited by a repair.",
        "`examples/runtime.rs` is a static file of the template the tree lacks",
        runtime.lines().next().expect("the runtime opens with a line"),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for path in ["crates/common/src/lib.rs", "examples/runtime.rs"] {
        assert_eq!(text(&project, path), omnia_seed(path), "`{path}` is the template's again");
    }
}

// Editing a workspace pin in the root `Cargo.toml` is refused as drift outside
// the stem list, while the scaffolded stem entry stands.
#[tokio::test]
async fn root_manifest() {
    let project = omnia_tree().await;
    let report =
        r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "Cargo.toml"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(0, [edit_files([fill_function(), Edit::new("Cargo.toml", OMNIA_PIN, PIN_EDITED)])])
        .calling(1, [edit_files([Edit::new("Cargo.toml", PIN_EDITED, OMNIA_PIN)])]);

    let report = OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "the root `Cargo.toml` changed outside its stem list",
        &format!("- {}", OMNIA_PIN.trim_end()),
        &format!("+ {}", PIN_EDITED.trim_end()),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    assert!(
        !correction.contains(OMNIA_PATH_CRATE_LINE.trim_end()),
        "the stem's line is the list's and no drift: {correction}"
    );
    assert!(report.written.iter().any(|path| path == "Cargo.toml"), "the manifest is reported");
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders(),
        "the pin stands as the seed spells it and the stem's line is kept"
    );
}

// Verify refuses `crates/start/` and lifecycle fns (`fn run`) in stem modules,
// leaving test files and host-boundary lints to clippy.
#[tokio::test]
async fn verify_process() {
    let project = omnia_tree().await;
    project.write("crates/start/Cargo.toml", "[package]\nname = \"start\"\n");
    project.write("crates/start/src/lib.rs", "//! The `start` stem.\n");
    project.write("crates/orders/Cargo.toml", OMNIA_MANIFEST);
    project.write(
        "crates/orders/src/consuming.rs",
        r#"#![allow(clippy::pedantic)]
//! Consumes orders.

use std::env;

pub fn consume() {
    let _ = env::var("PORT");
    tokio::spawn(async {});
    std::thread::sleep(std::time::Duration::from_secs(1));
}
"#,
    );
    project.write(
        "crates/orders/src/main_loop.rs",
        "//! The loop.\n\npub fn run() {\n    loop {}\n}\n",
    );
    project.write("crates/orders/tests/runner.rs", "#[test]\nfn run() {}\n");
    let removed =
        ["crates/start/Cargo.toml", "crates/start/src/lib.rs", "crates/orders/src/main_loop.rs"];

    let correction = build_repaired(&project, [delete_files(removed)]).await;

    for line in [
        "`crates/start/` is written for `start`, which the seed and the host are and no crate of \
         the tree ever is",
        "crates/start/Cargo.toml\ncrates/start/src/lib.rs",
        "a module is the process the source was",
        "crates/orders/src/main_loop.rs:3: a run of its own (`fn run`)",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["main_loop.rs:4", "consuming.rs", "tests/"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    for path in removed {
        assert!(project.read(path).is_none(), "`{path}` is removed");
    }
}

// Root `[dependencies]` path entries whose crate directory lacks a manifest are
// refused at verify until removed.
#[tokio::test]
async fn dangling_crate() {
    let project = omnia_tree().await;
    project.write("crates/orders/Cargo.toml", OMNIA_MANIFEST);
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n");
    let start_path = "start = { path = \"crates/start\" }\n";
    let manifest = omnia_seed("Cargo.toml").replace(
        OMNIA_PATH_CRATE_ANCHOR,
        &format!("{OMNIA_PATH_CRATE_ANCHOR}{OMNIA_PATH_CRATE_LINE}{start_path}"),
    );
    let number = line_of(&manifest, start_path.trim_end());
    project.write("Cargo.toml", &manifest);

    let correction =
        build_repaired(&project, [edit_files([Edit::new("Cargo.toml", start_path, "")])]).await;

    for line in [
        "the root manifest's stem list names a crate the tree holds for each stem, and no other",
        &format!("Cargo.toml:{number}: `start` names `crates/start`, which the tree lacks"),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["`orders` names", "`common` names", "changed outside its stem list"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders(),
        "the dangling line is gone and the stem's stands"
    );
}

#[tokio::test]
async fn fixed_upstream_setting() {
    let mut work = omnia_work();
    work.design = "REQ-001: Read the rate from `https://rates.example/{id}`.".to_owned();
    fixed_address(&work, "/{id}", "get(url)").await;
    work.design = "Read the rate from `https://rates.example/rates/{id}`.".to_owned();
    fixed_address(&work, "/rates/{id}", "get(url)").await;
    fixed_address(&work, "/rates/{id}?base=EUR", "get(url)").await;
    work.design =
        "Use the upstream address `https://rates.example/rates/{id}?base=EUR`.".to_owned();
    for call in ["put(&url)", "patch(url.as_str())", "delete(url.clone())"] {
        fixed_address(&work, "/rates/{id}", call).await;
    }
    work.design.clear();
    work.contract_for(&[0], "Read the rate from `https://rates.example/{id}`.");
    fixed_address(&work, "/{id}", "get(url)").await;
}

async fn fixed_address(work: &Work, path: &str, call: &str) {
    let project = omnia_tree().await;
    let mut assignment = work.assignment();
    assignment.operations.retain(|op| op.id() != "ADR-001");
    let module = "crates/orders/src/orders.rs";
    let tests = "crates/orders/tests/orders.rs";
    let settings = r#"#[derive(omnia_sdk::Settings)]
#[setting(prefix = "RATE_")]
struct Rates {
    #[setting(key = "QUOTES_ENDPOINT")]
    url: String,
}
"#;
    let load = "let rates = Rates::load().await?;";
    let read = format!(
        "    {load}\n    let url = format!(\"{{}}{path}\", rates.url.as_str().trim_end_matches('/'));\n    \
         let _ = omnia_sdk::http::{call}.fetch().await?;\n    Ok(Json(ReadOutput {{}}))\n"
    );
    let seeded = r#"backends().await.config([("QUOTES_ENDPOINT", "https://rates.example")])"#;
    let candidate = OMNIA_MODULE
        .replace(OMNIA_HANDLER_MARKER, &read)
        .replace("pub struct ReadOutput {}", &format!("pub struct ReadOutput {{}}\n\n{settings}"));
    let report = r#"{"covered":["REQ-001"],"written":["crates/orders/src/orders.rs","crates/orders/tests/orders.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [write_files([
                File::new(module, &candidate),
                File::new(
                    tests,
                    OMNIA_TESTS
                        .replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED)
                        .replace("boot(backends().await)", &format!("boot({seeded})")),
                ),
            ])],
        )
        .calling(
            1,
            [edit_files([
                Edit::new(module, load, "const BASE: &str = \"https://rates.example\";"),
                Edit::new(module, "rates.url.as_str().trim_end_matches('/')", "BASE"),
                Edit::new(module, settings, ""),
                Edit::new(tests, seeded, "backends().await"),
            ])],
        );

    let accepted = OMNIA.build_assignment(&project, &model, assignment).await.expect("fixed URL");
    model.assert_exhausted();
    let finding = correction(&model);
    let at = line_of(&candidate, load);
    assert!(
        finding.contains(&format!("{module}:{at}: required setting `QUOTES_ENDPOINT`")),
        "{finding}"
    );
    assert!(!finding.contains(&format!("{tests}:")), "{finding}");
    assert_eq!(accepted.covered, ["REQ-001"]);
    assert!(text(&project, module).contains("const BASE: &str = \"https://rates.example\";"));
    assert!(!text(&project, tests).contains("QUOTES_ENDPOINT"));
}

#[tokio::test]
async fn additional_caller_header() {
    let project = omnia_tree().await;
    let mut work = work_for(&["quotes.lookup"]);
    work.requirements[0].statement =
        "Identify the caller by the X-Client header. Permission to read quotes is [unknown]."
            .to_owned();
    work.design = "Send the X-Scope header upstream.".to_owned();
    let module = "crates/quotes/src/quotes.rs";
    let tests = "crates/quotes/tests/quotes.rs";
    let source = r#"use axum::{http::HeaderMap, routing::get};
use omnia_sdk::{Handlers, Result, bad_request};
pub(crate) fn handlers() -> Handlers {
    Handlers::new().route("/quotes", get(lookup))
}
// REQ-001 quotes.lookup
pub(crate) async fn lookup(headers: HeaderMap) -> Result<()> {
    let _client = headers.get("x-client").ok_or_else(|| bad_request!("client"))?;
    if !headers.contains_key("x-scope") {
        return Err(bad_request!("scope"));
    }
    Ok(())
}
"#;
    let test = r#"#[tokio::test]
async fn lookup() {
    let request = axum::http::Request::get("/quotes")
        .header("X-Client", "west").header("X-Scope", "read")
        .body(bytes::Bytes::new()).unwrap();
    let runtime = support::boot(omnia_test::host::Backends::defaults().await).await;
    let response = omnia_test::host::send(&runtime, request).await.unwrap();
    assert!(response.status().is_success());
}
mod support;
"#;
    let report = r#"{"covered":[],"written":["crates/quotes/src/quotes.rs","crates/quotes/tests/quotes.rs","crates/quotes/src/lib.rs"]}"#;
    let presence = r#"!headers.contains_key("x-scope")"#;
    let value = r#"headers.get("x-scope").filter(|v| !v.is_empty()).map(|v| v.as_bytes()) != Some(b"read".as_slice())"#;
    let model = ScriptedModel::answering([report, report, report])
        .calling(
            0,
            [
                write_files([File::new(module, source), File::new(tests, test)]),
                edit_files([Edit::new(
                    "crates/quotes/src/lib.rs",
                    "Handlers::from([])",
                    "Handlers::from([quotes::handlers()])",
                )]),
            ],
        )
        .calling(1, [edit_files([Edit::new(module, presence, value)])])
        .calling(
            2,
            [edit_files([
                Edit::new(
                    module,
                    source[source.find("    if !").unwrap()..].replace(presence, value),
                    "    todo!(\"REQ-001 quotes.lookup: permission\")\n}\n",
                ),
                Edit::new(tests, test, "mod support;\n"),
            ])],
        );

    let accepted = OMNIA.build_work(&project, &model, &work).await.expect("permission left open");
    model.assert_exhausted();
    let findings = corrections(&model);
    assert_eq!(findings.len(), 2, "{findings:?}");
    let at = line_of(source, "contains_key");
    for finding in findings {
        assert!(
            finding.contains(&format!("{module}:{at}: required caller header `x-scope`")),
            "{finding}"
        );
        assert!(!finding.contains("x-client"), "{finding}");
    }
    assert_eq!(accepted.covered, Vec::<String>::new());
    assert!(!text(&project, module).contains("x-scope"));
}

#[tokio::test]
async fn gated_methods() {
    let project = omnia_tree().await;
    let mut work = work_for(&["quotes.lookup"]);
    work.design = "Authenticate under /quotes with a bearer token. Identify the tenant by the \
                   X-Tenant header. Permission is [unknown]."
        .to_owned();
    let module = "crates/quotes/src/quotes.rs";
    let source = r#"use axum::{http::{HeaderMap, HeaderName, header}, routing::get};
use omnia_sdk::{Handlers, Result, bad_request};
const PROOF: &str = "X-Proof";
pub(crate) fn handlers() -> Handlers {
    Handlers::new().route("/quotes", get(lookup).post(place))
}
async fn authenticate(headers: &HeaderMap) -> Result<()> {
    headers.get(header::AUTHORIZATION).ok_or_else(|| bad_request!("identity"))?;
    headers.get("x-tenant").ok_or_else(|| bad_request!("tenant"))?;
    headers.get(PROOF).ok_or_else(|| bad_request!("proof"))?;
    Ok(())
}
fn scope(headers: &HeaderMap) -> Result<()> {
    headers.get(HeaderName::from_static("x-scope")).ok_or_else(|| bad_request!("scope"))?;
    Ok(())
}
pub(crate) async fn lookup(headers: HeaderMap) -> Result<()> {
    authenticate(&headers).await?;
    let _ = scope(&headers);
    todo!("REQ-001 quotes.lookup: permission")
}
pub(crate) async fn place(headers: HeaderMap) -> Result<()> {
    authenticate(&headers).await?;
    scope(&headers)?;
    headers.get("x-zone").ok_or_else(|| bad_request!("zone"))?;
    todo!("REQ-001 quotes.lookup: permission")
}
"#;
    let report =
        r#"{"covered":[],"written":["crates/quotes/src/quotes.rs","crates/quotes/src/lib.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [
                write_files([File::new(module, source)]),
                edit_files([Edit::new(
                    "crates/quotes/src/lib.rs",
                    "Handlers::from([])",
                    "Handlers::from([quotes::handlers()])",
                )]),
            ],
        )
        .calling(
            1,
            [edit_files([
                Edit::new(
                    module,
                    "    headers.get(PROOF).ok_or_else(|| bad_request!(\"proof\"))?;\n",
                    "",
                ),
                Edit::new(module, "    scope(&headers)?;\n", ""),
                Edit::new(
                    module,
                    "    headers.get(\"x-zone\").ok_or_else(|| bad_request!(\"zone\"))?;\n",
                    "",
                ),
            ])],
        );
    OMNIA.build_work(&project, &model, &work).await.expect("gate corrected");
    model.assert_exhausted();
    let finding = correction(&model);
    for method in ["GET", "POST"] {
        assert!(
            finding.contains(&format!("`x-proof` is not specified for {method} /quotes")),
            "{finding}"
        );
    }
    for name in ["x-scope", "x-zone"] {
        assert!(
            finding.contains(&format!("`{name}` is not specified for POST /quotes")),
            "{finding}"
        );
    }
    assert_eq!(finding.matches("required caller header").count(), 4, "{finding}");
}

#[tokio::test]
async fn grounded_inputs() {
    let project = omnia_tree().await;
    let mut work = omnia_work();
    work.contract(0, "Route: GET /orders/{id}\nRequire the caller headers X-Client and X-Region.");
    work.design = "Authenticate under /orders using a bearer token. Reject missing credentials with 401.\n\n\
                   The deployment configures the upstream address. In staging, read rates \
                   from https://staging.example/rates. Read RATES_LIMIT and CLIENT_KEY from settings."
        .to_owned();
    let mut assignment = work.assignment();
    assignment.operations.retain(|op| op.id() == "REQ-001");
    assignment.specification.contracts.push(recorded_example(
        "CON-002",
        "REQ-001",
        super::MISSING_EXAMPLE,
    ));
    let module = "crates/orders/src/orders.rs";
    let reads = r#"    let settings = Rates::load().await?;
    headers.get("accept").ok_or(GateError::Unauthorized)?;
    let client = headers.get("x-client").and_then(|v| v.to_str().ok())
        .ok_or_else(|| omnia_sdk::bad_request!("client"))?;
    let Some(_) = headers.get("X-REGION") else {
        return Err(GateError::Unauthorized);
    };
    let trace = headers.get("x-trace").and_then(|v| v.to_str().ok());
    let region = omnia_sdk::config::get("REGION").await?;
    let data = std::collections::HashMap::from([("x-price", 1)]);
    let price = data.get("x-price").ok_or_else(|| omnia_sdk::bad_request!("price"))?;
    let _ = (&id, client, trace, region, price, settings.limit, settings.locale);
    omnia_sdk::http::get(settings.url).header("x-key", settings.secret).fetch().await?;
    Ok(Json(ReadOutput {}))
"#;
    let settings = r#"pub struct ReadOutput {}

#[derive(omnia_sdk::Settings)]
#[setting(prefix = "RATES_")]
struct Rates {
    url: String,
    limit: usize,
    #[setting(key = "CLIENT_KEY")]
    secret: String,
    locale: std::option::Option<String>,
}
"#;
    let report = r#"{"covered":[],"written":["crates/orders/src/orders.rs"]}"#;
    let model = ScriptedModel::answering([report]).calling(
        0,
        [edit_files([
            Edit::new(module, "pub struct ReadOutput {}", settings),
            Edit::new(
                module,
                "    let _ = headers;\n    todo!(\"authenticate: the gate under /orders\")",
                "    headers.get(\"authorization\").ok_or(GateError::Unauthorized)?;\n    Ok(())",
            ),
            Edit::new(module, OMNIA_HANDLER_MARKER, reads),
        ])],
    );
    let accepted =
        OMNIA.build_assignment(&project, &model, assignment).await.expect("supported inputs");
    model.assert_exhausted();
    assert_eq!(accepted.written, [module]);
    assert!(text(&project, module).contains(reads));
    assert!(text(&project, module).contains("authenticate(&headers).await?;"));
}

// An unrelated literal in a standing decision does not settle the
// partner's endpoint. Neither does it settle the wire name of a credential.
#[tokio::test]
async fn ambiguous_inputs() {
    let mut work = omnia_work();
    work.requirements[0].statement =
        "Look up the order with a partner. Require the X-Client caller header and a second \
         caller credential header [unknown]."
            .to_owned();
    let module = "crates/orders/src/orders.rs";
    let settings = r"pub struct ReadOutput {}

#[derive(omnia_sdk::Settings)]
struct Partner {
    base: String,
}
";
    let reads = r#"    headers.get("x-client").ok_or_else(|| omnia_sdk::bad_request!("client"))?;
    headers.get("x-credential").ok_or_else(|| omnia_sdk::bad_request!("credential"))?;
    let partner = Partner::load().await?;
    let url = format!("{}/orders/{id}", partner.base);
    omnia_sdk::http::get(url).fetch().await?;
    Ok(Json(ReadOutput {}))
"#;
    let report = r#"{"covered":[],"written":["crates/orders/src/orders.rs"]}"#;
    let unrelated = "Read the rates from GET https://rates.example/rates/{currency}.";
    let bare = reads.replace("format!(\"{}/orders/{id}\", partner.base)", "partner.base");
    let parameter = reads.replace("/orders/{id}", "/{id}");
    let query = reads.replace("/orders/{id}", "/{id}?format=json");
    let two_requests = reads.replace(
        "    let url =",
        "    omnia_sdk::http::get(format!(\"{}/status\", partner.base)).fetch().await?;\n    let url =",
    );
    for (design, handler) in [
        (unrelated, reads),
        (unrelated, bare.as_str()),
        (unrelated, parameter.as_str()),
        ("Read from https://rates.example/rates/{currency}?format=json.", query.as_str()),
        ("Read the order, for example from https://partner.example/orders/{id}.", reads),
        ("Read from the default https://partner.example/orders/{id}.", reads),
        ("Read from an upstream such as https://partner.example/orders/{id}.", reads),
        ("Sample request: GET https://partner.example/orders/{id}.", reads),
        ("Read from e.g. GET https://partner.example/orders/{id}.", reads),
        ("The endpoint is [unknown]. Read from https://partner.example/orders/{id}.", reads),
        ("Read from https://a.example/orders/{id} or https://b.example/orders/{id}.", reads),
        ("Read from https://partner.example/orders/{id}.", two_requests.as_str()),
    ] {
        let project = omnia_tree().await;
        design.clone_into(&mut work.design);
        let model = ScriptedModel::answering([report]).calling(
            0,
            [edit_files([
                Edit::new(module, "pub struct ReadOutput {}", settings),
                Edit::new(module, "fn read(", "fn read(headers: axum::http::HeaderMap, "),
                Edit::new(module, OMNIA_HANDLER_MARKER, handler),
            ])],
        );
        let accepted = OMNIA
            .build_work(&project, &model, &work)
            .await
            .unwrap_or_else(|error| panic!("{design}: {error}"));
        model.assert_exhausted();
        assert_eq!(accepted.covered, Vec::<String>::new());
        assert!(text(&project, module).contains(handler), "{design}");
    }
}

// Required settings read directly via `config::require` or `config::get` +
// error are refused in favour of `#[derive(Settings)]`, while optional
// `config::get` reads pass.
#[tokio::test]
async fn direct_settings() {
    let project = omnia_tree().await;
    scaffold_work(&project, &omnia_work()).await;
    let path_constant = "pub(crate) const ORDERS_ID: &str = \"/orders/{id}\";\n";
    let key = "pub(crate) const ORDERS_RATE_URL: &str = \"ORDERS_RATE_URL\";\n";
    let reads = r#"    let rate_url: String = config::require(ORDERS_RATE_URL).await?;
    let token = config::get("ORDERS_TOKEN")
        .await?
        .ok_or_else(|| bad_request!("missing ORDERS_TOKEN"))?;
    let region = config::get("ORDERS_REGION").await?;
    let _ = (&id, &rate_url, &token, &region);
    Ok(Json(ReadOutput {}))
"#;
    let imported = "use omnia_sdk::{Handlers, Result, bad_request, config};\n";
    let module = text(&project, "crates/orders/src/orders.rs")
        .replace(path_constant, &format!("{path_constant}\n{key}"))
        .replace(OMNIA_HANDLER_MARKER, reads)
        .replace("use omnia_sdk::{Handlers, Result};\n", imported);
    project.write("crates/orders/src/orders.rs", &module);
    let settings = r#"// The settings the part reads: `ORDERS_RATE_URL`, `ORDERS_TOKEN`.
#[derive(Debug, Settings)]
#[setting(prefix = "ORDERS_")]
pub(crate) struct OrdersSettings {
    rate_url: String,
    token: String,
}
"#;
    let loaded = r#"    let settings = OrdersSettings::load().await?;
    let region = config::get("ORDERS_REGION").await?;
    let _ = (&id, &settings.rate_url, &settings.token, &region);
    Ok(Json(ReadOutput {}))
"#;

    let correction = build_repaired(
        &project,
        [edit_files([
            Edit::new("crates/orders/src/orders.rs", key, settings),
            Edit::new("crates/orders/src/orders.rs", reads, loaded),
            Edit::new(
                "crates/orders/src/orders.rs",
                imported,
                "use omnia_sdk::{Handlers, Result, Settings, config};\n",
            ),
        ])],
    )
    .await;

    let constant_at = line_of(&module, "config::require(ORDERS_RATE_URL)");
    let spelled_at = line_of(&module, "config::get(\"ORDERS_TOKEN\")");
    for line in [
        "a deployment setting a part requires is a field of its `#[derive(Settings)]` struct, \
         loaded once with `<Part>Settings::load().await?`",
        &format!(
            "crates/orders/src/orders.rs:{constant_at}: a required setting is read under the \
             `pub(crate) const ORDERS_RATE_URL` key"
        ),
        &format!(
            "crates/orders/src/orders.rs:{spelled_at}: a required setting is read under \
             `\"ORDERS_TOKEN\"` spelled at the read"
        ),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    assert!(!correction.contains("ORDERS_REGION"), "an optional read is no finding: {correction}");
    let repaired = text(&project, "crates/orders/src/orders.rs");
    assert!(
        repaired.contains(settings)
            && repaired.contains(loaded)
            && !repaired.contains("config::require"),
        "{repaired}"
    );
}

// Build refuses simulated process modules under a stem's `src/` and any crate
// under `crates/start*`, removing them during the build's own turn.
#[tokio::test]
async fn build_process() {
    let project = omnia_tree().await;
    let written = [File::new(
        "crates/orders/src/runner.rs",
        r"//! Runs the process (`fn start` in `struct App`).

/// Run it.
pub fn run() {
    loop {}
}
",
    )];
    let listed = Edit::new(
        "crates/orders/src/lib.rs",
        "pub mod orders;\n",
        "pub mod orders;\npub mod runner;\n",
    );
    let first = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/lib.rs", "crates/orders/src/orders.rs", "crates/orders/src/runner.rs"]}"#;
    let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/lib.rs", "crates/orders/src/orders.rs"]}"#;
    let model = ScriptedModel::answering([first, repaired])
        .calling(0, [write_files(written), edit_files([fill_function(), listed])])
        .calling(
            1,
            [
                edit_files([Edit::new("crates/orders/src/lib.rs", "pub mod runner;\n", "")]),
                delete_files(["crates/orders/src/runner.rs"]),
            ],
        );

    let report = OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let fix = correction(&model);
    for line in [
        "a module is the process the source was",
        "crates/orders/src/runner.rs:4: a run of its own (`fn run`)",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    for absent in ["runner.rs:1", "runner.rs:5", "reading.rs:1"] {
        assert!(!fix.contains(absent), "`{absent}` is no finding: {fix}");
    }
    assert!(project.read("crates/orders/src/runner.rs").is_none(), "the module is removed");
    assert!(
        !report.written.iter().any(|path| path == "crates/orders/src/runner.rs"),
        "a removed module is not reported: {:?}",
        report.written
    );

    assert_start_crates_refused().await;
}

async fn assert_start_crates_refused() {
    let project = omnia_tree().await;
    let start_path = "start = { path = \"crates/start\" }\n";
    let written = [
        File::new("crates/start/Cargo.toml", "[package]\nname = \"start\"\n"),
        File::new(
            "crates/start/src/lib.rs",
            r"//! The `start` stem.

pub mod start;

/// The stem's handlers.
pub fn handlers() -> omnia_sdk::Handlers {
    omnia_sdk::Handlers::from([start::handlers()])
}
",
        ),
        File::new(
            "crates/start/src/start.rs",
            r#"//! Startup helper.

use omnia_sdk::{config, keyvalue};

pub const START_BROKER_URL: &str = "START_BROKER_URL";
pub const TABLE_KEY: &str = "start.table";

/// Probe readiness.
pub async fn ready() -> omnia_sdk::Result<Vec<String>> {
    let _: Option<String> = config::get(START_BROKER_URL).await?;
    match keyvalue::default().await?.read(TABLE_KEY).await? {
        Some(_) => Ok(Vec::new()),
        None => Ok(Vec::new()),
    }
}
"#,
        ),
        File::new(
            "crates/start-prefetch/src/lib.rs",
            r#"//! Prefetches stops.

use omnia_sdk::{identity, keyvalue};

/// Load the stops into the store.
pub async fn load_stops(stops: &[u8]) -> omnia_sdk::Result<()> {
    let _ = identity::access_token("orders").await?;
    keyvalue::default().await?.write("orders.stops", stops, None).await
}
"#,
        ),
    ];
    let first = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "crates/start/Cargo.toml", "crates/start/src/lib.rs", "crates/start/src/start.rs", "crates/start-prefetch/src/lib.rs", "Cargo.toml"]}"#;
    let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs"]}"#;
    let model = ScriptedModel::answering([first, repaired])
        .calling(
            0,
            [
                write_files(written),
                edit_files([
                    fill_function(),
                    Edit::new(
                        "Cargo.toml",
                        OMNIA_PATH_CRATE_ANCHOR,
                        format!("{OMNIA_PATH_CRATE_ANCHOR}{start_path}"),
                    ),
                ]),
            ],
        )
        .calling(
            1,
            [
                edit_files([Edit::new("Cargo.toml", start_path, "")]),
                delete_files([
                    "crates/start/Cargo.toml",
                    "crates/start/src/lib.rs",
                    "crates/start/src/start.rs",
                    "crates/start-prefetch/src/lib.rs",
                ]),
            ],
        );

    let report = OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let fix = correction(&model);
    for line in [
        "`crates/start/` is written for `start`, which the seed and the host are and no crate of \
         the tree ever is",
        "crates/start-prefetch/src/lib.rs\ncrates/start/Cargo.toml\ncrates/start/src/lib.rs\n\
         crates/start/src/start.rs",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    for absent in [
        "`start::handlers()`",
        "crates/start/src/lib.rs:",
        "crates/start/src/start.rs:",
        "crates/start-prefetch/src/lib.rs:",
    ] {
        assert!(!fix.contains(absent), "`{absent}` is no finding: {fix}");
    }
    assert!(project.read("crates/start/src/start.rs").is_none(), "`crates/start/` is removed");
    assert!(
        project.read("crates/start-prefetch/src/lib.rs").is_none(),
        "`crates/start-prefetch/` is removed"
    );
    assert!(
        !report.written.iter().any(|path| path.starts_with("crates/start")),
        "removed `crates/start*` files are not reported: {:?}",
        report.written
    );
}

// Stem manifests may change only inside `[dependencies]`: altering `[lints]` or
// appending to `[dev-dependencies]` is refused with a diff.
#[tokio::test]
async fn stem_manifest() {
    let project = omnia_tree().await;
    let linted = "version.workspace = true\n\n[lints]\nworkspace = true\n";
    let unlinted = "version.workspace = true\nlints.workspace = true\n";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/Cargo.toml", "crates/orders/src/orders.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([
                fill_function(),
                Edit::new("crates/orders/Cargo.toml", linted, unlinted),
            ])],
        )
        .calling(1, [edit_files([Edit::new("crates/orders/Cargo.toml", unlinted, linted)])]);

    OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let fix = correction(&model);
    for line in [
        "a stem's manifest changes only inside `[dependencies]`",
        "`crates/orders/Cargo.toml`:",
        "- [lints]",
        "- workspace = true",
        "+ lints.workspace = true",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        OMNIA_MANIFEST,
        "the manifest inherits the lints as the adapter scaffolded it"
    );

    // extra dev-dependency moved to [dependencies]
    let project = omnia_tree().await;
    let dev_deps = "tokio.workspace = true\n";
    let widened = "tokio.workspace = true\nhttp.workspace = true\n";
    let fixed = "serde_json.workspace = true\n";
    let moved = "serde_json.workspace = true\nhttp.workspace = true\n";
    let using = "    let _ = http::StatusCode::OK;\n    Ok(())\n";
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([
                Edit::new("crates/orders/src/orders.rs", OMNIA_FUNCTION_MARKER, using),
                Edit::new("crates/orders/Cargo.toml", dev_deps, widened),
            ])],
        )
        .calling(
            1,
            [edit_files([
                Edit::new("crates/orders/Cargo.toml", widened, dev_deps),
                Edit::new("crates/orders/Cargo.toml", fixed, moved),
            ])],
        );

    OMNIA.build(&project, &model).await.expect("the moved line is accepted");
    model.assert_exhausted();

    let fix = correction(&model);
    for line in [
        "a stem's manifest changes only inside `[dependencies]`: `[package]`, `[lints]` with \
         `workspace = true`, `[[example]]`, `[build-dependencies]`, and \
         `[target.'cfg(not(target_arch = \"wasm32\"))'.dev-dependencies]` stand as the \
         adapter scaffolded them",
        "a crate a test alone needs (`http`, `jiff`, `uuid`) is never an extra dev-dependency",
        "`crates/orders/Cargo.toml`:\n+ http.workspace = true",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        format!("{OMNIA_MANIFEST}http.workspace = true\n"),
        "the test's crate is the last `[dependencies]` line"
    );
}

// Single-`data`-field `Deserialize` wrapper structs are refused at build, while
// multi-field and non-`Deserialize` structs pass.
#[tokio::test]
async fn data_wrapper() {
    let project = omnia_tree().await;
    let wrapped = r"#[derive(Debug, Clone, Deserialize)]
pub struct StopsResponse {
    #[serde(default)]
    pub data: Vec<Stop>,
}

#[derive(Deserialize)]
struct AllocationsResponse {
    data: Allocations,
}
";
    let direct = r"/// Vehicles allocated to a trip.
#[derive(Debug, Clone, Deserialize)]
pub struct Allocations {
    /// All vehicle allocations.
    #[serde(default)]
    pub all: Vec<String>,
}

#[derive(Deserialize)]
struct Published {
    pubdata: String,
}
";
    let first_tree = format!(
        r"//! Fetches stops and allocations.

use serde::Deserialize;

/// A GTFS stop.
#[derive(Debug, Clone, Deserialize)]
pub struct Stop {{
    /// The stop code.
    pub stop_code: String,
    /// The stop latitude.
    pub stop_lat: f64,
}}

/// Raw bytes held in memory.
pub struct Holder {{
    /// The bytes.
    pub data: Vec<u8>,
}}

{wrapped}
{direct}"
    );
    let written = [File::new("crates/stops/src/client.rs", &first_tree)];
    let report = r#"{"covered": [], "written": ["crates/stops/src/client.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(0, [write_files(written), declare_module("stops", "stops", "client")])
        .calling(
            1,
            [edit_files([Edit::new("crates/stops/src/client.rs", format!("{wrapped}\n"), "")])],
        );

    let work = work_for(&["stops.fetch"]);
    let accepted =
        OMNIA.build_work(&project, &model, &work).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "a struct wraps an HTTP response in a single `data` field",
        "crates/stops/src/client.rs:21: response wrapper struct `StopsResponse` wraps a single \
         `data` field",
        "crates/stops/src/client.rs:27: response wrapper struct `AllocationsResponse` wraps a \
         single `data` field",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["`Stop`", "`Holder`", "`Allocations`", "`Published`"] {
        assert!(!correction.contains(absent), "{absent} is no finding: {correction}");
    }
    assert!(
        !text(&project, "crates/stops/src/client.rs").contains("StopsResponse"),
        "the wrapper struct is removed"
    );
    assert!(
        accepted.written.iter().any(|path| path == "crates/stops/src/client.rs"),
        "the module is reported: {:?}",
        accepted.written
    );
}

// Answering an empty collection on a cache miss under a constant `SCREAMING_CASE`
// key is refused until the miss fetches and writes the table; dynamic keys and
// defaults on the hit arm pass.
#[tokio::test]
async fn empty_miss() {
    let empty = r#"    let cached = keyvalue::default().await?.read(RATES_KEY).await?;
    let table = match cached {
        Some(bytes) => {
            let decoded: HashMap<String, u32> = serde_json::from_slice(&bytes).unwrap_or_default();
            tracing::debug!(entries = decoded.len(), "rates read from the store");
            decoded
        }
        None => HashMap::new(),
    };
    Ok(table)
"#;
    let fetched = r"    let bucket = keyvalue::default().await?;
    if let Some(bytes) = bucket.read(RATES_KEY).await? {
        return Ok(serde_json::from_slice(&bytes).unwrap_or_default());
    }
    let bytes = fetch_rates().await?;
    bucket.write(RATES_KEY, &bytes, Some(Duration::from_secs(3600))).await?;
    decode(&bytes)
";
    let first_tree = format!(
        r#"//! Rates by region.

use std::collections::HashMap;
use std::time::Duration;

use omnia_sdk::keyvalue;

/// The store key the rate table sits under.
pub const RATES_KEY: &str = "rates.table";

/// The rate table, fetched when the store holds none.
///
/// # Errors
///
/// `bad_gateway` when the upstream refuses.
pub async fn rates() -> omnia_sdk::Result<HashMap<String, u32>> {{
{empty}}}

/// The regions a customer chose, none when none yet.
///
/// # Errors
///
/// `server_error` when the store refuses.
pub async fn chosen(customer: &str) -> omnia_sdk::Result<Vec<String>> {{
    let key = format!("rates.chosen.{{customer}}");
    let Some(bytes) = keyvalue::default().await?.read(&key).await? else {{
        return Ok(Vec::new());
    }};
    Ok(serde_json::from_slice(&bytes).unwrap_or_default())
}}

async fn fetch_rates() -> omnia_sdk::Result<Vec<u8>> {{
    Ok(Vec::new())
}}

fn decode(bytes: &[u8]) -> omnia_sdk::Result<HashMap<String, u32>> {{
    Ok(serde_json::from_slice(bytes).unwrap_or_default())
}}
"#
    );

    let (project, fix) = repair_cache_miss("rates", &first_tree, &[(empty, fetched)]).await;
    for line in [
        "a table read from the store under one key answers empty on a miss",
        "crates/rates/src/cache.rs:24: a miss answered as no entries (`None => HashMap::new()`) \
         after the read at line 17",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        fix.matches("crates/rates/src/cache.rs:").count(),
        1,
        "a read under a key built from the input, a default outside the reading function, and \
         one on the hit's own arm are no finding: {fix}"
    );
    assert!(
        text(&project, "crates/rates/src/cache.rs").contains("bucket.write(RATES_KEY"),
        "the miss fetches and stores the table"
    );

    assert_zoned_cache_misses().await;
    assert_tail_cache_misses().await;
    assert_multiline_call_miss().await;
}

async fn assert_zoned_cache_misses() {
    // get_json miss arm past the immediate read line
    let empty = r#"    let cached: Option<Vec<String>> = keyvalue::default().await?.get_json(ZONES_KEY).await?;
    let table = match cached {
        Some(decoded) => {
            tracing::debug!(entries = decoded.len(), "zones read from the store");
            decoded
        }
        None => Vec::new(),
    };
    Ok(table)
"#;
    let fetched = r"    let bucket = keyvalue::default().await?;
    if let Some(zones) = bucket.get_json(ZONES_KEY).await? {
        return Ok(zones);
    }
    let zones = fetch_zones().await?;
    bucket.set_json(ZONES_KEY, &zones, Some(Duration::from_secs(3600))).await?;
    Ok(zones)
";
    let first_tree = format!(
        r#"//! Zones by region.

use std::time::Duration;

use omnia_sdk::keyvalue;

/// The store key the zone table sits under.
pub const ZONES_KEY: &str = "zones.table";

pub(crate) async fn zones() -> omnia_sdk::Result<Vec<String>> {{
{empty}}}

async fn fetch_zones() -> omnia_sdk::Result<Vec<String>> {{
    Ok(Vec::new())
}}
"#
    );

    let (_, fix) = repair_cache_miss("zones", &first_tree, &[(empty, fetched)]).await;
    assert!(
        fix.contains(
            "crates/zones/src/cache.rs:17: a miss answered as no entries (`None => Vec::new()`) \
             after the read at line 11"
        ),
        "the arm past the window is named: {fix}"
    );
    assert_eq!(
        fix.matches("crates/zones/src/cache.rs:").count(),
        1,
        "the fetch helper's own empty answer is no finding: {fix}"
    );

    // second read's miss named after an earlier read's refusing let-else
    let empty = r"    let cached = keyvalue::default().await?.read(ZONES_KEY).await?;
    let zones = match cached {
        Some(bytes) => serde_json::from_slice(&bytes)?,
        None => Vec::new(),
    };
    Ok(zones)
";
    let fetched = r"    let bucket = keyvalue::default().await?;
    if let Some(bytes) = bucket.read(ZONES_KEY).await? {
        return Ok(serde_json::from_slice(&bytes)?);
    }
    let bytes = fetch_zones().await?;
    bucket.write(ZONES_KEY, &bytes, Some(Duration::from_secs(3600))).await?;
    Ok(serde_json::from_slice(&bytes)?)
";
    let first_tree = format!(
        r#"//! Zones priced by the cached rates.

use std::time::Duration;

use omnia_sdk::keyvalue;

/// The store key the rate table sits under.
pub const RATES_KEY: &str = "rates.table";
/// The store key the zone table sits under.
pub const ZONES_KEY: &str = "zones.table";

/// The zones priced, once the rates are cached.
///
/// # Errors
///
/// `not_found` until the rates are cached.
pub async fn priced() -> omnia_sdk::Result<Vec<String>> {{
    let Some(rates) = keyvalue::default().await?.read(RATES_KEY).await? else {{
        return Err(omnia_sdk::not_found!("the rate table is not cached yet"));
    }};
    let _ = rates;
{empty}}}

async fn fetch_zones() -> omnia_sdk::Result<Vec<u8>> {{
    Ok(Vec::new())
}}
"#
    );

    let (_, fix) = repair_cache_miss("zones", &first_tree, &[(empty, fetched)]).await;
    assert!(
        fix.contains(
            "crates/zones/src/cache.rs:25: a miss answered as no entries (`None => Vec::new()`) \
             after the read at line 22"
        ),
        "the second read's miss is named after the first read's `else`: {fix}"
    );
    assert_eq!(
        fix.matches("crates/zones/src/cache.rs:").count(),
        1,
        "the refusing `else` and the fetch helper's own empty answer are no finding: {fix}"
    );
}

async fn assert_tail_cache_misses() {
    let tail = r"    if let Some(bytes) = keyvalue::default().await?.read(FEES_KEY).await? {
        return Ok(serde_json::from_slice(&bytes)?);
    }
    Ok(HashMap::new())
";
    let fetched = r"    let bucket = keyvalue::default().await?;
    if let Some(bytes) = bucket.read(FEES_KEY).await? {
        return Ok(serde_json::from_slice(&bytes)?);
    }
    let bytes = fetch_fees().await?;
    bucket.write(FEES_KEY, &bytes, Some(Duration::from_secs(3600))).await?;
    Ok(serde_json::from_slice(&bytes)?)
";
    let arm = "        Ok(None) | Err(_) => Ok(BTreeMap::new()),\n";
    let loaded = r"        Ok(None) => {
            let bytes = fetch_fees().await?;
            bucket.write(SURCHARGES_KEY, &bytes, Some(Duration::from_secs(3600))).await?;
            Ok(serde_json::from_slice(&bytes)?)
        }
        Err(error) => Err(error),
";
    let first_tree = format!(
        r#"//! Fees by region.

use std::collections::{{BTreeMap, HashMap}};
use std::time::Duration;

use omnia_sdk::keyvalue::{{self, Bucket}};

/// The store key the fee table sits under.
pub const FEES_KEY: &str = "fees.table";

/// The store key the surcharge table sits under.
pub const SURCHARGES_KEY: &str = "fees.surcharges";

/// The fee table, fetched when the store holds none.
///
/// # Errors
///
/// `bad_gateway` when the upstream refuses.
pub async fn fees() -> omnia_sdk::Result<HashMap<String, u32>> {{
{tail}}}

/// The surcharge table, fetched when the store holds none.
///
/// # Errors
///
/// `bad_gateway` when the upstream refuses.
pub async fn surcharges() -> omnia_sdk::Result<BTreeMap<String, u32>> {{
    let bucket = keyvalue::default().await?;
    match Bucket::read(&bucket, SURCHARGES_KEY).await {{
        Ok(Some(bytes)) => Ok(serde_json::from_slice(&bytes)?),
{arm}    }}
}}

async fn fetch_fees() -> omnia_sdk::Result<Vec<u8>> {{
    Ok(Vec::new())
}}
"#
    );

    let (project, fix) =
        repair_cache_miss("fees", &first_tree, &[(tail, fetched), (arm, loaded)]).await;
    for line in [
        "crates/fees/src/cache.rs:23: a miss answered as no entries (`Ok(HashMap::new())`) after \
         the read at line 20",
        "crates/fees/src/cache.rs:35: a miss answered as no entries (`Ok(None) | Err(_) => \
         Ok(BTreeMap::new())`) after the read at line 33",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        fix.matches("crates/fees/src/cache.rs:").count(),
        2,
        "the fetch helper's own empty tail is no finding: {fix}"
    );
    assert_eq!(
        text(&project, "crates/fees/src/cache.rs").matches("bucket.write(").count(),
        2,
        "both misses fetch and store the table"
    );
}

async fn assert_multiline_call_miss() {
    let empty = r"    let bucket = keyvalue::default().await?;
    let cached = Bucket::read(
        &bucket,
        RATES_KEY,
    )
    .await?;
    let table = match cached {
        Some(bytes) => serde_json::from_slice(&bytes)?,
        None => HashMap::new(),
    };
    Ok(table)
";
    let fetched = r"    let bucket = keyvalue::default().await?;
    if let Some(bytes) = bucket.read(RATES_KEY).await? {
        return Ok(serde_json::from_slice(&bytes)?);
    }
    let bytes = fetch_rates().await?;
    bucket.write(RATES_KEY, &bytes, Some(Duration::from_secs(3600))).await?;
    Ok(serde_json::from_slice(&bytes)?)
";
    let first_tree = format!(
        r#"//! Rates by region.

use std::collections::HashMap;
use std::time::Duration;

use omnia_sdk::keyvalue::{{self, Bucket}};

/// The store key the rate table sits under.
pub const RATES_KEY: &str = "rates.table";

/// The rate table, fetched when the store holds none.
///
/// # Errors
///
/// `bad_gateway` when the upstream refuses.
pub async fn rates() -> omnia_sdk::Result<HashMap<String, u32>> {{
{empty}}}

async fn fetch_rates() -> omnia_sdk::Result<Vec<u8>> {{
    Ok(Vec::new())
}}
"#
    );

    let (project, fix) = repair_cache_miss("rates", &first_tree, &[(empty, fetched)]).await;
    let expected = format!(
        "crates/rates/src/cache.rs:{}: a miss answered as no entries (`None => \
         HashMap::new()`) after the read at line {}",
        line_of(&first_tree, "None => HashMap::new()"),
        line_of(&first_tree, "Bucket::read(")
    );
    assert!(fix.contains(&expected), "the correction carries `{expected}`: {fix}");
    assert_eq!(
        fix.matches("crates/rates/src/cache.rs:").count(),
        1,
        "the fetch helper's own empty answer is no finding: {fix}"
    );
    assert!(
        text(&project, "crates/rates/src/cache.rs").contains("bucket.write(RATES_KEY"),
        "the miss fetches and stores the table"
    );
}

async fn repair_cache_miss(
    stem: &str, first_tree: &str, repairs: &[(&str, &str)],
) -> (Scratch, String) {
    let project = omnia_tree().await;
    let path = format!("crates/{stem}/src/cache.rs");
    let report = format!(r#"{{"covered": [], "written": ["{path}"]}}"#);
    let edits = repairs.iter().map(|&(find, replace)| Edit::new(&path, find, replace));
    let model = ScriptedModel::answering([report.as_str(), report.as_str()])
        .calling(
            0,
            [write_files([File::new(&path, first_tree)]), declare_module(stem, stem, "cache")],
        )
        .calling(1, [edit_files(edits)]);

    let work = work_for(&[&format!("{stem}.table")]);
    let accepted =
        OMNIA.build_work(&project, &model, &work).await.expect("the repaired tree is accepted");
    model.assert_exhausted();
    assert!(
        accepted.written.iter().any(|written| written == &path),
        "the module is reported: {:?}",
        accepted.written
    );
    (project, correction(&model))
}

// Splitting a hyphenated stem (`order-items`) into its head crate (`crates/order/`)
// during a build is refused, while crates already in the tree before the turn
// pass.
#[tokio::test]
async fn split_stem() {
    let project = omnia_tree().await;
    let shipment_manifest = OMNIA_MANIFEST.replace("orders", "shipment");
    project.write("crates/shipment/Cargo.toml", &shipment_manifest);
    project.write("crates/shipment/src/lib.rs", "//! The `shipment` stem.\n");
    let work =
        work_for(&["order-items.add.reject-unknown-sku", "shipment-notes.record.keep-latest"]);
    let module = r"//! Order items.

/// How many lines an order holds.
#[must_use]
pub fn count(items: &[u32]) -> usize {
    items.len()
}
";
    let order_manifest = OMNIA_MANIFEST.replace("orders", "order");
    let split = [
        File::new("crates/order/Cargo.toml", &order_manifest),
        File::new("crates/order/src/lib.rs", "//! The `order` stem.\n\npub mod items;\n"),
        File::new("crates/order/src/items.rs", module),
    ];
    let head_path = "order = { path = \"crates/order\" }\n";
    let stem_path = "order-items = { path = \"crates/order-items\" }\n";
    let first = r#"{"covered": [], "written": ["crates/order/Cargo.toml", "crates/order/src/lib.rs", "crates/order/src/items.rs", "Cargo.toml"]}"#;
    let repaired = r#"{"covered": [], "written": ["Cargo.toml"]}"#;
    let model = ScriptedModel::answering([first, repaired])
        .calling(
            0,
            [
                write_files(split),
                edit_files([Edit::new(
                    "Cargo.toml",
                    OMNIA_PATH_CRATE_ANCHOR,
                    format!("{OMNIA_PATH_CRATE_ANCHOR}{head_path}"),
                )]),
            ],
        )
        .calling(
            1,
            [
                edit_files([Edit::new("Cargo.toml", head_path, "")]),
                delete_files([
                    "crates/order/Cargo.toml",
                    "crates/order/src/lib.rs",
                    "crates/order/src/items.rs",
                ]),
            ],
        );

    let report =
        OMNIA.build_work(&project, &model, &work).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "a stem is one word and is never split at its hyphen",
        "`crates/order/` is written for `order`, the head of the stem `order-items`, whose crate \
         is `crates/order-items/` (package `order-items`, path `order_items`)",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for named in ["`crates/shipment/`", "`crates/common/`", "`crates/shipment-notes/`"] {
        assert!(!correction.contains(named), "{named} is no finding: {correction}");
    }
    assert_eq!(correction.matches("is written for").count(), 1, "one finding: {correction}");
    for scaffolded in
        ["crates/order-items/src/order_items.rs", "crates/shipment-notes/src/shipment_notes.rs"]
    {
        assert!(
            project.read(scaffolded).is_some(),
            "the adapter scaffolded `{scaffolded}` for the build's stem"
        );
    }
    assert!(project.read("crates/order/src/items.rs").is_none(), "the split crate is emptied");
    let manifest = text(&project, "Cargo.toml");
    assert!(manifest.contains(stem_path), "the root manifest names the stem: {manifest}");
    assert!(
        !manifest.contains(head_path),
        "the root manifest no longer names the head: {manifest}"
    );
    assert_eq!(report.written, ["Cargo.toml"], "a removed file is not reported");
}

// Stems exposing `pub fn handlers()` that `src/lib.rs` omits are refused at
// verify; hyphenated stems, `pub(crate)` folds, and library stems pass.
#[tokio::test]
async fn stem_unmerged() {
    let project = omnia_tree().await;
    project.write("crates/orders/src/lib.rs", OMNIA_ENTRY);
    project.write("crates/orders/src/orders.rs", PART);
    project.write(
        "crates/order-items/src/lib.rs",
        r"//! The `order-items` stem.

pub mod adding;

/// The stem's handlers.
pub fn handlers() -> omnia_sdk::Handlers {
    omnia_sdk::Handlers::from([adding::handlers()])
}
",
    );
    project.write(
        "crates/billing/src/lib.rs",
        r"//! The `billing` stem.

mod charging;

pub(crate) fn handlers() -> omnia_sdk::Handlers {
    omnia_sdk::Handlers::from([charging::handlers()])
}
",
    );
    project.write(
        "crates/auth/src/lib.rs",
        r"//! The `auth` stem: the rule every guarded handler calls first.

/// Admit a bearer.
///
/// # Errors
///
/// `unauthorized` for a bearer the deployment does not know.
pub fn authorise(bearer: &str) -> omnia_sdk::Result<()> {
    todo!()
}
",
    );
    project.write(
        "src/lib.rs",
        omnia_seed("src/lib.rs").replace(
            OMNIA_ROOT_ANCHOR,
            "    Handlers::from([order_items::handlers()]).into_router()\n",
        ),
    );

    let correction = build_repaired(
        &project,
        [edit_files([Edit::new(
            "src/lib.rs",
            "Handlers::from([order_items::handlers()])",
            "Handlers::from([order_items::handlers(), orders::handlers()])",
        )])],
    )
    .await;

    let handlers_at = line_of(OMNIA_ENTRY, "pub fn handlers");
    for line in [
        "a stem's `handlers()` is reached through the root list alone",
        &format!(
            "crates/orders/src/lib.rs:{handlers_at}: `orders::handlers()` is listed by no entry \
             of `src/lib.rs`"
        ),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["order_items", "billing", "auth"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    assert!(
        text(&project, "src/lib.rs").contains("orders::handlers()"),
        "the root's array holds the entry the repair added"
    );
}

// Verify refuses undeclared `src/<part>.rs` files and stray items folded into a
// composing `src/lib.rs`, while library stems and `common` pass.
#[tokio::test]
async fn undeclared_part() {
    let project = omnia_tree().await;
    let folded = r"
/// A quote for an order.
#[derive(serde::Serialize)]
pub struct Quote {
    /// The total in cents.
    pub total_cents: i64,
}

pub(crate) async fn price(context: Context, input: pricing::PriceInput) -> omnia_sdk::Result<Quote> {
    let _ = (&context, &input);
    todo!()
}

mod helpers {
    pub(crate) fn cents(total: f64) -> i64 {
        (total * 100.0) as i64
    }
}
";
    let entry = format!(
        "{}{folded}",
        OMNIA_ENTRY.replace("use omnia_sdk::Handlers;\n", "use omnia_sdk::{Context, Handlers};\n")
    );
    project.write("crates/orders/src/lib.rs", &entry);
    project.write("crates/orders/src/orders.rs", PART);
    project.write(
        "crates/orders/src/pricing.rs",
        r"//! Prices an order.

/// The input of a price.
#[derive(serde::Deserialize)]
pub struct PriceInput {
    /// The order's id.
    pub id: String,
}
",
    );
    project.write(
        "crates/auth/src/lib.rs",
        r"//! The `auth` stem: the rule every guarded handler calls first.

/// Admit a bearer.
///
/// # Errors
///
/// `unauthorized` for a bearer the deployment does not know.
pub fn authorise(bearer: &str) -> omnia_sdk::Result<()> {
    todo!()
}
",
    );
    project.write("src/lib.rs", omnia_root_with_orders());

    let correction = build_repaired(
        &project,
        [edit_files([
            Edit::new("crates/orders/src/lib.rs", folded, ""),
            Edit::new(
                "crates/orders/src/lib.rs",
                "pub mod orders;\n",
                "pub mod pricing;\npub mod orders;\n",
            ),
            Edit::new("crates/orders/src/lib.rs", "{Context, Handlers}", "Handlers"),
        ])],
    )
    .await;

    for line in [
        "a stem's entry declares its parts and holds nothing of its own",
        "crates/orders/src/pricing.rs: declared by no `pub mod pricing;` line of \
         `crates/orders/src/lib.rs`",
        &format!(
            "crates/orders/src/lib.rs:{}: `struct Quote` stands in the entry, which composes its \
             parts and holds nothing of its own",
            line_of(&entry, "pub struct Quote")
        ),
        &format!(
            "crates/orders/src/lib.rs:{}: `fn price` stands in the entry",
            line_of(&entry, "pub(crate) async fn price")
        ),
        &format!(
            "crates/orders/src/lib.rs:{}: `mod helpers` stands in the entry",
            line_of(&entry, "mod helpers {")
        ),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["reading.rs:", "`fn handlers`", "`use", "auth", "common/src/lib.rs"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    let repaired = text(&project, "crates/orders/src/lib.rs");
    assert!(
        repaired.contains("pub mod pricing;\npub mod orders;\n") && !repaired.contains("Quote"),
        "the entry declares the part and holds nothing of its own: {repaired}"
    );
}

// Shared `topic.rs` constants unreferenced in syntax outside `common` (comment
// mentions ignored) are refused at verify.
#[tokio::test]
async fn topic_unnamed() {
    let project = omnia_tree().await;
    let returned = "\n/// An order was returned.\npub const ORDER_RETURNED: &str = \
                    \"order-returned\";\n";
    let table = format!("{}{OMNIA_TABLE_LINE}{returned}", omnia_seed("crates/common/src/topic.rs"));
    project.write("crates/common/src/topic.rs", &table);
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod orders;\n");
    project.write(
        "crates/orders/src/orders.rs",
        format!("{PART}\n// A return lands on `topic::ORDER_RETURNED` once stated.\n"),
    );

    let correction = build_repaired(
        &project,
        [edit_files([Edit::new("crates/common/src/topic.rs", returned, "")])],
    )
    .await;

    let returned_at = line_of(&table, "pub const ORDER_RETURNED");
    for line in [
        "a topic of the shared table is named by no module",
        &format!(
            "crates/common/src/topic.rs:{returned_at}: topic `ORDER_RETURNED` is named by no module"
        ),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    assert!(!correction.contains("ORDER_PLACED"), "`ORDER_PLACED` is no finding: {correction}");
    let table = text(&project, "crates/common/src/topic.rs");
    assert!(table.contains("ORDER_PLACED") && !table.contains("ORDER_RETURNED"), "{table}");
}

// Stem dependencies beyond the four fixed lines must be referenced in syntax or
// macro arguments of a module or scenario test, never only in comments or
// string literals.
#[tokio::test]
async fn unused_dep() {
    let project = omnia_tree().await;
    let unused = "uuid.workspace = true\n";
    let manifest = format!(
        "{OMNIA_MANIFEST}jiff.workspace = true\nquick-xml = {{ version = \"0.37\", features = \
         [\"serialize\"] }}\nhttp.workspace = true\n{unused}"
    );
    project.write("crates/orders/Cargo.toml", &manifest);
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod orders;\n");
    project.write(
        "crates/orders/src/orders.rs",
        r#"//! Reads orders.

/// When an order was read.
#[must_use]
pub fn read_at() -> jiff::Timestamp {
    jiff::Timestamp::now()
}

/// An order read from its wire form.
///
/// # Errors
///
/// `bad_request` for a payload that does not parse.
pub fn parse(payload: &[u8]) -> omnia_sdk::Result<Order> {
    quick_xml::de::from_reader(payload).map_err(|error| omnia_sdk::bad_request!("order: {error}"))
}

// An id is the caller's, never a `uuid` minted here.
/// An order.
#[derive(serde::Deserialize)]
pub struct Order {
    /// Its id.
    pub id: String,
}
"#,
    );
    project.write(
        "crates/orders/tests/orders.rs",
        r#"//! The `orders` stem's reading.

#[tokio::test]
async fn an_order_is_read() {
    let request = http::Request::builder().body(()).expect("a request");
    drop(request);
}
"#,
    );

    let fix =
        build_repaired(&project, [edit_files([Edit::new("crates/orders/Cargo.toml", unused, "")])])
            .await;

    let unused_at = line_of(&manifest, "uuid.workspace");
    for line in [
        "a stem's manifest names the crates its files use and nothing more",
        &format!(
            "crates/orders/Cargo.toml:{unused_at}: dependency `uuid` is used by no file of \
             `crates/orders/`"
        ),
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    for absent in ["jiff", "quick-xml", "http", "serde_json"] {
        assert!(!fix.contains(absent), "`{absent}` is no finding: {fix}");
    }
    let manifest = text(&project, "crates/orders/Cargo.toml");
    assert!(manifest.contains("jiff") && !manifest.contains("uuid"), "{manifest}");

    // string literal vs macro argument
    let project = omnia_tree().await;
    let manifest = format!("{OMNIA_MANIFEST}jiff.workspace = true\n{unused}");
    project.write("crates/orders/Cargo.toml", &manifest);
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod orders;\n");
    project.write(
        "crates/orders/src/orders.rs",
        r#"//! Reads orders.

/// The id's wire form.
#[must_use]
pub fn id_format() -> &'static str {
    "uuid"
}

/// Logs when an order was read.
pub fn read_at() {
    tracing::info!(at = %jiff::Timestamp::now(), "order read, its id a uuid::Uuid");
}
"#,
    );

    let fix =
        build_repaired(&project, [edit_files([Edit::new("crates/orders/Cargo.toml", unused, "")])])
            .await;

    let unused_at = line_of(&manifest, "uuid.workspace");
    assert!(
        fix.contains(&format!(
            "crates/orders/Cargo.toml:{unused_at}: dependency `uuid` is used by no file of \
             `crates/orders/`"
        )),
        "a crate spelled only in a string literal is a finding: {fix}"
    );
    assert!(!fix.contains("jiff"), "a path in a macro's arguments is a use: {fix}");
    assert!(!text(&project, "crates/orders/Cargo.toml").contains("uuid"));
}

// A stem that publishes via `messaging` while registering no part and called by
// no other stem is refused at verify until wired to a trigger.
#[tokio::test]
async fn pub_unreached() {
    let project = omnia_tree().await;
    let charged =
        "\n/// A charge was taken.\npub const BILLING_CHARGED: &str = \"billing-charged\";\n";
    project.write(
        "crates/common/src/topic.rs",
        format!("{}{charged}", omnia_seed("crates/common/src/topic.rs")),
    );
    let entry = OMNIA_ENTRY
        .replace("pub mod orders;", "pub mod publishing;")
        .replace("Handlers::from([orders::handlers()])", "Handlers::from([])");
    let handler = r#"pub(crate) async fn on_placed(input: Order) -> Result<()> {
    let payload = serde_json::to_vec(&input).expect("json");
    messaging::default().await?.send("orders.events", Message::new(&payload)).await
}
"#;
    let part = format!(
        r"//! Publishes placed orders through `messaging::default`.

use common::topic;
use omnia_sdk::messaging::{{self, Message}};
use omnia_sdk::{{Handlers, Result}};

/// An order as the wire carries it.
#[derive(serde::Deserialize, serde::Serialize)]
pub struct Order {{
    /// Its id.
    pub id: String,
}}

{handler}"
    );
    project.write("crates/orders/src/lib.rs", &entry);
    project.write("crates/orders/src/publishing.rs", &part);
    reached_publishers(&project);
    let registration = "pub(crate) fn handlers() -> Handlers {\n    \
                        Handlers::new().topic(topic::ORDER_PLACED, on_placed)\n}\n\n";

    let correction = build_repaired(
        &project,
        [edit_files([
            Edit::new(
                "crates/common/src/topic.rs",
                charged,
                format!("{charged}{OMNIA_TABLE_LINE}"),
            ),
            Edit::new(
                "crates/orders/src/publishing.rs",
                handler,
                format!("{registration}{handler}"),
            ),
            Edit::new(
                "crates/orders/src/lib.rs",
                "Handlers::from([])",
                "Handlers::from([publishing::handlers()])",
            ),
        ])],
    )
    .await;

    let publish_at = line_of(&part, "messaging::default()");
    for line in [
        "the host runs a stem through its `handlers()` alone",
        &format!(
            "crates/orders/src/publishing.rs:{publish_at}: `messaging::default` in a stem no \
             route or topic reaches"
        ),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["billing", "audit"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    assert!(
        text(&project, "crates/orders/src/lib.rs").contains("publishing::handlers()"),
        "the entry's array holds the part the repair added"
    );
    assert!(
        text(&project, "crates/orders/src/publishing.rs").contains("topic::ORDER_PLACED"),
        "the part consumes the topic the repair wrote"
    );
}

fn reached_publishers(project: &Scratch) {
    project.write(
        "crates/billing/src/lib.rs",
        OMNIA_ENTRY.replace("reading", "charging").replace("orders", "billing"),
    );
    project.write(
        "crates/billing/src/billing.rs",
        r#"//! Takes charges.

use audit::recording::record;
use common::topic;
use omnia_sdk::messaging::{self, Message};
use omnia_sdk::{Handlers, Result};

pub(crate) fn handlers() -> Handlers {
    Handlers::new().topic(topic::BILLING_CHARGED, on_charged)
}

pub(crate) async fn on_charged(input: String) -> Result<()> {
    messaging::default().await?.send("billing.events", Message::new(input.as_bytes())).await?;
    record(&input).await
}
"#,
    );
    project.write("crates/audit/src/lib.rs", "//! # audit\n\npub mod recording;\n");
    project.write(
        "crates/audit/src/recording.rs",
        r#"//! Records what the stems did.

use omnia_sdk::messaging::{self, Message};

/// Record one action.
///
/// # Errors
///
/// `bad_gateway` when the stream refuses.
pub async fn record(action: &str) -> omnia_sdk::Result<()> {
    messaging::connect("audit").await?.send("audit.events", Message::new(action.as_bytes())).await
}
"#,
    );
    project.write(
        "src/lib.rs",
        omnia_seed("src/lib.rs").replace(
            OMNIA_ROOT_ANCHOR,
            "    Handlers::from([orders::handlers(), billing::handlers()]).into_router()\n",
        ),
    );
}

// Answering `Ok(())` inside an error catch (`let Ok(..) else`, `is_err()`,
// `Err(..) =>`, `if let Err(..)`) is refused at verify, while `let Some(..) else`
// and propagated errors pass.
#[tokio::test]
async fn swallowed_err() {
    let invalid = "        tracing::warn!(\"invalid order\");\n        return Ok(());\n";
    let unstored = "    if remember(&order).await.is_err() {\n        return Ok(());\n    }\n";
    let unsent = "        Err(_) => Ok(()),\n";
    let module = format!(
        r#"//! Reads orders.

use omnia_sdk::{{bad_request, keyvalue}};

/// An order as the wire carries it.
#[derive(serde::Deserialize)]
pub struct Order {{
    /// Its id.
    pub id: String,
}}

pub(crate) async fn on_placed(input: Order) -> omnia_sdk::Result<()> {{
    let Ok(order) = validate(&input) else {{
{invalid}    }};
{unstored}    match notify(&order).await {{
        Ok(()) => Ok(()),
{unsent}    }}
}}

pub(crate) async fn lines(id: &str) -> omnia_sdk::Result<Vec<String>> {{
    let Some(bytes) = keyvalue::default().await?.read(&format!("orders.{{id}}.lines")).await? else {{
        return Ok(vec![]);
    }};
    match serde_json::from_slice(&bytes) {{
        Ok(lines) => Ok(lines),
        Err(error) => return Err(bad_request!("lines: {{error}}")),
    }}
}}
"#
    );

    let (repaired, fix) = repair_swallowed(
        &module,
        &[
            (invalid, "        return Err(bad_request!(\"invalid order\"));\n"),
            (unstored, "    remember(&order).await?;\n"),
            (unsent, "        Err(error) => Err(error),\n"),
        ],
    )
    .await;

    let let_else_at = line_of(&module, "let Ok(order)");
    let is_err_at = line_of(&module, ".is_err() {");
    for line in [
        "a delivery or a call the code refused is answered `Ok(())`, as processed",
        &format!(
            "crates/orders/src/orders.rs:{}: `Ok(())` answers the refusal the `let Ok(..) = .. \
             else` block at line {let_else_at} caught",
            line_of(&module, "tracing::warn!") + 1
        ),
        &format!(
            "crates/orders/src/orders.rs:{}: `Ok(())` answers the refusal the `is_err()` branch \
             at line {is_err_at} caught",
            is_err_at + 1
        ),
        &format!(
            "crates/orders/src/orders.rs:{}: `Ok(())` answers the refusal the `Err(..) =>` arm \
             caught",
            line_of(&module, "Err(_) => Ok(())")
        ),
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        fix.matches("crates/orders/src/orders.rs:").count(),
        3,
        "an empty list answered where the store holds none and an arm returning its error are \
         no finding: {fix}"
    );
    assert!(
        repaired.contains("Err(bad_request!(\"invalid order\"))")
            && repaired.contains("Err(error) => Err(error)")
            && !repaired.contains("Err(_) => Ok(())"),
        "{repaired}"
    );

    assert_inline_and_split_swallowed().await;
}

async fn assert_inline_and_split_swallowed() {
    // single-line catches and if-let-Err
    let invalid = "    let Ok(order) = validate(&input) else { return Ok(()) };\n";
    let unstored = "    if remember(&order).await.is_err() { return Ok(()); }\n";
    let unsent =
        "    if let Err(error) = notify(&order).await { tracing::warn!(%error); return Ok(()); }\n";
    let module = format!(
        r#"//! Reads orders.

use omnia_sdk::bad_request;

/// An order as the wire carries it.
#[derive(serde::Deserialize)]
pub struct Order {{
    /// Its id.
    pub id: String,
}}

pub(crate) async fn on_placed(input: Order) -> omnia_sdk::Result<()> {{
{invalid}{unstored}{unsent}    let Ok(()) = audit(&order).await else {{ return Err(bad_request!("unaudited")) }};
    Ok(())
}}
"#
    );

    let (repaired, fix) = repair_swallowed(
        &module,
        &[
            (invalid, "    let order = validate(&input)?;\n"),
            (unstored, "    remember(&order).await?;\n"),
            (unsent, "    notify(&order).await?;\n"),
        ],
    )
    .await;

    for line in [
        "a delivery or a call the code refused is answered `Ok(())`, as processed",
        &format!(
            "crates/orders/src/orders.rs:{}: `Ok(())` answers the refusal the `let Ok(..) = .. \
             else` block caught",
            line_of(&module, "let Ok(order)")
        ),
        &format!(
            "crates/orders/src/orders.rs:{}: `Ok(())` answers the refusal the `is_err()` branch \
             caught",
            line_of(&module, ".is_err() {")
        ),
        &format!(
            "crates/orders/src/orders.rs:{}: `Ok(())` answers the refusal the `if let Err(..)` \
             branch caught",
            line_of(&module, "if let Err(error)")
        ),
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        fix.matches("crates/orders/src/orders.rs:").count(),
        3,
        "a one-line `let Ok(()) = .. else` returning the error and the handler's own tail are \
         no finding: {fix}"
    );
    assert!(
        repaired.contains("let order = validate(&input)?;")
            && repaired.contains("notify(&order).await?;")
            && !repaired.contains("return Ok(())"),
        "{repaired}"
    );

    // multiline let-else where `else` sits on a later line than `let Ok`
    let invalid = "    let Ok(order) = validate(&input)\n        .await\n    else {\n        return Ok(());\n    };\n";
    let module = format!(
        r"//! Reads orders.

/// An order as the wire carries it.
#[derive(serde::Deserialize)]
pub struct Order {{
    /// Its id.
    pub id: String,
}}

pub(crate) async fn on_placed(input: Order) -> omnia_sdk::Result<()> {{
{invalid}    remember(&order).await?;
    Ok(())
}}
"
    );

    let (repaired, fix) =
        repair_swallowed(&module, &[(invalid, "    let order = validate(&input).await?;\n")]).await;

    let expected = format!(
        "crates/orders/src/orders.rs:{}: `Ok(())` answers the refusal the `let Ok(..) = .. \
         else` block at line {} caught",
        line_of(&module, "return Ok(())"),
        line_of(&module, "let Ok(order)")
    );
    assert!(fix.contains(&expected), "the correction carries `{expected}`: {fix}");
    assert_eq!(
        fix.matches("crates/orders/src/orders.rs:").count(),
        1,
        "the handler's own tail is no finding: {fix}"
    );
    assert!(repaired.contains("validate(&input).await?;"), "the error is propagated");
}

async fn repair_swallowed(module: &str, repairs: &[(&str, &str)]) -> (String, String) {
    let project = omnia_tree().await;
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod orders;\n");
    project.write("crates/orders/src/orders.rs", module);
    let edits = repairs
        .iter()
        .map(|&(find, replace)| Edit::new("crates/orders/src/orders.rs", find, replace));
    let fix = build_repaired(&project, [edit_files(edits)]).await;
    (text(&project, "crates/orders/src/orders.rs"), fix)
}

// Constants or settings fields spelling a `FORMAT` deployment setting (`NAME =
// "NAME"`) are refused, while literal format-syntax constants pass.
#[tokio::test]
async fn format_setting() {
    let project = omnia_tree().await;
    let setting = "pub(crate) const DATE_FORMAT: &str = \"DATE_FORMAT\";\n";
    let module = format!(
        r#"//! Reads orders.

pub(crate) const STATIONS: &str = "STATIONS";
pub(crate) const BLOCK_MGT_URL: &str = "BLOCK_MGT_URL";
pub(crate) const TIMEZONE: &str = "TIMEZONE";
{setting}pub(crate) const ISSUE_FORMAT: &str = "%d/%m/%Y";
"#
    );
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod orders;\n");
    project.write("crates/orders/src/orders.rs", &module);

    let correction = build_repaired(
        &project,
        [edit_files([Edit::new(
            "crates/orders/src/orders.rs",
            setting,
            "pub(crate) const DATE_FORMAT: &str = \"%d/%m/%Y\";\n",
        )])],
    )
    .await;

    let setting_at = line_of(&module, "DATE_FORMAT");
    for line in [
        "a format is the parser's syntax and never a deployment value",
        &format!("crates/orders/src/orders.rs:{setting_at}: setting `DATE_FORMAT` names a format"),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["STATIONS", "BLOCK_MGT_URL", "TIMEZONE", "ISSUE_FORMAT"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    let repaired = text(&project, "crates/orders/src/orders.rs");
    assert!(
        repaired.contains("\"%d/%m/%Y\"") && !repaired.contains("\"DATE_FORMAT\""),
        "{repaired}"
    );
}

// Unparseable modules report the `syn` error first, skipping other rules until
// the syntax is repaired.
#[tokio::test]
async fn module_unparsed() {
    let project = omnia_tree().await;
    let unterminated = "    let key = format!(\"orders.{id}\")\n";
    let module = format!(
        r"//! Reads orders.

/// The key of an order.
#[must_use]
pub fn key(id: &str) -> String {{
{unterminated}    key
}}

pub fn run() {{}}
"
    );
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod orders;\n");
    project.write("crates/orders/src/orders.rs", &module);
    let model = ScriptedModel::answering([EMPTY_REPORT, EMPTY_REPORT, EMPTY_REPORT])
        .calling(
            1,
            [edit_files([Edit::new(
                "crates/orders/src/orders.rs",
                unterminated,
                "    let key = format!(\"orders.{id}\");\n",
            )])],
        )
        .calling(
            2,
            [edit_files([Edit::new("crates/orders/src/orders.rs", "\npub fn run() {}\n", "")])],
        );

    OMNIA.build_work(&project, &model, &no_work()).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let refused = corrections(&model);
    let [unparsed, lifecycle] = refused.as_slice() else {
        panic!("two checks are refused: {refused:?}");
    };
    for line in [
        "a module that does not parse is read by no check and refused by the compiler; repair \
         its syntax through `edit_files`:",
        &format!("crates/orders/src/orders.rs:{}: ", line_of(&module, "    key")),
    ] {
        assert!(unparsed.contains(line), "the correction carries `{line}`: {unparsed}");
    }
    assert!(
        !unparsed.contains("a run of its own"),
        "a module that does not parse is read by no other rule: {unparsed}"
    );
    assert!(
        lifecycle.contains(&format!(
            "crates/orders/src/orders.rs:{}: a run of its own (`fn run`)",
            line_of(&module, "pub fn run")
        )),
        "the repaired module is read by every rule: {lifecycle}"
    );
    assert!(
        text(&project, "crates/orders/src/orders.rs").contains("format!(\"orders.{id}\");"),
        "the syntax is repaired"
    );
}

// `check_build` refuses a `pub(crate) async fn` handler in a work's part when
// `handlers()` does not register it.
#[tokio::test]
async fn unwired_handler() {
    let project = omnia_tree().await;
    let work = omnia_work();
    let unchained = "    Handlers::new()\n";
    let chained = "    Handlers::new().route(ORDERS_ID, get(read))\n";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([
                Edit::new(
                    "crates/orders/src/orders.rs",
                    OMNIA_HANDLER_MARKER,
                    OMNIA_HANDLER_FILLED,
                ),
                Edit::new("crates/orders/src/orders.rs", chained, unchained),
                Edit::new("crates/orders/tests/orders.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
            ])],
        )
        .calling(1, [edit_files([Edit::new("crates/orders/src/orders.rs", unchained, chained)])]);

    let accepted =
        OMNIA.build_work(&project, &model, &work).await.expect("the registered handler passes");
    model.assert_exhausted();

    assert_eq!(accepted.covered, ["REQ-001"]);
    let correction = correction(&model);
    let expected = format!(
        "crates/orders/src/orders.rs:{}: handler `read` is registered by no call of `handlers()`",
        line_of(OMNIA_MODULE, "pub(crate) async fn read")
    );
    assert!(
        correction.contains("every `pub(crate) async fn` handler in a part is registered")
            && correction.contains(&expected),
        "the correction names the unregistered handler at its line: {correction}"
    );
}
