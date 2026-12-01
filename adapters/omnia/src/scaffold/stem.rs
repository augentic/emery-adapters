//! One stem's share of a slice: its files, held or to scaffold, the items its part declares, and its lines in the lists.

mod file;
mod item;

use std::collections::BTreeSet;
use std::path::Path;

use emery_sdk::target::{DesignType, Marker, Requirement, Slice};
use emery_sdk::{Error, Route};

use self::file::HarnessFiles;
pub use self::file::{File, Kind, lines_of};
pub use self::item::{Act, Consumer, Data, Function, Handler, Param, Stated, Test, Type};
use super::gate::{Gated, Gating};
use super::lists::{Line, Lists, Place, TopicConstant, Topics};
use super::names::{Names, flat, number, pascal, screaming, snake};
use super::reference::Gate;
use super::render::{self, dependency_line, topic_constant};
use super::settings::Settings;
use super::trigger;
use super::types::{self, DesignKey};
use crate::layout::{ENTRY, StemCrate, TOPIC_DEPENDENCY, TOPICS};
use crate::syntax::{self, PathConst};

pub struct Stem {
    member: StemCrate,
    pub part: String,
    pub doc: Vec<String>,
    // The slice's brief whole, where a setting the part reads may be
    // spelled beside the requirements.
    brief: String,
    // Whether the slice is a later serial slice (`index > 1`) of its part,
    // extending a held module and test file in place.
    serial: bool,
    pub manifest: File,
    pub harness: HarnessFiles,
    pub entry: File,
    pub module: File,
    pub tests: Option<File>,
    pub paths: Vec<PathConst>,
    pub settings: Option<Settings>,
    // The gate the stem's handlers under its prefix call, where the design
    // spells one and a handler falls under it.
    pub gating: Option<Gating>,
    pub handlers: Vec<Handler>,
    pub consumers: Vec<Consumer>,
    pub functions: Vec<Function>,
    pub types: Vec<Type>,
    // The data files of the tables among the types, each read by a fn of
    // the module.
    pub data: Vec<Data>,
    pub scenarios: Vec<Test>,
    pub lines: Vec<Line>,
    // Registrations in a held module's `handlers()` whose chain could not
    // be located by syntax, left for the turn to wire.
    pub unanchored_registrations: Vec<String>,
    // The top-level function names already declared in the held module and
    // test file before this slice's scaffold extends them.
    held_fns: BTreeSet<String>,
}

impl Stem {
    pub fn new(name: &str, slice: &Slice) -> Self {
        let part = part_of(&slice.name, name);
        let doc = match slice.brief.first() {
            Some(paragraph) if !paragraph.trim().is_empty() => {
                paragraph.lines().map(|line| line.trim_end().to_owned()).collect()
            }
            _ => vec![format!("The `{part}` part of the `{name}` stem.")],
        };
        let member = StemCrate::from_stem(name);
        let root = format!("crates/{}", member.dir);
        Self {
            member,
            brief: slice.brief.join("\n"),
            serial: slice.index > 1,
            manifest: File::at(format!("{root}/Cargo.toml")),
            harness: HarnessFiles::new(&root),
            entry: File::at(format!("{root}/src/lib.rs")),
            module: File::at(format!("{root}/src/{part}.rs")),
            tests: None,
            part,
            doc,
            paths: Vec::new(),
            settings: None,
            gating: None,
            handlers: Vec::new(),
            consumers: Vec::new(),
            functions: Vec::new(),
            types: Vec::new(),
            data: Vec::new(),
            scenarios: Vec::new(),
            lines: Vec::new(),
            unanchored_registrations: Vec::new(),
            held_fns: BTreeSet::new(),
        }
    }

    pub const fn member(&self) -> &StemCrate {
        &self.member
    }

    pub fn name(&self) -> &str {
        &self.member.stem
    }

    pub fn dir(&self) -> &str {
        &self.member.dir
    }

    pub fn package(&self) -> &str {
        &self.member.package
    }

    pub fn ident(&self) -> &str {
        &self.member.ident
    }

