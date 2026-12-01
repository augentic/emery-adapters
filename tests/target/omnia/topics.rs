use super::{
    OMNIA_ENTRY, OMNIA_FUNCTION_FILLED, OMNIA_FUNCTION_MARKER, OMNIA_MANIFEST,
    OMNIA_PLACED_CONSUMER, OMNIA_TABLE_LINE, OMNIA_TOPIC_DEPENDENCY, assert_parses, fill_function,
    line_of, omnia_seed, omnia_slice, omnia_tree,
};
use crate::{
    Edit, OMNIA, Scenario, Scratch, ScriptedModel, Trigger, correction, edit_files, slice,
    slice_for, text,
};

// A requirement carrying a topic is a consumer: the part's `handlers()`
// registers the handler under the table's constant through `.topic(..)`,
// the handler over the delivery's input with its marker, the constant added
// at the end of the topic table with its doc, the stem's manifest naming
// `common` among its dependencies, the entry's array holding the part, and
// the brief naming each; two requirements of one topic share the consumer,
// and a message name outside the topic charset scaffolds a function
// instead.
#[tokio::test]
async fn topic() {
    let project = omnia_tree().await;
    let table = omnia_seed("crates/common/src/topic.rs");
    let mut slice = slice_for(
        "orders-cancelling",
        &["orders.cancel", "orders.cancel.refuse-paid", "orders.count"],
    );
    for requirement in &mut slice.requirements[..2] {
        requirement.trigger = Some(Trigger::Message("orders.cancel-requested".to_owned()));
    }
    slice.requirements[2].trigger =
        Some(Trigger::Message("orders\";#[test]fn/**/injected(){}//".to_owned()));
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let module = text(&project, "crates/orders/src/cancelling.rs");
    for carried in [
        "//! The `cancelling` part of the `orders` stem.\n\nuse common::topic;\nuse \
         omnia_sdk::{Handlers, Result};\nuse serde::Deserialize;\n\npub(crate) fn handlers() -> \
         Handlers {\n    Handlers::new().topic(topic::ORDERS_CANCEL_REQUESTED, on_cancel)\n}\n",
        "/// A delivery of `orders.cancel-requested`.\n#[derive(Debug, Deserialize)]\npub struct \
         OnCancelInput {}\n\n// REQ-001 orders.cancel: The behaviour `orders.cancel` states.\n// \
         REQ-002 orders.cancel.refuse-paid: The behaviour `orders.cancel.refuse-paid` \
         states.\npub(crate) async fn on_cancel(input: OnCancelInput) -> Result<()> {\n    let _ = \
         &input;\n    todo!(\"REQ-001 orders.cancel, REQ-002 orders.cancel.refuse-paid: the \
         consumer\")\n}\n",
        "pub fn count() -> Result<()> {\n    todo!(\"REQ-003 orders.count: the behaviour\")\n}\n",
    ] {
        assert!(module.contains(carried), "the part carries `{carried}`: {module}");
    }
    assert!(!module.contains(".route("), "no route is served: {module}");
    assert_parses(
        &project,
        &[
            "crates/orders/src/lib.rs",
            "crates/orders/src/cancelling.rs",
            "crates/common/src/topic.rs",
        ],
    );
    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        OMNIA_ENTRY.replace("reading", "cancelling"),
        "the entry lists the part"
    );
    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        OMNIA_MANIFEST.replace(
            "axum.workspace = true\n",
            &format!("axum.workspace = true\n{OMNIA_TOPIC_DEPENDENCY}")
        ),
        "the manifest names the topic table's crate among the fixed lines"
    );
    assert_eq!(
        text(&project, "crates/common/src/topic.rs"),
        format!(
            "{table}\n/// The `orders.cancel-requested` topic.\npub const ORDERS_CANCEL_REQUESTED: \
             &str = \"orders.cancel-requested\";\n"
        ),
        "the table gains the topic's constant at its end"
    );
    let brief = &model.seen()[0].messages[0];
    for carried in [
        "- `crates/orders/Cargo.toml`: scaffolded, `common.workspace = true` among its \
         `[dependencies]` for the topic table's constants. One `<crate>.workspace = true` line \
         at the end of `[dependencies]` for each crate your code uses beyond the five it holds;",
        "- `crates/orders/src/lib.rs`: scaffolded, `pub mod cancelling;` and \
         `cancelling::handlers()` in its lists.",
        "- `crates/common/src/topic.rs`: the constant `ORDERS_CANCEL_REQUESTED` for the topic \
         `orders.cancel-requested` added at the end of the table: `pub const \
         ORDERS_CANCEL_REQUESTED: &str = \"orders.cancel-requested\";`.",
        "1. The consumer `on_cancel` of the topic `orders.cancel-requested` in \
         `crates/orders/src/cancelling.rs`, key `REQ-001 orders.cancel, REQ-002 \
         orders.cancel.refuse-paid: the consumer`, registered in the part's `handlers()` under \
         `topic::ORDERS_CANCEL_REQUESTED`: fill `OnCancelInput` with the delivery's fields, then \
         replace this block with the body. Where the payload is not JSON, register it through \
         `.topic_with(topic::ORDERS_CANCEL_REQUESTED, on_cancel, decode)` instead, over a `fn \
         decode(delivery: &Delivery) -> omnia_sdk::Result<OnCancelInput>` of the \
         part.\n\n```rust\n    let _ = &input;\n    todo!(\"REQ-001 orders.cancel, \
         REQ-002 orders.cancel.refuse-paid: the consumer\")\n```\n",
        "From `references/omnia-api.md`, under \"Messaging — `Handlers::topic`\":",
        "From `references/translation.md`, under \"The table\":\n\n| The specification or design \
         says | The guest construct | The slice writes | `covered` |\n| --- | --- | --- | --- |\n| \
         a message is consumed",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    assert!(
        !brief.contains("Routing — `Handlers::route`"),
        "no routing passage for a slice serving no route: {brief}"
    );
}

