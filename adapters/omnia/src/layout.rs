//! The layout a slice lands in, as data: the lists and their anchors, the stem
//! rules, and the reads of a tree the scaffold and the checks share.

mod manifest;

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

// The guest and formatter tail of a slice's loop command.
pub const CHECK: &str = "cargo check --target wasm32-wasip3 && cargo +nightly fmt --all -- --check";

// The stem's manifest before `[dependencies]`, as the layout reference
// spells it: `[package]`, `[lints]`, `[[example]]`, `[build-dependencies]`,
// `[target..dev-dependencies]`, and the `[dependencies]` header itself.
// Every line outside `[dependencies]`'s entries stands as scaffolded
// whichever slice's turn edits the manifest.
pub const STEM_MANIFEST_HEADER: &str = r#"[package]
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

const STEM_BUILD_SCRIPT: &str = r#"//! Compiles `guest.rs`, the stem's handlers as one component, to
//! `wasm32-wasip3` for the suites under `tests/`, and generates `gen.rs`
//! with its path constant (`<guest_const>`) for them to `include!`.

fn main() {
    omnia_test::build::Components::in_workspace("../..")
        .package("<package>")
        .examples(["<package>-guest"])
        // `Cargo.lock` is outside the dep-info the nested build emits.
        .track(["Cargo.lock"])
        .build()
        .write_gen("gen.rs");
}
"#;

const STEM_GUEST: &str = r#"//! The stem's handlers as one component, for the suites under `tests/`.

#![cfg(target_arch = "wasm32")]

use omnia_sdk::{Router, http, messaging};

fn router() -> Router {
    <ident>::handlers().into_router()
}

http::export!(router);
messaging::export!(router);
"#;

const STEM_TEST_SUPPORT: &str = r#"//! The stem's component, booted over the backends a suite seeds.

use omnia::{Provides, Runtime};
use omnia_test::host::{Backends, Deployment, precompiled};
use omnia_wasi_blobstore::WasiBlobStore;
use omnia_wasi_config::WasiConfig;
use omnia_wasi_docstore::WasiDocStore;
use omnia_wasi_http::WasiHttp;
use omnia_wasi_identity::WasiIdentity;
use omnia_wasi_keyvalue::WasiKeyValue;
use omnia_wasi_messaging::WasiMessaging;
use omnia_wasi_otel::WasiOtel;
use omnia_wasi_sql::WasiSql;
use omnia_wasi_websocket::WasiWebSocket;

include!(concat!(env!("OUT_DIR"), "/gen.rs"));

const _: () = {
    let _ = boot::<Backends>;
};

/// Boots the stem's component over `backends`, with every host it imports.
pub async fn boot<B>(backends: B) -> Runtime<B>
where
    B: Provides<WasiBlobStore>
        + Provides<WasiConfig>
        + Provides<WasiDocStore>
        + Provides<WasiHttp>
        + Provides<WasiIdentity>
        + Provides<WasiKeyValue>
        + Provides<WasiMessaging>
        + Provides<WasiOtel>
        + Provides<WasiSql>
        + Provides<WasiWebSocket>,
{
    let guest = precompiled(<guest_const>).expect("guest precompiles");
    Deployment::new()
        .guest("<package>", guest)
        .boot(backends, |deployment| {
            deployment.host::<WasiBlobStore>()?;
            deployment.host::<WasiConfig>()?;
            deployment.host::<WasiDocStore>()?;
            deployment.host::<WasiHttp>()?;
            deployment.host::<WasiIdentity>()?;
            deployment.host::<WasiKeyValue>()?;
            deployment.host::<WasiMessaging>()?;
            deployment.host::<WasiOtel>()?;
            deployment.host::<WasiSql>()?;
            deployment.host::<WasiWebSocket>()?;
            Ok(())
        })
        .await
        .expect("runtime boots")
}
"#;

fn stem_of_dir(dir: &str) -> &str {
    if dir == "common-stem" { "common" } else { dir }
}

// The stem's manifest header for `dir`, a crate directory under `crates/`.
pub fn stem_manifest_header(dir: &str) -> String {
    let stem = stem_of_dir(dir);
    STEM_MANIFEST_HEADER.replace("<package>", &package(stem)).replace("<stem>", stem)
}

// The stem's `build.rs` for `dir`, a crate directory under `crates/`.
pub fn stem_build_script(dir: &str) -> String {
    let pkg = package(stem_of_dir(dir));
    let guest_const = format!("{}_GUEST", pkg.replace('-', "_").to_uppercase());
    STEM_BUILD_SCRIPT.replace("<package>", &pkg).replace("<guest_const>", &guest_const)
}

// The stem's `guest.rs` for `dir`, a crate directory under `crates/`.
pub fn stem_guest(dir: &str) -> String {
    let ident = package(stem_of_dir(dir)).replace('-', "_");
    STEM_GUEST.replace("<ident>", &ident)
}

// The stem's `tests/support/mod.rs` for `dir`, a crate directory under `crates/`.
pub fn stem_test_support(dir: &str) -> String {
    let pkg = package(stem_of_dir(dir));
    let guest_const = format!("{}_GUEST", pkg.replace('-', "_").to_uppercase());
    STEM_TEST_SUPPORT.replace("<package>", &pkg).replace("<guest_const>", &guest_const)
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
                "`{TOPICS}` does not parse at line {}, so the slice's topics cannot be read \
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
    if stem == "common" { "common-stem" } else { stem }
}

// A stem named as a crate the template pins, or as `common` or `guest`,
// takes the package name `<stem>-stem`, so the names never collide.
pub fn package(stem: &str) -> String {
    if stem == "common" || stem == "guest" || template_pins(stem) {
        format!("{stem}-stem")
    } else {
        stem.to_owned()
    }
}

fn template_pins(name: &str) -> bool {
    omnia_template::entry(Manifest::PATH).is_some_and(|entry| Toml::read(entry.body).pins(name))
}

pub fn is_start_stem(name: &str) -> bool {
    name == "start"
        || name
            .strip_prefix("start")
            .is_some_and(|rest| rest.starts_with('-') || rest.starts_with('_'))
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

// Walks `dir` depth first, each directory's entries in name order and no
// link followed: an entry `skip` names, by the directory it stands in and
// its name, is passed over with whatever lies beneath it, a directory is
// entered, and every other entry is handed to `each` with what stands at it
// until `each` breaks.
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
        let relative: Vec<String> = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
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

pub fn sources(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    Ok(files(dir)?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .collect())
}
