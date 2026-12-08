//! Holds root and stem list files, manifests, entries, and topic constants to the workspace.

use emery_sdk::Error;
use omnia_template::Manifest;

use super::{Module, Tree};
use crate::layout::{self, StemCrate, Toml};
use crate::scaffold::registration;
use crate::syntax::{self, ItemHead};

impl Tree<'_> {
    // Path entries match the template by shape alone, so a deleted crate's entry is not drift.
    pub fn dangling_entries(&self) -> Result<Option<String>, Error> {
        let file = self.root.join(Manifest::PATH);
        if !file.is_file() {
            return Ok(None);
        }
        let manifest = layout::read(&file)?;
        let lines: Vec<String> = Toml::read(&manifest)
            .path_entries()
            .filter(|entry| !self.root.join("crates").join(entry.dir).join("Cargo.toml").is_file())
            .map(|entry| {
                format!(
                    "{}:{}: `{}` names `crates/{}`, which the tree lacks",
                    Manifest::PATH,
                    entry.line,
                    entry.stem,
                    entry.dir
                )
            })
            .collect();
        if lines.is_empty() {
            return Ok(None);
        }
        Ok(Some(format!(
            "the root manifest's stem list names a crate the tree holds for each stem, and no \
             other: an entry whose `crates/<dir>/Cargo.toml` is missing wires nothing and stands \
             by its shape alone; remove it through `edit_files`:\n{}",
            lines.join("\n")
        )))
    }

    pub fn unused_dependencies(&self) -> Option<String> {
        let mut lines = Vec::new();
        for (stem, manifest) in self.stem_manifests() {
            let code: Vec<&Module> = self.stem_files(stem).collect();
            for (number, name) in Toml::read(manifest).dependencies() {
                let ident = name.replace('-', "_");
                if layout::STEM_DEPENDENCIES.contains(&name)
                    || code.iter().any(|module| module.mentions.contains(&ident))
                {
                    continue;
                }
                lines.push(format!(
                    "crates/{stem}/Cargo.toml:{number}: dependency `{name}` is used by no file of \
                     `crates/{stem}/`"
                ));
            }
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "a stem's manifest names the crates its files use and nothing more, since a \
             dependency no module or test spells is compiled for nothing and hides the use the \
             build meant to write: use the crate where the build meant to, or remove its line \
             through `edit_files`:\n{}",
            lines.join("\n")
        ))
    }

    // Excludes `tests/support/mod.rs`, whose imports come from `[dev-dependencies]`.
    fn stem_files<'s>(&'s self, stem: &str) -> impl Iterator<Item = &'s Module> {
        let prefix = format!("crates/{stem}/");
        let support = format!("crates/{stem}/tests/support/mod.rs");
        self.modules
            .iter()
            .chain(&self.tests)
            .filter(move |module| module.path.starts_with(&prefix) && module.path != support)
    }

    pub fn unmerged_stems(&self) -> Option<String> {
        let mut lines = Vec::new();
        for module in &self.modules {
            let Some(stem) = module.entry_stem() else { continue };
            let ident = StemCrate::from_dir(stem).ident;
            if let Some(number) = module.exposes("handlers")
                && !self.list_names(layout::ENTRY, &[&ident, "handlers"])
            {
                lines.push(format!(
                    "{}:{number}: `{ident}::handlers()` is listed by no entry of `{}`",
                    module.path,
                    layout::ENTRY
                ));
            }
        }
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        Some(format!(
            "a stem's `handlers()` is reached through the root list alone, and a stem the list \
             never merges compiles clean and serves nothing: add `<stem>::handlers(),` to the \
             `Handlers::from([..])` array of `router()` in `{}` through `edit_files`:\n{}",
            layout::ENTRY,
            lines.join("\n")
        ))
    }

    fn list_names(&self, path: &str, tail: &[&str]) -> bool {
        self.module(path).is_some_and(|list| list.mentions.path_ends(tail))
    }

    // Verify runs without a scaffold, where shell moves or deletes can leave a
    // part undeclared or folded into `lib.rs`.
    pub fn undeclared_parts(&self) -> Option<String> {
        let mut lines = Vec::new();
        for entry in &self.modules {
            let Some(stem) = entry.entry_stem() else { continue };
            let Some(file) = entry.file() else { continue };
            let declared = syntax::mods(file);
            let prefix = format!("crates/{stem}/src/");
            for module in &self.modules {
                let Some(part) = module.part_under(&prefix) else { continue };
                if !declared.iter().any(|name| name == part) {
                    lines.push(format!(
                        "{}: declared by no `pub mod {part};` line of `{}`",
                        module.path, entry.path
                    ));
                }
            }
            if entry.exposes("handlers").is_none() {
                continue;
            }
            for item in entry.own_items() {
                lines.push(format!(
                    "{}:{}: `{}` stands in the entry, which composes its parts and holds \
                     nothing of its own",
                    entry.path, item.line, item.head
                ));
            }
        }
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        Some(format!(
            "a stem's entry declares its parts and holds nothing of its own: every \
             `crates/<stem>/src/<part>.rs` is listed by a `pub mod <part>;` line of \
             `crates/<stem>/src/lib.rs`, since a module nothing declares is compiled by nothing \
             and serves nothing, and a handler, a type, or a constant in the entry is a part's, \
             folded in where its file was; add each missing line among the entry's `pub mod` \
             lines through `edit_files`, and put each item back in its part, \
             `crates/<stem>/src/<part>.rs`, declared by its `pub mod` line and named in the \
             entry's `handlers()` array, through `write_files` and `edit_files`:\n{}",
            lines.join("\n")
        ))
    }

    pub fn unnamed_topics(&self) -> Option<String> {
        let mut lines = Vec::new();
        for constant in &self.topics().constants {
            let named = self
                .modules
                .iter()
                .any(|module| !module.is_common() && module.mentions.contains(&constant.name));
            if !named {
                lines.push(format!(
                    "{}:{}: topic `{}` is named by no module",
                    layout::TOPICS,
                    constant.line,
                    constant.name
                ));
            }
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "a topic of the shared table is named by no module, so nothing publishes or \
             consumes it: a constant is added by the build whose part publishes or consumes the \
             topic, as `topic::<NAME>` in the part's `.topic(..)` registration or its \
             `messaging::default().await?.send(..)` call, so name each topic in the part that \
             publishes or consumes it, or remove its constant and its doc comment through \
             `edit_files`:\n{}",
            lines.join("\n")
        ))
    }

    // Root `src/lib.rs` lists every stem unconditionally, so reachability is
    // checked at the stem's own `handlers()` or cross-stem calls.
    pub fn unreached_publishers(&self) -> Option<String> {
        let mut lines = Vec::new();
        for stem in self.stem_crates() {
            let prefix = format!("crates/{stem}/");
            let (own, others): (Vec<&Module>, Vec<&Module>) =
                self.modules.iter().partition(|module| module.path.starts_with(&prefix));
            let registers =
                own.iter().any(|module| module.entry_stem() == Some(stem) && module.registers());
            let ident = StemCrate::from_dir(stem).ident;
            let reached = others
                .iter()
                .any(|module| !module.is_common() && module.mentions.path_leads(&ident));
            if registers || reached {
                continue;
            }
            for module in own {
                if let Some(publish) = module.publishes() {
                    lines.push(format!(
                        "{}:{}: `messaging::{}` in a stem no route or topic reaches",
                        module.path, publish.line, publish.name
                    ));
                }
            }
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "the host runs a stem through its `handlers()` alone, so a part that publishes in a \
             stem no route or topic reaches, and no other stem calls, is never run: the trigger \
             is the inbound stream the design's `## APIs and integrations` lists for the stem — \
             its bullet spells the topic, the payload's wire format, and the requirement its \
             deliveries set off — never a requirement at the registration, which the host owns; \
             {}:\n{}",
            registration(None),
            lines.join("\n")
        ))
    }
}

