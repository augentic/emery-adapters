use super::{
    OMNIA_FUNCTION_MODULE, OMNIA_HANDLER_MARKER, OMNIA_MANIFEST, OMNIA_TEST_FILLED,
    OMNIA_TEST_MARKER, assert_parses, line_of, omnia_function_entry, omnia_slice, omnia_tree,
};
use crate::{
    Edit, File, OMNIA, Scenario, ScriptedModel, correction, edit_files, routed, slice, slice_for,
    text, write_files,
};

// A handler whose scenarios state a status other than `200` answers the
// `(StatusCode, Json<Output>)` pair, so the status is the handler's own
// expression, and the brief's hint says which to answer; a design naming a
// database and a cache selects the store host interfaces, their doubles
// whole, and the testing table's rows for them.
#[tokio::test]
async fn status() {
    let project = omnia_tree().await;
    let mut slice = omnia_slice();
    slice.requirements[0].scenarios.push(Scenario {
        name: "An unknown order is refused".to_owned(),
        given: vec!["no order 7".to_owned()],
        when: "GET /orders/7 is called".to_owned(),
        then: "the status is 404".to_owned(),
        and: vec!["the body names `not_found`".to_owned()],
    });
    slice.design = "# Design\n\n## Type: Order\n\nAn id and its items.\n\n## APIs and \
                    integrations\n\nStore (PostgreSQL): orders are read from the database. \
                    Cache (Redis): an order is cached under a TTL.\n"
        .to_owned();
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let reading = text(&project, "crates/orders/src/reading.rs");
    for carried in [
        "use axum::http::StatusCode;\n",
        "Handlers::new().route(ORDERS_ID, get(read))\n",
        "pub(crate) async fn read(Path(id): Path<String>) -> Result<(StatusCode, Json<ReadOutput>)> {\n",
    ] {
        assert!(reading.contains(carried), "the part carries `{carried}`: {reading}");
    }
    assert!(!reading.contains("Result<Json<ReadOutput>>"), "the pair takes the place of the JSON");
    assert_parses(&project, &["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]);

    let brief = &model.seen()[0].messages[0];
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
         'static, rows: Vec<sql::Row>) -> Self\n",
        "pub struct Executed { pub binding: String, pub sql: String, pub params: Vec<sql::Value> }\n",
        "| `keyvalue` |",
        "| `sql` |",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }

    {
        let project = omnia_tree().await;
        let mut slice = slice_for("orders-writing", &["orders.create", "orders.read"]);
        slice.requirements[0].trigger = Some(routed("POST", "/orders"));
        slice.requirements[0].scenarios = vec![Scenario {
            name: "An order is created".to_owned(),
            given: vec!["no order".to_owned()],
            when: "POST /orders is called with the order in the body".to_owned(),
            then: "the order is created".to_owned(),
            and: vec!["the status is 201".to_owned()],
        }];
        slice.requirements[1].trigger = Some(routed("GET", "/orders/{id}"));
        slice.requirements[1].scenarios = vec![Scenario {
            name: "An order is read".to_owned(),
            given: vec!["an order 42 of 640 lines".to_owned()],
            when: "GET /orders/42 is called".to_owned(),
            then: "the status is 200".to_owned(),
            and: vec!["the body holds 640 lines".to_owned()],
        }];
        let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

        OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
        model.assert_exhausted();

        let module = text(&project, "crates/orders/src/writing.rs");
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
        assert_parses(
            &project,
            &["crates/orders/src/writing.rs", "crates/orders/tests/writing.rs"],
        );

        let brief = &model.seen()[0].messages[0];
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
}

// A slice whose text spells `SCREAMING_SNAKE` keys lays the part's settings
// struct: one private `String` field per key under the prefix every key
// shares, the key spelled on a field the derive would not read it off, the
// derive imported, the tests' `backends()` seeding each key with a
// placeholder, the brief saying how to load and narrow them, and the
// settings passage quoted; a status name and the part's path constant are
// no key. A turn covering the requirement with the seeds unfilled is
// refused with each seed's line named, fills them, and is accepted.
#[tokio::test]
async fn settings_laid() {
    let project = omnia_tree().await;
    let mut slice = omnia_slice();
    slice.requirements[0].statement = vec![
        "Answers the order by its id, priced through the rates service at `ORDERS_RATE_URL` \
         under the order type `ORDERS_TYPE`."
            .to_owned(),
    ];
    slice.requirements[0].scenarios[0].and =
        vec!["the status is `OK` and the rate came from `ORDERS_RATE_URL`".to_owned()];
    let seeds = "    Backends::defaults().await.config([(\"ORDERS_RATE_URL\", \"<value>\"), \
                 (\"ORDERS_TYPE\", \"<value>\")])\n";
    let seeded = "    Backends::defaults().await.config([(\"ORDERS_RATE_URL\", \"http://rates\"), \
                  (\"ORDERS_TYPE\", \"retail\")])\n";
    let loaded = "    let settings = ReadingSettings::load().await?;\n    let _ = (&id, \
                  &settings);\n    Ok(Json(ReadOutput {}))\n";
    let scaffolded_use = "use omnia_sdk::{Handlers, Result, Settings};\n";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([
                Edit::new("crates/orders/src/reading.rs", OMNIA_HANDLER_MARKER, loaded),
                Edit::new("crates/orders/tests/reading.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
            ])],
        )
        .calling(1, [edit_files([Edit::new("crates/orders/tests/reading.rs", seeds, seeded)])]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("the seeded tree is accepted");
    model.assert_exhausted();

    let module = text(&project, "crates/orders/src/reading.rs");
    for carried in [
        scaffolded_use,
        "// The settings the part reads: `ORDERS_RATE_URL`, `ORDERS_TYPE`.\n#[derive(Debug, \
         Settings)]\n#[setting(prefix = \"ORDERS_\")]\npub(crate) struct ReadingSettings {\n    \
         rate_url: String,\n    #[setting(key = \"ORDERS_TYPE\")]\n    type_: String,\n}\n",
        loaded,
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    for absent in ["ok: String", "id: String,\n    #[setting"] {
        assert!(!module.contains(absent), "`{absent}` is no setting: {module}");
    }
    let tests = text(&project, "crates/orders/tests/reading.rs");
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
    assert_parses(&project, &["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]);

    let correction = correction(&model);
    let seeds_at = line_of(&tests, "Backends::defaults().await.config(");
    for line in [
        "each `\"<value>\"` the file's `backends()` seeds a setting with replaced with the \
         value the scenarios run under"
            .to_owned(),
        format!(
            "crates/orders/tests/reading.rs:{seeds_at}: REQ-001 is covered and `backends()` \
             seeds the placeholder `\"<value>\"`"
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    assert!(!correction.contains("unfilled"), "the filled test is no finding: {correction}");

    let brief = &model.seen()[0].messages[0];
    for carried in [
        "The settings `ReadingSettings` in `crates/orders/src/reading.rs` read `ORDERS_RATE_URL` \
         and `ORDERS_TYPE`, as the slice spells them: load them with \
         `ReadingSettings::load().await?` where a body needs one, narrow each field from \
         `String` to the type its value parses as, drop a field the slice spells for something \
         other than a setting, and give each key its value in place of `\"<value>\"` in the \
         tests' `backends()`.\n",
        "From `references/omnia-api.md`, under \"Settings — `omnia_sdk::Settings`\":",
        "| `config` | `.config([(\"RATES_URL\", \"https://rates.example/v1\")])` |",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// A `GET` handler of a slice whose words call for the probe idiom is laid
// as any handler, answering `Json<Output>` since its scenarios state no
// status, and the brief quotes the probe's section, whose handler shows the
// pair a probe answers; the stem's manifest holds the four fixed lines and
// no crate for the rows the quoted tests arrange, since `Row` is the SDK's.
#[tokio::test]
async fn probe() {
    let project = omnia_tree().await;
    let mut slice = omnia_slice();
    slice.requirements[0].subject = "health.ready".to_owned();
    slice.requirements[0].statement =
        vec!["Answers whether the store answers a probe within its deadline.".to_owned()];
    slice.requirements[0].trigger = Some(routed("GET", "/health/ready"));
    slice.requirements[0].scenarios[0].when = "GET /health/ready is called".to_owned();
    slice.requirements[0].scenarios[0].then = "the store's readiness is answered".to_owned();
    slice.name = "health".to_owned();
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]).calling(
        0,
        [write_files([File::new("crates/health/src/health.rs", "//! Written over.\n")])],
    );

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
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
            "`REQ-001`, `fn ready`, `struct ReadyOutput`, `const HEALTH_READY`, `struct Order`, \
             `fn handlers`"
        ),
        "the guard keeps the id and every item the scaffold named: {refusal}"
    );

    {
        let project = omnia_tree().await;
        let held = OMNIA_MANIFEST.replace("orders", "health");
        project.write("crates/health/Cargo.toml", &held);
        let mut slice = omnia_slice();
        slice.requirements[0].subject = "health.ready".to_owned();
        slice.requirements[0].statement =
            vec!["Answers whether the store answers a probe within its deadline.".to_owned()];
        slice.requirements[0].trigger = Some(routed("GET", "/health/ready"));
        slice.name = "health".to_owned();
        let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#])
            .calling(0, [write_files([File::new("crates/health/Cargo.toml", &held)])]);

        OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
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
}

// The roles follow the slice, not the design whole: its own text selects a
// role, a design paragraph citing one of its ids, inside a `through` range,
// or citing none does too, while a paragraph citing other slices' ids alone
// selects nothing, and the inbound surface's `HTTP`, `REST`, and `API` and
// the store's `DATABASE_URL` and `order fetch` select no upstream; a SQL
// store among the roles quotes the SQL query shape after the doubles and
// names no crate in the manifest, since `Row` is the SDK's.
#[tokio::test]
async fn scoped_roles() {
    let project = omnia_tree().await;
    let mut slice = omnia_slice();
    slice.requirements[0].id = "REQ-002".to_owned();
    slice.requirements[0].statement =
        vec!["Answers the order by its id to a caller presenting a bearer token.".to_owned()];
    slice.design = "# Design\n\n## APIs and integrations\n\nInbound HTTP surfaces, a REST API \
                    over JSON: `GET /api/orders/{id}` answers the order (REQ-002).\n\nCache \
                    (Redis via `ioredis:Redis`): order-by-id reads are cache-aside under \
                    `orders-api:order:{id}` with a TTL of 60 seconds (REQ-001 through \
                    REQ-003).\n\nBroker (Kafka via `kafkajs`): `order.placed` is published on \
                    placement and consumed by the fulfilment worker (REQ-007 through \
                    REQ-009).\n\nStore (PostgreSQL via `pg:Pool`): connection string from \
                    `DATABASE_URL`; order fetch `SELECT * FROM orders WHERE id = $1`.\n"
        .to_owned();
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        OMNIA_MANIFEST,
        "the SQL store names no crate beyond the four fixed lines"
    );
    let brief = &model.seen()[0].messages[0];
    let (_, scaffolded) = brief
        .split_once("What the adapter scaffolded for this slice before this turn:\n\n")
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
            "the slice's own words, a paragraph citing its id within a range, and an uncited \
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
            "a paragraph citing other slices' ids alone and the inbound surface's words select \
             no `{absent}`, and the design's words select no idiom: {scaffolded}"
        );
    }
}

// The handlers reference's idioms follow the slice's own words: a
// requirement that probes a store carries the probe's section and not the
// cache's, and one that reads through a cache the cache's and not the
// probe's. The passages stand after the scaffold section and its guard
// sentence, and are no text of the slice: a design type a passage alone
// names is left out of the design's cut.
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
        let mut slice = omnia_slice();
        subject.clone_into(&mut slice.requirements[0].subject);
        slice.requirements[0].statement = vec![statement.to_owned()];
        slice.design.push_str(
            "\nType: cache.memory\n```\ninterface Memory {\n  entries: number;\n}\n```\n",
        );
        let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

        OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
        model.assert_exhausted();

        let brief = &model.seen()[0].messages[0];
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
        assert!(
            before.contains(
                "Design types left out, owned by other slices and named by none of this slice's \
                 text: `cache.memory`."
            ),
            "the passages name `Memory` and keep no design type in the cut: {before}"
        );
    }
}

// Two requirements stating one route share one handler, its marker naming
// both, and two under different routes of one path share the path's
// constant; a scenario's test and a handler's name that would collide take
// the requirement's number as a suffix.
#[tokio::test]
async fn shared_route() {
    let project = omnia_tree().await;
    let mut slice = slice_for(
        "orders-reading",
        &["orders.get-id.return-order", "orders.get-id.refuse-unknown", "orders.delete-id"],
    );
    for (requirement, (method, statement)) in slice.requirements.iter_mut().zip([
        ("GET", "GET /orders/{id} answers the order by its id."),
        ("GET", "GET /orders/{id} answers `not_found` for an id no order holds."),
        ("DELETE", "DELETE /orders/{id} removes the order."),
    ]) {
        requirement.statement = vec![statement.to_owned()];
        requirement.trigger = Some(routed(method, "/orders/{id}"));
        requirement.scenarios = vec![Scenario {
            name: "The order is answered".to_owned(),
            given: Vec::new(),
            when: "the route is called".to_owned(),
            then: "it answers".to_owned(),
            and: Vec::new(),
        }];
    }
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let module = text(&project, "crates/orders/src/reading.rs");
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
    let tests = text(&project, "crates/orders/tests/reading.rs");
    for carried in [
        "#[ignore = \"REQ-001 The order is answered: unfilled\"]\nasync fn the_order_is_answered() {",
        "#[ignore = \"REQ-002 The order is answered: unfilled\"]\nasync fn \
         the_order_is_answered_002() {",
        "#[ignore = \"REQ-003 The order is answered: unfilled\"]\nasync fn \
         the_order_is_answered_003() {",
    ] {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }
}

// A requirement under the `start` stem scaffolds nothing, since the seed and
// the host are `start`: the brief names its id under the `start` note, and
// the slice's other stem is scaffolded as any is.
#[tokio::test]
async fn start_stem() {
    let project = omnia_tree().await;
    let slice = slice_for("start", &["start.refuse-without-secret", "orders.read"]);
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    assert!(project.read("crates/start/Cargo.toml").is_none(), "no `start` crate is scaffolded");
    assert!(
        project.read("crates/orders/src/start.rs").is_some(),
        "the other stem's part is named for the slice"
    );
    let brief = &model.seen()[0].messages[0];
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

// A requirement carrying no route and no topic is scaffolded as a `pub fn`
// with a marker, the part declaring no `handlers()`, the entry's array
// empty, and no test file where no scenario states one.
#[tokio::test]
async fn plain_fn() {
    let project = omnia_tree().await;
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice()).await.expect("a turn filling nothing");
    model.assert_exhausted();

    assert_eq!(text(&project, "crates/orders/src/reading.rs"), OMNIA_FUNCTION_MODULE);
    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        omnia_function_entry(),
        "the entry's array is empty"
    );
    assert_parses(&project, &["crates/orders/src/lib.rs", "crates/orders/src/reading.rs"]);
    assert!(project.read("crates/orders/tests/reading.rs").is_none(), "no test file is scaffolded");
    let brief = &model.seen()[0].messages[0];
    for carried in [
        "- `crates/orders/src/lib.rs`: scaffolded, `pub mod reading;` in its list.",
        "- No scenario states a test, so no test file was scaffolded.",
        "1. The function `get_id_return_order` in `crates/orders/src/reading.rs`, key `REQ-001 \
         orders.get-id.return-order: the behaviour`, since the requirement states no route and \
         no message: replace this block with the function whole, the signature the behaviour \
         needs over its body.\n\n```rust\npub fn get_id_return_order() -> Result<()> {\n    \
         todo!(\"REQ-001 orders.get-id.return-order: the behaviour\")\n}\n```\n",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    for absent in ["Routing — `Handlers::route`", "The doubles"] {
        assert!(
            !brief.contains(absent),
            "no `{absent}` passage for a slice with no route and no test: {brief}"
        );
    }
}

// A requirement the engine lowers with no statement, one its sources
// conflict over, reads `[conflict]` on its requirement line, pointing at the
// specification's notes, so no line ends at the colon; its marker and the
// brief name it as any other.
#[tokio::test]
async fn conflict() {
    let project = omnia_tree().await;
    let mut slice = slice();
    slice.requirements[0].statement = Vec::new();
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let reading = text(&project, "crates/orders/src/reading.rs");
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
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
    let brief = &model.seen()[0].messages[0];
    assert!(
        brief.contains(
            "1. The function `get_id_return_order` in `crates/orders/src/reading.rs`, key `REQ-001 \
             orders.get-id.return-order: the behaviour`, since the requirement states no route \
             and no message:"
        ),
        "the brief lists the marker: {brief}"
    );
}