    // Design types reserve their names before handler wrappers, and lay only
    // once every owned type is named so cross-type fields resolve. Settings
    // run last once every path and topic constant is known.
    pub fn plan(
        &mut self, owned: &[&DesignType], requirements: &[&Requirement], design: &types::Design,
        topics: &mut Topics,
    ) {
        let mut namespaces = Namespaces::default();
        let held_paths = if self.serial
            && self.module.held
            && let Ok(parsed) = syntax::parse(self.module.text())
        {
            let declared = syntax::Declared::of(&parsed);
            self.held_fns.extend(declared.fns.iter().cloned());
            namespaces.values.extend(declared.fns);
            namespaces.types.extend(declared.types);
            namespaces.constants.extend(declared.constants);
            declared.paths
        } else {
            Vec::new()
        };
        if self.serial
            && let Some(tests) = self.tests.as_ref().filter(|file| file.held)
            && let Ok(parsed) = syntax::parse(tests.text())
        {
            let declared = syntax::Declared::of(&parsed);
            self.held_fns.extend(declared.fns.iter().cloned());
            namespaces.tests.extend(declared.fns);
        }

        let parsed: Vec<types::Parsed> =
            owned.iter().map(|design_type| types::read(&design_type.signature)).collect();
        let names: Vec<String> = owned
            .iter()
            .zip(&parsed)
            .map(|(design_type, item)| {
                let key = DesignKey::parse(&design_type.key);
                let declared = item.name.as_deref().unwrap_or(key.name);
                if let types::Shape::Table(table) = &item.shape
                    && table.laid_over(&parsed)
                {
                    let suffix = key.stem.map_or_else(|| "2".to_owned(), snake);
                    return namespaces.values.reserve(&snake(declared), &format!("_{suffix}"));
                }
                let suffix = key.stem.map_or_else(|| "2".to_owned(), pascal);
                namespaces.types.reserve(&pascal(declared), &suffix)
            })
            .collect();
        let bodies = types::lay(&parsed, &names, design, &mut namespaces.values);
        for ((design_type, name), body) in owned.iter().zip(names).zip(bodies) {
            if let types::Body::Table { json, .. } = &body {
                self.data.push(Data {
                    path: format!("crates/{}/{}", self.dir(), render::data_file(&name)),
                    text: format!("{json}\n"),
                    key: design_type.key.clone(),
                    reader: name.clone(),
                });
            }
            self.types.push(Type {
                name,
                key: design_type.key.clone(),
                signature: design_type.signature.clone(),
                body,
            });
        }

        // group routed requirements by route, consumers by topic, the rest a function each
        let mut routed: Vec<(&Route, Vec<&Requirement>)> = Vec::new();
        let mut consumed: Vec<(&str, Vec<&Requirement>)> = Vec::new();
        for requirement in requirements {
            let suffix = format!("_{}", number(&requirement.id));
            let act = if let Some(route) = trigger::route(requirement) {
                group(&mut routed, route, requirement);
                Act::Route(route.clone())
            } else if let Some(topic) = trigger::message(requirement) {
                group(&mut consumed, topic, requirement);
                Act::Topic(topic.to_owned())
            } else {
                let tail = tail(&requirement.subject);
                let base = if tail.is_empty() { snake(self.name()) } else { snake(tail) };
                self.functions.push(Function {
                    name: namespaces.values.reserve(&base, &suffix),
                    marker: format!("{} {}: the behaviour", requirement.id, requirement.subject),
                    stated: Stated::of(requirement),
                });
                Act::Call
            };
            for scenario in &requirement.scenarios {
                let name = flat(&scenario.name);
                self.scenarios.push(Test {
                    name: namespaces.tests.reserve(&snake(&name), &suffix),
                    id: requirement.id.clone(),
                    subject: requirement.subject.clone(),
                    scenario: scenario.clone(),
                    ignore: format!("{} {name}: unfilled", requirement.id),
                    marker: format!("{} {name}: arrange, act, assert", requirement.id),
                    act: act.clone(),
                });
            }
        }
        for (route, group) in routed {
            self.handler(route, &group, &held_paths, &mut namespaces);
        }
        for (topic, group) in consumed {
            self.consumer(topic, &group, &mut namespaces, topics);
        }
        self.settings(requirements, &mut namespaces, topics);
    }

