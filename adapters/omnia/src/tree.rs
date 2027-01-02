//! Holds the lent tree to the layout's rules before a report or verdict is accepted.

mod inputs;
mod lists;
mod misses;
mod process;
mod settings;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use emery_sdk::spec::Specification;
use emery_sdk::target::Report;
use emery_sdk::{Error, Standing, standing};
use omnia_template::Manifest;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, ExprLit, ItemFn, Lit, LitStr, Local, Macro, Pat, Token};

use self::inputs::Inputs;
use crate::layout::{self, StemCrate, Toml, TopicTable};
use crate::scaffold::{Gate, Scaffold, Wire, registration};
use crate::syntax::{self, Mentions, TodoMarker, Unparsed, path_ends};

const MAX_DIFF_LINES: usize = 24;
const REFUSALS: &[&str] = &["bad_request", "not_found", "conflict", "server_error", "bad_gateway"];

// Parsed Rust files and stem manifests of a workspace, leaving `start` crates to `simulated_process`.
pub struct Tree<'a> {
    root: &'a Path,
    crates: Vec<String>,
    manifests: BTreeMap<String, String>,
    modules: Vec<Module>,
    tests: Vec<Module>,
    lists: Vec<Module>,
}

impl<'a> Tree<'a> {
    pub fn read(root: &'a Path) -> Result<Self, Error> {
        let crates = layout::crates(root)?;
        let mut manifests = BTreeMap::new();
        let mut modules = Vec::new();
        let mut tests = Vec::new();
        for dir in &crates {
            let crate_dir = root.join("crates").join(dir);
            let manifest = crate_dir.join("Cargo.toml");
            if manifest.is_file() {
                manifests.insert(dir.clone(), layout::read(&manifest)?);
            }
            if layout::is_start_stem(dir) {
                continue;
            }
            for file in layout::sources(&crate_dir.join("src"))? {
                modules.push(Module::read(root, &file)?);
            }
            for file in layout::sources(&crate_dir.join("tests"))? {
                tests.push(Module::read(root, &file)?);
            }
        }
        if matches!(standing(root, layout::START_TESTS), Ok(Standing::File)) {
            tests.push(Module::read(root, &root.join(layout::START_TESTS))?);
        }
        let mut lists = Vec::new();
        let file = root.join(layout::ENTRY);
        if file.is_file() {
            lists.push(Module::read(root, &file)?);
        }
        Ok(Self {
            root,
            crates,
            manifests,
            modules,
            tests,
            lists,
        })
    }

    pub fn check_build(
        &self, scaffold: &Scaffold, report: &Report, standing: &Inputs,
        specification: &Specification,
    ) -> Result<Vec<String>, Error> {
        let mut findings = self.static_drift()?;
        findings.extend(self.split_stems(scaffold));
        findings.extend(self.strays(scaffold)?);
        findings.extend(self.markers_left(&report.covered));
        findings.extend(self.unfilled_gate(scaffold));
        findings.extend(self.untested_scenarios(scaffold, &report.covered));
        findings.extend(self.unregistered_handlers(scaffold));
        findings.extend(self.default_decoders(scaffold));
        findings.extend(self.unconsumed_streams(scaffold));
        findings.extend(self.refused_skips(scaffold));
        findings.extend(self.inputs().findings(standing, specification, scaffold));
        findings.extend(self.check_common()?);
        Ok(findings)
    }

    pub fn check_verify(&self) -> Result<Vec<String>, Error> {
        let mut findings = self.static_drift()?;
        findings.extend(self.check_common()?);
        Ok(findings)
    }

