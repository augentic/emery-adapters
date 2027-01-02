# target.build

Implement one proposal's assignment in the lent project tree. The tree is an omnia guest in Rust.
The adapter has already scaffolded a skeleton for each requirement whose code the tree lacks. Your work is to fill its markers and to make every other operation of the assignment in place.
Then run the one check command, repair what it prints, and answer with one JSON object.

## Inputs

- `$WORKSPACE` — the project tree, lent writable. It sits on the commit the brief names.
- **The operations** — each requirement, decision, and contract the proposal adds, changes, or retires, by id, with the record as the base held it beside a change or a retirement.
- **The kept records** — the records the proposal leaves as they were, which must stand in the tree too: on the target's first build, every one; on a build that edits a definition, each requirement the definition applies to and every decision.
- **The proposed specification, design, and contracts** — the whole specification the proposal makes current, for reference.
  The design is its decisions: each names the technology the system runs against and stands alone, so read each one against every requirement its words reach.
  A contract is an exact definition the requirements it applies to honour. Where its definition holds one `Route: <METHOD> <path>` or one `Message: <name>` line, it fixes the entry point of each of them, and the adapter scaffolded it.
  A contract whose content is one `emery-example/1` fence is a recorded example, not a definition: one request or delivered message, the stored records and upstream replies before it, and what must follow, of the one requirement it names. It fixes no entry point, the adapter scaffolds nothing from it, and adding or changing one keeps no decision. The verification replays it over the built guest, answers the guest's upstream requests with the recorded replies alone, and compares what follows exactly. An upstream request no reply records leaves the replay unmet.
- **What the adapter scaffolded for this build before this turn** — per stem it laid a requirement under:
  - the files it wrote or found held, with their text;
  - the lines it added to the lists;
  - every marker to fill, in order, each with the key one `edit_files` edit names it by and the block that edit replaces;
  - the one check command, with your stems filled in;
  - the passages of the references the shapes it laid use.

## What to do per operation

- **An added or kept requirement** the tree's code does not name yet: the adapter laid its skeleton. Fill its markers.
- **A changed requirement**: where the scaffold laid it, fill its markers. Where the tree's code already names its id, the scaffold left it to you: find the handler, consumer, or function under its `// REQ-NNN` line, change it and its tests to what the proposed record states, and drop what the old record stated and the new one does not.
- **A retired requirement**: remove its handler, consumer, or function, its registration in `handlers()`, its tests, and the constants and types only it used. Keep what another requirement still uses. A part left with nothing loses its file, its `pub mod` line, and its `<part>::handlers()` entry; a stem left with nothing loses its crate and its two root lines.
- **A decision** added or changed: build the requirements its words reach over the technology it names. Retired: move them off it.
- **A contract** added or changed: make the requirements it applies to honour its definition exactly, kept ones among them, and bring each of their scenario tests to assert the definition the proposed contract holds. Retired: drop what only it fixed.
- **A recorded example** added or changed: make the requirement it names answer its request, or handle its message, exactly as it records: the status, each header it names, the JSON body, each record it names under its store and key, and the exact messages sent where it lists them, none where the list is empty. Take each expected value from the example, never from what the code does now. It needs no test of its own, and the adapter lays nothing from it: where no contract fixes the route or topic its request or message reaches, register it yourself, as for a requirement no contract fixes.

### Inputs the caller or deployment must supply

Use the proposed requirements, scenarios, standing decisions and applicable contracts, not just the changed records or the skeleton.
Keep a fixed upstream address fixed. Use a setting when the records give the deployment that choice, even if they leave the key's spelling to you.
An unstated value is `[unknown]`, not a reason to require a setting. See [translation](references/translation.md).

Require only the caller headers the records call for. A credential sent upstream is not a credential the caller must send.
Identifying a caller does not decide permission. If the records leave permission `[unknown]`, invent neither a grant nor a denial, an allowlist, or another header.
Leave an obligation you cannot implement out of `covered`.

## How to work

Work in this order. Do not skip ahead.

