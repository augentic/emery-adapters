//! Inbound stream, non-JSON wire format, and consumer registration recipe.

use std::collections::BTreeSet;
use std::fmt;

use emery_sdk::target::Slice;

use super::{cited, own_texts, part_ids, section, sentences, spells};
use crate::layout;

const XML_READER: &str = "quick_xml::de::from_reader(&delivery.payload[..])";
const XML_DEPENDENCY: &str = "`quick-xml.workspace = true` in the stem's `[dependencies]`";

// Non-JSON wire format of an inbound stream; `None` represents JSON, the SDK's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    Xml,
    Csv,
    Protobuf,
    Avro,
}

impl Wire {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Xml => "XML",
            Self::Csv => "CSV",
            Self::Protobuf => "protobuf",
            Self::Avro => "Avro",
        }
    }

    pub fn decoder(input: &str) -> String {
        format!("fn decode(delivery: &Delivery) -> omnia_sdk::Result<{input}>")
    }

    // Empty where the seed pins no reader and the turn chooses.
    pub fn reader(self) -> String {
        match self {
            Self::Xml => format!(" — `{XML_READER}`, with {XML_DEPENDENCY}"),
            Self::Csv | Self::Protobuf | Self::Avro => String::new(),
        }
    }
}

impl fmt::Display for Wire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

// Shared by the brief before the turn and the checks after it so both spell one recipe.
pub fn registration(wire: Option<Wire>) -> String {
    let decoder = Wire::decoder("<Input>");
    let registered = wire.map_or_else(
        || {
            format!(
                "`.topic(topic::<NAME>, <handler>)` in the part's `handlers()` with the handler \
                 calling the earlier parts' functions — `.topic_with(topic::<NAME>, <handler>, \
                 decode)` over a `{decoder}` of the part where the payload is XML, CSV, or bytes \
                 rather than JSON, `{XML_READER}` for XML under {XML_DEPENDENCY}"
            )
        },
        |wire| {
            format!(
                "`.topic_with(topic::<NAME>, <handler>, decode)` in the part's `handlers()`, \
                 with the handler calling the earlier parts' functions and `decode` a `{decoder}` \
                 of the part reading the {wire} payload the design says the stream carries{reader}",
                reader = wire.reader()
            )
        },
    );
    format!(
        "add it through `edit_files`: the topic's constant at the end of `{}`, {registered} — and \
         `<part>::handlers(),` in the entry's array",
        layout::TOPICS
    )
}

const WIRE_WORDS: &[(Wire, &[&str])] = &[
    (Wire::Xml, &["xml"]),
    (Wire::Csv, &["csv"]),
    (Wire::Protobuf, &["protobuf", "proto"]),
    (Wire::Avro, &["avro"]),
];

// The words a sentence spells of a delivery being read, so a format named
// beside one is the inbound payload's and not an export's.
const INBOUND_WORDS: &[&str] = &[
    "consume",
    "consumed",
    "consumer",
    "consumers",
    "consumes",
    "consuming",
    "decode",
    "decoded",
    "decodes",
    "decoding",
    "deliver",
    "delivered",
    "deliveries",
    "delivers",
    "delivery",
    "deserialisation",
    "deserialise",
    "deserialised",
    "deserialises",
    "deserialising",
    "deserialization",
    "deserialize",
    "deserialized",
    "deserializes",
    "deserializing",
    "inbound",
    "incoming",
    "parse",
    "parsed",
    "parses",
    "received",
    "receives",
    "subscribe",
    "subscribed",
    "subscriber",
    "subscribers",
    "subscribes",
    "subscription",
];

// The words a lead spells of a stream, so an inbound HTTP surface, which a
// route reaches, is no stream the design lists.
const STREAM_WORDS: &[&str] = &[
    "broker",
    "brokers",
    "consumer",
    "consumers",
    "deliveries",
    "delivery",
    "message",
    "messages",
    "messaging",
    "queue",
    "queues",
    "stream",
    "streams",
    "subscriber",
    "subscribers",
    "subscription",
    "subscriptions",
    "topic",
    "topics",
];