    fn check_common(&self) -> Result<Vec<String>, Error> {
        let mut findings = Vec::new();
        findings.extend(self.unparsed());
        findings.extend(self.manifest_drift()?);
        findings.extend(self.dangling_entries()?);
        findings.extend(self.simulated_process()?);
        findings.extend(self.stem_manifest_drift());
        findings.extend(self.unused_dependencies());
        findings.extend(self.unmerged_stems());
        findings.extend(self.undeclared_parts());
        findings.extend(self.unnamed_topics());
        findings.extend(self.unreached_publishers());
        findings.extend(self.empty_misses());
        findings.extend(self.response_wrappers());
        findings.extend(self.swallowed_rejections());
        findings.extend(self.format_settings());
        findings.extend(self.direct_settings());
        Ok(findings)
    }

    // Stem crates added by the turn that belong to none of the build's stems.
    fn foreign_crates<'s>(&'s self, scaffold: &'s Scaffold) -> impl Iterator<Item = &'s str> {
        self.stem_crates().filter(|dir| {
            !(scaffold.existing().contains(*dir)
                || scaffold.stems().any(|stem| layout::crate_dir(stem) == *dir))
        })
    }

    fn stem_crates(&self) -> impl Iterator<Item = &str> {
        self.crates.iter().map(String::as_str).filter(|dir| layout::is_stem_crate(dir))
    }

    fn stem_manifests(&self) -> impl Iterator<Item = (&str, &str)> {
        self.manifests
            .iter()
            .map(|(dir, text)| (dir.as_str(), text.as_str()))
            .filter(|(dir, _)| layout::is_stem_crate(dir))
    }