const PUBLISH_FNS: &[&str] = &["default", "connect"];

struct Publish {
    line: usize,
    name: &'static str,
}

impl Module {
    fn entry_stem(&self) -> Option<&str> {
        let stem = self.path.strip_prefix("crates/")?.strip_suffix("/src/lib.rs")?;
        (!stem.is_empty() && !stem.contains('/') && !self.is_common()).then_some(stem)
    }

    // Excludes `Handlers::from` and `common` from part handler paths.
    fn registers(&self) -> bool {
        self.mentions.paths().any(|path| {
            let [.., head, last] = path else { return false };
            head != "Handlers" && head != "common" && last == "handlers"
        })
    }

    fn publishes(&self) -> Option<Publish> {
        PUBLISH_FNS
            .iter()
            .filter_map(|&name| {
                self.mentions
                    .first_path_ending(&["messaging", name])
                    .map(|line| Publish { line, name })
            })
            .min_by_key(|publish| publish.line)
    }

    fn exposes(&self, name: &str) -> Option<usize> {
        syntax::pub_fn(self.file()?, name)
    }

    pub fn part_under<'m>(&'m self, prefix: &str) -> Option<&'m str> {
        let part = self.path.strip_prefix(prefix)?.strip_suffix(".rs")?;
        (!part.is_empty() && !part.contains('/') && part != "lib").then_some(part)
    }

    // Inline `mod` blocks and fns other than `handlers()` belong in a part module, not `lib.rs`.
    fn own_items(&self) -> Vec<ItemHead> {
        let Some(file) = self.file() else { return Vec::new() };
        file.items
            .iter()
            .filter(|item| match item {
                syn::Item::Mod(item) => item.content.is_some(),
                syn::Item::Fn(item) => item.sig.ident != "handlers",
                _ => true,
            })
            .filter_map(syntax::item_head)
            .collect()
    }
}