1. Read the brief whole. It carries the text of every file the adapter wrote or extended for you. Do not read those files again.
2. Read a file the brief names as **held** once, in the tree, before you edit it. An earlier build wrote it. When the brief names a module or test file as **held, extended**, the adapter has already appended the new markers, test stubs, and registrations to the held file: fill the new markers through `edit_files` and leave what stands unless an operation of the assignment is its own.
3. Fill the markers, in the brief's order. Each marker is one `edit_files` edit: its `find` the key the brief quotes beside the marker, alone, and its `replace` the whole text that takes the quoted block's place, indented as the block is.
4. Add the list lines and any unanchored registrations the brief says are yours to add, through `edit_files`.
5. Make the changes and the retirements the scaffold left to you, through `edit_files`.
6. Run the check command the brief spells. Read what it prints. Repair it through `edit_files`. Run it again. Stop when it passes.
7. Answer with one JSON object: `covered` and `written`.

Write through this call's two tools alone.

- `edit_files` changes within a file. Each edit's `find` must match one place in the file. Several edits may go in one call.
- `write_files` writes a file whole. A scaffolded file sent whole must still hold every marker and name the skeleton holds; one that drops any is refused naming them. Its `delete` removes a file the scaffold did not write or find held for this build.
- A `find` that is no key matches one place whole, where the formatter has moved its indentation or broken its lines too. A refused one names the line of the file nearest its first line. Copy that line's text into a new `find` and try once more. Do not guess.
- The shell runs the check command and nothing else. A file the shell writes, through a redirect, a heredoc, `cp`, or a script, is not yours and is a finding.
- Nothing outside `$WORKSPACE` is reachable. Do not read the registry sources under `.cargo`. Do not run `rg`, `find`, or `ls` over them.
- The signatures you need are in [the omnia API](references/omnia-api.md). The brief quotes the ones your shapes use.
- Read a reference through `read_doc` only when the brief's passages do not answer your question.

## What the adapter scaffolded

The [layout](references/layout.md) is the one shape the tree keeps.
The root package is the guest. `common` holds the topic table every stem shares.
Each stem is a crate under `crates/` whose entry composes its parts' `handlers()` into one `Handlers`. The root's `router()` composes the stems' the same way.

The adapter laid each requirement it scaffolded in that shape before this turn, from the typed record:

- The stem's crate, `crates/<stem>/`, with its manifest, its component harness (`build.rs`, `guest.rs`, `tests/support/mod.rs`), and its entry where the tree lacked them. `<stem>` is the first segment of the requirement's subject.
- The stem's part, `crates/<stem>/src/<stem>.rs`, new or extended in place:
  - a path constant and a `.route(..)` in its `handlers()` per route the requirements carry;
  - a handler per route, over the route's extractors and an output struct, an input struct where the method carries a body and the route's requirements or scenarios state one;
  - a `.topic(..)` and a consumer per message they carry, with its constant in the topic table;
  - a `<Part>Settings` struct over the settings the requirements spell, where they spell any;
  - a `pub fn` per requirement carrying neither;
  - where the design's rules gate the routes under a prefix and a scaffolded route falls under it, the gate as [a gate](references/handlers.md) spells it: `pub async fn authenticate(headers: &HeaderMap) -> std::result::Result<(), GateError>` with its `GateError` and `GateSettings` in the first stem under the prefix, or imported from the stem that holds it, and every handler under the prefix taking `headers: HeaderMap` and calling it first.
- A handler answers `Result<Json<Output>>`, or `Result<(StatusCode, Json<Output>)>` where a scenario spells a status other than `200`.
  Answer the status the outcome earns: `StatusCode::CREATED` for a creation, `StatusCode::SERVICE_UNAVAILABLE` where a probe found its store down.
  An error status, a `404` or a `409`, is the error the handler returns.
  A gated handler answers `std::result::Result<_, GateError>`, so the gate's refusal and the host's errors both reach the wire through `?`.
- The part's tests, `crates/<stem>/tests/<stem>.rs`: `mod support;`, the prelude every test shares, and one ignored test per acceptance scenario.
  Each test already boots the stem's component over `backends()` and sends the request or the delivery its requirement carries.
- The lines in every list: the stem's at the root, `<stem>::handlers()` in `src/lib.rs` and `<stem> = { path = "crates/<stem>" }` in `Cargo.toml`, and the part's in the entry.

