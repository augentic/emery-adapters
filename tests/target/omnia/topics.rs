use super::{
    OMNIA_ENTRY, OMNIA_FUNCTION_MARKER, OMNIA_MANIFEST, OMNIA_TABLE_LINE, assert_parses,
    fill_function, line_of, omnia_seed, omnia_slice, omnia_tree, scaffold_slice, scenario,
};
use crate::{
    Edit, OMNIA, Scratch, ScriptedModel, Slice, Trigger, correction, edit_files, slice, slice_for,
    text,
};

const TOPIC_DEPENDENCY: &str = "common.workspace = true\n";
const FUNCTION_REPORT: &str =
    r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
const REGISTERED_REPORT: &str = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/src/lib.rs", "crates/orders/Cargo.toml", "crates/common/src/topic.rs"]}"#;
const XML_STREAM_DESIGN: &str = r"# Design

## APIs and integrations

**Inbound stream (consumer)** — topic `order-placed` from `KAFKA_SOURCE_TOPIC`, payload XML read through `x2js`; deliveries set off REQ-001.
";
const STUB_FUNCTION: &str = r#"/// The behaviour `orders.get-id.return-order` states.
///
/// # Errors
///
/// As the requirement states.
pub fn get_id_return_order() -> Result<()> {
    todo!("REQ-001 orders.get-id.return-order: the behaviour")
}
"#;
const FILLED_FUNCTION: &str = r"/// The behaviour `orders.get-id.return-order` states.
///
/// # Errors
///
/// As the requirement states.
pub fn get_id_return_order() -> Result<()> {
    Ok(())
}
";
const PLACED_CONSUMER: &str = r#"/// A delivery of `order-placed`.
#[derive(Debug, Deserialize)]
pub struct OnPlacedInput {
    /// The order's id.
    pub id: String,
}

pub(crate) async fn on_placed(input: OnPlacedInput) -> Result<()> {
    omnia_sdk::keyvalue::default()
        .await?
        .write(&format!("orders.{}", input.id), b"placed", None)
        .await?;
    Ok(())
}
"#;
const XML_DECODED_HANDLERS: &str = r#"use common::topic;
use omnia_sdk::messaging::Delivery;
use omnia_sdk::{Handlers, Result};
use serde::Deserialize;

pub(crate) fn handlers() -> Handlers {
    Handlers::new().topic_with(topic::ORDER_PLACED, on_placed, decode)
}

fn decode(delivery: &Delivery) -> omnia_sdk::Result<OnPlacedInput> {
    quick_xml::de::from_reader(&delivery.payload[..])
        .map_err(|error| omnia_sdk::bad_request!("malformed XML: {error}"))
}
"#;

async fn build_function_only(project: &Scratch, slice: &Slice) -> String {
    let model =
        ScriptedModel::answering([FUNCTION_REPORT]).calling(0, [edit_files([fill_function()])]);
    OMNIA.build_slice(project, &model, slice).await.expect("the function alone passes");
    model.assert_exhausted();
    model.seen().swap_remove(0).messages.swap_remove(0)
}

fn register_xml_consumer(replacing: &str) -> (String, String) {
    let table_doc = "//! the topic by construction.\n";
    edit_files([
        Edit::new(
            "crates/common/src/topic.rs",
            table_doc,
            format!("{table_doc}{OMNIA_TABLE_LINE}"),
        ),
        Edit::new("crates/orders/src/reading.rs", "use omnia_sdk::Result;\n", XML_DECODED_HANDLERS),
        Edit::new("crates/orders/src/reading.rs", replacing, PLACED_CONSUMER),
        Edit::new(
            "crates/orders/src/lib.rs",
            "Handlers::from([])",
            "Handlers::from([reading::handlers()])",
        ),
        Edit::new(
            "crates/orders/Cargo.toml",
            "serde_json.workspace = true\n",
            "serde_json.workspace = true\ncommon.workspace = true\nquick-xml.workspace = true\n",
        ),
    ])
}

