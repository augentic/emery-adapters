//! Inbound stream, non-JSON wire format, and consumer registration recipe.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::{cited, section, sentences, spells, texts_of};
use crate::layout;
use crate::scaffold::Work;

// The stem each requirement of the build is laid or held under, by id: its
// own, or for a relaid `start` requirement the stem its route's resource
// names.
pub type Homes<'w> = BTreeMap<&'w str, String>;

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

// Each stem's wire, where it is no JSON. A stem's is read from the design
// paragraphs citing its requirements, then from its requirements' own text.
// A paragraph citing none speaks to the one stem that consumes a message,
// and to no stem where several do, so one stem's stream sets no other stem's
// decoder.
pub fn wires(work: &Work, homes: &Homes) -> BTreeMap<String, Wire> {
    let paragraphs: Vec<&str> = ["APIs and integrations", "Technical logic"]
        .into_iter()
        .filter_map(|heading| section(&work.design, heading))
        .flat_map(|(_, body)| body.split("\n\n"))
        .collect();
    let stems: BTreeSet<&str> =
        homes.values().map(String::as_str).filter(|stem| !layout::is_start_stem(stem)).collect();
    let consuming: BTreeSet<&str> = work
        .touched
        .iter()
        .filter(|requirement| work.entry_points.message(requirement).is_some())
        .filter_map(|requirement| homes.get(requirement.id.as_str()).map(String::as_str))
        .collect();
    let sole_consumer = match consuming.into_iter().collect::<Vec<_>>().as_slice() {
        [stem] => Some(*stem),
        _ => None,
    };
    stems
        .into_iter()
        .filter_map(|stem| {
            let own = work.touched.iter().filter(|requirement| {
                homes.get(requirement.id.as_str()).is_some_and(|home| home == stem)
            });
            let ids: BTreeSet<&str> =
                own.clone().map(|requirement| requirement.id.as_str()).collect();
            let design = paragraphs.iter().copied().filter(|paragraph| {
                let cited = cited(paragraph);
                if cited.is_empty() {
                    sole_consumer == Some(stem)
                } else {
                    cited.iter().any(|id| ids.contains(id.as_str()))
                }
            });
            let wire = design.chain(texts_of(own)).find_map(wire_in)?;
            Some((stem.to_owned(), wire))
        })
        .collect()
}

pub struct Inbound {
    pub lead: String,
    // The stems the requirements its paragraph cites are laid or held
    // under, `start` aside: the stems held to a registration.
    pub stems: BTreeSet<String>,
}

// The inbound stream the design's `## APIs and integrations` lists for the
// build: the first paragraph whose lead sentence speaks of a stream and of a
// delivery read, not of a message leaving, and which cites a requirement of
// the build outside `start`. An inbound HTTP surface, a status bullet naming
// the consumer and the producer together, and a stream the design lists for
// another build alone are passed over.
pub fn inbound(work: &Work, homes: &Homes) -> Option<Inbound> {
    let (_, section) = section(&work.design, "APIs and integrations")?;
    section.split("\n\n").find_map(|paragraph| {
        let lead = sentences(paragraph).next()?.trim().trim_end_matches(['.', ';', '!', '?']);
        if !spells(lead, INBOUND_WORDS)
            || !spells(lead, STREAM_WORDS)
            || spells(lead, OUTBOUND_WORDS)
        {
            return None;
        }
        let stems: BTreeSet<String> = cited(paragraph)
            .iter()
            .filter_map(|id| homes.get(id.as_str()))
            .filter(|stem| !layout::is_start_stem(stem))
            .cloned()
            .collect();
        if stems.is_empty() {
            return None;
        }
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
