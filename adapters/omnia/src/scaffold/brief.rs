//! Prepares what a build turn reads of the scaffold: the brief, the
//! reference passages its shapes select, and the guarded files.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use emery_sdk::{Doc, INLINE_BYTES, target};

use super::gate::{self, Gating};
use super::lists::{Line, Placement};
use super::names::escape;
use super::reference::{self, Gate, Laid, Needs, Wire};
use super::settings::Settings;
use super::startup::Startup;
use super::stem::{Consumer, Handler, Kind, Stem};
use super::{Scaffold, entry_point, registration, render};
use crate::layout::{
    CHECK, ENTRY, ROOT_HARNESS_ANCHOR, STEM_DEPENDENCIES, TOPIC_DEPENDENCY, TOPICS, crate_dir,
};

impl Scaffold {
    pub fn prepare(&self, docs: &[Doc]) -> target::Scaffold {
        let mut budget = Budget { left: INLINE_BYTES };
        let brief = self.brief(&mut budget);
        let passages = self.passages(docs, &mut budget);
        target::Scaffold {
            brief,
            passages,
            files: self.guarded(),
        }
    }

    fn brief(&self, budget: &mut Budget) -> String {
        let mut text = String::new();
        for stem in &self.plan.stems {
            stem.brief_files(budget, &mut text);
            stem.brief_markers(&mut text, self.plan.wire(stem.name()));
        }
        self.brief_wires(&mut text);
        self.brief_inbound(&mut text);
        match &self.plan.startup {
            Some(startup) if startup.laying => startup.brief(&self.plan.start, budget, &mut text),
            held => {
                if !self.plan.start.is_empty() {
                    let _ = writeln!(
                        text,
                        "The `start` stem ({}): the seed and the host are `start`, so nothing was \
                         scaffolded for it; cover what they satisfy and leave the rest out, as \
                         the guardrails' table says.\n",
                        self.plan.start.join(", ")
                    );
                }
                if let Some(startup) = held {
                    let _ = writeln!(
                        text,
                        "`{}`: held, the startup scenarios an earlier build laid, run over the \
                         root package's compiled component through `{}`, `{}`, and the harness \
                         lines of `{}`; leave them as they stand and keep their tests passing.\n",
                        startup.tests.path,
                        startup.build_script.path,
                        startup.support.path,
                        startup.manifest.path
                    );
                }
            }
        }
        self.brief_rules(&mut text);
        self.brief_gate(&mut text);
        for relaid in &self.plan.relaid {
            let _ = writeln!(
                text,
                "{} (`{}`), stated under `start`, is laid under `crates/{}/`, the stem its route's \
                 resource names, since a stated route is its own stem's and never `start`'s.\n",
                relaid.id,
                relaid.route,
                crate_dir(&relaid.stem)
            );
        }
        let _ = writeln!(
            text,
            "The check: once your edits are in, run `{}` in `$WORKSPACE` and read what it \
             prints; repair what it reports through `edit_files` and run it again until it \
             passes. Where its last step alone fails because no nightly toolchain is installed, \
             the steps before it passed and the check is done.\n",
            self.check()
        );
        text.trim_end().to_owned()
    }

