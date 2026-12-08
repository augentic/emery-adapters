use super::{
    OMNIA_HANDLER_FILLED, OMNIA_HANDLER_MARKER, OMNIA_TEST_FILLED, OMNIA_TEST_MARKER,
    assert_parses, omnia_tree, omnia_work, scaffold_work, scenario,
};
use crate::{Edit, OMNIA, ScriptedModel, edit_files, files_under, routed, text, work_for};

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
    second.requirements[0].trigger = Some(routed("GET", "/orders"));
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
    let appended_test = r#"// REQ-002 orders.list: scenario 1
//   Given an order 42
//   When GET /orders is called
//   Then the orders are answered
#[tokio::test]
#[ignore = "REQ-002 scenario 1: unfilled"]
async fn get_orders_is_called() {
    let runtime = boot(backends().await).await;
    let request = Request::get("/orders").body(Bytes::new()).expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    let _ = (&status, &body);
    todo!("REQ-002 scenario 1: arrange, act, assert")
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
         scenario 1: arrange, act, assert`",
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
    third.requirements[0].trigger = Some(routed("DELETE", "/orders/{id}"));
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
