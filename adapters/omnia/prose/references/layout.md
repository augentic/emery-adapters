# Layout

The one shape an omnia tree keeps, build after build, so each stem's code has one home and the tree lints, tests, and builds for `wasm32-wasip3` as a whole. It is the root-package guest the [omnia exemplar](https://github.com/augentic/omnia-exemplar/tree/v0.2.0) teaches, whose guest template the adapter compiles in and scaffolds: the root package is the component, a `common` crate holds the topic table every stem shares, and each stem is a crate under `crates/` that folds its parts' handlers into one `Handlers`, which the root's router lists.

## The tree

```
Cargo.toml               the root package `guest` and the workspace: one stem list, the pins, the lints
Cargo.lock               written by cargo, never by hand
build.rs                 with the startup suite: compiles the root package to `wasm32-wasip3` for `tests/start.rs`
src/
  lib.rs                 the guest: `router()` over the list of every stem's handlers, and the two exports
tests/
  routes.rs              the route rung: the merged router builds, and an unknown path is not found
  messaging.rs           the messaging rung: the merged router builds, and an unknown topic is unhandled
  start.rs               the startup suite, where a `start`-only build laid it: one test per scenario, through the root component
  support/
    mod.rs               with the startup suite: `boot(backends)` over the precompiled root component
examples/
  runtime.rs             the local host, behind the `host` feature
crates/
  common/                the crate every stem shares
    src/
      lib.rs             the crate's doc and `pub mod topic;`
      topic.rs           the topic table: one constant per topic
  <stem>/                one crate per stem, the package `<stem>`
    Cargo.toml           the stem's manifest: its guest example, host test dev-dependencies, and `[dependencies]`
    build.rs             compiles `guest.rs` to `wasm32-wasip3` for `tests/` and writes `gen.rs`
    guest.rs             the stem's `handlers().into_router()` and the two exports, `wasm32`-only
    src/
      lib.rs             the entry: one `pub mod` line per part, `handlers()` over each part's handlers
      <part>.rs          a part: its paths, state keys, settings, `handlers()`, handlers, and types
    tests/
      support/
        mod.rs           `boot(backends)`: boots the precompiled stem component over `omnia_test::host::Backends`
      <part>.rs          one test per acceptance scenario of the part's requirements, through the stem's component
Makefile  mise.toml  rust-toolchain.toml  rustfmt.toml  taplo.toml  clippy.toml  deny.toml  .gitignore
rust-analyzer.toml  supply-chain/  .github/   the operator's tooling, scaffolded once and never edited
```

- `<stem>` is the first segment of a requirement's dotted subject: `orders` for `orders.create`, `payments` for `payments.charge`. It names the directory `crates/<stem>/` and the package `<stem>`, which Rust spells with every hyphen an underscore: `payment_methods::..` for `payment-methods`. A stem is one word whatever its hyphens, never split at one into a crate and a part: `payment-methods` is `crates/payment-methods/`, and `crates/payment/src/methods.rs` is a crate written for a stem the specification does not hold, which the adapter refuses at the build with the directory named. A stem named as a crate the root manifest pins, or `guest`, takes the package name `<stem>-stem` so the names never collide, its directory staying `crates/<stem>/`; one named `common` takes both `common-stem` and `crates/common-stem/`, since `crates/common/` is the shared crate. The adapter scaffolds the stem's crate (`Cargo.toml`, `build.rs`, `guest.rs`, `src/lib.rs`, and `tests/support/mod.rs`) from the requirement's subject before the build's turn, so a build writes no crate itself.
- The adapter lays each requirement whose code the tree lacks in the stem's own part, `crates/<stem>/src/<stem>.rs`, with its tests in `crates/<stem>/tests/<stem>.rs`, the stem spelled in snake_case; a stem whose name is a Rust keyword takes a trailing underscore: `match_`, `type_`. Where those files stand, it extends them in place. It scaffolds the module with a path constant, a `.route(..)` in `handlers()`, and a handler over the route's extractors and an empty output struct per route the requirements state, a consumer and a `.topic(..)` per message, a `pub fn` per requirement stating neither, each body a `todo!("REQ-.. <subject>: ..")` marker, and a `Settings` struct where the requirements spell a setting; and the test file with `mod support;` and one `#[tokio::test]` per acceptance scenario under `#[ignore = "<REQ-NNN> <SCN-NNN>: unfilled"]` over the act the requirement's route or message lays and a marker. The build fills them. `build.rs`, `guest.rs`, and `tests/support/mod.rs` are fixed and never edited.
- A crate an earlier version of this layout built may hold other parts, `crates/<stem>/src/<part>.rs` each with its tests in `crates/<stem>/tests/<part>.rs`. They stand: a requirement whose code one holds is changed or retired there, and a type one declares is used as `crate::<part>::Order`, never declared again.
- A stem's crate holds everything its requirements need: its modules, its component harness (`build.rs`, `guest.rs`, `tests/support/mod.rs`), and its manifest naming the crates they use. A part is private to its stem until the stem's entry lists it, and its `pub` items are reachable at `<stem>::<part>::Item`; its handlers, its `handlers()`, its paths, and its settings are `pub(crate)`, reached through the stem's `handlers()` alone, so a handler no `handlers()` registers, or a part the entry does not list, is dead code the first check refuses.
- A module uses another stem through its crate, named in its own stem's manifest as `<other> = { path = "../<other>" }`, and imported as `use <other>::<part>::..` for the `pub` types and functions the other stem exports; a part reaches a sibling part through `crate::<part>::..`. A stem that names a topic uses `common`, for the table's constant. A crate never depends on the root package `guest`.
- A part uses what a sibling part declares through `crate::<part>::..`: its types, deserialization, validation, and conversion, never duplicated, and a defect the work exposes there is repaired in place with its tests kept passing. A stem's crate no operation of the assignment reaches is left as it stands.

