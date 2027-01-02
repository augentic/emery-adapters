use super::checks::{corrections, failing_loop};
use super::{
    OMNIA_HANDLER_FILLED, OMNIA_HANDLER_MARKER, OMNIA_PATH_CRATE_ANCHOR, OMNIA_PATH_CRATE_LINE,
    OMNIA_TEST_FILLED, OMNIA_TEST_MARKER, START_TESTS, assert_parses, omnia_tree, omnia_work,
    passing, scaffold_work, scenario, start_manifest, startup_tree, startup_work, uncontracted,
};
use crate::{
    Edit, File, OMNIA, Provenance, Scratch, ScriptedModel, Status, edit_files, exit, files_under,
    text, work_for, write_files,
};

// A later build adding a stem keeps the startup suite an earlier
// `start`-only build laid as it stood, lays the stem's crate as any build
// does, and its verification runs the suite again: the kept requirement,
// judged whole, passes while its scenario's test does, and fails once it
// fails.
#[tokio::test]
async fn startup_kept() {
    let project = startup_tree().await;
    let suite = text(&project, START_TESTS);
    let harness = ["build.rs", "tests/support/mod.rs"].map(|path| text(&project, path));

    let mut second = startup_work();
    second.first = true;
    second.held = vec!["REQ-001".to_owned(), "REQ-002".to_owned()];
    let mut orders = omnia_work();
    let mut read = orders.requirements.remove(0);
    read.id = "REQ-003".to_owned();
    second.requirements.push(read);
    second.route(2, "GET", "/orders/{id}");
    let brief = scaffold_work(&project, &second).await;

    assert_eq!(text(&project, START_TESTS), suite, "the suite stands as laid");
    for (path, held) in ["build.rs", "tests/support/mod.rs"].iter().zip(&harness) {
        assert_eq!(&text(&project, path), held, "`{path}` stands as laid");
    }
    assert_eq!(
        text(&project, "Cargo.toml"),
        start_manifest().replace(
            OMNIA_PATH_CRATE_ANCHOR,
            &format!("{OMNIA_PATH_CRATE_ANCHOR}{OMNIA_PATH_CRATE_LINE}")
        ),
        "the harness lines stand beside the stem's line"
    );
    assert!(
        text(&project, "crates/orders/tests/orders.rs").contains("REQ-003 SCN-001"),
        "the stem's scenario is laid in its own crate"
    );
    assert!(
        brief.contains("`tests/start.rs`: held, the startup scenarios an earlier build laid"),
        "{brief}"
    );
    let assignment = uncontracted(second.assignment());

    // the kept test passes
    let model = ScriptedModel::default();
    let toolchain = passing(&project);
    let verdict = OMNIA
        .verify_scripted(&project, &model, &toolchain, assignment.clone())
        .await
        .expect("a verdict");
    let kept = |verdict: &emery_sdk::target::Verdict| {
        verdict
            .checks
            .iter()
            .find(|check| check.obligation == "REQ-002")
            .cloned()
            .unwrap_or_else(|| panic!("a check of the kept scenario: {:?}", verdict.checks))
    };
    let check = kept(&verdict);
    assert_eq!((check.status, check.provenance), (Status::Passed, Provenance::Code), "{check:?}");
    assert_eq!(check.command, "cargo test -p guest --test start");

    // the kept test fails
    let failing = failing_loop(
        &project,
        "get_nothing_here_is_requested",
        &[("orders", "orders", "test get_orders_42_is_called ... ignored")],
    )
    .answering(
        &["env", "cargo", "test", "-p", "guest", "--test", "start"],
        exit(
            101,
            "test the_service_starts ... ignored\ntest get_nothing_here_is_requested ... FAILED",
            "",
        ),
    );
    let verdict = OMNIA
        .verify_scripted(&project, &ScriptedModel::default(), &failing, assignment.clone())
        .await
        .expect("a failed verdict is an answer");
    let check = kept(&verdict);
    assert_eq!((check.status, check.provenance), (Status::Failed, Provenance::Code), "{check:?}");
    assert!(check.output.contains("get_nothing_here_is_requested ... FAILED"), "{}", check.output);
}