    fn split_stems(&self, scaffold: &Scaffold) -> Option<String> {
        let stems: Vec<&str> = scaffold.stems().collect();
        let mut lines = Vec::new();
        for dir in self.foreign_crates(scaffold) {
            let split = stems
                .iter()
                .find(|stem| stem.strip_prefix(dir).is_some_and(|rest| rest.starts_with('-')));
            lines.push(split.map_or_else(
                || {
                    format!(
                        "`crates/{dir}/` is written for `{dir}`, which is no stem of this build \
                         ({})",
                        stems.iter().map(|stem| format!("`{stem}`")).collect::<Vec<_>>().join(", ")
                    )
                },
                |stem| {
                    let target = StemCrate::from_stem(stem);
                    format!(
                        "`crates/{dir}/` is written for `{dir}`, the head of the stem `{stem}`, \
                         whose crate is `crates/{}/` (package `{}`, path `{}`)",
                        target.dir, target.package, target.ident
                    )
                },
            ));
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "a build writes new modules under the crates of its stems, and a stem is one \
             word and is never split at its hyphen into a crate and a part: write each module \
             under `crates/<stem>/src/<part>.rs` for the stem its requirements lead with, remove \
             every file under the other directory through `delete`, and drop its lines from the \
             root `Cargo.toml` through `edit_files`:\n{}",
            lines.join("\n")
        ))
    }

    // Skips foreign stem crates and `start` crates so `split_stems` and
    // `simulated_process` report them once, and a seed file put back, which
    // `static_drift` holds.
    fn strays(&self, scaffold: &Scaffold) -> Result<Option<String>, Error> {
        let own: Vec<String> = scaffold
            .stems()
            .map(layout::crate_dir)
            .chain(
                scaffold
                    .existing()
                    .iter()
                    .map(String::as_str)
                    .filter(|dir| layout::is_stem_crate(dir)),
            )
            .chain(self.foreign_crates(scaffold))
            .chain(self.crates.iter().map(String::as_str).filter(|dir| layout::is_start_stem(dir)))
            .map(|dir| format!("crates/{dir}/"))
            .collect();
        let lines: Vec<String> = layout::listing(self.root)?
            .difference(scaffold.listing())
            .filter(|path| path.as_str() != "Cargo.lock")
            .filter(|path| omnia_template::entry(path).is_none())
            .filter(|path| !own.iter().any(|dir| path.starts_with(dir.as_str())))
            .map(|path| format!("{path}: written beside the build's crates"))
            .collect();
        if lines.is_empty() {
            return Ok(None);
        }
        Ok(Some(format!(
            "a build lands in the stem crates and the lines it adds to the lists, and \
             nothing beside them: a file written elsewhere in the tree is a stray the engine \
             would seal; remove each through `delete`:\n{}",
            lines.join("\n")
        )))
    }

    // Reports files `syn` rejected, which later syntax checks skip.
    fn unparsed(&self) -> Option<String> {
        let lines: Vec<String> = self
            .files()
            .filter_map(|module| {
                let unparsed = module.parsed.as_ref().err()?;
                Some(format!("{}:{}: {}", module.path, unparsed.line, unparsed.message))
            })
            .collect();
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "a module that does not parse is read by no check and refused by the compiler; repair \
             its syntax through `edit_files`:\n{}",
            lines.join("\n")
        ))
    }

    fn markers_left(&self, covered: &[String]) -> Option<String> {
        let mut lines = Vec::new();
        for module in &self.modules {
            for marker in module.markers() {
                for id in marker.ids() {
                    if covered.iter().any(|item| item == id) {
                        lines.push(format!(
                            "{}:{}: {id} is covered and its marker stands",
                            module.path, marker.line
                        ));
                    }
                }
            }
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "a covered requirement is implemented, so no marker of its stands: fill each \
             `todo!(\"REQ-..\")` the adapter scaffolded for a covered requirement through \
             `edit_files` — a handler's body in place of its `let _ = ..;` borrow and the \
             marker, a function's body — or leave the requirement out of `covered`:\n{}",
            lines.join("\n")
        ))
    }

    // The gate's `todo!` names no requirement id, so `markers_left` ignores it.
    fn unfilled_gate(&self, scaffold: &Scaffold) -> Option<String> {
        let gatekeeper = scaffold.gatekeeper()?;
        let filled = gatekeeper.callers.iter().any(|caller| {
            self.module(caller.path)
                .and_then(|module| module.fn_item(caller.handler))
                .is_some_and(|item| !syntax::holds_marker(&item.block))
        });
        if !filled {
            return None;
        }
        let gate = self.module(gatekeeper.file)?.fn_item(Gate::FN)?;
        if !syntax::holds_todo(&gate.block) {
            return None;
        }
        let line = syntax::line(gate.sig.fn_token.span);
        Some(format!(
            "a handler under the gate's prefix is filled while the gate it calls first is \
             still the scaffold's stub, so every request to it would panic at the gate: fill \
             `{}` in `{}` through `edit_files` under its marker key, `{}: the gate under \
             <prefix>`, with the rule the design states — the credential read from the \
             headers, checked against the gate's settings, `Ok(())` where it is accepted and \
             `Err({}::Unauthorized)` where it is missing or unknown:\n{}:{line}: `{}` holds \
             its `todo!` while a handler calling it is filled",
            Gate::FN,
            gatekeeper.file,
            Gate::FN,
            Gate::ERROR,
            gatekeeper.file,
            Gate::FN
        ))
    }

    fn untested_scenarios(&self, scaffold: &Scaffold, covered: &[String]) -> Option<String> {
        let mut lines = Vec::new();
        let mut seeded = BTreeSet::new();
        for expected in scaffold
            .expected_tests()
            .filter(|expected| covered.iter().any(|item| item == expected.id))
        {
            let test = match self.module(expected.path) {
                Some(module) => {
                    let Some(file) = module.file() else { continue };
                    if seeded.insert(expected.path) {
                        for placeholder in backends_placeholders(file) {
                            lines.push(format!(
                                "{}:{}: {} is covered and `backends()` seeds the placeholder \
                                 `\"{}\"`",
                                expected.path, placeholder.line, expected.id, placeholder.value
                            ));
                        }
                    }
                    test_of(file, expected.test)
                }
                None => None,
            };
            let Some(found) = test else {
                lines.push(format!(
                    "{}: {} is covered and its scenario {} has no test `{}`",
                    expected.path, expected.id, expected.scenario, expected.test
                ));
                continue;
            };
            if !found.attributed {
                lines.push(format!(
                    "{}:{}: {} is covered and the test `{}` of its scenario {} carries no \
                     `#[tokio::test]`",
                    expected.path, found.line, expected.id, expected.test, expected.scenario
                ));
            }
            if found.ignored {
                lines.push(format!(
                    "{}:{}: {} is covered and the test `{}` of its scenario {} is ignored",
                    expected.path, found.line, expected.id, expected.test, expected.scenario
                ));
            }
            if let Some(line) = found.marker {
                lines.push(format!(
                    "{}:{line}: {} is covered and the test `{}` of its scenario {} holds its \
                     marker",
                    expected.path, expected.id, expected.test, expected.scenario
                ));
            }
            if !found.ignored {
                for placeholder in &found.placeholders {
                    lines.push(format!(
                        "{}:{}: {} is covered and the test `{}` of its scenario {} leaves \
                         the placeholder `\"{}\"` unfilled",
                        expected.path,
                        placeholder.line,
                        expected.id,
                        expected.test,
                        expected.scenario,
                        placeholder.value
                    ));
                }
            }
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "a covered requirement's scenarios are tests that run and pass: each scenario of a \
             covered requirement is the `#[tokio::test]` the adapter scaffolded for it in the \
             part's test file, filled, its `#[tokio::test]` line kept, its `#[ignore = ..]` \
             line removed, any `\"<param>\"` path-parameter placeholder replaced with a \
             concrete value, since a function without the attribute is no test and `<` in a \
             request path panics with `InvalidUriChar`, and each `\"<value>\"` the file's \
             `backends()` seeds a setting with replaced with the value the scenarios run \
             under; fill each through `edit_files`, or leave the requirement out of \
             `covered`:\n{}",
            lines.join("\n")
        ))
    }

    fn parts_of(&self, scaffold: &Scaffold) -> impl Iterator<Item = &Module> {
        let prefixes: Vec<String> = scaffold
            .stems()
            .map(|stem| format!("crates/{}/src/", layout::crate_dir(stem)))
            .collect();
        self.modules
            .iter()
            .filter(move |module| prefixes.iter().any(|prefix| module.part_under(prefix).is_some()))
    }

    fn unregistered_handlers(&self, scaffold: &Scaffold) -> Option<String> {
        let mut lines = Vec::new();
        for module in self.parts_of(scaffold) {
            let Some(file) = module.file() else { continue };
            for handler in syntax::unregistered_handlers(file) {
                lines.push(format!(
                    "{}:{}: handler `{}` is registered by no call of `handlers()`",
                    module.path, handler.line, handler.name
                ));
            }
        }
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        Some(format!(
            "every `pub(crate) async fn` handler in a part is registered in its `handlers()` \
             chain, `.route(PATH, get(handler))` for a route and `.topic(topic::NAME, handler)` \
             for a topic, since an unregistered handler is dead code the router never reaches: \
             register each handler named in `handlers()` through `edit_files`:\n{}",
            lines.join("\n")
        ))
    }

    // Each stem is held to its own wire, so one stem's format never moves
    // another stem's JSON consumer off the SDK's decoder.
    fn default_decoders(&self, scaffold: &Scaffold) -> Option<String> {
        let mut lines = Vec::new();
        let mut wired = Vec::new();
        for stem in scaffold.stems() {
            let Some(wire) = scaffold.wire(stem) else { continue };
            let prefix = format!("crates/{}/src/", layout::crate_dir(stem));
            for module in self.modules.iter().filter(|module| module.part_under(&prefix).is_some())
            {
                let Some(file) = module.file() else { continue };
                for number in syntax::json_registrations(file) {
                    lines.push(format!(
                        "{}:{number}: `{}` decodes the delivery as JSON, and the design says the \
                         inbound stream carries {wire}",
                        module.path,
                        module.line(number)
                    ));
                    wired.push(stem);
                }
            }
        }
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        let (carries, reader) = scaffold.shared_wire(wired).map_or_else(
            || ("the format each line names".to_owned(), String::new()),
            |wire| (wire.to_string(), wire.reader()),
        );
        Some(format!(
            "`.topic(topic::<NAME>, <handler>)` registers the SDK's decoder, which reads each \
             delivery as JSON and refuses a payload of any other format as malformed; the \
             design says this build's inbound stream carries {carries}, so register the consumer \
             through `.topic_with(topic::<NAME>, <handler>, decode)` over a `{decoder}` of the \
             part that reads the payload through the format's `serde` reader{reader}, as the \
             translation's consumed-message row spells it, through `edit_files`:\n{lines}",
            decoder = Wire::decoder("<Input>"),
            lines = lines.join("\n")
        ))
    }

    // Checked across each held stem's whole crate, since an earlier build
    // may already register the topic.
    fn unconsumed_streams(&self, scaffold: &Scaffold) -> Option<String> {
        let inbound = scaffold.inbound()?;
        let mut lines = Vec::new();
        let mut open = Vec::new();
        for stem in &inbound.stems {
            let prefix = format!("crates/{}/src/", layout::crate_dir(stem));
            let own: Vec<&Module> =
                self.modules.iter().filter(|module| module.path.starts_with(&prefix)).collect();
            let consumes =
                own.iter().any(|module| module.file().is_some_and(syntax::registers_topic));
            if consumes {
                continue;
            }
            let entry = format!("{prefix}lib.rs");
            let number = own
                .iter()
                .copied()
                .find(|module| module.path == entry)
                .and_then(Module::file)
                .and_then(syntax::handlers_from)
                .unwrap_or(1);
            open.push(stem.as_str());
            lines.push(format!(
                "{entry}:{number}: `Handlers::from([..])` lists no part consuming the inbound \
                 stream the design lists (\"{}\")",
                inbound.lead
            ));
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "the host runs a stem through its `handlers()` alone, so the inbound stream the \
             design lists for this build's requirements is consumed by a registration in one of \
             these stems: the trigger is the stream's deliveries setting off the requirements its bullet cites, \
             never a route in its place, a `start` crate, or a requirement of the registration's \
             own; {}:\n{}",
            registration(scaffold.shared_wire(open)),
            lines.join("\n")
        ))
    }

    fn stem_manifest_drift(&self) -> Option<String> {
        let mut files = Vec::new();
        for (dir, manifest) in self.stem_manifests() {
            let expected = StemCrate::from_dir(dir).manifest_header();
            let expected_lines: Vec<&str> = expected.lines().collect();
            let actual_lines = Toml::lines_outside_dependencies(manifest);
            let lines = diff_lines(&expected_lines, &actual_lines);
            if !lines.is_empty() {
                files.push(format!("`crates/{dir}/Cargo.toml`:\n{}", lines.join("\n")));
            }
        }
        if files.is_empty() {
            return None;
        }
        Some(format!(
            "a stem's manifest changes only inside `[dependencies]`: `[package]`, `[lints]` with \
             `workspace = true`, `[[example]]`, `[build-dependencies]`, and \
             `[target.'cfg(not(target_arch = \"wasm32\"))'.dev-dependencies]` stand as the \
             adapter scaffolded them, so put the `-` lines back and drop the `+` lines through \
             `edit_files`; a crate a test alone needs (`http`, `jiff`, `uuid`) is never an extra \
             dev-dependency but one `<crate>.workspace = true` line at the end of \
             `[dependencies]`, so a `+` line of that shape moves there rather than being \
             dropped:\n{}",
            files.join("\n")
        ))
    }

    fn static_drift(&self) -> Result<Vec<String>, Error> {
        let drift = omnia_template::drift(self.root).map_err(|err| layout::refusal(&err))?;
        let mut findings = Vec::new();
        for file in drift.files() {
            let finding = if self.lacks(file.path) {
                format!(
                    "`{}` is a static file of the template the tree lacks; write it whole through \
                     `write_files`, as the template spells it:\n{}",
                    file.path,
                    layout::template(file.path)?
                )
            } else if file.lines.len() > MAX_DIFF_LINES {
                format!(
                    "`{}` is a static file of the template and differs from it in {} lines; write \
                     it whole through `write_files`, as the template spells it:\n{}",
                    file.path,
                    file.lines.len(),
                    layout::template(file.path)?
                )
            } else {
                format!(
                    "`{}` is a static file of the template and differs from how the template \
                     spells it; put the `-` lines back and drop the `+` lines through \
                     `edit_files`:\n{}",
                    file.path,
                    file.lines.join("\n")
                )
            };
            findings.push(finding);
        }
        Ok(findings)
    }

    fn manifest_drift(&self) -> Result<Option<String>, Error> {
        let drift = Manifest::new(self.root).drift().map_err(|err| layout::refusal(&err))?;
        let harness = self.root_harness()?;
        match harness {
            Harness::Absent if drift.is_empty() => return Ok(None),
            Harness::Whole if root_harness_alone(&drift) => return Ok(None),
            _ => {}
        }
        if self.lacks(Manifest::PATH) {
            return Ok(Some(format!(
                "the tree lacks the root `{}`; write it whole through `write_files` as the \
                 template spells it, then add each stem's line to its list:\n{}",
                Manifest::PATH,
                layout::template(Manifest::PATH)?
            )));
        }
        // the startup suite needs its harness, whatever else the manifest holds
        let harness_lines = format!(
            "`{}` stands, so its harness lines stand too, whole and right after `{}`, as the \
             adapter laid them; keep them, or put them back where they differ:\n{}\n{}",
            layout::START_TESTS,
            layout::ROOT_HARNESS_ANCHOR,
            layout::ROOT_HARNESS_ANCHOR,
            layout::ROOT_HARNESS
        );
        if drift.is_empty() {
            return Ok(Some(format!(
                "the root `{}` lacks the startup suite's harness lines: {harness_lines}",
                Manifest::PATH
            )));
        }
        let restore = if harness == Harness::Absent {
            String::new()
        } else {
            format!(", except that {harness_lines}\n")
        };
        Ok(Some(format!(
            "the root `{}` changed outside its stem list; the pins, the lints, the `host` feature, \
             and the target tables stand as the template spells them, so put the `-` lines back \
             and drop the `+` lines through `edit_files`{restore}:\n{drift}",
            Manifest::PATH,
        )))
    }

    // Whether the tree holds the startup suite and, where it does, whether
    // the root manifest holds its harness lines whole where the adapter lays
    // them.
    fn root_harness(&self) -> Result<Harness, Error> {
        if self.lacks(Manifest::PATH)
            || !matches!(standing(self.root, layout::START_TESTS), Ok(Standing::File))
        {
            return Ok(Harness::Absent);
        }
        let manifest = layout::read(&self.root.join(Manifest::PATH))?;
        Ok(if layout::holds_root_harness(&manifest) { Harness::Whole } else { Harness::Broken })
    }

    fn lacks(&self, path: &str) -> bool {
        matches!(
            fs::symlink_metadata(self.root.join(path)),
            Err(err) if err.kind() == ErrorKind::NotFound
        )
    }

    fn files(&self) -> impl Iterator<Item = &Module> {
        self.modules.iter().chain(&self.tests).chain(&self.lists)
    }

    fn module(&self, path: &str) -> Option<&Module> {
        self.files().find(|module| module.path == path)
    }

    fn topics(&self) -> TopicTable {
        self.module(layout::TOPICS).and_then(Module::file).map_or_default(TopicTable::of)
    }
}