    // The wire each stem's inbound payload carries where it is no JSON,
    // unqualified where every stem of the build carries the one wire.
    fn brief_wires(&self, text: &mut String) {
        let stems: Vec<&str> = self.plan.stems.iter().map(Stem::name).collect();
        let shared = self.plan.shared_wire(stems.iter().copied());
        let mut by_wire: Vec<(Wire, Vec<&str>)> = Vec::new();
        for (stem, wire) in &self.plan.wires {
            match by_wire.iter_mut().find(|(seen, _)| seen == wire) {
                Some((_, stems)) => stems.push(stem),
                None => by_wire.push((*wire, vec![stem])),
            }
        }
        for (wire, stems) in by_wire {
            let (whose, there) = if shared == Some(wire) {
                (String::new(), "")
            } else {
                let crates: Vec<String> =
                    stems.iter().map(|stem| format!("`crates/{}/`", crate_dir(stem))).collect();
                (format!(" in {}", crates.join(" and ")), " there")
            };
            let _ = writeln!(
                text,
                "The design says the inbound stream's payload{whose} is {wire}: a consumer this \
                 build registers{there} goes through `.topic_with(topic::<NAME>, <handler>, \
                 decode)` over a `{decoder}` of the part that reads the payload through the \
                 format's `serde` reader{reader}, since `.topic(..)` decodes JSON and refuses \
                 every delivery of another format.\n",
                decoder = Wire::decoder("<Input>"),
                reader = wire.reader()
            );
        }
    }

    // The inbound stream the design lists for the build's requirements: the
    // stems the bullet holds to a registration and the recipe, and, for a
    // stem whose crate already registers a topic, that the stream is
    // consumed there. A stem whose scaffold lays a consumer registers
    // through it and is told nothing.
    fn brief_inbound(&self, text: &mut String) {
        let Some(inbound) = &self.plan.inbound else { return };
        let mut open = Vec::new();
        let mut consumed = Vec::new();
        for stem in &inbound.stems {
            let stem = stem.as_str();
            if self.consumes(stem) {
                continue;
            }
            if self.plan.consumed.contains(stem) {
                consumed.push(stem);
            } else {
                open.push(stem);
            }
        }
        if !open.is_empty() {
            let crates: Vec<String> =
                open.iter().map(|stem| format!("`crates/{}/`", crate_dir(stem))).collect();
            let _ = writeln!(
                text,
                "The design lists an inbound stream for this build's requirements \
                 (\"{lead}\"), so the stream is consumed by a registration in {crates}: the host \
                 runs a stem through its `handlers()` alone, and a stem registering no topic is \
                 never run. The trigger is the stream's deliveries \
                 setting off the requirements the bullet cites, never a route in its place, a \
                 `start` crate, or a requirement of the registration's own; {registration}, the \
                 constant spelling the topic the bullet names for the stream.\n",
                lead = inbound.lead,
                crates = crates.join(" or "),
                registration = registration(self.plan.shared_wire(open.iter().copied()))
            );
        }
        for stem in consumed {
            let _ = writeln!(
                text,
                "The inbound stream the design lists for this build's requirements (\"{lead}\") is consumed \
                 already by a registration in `crates/{dir}/src/`: register no second one, and \
                 reach its deliveries through the consumer that stands.\n",
                lead = inbound.lead,
                dir = crate_dir(stem)
            );
        }
    }

    // The rules every route obeys, where the build lays a handler and the
    // design or a `start` requirement speaks of them.
    fn brief_rules(&self, text: &mut String) {
        if !self.lays_handlers() || self.plan.rules.is_empty() {
            return;
        }
        text.push_str(
            "The rules every route obeys are this part's to apply: there is no `start` crate, so \
             a gate on the request or a mapping of failures to wire codes that the design or a \
             `start` requirement says `start` applies to this part's routes is written here. A gate is one \
             `pub fn` of the first stem that needs it, called at the top of each handler it \
             guards; a later stem depends on that crate (`<stem> = { path = \"../<stem>\" }` under \
             its `[dependencies]`) and calls it rather than writing its own. An error answers \
             the wire code the design's mapping spells, `Error::bad_request(\"<code>\", ..)` \
             over the macro, which spells the default; a status the host's `Error` lacks (`401`) \
             is the part's own error type, as the handlers reference shows under \"A status of \
             its own\". A refusal the specification codes is checked by the handler over \
             optional fields, since axum's own rejection answers `422`, or a plain `400`, for a \
             field that is missing or malformed.\n\n",
        );
        if !self.plan.rules.paragraphs.is_empty() {
            text.push_str("The design says of them:\n\n");
            for paragraph in &self.plan.rules.paragraphs {
                for line in paragraph.lines() {
                    let _ = writeln!(text, "> {line}");
                }
                text.push('\n');
            }
        }
        if !self.plan.exports.is_empty() {
            text.push_str(
                "Exported by the stems already in the tree, to call rather than write again:\n\n",
            );
            for export in &self.plan.exports {
                let _ = write!(
                    text,
                    "- `{}` (`{}:{}`): `{}`",
                    export.path, export.file, export.line, export.signature
                );
                if let Some(doc) = &export.doc {
                    let _ = write!(text, " — {doc}");
                }
                text.push('\n');
            }
            text.push('\n');
        }
    }