Each place your code goes is a marker: `todo!("REQ-.. <subject>: ..")` in a body.
The brief quotes every marker with its key, the one block to replace, and the file it stands in.
The key is the `todo!`'s text: an edit whose `find` is the key alone replaces the block.

A marker line reading `[conflict]` names a requirement the sources disagree over.
The specification's notes under its id say what each states. Fill it from the scenarios, as any other.

## The markers

Fill each kind as the shape below shows. Every `find` is the marker's key as the brief quotes it, alone; every `replace` is the whole text that takes the block's place.

### A type

A type a handler, a consumer, or a function needs beyond its laid input and output is the part's own: declare it once in the part, `pub` where another module uses it, as the [handlers](references/handlers.md) reference declares one.

- Document every field or variant.
- Keep the wire's names through `#[serde(rename = "..")]`.
- Derive `Debug`, `Clone`, `PartialEq`, `Eq`, `Serialize`, and `Deserialize`. Drop `Eq` where a field is a float.
- A client, a connection, a settings struct beside the part's own, or a lifecycle is a mechanism. The [translation](references/translation.md) writes nothing for it.

### A handler

Fill the handler as the [handlers](references/handlers.md) reference spells it.

- Fill `<Name>Input`, where the route's requirements state a body, with the body's fields; a path parameter is already a `Path` extractor on the handler. A `POST` whose requirements state no body was laid with no input struct and its tests send none: leave it bodiless, since a `Json` extractor refuses a bodiless request with `415`, unless a scenario's wire carries a body, and then add the struct, the extractor, and the body to its tests together.
- Fill `<Name>Output` with the response's fields.
- Replace the block the brief quotes — the `let _ = ..;` borrow line (where the handler takes parameters) and the `todo!` — with the body.
- A handler's `Ok(Json(output))` is answered `200` as JSON. Where the return type is the `(StatusCode, Json<Output>)` pair, answer the status the outcome earns.
- Reach the host through `omnia_sdk`'s interface modules directly: `keyvalue::default()`, `config`, `sql::default()`, `http::get` / `http::post` / `http::fetch_json`, `messaging::default()`, `docstore::open`, `blobstore::open`, `identity::open`, `websocket::default()`.
- A setting is a field of your part's `<Part>Settings` struct. Load it with `<Part>Settings::load().await?` where the body needs it.
  Narrow each field from `String` to the type its value parses as.
- A topic you publish is a constant of `common::topic`: `messaging::default().await?.send(topic::NAME, Message::json(&value)?).await?`.
- Every failure is a classified `omnia_sdk::Error`, propagated with `?`: a fetch that errors, a status that is not success, a body that does not parse.
  Never catch one and answer `Ok(())` or an empty collection.
- One handler serves every requirement its marker names. Two requirements at one method and path are one route.
- A requirement's route is the `Route:` line of a contract applying to it. The adapter scaffolded the constant, the `.route(..)`, and the handler from it.

```json
{
  "edits": [
    {
      "path": "crates/orders/src/orders.rs",
      "find": "REQ-030 orders.get-id.return-order: the handler",
      "replace": "    let order = keyvalue::default()\n        .await?\n        .get_json(&order_key(&id))\n        .await?\n        .ok_or_else(|| not_found!(\"order `{id}`\"))?;\n    Ok(Json(order))"
    }
  ]
}
```

### A consumer

A requirement a contract's `Message:` line fixes a message for is a consumer the adapter scaffolded.
It is `<Name>Input` over the delivery and a `pub(crate) async fn(input) -> Result<()>`.
It is registered in your part's `handlers()` under the table's constant for the topic, `.topic(topic::<NAME>, <handler>)`.
The adapter declared the constant at the end of `crates/common/src/topic.rs` where the table lacked one, and added `common.workspace = true` to the stem's manifest.

- Fill the input with the delivery's fields.
- Write the body as a handler's. A rejected delivery is `Err(bad_request!(..))`, never `Ok(())`.
- Where the payload is not JSON, register it through `.topic_with(topic::<NAME>, <handler>, decode)` over a `fn decode(delivery: &Delivery) -> omnia_sdk::Result<<Input>>` of the part.
- The registration itself is never a requirement. The host registers and acknowledges.