struct Module {
    path: String,
    text: String,
    parsed: Result<syn::File, Unparsed>,
    mentions: Mentions,
}

impl Module {
    fn read(root: &Path, file: &Path) -> Result<Self, Error> {
        let path = layout::relative(root, file);
        let text = layout::read(file)?;
        let parsed = syntax::parse(&text);
        let mentions = parsed.as_ref().ok().map_or_default(Mentions::of);
        Ok(Self {
            path,
            text,
            parsed,
            mentions,
        })
    }

    fn is_common(&self) -> bool {
        self.path.starts_with("crates/common/")
    }

    fn file(&self) -> Option<&syn::File> {
        self.parsed.as_ref().ok()
    }

    // 1-based source line, trimmed and without any trailing comma.
    fn line(&self, number: usize) -> &str {
        number
            .checked_sub(1)
            .and_then(|index| self.text.lines().nth(index))
            .unwrap_or_default()
            .trim()
            .trim_end_matches(',')
    }

    fn markers(&self) -> Vec<TodoMarker> {
        let mut markers = Markers::default();
        if let Some(file) = self.file() {
            markers.visit_file(file);
        }
        markers.0
    }

    fn fn_item(&self, name: &str) -> Option<&ItemFn> {
        syntax::fn_item(self.file()?, name)
    }
}