    // The gate the design's rules spell, where they spell one: for each stem
    // with a handler under its prefix, where the gate stands and that the
    // handlers call it as laid; for a build with no route under it, that
    // none applies.
    fn brief_gate(&self, text: &mut String) {
        let Some(gate) = &self.plan.gate else { return };
        let prefix = escape(&gate.prefix);
        let mut gated = false;
        for stem in &self.plan.stems {
            let Some(gating) = &stem.gating else { continue };
            gated = true;
            let calling = format!(
                "every handler of this build under `{prefix}` takes `headers: HeaderMap`, calls \
                 `{}(&headers).await?` before anything else, and answers \
                 `std::result::Result<_, {}>`, as laid; its tests send `AUTHORIZATION` from `let \
                 authorization = \"<authorization>\";`, which you fill with a credential the \
                 seeded settings accept",
                Gate::FN,
                Gate::ERROR
            );
            match &gating.source {
                gate::Source::Laid => {
                    let settings = gate.settings.as_ref().map_or_else(String::new, |settings| {
                        format!(
                            " and `{}` over {}, which `backends()` seeds in every test file \
                             under `{prefix}`",
                            settings.name,
                            setting_keys(settings)
                        )
                    });
                    let _ = writeln!(
                        text,
                        "The gate under `{prefix}` the design's rules spell is laid in `{}`: `pub \
                         async fn {}(headers: &HeaderMap) -> std::result::Result<(), {error}>` \
                         beside `{error}` (its `Unauthorized` answering `401 {{\"error\": \
                         \"{}\"}}`, its `Host` passing the host's error through){settings}. Fill \
                         the gate's marker, listed under the stem, with the rule as the design \
                         states it, `Err({error}::Unauthorized)` where the credential is missing \
                         or unknown, and {calling}. Write no second gate: a later stem imports \
                         this one.\n",
                        stem.module.path,
                        Gate::FN,
                        escape(&gate.code),
                        error = Gate::ERROR,
                    );
                }
                gate::Source::Held => {
                    let _ = writeln!(
                        text,
                        "The gate under `{prefix}` stands in `{}` from an earlier build, and \
                         {calling}. Write no second gate.\n",
                        gating.file
                    );
                }
                gate::Source::Imported { path, dependency } => {
                    let dependency = dependency.as_ref().map_or_else(String::new, |dependency| {
                        format!(", `{}` under its `[dependencies]`", dependency.line())
                    });
                    let _ = writeln!(
                        text,
                        "The gate under `{prefix}` is `{path}::{}` in `{}`, imported into `{}`{dependency}, and \
                         {calling}. Write no second gate.\n",
                        Gate::FN,
                        gating.file,
                        stem.module.path,
                    );
                }
                gate::Source::Named { path } => {
                    let _ = writeln!(
                        text,
                        "The tree already holds a function taking the request's headers, \
                         `{path}` in `{}`, outside the laid shape, so no gate was laid and the \
                         handlers of this build under `{prefix}` take no `HeaderMap` yet: give \
                         each `headers: HeaderMap` and call it before anything else, send \
                         `AUTHORIZATION` from each test under `{prefix}`, and write no second \
                         gate.\n",
                        gating.file
                    );
                }
            }
        }
        if !gated && self.lays_handlers() {
            let _ = writeln!(
                text,
                "The gate under `{prefix}` the design's rules spell guards none of this build's \
                 routes, so none is laid here and no handler of this build calls one.\n",
            );
        }
    }

