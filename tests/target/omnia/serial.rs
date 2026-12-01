use super::{
    OMNIA_HANDLER_FILLED, OMNIA_HANDLER_MARKER, OMNIA_TEST_FILLED, OMNIA_TEST_MARKER,
    assert_parses, omnia_slice, omnia_tree, scaffold_slice, scenario,
};
use crate::{Edit, OMNIA, ScriptedModel, edit_files, files_under, routed, slice_for, text};

// A later serial slice (`index > 1`) extends the held module and test file in place rather than
// writing a numbered sibling.
#[tokio::test]
async fn serial_extend() {
    let project = omnia_tree().await;
    let mut first = omnia_slice();
    first.count = 2;
    let first_report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
    let first_model = ScriptedModel::answering([first_report]).calling(
        0,
        [edit_files([
            Edit::new("crates/orders/src/reading.rs", OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
            Edit::new("crates/orders/tests/reading.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        ])],
    );
    OMNIA.build_slice(&project, &first_model, &first).await.expect("first slice builds");
    first_model.assert_exhausted();
    let held_module = text(&project, "crates/orders/src/reading.rs");
    let held_tests = text(&project, "crates/orders/tests/reading.rs");
    let before = files_under(project.path());

    let mut second = slice_for("orders-reading", &["orders.list", "orders.count"]);
    second.id = "SLICE-002".to_owned();
    second.index = 2;
    second.count = 2;
    second.requirements[0].id = "REQ-002".to_owned();
    second.requirements[0].statement = vec!["Lists every order.".to_owned()];
    second.requirements[0].trigger = Some(routed("GET", "/orders"));
    second.requirements[0].scenarios = vec![scenario(
        "Every order is listed",
        &["an order 42"],
        "GET /orders is called",
        "the orders are answered",
    )];
    second.requirements[1].id = "REQ-003".to_owned();
    second.requirements[1].statement = vec!["Counts the orders.".to_owned()];
    let brief = scaffold_slice(&project, &second).await;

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
        text(&project, "crates/orders/src/reading.rs"),
        expected_module,
        "the held module is extended byte for byte with the second slice's route, handler, and \
         function"
    );
    let appended_test = r#"// REQ-002 orders.list: Every order is listed
//   Given an order 42
//   When GET /orders is called
//   Then the orders are answered
#[tokio::test]
#[ignore = "REQ-002 Every order is listed: unfilled"]
async fn every_order_is_listed() {
    let runtime = boot(backends().await).await;
    let request = Request::get("/orders").body(Bytes::new()).expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    let _ = (&status, &body);
    todo!("REQ-002 Every order is listed: arrange, act, assert")
}
"#;
    let expected_tests = format!("{}\n\n{appended_test}", held_tests.trim_end());
    assert_eq!(
        text(&project, "crates/orders/tests/reading.rs"),
        expected_tests,
        "the held test file is extended byte for byte with the second slice's ignored test"
    );
    assert_parses(&project, &["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]);
    for carried in [
        "- `crates/orders/src/reading.rs`: held, extended. Extended with this slice's markers, \
         listed below; fill them through `edit_files` and keep what the earlier slice wrote.",
        "- `crates/orders/tests/reading.rs`: held, extended with one ignored test per scenario of \
         this slice. Fill each new test through `edit_files`, replacing the block listed below, \
         and keep the earlier tests passing.",
        "1. The handler `list` of `GET /orders` in `crates/orders/src/reading.rs`, key `REQ-002 \
         orders.list: the handler`",
        "2. The function `count` in `crates/orders/src/reading.rs`, key `REQ-003 orders.count: \
         the behaviour`",
        "3. The test `every_order_is_listed` in `crates/orders/tests/reading.rs`, key `REQ-002 \
         Every order is listed: arrange, act, assert`",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// A held module without `handlers()` gains one on the first routed slice, and a held `handlers()`
// rewritten into a shape `syn` cannot anchor is named in the brief for the turn to wire.
#[tokio::test]
async fn serial_routes() {
    let project = omnia_tree().await;
    let mut first = slice_for("orders-reading", &["orders.validate"]);
    first.count = 3;
    let first_model = ScriptedModel::answering([
        r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#,
    ])
    .calling(
        0,
        [edit_files([Edit::new(
            "crates/orders/src/reading.rs",
            "REQ-001 orders.validate: the behaviour",
            "pub fn validate() -> Result<()> {\n    Ok(())\n}",
        )])],
    );
    OMNIA.build_slice(&project, &first_model, &first).await.expect("first slice of functions");
    first_model.assert_exhausted();

    let mut second = omnia_slice();
    second.id = "SLICE-002".to_owned();
    second.index = 2;
    second.count = 3;
    second.requirements[0].id = "REQ-002".to_owned();
    second.types = Vec::new();
    scaffold_slice(&project, &second).await;

    let module = text(&project, "crates/orders/src/reading.rs");
    assert!(
        module.contains(
            "pub(crate) fn handlers() -> Handlers {\n    \
             Handlers::new().route(ORDERS_ID, get(read))\n}\n"
        ),
        "a held module with no `handlers()` yet gains `handlers()` on the first routed slice: \
         {module}"
    );
    assert!(
        text(&project, "crates/orders/src/lib.rs")
            .contains("Handlers::from([reading::handlers()])"),
        "the stem's entry gains `reading::handlers()` when the part gains its first route"
    );
    assert_parses(&project, &["crates/orders/src/lib.rs", "crates/orders/src/reading.rs"]);

    // rewrite `handlers()` to bind a local value so `chain_end` finds no tail chain
    let custom_routes = module.replace(
        "    Handlers::new().route(ORDERS_ID, get(read))\n",
        "    let handlers = Handlers::new().route(ORDERS_ID, get(read));\n    handlers\n",
    );
    project.write("crates/orders/src/reading.rs", &custom_routes);

    let mut third = omnia_slice();
    third.id = "SLICE-003".to_owned();
    third.index = 3;
    third.count = 3;
    third.requirements[0].id = "REQ-003".to_owned();
    third.requirements[0].subject = "orders.remove".to_owned();
    third.requirements[0].trigger = Some(routed("DELETE", "/orders/{id}"));
    third.requirements[0].scenarios.clear();
    third.types = Vec::new();
    let third_model = ScriptedModel::answering([
        r#"{"covered": [], "written": ["crates/orders/src/reading.rs"]}"#,
    ])
    .calling(
        0,
        [edit_files([Edit::new(
            "crates/orders/src/reading.rs",
            "    let handlers = Handlers::new().route(ORDERS_ID, get(read));\n    handlers\n",
            "    Handlers::new().route(ORDERS_ID, get(read)).route(ORDERS_ID, delete(remove))\n",
        )])],
    );
    OMNIA
        .build_slice(&project, &third_model, &third)
        .await
        .expect("third slice with unanchored chain");
    third_model.assert_exhausted();

    let brief = &third_model.seen()[0].messages[0];
    let unanchored = "- `.route(ORDERS_ID, delete(remove))` in `handlers()` of \
                      `crates/orders/src/reading.rs` holds no chain anchor, so the registration \
                      was not added: register the handler in the router chain through \
                      `edit_files`.";
    assert!(brief.contains(unanchored), "the brief names the unanchored registration: {brief}");
}

// A part's owned design types travel with its first slice alone, so a later slice keeps the laid
// struct and leaves the `Type:` block in its design cut as a referenced type.
#[tokio::test]
async fn serial_types() {
    let project = omnia_tree().await;
    let mut first = omnia_slice();
    first.count = 2;
    first.design =
        "# Design\n\nType: orders.Order\n```ts\ninterface Order {\n  id: string;\n}\n```\n"
            .to_owned();
    let first_brief = scaffold_slice(&project, &first).await;
    assert!(
        first_brief.contains(
            "Type: orders.Order — laid in the tree by the adapter before this turn, as the \
             scaffold section says."
        ),
        "the first slice's brief replaces the laid type block with a pointer: {first_brief}"
    );

    let mut second = omnia_slice();
    second.id = "SLICE-002".to_owned();
    second.index = 2;
    second.count = 2;
    second.requirements[0].id = "REQ-002".to_owned();
    second.requirements[0].subject = "orders.archive".to_owned();
    second.requirements[0].statement = vec!["Archives an Order by its id.".to_owned()];
    second.requirements[0].trigger = Some(routed("POST", "/orders/{id}/archive"));
    second.types = Vec::new();
    second.design = first.design.clone();
    let second_brief = scaffold_slice(&project, &second).await;

    let module = text(&project, "crates/orders/src/reading.rs");
    assert_eq!(
        module.matches("pub struct Order {").count(),
        1,
        "`Order` is laid once by the first slice and kept on the second: {module}"
    );
    assert!(
        !second_brief.contains("The design types `Order`"),
        "the second slice lays no design types of its own: {second_brief}"
    );
    assert!(
        second_brief.contains("Type: orders.Order\n```ts\ninterface Order"),
        "the second slice's design cut keeps `Order` as a referenced type: {second_brief}"
    );
}
