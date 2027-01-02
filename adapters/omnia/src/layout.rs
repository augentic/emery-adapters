//! The layout a build lands in, as data: the lists and their anchors, the stem
//! rules, and the reads of a tree the scaffold and the checks share.

mod manifest;

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use emery_sdk::{Error, bad_request, server_error};
use omnia_template::Manifest;
pub use omnia_template::{CRATE_LIST_ANCHOR, HANDLER_LIST_ANCHOR, insert_after};

pub use self::manifest::Toml;
use crate::syntax;

// The root list a stem's line is added to, and the topic table.
pub const ENTRY: &str = "src/lib.rs";
pub const TOPICS: &str = "crates/common/src/topic.rs";

// The guest and formatter tail of a build's loop command.
pub const CHECK: &str = "cargo check --target wasm32-wasip3 && cargo +nightly fmt --all -- --check";

// The stem's manifest before `[dependencies]`, as the layout reference
// spells it: `[package]`, `[lints]`, `[[example]]`, `[build-dependencies]`,
// `[target..dev-dependencies]`, and the `[dependencies]` header itself.
// Every line outside `[dependencies]`'s entries stands as scaffolded
// whichever build's turn edits the manifest.
const STEM_MANIFEST_HEADER: &str = r#"[package]
name = "<package>"
description = "The `<stem>` stem"
publish.workspace = true
edition.workspace = true
rust-version.workspace = true
version.workspace = true

[lints]
workspace = true

[[example]]
name = "<package>-guest"
path = "guest.rs"
crate-type = ["cdylib"]

[build-dependencies]
omnia-test = { workspace = true, features = ["build"] }

# Target-gated so the guest's wasm32 dependency graph never sees the host.
[target.'cfg(not(target_arch = "wasm32"))'.dev-dependencies]
bytes.workspace = true
omnia.workspace = true
omnia-test = { workspace = true, features = ["host"] }
omnia-wasi-blobstore.workspace = true
omnia-wasi-config.workspace = true
omnia-wasi-docstore.workspace = true
omnia-wasi-http.workspace = true
omnia-wasi-identity.workspace = true
omnia-wasi-keyvalue.workspace = true
omnia-wasi-messaging.workspace = true
omnia-wasi-otel.workspace = true
omnia-wasi-sql.workspace = true
omnia-wasi-websocket.workspace = true
tokio.workspace = true

# One line per crate the stem's files use, each added at the end.
[dependencies]"#;

const STEM_BUILD_SCRIPT: &str = include_str!("../seed/build.rs");
const STEM_GUEST: &str = include_str!("../seed/guest.rs");
const STEM_TEST_SUPPORT: &str = include_str!("../seed/support.rs");
const ROOT_BUILD_SCRIPT: &str = include_str!("../seed/root_build.rs");

// The root package's startup scenarios, beside the static rungs, and the
// harness booting the package's own compiled component for them.
pub const START_TESTS: &str = "tests/start.rs";
pub const ROOT_BUILD: &str = "build.rs";
pub const ROOT_SUPPORT: &str = "tests/support/mod.rs";

// The root manifest's harness lines: the host crates the suite boots the
// component over, at the end of the target-gated dev-dependencies table the
// anchor closes, then the build script's own table. The pins are the
// template's `[workspace.dependencies]`.
pub const ROOT_HARNESS_ANCHOR: &str = "tower.workspace = true";
pub const ROOT_HARNESS: &str = r#"bytes.workspace = true
omnia.workspace = true
omnia-test = { workspace = true, features = ["host"] }
omnia-wasi-blobstore.workspace = true
omnia-wasi-config.workspace = true
omnia-wasi-docstore.workspace = true
omnia-wasi-http.workspace = true
omnia-wasi-identity.workspace = true
omnia-wasi-keyvalue.workspace = true
omnia-wasi-messaging.workspace = true
omnia-wasi-otel.workspace = true
omnia-wasi-sql.workspace = true
omnia-wasi-websocket.workspace = true
serde_json.workspace = true

[build-dependencies]
omnia-test = { workspace = true, features = ["build"] }"#;

// The group the root build script names its component under, which gives
// the generated constant its `COMPONENT_` prefix.
const ROOT_GROUP: &str = "component";

// The root package the template names, whose component the startup suite
// boots.
pub fn root_package() -> Result<String, Error> {
    Toml::read(template(Manifest::PATH)?)
        .package()
        .map(str::to_owned)
        .ok_or_else(|| server_error!("the template's root manifest names no package"))
}

fn root_guest_const(package: &str) -> String {
    format!("{ROOT_GROUP}_{}", package.replace('-', "_")).to_uppercase()
}

pub fn root_build_script(package: &str) -> String {
    ROOT_BUILD_SCRIPT
        .replace("<package>", package)
        .replace("<group>", ROOT_GROUP)
        .replace("<guest_const>", &root_guest_const(package))
}

pub fn root_test_support(package: &str) -> String {
    STEM_TEST_SUPPORT
        .replace("<package>", package)
        .replace("<guest_const>", &root_guest_const(package))
}