    fn lays_handlers(&self) -> bool {
        self.plan.stems.iter().any(|stem| !stem.handlers.is_empty())
    }

    // Clippy over the workspace, since a change or a retirement can break a
    // stem the build lays nothing in; the tests of the stems it lays, or of
    // the workspace where it lays none.
    fn check(&self) -> String {
        let packages: Vec<String> =
            self.plan.stems.iter().map(|stem| format!("-p {}", stem.package())).collect();
        let tested =
            if packages.is_empty() { "--workspace".to_owned() } else { packages.join(" ") };
        format!(
            "cargo clippy --workspace --all-targets -- -D warnings && cargo test {tested} && \
             {CHECK}"
        )
    }

    // The passages the laid shapes, the roles, and the idioms select, each
    // quoted whole under its source and heading while the budget holds;
    // empty where none is selected or none fits.
    fn passages(&self, docs: &[Doc], budget: &mut Budget) -> String {
        let mut laid = BTreeSet::new();
        for stem in &self.plan.stems {
            if !stem.handlers.is_empty() {
                laid.insert(Laid::Routes);
            }
            if stem.handlers.iter().any(|handler| handler.status) {
                laid.insert(Laid::Status);
            }
            if !stem.consumers.is_empty() {
                laid.insert(Laid::Consumers);
            }
            if stem.settings.is_some() {
                laid.insert(Laid::Settings);
            }
            if stem.gating.as_ref().is_some_and(Gating::calls) {
                laid.insert(Laid::Gate);
            }
            if stem.tests.is_some() {
                laid.insert(Laid::Tests);
            }
        }
        if self.plan.startup.as_ref().is_some_and(Startup::lays_tests) {
            laid.insert(Laid::Tests);
        }
        let needs = Needs {
            laid,
            roles: &self.plan.roles,
            idioms: &self.plan.idioms,
        };
        let mut quoted = String::new();
        for passage in reference::passages(docs, &needs) {
            let body = if passage.is_code {
                render::fenced("rust", &passage.text)
            } else {
                format!("{}\n", passage.text)
            };
            let entry =
                format!("From `{}`, under \"{}\":\n\n{body}\n", passage.source, passage.heading);
            if !budget.fits(&entry) {
                break;
            }
            quoted.push_str(&entry);
        }
        if quoted.is_empty() {
            return String::new();
        }
        format!(
            "What the references spell for these shapes, quoted; `read_doc` answers the rest of \
             each document:\n\n{}",
            quoted.trim_end()
        )
    }
}

// How much of the turn the inlined texts may take: the brief's files first,
// the passages after them, a text past the budget named by its path alone.
struct Budget {
    left: u64,
}

impl Budget {
    // Whether `text` fits in what is left, taking it where it does.
    const fn fits(&mut self, text: &str) -> bool {
        let size = text.len() as u64;
        if size > self.left {
            return false;
        }
        self.left -= size;
        true
    }
}

// `a`, `a and b`, or `a, b, and c`.
fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

fn setting_keys(settings: &Settings) -> String {
    let keys: Vec<String> = settings.keys().map(|key| format!("`{key}`")).collect();
    listed(&keys)
}

const HELD: &str =
    "The tree already held it, so nothing was written over it; read it for what stands.";