// A topic the table already declares, under whatever name an earlier slice
// gave it, is consumed under that constant and declared again nowhere; a
// held entry takes the part's `handlers()` entry at the end of its array,
// and a held manifest the `common` line at the end of its dependencies.
#[tokio::test]
async fn held_topic() {
    let project = omnia_tree().await;
    let first = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &first, &omnia_slice()).await.expect("the first slice's turn");
    first.assert_exhausted();
    let table = format!("{}{OMNIA_TABLE_LINE}", omnia_seed("crates/common/src/topic.rs"));
    project.write("crates/common/src/topic.rs", table.as_bytes());
    let mut slice = slice_for("orders-placing", &["orders.on-placed"]);
    slice.requirements[0].trigger = Some(Trigger::Message("order-placed".to_owned()));
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("the second slice's turn");
    model.assert_exhausted();

    assert_eq!(text(&project, "crates/common/src/topic.rs"), table, "the table stands");
    let module = text(&project, "crates/orders/src/placing.rs");
    assert!(
        module.contains("    Handlers::new().topic(topic::ORDER_PLACED, on_on_placed)\n"),
        "the consumer is registered under the held constant: {module}"
    );
    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        OMNIA_ENTRY
            .replace("pub mod reading;\n", "pub mod placing;\npub mod reading;\n")
            .replace("reading::handlers()", "reading::handlers(), placing::handlers()"),
        "the held entry takes the part's entry at the end of its array"
    );
    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        format!("{OMNIA_MANIFEST}{OMNIA_TOPIC_DEPENDENCY}"),
        "the held manifest takes the topic table's crate at the end of its dependencies"
    );
    let brief = &model.seen()[0].messages[0];
    assert!(
        brief.contains(
            "- `crates/common/src/topic.rs`: the constant `ORDER_PLACED` for the topic \
             `order-placed` already declared: `pub const ORDER_PLACED: &str = \"order-placed\";`."
        ),
        "the brief names the held constant: {brief}"
    );
}