```json
{
  "edits": [
    {
      "path": "crates/orders/src/orders.rs",
      "find": "REQ-032 orders.on-placed.count-lines: the consumer",
      "replace": "    let delta = i64::from(input.lines);\n    keyvalue::default().await?.add(LINES_PLACED, delta, None).await?;\n    Ok(())"
    }
  ]
}
```

### A function

A requirement no contract fixes a route or a message for is a `pub fn` with a marker: a stage of a pipeline, a rule every route obeys, a behaviour another part calls.

- Give it the signature the behaviour needs. Change its parameters and its return type as the behaviour demands.
  The block the brief quotes is the function from its signature to its closing brace; its comment and doc lines above stand.
- Return `omnia_sdk::Result<T>`. Build an error with `bad_request!`, `not_found!`, `conflict!`, `bad_gateway!`, or `server_error!`.
- Never a custom error enum. Never an `Option<T>` that swallows the reason.
- Add no route to give a rule or a stage a surface.

Where its scenarios are requests a caller sends, the requirement is a handler instead, at a route you choose: the method its action calls for and a path under the resource its stem names, `GET /orders/{id}` for reading an order, and the route the tree already serves for it where one stands.

- Replace the block with the handler, written as above, and register it in your part's `handlers()` chain with its path constant: `.route(<PATH>, <method>(<handler>))`.
- Act through `call(&runtime, request)` in its tests, as a scaffolded handler's do.

```json
{
  "edits": [
    {
      "path": "crates/orders/src/orders.rs",
      "find": "REQ-033 orders.within-limit: the behaviour",
      "replace": "pub fn within_limit(n: usize, max: usize) -> Result<()> {\n    if n > max {\n        return Err(bad_request!(\"{n} > {max}\"));\n    }\n    Ok(())\n}"
    }
  ]
}
```

Where such a requirement consumes a topic that no contract fixes, the function is that stream's handler instead.
A decision names an inbound stream and cites it or another requirement of its stem.
Or the stream's deliveries are what its scenario's `when` describes.

- Make it a `pub(crate) async fn(input: <Input>) -> Result<()>`.
- Register it in your part's `handlers()` chain: `.topic(topic::<NAME>, <handler>)`, which decodes each delivery as JSON.
- Where the stream's bullet, or the design elsewhere, says the payload is XML, CSV, or bytes, register `.topic_with(topic::<NAME>, <handler>, decode)` instead, over a `fn decode(delivery: &Delivery) -> omnia_sdk::Result<<Input>>` of the part that reads the payload through the format's `serde` reader — `quick_xml::de::from_reader(&delivery.payload[..])` for XML, with `quick-xml.workspace = true` in your stem's `[dependencies]` — as the [translation](references/translation.md)'s consumed-message row spells it. A `.topic(..)` over such a stream refuses every delivery as malformed JSON.
- Add the constant at the end of `crates/common/src/topic.rs` where the table lacks it, and `common.workspace = true` at the end of your stem's `[dependencies]` where it lacks the line.

A topic you publish to and no requirement of yours consumes is its constant in the topic table alone, named from your handler through `messaging::default().await?.send(..)`.
The stage that ends a pipeline registers the consumer where no part of the stem has.
Its handler calls the earlier stages' functions in the pipeline's order.
A part that publishes in a stem no route or topic reaches, and no other stem calls, is a finding on your report. Nothing ever runs it.

### A test

Each scenario is a `#[tokio::test]` named from its `when`, under `#[ignore = "<REQ-NNN> <SCN-NNN>: unfilled"]`, `<SCN-NNN>` the scenario's id as the brief gives it.
The adapter laid its act from the route or message a contract fixes for the requirement:
a request through `call(&runtime, request)` over `boot(backends().await).await`, a delivery through `deliver(&runtime, topic::<NAME>, payload)`, or `backends().await` alone.
Replace the block the brief quotes with the filled test, as [testing](references/testing.md) spells it.