// The words a sentence spells of a message leaving, so a format named
// alone in the inbound stream's bullet is not read from its export clause.
const OUTBOUND_WORDS: &[&str] = &[
    "emits",
    "emitted",
    "export",
    "exported",
    "exports",
    "outbound",
    "outgoing",
    "producer",
    "producers",
    "publish",
    "published",
    "publishes",
    "publishing",
    "response",
    "responses",
    "sends",
    "sent",
    "writes",
    "written",
];

// The wire belongs to the part as a whole, read from the design paragraphs
// that speak to the part before the slice's own text so every slice of the
// part sees the same wire.
pub fn wire(slice: &Slice) -> Option<Wire> {
    let ids = part_ids(slice);
    let design = ["APIs and integrations", "Technical logic"]
        .into_iter()
        .filter_map(|heading| section(&slice.design, heading))
        .flat_map(|(_, body)| body.split("\n\n"))
        .filter(|paragraph| {
            let cited = cited(paragraph);
            cited.is_empty() || cited.iter().any(|id| ids.contains(id))
        });
    design.chain(own_texts(slice)).find_map(wire_in)
}

pub struct Inbound {
    pub lead: String,
    pub stems: BTreeSet<String>,
}

impl Inbound {
    // Returns every stem of the slice when the bullet cites none of them.
    pub fn held<'s>(&self, stems: impl IntoIterator<Item = &'s str>) -> Vec<&'s str> {
        let stems: Vec<&str> = stems.into_iter().collect();
        let cited: Vec<&str> =
            stems.iter().copied().filter(|stem| self.stems.contains(*stem)).collect();
        if cited.is_empty() { stems } else { cited }
    }
}

// The inbound stream the design's `## APIs and integrations` lists for the
// part: the first paragraph whose lead sentence speaks of a stream and of a
// delivery read, not of a message leaving, and which cites an id of the
// part. An inbound HTTP surface, a status bullet naming the consumer and the
// producer together, and a stream the design lists for another part alone
// are passed over.
pub fn inbound(slice: &Slice) -> Option<Inbound> {
    let ids = part_ids(slice);
    let (_, section) = section(&slice.design, "APIs and integrations")?;
    section.split("\n\n").find_map(|paragraph| {
        let lead = sentences(paragraph).next()?.trim().trim_end_matches(['.', ';', '!', '?']);
        if !spells(lead, INBOUND_WORDS)
            || !spells(lead, STREAM_WORDS)
            || spells(lead, OUTBOUND_WORDS)
        {
            return None;
        }
        let cited = cited(paragraph);
        if !cited.iter().any(|id| ids.contains(id)) {
            return None;
        }
        let stems = slice
            .requirements
            .iter()
            .filter(|requirement| cited.contains(&requirement.id))
            .map(|requirement| requirement.stem().to_owned())
            .collect();
        Some(Inbound {
            lead: lead.to_owned(),
            stems,
        })
    })
}

// The wire a paragraph names: a sentence spelling a format beside an inbound
// word, or, where the paragraph's lead spells one (the inbound stream's own
// bullet), a sentence spelling the format alone, with no word of a message
// leaving.
fn wire_in(paragraph: &str) -> Option<Wire> {
    let mut sentences = sentences(paragraph).peekable();
    let inbound = sentences.peek().is_some_and(|lead| spells(lead, INBOUND_WORDS));
    sentences.find_map(|sentence| {
        let wire = wire_of(sentence)?;
        (spells(sentence, INBOUND_WORDS) || (inbound && !spells(sentence, OUTBOUND_WORDS)))
            .then_some(wire)
    })
}

// The wire one sentence spells, whatever stands beside it.
fn wire_of(sentence: &str) -> Option<Wire> {
    WIRE_WORDS.iter().find(|(_, words)| spells(sentence, words)).map(|(wire, _)| *wire)
}