// The root manifest `text` with the harness lines after the anchor's line,
// or `None` where the manifest lacks the anchor.
pub fn with_root_harness(text: &str) -> Option<String> {
    insert_after(text, ROOT_HARNESS_ANCHOR, ROOT_HARNESS)
}

// Whether any line of `text` is a harness line, the blank one aside.
pub fn names_root_harness(text: &str) -> bool {
    let harness: Vec<&str> = ROOT_HARNESS.lines().filter(|line| !line.trim().is_empty()).collect();
    text.lines().any(|line| harness.contains(&line.trim()))
}

// Whether `text` holds the harness lines whole and contiguous, right after
// the anchor's line and right before what follows it in the template: its
// blank lines and the next line, so no line of the template around them
// moves.
pub fn holds_root_harness(text: &str) -> bool {
    let Some(following) = template(Manifest::PATH).ok().and_then(after_anchor) else {
        return false;
    };
    text.contains(&format!("\n{ROOT_HARNESS_ANCHOR}\n{ROOT_HARNESS}\n{following}"))
}

// What follows the anchor's line in `manifest`: each blank line, then the
// next line, each with its newline.
fn after_anchor(manifest: &str) -> Option<String> {
    let (_, rest) = manifest.split_once(&format!("\n{ROOT_HARNESS_ANCHOR}\n"))?;
    let mut following = String::new();
    for line in rest.lines() {
        following.push_str(line);
        following.push('\n');
        if !line.trim().is_empty() {
            return Some(following);
        }
    }
    None
}

const COMMON_STEM_DIR: &str = "common-stem";

// One stem's member crate under `crates/`: its stem, directory, Cargo
// package name, and Rust crate identifier.
pub struct StemCrate {
    pub stem: String,
    pub dir: String,
    pub package: String,
    pub ident: String,
}

impl StemCrate {
    pub fn from_stem(stem: &str) -> Self {
        Self::new(stem, crate_dir(stem))
    }

    pub fn from_dir(dir: &str) -> Self {
        let stem = if dir == COMMON_STEM_DIR { "common" } else { dir };
        Self::new(stem, dir)
    }

    // A stem named `common`, `guest`, or a crate the template pins takes
    // the package name `<stem>-stem`, so the names never collide.
    fn new(stem: &str, dir: &str) -> Self {
        let package = if stem == "common" || stem == "guest" || template_pins(stem) {
            format!("{stem}-stem")
        } else {
            stem.to_owned()
        };
        let ident = package.replace('-', "_");
        Self {
            stem: stem.to_owned(),
            dir: dir.to_owned(),
            package,
            ident,
        }
    }

    fn guest_const(&self) -> String {
        format!("{}_GUEST", self.ident.to_uppercase())
    }

    pub fn manifest_header(&self) -> String {
        STEM_MANIFEST_HEADER.replace("<package>", &self.package).replace("<stem>", &self.stem)
    }

    pub fn build_script(&self) -> String {
        STEM_BUILD_SCRIPT
            .replace("<package>", &self.package)
            .replace("<guest_const>", &self.guest_const())
    }

    pub fn guest(&self) -> String {
        STEM_GUEST.replace("<ident>", &self.ident)
    }

    pub fn test_support(&self) -> String {
        STEM_TEST_SUPPORT
            .replace("<package>", &self.package)
            .replace("<guest_const>", &self.guest_const())
    }
}

// The crates every stem's manifest names, whether or not each module
// reaches them: the router and its extractors, the SDK, and the codecs the
// handlers' types and the tests' bodies go through.
pub const STEM_DEPENDENCIES: [&str; 4] = ["axum", "omnia-sdk", "serde", "serde_json"];
// The crate a stem's manifest names beside them where a part names a
// topic, for the table's constant.
pub const TOPIC_DEPENDENCY: &str = "common";

// The topic table as a tree holds it: every `pub const` of the table, its
// topic where the value is a string literal.
#[derive(Default)]
pub struct TopicTable {
    pub constants: Vec<syntax::Const>,
}

impl TopicTable {
    // The table of the tree at `root`, empty where the tree lacks it.
    pub fn read(root: &Path) -> Result<Self, Error> {
        let file = root.join(TOPICS);
        let text = match fs::symlink_metadata(&file) {
            Ok(meta) if meta.is_file() => read(&file)?,
            Ok(_) => return Err(bad_request!("`{TOPICS}` is not a regular file")),
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(server_error!("reading `{TOPICS}`: {err}")),
        };
        let parsed = syntax::parse(&text).map_err(|unparsed| {
            bad_request!(
                "`{TOPICS}` does not parse at line {}, so the build's topics cannot be read \
                 against it: {}",
                unparsed.line,
                unparsed.message
            )
        })?;
        Ok(Self::of(&parsed))
    }

    pub fn of(file: &syn::File) -> Self {
        Self {
            constants: syntax::pub_consts(file),
        }
    }
}