impl Startup {
    // The suite a `start`-only build lays: its files, then its markers.
    fn brief(&self, start: &[String], budget: &mut Budget, text: &mut String) {
        let _ = writeln!(
            text,
            "The `start` stem ({}): the seed and the host are `start`, and no stem of the build \
             owns its requirements, so their scenarios are tests of the root package `{}`, run \
             over its own compiled component:\n",
            start.join(", "),
            self.package
        );
        let tests = &self.tests;
        let _ = write!(
            text,
            "- `{}`: {}. {}",
            tests.path,
            tests.origin(),
            if tests.extended {
                "Extended with one ignored test per scenario this build lays; fill each new test \
                 through `edit_files`, replacing the block listed below, and keep the earlier \
                 tests passing."
            } else if tests.held {
                "Every scenario of the build already has its test here; read it for what stands."
            } else {
                "The prelude and one ignored test per scenario, each booting the component; fill \
                 each test through `edit_files`, replacing the block listed below."
            }
        );
        let file = if tests.held { tests.text().to_owned() } else { self.render_tests() };
        let fenced = render::fenced("rust", &file);
        if budget.fits(&fenced) {
            let _ = write!(text, " Its text:\n\n{fenced}\n");
        } else {
            text.push_str(" Read it in the tree.\n");
        }
        let _ = writeln!(
            text,
            "- `{}`, `{}`: {}, the root component harness (`boot(backends)`); leave them as they \
             stand.",
            self.build_script.path,
            self.support.path,
            self.harness_origin()
        );
        let _ = writeln!(
            text,
            "- `{}`: the harness lines after `{}` {}; leave them as they stand.\n",
            self.manifest.path,
            ROOT_HARNESS_ANCHOR,
            self.manifest_origin()
        );
        text.push_str(
            "No stem crate and no route is laid, and `tests/routes.rs` and `tests/messaging.rs` \
             stay as they stand. Cover a requirement only where its tests, sent through the \
             component, show what it states; leave the rest out, as the guardrails' table \
             says.\n\n",
        );
        if self.scenarios.is_empty() {
            return;
        }
        text.push_str(
            "Markers, in fill order, each one `edit_files` edit whose `find` is the key quoted \
             beside it, alone, and whose `replace` is the whole text that takes the quoted \
             block's place, its lines indented as the block's are:\n\n",
        );
        for (count, test) in (1..).zip(&self.scenarios) {
            let _ = writeln!(
                text,
                "{count}. The test `{}` in `{}`, key `{}`: replace this block with the filled \
                 test, its `#[ignore = ..]` line gone: the arrangement over `backends()`, the \
                 request or delivery the scenario states sent to the booted component, and the \
                 assertions it states.\n\n{}",
                test.name,
                tests.path,
                test.marker,
                render::fenced("rust", &test.block(None))
            );
        }
    }
}