    fn handler(
        &mut self, route: &Route, group: &[&Requirement], held_paths: &[PathConst],
        namespaces: &mut Namespaces,
    ) {
        let suffix = number(&group[0].id);
        let base = handler_base(group, &route.to_string());
        let name = namespaces.values.reserve(&base, &format!("_{suffix}"));
        let title = pascal(&name);
        let constant = if let Some(entry) =
            self.paths.iter().chain(held_paths).find(|entry| entry.path == route.path)
        {
            entry.constant.clone()
        } else {
            let constant =
                namespaces.constants.reserve(&screaming(&route.path), &format!("_{suffix}"));
            self.paths.push(PathConst {
                constant: constant.clone(),
                path: route.path.clone(),
            });
            constant
        };
        let input = (trigger::carries_body(&route.method) && states_body(group))
            .then(|| namespaces.types.reserve(&format!("{title}Input"), &suffix));
        let stated = Stated::from_group(group);
        self.handlers.push(Handler {
            input,
            output: namespaces.types.reserve(&format!("{title}Output"), &suffix),
            name,
            constant,
            params: route.params().map(|wire| Param { field: snake(wire) }).collect(),
            route: route.clone(),
            status: states_status(group),
            gated: false,
            marker: format!("{}: the handler", Stated::named(&stated)),
            stated,
        });
    }

    pub fn under(&self, gate: &Gate) -> bool {
        self.handlers.iter().any(|handler| gate.under(&handler.route.path))
    }

    // Resolves where handlers under the prefix reach the gate, marking each as
    // calling it when the gate matches the laid shape.
    pub fn gate(&mut self, gated: &Gated<'_>) {
        if !self.under(gated.gate) {
            return;
        }
        let held = self.held_fn(Gate::FN);
        let gating = Gating::resolve(gated, self.dir(), &self.part, &self.module.path, held);
        if let Some(gating) = &gating
            && gating.calls()
        {
            for handler in &mut self.handlers {
                handler.gated = gating.gate.under(&handler.route.path);
            }
        }
        self.gating = gating;
    }

    // Whether the request a test sends at `route` carries the gate's
    // header: what the handler laid for the route takes.
    pub fn gates(&self, route: &Route) -> bool {
        self.handlers.iter().any(|handler| handler.route == *route && handler.gated)
    }

    // The gate the stem lays in its module, where it lays one.
    pub fn laid_gate(&self) -> Option<&Gate> {
        self.gating.as_ref().filter(|gating| gating.lays()).map(|gating| &gating.gate)
    }

    // The keys the stem's tests seed: the part's settings and, where its
    // handlers call the gate, the gate's.
    pub fn seeded(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = self.settings.iter().flat_map(Settings::keys).collect();
        if let Some(gating) = self.gating.as_ref().filter(|gating| gating.calls()) {
            keys.extend(gating.gate.settings.iter().flat_map(Settings::keys));
        }
        keys
    }

    // Whether the request a test sends at `route` carries a body: what the
    // handler laid for the route takes, else what its method carries.
    pub fn sends_body(&self, route: &Route) -> bool {
        self.handlers
            .iter()
            .find(|handler| handler.route == *route)
            .map_or_else(|| trigger::carries_body(&route.method), |handler| handler.input.is_some())
    }

    fn consumer(
        &mut self, topic: &str, group: &[&Requirement], namespaces: &mut Namespaces,
        topics: &mut Topics,
    ) {
        let suffix = number(&group[0].id);
        let base = format!("on_{}", handler_base(group, topic));
        let name = namespaces.values.reserve(&base, &format!("_{suffix}"));
        let TopicConstant { constant, declared } = topics.constant(topic);
        let stated = Stated::from_group(group);
        self.consumers.push(Consumer {
            input: namespaces.types.reserve(&format!("{}Input", pascal(&name)), &suffix),
            name,
            constant,
            topic: topic.to_owned(),
            declared,
            marker: format!("{}: the consumer", Stated::named(&stated)),
            stated,
        });
    }

    // Lays `<Part>Settings` when the part has a handler or consumer to load it
    // and the requirements, scenarios, or brief spell a key.
    fn settings(
        &mut self, requirements: &[&Requirement], namespaces: &mut Namespaces, topics: &Topics,
    ) {
        if self.handlers.is_empty() && self.consumers.is_empty() {
            return;
        }
        let texts =
            requirements.iter().copied().flat_map(requirement_texts).chain([self.brief.as_str()]);
        let settings = Settings::spelled(format!("{}Settings", pascal(&self.part)), texts, |key| {
            topics.is_named(key) || namespaces.constants.contains(key)
        });
        if let Some(mut settings) = settings {
            settings.name = namespaces.types.reserve(&settings.name, "2");
            self.settings = Some(settings);
        }
    }