// The directory under `crates/` a stem's crate lives at: `common-stem` for
// `common`, since `crates/common/` is the shared crate, and `<stem>`
// otherwise.
pub fn crate_dir(stem: &str) -> &str {
    if stem == "common" { COMMON_STEM_DIR } else { stem }
}

fn template_pins(name: &str) -> bool {
    omnia_template::entry(Manifest::PATH).is_some_and(|entry| Toml::read(entry.body).pins(name))
}

pub fn is_start_stem(name: &str) -> bool {
    name.strip_prefix("start").is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '_']))
}

// Whether a crate directory under `crates/` is a stem's: `common` is the
// shared crate and a `start` crate the process rule's.
pub fn is_stem_crate(dir: &str) -> bool {
    dir != "common" && !is_start_stem(dir)
}

pub fn read(file: &Path) -> Result<String, Error> {
    fs::read_to_string(file).map_err(|err| server_error!("reading `{}`: {err}", file.display()))
}

pub fn template(path: &str) -> Result<&'static str, Error> {
    omnia_template::entry(path)
        .map(|entry| entry.body)
        .ok_or_else(|| server_error!("the template holds no `{path}`"))
}

pub fn refusal(err: &omnia_template::Error) -> Error {
    match err {
        omnia_template::Error::Occupied { .. } => bad_request!("{err}"),
        _ => server_error!("{err}"),
    }
}

pub fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root).unwrap_or(file).display().to_string()
}

// The directories under `crates/` that hold a file, by name; an empty one
// `delete` left behind is none.
pub fn crates(root: &Path) -> Result<Vec<String>, Error> {
    let mut names = Vec::new();
    for path in entries(&root.join("crates"))? {
        let meta = fs::symlink_metadata(&path)
            .map_err(|err| server_error!("reading `{}`: {err}", path.display()))?;
        if !meta.is_dir() || !has_files(&path)? {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

fn entries(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let listing = match fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(server_error!("listing `{}`: {err}", dir.display())),
    };
    let mut paths = listing
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| server_error!("listing `{}`: {err}", dir.display()))?;
    paths.sort();
    Ok(paths)
}

fn has_files(dir: &Path) -> Result<bool, Error> {
    let mut found = false;
    walk(
        dir,
        |_, _| false,
        |_, meta| {
            found = meta.is_file();
            if found { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
        },
    )?;
    Ok(found)
}

// Depth-first in entry-name order without following symlinks; `skip` prunes
// directories too.
fn walk(
    dir: &Path, skip: impl Fn(&Path, &str) -> bool,
    mut each: impl FnMut(PathBuf, &fs::Metadata) -> ControlFlow<()>,
) -> Result<(), Error> {
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for path in entries(&dir)? {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            if skip(&dir, name) {
                continue;
            }
            let meta = fs::symlink_metadata(&path)
                .map_err(|err| server_error!("reading `{}`: {err}", path.display()))?;
            if meta.is_dir() {
                pending.push(path);
            } else if each(path, &meta).is_break() {
                return Ok(());
            }
        }
    }
    Ok(())
}

// Every file under a `start` crate, root-relative and sorted.
pub fn start_files(root: &Path) -> Result<Vec<String>, Error> {
    let mut found = Vec::new();
    for dir in entries(&root.join("crates"))? {
        if !is_start_crate(&dir) {
            continue;
        }
        for file in files(&dir)? {
            found.push(relative(root, &file));
        }
    }
    found.sort();
    Ok(found)
}

fn is_start_crate(dir: &Path) -> bool {
    dir.file_name().and_then(|name| name.to_str()).is_some_and(is_start_stem)
}

// Every file of the tree, root-relative with `/` between segments, as a
// commit would carry it: nothing under `.git` or `.emery`, and nothing
// under the root's `target/`, which the checks fill.
pub fn listing(root: &Path) -> Result<BTreeSet<String>, Error> {
    let mut found = BTreeSet::new();
    let skip = |dir: &Path, name: &str| {
        name == ".git" || name == ".emery" || (dir == root && name == "target")
    };
    walk(root, skip, |path, _| {
        let relative: Vec<Cow<'_, str>> = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect();
        found.insert(relative.join("/"));
        ControlFlow::Continue(())
    })?;
    Ok(found)
}

// Every regular file under `dir`, sorted; a link is none.
pub fn files(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut found = Vec::new();
    walk(
        dir,
        |_, _| false,
        |path, meta| {
            if meta.is_file() {
                found.push(path);
            }
            ControlFlow::Continue(())
        },
    )?;
    found.sort();
    Ok(found)
}

// Every requirement id a source file of a crate under `crates/` spells,
// `REQ-` and its digits: the requirements the tree's code already holds.
pub fn named_ids(root: &Path) -> Result<BTreeSet<String>, Error> {
    let mut ids = BTreeSet::new();
    for dir in crates(root)? {
        for source in sources(&root.join("crates").join(dir).join("src"))? {
            ids.extend(syntax::requirement_ids(&read(&source)?));
        }
    }
    Ok(ids)
}

pub fn sources(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    Ok(files(dir)?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .collect())
}
