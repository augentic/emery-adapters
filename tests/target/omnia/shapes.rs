use super::{
    EMPTY_REPORT, OMNIA_FUNCTION_MODULE, OMNIA_HANDLER_MARKER, OMNIA_MANIFEST, OMNIA_TEST_FILLED,
    OMNIA_TEST_MARKER, assert_parses, line_of, omnia_function_entry, omnia_tree, omnia_work,
    scaffold_work, scenario,
};
use crate::{
    Edit, File, OMNIA, ScriptedModel, correction, edit_files, text, work, work_for, write_files,
};

// A scenario stating a status other than `200` gives its handler a `(StatusCode, Json<Output>)`
// return, and store/cache words in the design select `keyvalue` and `sql` passages.
#[tokio::test]
async fn status() {
    let project = omnia_tree().await;
    let mut work = omnia_work();
    work.requirements[0].scenarios.push(scenario(
        &["no order 7"],
        "GET /orders/7 is called",
        "the status is 404 and the body names `not_found`",
    ));
    work.design = "# Design\n\n## Type: Order\n\nAn id and its items.\n\n## APIs and \
                    integrations\n\nStore (PostgreSQL): orders are read from the database. \
                    Cache (Redis): an order is cached under a TTL.\n"
        .to_owned();

    let brief = scaffold_work(&project, &work).await;

    let reading = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        "use axum::http::StatusCode;\n",
        "Handlers::new().route(ORDERS_ID, get(read))\n",
        "pub(crate) async fn read(Path(id): Path<String>) -> Result<(StatusCode, Json<ReadOutput>)> {\n",
    ] {
        assert!(reading.contains(carried), "the part carries `{carried}`: {reading}");
    }
    assert!(!reading.contains("Result<Json<ReadOutput>>"), "the pair takes the place of the JSON");
    assert_parses(&project, &["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]);

    for carried in [
        "Its `Ok` is a `(StatusCode, Json<ReadOutput>)` pair, since a scenario states a status: \
         answer the status the outcome earns, `StatusCode::CREATED` for a creation, \
         `StatusCode::SERVICE_UNAVAILABLE` where a probe found its store down; an error status, \
         a `404`, is the error the errors passage maps to it.",
        "From `references/handlers.md`, under \"A status of its own\":\n\n",
        "pub mod keyvalue {\n",
        "pub mod sql {\n",
        "    pub struct Row { pub fields: Vec<Field> }\n    impl Row {\n",
        "    pub struct Field { pub name: String, pub value: Value }\n    pub enum Value {",
        "// omnia_wasi_keyvalue: seeding `STATE_BUCKET` before a call\n",
        "impl ScriptedTables {   // Default: unmatched statements fail with `sql::Error::Invalid`;",
        "    pub fn on_query(self, matches: impl Fn(&str, &[sql::Value]) -> bool + Send + Sync + \
         'static, result: sql::ResultSet) -> Self\n",
        "pub struct ResultSet { pub columns: Vec<String>, pub rows: Vec<Row> }\n",
        "pub struct Executed { pub binding: String, pub sql: String, pub params: Vec<sql::Value> }\n",
        "| `keyvalue` |",
        "| `sql` |",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }

    // a `200` scenario keeps `Json<Output>` beside a sibling stating `201`
    let project = omnia_tree().await;
    let mut work = work_for(&["orders.create", "orders.read"]);
    work.route(0, "POST", "/orders");
    work.requirements[0].scenarios = vec![scenario(
        &["no order"],
        "POST /orders is called with the order in the body",
        "the order is created and the status is 201",
    )];
    work.route(1, "GET", "/orders/{id}");
    work.requirements[1].scenarios = vec![scenario(
        &["an order 42 of 640 lines"],
        "GET /orders/42 is called",
        "the status is 200 and the body holds 640 lines",
    )];

    let brief = scaffold_work(&project, &work).await;

    let module = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        "use axum::http::StatusCode;\n",
        "    Handlers::new().route(ORDERS, post(create)).route(ORDERS_ID, get(read))\n",
        "pub(crate) async fn create(\n    Json(input): Json<CreateInput>,\n) -> \
         Result<(StatusCode, Json<CreateOutput>)> {\n",
        "pub(crate) async fn read(Path(id): Path<String>) -> Result<Json<ReadOutput>> {\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    assert_eq!(module.matches("StatusCode").count(), 2, "one import, one pair: {module}");
    assert_parses(&project, &["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]);

    for carried in [
        "Its `Ok` is a `(StatusCode, Json<CreateOutput>)` pair, since a scenario states a status: \
         answer the status the outcome earns, `StatusCode::CREATED` for a creation,",
        "Its `Ok` is answered `200` as JSON; for another status, change the return type to \
         `Result<(StatusCode, Json<ReadOutput>)>` and answer the pair, as the handlers \
         reference shows.",
        "From `references/handlers.md`, under \"A status of its own\":\n\n",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// `SCREAMING_SNAKE` keys in the build lay `<Part>Settings` and `"<value>"` seeds in `backends()`,
// excluding status names and the part's path constant, and covering the requirement with `"<value>"`
// left in `backends()` is refused.
#[tokio::test]
async fn settings_laid() {
    let project = omnia_tree().await;
    let mut work = omnia_work();
    work.requirements[0].statement =
        "Answers the order by its id, priced through the rates service at `ORDERS_RATE_URL` \
         under the order type `ORDERS_TYPE`."
            .to_owned();
    work.requirements[0].scenarios[0]
        .then
        .push("the status is `OK` and the rate came from `ORDERS_RATE_URL`".to_owned());
    let seeds = "    Backends::defaults().await.config([(\"ORDERS_RATE_URL\", \"<value>\"), \
                 (\"ORDERS_TYPE\", \"<value>\")])\n";
    let seeded = "    Backends::defaults().await.config([(\"ORDERS_RATE_URL\", \"http://rates\"), \
                  (\"ORDERS_TYPE\", \"retail\")])\n";
    let loaded = "    let settings = OrdersSettings::load().await?;\n    let _ = (&id, \
                  &settings);\n    Ok(Json(ReadOutput {}))\n";
    let scaffolded_use = "use omnia_sdk::{Handlers, Result, Settings};\n";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([
                Edit::new("crates/orders/src/orders.rs", OMNIA_HANDLER_MARKER, loaded),
                Edit::new("crates/orders/tests/orders.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
            ])],
        )
        .calling(1, [edit_files([Edit::new("crates/orders/tests/orders.rs", seeds, seeded)])]);

    OMNIA.build_work(&project, &model, &work).await.expect("the seeded tree is accepted");
    model.assert_exhausted();

    let module = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        scaffolded_use,
        "// The settings the part reads: `ORDERS_RATE_URL`, `ORDERS_TYPE`.\n#[derive(Debug, \
         Settings)]\n#[setting(prefix = \"ORDERS_\")]\npub(crate) struct OrdersSettings {\n    \
         rate_url: String,\n    #[setting(key = \"ORDERS_TYPE\")]\n    type_: String,\n}\n",
        loaded,
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    for absent in ["ok: String", "id: String,\n    #[setting"] {
        assert!(!module.contains(absent), "`{absent}` is no setting: {module}");
    }
    let tests = text(&project, "crates/orders/tests/orders.rs");
    for carried in [
        "use omnia_test::host::{Backends, send};\n",
        "// The backends every scenario starts from, the part's settings seeded: give each its\n\
         // value for the scenarios, and set a double on the backends in the arrangement.\nasync \
         fn backends() -> Backends {\n",
        seeded,
    ] {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }
    assert!(!tests.contains("<value>"), "the seeds are filled: {tests}");
    assert_parses(&project, &["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]);

    let correction = correction(&model);
    let seeds_at = line_of(&tests, "Backends::defaults().await.config(");
    let finding = format!(
        "crates/orders/tests/orders.rs:{seeds_at}: REQ-001 is covered and `backends()` \
         seeds the placeholder `\"<value>\"`"
    );
    for line in [
        "each `\"<value>\"` the file's `backends()` seeds a setting with replaced with the \
         value the scenarios run under",
        &finding,
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    assert!(!correction.contains("unfilled"), "the filled test is no finding: {correction}");

    let brief = &model.seen()[0].messages[0];
    for carried in [
        "The settings `OrdersSettings` in `crates/orders/src/orders.rs` read `ORDERS_RATE_URL` \
         and `ORDERS_TYPE`, as the requirements spell them: load them with \
         `OrdersSettings::load().await?` where a body needs one, narrow each field from \
         `String` to the type its value parses as, drop a field the requirements spell for \
         something other than a setting, and give each key its value in place of `\"<value>\"` in the \
         tests' `backends()`.\n",
        "From `references/omnia-api.md`, under \"Settings — `omnia_sdk::Settings`\":",
        "| `config` | `.config([(\"RATES_URL\", \"https://rates.example/v1\")])` |",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// Probe words select the probe idiom without changing a `200`-default handler's return type or
// adding crates beyond the four fixed manifest lines.
#[tokio::test]
async fn probe() {
    let project = omnia_tree().await;
    let mut work = omnia_work();
    work.requirements[0].subject = "health.ready".to_owned();
    work.requirements[0].statement =
        "Answers whether the store answers a probe within its deadline.".to_owned();
    work.route(0, "GET", "/health/ready");
    work.requirements[0].scenarios[0].when = "GET /health/ready is called".to_owned();
    work.requirements[0].scenarios[0].then = vec!["the store's readiness is answered".to_owned()];
    let model = ScriptedModel::answering([EMPTY_REPORT]).calling(
        0,
        [write_files([File::new("crates/health/src/health.rs", "//! Written over.\n")])],
    );

    OMNIA.build_work(&project, &model, &work).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let health = text(&project, "crates/health/src/health.rs");
    for carried in [
        "Handlers::new().route(HEALTH_READY, get(ready))\n",
        "pub(crate) async fn ready() -> Result<Json<ReadyOutput>> {\n    todo!(\"REQ-001 \
         health.ready: the handler\")\n}\n",
    ] {
        assert!(health.contains(carried), "the part carries `{carried}`: {health}");
    }
    assert!(!health.contains("StatusCode"), "a probe stating no status answers JSON: {health}");
    assert_parses(&project, &["crates/health/src/health.rs", "crates/health/tests/health.rs"]);
    assert_eq!(
        text(&project, "crates/health/Cargo.toml"),
        OMNIA_MANIFEST.replace("orders", "health"),
        "the probe's manifest holds the four fixed lines alone"
    );

    let brief = &model.seen()[0].messages[0];
    assert!(
        brief.contains(
            "Its `Ok` is answered `200` as JSON; for another status, change the return type to \
             `Result<(StatusCode, Json<ReadyOutput>)>` and answer the pair"
        ),
        "the hint names the pair: {brief}"
    );
    assert!(
        brief.contains("From `references/handlers.md`, under \"A probe\":\n\n"),
        "the probe idiom is quoted: {brief}"
    );
    let manifest_cited = "- `crates/health/Cargo.toml`: scaffolded. One `<crate>.workspace = \
                          true` line at the end of `[dependencies]` for each crate your code \
                          uses beyond the four it holds;";
    assert!(brief.contains(manifest_cited), "the brief carries `{manifest_cited}`: {brief}");
    let write = model
        .exchanges()
        .into_iter()
        .find(|exchange| exchange.tool == "write_files")
        .expect("the write reached its tool");
    let refusal = write.outcome.expect_err("a write dropping the skeleton is refused");
    assert!(
        refusal.contains(
            "`REQ-001`, `fn ready`, `struct ReadyOutput`, `const HEALTH_READY`, `fn handlers`"
        ),
        "the guard keeps the id and every item the scaffold named: {refusal}"
    );

    // a held manifest stands and passes a whole write of its bytes
    let project = omnia_tree().await;
    let held = OMNIA_MANIFEST.replace("orders", "health");
    project.write("crates/health/Cargo.toml", &held);
    let model = ScriptedModel::answering([EMPTY_REPORT])
        .calling(0, [write_files([File::new("crates/health/Cargo.toml", &held)])]);

    OMNIA.build_work(&project, &model, &work).await.expect("a turn filling nothing");
    model.assert_exhausted();

    assert_eq!(text(&project, "crates/health/Cargo.toml"), held, "the held manifest stands");
    let brief = &model.seen()[0].messages[0];
    let cited = "- `crates/health/Cargo.toml`: held. One `<crate>.workspace = true` line at the \
                 end of `[dependencies]` for each crate your code uses beyond the four it holds;";
    assert!(brief.contains(cited), "the brief carries `{cited}`: {brief}");
    let write = model
        .exchanges()
        .into_iter()
        .find(|exchange| exchange.tool == "write_files")
        .expect("the write reached its tool");
    write.outcome.expect("a write of the manifest as held passes");
}

// Roles are scoped to the build's own text and design paragraphs citing its ids (including
// `through` ranges) or citing none, and inbound `HTTP`/`REST`/`API` words select no upstream role.
#[tokio::test]
async fn scoped_roles() {
    let project = omnia_tree().await;
    let mut work = omnia_work();
    work.requirements[0].id = "REQ-002".to_owned();
    work.requirements[0].statement =
        "Answers the order by its id to a caller presenting a bearer token.".to_owned();
    work.design = r"# Design

## APIs and integrations

Inbound HTTP surfaces, a REST API over JSON: `GET /api/orders/{id}` answers the order (REQ-002).

Cache (Redis via `ioredis:Redis`): order-by-id reads are cache-aside under `orders-api:order:{id}` with a TTL of 60 seconds (REQ-001 through REQ-003).

Broker (Kafka via `kafkajs`): `order.placed` is published on placement and consumed by the fulfilment worker (REQ-007 through REQ-009).

Store (PostgreSQL via `pg:Pool`): connection string from `DATABASE_URL`; order fetch `SELECT * FROM orders WHERE id = $1`.
"
    .to_owned();

    let brief = scaffold_work(&project, &work).await;

    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        OMNIA_MANIFEST,
        "the SQL store names no crate beyond the four fixed lines"
    );
    let (_, scaffolded) = brief
        .split_once("What the adapter scaffolded for this build before this turn:\n\n")
        .expect("the brief carries the scaffold section after the design");
    for carried in [
        "- `crates/orders/Cargo.toml`: scaffolded. One `<crate>.workspace = true` line at the \
         end of `[dependencies]` for each crate your code uses beyond the four it holds;",
        "pub mod identity {",
        "pub mod keyvalue {",
        "pub mod sql {",
        "impl FixedIdentity {",
        "// omnia_wasi_keyvalue",
        "impl ScriptedTables {",
        "From `references/handlers.md`, under \"A SQL query\":\n\n",
        "| a secret read from a vault",
        "| a store: a SQL database",
    ] {
        assert!(
            scaffolded.contains(carried),
            "the build's own words, a paragraph citing its id within a range, and an uncited \
             paragraph select `{carried}`: {scaffolded}"
        );
    }
    let doubles_pos = scaffolded
        .find("From `references/testing.md`, under \"The doubles\":")
        .expect("the testing doubles table is quoted");
    let sql_pos = scaffolded
        .find("From `references/handlers.md`, under \"A SQL query\":")
        .expect("the SQL query passage is quoted");
    assert!(
        doubles_pos < sql_pos,
        "the SQL query passage follows `The doubles` so tests keep their doubles under the budget"
    );
    for absent in [
        "pub mod messaging",
        "pub mod http",
        "impl Sink",
        "impl MatchedHttp",
        "| a message is consumed",
        "| a message is published",
        "| an upstream REST or GraphQL call",
        "Messaging — `Handlers::topic`",
        "under \"A cache-aside read\"",
    ] {
        assert!(
            !scaffolded.contains(absent),
            "a paragraph citing other works' ids alone and the inbound surface's words select \
             no `{absent}`, and the design's words select no idiom: {scaffolded}"
        );
    }
}

// Idiom passages follow the build's own words, stand after the scaffold section, and do not count
// as work text when cutting unreferenced design types.
#[tokio::test]
async fn idioms() {
    for (subject, statement, carried, absent, fenced) in [
        (
            "health.ready",
            "Answers whether the store answers a probe within its deadline.",
            "A probe",
            "A cache-aside read",
            "use axum::Json;",
        ),
        (
            "orders.read",
            "Answers the order from the cache, else from the store, caching it under a TTL.",
            "A cache-aside read",
            "A probe",
            "use std::time::Duration;",
        ),
        (
            "orders.amend",
            "Amends the order under optimistic concurrency, refusing a concurrent write.",
            "A compare-and-swap update",
            "A probe",
            "use axum::Json;",
        ),
        (
            "orders.on-position",
            "A position for a station the service does not track is skipped.",
            "A skipped message",
            "A probe",
            "use common::topic;",
        ),
    ] {
        let project = omnia_tree().await;
        let mut work = omnia_work();
        subject.clone_into(&mut work.requirements[0].subject);
        work.requirements[0].statement = statement.to_owned();

        let brief = scaffold_work(&project, &work).await;

        let section = format!("From `references/handlers.md`, under \"{carried}\":\n\n");
        assert!(
            brief.contains(&section),
            "`{subject}` carries the `{carried}` idiom whole: {brief}"
        );
        assert!(
            brief.contains(&format!("```rust\n{fenced}\n")),
            "the idiom's fence is quoted: {brief}"
        );
        assert!(
            !brief.contains(&format!("under \"{absent}\"")),
            "`{subject}` calls for no `{absent}` idiom: {brief}"
        );
        let (before, passages) = brief
            .split_once("What the references spell for these shapes, quoted; `read_doc` answers the rest of each document:\n\n")
            .expect("the passages are introduced once");
        assert!(
            before.ends_with(
                "A marker the brief quotes a \
                 key for is filled by one `edit_files` edit whose `find` is that key alone and \
                 whose `replace` is the text that takes the block's place, so its lines are \
                 never copied; a `find` copied from the brief matches where the formatter has \
                 broken its lines or moved its indentation.\n\n"
            ),
            "the passages follow the scaffold section and its guard sentences: {before}"
        );
        assert!(
            passages.starts_with("From `references/"),
            "the passages stand after the scaffold section, as the brief's own text: {passages}"
        );
    }
}

// Requirements sharing a route share one handler, routes sharing a path share one constant, and
// colliding scenario test names take the requirement's number as a suffix.
#[tokio::test]
async fn shared_route() {
    let project = omnia_tree().await;
    let mut work = work_for(&[
        "orders.get-id.return-order",
        "orders.get-id.refuse-unknown",
        "orders.delete-id",
    ]);
    for (index, (method, statement)) in [
        ("GET", "GET /orders/{id} answers the order by its id."),
        ("GET", "GET /orders/{id} answers `not_found` for an id no order holds."),
        ("DELETE", "DELETE /orders/{id} removes the order."),
    ]
    .into_iter()
    .enumerate()
    {
        work.route(index, method, "/orders/{id}");
        let requirement = &mut work.requirements[index];
        requirement.statement = statement.to_owned();
        requirement.scenarios = vec![scenario(&[], "the route is called", "it answers")];
    }

    scaffold_work(&project, &work).await;

    let module = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        "pub(crate) const ORDERS_ID: &str = \"/orders/{id}\";\n",
        "    Handlers::new().route(ORDERS_ID, get(get_id)).route(ORDERS_ID, delete(delete_id))\n",
        "// REQ-001 orders.get-id.return-order: GET /orders/{id} answers the order by its id.\n\
         // REQ-002 orders.get-id.refuse-unknown: GET /orders/{id} answers `not_found` for an id \
         no order holds.\npub(crate) async fn get_id(Path(id): Path<String>) -> \
         Result<Json<GetIdOutput>> {\n",
        "    todo!(\"REQ-001 orders.get-id.return-order, REQ-002 orders.get-id.refuse-unknown: \
         the handler\")\n",
        "// REQ-003 orders.delete-id: DELETE /orders/{id} removes the order.\npub(crate) async \
         fn delete_id(Path(id): Path<String>) -> Result<Json<DeleteIdOutput>> {\n",
        "    todo!(\"REQ-003 orders.delete-id: the handler\")\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    assert_eq!(module.matches("const ORDERS_ID").count(), 1, "one constant per path: {module}");
    let tests = text(&project, "crates/orders/tests/orders.rs");
    for carried in [
        "#[ignore = \"REQ-001 SCN-001: unfilled\"]\nasync fn the_route_is_called() {",
        "#[ignore = \"REQ-002 SCN-001: unfilled\"]\nasync fn \
         the_route_is_called_002() {",
        "#[ignore = \"REQ-003 SCN-001: unfilled\"]\nasync fn \
         the_route_is_called_003() {",
    ] {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }
}

#[tokio::test]
async fn start_stem() {
    let project = omnia_tree().await;
    let work = work_for(&["start.refuse-without-secret", "orders.read"]);

    let brief = scaffold_work(&project, &work).await;

    assert!(project.read("crates/start/Cargo.toml").is_none(), "no `start` crate is scaffolded");
    assert!(
        project.read("crates/orders/src/orders.rs").is_some(),
        "the other stem's module is scaffolded"
    );
    assert!(
        brief.contains(
            "The `start` stem (REQ-001): the seed and the host are `start`, so nothing was \
             scaffolded for it; cover what they satisfy and leave the rest out, as the \
             guardrails' table says."
        ),
        "the brief carries the `start` note: {brief}"
    );
    assert!(!brief.contains("Stem `start`"), "no `start` stem is briefed: {brief}");
}

#[tokio::test]
async fn plain_fn() {
    let project = omnia_tree().await;
    let brief = scaffold_work(&project, &work()).await;

    assert_eq!(text(&project, "crates/orders/src/orders.rs"), OMNIA_FUNCTION_MODULE);
    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        omnia_function_entry(),
        "the entry's array is empty"
    );
    assert_parses(&project, &["crates/orders/src/lib.rs", "crates/orders/src/orders.rs"]);
    assert!(project.read("crates/orders/tests/orders.rs").is_none(), "no test file is scaffolded");
    for carried in [
        "- `crates/orders/src/lib.rs`: scaffolded, `pub mod orders;` in its list.",
        "- No scenario states a test, so no test file was scaffolded.",
        "1. The function `get_id_return_order` in `crates/orders/src/orders.rs`, key `REQ-001 \
         orders.get-id.return-order: the behaviour`, since no contract fixes a route or a \
         message for the requirement: replace this block with the function whole, the \
         signature the behaviour needs over its body, or with the handler or consumer its \
         scenarios call for.\n\n```rust\npub fn get_id_return_order() -> Result<()> {\n    \
         todo!(\"REQ-001 orders.get-id.return-order: the behaviour\")\n}\n```\n",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    for absent in ["Routing — `Handlers::route`", "The doubles"] {
        assert!(
            !brief.contains(absent),
            "no `{absent}` passage for a build with no route and no test: {brief}"
        );
    }
}

// A requirement lowered with no statement (conflicting sources) emits a `[conflict]` note so its
// comment line never ends bare at the colon.
#[tokio::test]
async fn conflict() {
    let project = omnia_tree().await;
    let mut work = work();
    work.requirements[0].statement = String::new();

    let brief = scaffold_work(&project, &work).await;

    let reading = text(&project, "crates/orders/src/orders.rs");
    assert!(
        reading.contains(
            "// REQ-001 orders.get-id.return-order: [conflict] the sources disagree; the \
             specification's notes under this id say what each states\n/// The behaviour \
             `orders.get-id.return-order` states.\n"
        ),
        "the requirement line says the sources conflict: {reading}"
    );
    assert!(!reading.contains("return-order: \n"), "no line ends at the colon: {reading}");
    assert!(
        reading.contains("    todo!(\"REQ-001 orders.get-id.return-order: the behaviour\")\n"),
        "the marker stands as for any requirement: {reading}"
    );
    assert_parses(&project, &["crates/orders/src/orders.rs"]);
    assert!(
        brief.contains(
            "1. The function `get_id_return_order` in `crates/orders/src/orders.rs`, key `REQ-001 \
             orders.get-id.return-order: the behaviour`, since no contract fixes a route or a \
             message for the requirement:"
        ),
        "the brief lists the marker: {brief}"
    );
}
