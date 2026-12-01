//! Reference passage selection for the shapes, roles, and idioms of a slice.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::iter;

use emery_sdk::{Doc, body, push_unique};

use super::idioms::Idiom;
use super::roles::Role;
use super::section;

const API: &str = "references/omnia-api.md";
const HANDLERS: &str = "references/handlers.md";
const TESTING: &str = "references/testing.md";
const TRANSLATION: &str = "references/translation.md";

const TRANSLATION_ROWS: &[(Role, &str)] = &[
    (Role::Consume, "a message is consumed"),
    (Role::Consume, "a consumer's error boundary"),
    (Role::Publish, "a message is published"),
    (Role::Publish, "the broker's addresses"),
    (Role::Consume, "the broker's addresses"),
    (Role::Identity, "a secret read from a vault"),
    (Role::Upstream, "an upstream REST or GraphQL call"),
    (Role::Schedule, "a reference table or a mapping"),
    (Role::State, "a store: a SQL database"),
    (Role::Blob, "a store: a SQL database"),
    (Role::Document, "a store: a SQL database"),
    (Role::Table, "a store: a SQL database"),
    (Role::Delay, "a delay or a sleep"),
    (Role::Monitor, "an APM agent"),
    (Role::Broadcast, "a WebSocket push"),
];

struct Interface {
    roles: &'static [Role],
    module: &'static str,
    harness_lead: &'static str,
}

impl Interface {
    const fn new(roles: &'static [Role], module: &'static str, harness_lead: &'static str) -> Self {
        Self {
            roles,
            module,
            harness_lead,
        }
    }

    fn module_lead(&self) -> String {
        format!("pub mod {}", self.module)
    }

    fn table_cell(&self) -> String {
        format!("`{}`", self.module)
    }
}

const INTERFACES: &[Interface] = &[
    Interface::new(&[Role::Publish], "messaging", "impl Sink"),
    Interface::new(&[Role::Upstream], "http", "impl MatchedHttp"),
    Interface::new(&[Role::Identity], "identity", "impl FixedIdentity"),
    Interface::new(&[Role::State, Role::Schedule], "keyvalue", "// omnia_wasi_keyvalue"),
    Interface::new(&[Role::Blob], "blobstore", "// omnia_wasi_blobstore"),
    Interface::new(&[Role::Document], "docstore", "// omnia_wasi_docstore"),
    Interface::new(&[Role::Table], "sql", "impl ScriptedTables"),
    Interface::new(&[Role::Broadcast], "websocket", "impl Sink"),
];

pub struct Needs<'a> {
    pub laid: BTreeSet<Laid>,
    pub roles: &'a BTreeSet<Role>,
    pub idioms: &'a BTreeSet<Idiom>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Laid {
    Routes,
    // Handler answering a status of its own because a scenario states one.
    Status,
    Consumers,
    Settings,
    // Gate under the design's prefix, laid or called by the handlers.
    Gate,
    Tests,
    Types,
    // Reference table data file and reader fn.
    Data,
}

pub struct Passage {
    pub source: String,
    pub heading: String,
    pub text: String,
    pub is_code: bool,
}

impl Passage {
    fn markdown(source: &str, heading: &str, text: &str) -> Self {
        Self {
            source: source.to_owned(),
            heading: heading.to_owned(),
            text: text.trim().to_owned(),
            is_code: false,
        }
    }

    fn code(source: &str, heading: &str, text: &str) -> Self {
        Self {
            source: source.to_owned(),
            heading: heading.to_owned(),
            text: text.trim_end().to_owned(),
            is_code: true,
        }
    }
}