    pub fn read(&mut self, root: &Path, requirements: &[&Requirement]) -> Result<(), Error> {
        if requirements.iter().any(|requirement| !requirement.scenarios.is_empty()) {
            self.tests = Some(File::at(format!("crates/{}/tests/{}.rs", self.dir(), self.part)));
        }
        for kind in Kind::ALL {
            if let Some(file) = self.file_mut(kind) {
                file.read(root)?;
            }
        }
        Ok(())
    }

    // Extends the held module and test file in place for a later serial
    // slice of a part (`index > 1`), registering new routes and topics in
    // `handlers()` where `syn` locates the chain.
    pub fn extend(&mut self) {
        if !self.serial {
            return;
        }
        if self.module.held {
            let extended = self.extend_module(self.module.text());
            self.module.extend(extended.text);
            self.unanchored_registrations = extended.unanchored;
        }
        if let Some(tests) = self.tests.as_ref().filter(|file| file.held) {
            let next = self.extend_tests(tests.text());
            if let Some(tests) = &mut self.tests {
                tests.extend(next);
            }
        }
    }

    // Decides each of the stem's lines against its list, caching the held
    // entry and manifest already read with the stem's files.
    pub fn place_lines(&mut self, root: &Path, lists: &mut Lists) -> Result<(), Error> {
        for file in [&self.entry, &self.manifest].into_iter().filter(|file| file.held) {
            lists.cache(&file.path, file.text());
        }
        let mut lines = self.lines();
        for line in &mut lines {
            line.place(root, lists)?;
        }
        self.lines = lines;
        Ok(())
    }

    pub const fn file(&self, kind: Kind) -> Option<&File> {
        match kind {
            Kind::Manifest => Some(&self.manifest),
            Kind::Harness(harness) => Some(self.harness.get(harness)),
            Kind::Entry => Some(&self.entry),
            Kind::Module => Some(&self.module),
            Kind::Tests => self.tests.as_ref(),
        }
    }

    const fn file_mut(&mut self, kind: Kind) -> Option<&mut File> {
        match kind {
            Kind::Manifest => Some(&mut self.manifest),
            Kind::Harness(harness) => Some(self.harness.get_mut(harness)),
            Kind::Entry => Some(&mut self.entry),
            Kind::Module => Some(&mut self.module),
            Kind::Tests => self.tests.as_mut(),
        }
    }

    // The file's text as the tree holds it after the scaffold: what was
    // written, or what was held.
    pub fn text(&self, kind: Kind) -> Option<String> {
        let file = self.file(kind)?;
        Some(if file.held { file.text().to_owned() } else { self.render(kind) })
    }

    // Lists and fixed harness files keep every non-blank line so a whole write
    // never drops a list entry or alters the harness.
    pub fn keeps(&self, kind: Kind) -> Vec<String> {
        match kind {
            Kind::Module => self.module_tokens(),
            Kind::Tests => self.test_tokens(),
            Kind::Manifest | Kind::Harness(_) | Kind::Entry => {
                self.text(kind).as_deref().map_or_default(lines_of)
            }
        }
    }

    pub fn markers(&self, kind: Kind) -> Vec<Marker> {
        match kind {
            Kind::Module => self.module_markers(),
            Kind::Tests => self.test_markers(),
            Kind::Manifest | Kind::Harness(_) | Kind::Entry => Vec::new(),
        }
    }

    // Whether the part registers anything: a handler or a consumer gives it
    // a `handlers()`, and the stem's entry a line for it.
    pub const fn registers(&self) -> bool {
        !self.handlers.is_empty() || !self.consumers.is_empty()
    }

    // Keeps each requirement id and named declaration (`fn read`, `struct
    // ReadOutput`, `const ORDERS_ID`) so entry and test references resolve.
    // An unextended held part belongs to an earlier slice alone.
    fn module_tokens(&self) -> Vec<String> {
        if !self.module.laid() {
            return Vec::new();
        }
        let mut tokens = Vec::new();
        for handler in &self.handlers {
            tokens.extend(handler.stated.iter().map(|stated| stated.id.clone()));
            tokens.push(format!("fn {}", handler.name));
            if let Some(input) = &handler.input {
                tokens.push(format!("struct {input}"));
            }
            tokens.push(format!("struct {}", handler.output));
            tokens.push(format!("const {}", handler.constant));
        }
        for consumer in &self.consumers {
            tokens.extend(consumer.stated.iter().map(|stated| stated.id.clone()));
            tokens.push(format!("fn {}", consumer.name));
            tokens.push(format!("struct {}", consumer.input));
        }
        for function in &self.functions {
            tokens.push(function.stated.id.clone());
            tokens.push(format!("fn {}", function.name));
        }
        tokens.extend(self.types.iter().map(Type::declaration));
        if let Some(settings) = &self.settings {
            tokens.push(format!("struct {}", settings.name));
        }
        if let Some(gate) = self.laid_gate() {
            tokens.push(format!("fn {}", Gate::FN));
            tokens.push(format!("enum {}", Gate::ERROR));
            if let Some(settings) = &gate.settings {
                tokens.push(format!("struct {}", settings.name));
            }
        }
        if self.registers() {
            tokens.push("fn handlers".to_owned());
        }
        tokens
    }