## The lists

Five files hold a list a build adds lines to, and hold nothing a build has any other reason to touch; the stem's entry holds two. Each list is one block; a line goes at the end of it, where the table below says, and nothing else in the file changes. A line that does anything but what the list is for, or an edit outside the block, is a finding. The adapter adds a scaffolded requirement's lines before the turn: the stem's `<stem> = { path = "crates/<stem>" }` line in the root manifest, its `<stem>::handlers()` entry in the root router's array, and the part's `pub mod` line and `<part>::handlers()` entry in the entry, each where the table says and once, a line the list holds already found rather than added again; the brief names each as added or held, and a list whose anchor the file lacks as not added, for the build to add itself. What the adapter does not derive is the build's to add through `edit_files`: a constant in the topic table for a topic it publishes, and a crate line in the stem's manifest. A retirement removes the lines only it needed. A root list file is never written whole, since it is in the tree before you start; a stem's entry and manifest are scaffolded whole by the adapter, in the one text below.

| List | File | One entry is | Added |
| --- | --- | --- | --- |
| the topic table | `crates/common/src/topic.rs` | `/// <doc>` and `pub const <NAME>: &str = "<topic>";` | at the end of the file |
| the root router | `src/lib.rs`, the array in `router()` | `<stem>::handlers(),` | one per line under the comment heading the `Handlers::from([..])` array, at the end |
| the guest's crates | `Cargo.toml`, `[dependencies]` | `<stem> = { path = "crates/<stem>" }` | after `omnia-sdk.workspace = true`, at the end of `[dependencies]` |
| a stem's parts | `crates/<stem>/src/lib.rs` | `pub mod <part>;` | among the `pub mod` lines, where the formatter sorts it |
| a stem's handlers | `crates/<stem>/src/lib.rs`, the array in `handlers()` | `<part>::handlers()` | in the `Handlers::from([..])` array, as the formatter lays it |
| a stem's crates | `crates/<stem>/Cargo.toml`, `[dependencies]` | `<crate>.workspace = true` | at the end of the file |

`<stem>` in the root router is the stem's package as Rust spells it, `payment_methods::handlers()` for `payment-methods`. The root's array is laid one entry per line from the seed on: the comment that heads it keeps the formatter from folding it onto one line however few entries it holds, so a stem's entry is one line added at the end and never a rewrite of the line before it; a stem whose parts register nothing is still listed, so a stem that gains a route in a later build changes nothing at the root. The root's `src/lib.rs`, with its list empty:

```rust
//! # guest
//!
//! An Omnia WASI guest: every stem's handlers merged onto one router. A
//! handler reaches the host through `omnia-sdk`'s bindings, so building and
//! routing need no host: `tests/routes.rs` and `tests/messaging.rs` build
//! the production router natively.

use omnia_sdk::{Handlers, Router, http, messaging};

/// Build the guest router.
///
/// Omnia creates one component instance per request or delivery, so the
/// router is built inside each call. The handler list holds one
/// `<stem>::handlers(),` per stem, each added at the end, in the array form
/// a stem lists its parts in. The comment heading the array keeps it one
/// entry per line, so two stems added at once merge as two lines.
///
/// Merging panics where two stems serve one path under one method or
/// consume one topic, so the rungs under `tests/` hold the list to one
/// handler apiece.
pub fn router() -> Router {
    Handlers::from([
        // one `<stem>::handlers(),` per stem, each added at the end
    ])
    .into_router()
}

http::export!(router);
messaging::export!(router);
```

The list with one stem added, and with three:

```rust
    Handlers::from([
        // one `<stem>::handlers(),` per stem, each added at the end
        orders::handlers(),
    ])
    .into_router()
```

```rust
    Handlers::from([
        // one `<stem>::handlers(),` per stem, each added at the end
        orders::handlers(),
        billing::handlers(),
        payments::handlers(),
    ])
    .into_router()
```

A stem the list does not name compiles clean and serves nothing, which the adapter refuses with the entry named.

The topic table of `common`, a file holding its `//!` and nothing else until a build adds a constant; a constant is documented, as every `pub` item of the tree is:

```rust
//! Messaging topics: one constant per topic, each added at the end.
//!
//! A publisher and its consumer name one constant here, so the two agree on
//! the topic by construction.
```

A topic is a kebab-case noun phrase, `order-placed`, and carries no environment: the host maps the guest's topic names onto the broker's. A constant is declared once and named everywhere else as `common::topic::<NAME>`: the handler that publishes names the same constant its consumer is registered under, and the table is the one place both reach. A constant no module names is a finding, since nothing publishes or consumes it. An HTTP path is a stem's own, declared in the part that serves it; a setting is a stem's own, declared in the part that reads it; neither is a table of `common`.

The root manifest's `[dependencies]` table, before `[workspace]`, with one stem added after `omnia-sdk.workspace = true`:

```toml
[dependencies]
common.workspace = true
omnia-sdk.workspace = true
orders = { path = "crates/orders" }
```

## The stem's entry

`crates/<stem>/src/lib.rs` is the crate's doc, its `pub mod` list, and the `handlers()` the root router lists, scaffolded as one text by the adapter before the stem's first requirement is built, and never otherwise written whole: for a part it finds absent from a held entry the adapter adds the `pub mod` line among the others, where the formatter sorts it, and the `<part>::handlers()` entry in the array where the part registers a route or a topic. The array is the stem's list and may be empty: `Handlers::from([..])` merges the parts' handlers in order, and a stem with no route or topic yet is the fold over none. Every line outside the two lists is the same for every stem but the doc's name. The entry of a stem of one part:

```rust
//! # orders
//!
//! The `orders` stem.

pub mod orders;

use omnia_sdk::Handlers;

/// The stem's handlers, merged onto the root router.
pub fn handlers() -> Handlers {
    Handlers::from([orders::handlers()])
}
```

The entry of the exemplar's fixture stem, whose four parts, built by an earlier version of this layout, no longer fit one line, is the same text with the array laid vertically:

```rust
pub fn handlers() -> Handlers {
    Handlers::from([
        catalogue::handlers(),
        dispatch::handlers(),
        lookup::handlers(),
        placing::handlers(),
    ])
}
```

The doc line is the same for every stem. A handler reaches the host through `omnia_sdk`'s interface modules directly, so `Handlers` carries no provider type parameter, and the entry's signature never changes.

## The part

A part declares what it serves as `pub(crate)` constants, registers its handlers through `pub(crate) fn handlers() -> Handlers`, declares the settings it reads as one `Settings` struct, and holds its handlers and the types they use, as [handlers](handlers.md) spells them. A part with neither a route nor a topic omits `handlers()`, and the entry's array has no entry for it. The fixture's `placing.rs`, less its handlers:

```rust
//! Placing an order within the deployment's line limit, and hearing it confirmed.

use axum::Json;
use axum::routing::post;
use common::topic;
use omnia_sdk::messaging::{self, Message};
use omnia_sdk::{Handlers, Result, Settings, bad_request, keyvalue};
use serde::{Deserialize, Serialize};

// The paths the part serves.
pub(crate) const ORDERS: &str = "/orders";

// The state key of the running count of lines placed.
pub(crate) const LINES_PLACED: &str = "orders.lines-placed";

pub(crate) fn handlers() -> Handlers {
    Handlers::new().route(ORDERS, post(place)).topic(topic::ORDER_PLACED, on_placed)
}

// The settings the part reads: `ORDERS_LIMIT`.
#[derive(Debug, Settings)]
#[setting(prefix = "ORDERS_")]
pub(crate) struct PlacingSettings {
    limit: usize,
}
```

A path is axum's, `/orders/{id}`, declared in the part that serves it. Two methods on one path are two `.route(..)` calls over one constant in one part, or one `.route(path, get(a).post(b))`.

Keep a fixed address or other fixed value in the part as a `const`. Only a value the records assign to the deployment belongs in the part's `Settings`, as [translation](translation.md) explains. Type each field as its value parses. Its key is its name upper-cased behind the struct's prefix unless `#[setting(key = "..")]` names the key outright. Use `Option<T>` where absence is allowed. Document the keys in the struct's `//` and load them through `<Part>Settings::load().await?` at the moment of use. Two parts that read one setting each declare it, under the same key. A state key is portable: `.`-separated non-empty segments of ASCII letters, digits, `_`, and `-`, at most 255 bytes (`orders.lines-placed`, `orders.order.<id>` through one `pub(crate) fn order_key`), so any caller-supplied value that becomes a segment is checked first and refused with `bad_request!`.

## The wiring

The guest is `src/lib.rs`: `router()` folds every stem's `handlers()` with `Handlers::from([..])` and closes it with `.into_router()`, and the two exports hand it each request and each delivery; handlers reach the host through `omnia_sdk`'s interface modules directly (`keyvalue`, `sql`, `http`, `messaging`, `config`, `identity`, `blobstore`, `docstore`, `websocket`), so nothing of `src/lib.rs` but its list ever changes. Nothing runs `main`: the host instantiates the component and hands it each request or delivery, one instance apiece.

So a requirement is wired into the guest through its stem: a route is one `.route(..)` in its part's `handlers()`, a topic one `.topic(..)` there, the part one entry in the entry's array, and the stem one entry in the root's, and never a `mount` of its own, a router of its own, or a line in any file but the lists. A requirement served at a route is one route: a path constant and a `.route(..)` in the part, and the handler. Where a contract applying to it holds a `Route:` line, the adapter scaffolded all three from it, the handler's body a marker the build fills; where none does and its scenarios are requests a caller sends, the build chooses the route under the stem's resource and writes all three in place of the scaffolded function. A requirement that consumes a topic is one topic: where a contract's `Message:` line fixes it, the adapter scaffolded the constant in the topic table where the table lacked it, the `.topic(..)` in the part's `handlers()`, the `common` line in the stem's manifest, and the consumer; where the design alone names the stream, the build wires those itself. A requirement that publishes names the table's constant from its handler through `messaging::default().await?.send(topic::<NAME>, Message::json(&payload)?).await?`, and adds the constant where the table lacks it. A requirement states a topic when a contract fixes its message, when a decision names an inbound stream and cites it or another requirement of its stem, or when its scenario describes the stream's deliveries, since the subscription itself is the host's and never a requirement. A requirement stating neither a route nor a topic has nothing in the lists but its part's `pub mod` line and the stem's root entries: its behaviour is the `pub fn` the adapter scaffolded a marker for and its module exports, pure functions reaching no host interface are called directly in the part's tests, and no route is added to give a description a surface, since a probe route answering a requirement whose scenarios are no requests is a surface the specification does not hold. The host runs a stem through its `handlers()` alone, so the stage that ends a stem's pipeline registers the stream's consumer in its part's `handlers()` over the earlier stages' functions where no part has, and a stem that publishes and is reached by no route, no topic, and no other stem's call is a finding on the report.

Two routes may share one path with different methods; one method twice on one path, or one topic twice, is the panic the root rungs catch, and the owner is whichever requirement states it.