// A later build over a stem the tree holds extends the held module and test
// file in place rather than writing a numbered sibling.
#[tokio::test]
async fn amended_extend() {
    let project = omnia_tree().await;
    let first = omnia_work();
    let first_report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]}"#;
    let first_model = ScriptedModel::answering([first_report]).calling(
        0,
        [edit_files([
            Edit::new("crates/orders/src/orders.rs", OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
            Edit::new("crates/orders/tests/orders.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        ])],
    );
    OMNIA.build_work(&project, &first_model, &first).await.expect("first build builds");
    first_model.assert_exhausted();
    let held_module = text(&project, "crates/orders/src/orders.rs");
    let held_tests = text(&project, "crates/orders/tests/orders.rs");
    let before = files_under(project.path());

    let mut second = work_for(&["orders.list", "orders.count"]);
    second.requirements[0].id = "REQ-002".to_owned();
    second.requirements[0].statement = "Lists every order.".to_owned();
    second.route(0, "GET", "/orders");
    second.requirements[0].scenarios =
        vec![scenario(&["an order 42"], "GET /orders is called", "the orders are answered")];
    second.requirements[1].id = "REQ-003".to_owned();
    second.requirements[1].statement = "Counts the orders.".to_owned();
    let brief = scaffold_work(&project, &second).await;

    assert_eq!(files_under(project.path()), before, "no numbered module or extra file is written");
    let appended_module = r#"pub(crate) const ORDERS: &str = "/orders";

/// The output of `GET /orders`.
#[derive(Debug, Serialize)]
pub struct ListOutput {}

// REQ-002 orders.list: Lists every order.
pub(crate) async fn list() -> Result<Json<ListOutput>> {
    todo!("REQ-002 orders.list: the handler")
}

// REQ-003 orders.count: Counts the orders.
/// The behaviour `orders.count` states.
///
/// # Errors
///
/// As the requirement states.
pub fn count() -> Result<()> {
    todo!("REQ-003 orders.count: the behaviour")
}
"#;
    let expected_module = format!(
        "{}\n\n{appended_module}",
        held_module
            .replace(
                "Handlers::new().route(ORDERS_ID, get(read))",
                "Handlers::new().route(ORDERS_ID, get(read)).route(ORDERS, get(list))"
            )
            .trim_end()
    );
    assert_eq!(
        text(&project, "crates/orders/src/orders.rs"),
        expected_module,
        "the held module is extended byte for byte with the second build's route, handler, and \
         function"
    );
    let appended_test = r#"// REQ-002 orders.list: SCN-001
//   Given an order 42
//   When GET /orders is called
//   Then the orders are answered
#[tokio::test]
#[ignore = "REQ-002 SCN-001: unfilled"]
async fn get_orders_is_called() {
    let runtime = boot(backends().await).await;
    let request = Request::get("/orders").body(Bytes::new()).expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    let _ = (&status, &body);
    todo!("REQ-002 SCN-001: arrange, act, assert")
}
"#;
    let expected_tests = format!("{}\n\n{appended_test}", held_tests.trim_end());
    assert_eq!(
        text(&project, "crates/orders/tests/orders.rs"),
        expected_tests,
        "the held test file is extended byte for byte with the second build's ignored test"
    );
    assert_parses(&project, &["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]);
    for carried in [
        "- `crates/orders/src/orders.rs`: held, extended. Extended with this build's markers, \
         listed below; fill them through `edit_files` and keep what the module already holds.",
        "- `crates/orders/tests/orders.rs`: held, extended with one ignored test per scenario \
         this build lays. Fill each new test through `edit_files`, replacing the block listed \
         below, and keep the earlier tests passing.",
        "1. The handler `list` of `GET /orders` in `crates/orders/src/orders.rs`, key `REQ-002 \
         orders.list: the handler`",
        "2. The function `count` in `crates/orders/src/orders.rs`, key `REQ-003 orders.count: \
         the behaviour`",
        "3. The test `get_orders_is_called` in `crates/orders/tests/orders.rs`, key `REQ-002 \
         SCN-001: arrange, act, assert`",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// A held module without `handlers()` gains one on the first routed work, and a held `handlers()`
// rewritten into a shape `syn` cannot anchor is named in the brief for the turn to wire.
#[tokio::test]
async fn amended_routes() {
    let project = omnia_tree().await;
    let first = work_for(&["orders.validate"]);
    let first_model = ScriptedModel::answering([
        r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs"]}"#,
    ])
    .calling(
        0,
        [edit_files([Edit::new(
            "crates/orders/src/orders.rs",
            "REQ-001 orders.validate: the behaviour",
            "pub fn validate() -> Result<()> {\n    Ok(())\n}",
        )])],
    );
    OMNIA.build_work(&project, &first_model, &first).await.expect("first build of functions");
    first_model.assert_exhausted();

    let mut second = omnia_work();
    second.requirements[0].id = "REQ-002".to_owned();
    scaffold_work(&project, &second).await;

    let module = text(&project, "crates/orders/src/orders.rs");
    assert!(
        module.contains(
            "pub(crate) fn handlers() -> Handlers {\n    \
             Handlers::new().route(ORDERS_ID, get(read))\n}\n"
        ),
        "a held module with no `handlers()` yet gains `handlers()` on the first routed work: \
         {module}"
    );
    assert!(
        text(&project, "crates/orders/src/lib.rs").contains("Handlers::from([orders::handlers()])"),
        "the stem's entry gains `orders::handlers()` when the part gains its first route"
    );
    assert_parses(&project, &["crates/orders/src/lib.rs", "crates/orders/src/orders.rs"]);

    // rewrite `handlers()` to bind a local value so `chain_end` finds no tail chain
    let custom_routes = module.replace(
        "    Handlers::new().route(ORDERS_ID, get(read))\n",
        "    let handlers = Handlers::new().route(ORDERS_ID, get(read));\n    handlers\n",
    );
    project.write("crates/orders/src/orders.rs", &custom_routes);

    let mut third = omnia_work();
    third.requirements[0].id = "REQ-003".to_owned();
    third.requirements[0].subject = "orders.remove".to_owned();
    third.route(0, "DELETE", "/orders/{id}");
    third.requirements[0].scenarios.clear();
    let third_model = ScriptedModel::answering([
        r#"{"covered": [], "written": ["crates/orders/src/orders.rs"]}"#,
    ])
    .calling(
        0,
        [edit_files([Edit::new(
            "crates/orders/src/orders.rs",
            "    let handlers = Handlers::new().route(ORDERS_ID, get(read));\n    handlers\n",
            "    Handlers::new().route(ORDERS_ID, get(read)).route(ORDERS_ID, delete(remove))\n",
        )])],
    );
    OMNIA
        .build_work(&project, &third_model, &third)
        .await
        .expect("third build with unanchored chain");
    third_model.assert_exhausted();

    let brief = &third_model.seen()[0].messages[0];
    let unanchored = "- `.route(ORDERS_ID, delete(remove))` in `handlers()` of \
                      `crates/orders/src/orders.rs` holds no chain anchor, so the registration \
                      was not added: register the handler in the router chain through \
                      `edit_files`.";
    assert!(brief.contains(unanchored), "the brief names the unanchored registration: {brief}");
}

// A whole write over an extended module keeps what an earlier build left in
// it: one deleting the earlier handler is refused, unless the assignment
// retires that handler's requirement.
#[tokio::test]
async fn amended_guard() {
    const MODULE: &str = "crates/orders/src/orders.rs";
    let report = r#"{"covered": ["REQ-003"], "written": ["crates/orders/src/orders.rs"]}"#;
    let mut second = work_for(&["orders.count"]);
    second.requirements[0].id = "REQ-003".to_owned();
    second.requirements[0].statement = "Counts the orders.".to_owned();
    let count = "REQ-003 orders.count: the behaviour";
    let rewritten = |held: &str| {
        let handler = held.find("// REQ-001 orders.read").expect("the earlier handler stands");
        let kept = held[..handler]
            .replace("    Handlers::new().route(ORDERS_ID, get(read))\n", "    Handlers::new()\n");
        format!(
            "{kept}// REQ-003 orders.count: Counts the orders.\n/// Counts the orders.\n///\n/// \
             # Errors\n///\n/// As the requirement states.\npub fn count() -> Result<()> {{\n    \
             Ok(())\n}}\n"
        )
    };

    // the earlier handler is the earlier build's, so the write is refused
    let project = omnia_tree().await;
    let held = first_build(&project).await;
    let model = ScriptedModel::answering([report]).calling(
        0,
        [
            write_files([File::new(MODULE, rewritten(&held))]),
            edit_files([Edit::new(MODULE, count, "pub fn count() -> Result<()> {\n    Ok(())\n}")]),
        ],
    );
    OMNIA.build_work(&project, &model, &second).await.expect("the edited module is accepted");
    model.assert_exhausted();
    let refused = model
        .exchanges()
        .into_iter()
        .find(|exchange| exchange.tool == "write_files")
        .and_then(|exchange| exchange.outcome.err())
        .expect("the whole write is refused");
    assert!(
        refused.contains("drops what the skeleton holds: `fn read`"),
        "the refusal names the earlier handler: {refused}"
    );
    assert!(text(&project, MODULE).contains("async fn read("), "the earlier handler stands");

    // retiring the handler's requirement lets the write drop it
    let project = omnia_tree().await;
    let held = first_build(&project).await;
    let mut retiring = second.clone();
    retiring.retired = omnia_work().requirements;
    let model = ScriptedModel::answering([report])
        .calling(0, [write_files([File::new(MODULE, rewritten(&held))])]);
    OMNIA.build_work(&project, &model, &retiring).await.expect("the retiring write is accepted");
    model.assert_exhausted();
    assert!(!text(&project, MODULE).contains("async fn read("), "the retired handler is gone");
    assert!(!text(&project, MODULE).contains("get(read)"), "and so is its route");
}

#[tokio::test]
async fn standing_inputs() {
    let project = omnia_tree().await;
    let module = "crates/orders/src/orders.rs";
    let held = first_build(&project).await;
    let standing = r#"#[derive(omnia_sdk::Settings)]
#[setting(prefix = "QUOTES_")]
struct Rates {
    rates_url: Option<String>,
}

// REQ-002 orders.quote
pub(crate) async fn quote(headers: axum::http::HeaderMap) -> Result<Json<ReadOutput>> {
    headers.get("x-client").ok_or_else(|| omnia_sdk::bad_request!("client"))?;
    let rates = Rates::load().await?;
    if let Some(url) = rates.rates_url {
        omnia_sdk::http::get(url).fetch().await?;
    }
    Ok(Json(ReadOutput {}))
}
"#;
    let gate = r#"    if headers.get("x-zone").is_none() {
        return Err(omnia_sdk::bad_request!("zone"));
    }
"#;
    let held = held
        .replace("get(read))", "get(read)).route(\"/quotes\", get(quote))")
        .replace("fn read(", "fn read(headers: axum::http::HeaderMap, ")
        .replace(OMNIA_HANDLER_FILLED, &format!(
            "    headers.get(\"x-client\").ok_or_else(|| omnia_sdk::bad_request!(\"client\"))?;\n{gate}{OMNIA_HANDLER_FILLED}"
        ));
    project.write(module, format!("{held}\n{standing}"));

    let mut work = work_for(&["orders.read", "orders.quote"]);
    work.requirements[0].statement =
        "Require the X-Client caller header to read orders.".to_owned();
    work.requirements[1].statement =
        "Read quotes from https://rates.example/today for the X-Client caller header.".to_owned();
    work.held.push("REQ-002".to_owned());
    let mut assignment = work.assignment();
    assignment.operations.retain(|op| op.id() != "REQ-001");
    let load = "    let rates = Rates::load().await?;";
    let optional = "if let Some(url) = rates.rates_url {\n        omnia_sdk::http::get(url).fetch().await?;\n    }";
    let required = "omnia_sdk::http::get(&rates.rates_url).fetch().await?;";
    let cloned = "omnia_sdk::http::get(rates.rates_url.clone()).fetch().await?;";
    let report = r#"{"covered":[],"written":["crates/orders/src/orders.rs"]}"#;
    let model = ScriptedModel::answering([report, report, report])
        .calling(
            0,
            [edit_files([
                Edit::new(module, load, format!("{gate}{load}")),
                Edit::new(module, "rates_url: Option<String>", "rates_url: String"),
                Edit::new(module, optional, required),
            ])],
        )
        .calling(
            1,
            [edit_files([
                Edit::new(module, format!("{gate}{load}"), load),
                Edit::new(module, required, cloned),
            ])],
        )
        .calling(
            2,
            [edit_files([
                Edit::new(module, load, ""),
                Edit::new(
                    module,
                    cloned,
                    "omnia_sdk::http::get(\"https://rates.example/today\").fetch().await?;",
                ),
            ])],
        );
    let accepted =
        OMNIA.build_assignment(&project, &model, assignment).await.expect("amended quote");
    model.assert_exhausted();
    let findings = corrections(&model);
    let [first, second] = findings.as_slice() else { panic!("{findings:?}") };
    assert!(first.contains("x-zone") && first.contains("QUOTES_RATES_URL"), "{first}");
    assert!(!first.contains("GET /orders/"), "{first}");
    assert!(!second.contains("x-zone") && second.contains("QUOTES_RATES_URL"), "{second}");
    assert_eq!(accepted.written, [module]);
    assert!(text(&project, module).starts_with(&held));
}

// Builds `omnia_work` over `project` with its markers filled, answering the
// module it leaves.
async fn first_build(project: &Scratch) -> String {
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]}"#;
    let model = ScriptedModel::answering([report]).calling(
        0,
        [edit_files([
            Edit::new("crates/orders/src/orders.rs", OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
            Edit::new("crates/orders/tests/orders.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        ])],
    );
    OMNIA.build_work(project, &model, &omnia_work()).await.expect("first build builds");
    model.assert_exhausted();
    text(project, "crates/orders/src/orders.rs")
}