#[derive(Default)]
struct Markers(Vec<TodoMarker>);

impl<'ast> Visit<'ast> for Markers {
    fn visit_macro(&mut self, mac: &'ast Macro) {
        self.0.extend(syntax::todo_marker(mac));
        visit::visit_macro(self, mac);
    }
}

// The startup suite's harness in the root manifest: no suite, or the suite
// with its harness lines whole where the adapter lays them, or otherwise.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Harness {
    Absent,
    Whole,
    Broken,
}

// Whether the root manifest's whole drift is the harness lines added, each
// once: nothing of the template's removed and no other line added. Where the
// blank line among them falls in the diff varies, so the lines are compared
// as a set with their counts; where they stand is `holds_root_harness`'s.
fn root_harness_alone(drift: &omnia_template::Drift) -> bool {
    let [drifted] = drift.files() else { return false };
    let mut added: Vec<&str> = Vec::with_capacity(drifted.lines.len());
    for line in &drifted.lines {
        let Some(line) = line.strip_prefix("+ ") else { return false };
        added.push(line);
    }
    let mut harness: Vec<&str> = layout::ROOT_HARNESS.lines().collect();
    added.sort_unstable();
    harness.sort_unstable();
    drifted.path == Manifest::PATH && added == harness
}

struct Placeholder {
    line: usize,
    value: String,
}