A rule every route obeys — authentication, a body limit, a request log — is a function, not a route. The stem that owns the rule exports it from its module as a `pub fn` (`auth::authentication::authenticate(&headers).await?`), reading its settings through `Settings::load().await?`, and every handler the rule covers takes `headers: HeaderMap` and calls it at its top, through the owning stem's crate named in its own stem's manifest. The owning stem adds no route under another stem's prefix and no placeholder for one; a request the rule refuses is asserted in the tests of the stem whose route it is, where the call stands, through that stem's component, as [testing](testing.md) spells it.

Where the specification has a `start` stem, the seed and the host are `start`, and no crate `crates/start/` is ever written: the adapter refuses a report or a verdict over any file under `crates/start/`. A deployment setting a `start` requirement names is a field of the `Settings` struct of the part that reads it; a `start` requirement the seed and the host satisfy — the component answers HTTP and deliveries, the router reaches every handler, the settings come from the host — is covered over the seed, scaffolded before the first build; a stated health route lives in its own stem's crate (`crates/health/`), and a cross-cutting rule lives in the stem that owns it; one the host satisfies by not needing it — a process to start, a listener to bind, a client to connect, a secret retriever or table prefetch, a loop to keep alive, a graceful stop — is covered by nothing in the tree and left uncovered, never simulated, as the [guardrails](guardrails.md) spell out. Where a build's requirements are all `start`, with no route a contract fixes and no stem crate in the tree to hold their tests, the adapter lays the startup suite in the root package instead of any crate: `tests/start.rs`, one test per scenario through the root package's own component, with its harness, `build.rs`, `tests/support/mod.rs`, and the lines after `tower.workspace = true` in the root `Cargo.toml`, as [testing](testing.md#the-startup-suite) spells it. Later builds keep it as it stands, and its tests keep passing.

## The stem's crate

`crates/<stem>/Cargo.toml` is scaffolded by the adapter before the stem's first requirement is built, its `[dependencies]` the four fixed lines below, `common.workspace = true` sorted among them where the part names a topic; a build adds one line there for each crate the stem's files use beyond them and changes nothing else. The `[[example]]` target, `[build-dependencies]`, and `[target.'cfg(not(target_arch = "wasm32"))'.dev-dependencies]` blocks compile the stem's guest component and link every `omnia_test::host` backend for its tests, and are never edited or extended: a crate a test alone needs beyond them (`http` where `axum::http` is not used, `jiff`, `uuid`) is one line in the stem's `[dependencies]` like any crate the stem's files use. A pinned crate is `<crate>.workspace = true`; one the root's pins lack carries its version in this manifest alone and never a `git` or `registry` source; another stem is `<other> = { path = "../<other>" }`.

```toml
[package]
name = "orders"
description = "The `orders` stem"
publish.workspace = true
edition.workspace = true
rust-version.workspace = true
version.workspace = true

[lints]
workspace = true

[[example]]
name = "orders-guest"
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
[dependencies]
axum.workspace = true
omnia-sdk.workspace = true
serde.workspace = true
serde_json.workspace = true
```

Beside the manifest, the adapter scaffolds three fixed files once per stem, which no build edits:

- `crates/<stem>/build.rs`, compiling `guest.rs` to `wasm32-wasip3` and writing `gen.rs` (`ORDERS_GUEST`) into `OUT_DIR`:

```rust
//! Compiles `guest.rs`, the stem's handlers as one component, to
//! `wasm32-wasip3` for the suites under `tests/`, and generates `gen.rs`
//! with its path constant (`ORDERS_GUEST`) for them to `include!`.

fn main() {
    omnia_test::build::Components::in_workspace("../..")
        .package("orders")
        .examples(["orders-guest"])
        // `Cargo.lock` is outside the dep-info the nested build emits.
        .track(["Cargo.lock"])
        .build()
        .write_gen("gen.rs");
}
```

- `crates/<stem>/guest.rs`, binding the stem's `handlers()` to the HTTP and messaging exports on `wasm32`:

```rust
//! The stem's handlers as one component, for the suites under `tests/`.

#![cfg(target_arch = "wasm32")]

use omnia_sdk::{Router, http, messaging};

fn router() -> Router {
    orders::handlers().into_router()
}

http::export!(router);
messaging::export!(router);
```