- The `#[ignore = ..]` line goes.
- The arrangement is over `omnia_test::host::Backends` and its doubles, booted through `support::boot(backends).await` and closed with `runtime.shutdown()`. A service the tree does not run is a double on `Backends`, never a live connection.
- The act stays as laid, with the parameter, the body, or the payload the scenario states in place of the placeholders.
- The assertions are the scenario's: the status, the body, and what the doubles hold after.
- Where your part has settings, replace the `"<value>"` seeds in `backends()` with the values the scenarios run under. Neither a test seed nor a header your test sends justifies requiring it in production.
- A scenario the specification gives you is a test. Invent none. Delete none.
- A scenario you cannot yet satisfy keeps its ignored test as scaffolded. Its requirement stays out of `covered`.

```json
{
  "edits": [
    {
      "path": "crates/orders/tests/orders.rs",
      "find": "REQ-033 SCN-001: arrange, act, assert",
      "replace": "async fn eleven_items_are_checked_against_a_limit_of_ten() {\n    let err = within_limit(11, 10).expect_err(\"over limit\");\n    assert_eq!(err.code(), \"bad_request\");\n}"
    }
  ]
}
```

### A list line

The adapter added the stem's line in each root list, the part's `pub mod` line and its `<part>::handlers()` entry in the entry, and the constant of each topic your requirements carry.
The brief says `added` or `already held` for each.
What the adapter does not derive is yours to add, at the end of its list, where the layout's table says:

- The constant of a topic you publish to, and the `common.workspace = true` line of your stem's manifest where it lacks one.
- A `.route(..)` or `.topic(..)` registration for a handler or a consumer no contract fixed.
- One `<crate>.workspace = true` line at the end of your stem's `[dependencies]` for each crate your code uses beyond the four the manifest holds.
  A crate the root manifest does not pin carries its version instead.
- A line the brief says was not added, because the file lacked its anchor.

Change no other line, save one a retirement removes. A line you find in a list is not yours to rewrite, reorder, or fold your own into.

```json
{
  "edits": [
    {
      "path": "crates/orders/Cargo.toml",
      "find": "serde_json.workspace = true\n",
      "replace": "serde_json.workspace = true\njiff.workspace = true\n"
    },
    {
      "path": "crates/common/src/topic.rs",
      "find": "pub const ORDER_PLACED: &str = \"order-placed\";\n",
      "replace": "pub const ORDER_PLACED: &str = \"order-placed\";\n/// An order was read.\npub const ORDER_READ: &str = \"order-read\";\n"
    }
  ]
}
```

## What you never write

- No crate. A stem's is scaffolded, one word whatever its hyphens: `crates/order-items/` for `order-items`.
  A crate written under any other name is a finding.
- No `crates/start/`. Never add `start` to `Cargo.toml`. The seed and the host are the program's start.
- No `mount`, no router of your own beyond a part's `handlers()`, no change to `src/lib.rs` outside its array, and no edit to a stem's crate that no operation of the assignment reaches.
  The host runs a stem through its `handlers()` alone.
- No edit to a stem's `build.rs`, `guest.rs`, or `tests/support/mod.rs`, or to the root's `build.rs` and `tests/support/mod.rs`. The adapter scaffolded them to compile and boot the component for its tests.
- No seed file. Every file outside `crates/<stem>/` beside `Cargo.lock`, the root `Cargo.toml`'s list, `src/lib.rs`'s array, and the startup suite is the exemplar's guest template, scaffolded when the repository was initialised.
  Read one where you need its text. Write or report none.
- No change to the root `Cargo.toml` outside its stem list and the startup suite's harness lines the adapter laid. A pin, a lint, or a feature changed there is a finding with the lines named.
- No scaffolded file written whole without what its skeleton holds. Edit it, or send it whole with every marker and name kept.
- No file left behind by a check or a test outside the stem crates, beside `Cargo.lock`. Remove such a stray through `delete`.

## The `start` stem

Read a requirement under `start` by the table in [what `start` becomes](references/guardrails.md).

- A `start` requirement carrying a route is laid under the crate of the stem its route's resource names: `GET /health/live` in `crates/health/`.
  The brief says so. Fill it as any handler.