pub fn passages(docs: &[Doc], needs: &Needs<'_>) -> Vec<Passage> {
    let mut passages = Vec::new();
    let has = |laid: Laid| needs.laid.contains(&laid);
    let mut roles = Cow::Borrowed(needs.roles);
    if has(Laid::Consumers) {
        roles.to_mut().insert(Role::Consume);
    }
    let api = body(docs, API).unwrap_or_default();
    let handlers = body(docs, HANDLERS);

    // routing and handler context
    if has(Laid::Routes)
        && let Some((heading, routing)) = section(api, "Routing")
    {
        passages.push(Passage::markdown(API, &heading, routing));
    }
    if has(Laid::Consumers)
        && let Some((heading, messaging)) = section(api, "Messaging")
    {
        passages.push(Passage::markdown(API, &heading, messaging));
    }
    if (has(Laid::Routes) || has(Laid::Consumers))
        && let Some((heading, handler)) = section(api, "The handler")
        && let Some(context) =
            first_fence(handler).and_then(|fence| paragraph(fence, "pub struct Context"))
    {
        passages.push(Passage::code(API, &heading, context));
    }
    if let Some((heading, errors)) = section(api, "Errors") {
        passages.push(Passage::markdown(API, &heading, errors));
    }

    // host interfaces reached by the roles, `config` always
    if let Some((heading, interfaces)) = section(api, "Host interfaces")
        && let Some(fence) = first_fence(interfaces)
    {
        let leads = iter::once("pub mod config".to_owned())
            .chain(reached(&roles).map(Interface::module_lead));
        passages.push(Passage::code(API, &heading, &paragraphs(fence, leads)));
    }
    if has(Laid::Settings)
        && let Some((heading, settings)) = section(api, "Settings")
    {
        passages.push(Passage::markdown(API, &heading, settings));
    }

    // handler idioms and shapes
    if let Some(handlers) = handlers {
        for &idiom in needs.idioms {
            if let Some((heading, body)) = section(handlers, idiom.heading()) {
                passages.push(Passage::markdown(HANDLERS, &heading, body));
            }
        }
        if has(Laid::Gate)
            && let Some((heading, gate)) = section(handlers, "A gate")
        {
            passages.push(Passage::markdown(HANDLERS, &heading, gate));
        }
        if (has(Laid::Status) || has(Laid::Gate))
            && let Some((heading, status)) = section(handlers, "A status of its own")
        {
            passages.push(Passage::markdown(HANDLERS, &heading, status));
        }
        if has(Laid::Data)
            && let Some((heading, table)) = section(handlers, "A reference table")
        {
            passages.push(Passage::markdown(HANDLERS, &heading, table));
        }
    }

    // host harness blocks and calls arranged by tests
    if has(Laid::Tests) {
        if let Some((heading, harness)) = section(api, "The host harness")
            && let Some(fence) = first_fence(harness)
        {
            let calls = [
                (has(Laid::Routes), "pub async fn send"),
                (has(Laid::Consumers), "pub async fn deliver"),
            ];
            let leads = iter::once("pub const STATE_BUCKET")
                .chain(reached(&roles).map(|interface| interface.harness_lead))
                .chain(calls.into_iter().filter_map(|(laid, lead)| laid.then_some(lead)));
            passages.push(Passage::code(API, &heading, &paragraphs(fence, leads)));
        }
        if let Some(testing) = body(docs, TESTING)
            && let Some((heading, doubles)) = section(testing, "The doubles")
        {
            let cells: Vec<String> = iter::once("`config`".to_owned())
                .chain(reached(&roles).map(Interface::table_cell))
                .collect();
            let rows =
                table(doubles, |first| cells.iter().any(|cell| first.contains(cell.as_str())));
            if !rows.is_empty() {
                passages.push(Passage::markdown(TESTING, &heading, &rows));
            }
        }
    }

    // SQL query shape after doubles so `Laid::Tests` never loses doubles to the inline budget
    if roles.contains(&Role::Table)
        && let Some(handlers) = handlers
        && let Some((heading, sql_query)) = section(handlers, "A SQL query")
    {
        passages.push(Passage::markdown(HANDLERS, &heading, sql_query));
    }

    // role and design-type translations
    if let Some(translation) = body(docs, TRANSLATION) {
        translation_passages(translation, &roles, has(Laid::Types), &mut passages);
    }
    passages
}

fn translation_passages(
    translation: &str, roles: &BTreeSet<Role>, laid_types: bool, passages: &mut Vec<Passage>,
) {
    if let Some((heading, table_section)) = section(translation, "The table") {
        let mut leads: Vec<&str> = TRANSLATION_ROWS
            .iter()
            .filter(|(role, _)| roles.contains(role))
            .map(|(_, lead)| *lead)
            .collect();
        if laid_types {
            leads.push("a design type");
        }
        let rows = table(table_section, |first| leads.iter().any(|lead| first.starts_with(lead)));
        if !rows.is_empty() {
            passages.push(Passage::markdown(TRANSLATION, &heading, &rows));
        }
    }
    if roles.contains(&Role::Schedule)
        && let Some((heading, fragment)) = section(translation, "A reference table")
    {
        passages.push(Passage::markdown(TRANSLATION, &heading, fragment));
    }
}

fn reached(roles: &BTreeSet<Role>) -> impl Iterator<Item = &Interface> {
    INTERFACES
        .iter()
        .filter(move |interface| interface.roles.iter().any(|role| roles.contains(role)))
}

fn paragraphs(text: &str, leads: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let mut blocks: Vec<&str> = Vec::new();
    for lead in leads {
        if let Some(block) = paragraph(text, lead.as_ref()) {
            push_unique(&mut blocks, block);
        }
    }
    blocks.join("\n\n")
}

// Lines from the first starting with `lead` up to the next blank line.
fn paragraph<'t>(text: &'t str, lead: &str) -> Option<&'t str> {
    let start = line_start(text, lead)?;
    let rest = &text[start..];
    let end = rest.find("\n\n").unwrap_or(rest.len());
    Some(rest[..end].trim_end())
}

fn line_start(text: &str, lead: &str) -> Option<usize> {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with(lead) {
            return Some(at);
        }
        at += line.len();
    }
    None
}

fn first_fence(section: &str) -> Option<&str> {
    let mut open: Option<usize> = None;
    let mut at = 0;
    for line in section.split_inclusive('\n') {
        if line.starts_with("```") {
            match open {
                Some(start) => return Some(&section[start..at]),
                None => open = Some(at + line.len()),
            }
        }
        at += line.len();
    }
    None
}

// The table's header rows and every body row whose first cell `keep` admits.
fn table(section: &str, keep: impl Fn(&str) -> bool) -> String {
    let mut rows: Vec<&str> = Vec::new();
    let mut header = 0;
    for line in section.lines().filter(|line| line.starts_with('|')) {
        let first = line.trim_start_matches('|').split('|').next().unwrap_or_default().trim();
        if header < 2 {
            rows.push(line);
            header += 1;
        } else if keep(first) {
            rows.push(line);
        }
    }
    if rows.len() <= 2 {
        return String::new();
    }
    rows.join("\n")
}