// Requirements sharing a valid topic trigger share one `.topic(..)` consumer
// and add its constant to `topic.rs`, while a message name outside the topic
// charset scaffolds a plain function.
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
    let brief = scaffold_slice(&project, &slice).await;

    let module = text(&project, "crates/orders/src/cancelling.rs");
    for carried in [
        r"//! The `cancelling` part of the `orders` stem.

use common::topic;
use omnia_sdk::{Handlers, Result};
use serde::Deserialize;

pub(crate) fn handlers() -> Handlers {
    Handlers::new().topic(topic::ORDERS_CANCEL_REQUESTED, on_cancel)
}
",
        r#"/// A delivery of `orders.cancel-requested`.
#[derive(Debug, Deserialize)]
pub struct OnCancelInput {}

// REQ-001 orders.cancel: The behaviour `orders.cancel` states.
// REQ-002 orders.cancel.refuse-paid: The behaviour `orders.cancel.refuse-paid` states.
pub(crate) async fn on_cancel(input: OnCancelInput) -> Result<()> {
    let _ = &input;
    todo!("REQ-001 orders.cancel, REQ-002 orders.cancel.refuse-paid: the consumer")
}
"#,
        r#"pub fn count() -> Result<()> {
    todo!("REQ-003 orders.count: the behaviour")
}
"#,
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
            &format!("axum.workspace = true\n{TOPIC_DEPENDENCY}")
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

// Reuses a topic constant already declared in `topic.rs` and appends `common`
// and the new part to the held stem's manifest and entry.
#[tokio::test]
async fn held_topic() {
    let project = omnia_tree().await;
    scaffold_slice(&project, &omnia_slice()).await;
    let table = format!("{}{OMNIA_TABLE_LINE}", omnia_seed("crates/common/src/topic.rs"));
    project.write("crates/common/src/topic.rs", &table);
    let mut slice = slice_for("orders-placing", &["orders.on-placed"]);
    slice.requirements[0].trigger = Some(Trigger::Message("order-placed".to_owned()));
    let brief = scaffold_slice(&project, &slice).await;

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
        format!("{OMNIA_MANIFEST}{TOPIC_DEPENDENCY}"),
        "the held manifest takes the topic table's crate at the end of its dependencies"
    );
    assert!(
        brief.contains(
            "- `crates/common/src/topic.rs`: the constant `ORDER_PLACED` for the topic \
             `order-placed` already declared: `pub const ORDER_PLACED: &str = \"order-placed\";`."
        ),
        "the brief names the held constant: {brief}"
    );
}