    // Each scenario's requirement id and its test's name, which the check
    // looks the scenario up by.
    fn test_tokens(&self) -> Vec<String> {
        if !self.tests.as_ref().is_some_and(File::laid) {
            return Vec::new();
        }
        self.scenarios
            .iter()
            .flat_map(|test| [test.id.clone(), format!("fn {}", test.name)])
            .collect()
    }

    // Keyed markers for opaque design types, the gate, handlers, consumers,
    // and functions. An unextended held part contributes none.
    fn module_markers(&self) -> Vec<Marker> {
        if !self.module.laid() {
            return Vec::new();
        }
        let mut markers: Vec<Marker> = self
            .types
            .iter()
            .filter(|design_type| design_type.body.is_marker())
            .map(|design_type| {
                Marker::new(&design_type.key, format!("pub {} {{}}", design_type.declaration()))
            })
            .collect();
        if let Some(gate) = self.laid_gate() {
            markers.push(Marker::new(gate.marker(), render::gate_stub(gate).trim_end()));
        }
        for handler in &self.handlers {
            markers.push(Marker::new(&handler.marker, handler.stub().trim_end()));
        }
        for consumer in &self.consumers {
            markers.push(Marker::new(&consumer.marker, consumer.stub().trim_end()));
        }
        for function in &self.functions {
            markers.push(Marker::new(&function.marker, function.block()));
        }
        markers
    }

    // Each scenario's test block under its `#[ignore]` text and under its
    // marker text, so either names the block.
    fn test_markers(&self) -> Vec<Marker> {
        if !self.tests.as_ref().is_some_and(File::laid) {
            return Vec::new();
        }
        self.scenarios
            .iter()
            .flat_map(|test| {
                let block = test.block(self);
                [Marker::new(&test.ignore, block.clone()), Marker::new(&test.marker, block)]
            })
            .collect()
    }

    fn lines(&self) -> Vec<Line> {
        let mut lines = vec![
            Line::new(
                "Cargo.toml",
                format!("{} = {{ path = \"crates/{}\" }}", self.package(), self.dir()),
                Place::CrateList,
            ),
            Line::new(ENTRY, format!("{}::handlers()", self.ident()), Place::HandlerList),
        ];
        for consumer in self.consumers.iter().filter(|consumer| !consumer.declared) {
            lines.push(Line::new(
                TOPICS,
                format!("\n{}", topic_constant(&consumer.constant, &consumer.topic)),
                Place::FileEnd,
            ));
        }
        if self.manifest.held {
            for dependency in self.dependencies() {
                lines.push(Line::new(&self.manifest.path, dependency, Place::FileEnd));
            }
        }
        if self.entry.held {
            lines.push(Line::new(
                &self.entry.path,
                format!("pub mod {};", self.part),
                Place::PubModList,
            ));
            if self.registers() {
                lines.push(Line::new(
                    &self.entry.path,
                    format!("{}::handlers()", self.part),
                    Place::HandlerList,
                ));
            }
        }
        lines
    }

    pub fn held_fn(&self, name: &str) -> bool {
        self.held_fns.contains(name)
    }

    // `[dependencies]` lines beyond the fixed four.
    pub fn dependencies(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.consumers.is_empty() {
            lines.push(dependency_line(TOPIC_DEPENDENCY));
        }
        if let Some(gating) = &self.gating {
            if gating.lays() {
                lines.extend(GATE_DEPENDENCIES.iter().map(|name| dependency_line(name)));
            }
            if let Some(dependency) = gating.dependency() {
                lines.push(dependency.line());
            }
        }
        lines
    }
}