// A consumer is scaffolded over a JSON payload, registered through
// `.topic(..)` with no decoder, and the brief says how a payload that is
// not JSON is taken instead: the part's own `decode` under `.topic_with(..)`
// named for the consumer, with the messaging passage carrying the
// registration's signature and the decoder's bound. Where the slice's own
// scenario says the delivery is XML, the brief says so, with the reader the
// seed pins, in place of the conditional.
#[tokio::test]
async fn xml_consumer() {
    let project = omnia_tree().await;
    let mut slice = slice_for("shipments-dispatching", &["shipments.dispatch"]);
    slice.requirements[0].trigger = Some(Trigger::Message("shipments.dispatched".to_owned()));
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let module = text(&project, "crates/shipments/src/dispatching.rs");
    assert!(
        module.contains("    Handlers::new().topic(topic::SHIPMENTS_DISPATCHED, on_dispatch)\n"),
        "the consumer is registered over JSON: {module}"
    );
    for absent in ["topic_with", "Delivery", "fn decode"] {
        assert!(!module.contains(absent), "`{absent}` is the turn's to write: {module}");
    }
    let brief = &model.seen()[0].messages[0];
    for carried in [
        "Where the payload is not JSON, register it through \
         `.topic_with(topic::SHIPMENTS_DISPATCHED, on_dispatch, decode)` instead, over a `fn \
         decode(delivery: &Delivery) -> omnia_sdk::Result<OnDispatchInput>` of \
         the part.",
        "    pub fn topic_with<F, I, M, D>(self, topic: impl Into<String>, handler: F, decode: D) \
         -> Self\n",
        "        D: Fn(&Delivery) -> omnia_sdk::Result<I> + Send + Sync + 'static,\n",
        "- A payload that is not JSON is decoded by `fn decode(delivery: &Delivery) -> \
         omnia_sdk::Result<Input>` under `.topic_with(topic::NAME, handler, decode)`.",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    assert!(
        !brief.contains("The design says the inbound stream's payload is"),
        "a slice naming no format is told nothing of one: {brief}"
    );

    // the scenario names the delivery's format
    let project = omnia_tree().await;
    slice.requirements[0].scenarios = vec![Scenario {
        name: "A dispatch is recorded".to_owned(),
        given: vec!["a shipment 42".to_owned()],
        when: "an XML dispatch notice for it is delivered".to_owned(),
        then: "the dispatch is recorded".to_owned(),
        and: Vec::new(),
    }];
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
    model.assert_exhausted();

    let module = text(&project, "crates/shipments/src/dispatching.rs");
    assert!(
        module.contains("    Handlers::new().topic(topic::SHIPMENTS_DISPATCHED, on_dispatch)\n"),
        "the decoder is the turn's to write: {module}"
    );
    let brief = &model.seen()[0].messages[0];
    for carried in [
        "The design says the payload is XML, so register it through \
         `.topic_with(topic::SHIPMENTS_DISPATCHED, on_dispatch, decode)` instead, over a `fn \
         decode(delivery: &Delivery) -> omnia_sdk::Result<OnDispatchInput>` of \
         the part — `quick_xml::de::from_reader(&delivery.payload[..])`, with \
         `quick-xml.workspace = true` in the stem's `[dependencies]`.",
        "The design says the inbound stream's payload is XML: a consumer this slice registers \
         goes through `.topic_with(topic::<NAME>, <handler>, decode)`",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    assert!(
        !brief.contains("Where the payload is not JSON"),
        "the format known, the conditional is gone: {brief}"
    );
}

// The wire format is read from the design's `## APIs and integrations` and
// `## Technical logic` paragraphs that speak to the slice's part and from
// its own words: a sentence naming a format beside an inbound word decides,
// a format named of an export or in another part's paragraph does not, and
// a design naming none leaves the slice JSON's with no word of a format. A
// paragraph citing an id the part's plan entry lists speaks to every slice
// of the part, the one registering the consumer among them.
#[tokio::test]
async fn wire_read() {
    let told = "The design says the inbound stream's payload is";
    let own = "REQ-001";
    let shipments = "## APIs and integrations\n\n**Inbound stream (consumer)** — topic \
                     `shipments`, XML notices (REQ-007 through REQ-009).\n";
    let cases: [(&str, &str, Option<&str>); 11] = [
        (
            "## APIs and integrations\n\n**Message broker (inbound consumer)** — Endpoints \
             default to `kafka.example.com:9092` from `KAFKA_HOSTS`. Wire payload is XML; \
             decoding uses `x2js` before `ta-json` deserialisation under the configured root \
             element. Deliveries drive order processing (REQ-001).\n",
            own,
            Some("XML"),
        ),
        (
            "## APIs and integrations\n\nThe orders arrive over a stream (REQ-001).\n\n## \
             Technical logic\n\nXML deserialization uses `xml2js` under the root element from \
             `Config.rootElement`, then `TypedJSON.deserialize` into `Message`.\n",
            own,
            Some("XML"),
        ),
        (
            "## APIs and integrations\n\n**Message broker (inbound consumer)** — topic \
             `order-placed` from `KAFKA_SOURCE_TOPIC`. A nightly CSV export is written to the \
             blob store. Deliveries drive order processing (REQ-001).\n",
            own,
            None,
        ),
        (
            "## APIs and integrations\n\n**Inbound stream (consumer)** — topic `order-placed`, \
             payload XML read through `x2js`; deliveries set off REQ-001.\n",
            own,
            Some("XML"),
        ),
        (
            "## APIs and integrations\n\nThe orders arrive over a stream (REQ-001).\n\n## \
             Technical logic\n\n**Deserialisation** — the incoming message parses as CSV, one \
             record per line.\n",
            own,
            Some("CSV"),
        ),
        (
            "## APIs and integrations\n\n**Inbound stream (consumer)** — topic `order-placed` \
             carries protobuf frames (REQ-001).\n\n**Outbound stream (producer)** — topic \
             `order-events`, JSON (REQ-001).\n",
            own,
            Some("protobuf"),
        ),
        (
            "## APIs and integrations\n\n**Inbound stream (consumer)** — topic `order-placed`, \
             JSON (REQ-001). **Export** — a nightly XML export is written to the blob store \
             (REQ-001).\n",
            own,
            None,
        ),
        (shipments, own, None),
        (shipments, "REQ-001, REQ-007, REQ-008, REQ-009", Some("XML")),
        (shipments, "REQ-001, REQ-010", None),
        ("## Overview\n\nThe program consumes XML train updates.\n", own, None),
    ];
    for (design, listed, wire) in cases {
        let project = omnia_tree().await;
        let mut slice = slice();
        slice.design = format!("# Design\n\n{design}");
        slice.plan = format!(
            "## Part: orders-reading\n\nID: PART-001\nRequirements: [{listed}]\nTypes: [Order]\n"
        );
        // the first of two slices, so a turn filling nothing is held to no
        // registration and the brief alone is read
        slice.count = 2;
        let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

        OMNIA.build_slice(&project, &model, &slice).await.expect("a turn filling nothing");
        model.assert_exhausted();

        let brief = &model.seen()[0].messages[0];
        match wire {
            Some(wire) => assert!(
                brief.contains(&format!("{told} {wire}: ")),
                "the brief names {wire} for the design {design:?}: {brief}"
            ),
            None => assert!(
                !brief.contains(told),
                "no wire is read from the design {design:?}: {brief}"
            ),
        }
    }
}

// The design says the slice's inbound stream carries XML, so a consumer the
// turn registers through `.topic(..)`, whose decoder is the SDK's JSON one,
// comes back on the report at its line with `topic_with` over the part's
// `decode` and the `quick-xml` line named, and the repair is accepted; the
// same registration under a design naming no format is no finding.
#[tokio::test]
async fn default_decoder() {
    let design = "# Design\n\n## APIs and integrations\n\n**Inbound stream (consumer)** — topic \
                  `order-placed` from `KAFKA_SOURCE_TOPIC`, payload XML read through `x2js`; \
                  deliveries set off REQ-001.\n";
    let function = "/// The behaviour `orders.get-id.return-order` states.\n///\n/// # \
                    Errors\n///\n/// As the requirement states.\npub fn get_id_return_order() -> \
                    Result<()> {\n    todo!(\"REQ-001 orders.get-id.return-order: the \
                    behaviour\")\n}\n";
    let imports = "use omnia_sdk::Result;\n";
    let json = "use common::topic;\nuse omnia_sdk::{Handlers, Result};\nuse \
                serde::Deserialize;\n\npub(crate) fn handlers() -> Handlers {\n    \
                Handlers::new().topic(topic::ORDER_PLACED, on_placed)\n}\n";
    let registration = "    Handlers::new().topic(topic::ORDER_PLACED, on_placed)\n}\n";
    let decoded = "    Handlers::new().topic_with(topic::ORDER_PLACED, on_placed, \
                   decode)\n}\n\nfn decode(delivery: &Delivery) -> \
                   omnia_sdk::Result<OnPlacedInput> {\n    \
                   quick_xml::de::from_reader(&delivery.payload[..])\n        \
                   .map_err(|error| omnia_sdk::bad_request!(\"malformed XML: {error}\"))\n}\n";
    let edits = |project: &Scratch| {
        project.write(
            "crates/common/src/topic.rs",
            format!("{}{OMNIA_TABLE_LINE}", omnia_seed("crates/common/src/topic.rs")),
        );
        edit_files([
            Edit::new("crates/orders/src/reading.rs", imports, json),
            Edit::new("crates/orders/src/reading.rs", function, OMNIA_PLACED_CONSUMER),
            Edit::new(
                "crates/orders/src/lib.rs",
                "Handlers::from([])",
                "Handlers::from([reading::handlers()])",
            ),
            Edit::new(
                "crates/orders/Cargo.toml",
                "serde_json.workspace = true\n",
                "serde_json.workspace = true\ncommon.workspace = true\n",
            ),
        ])
    };
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/src/lib.rs", "crates/orders/Cargo.toml"]}"#;

    // the JSON decoder under an XML stream is refused, and `topic_with` repairs it
    let project = omnia_tree().await;
    let mut xml = slice();
    xml.design = design.to_owned();
    let model = ScriptedModel::answering([report, report]).calling(0, [edits(&project)]).calling(
        1,
        [edit_files([
            Edit::new("crates/orders/src/reading.rs", registration, decoded),
            Edit::new(
                "crates/orders/src/reading.rs",
                "use omnia_sdk::{Handlers, Result};\n",
                "use omnia_sdk::{Handlers, Result, messaging::Delivery};\n",
            ),
            Edit::new(
                "crates/orders/Cargo.toml",
                "common.workspace = true\n",
                "common.workspace = true\nquick-xml.workspace = true\n",
            ),
        ])],
    );

    let accepted =
        OMNIA.build_slice(&project, &model, &xml).await.expect("the decoded consumer passes");
    model.assert_exhausted();

    assert_eq!(accepted.covered, ["REQ-001"]);
    let correction = correction(&model);
    let module = text(&project, "crates/orders/src/reading.rs");
    let expected = format!(
        "crates/orders/src/reading.rs:{}: `Handlers::new().topic(topic::ORDER_PLACED, on_placed)` \
         decodes the delivery as JSON, and the design says the inbound stream carries XML",
        line_of(&module, "    Handlers::new().topic_with(topic::ORDER_PLACED, on_placed, decode)")
    );
    for carried in [
        "`.topic(topic::<NAME>, <handler>)` registers the SDK's decoder, which reads each \
         delivery as JSON and refuses a payload of any other format as malformed; the design \
         says this slice's inbound stream carries XML, so register the consumer through \
         `.topic_with(topic::<NAME>, <handler>, decode)` over a `fn decode(delivery: &Delivery) \
         -> omnia_sdk::Result<<Input>>` of the part",
        "`quick_xml::de::from_reader(&delivery.payload[..])`, with `quick-xml.workspace = \
         true` in the stem's `[dependencies]`",
        expected.as_str(),
    ] {
        assert!(correction.contains(carried), "the correction carries `{carried}`: {correction}");
    }
    assert!(module.contains(decoded), "the registration is repaired: {module}");

    // a design naming no format leaves the JSON decoder unremarked
    let project = omnia_tree().await;
    let model = ScriptedModel::answering([report]).calling(0, [edits(&project)]);

    OMNIA.build_slice(&project, &model, &slice()).await.expect("the JSON consumer passes");
    model.assert_exhausted();
}

// The design lists an inbound stream whose deliveries set off the slice's
// requirement, and the slice is its part's last, so a turn that fills the
// requirement as a function and registers no topic in the stem's crate is
// refused at the entry's `Handlers::from(` line with the bullet quoted and
// the decoding registration spelled, registers the consumer through
// `topic_with`, and is accepted; the same turn at an earlier slice of the
// part, or under a design listing no stream, is accepted as it stands.
#[tokio::test]
async fn unconsumed_stream() {
    let design = "# Design\n\n## APIs and integrations\n\n**Inbound stream (consumer)** — topic \
                  `order-placed` from `KAFKA_SOURCE_TOPIC`, payload XML read through `x2js`; \
                  deliveries set off REQ-001.\n\n**Outbound stream (producer)** — topic \
                  `order-events`, JSON (REQ-001).\n";
    let filled = "/// The behaviour `orders.get-id.return-order` states.\n///\n/// # \
                  Errors\n///\n/// As the requirement states.\npub fn get_id_return_order() -> \
                  Result<()> {\n    Ok(())\n}\n";
    let imports = "use omnia_sdk::Result;\n";
    let registration = "    Handlers::new().topic_with(topic::ORDER_PLACED, on_placed, decode)\n";
    let decoded = format!(
        "use common::topic;\nuse omnia_sdk::messaging::Delivery;\nuse omnia_sdk::{{Handlers, \
         Result}};\nuse serde::Deserialize;\n\npub(crate) fn handlers() -> Handlers \
         {{\n{registration}}}\n\nfn decode(delivery: &Delivery) -> \
         omnia_sdk::Result<OnPlacedInput> {{\n    \
         quick_xml::de::from_reader(&delivery.payload[..])\n        .map_err(|error| \
         omnia_sdk::bad_request!(\"malformed XML: {{error}}\"))\n}}\n"
    );
    let table_doc = "//! the topic by construction.\n";
    let function_only = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let registered = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/src/lib.rs", "crates/orders/Cargo.toml", "crates/common/src/topic.rs"]}"#;

    // the function alone is refused at the part's last slice, and the
    // registration repairs it
    let project = omnia_tree().await;
    let mut last = slice();
    last.design = design.to_owned();
    let model = ScriptedModel::answering([function_only, registered])
        .calling(0, [edit_files([fill_function()])])
        .calling(
            1,
            [edit_files([
                Edit::new(
                    "crates/common/src/topic.rs",
                    table_doc,
                    format!("{table_doc}{OMNIA_TABLE_LINE}"),
                ),
                Edit::new("crates/orders/src/reading.rs", imports, &decoded),
                Edit::new("crates/orders/src/reading.rs", filled, OMNIA_PLACED_CONSUMER),
                Edit::new(
                    "crates/orders/src/lib.rs",
                    "Handlers::from([])",
                    "Handlers::from([reading::handlers()])",
                ),
                Edit::new(
                    "crates/orders/Cargo.toml",
                    "serde_json.workspace = true\n",
                    "serde_json.workspace = true\ncommon.workspace = true\nquick-xml.workspace = \
                     true\n",
                ),
            ])],
        );

    let accepted =
        OMNIA.build_slice(&project, &model, &last).await.expect("the registered consumer passes");
    model.assert_exhausted();

    assert_eq!(accepted.covered, ["REQ-001"]);
    let correction = correction(&model);
    let entry = text(&project, "crates/orders/src/lib.rs");
    let expected = format!(
        "crates/orders/src/lib.rs:{}: `Handlers::from([..])` lists no part consuming the inbound \
         stream the design lists (\"**Inbound stream (consumer)** — topic `order-placed` from \
         `KAFKA_SOURCE_TOPIC`, payload XML read through `x2js`\")",
        line_of(&entry, "Handlers::from(")
    );
    for carried in [
        "the host runs a stem through its `handlers()` alone, and this slice is the last of its \
         part, so the inbound stream the design's `## APIs and integrations` lists for the part \
         is consumed by a registration in one of these stems now or never",
        "never a route in its place, a `start` crate, or a requirement of the registration's own",
        "the topic's constant at the end of `crates/common/src/topic.rs`, \
         `.topic_with(topic::<NAME>, <handler>, decode)` in the part's `handlers()`",
        "reading the XML payload the design says the stream carries — \
         `quick_xml::de::from_reader(&delivery.payload[..])`, with `quick-xml.workspace = \
         true` in the stem's `[dependencies]` — and `<part>::handlers(),` in the entry's array:",
        expected.as_str(),
    ] {
        assert!(correction.contains(carried), "the correction carries `{carried}`: {correction}");
    }
    assert!(!correction.contains("Outbound stream"), "the producer's bullet is passed over");
    assert!(
        text(&project, "crates/orders/src/reading.rs").contains(registration),
        "the consumer is registered"
    );
    assert!(entry.contains("reading::handlers()"), "the entry lists the part");

    // an earlier slice of the part leaves the registration to a later one
    let project = omnia_tree().await;
    let mut first = slice();
    first.design = design.to_owned();
    first.count = 2;
    let model =
        ScriptedModel::answering([function_only]).calling(0, [edit_files([fill_function()])]);

    OMNIA.build_slice(&project, &model, &first).await.expect("the first slice passes");
    model.assert_exhausted();

    // a design listing no stream asks for no registration
    let project = omnia_tree().await;
    let model =
        ScriptedModel::answering([function_only]).calling(0, [edit_files([fill_function()])]);

    OMNIA.build_slice(&project, &model, &slice()).await.expect("the function alone passes");
    model.assert_exhausted();
}

// The design lists an inbound stream whose deliveries set off the slice's
// requirement, and the slice is its part's last, so the brief states the
// registration before the turn, the bullet's lead quoted and the recipe
// spelled over the wire the design names, and a first candidate that
// registers the consumer is accepted with no correction; an earlier slice
// of the part is told nothing of it.
#[tokio::test]
async fn inbound_brief() {
    let xml = "# Design\n\n## APIs and integrations\n\n**Inbound stream (consumer)** — topic \
               `order-placed` from `KAFKA_SOURCE_TOPIC`, payload XML read through `x2js`; \
               deliveries set off REQ-001.\n";
    let stated = "The design lists an inbound stream for this part (\"**Inbound stream \
                  (consumer)** — topic `order-placed` from `KAFKA_SOURCE_TOPIC`, payload XML read \
                  through `x2js`\"), and this slice is the part's last, so the stream is consumed \
                  by a registration in `crates/orders/` now or never";
    let recipe = "add it through `edit_files`: the topic's constant at the end of \
                  `crates/common/src/topic.rs`, `.topic_with(topic::<NAME>, <handler>, decode)` \
                  in the part's `handlers()`";
    let filled = "/// The behaviour `orders.get-id.return-order` states.\n///\n/// # \
                  Errors\n///\n/// As the requirement states.\npub fn get_id_return_order() -> \
                  Result<()> {\n    Ok(())\n}\n";
    let decoded = "use common::topic;\nuse omnia_sdk::messaging::Delivery;\nuse \
                   omnia_sdk::{Handlers, Result};\nuse serde::Deserialize;\n\npub(crate) fn \
                   handlers() -> Handlers {\n    Handlers::new().topic_with(topic::ORDER_PLACED, \
                   on_placed, decode)\n}\n\nfn decode(delivery: &Delivery) -> \
                   omnia_sdk::Result<OnPlacedInput> {\n    \
                   quick_xml::de::from_reader(&delivery.payload[..])\n        \
                   .map_err(|error| omnia_sdk::bad_request!(\"malformed XML: {error}\"))\n}\n";
    let table_doc = "//! the topic by construction.\n";
    let function_only = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let registered = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/src/lib.rs", "crates/orders/Cargo.toml", "crates/common/src/topic.rs"]}"#;

    // the last slice is told the registration, and a first candidate
    // registering the consumer passes with no correction
    let project = omnia_tree().await;
    let mut last = slice();
    last.design = xml.to_owned();
    let model = ScriptedModel::answering([registered]).calling(
        0,
        [edit_files([
            Edit::new(
                "crates/common/src/topic.rs",
                table_doc,
                format!("{table_doc}{OMNIA_TABLE_LINE}"),
            ),
            Edit::new("crates/orders/src/reading.rs", "use omnia_sdk::Result;\n", decoded),
            Edit::new("crates/orders/src/reading.rs", OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_FILLED),
            Edit::new("crates/orders/src/reading.rs", filled, OMNIA_PLACED_CONSUMER),
            Edit::new(
                "crates/orders/src/lib.rs",
                "Handlers::from([])",
                "Handlers::from([reading::handlers()])",
            ),
            Edit::new(
                "crates/orders/Cargo.toml",
                "serde_json.workspace = true\n",
                "serde_json.workspace = true\ncommon.workspace = true\nquick-xml.workspace = \
                 true\n",
            ),
        ])],
    );

    let accepted =
        OMNIA.build_slice(&project, &model, &last).await.expect("the registered consumer passes");
    model.assert_exhausted();

    assert_eq!(accepted.covered, ["REQ-001"]);
    let brief = &model.seen()[0].messages[0];
    for carried in [
        stated,
        "the host runs a stem through its `handlers()` alone, and a stem registering no topic is \
         never run",
        "never a route in its place, a `start` crate, or a requirement of the registration's own",
        recipe,
        "reading the XML payload the design says the stream carries — \
         `quick_xml::de::from_reader(&delivery.payload[..])`",
        "the constant spelling the topic the bullet names for the stream",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    assert!(!brief.contains("consumed already"), "the fresh crate consumes nothing yet: {brief}");

    // an earlier slice of the part is told nothing of the registration
    let project = omnia_tree().await;
    let mut first = slice();
    first.design = xml.to_owned();
    first.count = 2;
    let model =
        ScriptedModel::answering([function_only]).calling(0, [edit_files([fill_function()])]);

    OMNIA.build_slice(&project, &model, &first).await.expect("the first slice passes");
    model.assert_exhausted();

    let brief = &model.seen()[0].messages[0];
    assert!(
        !brief.contains("inbound stream for this part"),
        "an earlier slice is told nothing: {brief}"
    );
}

// A stem whose crate already registers a topic is told at the part's last
// slice that the stream is consumed there and asked for no second
// registration, and the function alone passes.
#[tokio::test]
async fn inbound_held() {
    let json = "# Design\n\n## APIs and integrations\n\n**Inbound stream (consumer)** — topic \
                `order-placed` from `KAFKA_SOURCE_TOPIC`; deliveries set off REQ-001.\n";
    let consumed = "The inbound stream the design lists for this part (\"**Inbound stream \
                    (consumer)** — topic `order-placed` from `KAFKA_SOURCE_TOPIC`\") is consumed \
                    already by a registration in `crates/orders/src/`: register no second one";
    let function_only = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let project = omnia_tree().await;
    project.write(
        "crates/common/src/topic.rs",
        format!("{}{OMNIA_TABLE_LINE}", omnia_seed("crates/common/src/topic.rs")),
    );
    project.write(
        "crates/orders/src/lib.rs",
        "//! # orders\n//!\n//! The `orders` stem.\n\npub mod inbound;\npub mod reading;\n\nuse \
         omnia_sdk::Handlers;\n\n/// The stem's handlers, merged onto the root router.\npub fn \
         handlers() -> Handlers {\n    Handlers::from([inbound::handlers()])\n}\n",
    );
    project.write(
        "crates/orders/src/inbound.rs",
        format!(
            "//! Consumes order placements.\n\nuse common::topic;\nuse omnia_sdk::{{Handlers, \
             Result}};\nuse serde::Deserialize;\n\npub(crate) fn handlers() -> Handlers {{\n    \
             Handlers::new().topic(topic::ORDER_PLACED, on_placed)\n}}\n\n{OMNIA_PLACED_CONSUMER}"
        ),
    );
    let mut held = slice();
    held.design = json.to_owned();
    let model =
        ScriptedModel::answering([function_only]).calling(0, [edit_files([fill_function()])]);

    OMNIA.build_slice(&project, &model, &held).await.expect("the consumed stream passes");
    model.assert_exhausted();

    let brief = &model.seen()[0].messages[0];
    assert!(brief.contains(consumed), "the brief names the consumer that stands: {brief}");
    assert!(!brief.contains("now or never"), "no second registration is asked for: {brief}");
}

// A requirement whose statement says the message produces no events is a
// skip, so a consumer that refuses it under its marker is refused with the
// refusal's line named and the repair spelled, answers `Ok(())` after its
// counter, and is accepted; a statement naming `invalid` is a refusal's and
// keeps its `Err`, and a skip under a stem laying no consumer, with no
// inbound stream listed, is held to nothing.
#[tokio::test]
async fn refused_skip() {
    let project = omnia_tree().await;
    let mut consuming = slice_for(
        "orders-positions",
        &["orders.skip-station", "orders.skip-after-validation-failure"],
    );
    consuming.requirements[0].statement =
        vec!["A position for a station the service does not track is skipped.".to_owned()];
    consuming.requirements[0].trigger = Some(Trigger::Message("positions".to_owned()));
    consuming.requirements[1].statement = vec![
        "A position whose payload is invalid is skipped once the failure is counted.".to_owned(),
    ];
    consuming.requirements[1].trigger = Some(Trigger::Message("validation-failures".to_owned()));
    let refusing = "        return Err(bad_request!(\"station `{}` is not tracked\", \
                    input.station));\n";
    let skipping = "        tracing::info!(station = %input.station, \"position skipped: no stop \
                    tracked\");\n        return Ok(());\n";
    let station_stub =
        "    let _ = &input;\n    todo!(\"REQ-001 orders.skip-station: the consumer\")\n";
    let station_filled = format!(
        "    if omnia_sdk::keyvalue::default()\n        .await?\n        \
         .read(&format!(\"stations.{{}}\", input.station))\n        .await?\n        .is_none()\n    \
         {{\n{refusing}    }}\n    Ok(())\n"
    );
    let failure_stub = "    let _ = &input;\n    \
                        todo!(\"REQ-002 orders.skip-after-validation-failure: the consumer\")\n";
    let failure_filled = "    if input.reason.is_empty() {\n        \
                          return Err(bad_request!(\"invalid payload\"));\n    }\n    \
                          omnia_sdk::keyvalue::default()\n        .await?\n        \
                          .write(\"orders.validation-failures\", b\"1\", None)\n        .await?;\n    \
                          Ok(())\n";
    let report =
        r#"{"covered": ["REQ-001", "REQ-002"], "written": ["crates/orders/src/positions.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([
                Edit::new(
                    "crates/orders/src/positions.rs",
                    "use omnia_sdk::{Handlers, Result};\n",
                    "use omnia_sdk::{Handlers, Result, bad_request};\n",
                ),
                Edit::new("crates/orders/src/positions.rs", station_stub, &station_filled),
                Edit::new("crates/orders/src/positions.rs", failure_stub, failure_filled),
            ])],
        )
        .calling(
            1,
            [edit_files([Edit::new("crates/orders/src/positions.rs", refusing, skipping)])],
        );

    let accepted = OMNIA
        .build_slice(&project, &model, &consuming)
        .await
        .expect("the skipping consumer passes");
    model.assert_exhausted();

    assert_eq!(accepted.covered, ["REQ-001", "REQ-002"]);
    let correction = correction(&model);
    let module = text(&project, "crates/orders/src/positions.rs");
    let expected = format!(
        "crates/orders/src/positions.rs:{}: REQ-001 orders.skip-station answers a refusal \
         (`Err(..)`) where its statement says the message produces no events",
        line_of(&module, "tracing::info!(station")
    );
    for carried in [
        "a requirement whose statement says the message produces no events is a skip, not a \
         refusal: the consumer answers `Ok(())` after its `tracing` counter event and publishes \
         nothing, since an `Err` is recorded by the host as a rejected delivery; `Err` is the \
         malformed or invalid delivery's alone, as the handlers reference shows under \"A \
         skipped message\"",
        expected.as_str(),
    ] {
        assert!(correction.contains(carried), "the correction carries `{carried}`: {correction}");
    }
    assert_eq!(
        correction.matches("crates/orders/src/positions.rs:").count(),
        1,
        "the statement naming `invalid` is a refusal's: {correction}"
    );
    assert!(
        module.contains(skipping)
            && module.contains("return Err(bad_request!(\"invalid payload\"))"),
        "the skip is repaired and the refusal stands: {module}"
    );

    // a skip under a stem laying no consumer, with no stream listed, is unchecked
    let project = omnia_tree().await;
    let mut functional = slice();
    functional.requirements[0].statement =
        vec!["An order older than the window is skipped and produces no events.".to_owned()];
    let refused = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let model = ScriptedModel::answering([refused]).calling(
        0,
        [edit_files([Edit::new(
            "crates/orders/src/reading.rs",
            OMNIA_FUNCTION_MARKER,
            "    Err(omnia_sdk::bad_request!(\"stale\"))\n",
        )])],
    );

    OMNIA.build_slice(&project, &model, &functional).await.expect("a function's refusal passes");
    model.assert_exhausted();
}