// Consumers scaffold over `.topic(..)`; the brief switches from the conditional
// `topic_with` note to the `quick_xml` recipe when a scenario names XML.
#[tokio::test]
async fn xml_consumer() {
    let project = omnia_tree().await;
    let mut slice = slice_for("shipments-dispatching", &["shipments.dispatch"]);
    slice.requirements[0].trigger = Some(Trigger::Message("shipments.dispatched".to_owned()));
    let brief = scaffold_slice(&project, &slice).await;

    let module = text(&project, "crates/shipments/src/dispatching.rs");
    assert!(
        module.contains("    Handlers::new().topic(topic::SHIPMENTS_DISPATCHED, on_dispatch)\n"),
        "the consumer is registered over JSON: {module}"
    );
    for absent in ["topic_with", "Delivery", "fn decode"] {
        assert!(!module.contains(absent), "`{absent}` is the turn's to write: {module}");
    }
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

    // scenario names XML delivery format
    let project = omnia_tree().await;
    slice.requirements[0].scenarios = vec![scenario(
        "A dispatch is recorded",
        &["a shipment 42"],
        "an XML dispatch notice for it is delivered",
        "the dispatch is recorded",
    )];
    let brief = scaffold_slice(&project, &slice).await;

    let module = text(&project, "crates/shipments/src/dispatching.rs");
    assert!(
        module.contains("    Handlers::new().topic(topic::SHIPMENTS_DISPATCHED, on_dispatch)\n"),
        "the decoder is the turn's to write: {module}"
    );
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

// Inbound wire format is read from design paragraphs scoped to the part's ids
// (ignoring outbound/export sentences and other parts), verified on the first
// of two slices so the last-slice stream check stays inactive.
#[tokio::test]
async fn wire_read() {
    let told = "The design says the inbound stream's payload is";
    let own = "REQ-001";
    let shipments = r"## APIs and integrations

**Inbound stream (consumer)** — topic `shipments`, XML notices (REQ-007 through REQ-009).
";
    let cases: [(&str, &str, Option<&str>); 11] = [
        (
            r"## APIs and integrations

**Message broker (inbound consumer)** — Endpoints default to `kafka.example.com:9092` from `KAFKA_HOSTS`. Wire payload is XML; decoding uses `x2js` before `ta-json` deserialisation under the configured root element. Deliveries drive order processing (REQ-001).
",
            own,
            Some("XML"),
        ),
        (
            r"## APIs and integrations

The orders arrive over a stream (REQ-001).

## Technical logic

XML deserialization uses `xml2js` under the root element from `Config.rootElement`, then `TypedJSON.deserialize` into `Message`.
",
            own,
            Some("XML"),
        ),
        (
            r"## APIs and integrations

**Message broker (inbound consumer)** — topic `order-placed` from `KAFKA_SOURCE_TOPIC`. A nightly CSV export is written to the blob store. Deliveries drive order processing (REQ-001).
",
            own,
            None,
        ),
        (
            r"## APIs and integrations

**Inbound stream (consumer)** — topic `order-placed`, payload XML read through `x2js`; deliveries set off REQ-001.
",
            own,
            Some("XML"),
        ),
        (
            r"## APIs and integrations

The orders arrive over a stream (REQ-001).

## Technical logic

**Deserialisation** — the incoming message parses as CSV, one record per line.
",
            own,
            Some("CSV"),
        ),
        (
            r"## APIs and integrations

**Inbound stream (consumer)** — topic `order-placed` carries protobuf frames (REQ-001).

**Outbound stream (producer)** — topic `order-events`, JSON (REQ-001).
",
            own,
            Some("protobuf"),
        ),
        (
            r"## APIs and integrations

**Inbound stream (consumer)** — topic `order-placed`, JSON (REQ-001). **Export** — a nightly XML export is written to the blob store (REQ-001).
",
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
        slice.count = 2;
        let brief = scaffold_slice(&project, &slice).await;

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

// Registering a consumer via `.topic(..)` when the design states an XML inbound
// stream is refused until switched to `.topic_with(.., decode)`.
#[tokio::test]
async fn default_decoder() {
    let imports = "use omnia_sdk::Result;\n";
    let json = r"use common::topic;
use omnia_sdk::{Handlers, Result};
use serde::Deserialize;

pub(crate) fn handlers() -> Handlers {
    Handlers::new().topic(topic::ORDER_PLACED, on_placed)
}
";
    let registration = "    Handlers::new().topic(topic::ORDER_PLACED, on_placed)\n}\n";
    let decoded = r#"    Handlers::new().topic_with(topic::ORDER_PLACED, on_placed, decode)
}

fn decode(delivery: &Delivery) -> omnia_sdk::Result<OnPlacedInput> {
    quick_xml::de::from_reader(&delivery.payload[..])
        .map_err(|error| omnia_sdk::bad_request!("malformed XML: {error}"))
}
"#;
    let edits = |project: &Scratch| {
        project.write(
            "crates/common/src/topic.rs",
            format!("{}{OMNIA_TABLE_LINE}", omnia_seed("crates/common/src/topic.rs")),
        );
        edit_files([
            Edit::new("crates/orders/src/reading.rs", imports, json),
            Edit::new("crates/orders/src/reading.rs", STUB_FUNCTION, PLACED_CONSUMER),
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

    // JSON decoder under XML stream refused and repaired with topic_with
    let project = omnia_tree().await;
    let mut xml = slice();
    xml.design = XML_STREAM_DESIGN.to_owned();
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
        &expected,
    ] {
        assert!(correction.contains(carried), "the correction carries `{carried}`: {correction}");
    }
    assert!(module.contains(decoded), "the registration is repaired: {module}");

    // design naming no format accepts the JSON decoder
    let project = omnia_tree().await;
    let model = ScriptedModel::answering([report]).calling(0, [edits(&project)]);

    OMNIA.build_slice(&project, &model, &slice()).await.expect("the JSON consumer passes");
    model.assert_exhausted();
}

// On the part's last slice, leaving a listed inbound stream unconsumed in the
// stem's crate is refused until registered; earlier slices and streamless
// designs pass with a plain function.
#[tokio::test]
async fn unconsumed_stream() {
    let design = format!(
        "{XML_STREAM_DESIGN}\n**Outbound stream (producer)** — topic `order-events`, JSON \
         (REQ-001).\n"
    );

    // last slice: function alone is refused, registration repairs it
    let project = omnia_tree().await;
    let mut last = slice();
    last.design.clone_from(&design);
    let model = ScriptedModel::answering([FUNCTION_REPORT, REGISTERED_REPORT])
        .calling(0, [edit_files([fill_function()])])
        .calling(1, [register_xml_consumer(FILLED_FUNCTION)]);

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
        &expected,
    ] {
        assert!(correction.contains(carried), "the correction carries `{carried}`: {correction}");
    }
    assert!(!correction.contains("Outbound stream"), "the producer's bullet is passed over");
    assert!(
        text(&project, "crates/orders/src/reading.rs")
            .contains("    Handlers::new().topic_with(topic::ORDER_PLACED, on_placed, decode)\n"),
        "the consumer is registered"
    );
    assert!(entry.contains("reading::handlers()"), "the entry lists the part");

    // earlier slice leaves registration to a later one
    let project = omnia_tree().await;
    let mut first = slice();
    first.design = design;
    first.count = 2;
    build_function_only(&project, &first).await;

    // design listing no stream asks for no registration
    let project = omnia_tree().await;
    build_function_only(&project, &slice()).await;
}

// On the part's last slice, the brief spells the inbound stream registration
// recipe up front; an earlier slice is told nothing of it.
#[tokio::test]
async fn inbound_brief() {
    let stated = "The design lists an inbound stream for this part (\"**Inbound stream \
                  (consumer)** — topic `order-placed` from `KAFKA_SOURCE_TOPIC`, payload XML read \
                  through `x2js`\"), and this slice is the part's last, so the stream is consumed \
                  by a registration in `crates/orders/` now or never";
    let recipe = "add it through `edit_files`: the topic's constant at the end of \
                  `crates/common/src/topic.rs`, `.topic_with(topic::<NAME>, <handler>, decode)` \
                  in the part's `handlers()`";

    // last slice states the registration and accepts a registered consumer first time
    let project = omnia_tree().await;
    let mut last = slice();
    last.design = XML_STREAM_DESIGN.to_owned();
    let model = ScriptedModel::answering([REGISTERED_REPORT])
        .calling(0, [register_xml_consumer(STUB_FUNCTION)]);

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

    // earlier slice is told nothing of the registration
    let project = omnia_tree().await;
    let mut first = slice();
    first.design = XML_STREAM_DESIGN.to_owned();
    first.count = 2;
    let brief = build_function_only(&project, &first).await;
    assert!(
        !brief.contains("inbound stream for this part"),
        "an earlier slice is told nothing: {brief}"
    );
}

// When the stem already registers a topic, the last slice's brief notes the
// stream is consumed already and asks for no second registration.
#[tokio::test]
async fn inbound_held() {
    let json = r"# Design

## APIs and integrations

**Inbound stream (consumer)** — topic `order-placed` from `KAFKA_SOURCE_TOPIC`; deliveries set off REQ-001.
";
    let consumed = "The inbound stream the design lists for this part (\"**Inbound stream \
                    (consumer)** — topic `order-placed` from `KAFKA_SOURCE_TOPIC`\") is consumed \
                    already by a registration in `crates/orders/src/`: register no second one";
    let project = omnia_tree().await;
    project.write(
        "crates/common/src/topic.rs",
        format!("{}{OMNIA_TABLE_LINE}", omnia_seed("crates/common/src/topic.rs")),
    );
    project.write(
        "crates/orders/src/lib.rs",
        r"//! # orders
//!
//! The `orders` stem.

pub mod inbound;
pub mod reading;

use omnia_sdk::Handlers;

/// The stem's handlers, merged onto the root router.
pub fn handlers() -> Handlers {
    Handlers::from([inbound::handlers()])
}
",
    );
    project.write(
        "crates/orders/src/inbound.rs",
        format!(
            r"//! Consumes order placements.

use common::topic;
use omnia_sdk::{{Handlers, Result}};
use serde::Deserialize;

pub(crate) fn handlers() -> Handlers {{
    Handlers::new().topic(topic::ORDER_PLACED, on_placed)
}}

{PLACED_CONSUMER}"
        ),
    );
    let mut held = slice();
    held.design = json.to_owned();
    let brief = build_function_only(&project, &held).await;
    assert!(brief.contains(consumed), "the brief names the consumer that stands: {brief}");
    assert!(!brief.contains("now or never"), "no second registration is asked for: {brief}");
}

// A skip requirement answered with `Err` in a consumer is refused until it
// answers `Ok(())`; a statement naming `invalid` keeps its `Err`, and a
// non-consumer stem with no inbound stream is unchecked.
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
        r#"    if omnia_sdk::keyvalue::default()
        .await?
        .read(&format!("stations.{{}}", input.station))
        .await?
        .is_none()
    {{
{refusing}    }}
    Ok(())
"#
    );
    let failure_stub = "    let _ = &input;\n    todo!(\"REQ-002 orders.skip-after-validation-failure: the consumer\")\n";
    let failure_filled = r#"    if input.reason.is_empty() {
        return Err(bad_request!("invalid payload"));
    }
    omnia_sdk::keyvalue::default()
        .await?
        .write("orders.validation-failures", b"1", None)
        .await?;
    Ok(())
"#;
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
        &expected,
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

    assert_function_skip_unchecked().await;
}

async fn assert_function_skip_unchecked() {
    let project = omnia_tree().await;
    let mut functional = slice();
    functional.requirements[0].statement =
        vec!["An order older than the window is skipped and produces no events.".to_owned()];
    let model = ScriptedModel::answering([FUNCTION_REPORT]).calling(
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