impl Stem {
    fn brief_files(&self, budget: &mut Budget, text: &mut String) {
        let _ = writeln!(text, "Stem `{}`:\n", self.name());
        let _ = writeln!(
            text,
            "- `{}`: {}{}. One `<crate>.workspace = true` line at the end of `[dependencies]` \
             for each crate your code uses beyond the {} it holds; a crate the root manifest \
             does not pin carries its version instead.",
            self.manifest.path,
            self.manifest.origin(),
            self.brief_dependencies(),
            self.brief_dependency_count()
        );
        let [build_script, guest, test_support] = self.harness.paths();
        let _ = writeln!(
            text,
            "- `{build_script}`, `{guest}`, `{test_support}`: {}, the stem's component harness \
             (`boot(backends)`); leave them as they stand.",
            self.harness.origin()
        );
        let mut entry_lines = vec![format!("`pub mod {};`", self.part)];
        if self.registers() {
            entry_lines.push(format!("`{}::handlers()`", self.part));
        }
        let _ = writeln!(
            text,
            "- `{}`: {}, {} {} its {}.",
            self.entry.path,
            self.entry.origin(),
            listed(&entry_lines),
            if self.entry.held { "added to" } else { "in" },
            if self.registers() { "lists" } else { "list" }
        );
        let _ = write!(
            text,
            "- `{}`: {}. {}",
            self.module.path,
            self.module.origin(),
            if self.module.extended {
                "Extended with this build's markers, listed below; fill them through \
                 `edit_files` and keep what the module already holds."
            } else if self.module.held {
                HELD
            } else {
                "Fill its markers, listed below, through `edit_files`."
            }
        );
        self.brief_text(Kind::Module, budget, text);
        match &self.tests {
            Some(tests) if tests.extended => {
                let _ = write!(
                    text,
                    "- `{}`: held, extended with one ignored test per scenario this build lays. \
                     Fill each new test through `edit_files`, replacing the block listed below, \
                     and keep the earlier tests passing.",
                    tests.path
                );
                self.brief_text(Kind::Tests, budget, text);
            }
            Some(tests) if tests.held => {
                let _ = write!(text, "- `{}`: held. {HELD}", tests.path);
                self.brief_text(Kind::Tests, budget, text);
            }
            Some(tests) => {
                let _ = write!(
                    text,
                    "- `{}`: scaffolded, the prelude and one ignored test per scenario, each \
                     sending the request or the delivery its requirement carries. Fill each \
                     test through `edit_files`, replacing the block listed below.",
                    tests.path
                );
                self.brief_text(Kind::Tests, budget, text);
            }
            None => {
                text.push_str("- No scenario states a test, so no test file was scaffolded.\n");
            }
        }
        self.brief_lines(text);
    }

    // The stem's `[dependencies]` lines beyond the fixed four, each with how
    // the manifest came to hold it and what for.
    fn brief_dependencies(&self) -> String {
        let lines = self.dependencies();
        if lines.is_empty() {
            return String::new();
        }
        let spelled: Vec<String> = lines
            .iter()
            .map(|line| {
                let placed = self
                    .lines
                    .iter()
                    .find(|held| held.path == self.manifest.path && held.text == *line);
                let how = match placed {
                    None => "among",
                    Some(laid) if laid.placement == Placement::Held => "already held among",
                    Some(_) => "added at the end of",
                };
                let purpose = if *line == render::dependency_line(TOPIC_DEPENDENCY) {
                    "the topic table's constants"
                } else if line.contains("path = ") {
                    "the gate it imports"
                } else {
                    "the gate's error type"
                };
                format!("`{line}` {how} its `[dependencies]` for {purpose}")
            })
            .collect();
        format!(", {}", listed(&spelled))
    }

    fn brief_dependency_count(&self) -> &str {
        match STEM_DEPENDENCIES.len() + self.dependencies().len() {
            4 => "four",
            5 => "five",
            6 => "six",
            7 => "seven",
            _ => "several",
        }
    }

    // The stem's lines in the root lists and the topic table, each spelled,
    // and the ones no anchor took.
    fn brief_lines(&self, text: &mut String) {
        let root: Vec<&Line> =
            self.lines.iter().filter(|line| !line.path.starts_with("crates/")).collect();
        let added = root.iter().any(|line| line.placement == Placement::Add);
        let spelled: Vec<String> = root
            .iter()
            .filter(|line| line.path != TOPICS)
            .map(|line| format!("`{}` in `{}`", line.text.trim(), line.path))
            .collect();
        let _ = writeln!(
            text,
            "- `Cargo.toml`, `{ENTRY}`: the stem's lines {}: {}.",
            if added { "added" } else { "already held" },
            spelled.join(", ")
        );
        for consumer in &self.consumers {
            let _ = writeln!(
                text,
                "- `{TOPICS}`: the constant `{}` for the topic `{}` {}: `pub const {}: &str = \
                 \"{}\";`.",
                consumer.constant,
                consumer.topic,
                if consumer.declared {
                    "already declared"
                } else {
                    "added at the end of the table"
                },
                consumer.constant,
                escape(&consumer.topic)
            );
        }
        for line in self.lines.iter().filter(|line| line.placement == Placement::Unanchored) {
            let _ = writeln!(
                text,
                "- `{}` holds no anchor for `{}`, so the line was not added: add it through \
                 `edit_files` where the layout's table says.",
                line.path,
                line.text.trim()
            );
        }
        for registration in &self.unanchored_registrations {
            let _ = writeln!(
                text,
                "- {registration} holds no chain anchor, so the registration was not added: \
                 register the handler in the router chain through `edit_files`."
            );
        }
        text.push('\n');
    }