// `<placeholder>` string literals inside top-level `fn backends`.
fn backends_placeholders(file: &syn::File) -> Vec<Placeholder> {
    #[derive(Default)]
    struct Seeds(Vec<Placeholder>);

    impl<'ast> Visit<'ast> for Seeds {
        fn visit_lit_str(&mut self, node: &'ast LitStr) {
            let value = node.value();
            if is_placeholder(&value) {
                self.0.push(Placeholder {
                    line: syntax::line(node.span()),
                    value,
                });
            }
        }
    }

    let mut seeds = Seeds::default();
    for block in syntax::fn_blocks(file, "backends") {
        seeds.visit_block(block);
    }
    seeds.0
}

fn is_placeholder(value: &str) -> bool {
    let Some(inner) = value.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')) else {
        return false;
    };
    !inner.is_empty()
        && inner.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

// Searches nested inline modules too, without descending into the matched test's body.
pub fn test_of(file: &syn::File, name: &str) -> Option<ScenarioTest> {
    struct Test<'n, 'ast> {
        name: &'n str,
        found: Option<&'ast ItemFn>,
    }

    impl<'ast> Visit<'ast> for Test<'_, 'ast> {
        fn visit_item_fn(&mut self, node: &'ast ItemFn) {
            if self.found.is_some() {
                return;
            }
            if node.sig.ident == self.name {
                self.found = Some(node);
            } else {
                visit::visit_item_fn(self, node);
            }
        }
    }

    let mut test = Test { name, found: None };
    test.visit_file(file);
    let item = test.found?;
    let mut markers = Markers::default();
    markers.visit_block(&item.block);
    let mut placeholders = Placeholders::default();
    placeholders.visit_block(&item.block);
    Some(ScenarioTest {
        line: syntax::line(item.sig.fn_token.span),
        attributed: item
            .attrs
            .iter()
            .any(|attr| attr.path().segments.last().is_some_and(|segment| segment.ident == "test")),
        ignored: item.attrs.iter().any(|attr| attr.path().is_ident("ignore")),
        marker: markers.0.first().map(|marker| marker.line),
        placeholders: placeholders.0,
    })
}