// The namespaces a part's items are named in, one per kind of item, the
// module's imports and its functions reserved.
struct Namespaces {
    values: Names,
    types: Names,
    constants: Names,
    tests: Names,
}

impl Default for Namespaces {
    fn default() -> Self {
        Self {
            values: Names::taken(
                render::RESERVED_MODULE_VALUES.iter().chain(render::RESERVED_TEST_VALUES),
            ),
            types: Names::taken(render::RESERVED_TYPES),
            constants: Names::default(),
            tests: Names::taken(render::RESERVED_TEST_VALUES),
        }
    }
}

// The slice's name less the stem and the hyphen after it where it leads
// with them, else the name whole, as a module name.
fn part_of(slice: &str, stem: &str) -> String {
    let rest = slice
        .strip_prefix(stem)
        .and_then(|rest| rest.strip_prefix('-'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(slice);
    snake(rest)
}

fn tail(subject: &str) -> &str {
    subject.split_once('.').map_or("", |(_, tail)| tail)
}

// `requirement` under `key`'s group, in first-occurrence order.
fn group<'r, K: PartialEq>(
    groups: &mut Vec<(K, Vec<&'r Requirement>)>, key: K, requirement: &'r Requirement,
) {
    if let Some((_, group)) = groups.iter_mut().find(|(known, _)| *known == key) {
        group.push(requirement);
    } else {
        groups.push((key, vec![requirement]));
    }
}

// The subject tail the group's requirements share, else the first's, else
// `fallback` (the route or the topic), as a function name.
fn handler_base(group: &[&Requirement], fallback: &str) -> String {
    let tails: Vec<Vec<&str>> = group
        .iter()
        .map(|requirement| {
            tail(&requirement.subject).split('.').filter(|segment| !segment.is_empty()).collect()
        })
        .collect();
    let shared = shared_lead(&tails);
    let segments =
        if shared.is_empty() { tails.first().map_or(&[][..], Vec::as_slice) } else { shared };
    if segments.is_empty() {
        return snake(fallback);
    }
    snake(&segments.join(" "))
}

fn requirement_texts(requirement: &Requirement) -> impl Iterator<Item = &str> {
    requirement.statement.iter().map(String::as_str).chain(requirement.scenarios.iter().flat_map(
        |scenario| {
            std::iter::once(scenario.name.as_str())
                .chain(scenario.given.iter().map(String::as_str))
                .chain([scenario.when.as_str(), scenario.then.as_str()])
                .chain(scenario.and.iter().map(String::as_str))
        },
    ))
}

// Whether a scenario of the group's requirements states an HTTP status
// other than `200`: a word of three digits in the status range in an
// outcome line, `503` in `the status is 503 and the body says degraded`.
fn states_status(group: &[&Requirement]) -> bool {
    group
        .iter()
        .flat_map(|requirement| &requirement.scenarios)
        .flat_map(|scenario| std::iter::once(&scenario.then).chain(&scenario.and))
        .flat_map(|line| line.split(|ch: char| !ch.is_ascii_alphanumeric()))
        .any(|word| {
            word.len() == 3
                && word != "200"
                && word.starts_with(|ch| matches!(ch, '1'..='5'))
                && word.bytes().all(|byte| byte.is_ascii_digit())
        })
}

// The words a requirement or a scenario spells a request body with.
const BODY_WORDS: &[&str] = &["body", "bodies", "payload", "payloads"];

// Whether the group's requirements state a request body. A `POST` whose text
// states none takes no `Json` extractor, since axum refuses a bodiless request
// through one.
fn states_body(group: &[&Requirement]) -> bool {
    group
        .iter()
        .copied()
        .flat_map(requirement_texts)
        .flat_map(|line| line.split(|ch: char| !ch.is_ascii_alphanumeric()))
        .any(|word| BODY_WORDS.iter().any(|body| body.eq_ignore_ascii_case(word)))
}

fn shared_lead<'a>(tails: &'a [Vec<&'a str>]) -> &'a [&'a str] {
    let Some(first) = tails.first() else { return &[] };
    let shared = tails[1..].iter().fold(first.len(), |shared, tail| {
        shared.min(first.iter().zip(tail).take_while(|(a, b)| a == b).count())
    });
    &first[..shared]
}

// The crates the laid gate's error type uses beyond the fixed four, each
// pinned by the root manifest.
const GATE_DEPENDENCIES: [&str; 2] = ["anyhow", "thiserror"];