- `crates/<stem>/tests/support/mod.rs`, including `gen.rs` and exposing `pub async fn boot<B>(backends: B) -> Runtime<B>` over `omnia_test::host::Deployment`, linking the ten `Wasi*` hosts so any `tests/<part>.rs` boots the stem's component over `Backends::defaults().await` with `support::boot(backends).await`.

The crate lints under the workspace's `[workspace.lints]`, the exemplar's, through its `[lints]` table: every `pub` item carries a `///`, a module its `//!`, a fallible `pub fn` its `# Errors`, a `pub fn` answering a value and reaching nothing its `#[must_use]`, clippy's `pedantic` and `nursery` groups are warnings the checks deny, and the host boundary is the `disallowed` lists of `clippy.toml`, forbidden, as the [guardrails](guardrails.md) spell. A module is `crates/<stem>/src/<part>.rs`: its `//!`, its constants, its `handlers()`, its settings, the handlers, and the types they use, `pub` where another module may use them, as [handlers](handlers.md) spells them; the adapter scaffolds its shape and the build fills the markers. Its tests are `crates/<stem>/tests/<part>.rs`, declaring `mod support;` and one `#[tokio::test]` per acceptance scenario booting the stem's component over `omnia_test::host::Backends` and driving it with `omnia_test::host::send` or `omnia_test::host::deliver`, as [testing](testing.md) spells them; a test file opens with a `//!` and declares nothing `pub`.

## The static files

The seed is every file outside `crates/<stem>/` beside `Cargo.lock`, which cargo writes, and the startup suite the adapter lays beside the rungs: the exemplar's guest template, with the root router, the two root rungs, the local host, and `common` beside it. The adapter scaffolds it once, when the repository is initialised, before the first build, byte for byte as the exemplar holds it, so every build finds it in place and scaffolds, writes, and reports none of it: a build that needs a seed file's text reads it in the tree. The three root lists above, in `Cargo.toml`, `src/lib.rs`, and `crates/common/src/topic.rs`, are the only parts of it a build edits, and the text around each list is static. Everything else is scaffolded once and never edited: when a build reports, the adapter reads every such file against the template, and one that differs is a finding on the report, with the lines named, repaired before the report is accepted. The static files are:

- `tests/routes.rs`, `tests/messaging.rs`, `crates/common/Cargo.toml`, and `crates/common/src/lib.rs`: the two rungs and the shared crate's shape. The rungs hold no table and need no host runtime: `tests/routes.rs` builds `guest::router()` natively and sends an unknown path, `tests/messaging.rs` builds it and delivers an unknown topic, so two stems claiming one route or one topic fail there as they build and nothing of a stem's goes in.
- `src/lib.rs` outside its list, and the root `Cargo.toml` outside its list: the two exports and `router()`'s signature; `[workspace.package]`, `[workspace.lints]`, the pins under `[workspace.dependencies]`, the `host` feature, the target tables, and `[profile.dev.package]` (optimising Cranelift so stem suites JIT-compile fast). A pinned version is the tree's; a crate the pins lack is named with its version in a stem's manifest, never added to the pins. The adapter holds the root manifest itself: when a build reports, every line that is neither the seed's nor a stem's entry in `[dependencies]` is a finding, with the lines named, so a pin, a lint, or a feature changed there is put back before the report is accepted and never reaches a commit. The one exception is the startup suite's harness lines, which stand while `tests/start.rs` does, whole and right after `tower.workspace = true`, as the adapter lays them; any other edit beside them is a finding.
- `examples/runtime.rs`, the local host behind the `host` feature, so neither `cargo test --workspace` nor the guest build compiles a runtime on the root package.
- `rust-toolchain.toml`, `rustfmt.toml`, `taplo.toml`, `clippy.toml`, `deny.toml`, `.gitignore`, `Makefile`, `mise.toml`, `rust-analyzer.toml`, `supply-chain/`, and `.github/`: the operator's toolchain, formatter, lints, dependency policy, editor analysis settings, vet state, task runner, and workflows, which the checks read and the operator maintains. `clippy.toml` carries the host boundary and is edited by no build; `.gitignore` ignores `.emery/` beside `target/`; and `.github/workflows/publish.yaml` reads `STORAGE_ACCOUNT`, `RESOURCE_GROUP`, and `APP_NAME` (defaulting to the repository's name) from the repository's own settings, so no file carries a placeholder for the operator to fill.