    // The file's text under the budget, fenced after its line; its path
    // alone past it.
    fn brief_text(&self, kind: Kind, budget: &mut Budget, text: &mut String) {
        let Some(held) = self.text(kind) else {
            text.push('\n');
            return;
        };
        let fenced = render::fenced("rust", &held);
        if budget.fits(&fenced) {
            let _ = write!(text, " Its text:\n\n{fenced}\n");
        } else {
            text.push_str(" Read it in the tree.\n");
        }
    }

    fn brief_settings(&self, text: &mut String) {
        let Some(settings) = &self.settings else { return };
        let _ = writeln!(
            text,
            "The settings `{}` in `{}` read {}, as the requirements spell them: load them with \
             `{}::load().await?` where a body needs one, narrow each field from `String` to \
             the type its value parses as, drop a field the requirements spell for something other \
             than a setting, and give each key its value in place of `\"<value>\"` in the \
             tests' `backends()`.\n",
            settings.name,
            self.module.path,
            setting_keys(settings),
            settings.name
        );
    }

    fn brief_markers(&self, text: &mut String, wire: Option<Wire>) {
        self.brief_settings(text);
        if !self.module.laid() || self.tests.as_ref().is_some_and(|tests| !tests.laid()) {
            text.push_str(
                "The markers below are the ones a fresh scaffold writes; a held file holds \
                 whatever stands in it.\n\n",
            );
        }
        text.push_str(
            "Markers, in fill order, each one `edit_files` edit whose `find` is the key quoted \
             beside it, alone, and whose `replace` is the whole text that takes the quoted \
             block's place, its lines indented as the block's are:\n\n",
        );
        let mut count = 0;
        if let Some(gate) = self.laid_gate() {
            count += 1;
            self.brief_gate_marker(gate, count, text);
        }
        for handler in &self.handlers {
            count += 1;
            let _ = writeln!(
                text,
                "{count}. The handler `{}` of `{}` in `{}`, key `{}`: fill {} with the wire's \
                 fields, then replace this block with the body. {}{}{}\n\n{}",
                handler.name,
                handler.route,
                self.module.path,
                handler.marker,
                handler.filled(),
                handler.status_hint(),
                handler.params_hint(),
                handler.body_hint(),
                render::fenced("rust", &handler.stub())
            );
        }
        for consumer in &self.consumers {
            count += 1;
            let _ = writeln!(
                text,
                "{count}. The consumer `{}` of the topic `{}` in `{}`, key `{}`, registered in the \
                 part's `handlers()` under `topic::{}`: fill `{}` with the delivery's fields, \
                 then replace this block with the body. {}\n\n{}",
                consumer.name,
                consumer.topic,
                self.module.path,
                consumer.marker,
                consumer.constant,
                consumer.input,
                consumer.decoder_hint(wire),
                render::fenced("rust", &consumer.stub())
            );
        }
        for function in &self.functions {
            count += 1;
            let _ = writeln!(
                text,
                "{count}. The function `{}` in `{}`, key `{}`, since no contract fixes a route \
                 or a message for the requirement: replace this block with the function \
                 whole, the signature the behaviour needs over its body, or with the handler \
                 or consumer its scenarios call for.\n\n{}",
                function.name,
                self.module.path,
                function.marker,
                render::fenced("rust", &function.block())
            );
        }
        if let Some(tests) = &self.tests {
            for test in &self.scenarios {
                count += 1;
                let _ = writeln!(
                    text,
                    "{count}. The test `{}` in `{}`, key `{}`: replace this block with the filled \
                     test, its `#[ignore = ..]` line gone: the arrangement over `backends()`, \
                     the act as laid, and the assertions the scenario states.\n\n{}",
                    test.name,
                    tests.path,
                    test.marker,
                    render::fenced("rust", &test.block(Some(self)))
                );
            }
        }
        if count == 0 {
            text.push_str("None: the build lays no requirement under this stem.\n\n");
        }
    }