// How many functions anywhere in `file`, nested modules and bodies included,
// are named `name`.
pub fn fns_named(file: &syn::File, name: &str) -> usize {
    struct Named<'n> {
        name: &'n str,
        count: usize,
    }

    impl<'ast> Visit<'ast> for Named<'_> {
        fn visit_item_fn(&mut self, node: &'ast ItemFn) {
            if node.sig.ident == self.name {
                self.count += 1;
            }
            visit::visit_item_fn(self, node);
        }

        fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
            if node.sig.ident == self.name {
                self.count += 1;
            }
            visit::visit_impl_item_fn(self, node);
        }
    }

    let mut named = Named { name, count: 0 };
    named.visit_file(file);
    named.count
}

pub struct ScenarioTest {
    line: usize,
    // Carries `#[tokio::test]` or `#[test]`.
    pub attributed: bool,
    pub ignored: bool,
    marker: Option<usize>,
    placeholders: Vec<Placeholder>,
}

#[derive(Default)]
struct Placeholders(Vec<Placeholder>);

impl<'ast> Visit<'ast> for Placeholders {
    fn visit_local(&mut self, node: &'ast Local) {
        if let Some(init) = &node.init
            && let Expr::Lit(ExprLit {
                lit: Lit::Str(lit), ..
            }) = &*init.expr
        {
            let value = lit.value();
            if is_placeholder(&value) {
                self.0.push(Placeholder {
                    line: syntax::line(lit.span()),
                    value,
                });
            }
        }
        visit::visit_local(self, node);
    }
}