- A `start` requirement carrying no route gets no code scaffolded. The seed and the host satisfy what it states, or nothing does.
- Where every requirement of the build is `start` and no stem owns them, the adapter laid their tests in the root package's `tests/start.rs`, each booting the root component, as [testing](references/testing.md#the-startup-suite) spells it.
  Fill a test where a request or a delivery through the component shows what its scenario states, such as an unknown path answered `404`. Leave the rest ignored and out of `covered`.
- Cover one the seed and the host satisfy: the component answers HTTP and deliveries, the router reaches every handler, the settings come from the host.
- A deployment setting a handler reads is a field of the `Settings` struct of the part that reads it.
- Credential validation or rotation, client construction, table prefetch, a flag that decided whether a consumer ran, signals, periodic jobs, and lifecycle types:
  write nothing, and leave them out of `covered`.
- A rule every route obeys that the design says `start` applies — a gate on the request, a mapping of failures to wire codes — reaches you through the scaffold section of the brief, with the design's paragraphs on it and the functions the stems already in the tree export for it; it is the part's to apply, since no `start` crate does.
  Where the design names the prefix the gate mounts under, the adapter laid the gate and its calls before this turn, as the brief says: fill the gate's marker where a stem holds it, and write no second gate.

## Reuse, and the platform's names

- Where a stem's crate already holds a parser, a type, or a conversion the work needs, in `crates/<stem>/src/<part>.rs`, import and call `crate::<part>::*`.
  Never duplicate it.
- Where the work exposes a defect in what stands, an outer XML root wrapper, a missing wire field, a filter mismatch, fix it through `edit_files`.
  Keep every test under `crates/<stem>/tests/` passing.
- A test of yours that compensates for what stands has found that defect. Repair the part. Let the test state the wire as the fixture spells it.
- Where a stem depends on another, depend on its crate as `<other> = { path = "../<other>" }` in the stem's `[dependencies]`.
- A requirement or a scenario that names the source's platform is read for the behaviour behind it: a broker and its consumer, a vault, an agent, a timer, a server.
  It lands as the [translation](references/translation.md) says: the host interface that plays the role, the mechanism's own parts written nowhere.
- A requirement whose whole statement is the mechanism is left out of `covered`, its marker standing. Do not stub it.
- What a guest cannot do, what the host does for it, and the host interface it reaches instead are in the [guardrails](references/guardrails.md).

## The check

The brief spells one command, with the stems it laid filled in:
`cargo clippy --workspace --all-targets -- -D warnings && cargo test -p <stem> && cargo check --target wasm32-wasip3 && cargo +nightly fmt --all -- --check`.
Once your edits are in, run it in `$WORKSPACE` as the brief spells it. It stops at the first step that fails. What it prints is the one thing to repair.

- `clippy` is every crate and its tests under the workspace's lints: `pedantic` and `nursery`, every `pub` item documented, no `unsafe`, and the host boundary.
  The [guardrails](references/guardrails.md) spell the boundary. A `disallowed` method, type, or macro names the interface to reach instead. The repair is that interface.
  No `allow` or `expect` lifts a lint. A handler `handlers()` does not register, or a part the entry does not list, is dead code here.
- The first run resolves the workspace and writes `Cargo.lock`, which stays, and `target/`, which `.gitignore` keeps out.
- A failure in a crate no operation reaches is what a change of yours broke there. Repair the change, or the call site where the assignment changed the behaviour it relies on.
- `test` is the laid stems' tests: cargo compiles `guest.rs` to `wasm32-wasip3` and drives each stem's component over the host backends. They fail only for what the code does not yet do. Run `cargo test -p <stem>` for any other stem an operation changed. A test still ignored is one you have not filled.
- `check` is every crate for the guest. A crate that reaches past the component fails here, and the module that named it is the one to change.
- `fmt` names a file to reformat through `edit_files`, as it reports. The formatter may lay an array over several lines, which is still one entry per line.
- Where `fmt` alone fails because no nightly toolchain is installed, the steps before it passed and the check is done.

Repair what it reports, through `edit_files` within a file, or `write_files` for a file whole. Run it again until it passes.
Report once it passes, or once a step fails for a reason the assignment cannot reach, which the report then leaves uncovered.

## Report