    // The gate's entry among the markers: its body to fill, its signature
    // to keep.
    fn brief_gate_marker(&self, gate: &Gate, count: usize, text: &mut String) {
        let loaded = gate.settings.as_ref().map_or_else(
            || "`omnia_sdk::config`".to_owned(),
            |settings| format!("`{}::load().await?`", settings.name),
        );
        let _ = writeln!(
            text,
            "{count}. The gate `{}` in `{}`, key `{}`: replace this block with the body, the rule \
             as the design states it over {loaded} and the request's headers, `Ok(())` for an \
             accepted credential and `Err({}::Unauthorized)` for a missing or unknown one; keep \
             the signature, which every handler under `{}` calls.\n\n{}",
            Gate::FN,
            self.module.path,
            gate.marker(),
            Gate::ERROR,
            escape(&gate.prefix),
            render::fenced("rust", &render::gate_stub(gate))
        );
    }
}

impl Consumer {
    fn decoder_hint(&self, wire: Option<Wire>) -> String {
        let (lead, reader) = wire.map_or_else(
            || ("Where the payload is not JSON,".to_owned(), String::new()),
            |wire| (format!("The design says the payload is {wire}, so"), wire.reader()),
        );
        format!(
            "{lead} register it through `.topic_with(topic::{}, {}, decode)` instead, over a `{}` \
             of the part{reader}.",
            self.constant,
            self.name,
            Wire::decoder(&self.input),
        )
    }
}

impl Handler {
    // Where the method carries a body the requirements state none of, that
    // no input was laid and where one goes if a scenario's wire needs it.
    fn body_hint(&self) -> String {
        if self.input.is_some() || !entry_point::carries_body(&self.route.method) {
            return String::new();
        }
        format!(
            " No input struct was laid, since no requirement or scenario of `{}` states a body, \
             and its tests send none: a bodiless `{}` takes no `Json` extractor, which would \
             refuse the request with `415`; where a scenario's wire does carry a body, add a \
             `#[derive(Debug, Deserialize)]` input struct and the `Json(input): Json<..>` \
             extractor, and send it from the test with `CONTENT_TYPE` set.",
            self.route, self.route.method
        )
    }

    fn filled(&self) -> String {
        self.input.as_ref().map_or_else(
            || format!("`{}`", self.output),
            |input| format!("`{input}` and `{}`", self.output),
        )
    }

    fn status_hint(&self) -> String {
        if self.status {
            format!(
                "Its `Ok` is a `(StatusCode, Json<{}>)` pair, since a scenario states a status: \
                 answer the status the outcome earns, `StatusCode::CREATED` for a creation, \
                 `StatusCode::SERVICE_UNAVAILABLE` where a probe found its store down; an error \
                 status, a `404`, is the error the errors passage maps to it.",
                self.output
            )
        } else {
            format!(
                "Its `Ok` is answered `200` as JSON; for another status, change the return type \
                 to `Result<(StatusCode, Json<{}>)>` and answer the pair, as the handlers \
                 reference shows.",
                self.output
            )
        }
    }

    fn params_hint(&self) -> String {
        if self.params.is_empty() {
            return String::new();
        }
        " Each path parameter is extracted as a `String`; where the design keys it as an \
         integer, extract it typed, `Path<i64>`, and let axum answer `400` for a malformed one."
            .to_owned()
    }
}