fn diff_lines(expected: &[&str], actual: &[&str]) -> Vec<String> {
    let (n, m) = (expected.len(), actual.len());
    let mut common = vec![vec![0_usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[i][j] = if expected[i] == actual[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }

    let mut drift = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if expected[i] == actual[j] {
            i += 1;
            j += 1;
        } else if common[i + 1][j] >= common[i][j + 1] {
            drift.push(format!("- {}", expected[i]));
            i += 1;
        } else {
            drift.push(format!("+ {}", actual[j]));
            j += 1;
        }
    }
    drift.extend(expected[i..].iter().map(|line| format!("- {line}")));
    drift.extend(actual[j..].iter().map(|line| format!("+ {line}")));
    drift
}

// Whether `pat` leads with the tuple struct `name`: `Ok(..)`, `Some(..) | None`.
fn pat_leads(pat: &Pat, name: &str) -> bool {
    match pat {
        Pat::TupleStruct(tuple) => path_ends(&tuple.path, &[name]),
        Pat::Or(or) => or.cases.first().is_some_and(|case| pat_leads(case, name)),
        Pat::Paren(paren) => pat_leads(&paren.pat, name),
        Pat::Guard(guard) => pat_leads(&guard.pat, name),
        _ => false,
    }
}

fn derives(attrs: &[Attribute], name: &str) -> bool {
    attrs.iter().filter(|attr| attr.path().is_ident("derive")).any(|attr| {
        attr.parse_args_with(Punctuated::<syn::Path, Token![,]>::parse_terminated)
            .is_ok_and(|paths| paths.iter().any(|path| path_ends(path, &[name])))
    })
}