Answer with one JSON object and nothing else. No prose before it or after it.

- `covered` — each id of the assignment the tree now satisfies, once each: an added, changed, or kept requirement the code implements and its tests confirm, a retired one whose code is gone, a decision the code now follows.
  Include a requirement whose scenario `THEN` was rendered as `[unknown]` when your test asserts the outcome its statement states.
  Leave an id out rather than claim what the tree does not hold or a test does not pass.
- `written` — the files the two tools wrote that the tree still holds, once each, as a `/`-separated path relative to `$WORKSPACE`: the scaffolded files you edited, the files you changed, and the lists you added a line to.

The report is held to the tree before it is accepted. Each rule the tree breaks comes back as a finding under `## Findings`, every line named with the repair to make.
The rules are the layout's. The [handlers](references/handlers.md), [testing](references/testing.md), and [translation](references/translation.md) references spell the shapes that keep them.

- A marker of a covered requirement stands, or a scenario the scaffold laid for one is still ignored, still a `todo!`, or missing. Fill it, or leave the id out of `covered`.
- A test of a covered requirement leaves a `"<param>"` placeholder in its act, or the prelude's `backends()` seeds a setting with `"<value>"`. Fill each with the value the scenario runs under.
- A `pub(crate) async fn` handler of a part the scaffold laid is registered by no call of `handlers()`. Register it in the chain.
- A file stands outside the stem crates, beside `Cargo.lock`, that the tree did not hold before your turn. Remove it through `delete`.
- A crate is written for a stem no requirement of the assignment leads with, or for a stem split at a hyphen.
- A module is the process: a function that starts, runs, listens, or shuts down, or a `Main`, `App`, or `Server` type. A file under `crates/start/`.
- A file of the seed differs from the template, or the root `Cargo.toml` differs from the seed outside its stem list and the startup suite's harness lines the adapter laid, or an entry of its list names a crate the tree lacks. A stem's `Cargo.toml` differs from the scaffolded manifest outside `[dependencies]`.
- A crate your stem's manifest names that no file of the stem spells. A constant of the topic table nothing names. A stem that publishes and nothing reaches.
- A stem's `handlers()` that the root's array does not list. A module under a stem's `src/` that no `pub mod` line of its `lib.rs` declares, or a handler, a type, or a constant standing in the entry itself.
- A store read under a constant key that answers its miss as an empty collection or a default. A `Deserialize` struct wrapping a response in one `data` field.
- A refusal answered `Ok(())` from inside a catch. A setting whose name spells a format.
- A handler newly requires a setting instead of a fixed upstream address, or refuses requests without an extra caller header. Remove the unsupported prerequisite from the implementation and its tests.
- A required setting read through `config::require`, `config::get`, or `config::parse` under a `pub(crate) const` key or a key spelled at the read, in place of a field of the part's `Settings` struct.

Repair a finding through `edit_files` where it is a change within a file, `delete` where a file goes. Then answer again. The report is yours once the tree stands.

## Worked example

An assignment adding `REQ-030` (`orders.get-id.return-order`) and `REQ-031` (`orders.list.by-customer`) and retiring `REQ-012` (`orders.export`), over a tree whose `orders` crate holds `crates/orders/src/export.rs`.
The adapter extended the stem's part, `crates/orders/src/orders.rs`, with a handler per route and its test file with an ignored test per scenario.
The turn filled the handlers and the tests, and added a `jiff` line to the stem's manifest for the order's timestamp.
It declared the constant of the topic it publishes to in the topic table.
It removed `crates/orders/src/export.rs` through `delete`, and its `pub mod` line and its `export::handlers()` entry from the stem's entry.
`REQ-031` reads a customer's orders through an upstream no decision gives the address of, so its test cannot pass.
Its marker and its ignored test stand as scaffolded, and it is left uncovered:

```json
{
  "covered": ["REQ-030", "REQ-012"],
  "written": [
    "crates/orders/Cargo.toml",
    "crates/orders/src/lib.rs",
    "crates/orders/src/orders.rs",
    "crates/orders/tests/orders.rs",
    "crates/common/src/topic.rs"
  ]
}
```

Answer with one JSON object.
