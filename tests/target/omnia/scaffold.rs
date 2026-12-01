use super::{
    OMNIA_BUILD, OMNIA_ENTRY, OMNIA_FUNCTION_FILLED, OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_MODULE,
    OMNIA_GUEST, OMNIA_HANDLER_FILLED, OMNIA_HANDLER_MARKER, OMNIA_MANIFEST, OMNIA_MODULE,
    OMNIA_PATH_CRATE_ANCHOR, OMNIA_PIN, OMNIA_REPORT, OMNIA_SUPPORT, OMNIA_TABLE_LINE,
    OMNIA_TEST_FILLED, OMNIA_TEST_MARKER, OMNIA_TESTS, assert_parses, fill_function,
    omnia_function_entry, omnia_manifest_with_orders, omnia_root_with_orders, omnia_seed,
    omnia_slice, omnia_tree,
};
use crate::{
    BTreeSet, DesignType, Edit, File, OMNIA, Path, ScriptedModel, edit_files, files_under, routed,
    scratch, slice_for, text, write_files,
};

// The seed is scaffolded by the initialisation and the slice's skeleton by
// the adapter, both before the slice's turn, and neither is the turn's: the
// turn fills the handler and the test the adapter scaffolded and adds the
// constant of a topic the adapter does not derive to the seeded table, the
// stem's lines standing in the root router's array and the root manifest's
// list as the adapter added them, every other file of the seed as the
// template spells it.
#[tokio::test]
async fn omnia() {
    let table = omnia_seed("crates/common/src/topic.rs");
    let edits = [
        Edit::new("crates/orders/src/reading.rs", OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
        Edit::new("crates/orders/tests/reading.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        Edit::new("crates/common/src/topic.rs", &table, format!("{table}{OMNIA_TABLE_LINE}")),
    ];
    let project = OMNIA.built(&omnia_slice(), &[], &edits, OMNIA_REPORT).await;

    let lists = ["Cargo.toml", "src/lib.rs", "crates/common/src/topic.rs"];
    for entry in omnia_template::ENTRIES {
        let held = project.read(entry.path);
        if lists.contains(&entry.path) {
            assert!(held.is_some(), "the tree holds the seeded list `{}`", entry.path);
        } else {
            assert_eq!(
                held.as_deref(),
                Some(entry.body.as_bytes()),
                "the tree holds the seed `{}` as the template spells it",
                entry.path
            );
        }
    }
    for (path, expected) in [
        ("crates/orders/Cargo.toml", OMNIA_MANIFEST),
        ("crates/orders/build.rs", OMNIA_BUILD),
        ("crates/orders/guest.rs", OMNIA_GUEST),
        ("crates/orders/src/lib.rs", OMNIA_ENTRY),
        ("crates/orders/tests/support/mod.rs", OMNIA_SUPPORT),
    ] {
        assert_eq!(text(&project, path), expected, "`{path}` stands as the adapter scaffolded it");
    }
    assert_eq!(
        text(&project, "crates/orders/src/reading.rs"),
        OMNIA_MODULE.replace(OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
        "the part stands as the adapter scaffolded it with the handler filled"
    );
    assert_eq!(
        text(&project, "crates/orders/tests/reading.rs"),
        OMNIA_TESTS.replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        "the tests stand as the adapter scaffolded them with the one test filled and run"
    );
    assert_eq!(
        text(&project, "crates/common/src/topic.rs"),
        format!("{table}{OMNIA_TABLE_LINE}"),
        "the topic table holds the topic's constant after its doc"
    );
    assert_eq!(
        text(&project, "src/lib.rs"),
        omnia_root_with_orders(),
        "the root router's array holds the stem's one entry"
    );
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders(),
        "the root manifest holds the stem's one line after its anchor"
    );
    for rule in ["target/", ".emery/"] {
        assert!(
            omnia_seed(".gitignore").lines().any(|line| line == rule),
            "the template's ignore file holds `{rule}`"
        );
    }

    let manifest = omnia_seed("Cargo.toml");
    let omnia_line = |name: &str| {
        name == "omnia"
            || name == "omnia-sdk"
            || name == "omnia-test"
            || name.starts_with("omnia-wasi-")
    };
    let pins: Vec<(&str, &str)> = manifest
        .lines()
        .filter(|line| line.split_once([' ', '.']).is_some_and(|(name, _)| omnia_line(name)))
        .filter_map(|line| {
            let (name, rest) = line.split_once(" = ")?;
            let version = rest
                .split_once("version = \"")
                .map(|(_, version)| version)
                .or_else(|| rest.strip_prefix('"'))?;
            let (version, _) = version.split_once('"')?;
            Some((name.trim(), version))
        })
        .collect();
    assert!(pins.len() >= 2, "the seed pins the sdk and the host crates: {pins:?}");
    let versions: BTreeSet<&str> = pins.iter().map(|(_, version)| *version).collect();
    assert_eq!(versions.len(), 1, "every omnia pin in the seed is one version: {pins:?}");
    assert!(manifest.contains(OMNIA_PIN), "the scenarios edit the pin the seed holds");
}

// A tree that already holds a file of the seed keeps it, the root ignore
// file included, since the initialisation scaffolds what the tree lacks and
// nothing over what it holds; a slice built over it has its stem's lines
// added where the held file holds the list's anchor and nowhere else, the
// brief naming each line the adapter could not place for the turn to add,
// and its report names no file of the seed it did not edit. A held module
// is a comment, since one that does not parse is a finding of the build.
#[tokio::test]
async fn init_held() {
    let project = scratch();
    let held = |path: &str| {
        if Path::new(path).extension().is_some_and(|ext| ext == "rs") {
            "// held\n"
        } else {
            "# held\n"
        }
    };
    for entry in omnia_template::ENTRIES {
        if entry.path == "Cargo.toml" {
            project.write(entry.path, entry.body.as_bytes());
        } else {
            project.write(entry.path, held(entry.path));
        }
    }

    OMNIA.init(&project).await.expect("init over the held tree");

    for entry in omnia_template::ENTRIES {
        let expected = if entry.path == "Cargo.toml" {
            entry.body.as_bytes()
        } else {
            held(entry.path).as_bytes()
        };
        assert_eq!(
            project.read(entry.path).as_deref(),
            Some(expected),
            "`{}` stands as the tree held it",
            entry.path
        );
    }

    let report =
        r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "src/lib.rs"]}"#;
    let root = "// held\nfn router() {\n    Handlers::from([orders::handlers()])\n}\n";
    let model = ScriptedModel::answering([report])
        .calling(0, [edit_files([fill_function(), Edit::new("src/lib.rs", "// held\n", root)])]);
    let report = OMNIA.build(&project, &model).await.expect("build over the held tree");
    model.assert_exhausted();
    assert_eq!(
        report.written,
        ["crates/orders/src/reading.rs", "src/lib.rs"],
        "the report names the module the turn filled and the list it added to, no other seed \
         file"
    );
    assert_eq!(text(&project, ".gitignore"), "# held\n", "the build writes no file of the seed");
    assert_eq!(
        text(&project, "src/lib.rs"),
        root,
        "a held list without its anchor takes no line from the adapter, the turn's alone"
    );
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders(),
        "the held root manifest takes the stem's line at its anchor"
    );
    let brief = &model.seen()[0].messages[0];
    let carried = "`src/lib.rs` holds no anchor for `orders::handlers()`, so the line was not \
                   added";
    assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
}

// The slice's skeleton is the adapter's, scaffolded from the typed slice before
// the turn and with no turn spent on it: the stem's manifest, its harness
// files, its entry listing the part, the part with the design type, the route,
// the handler over its input and output, and its marker, the test file with one
// ignored test per scenario, and the stem's lines in the seed's lists, each
// byte for byte, the brief naming each file and marker under the SDK's
// heading; a turn that writes nothing covers nothing and reports no file.
#[tokio::test]
async fn scaffold() {
    let project = omnia_tree().await;
    let before = files_under(project.path());
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);

    let report =
        OMNIA.build_slice(&project, &model, &omnia_slice()).await.expect("a turn filling nothing");
    model.assert_exhausted();

    assert!(report.covered.is_empty() && report.written.is_empty(), "nothing is reported");
    let scaffolded: Vec<String> =
        files_under(project.path()).difference(&before).cloned().collect();
    assert_eq!(
        scaffolded,
        [
            "crates/orders/Cargo.toml",
            "crates/orders/build.rs",
            "crates/orders/guest.rs",
            "crates/orders/src/lib.rs",
            "crates/orders/src/reading.rs",
            "crates/orders/tests/reading.rs",
            "crates/orders/tests/support/mod.rs",
        ],
        "the adapter scaffolds the stem's seven files and nothing else"
    );
    for (path, expected) in [
        ("crates/orders/Cargo.toml", OMNIA_MANIFEST),
        ("crates/orders/build.rs", OMNIA_BUILD),
        ("crates/orders/guest.rs", OMNIA_GUEST),
        ("crates/orders/src/lib.rs", OMNIA_ENTRY),
        ("crates/orders/src/reading.rs", OMNIA_MODULE),
        ("crates/orders/tests/reading.rs", OMNIA_TESTS),
        ("crates/orders/tests/support/mod.rs", OMNIA_SUPPORT),
    ] {
        assert_eq!(
            text(&project, path),
            expected,
            "`{path}` is scaffolded as the layout spells it"
        );
    }
    assert_parses(
        &project,
        &[
            "crates/orders/build.rs",
            "crates/orders/guest.rs",
            "crates/orders/src/lib.rs",
            "crates/orders/src/reading.rs",
            "crates/orders/tests/reading.rs",
            "crates/orders/tests/support/mod.rs",
        ],
    );
    assert_eq!(text(&project, "Cargo.toml"), omnia_manifest_with_orders());
    assert_eq!(
        text(&project, "src/lib.rs"),
        omnia_root_with_orders(),
        "the root router's array lists the stem's handlers under its comment"
    );
    assert_eq!(
        text(&project, "crates/common/src/topic.rs"),
        omnia_seed("crates/common/src/topic.rs"),
        "the adapter derives no topic, so the table stands"
    );
    assert_omnia_scaffold_brief(&model.seen()[0].messages[0]);
}

// The brief of `scaffold`'s turn: each file named with its text, the
// lines added to the lists, the markers with their blocks, the one check
// command, and the passages the slice's shapes select.
fn assert_omnia_scaffold_brief(brief: &str) {
    let (_, scaffolded) = brief
        .split_once("What the adapter scaffolded for this slice before this turn:\n\n")
        .expect("the brief carries the scaffold section after the design");
    // the module's doc holds a three-backtick fence, so the brief fences it
    // with four
    let module_text = format!("Its text:\n\n````rust\n{OMNIA_MODULE}````\n");
    let tests_text = format!("Its text:\n\n```rust\n{OMNIA_TESTS}```\n");
    let markers = format!(
        "The design types `Order` (`orders.Order`) in `crates/orders/src/reading.rs` are \
         scaffolded as their signatures spell, each field and variant documented and the wire's \
         names kept through `serde(rename)`; they are finished, so change a field only where a \
         scenario's wire shape or the check requires it.\n\nMarkers, in fill order, each one \
         `edit_files` edit whose `find` is the key quoted beside it, alone, and whose `replace` \
         is the whole text that takes the quoted block's place, its lines indented as the \
         block's are:\n\n1. The handler `read` of `GET /orders/{{id}}` in \
         `crates/orders/src/reading.rs`, key `REQ-001 orders.read: the handler`: \
         fill `ReadOutput` with the wire's fields, then replace this block with the body. Its \
         `Ok` is answered `200` as JSON; for another status, change the return type to \
         `Result<(StatusCode, Json<ReadOutput>)>` and answer the pair, as the handlers reference \
         shows. Each path parameter is extracted as a `String`; where the design keys it as an \
         integer, extract it typed, `Path<i64>`, and let axum answer `400` for a malformed \
         one.\n\n```rust\n{OMNIA_HANDLER_MARKER}```\n\n2. The test \
         `an_order_is_returned_by_its_id` in `crates/orders/tests/reading.rs`, key `REQ-001 An \
         order is returned by its id: arrange, act, assert`: replace this block with the filled \
         test, its `#[ignore = ..]` line gone: the arrangement over `backends()`, the act as \
         laid, and the assertions the scenario states.\n\n```rust\n{OMNIA_TEST_MARKER}```\n"
    );
    for carried in [
        "Stem `orders`, part `reading`:\n\n- `crates/orders/Cargo.toml`: scaffolded. One \
         `<crate>.workspace = true` line at the end of `[dependencies]` for each crate your code \
         uses beyond the four it holds",
        "- `crates/orders/build.rs`, `crates/orders/guest.rs`, \
         `crates/orders/tests/support/mod.rs`: scaffolded, the stem's component harness \
         (`boot(backends)`); leave them as they stand.",
        "- `crates/orders/src/lib.rs`: scaffolded, `pub mod reading;` and `reading::handlers()` \
         in its lists.",
        "- `crates/orders/src/reading.rs`: scaffolded. Fill its markers, listed below, through \
         `edit_files`. Its text:",
        &module_text,
        "- `crates/orders/tests/reading.rs`: scaffolded, the prelude and one ignored test per \
         scenario, each sending the request or the delivery its requirement carries. Fill each \
         test through `edit_files`, replacing the block listed below. Its text:",
        &tests_text,
        "- `Cargo.toml`, `src/lib.rs`: the stem's lines added: `orders = { path = \
         \"crates/orders\" }` in `Cargo.toml`, `orders::handlers()` in `src/lib.rs`.",
        &markers,
        "The check: once your edits are in, run `cargo clippy -p orders --all-targets -- -D \
         warnings && cargo test -p orders && cargo check --target wasm32-wasip3 && cargo +nightly \
         fmt --all -- --check` in `$WORKSPACE`",
        "From `references/omnia-api.md`, under \"Routing — `Handlers::route`\":\n\nOne \
         `.route(PATH, method(handler))` per route",
        "From `references/omnia-api.md`, under \"The handler — `omnia_sdk`\":\n\n```rust\npub \
         struct Context {",
        "From `references/omnia-api.md`, under \"Host interfaces — `omnia_sdk`\":\n\n```rust\npub \
         mod config {",
        "From `references/omnia-api.md`, under \"The host harness — `omnia_test::host`\":\n\n\
         ```rust\npub const STATE_BUCKET: &str = \"default\";",
        "From `references/testing.md`, under \"The doubles\":\n\n| Interface | Set with | Read \
         back |\n| --- | --- | --- |\n| `config` |",
        "From `references/translation.md`, under \"The table\":\n\n| The specification or design \
         says |",
    ] {
        assert!(
            scaffolded.contains(carried),
            "the scaffold section carries `{carried}`: {scaffolded}"
        );
    }
    for absent in [
        "`start`",
        "Messaging — `Handlers::topic`",
        "under \"Settings",
        "From `references/handlers.md`, under \"A status of its own\"",
        "pub mod keyvalue",
        "pub async fn deliver",
        "a message is consumed",
        "under \"A probe\"",
        "under \"A cache-aside read\"",
        "The rules every route obeys",
    ] {
        assert!(
            !scaffolded.contains(absent),
            "no `{absent}` for a routed slice with no `start` id, no consumer, no status, no \
             setting, a design naming no store or rule, and text calling for no idiom: \
             {scaffolded}"
        );
    }
    assert!(
        brief.contains(
            "The files the adapter scaffolded for this slice are filled in place: change one \
             through `edit_files`, or send the whole file through `write_files` with every \
             marker and name the skeleton holds still in it; an entry that drops one is refused \
             whole naming what it dropped"
        ),
        "the brief says the skeleton is filled in place: {brief}"
    );
}

// A `write_files` entry naming a file the adapter scaffolded is refused by
// the tool when its content drops what the skeleton holds, the requirement
// id and the function the scaffold named, the call changing nothing, and
// the turn fills the marker through `edit_files` instead; a whole write of
// a list that drops a line the list holds is refused the same, naming the
// lines.
#[tokio::test]
async fn guarded_drop() {
    let project = omnia_tree().await;
    let overwritten = [File::new("crates/orders/src/reading.rs", "//! Written over.\n")];
    let cut = [File::new("crates/orders/src/lib.rs", "//! # orders\n\npub mod reading;\n")];
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let model = ScriptedModel::answering([report])
        .calling(0, [write_files(overwritten), write_files(cut), edit_files([fill_function()])]);

    let report = OMNIA.build(&project, &model).await.expect("the edited tree is accepted");
    model.assert_exhausted();

    let writes: Vec<_> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "write_files")
        .map(|exchange| exchange.outcome.expect_err("a write dropping the skeleton is refused"))
        .collect();
    assert_eq!(
        writes[0],
        "write_files: nothing written: `crates/orders/src/reading.rs` was scaffolded before this \
         turn and this content drops what the skeleton holds: `REQ-001`, `fn \
         get_id_return_order`; change the file through `edit_files`, or send the whole file with \
         those kept",
        "the refusal names the id, the function, and the two ways on"
    );
    assert!(
        writes[1].starts_with(
            "write_files: nothing written: `crates/orders/src/lib.rs` was scaffolded before this \
             turn and this content drops what the skeleton holds: `//! The `orders` stem.`, \
             `use omnia_sdk::Handlers;`, `/// The stem's handlers, merged onto the root \
             router.`, `pub fn handlers() -> Handlers {`, `Handlers::from([])`, `}`; change the \
             file through `edit_files`"
        ),
        "a list keeps every line it holds: {}",
        writes[1]
    );
    assert_eq!(report.covered, ["REQ-001"]);
    assert_eq!(
        text(&project, "crates/orders/src/reading.rs"),
        OMNIA_FUNCTION_MODULE.replace(OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_FILLED),
        "the skeleton stands, its marker filled through the edit"
    );
    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        omnia_function_entry(),
        "the entry stands"
    );
}

// A marker is filled by an `edit_files` edit whose `find` is the key the
// brief quotes beside it, alone: the handler's stub, the test's ignored
// block, and a design type's empty marker each go, the edit's `replace`
// standing in the block's place, so the turn copies none of the block's
// lines; a key of one file names nothing in another.
#[tokio::test]
async fn scaffold_keyed() {
    let project = omnia_tree().await;
    let mut slice = omnia_slice();
    slice.types.push(DesignType {
        key: "orders.OrderRef".to_owned(),
        signature: "export type OrderRef = { id: string } | { code: string };".to_owned(),
    });
    let laid = "pub struct OrderRef {\n    /// The order id.\n    pub id: Option<String>,\n}";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
    let model = ScriptedModel::answering([report]).calling(
        0,
        [
            edit_files([Edit::new(
                "crates/orders/tests/reading.rs",
                "REQ-001 orders.read: the handler",
                OMNIA_HANDLER_FILLED.trim_end(),
            )]),
            edit_files([
                Edit::new("crates/orders/src/reading.rs", "orders.OrderRef", laid),
                Edit::new(
                    "crates/orders/src/reading.rs",
                    "REQ-001 orders.read: the handler",
                    OMNIA_HANDLER_FILLED.trim_end(),
                ),
                Edit::new(
                    "crates/orders/tests/reading.rs",
                    "REQ-001 An order is returned by its id: arrange, act, assert",
                    OMNIA_TEST_FILLED.trim_end(),
                ),
            ]),
        ],
    );

    let report = OMNIA.build_slice(&project, &model, &slice).await.expect("the keyed edits land");
    model.assert_exhausted();

    let edits: Vec<_> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "edit_files")
        .map(|exchange| exchange.outcome)
        .collect();
    assert_eq!(edits.len(), 2, "both calls reached the tool");
    let refused = edits[0].clone().expect_err("a key names nothing in another file");
    assert!(
        refused.contains(
            "`crates/orders/tests/reading.rs`: `find` matches nothing in the file; no line holds \
             its first line; the file has"
        ),
        "the handler's key is plain text in the test file: {refused}"
    );
    assert!(edits[1].is_ok(), "the keyed edits land: {:?}", edits[1]);
    assert_eq!(report.covered, ["REQ-001"]);
    let module = text(&project, "crates/orders/src/reading.rs");
    assert!(
        module.contains(&format!("{OMNIA_HANDLER_FILLED}}}\n")),
        "the handler's body stands where its stub was: {module}"
    );
    assert!(
        module.contains(&format!("Deserialize)]\n{laid}\n")),
        "the design type stands where its marker was: {module}"
    );
    for gone in [OMNIA_HANDLER_MARKER, "pub struct OrderRef {}", "todo!("] {
        assert!(!module.contains(gone), "`{gone}` is gone: {module}");
    }
    assert_eq!(
        text(&project, "crates/orders/tests/reading.rs"),
        OMNIA_TESTS.replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        "the test stands filled, its `#[ignore]` line gone"
    );
}

// A whole write of a scaffolded file that keeps the requirement id and the
// function the scaffold named lands, and the report covers the requirement
// over it, so a model that rewrites the file whole is not sent to
// `edit_files` for what it kept; one keeping them and adding a line to the
// stem's entry lands the same.
#[tokio::test]
async fn guarded_keep() {
    let project = omnia_tree().await;
    let filled = OMNIA_FUNCTION_MODULE.replace(OMNIA_FUNCTION_MARKER, OMNIA_FUNCTION_FILLED);
    let extended =
        omnia_function_entry().replace("pub mod reading;\n", "pub mod reading;\npub mod shared;\n");
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let model = ScriptedModel::answering([report]).calling(
        0,
        [write_files([
            File::new("crates/orders/src/reading.rs", &filled),
            File::new("crates/orders/src/lib.rs", &extended),
            File::new("crates/orders/src/shared.rs", "//! Shared.\n"),
        ])],
    );

    let report = OMNIA.build(&project, &model).await.expect("the rewritten tree is accepted");
    model.assert_exhausted();

    let write = model
        .exchanges()
        .into_iter()
        .find(|exchange| exchange.tool == "write_files")
        .expect("the write reached its tool");
    assert!(write.outcome.is_ok(), "a whole write keeping the skeleton lands: {:?}", write.outcome);
    assert_eq!(report.covered, ["REQ-001"]);
    assert_eq!(
        report.written,
        ["crates/orders/src/lib.rs", "crates/orders/src/reading.rs", "crates/orders/src/shared.rs"]
    );
    assert_eq!(text(&project, "crates/orders/src/reading.rs"), filled);
    assert_eq!(text(&project, "crates/orders/src/lib.rs"), extended);
}

// A stem the tree already holds from an earlier slice keeps its manifest,
// with the dependency the earlier turn added, and its entry, the part's
// `pub mod` line and `handlers()` entry added to the entry's lists, the
// module and the tests scaffolded fresh beside the held part, and the root
// lists, which already name the stem, left as they stand; the brief says
// which file was held and which scaffolded.
#[tokio::test]
async fn held_stem() {
    let project = omnia_tree().await;
    let first = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &first, &omnia_slice()).await.expect("the first slice's turn");
    first.assert_exhausted();
    let manifest_edited = format!("{OMNIA_MANIFEST}tracing.workspace = true\n");
    project.write("crates/orders/Cargo.toml", manifest_edited.as_bytes());
    let module_edited = OMNIA_MODULE.replace(
        "    let _ = &id;\n",
        "    tracing::debug!(%id, \"reading\");\n    let _ = &id;\n",
    );
    project.write("crates/orders/src/reading.rs", module_edited.as_bytes());
    let before = files_under(project.path());
    let root_lists = ["Cargo.toml", "src/lib.rs"].map(|path| text(&project, path));

    let mut slice = omnia_slice();
    slice.name = "orders-paying".to_owned();
    slice.requirements[0].subject = "orders.pay".to_owned();
    slice.requirements[0].statement =
        vec!["Settles the order from the payment in the body.".to_owned()];
    slice.requirements[0].trigger = Some(routed("POST", "/orders/{id}/pay"));
    slice.requirements[0].scenarios[0].name = "An order is paid".to_owned();
    slice.types = Vec::new();
    slice.brief = vec!["Pays an order.".to_owned()];
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &model, &slice).await.expect("the second slice's turn");
    model.assert_exhausted();

    let scaffolded: Vec<String> =
        files_under(project.path()).difference(&before).cloned().collect();
    assert_eq!(
        scaffolded,
        ["crates/orders/src/paying.rs", "crates/orders/tests/paying.rs"],
        "the second part is scaffolded beside the held one"
    );
    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        manifest_edited,
        "the held manifest stands as the earlier slice left it"
    );
    assert_eq!(
        text(&project, "crates/orders/src/lib.rs"),
        OMNIA_ENTRY
            .replace("pub mod reading;\n", "pub mod paying;\npub mod reading;\n")
            .replace("reading::handlers()", "reading::handlers(), paying::handlers()"),
        "the held entry takes the part's `pub mod` line where the formatter sorts it and its \
         handlers entry at the end of the array"
    );
    assert_eq!(
        text(&project, "crates/orders/src/reading.rs"),
        module_edited,
        "the earlier part stands as the earlier slice left it"
    );
    let paying = text(&project, "crates/orders/src/paying.rs");
    for carried in [
        "//! Pays an order.\n",
        "use axum::Json;\nuse axum::extract::Path;\nuse axum::routing::post;\nuse \
         omnia_sdk::{Handlers, Result};\nuse serde::{Deserialize, Serialize};\n",
        "pub(crate) const ORDERS_ID_PAY: &str = \"/orders/{id}/pay\";\n",
        "    Handlers::new().route(ORDERS_ID_PAY, post(pay))\n",
        "/// The input of `POST /orders/{id}/pay`.\n#[derive(Debug, Deserialize)]\npub struct \
         PayInput {}\n",
        "pub(crate) async fn pay(\n    Path(id): Path<String>, Json(input): Json<PayInput>,\n) \
         -> Result<Json<PayOutput>> {\n    let _ = (&id, &input);\n    todo!(\"REQ-001 \
         orders.pay: the handler\")\n}\n",
    ] {
        assert!(paying.contains(carried), "the part carries `{carried}`: {paying}");
    }
    assert!(!paying.contains("pub struct Order"), "the type is the first slice's: {paying}");
    for (path, held) in ["Cargo.toml", "src/lib.rs"].iter().zip(root_lists) {
        assert_eq!(text(&project, path), held, "`{path}` already names the stem and stands");
    }
    let tests = text(&project, "crates/orders/tests/paying.rs");
    for carried in [
        "use axum::http::header::CONTENT_TYPE;\n",
        "    let id = \"<id>\";\n    let runtime = boot(backends().await).await;\n    let \
         request = Request::post(format!(\"/orders/{id}/pay\"))\n        .header(CONTENT_TYPE, \
         \"application/json\")\n        .body(Bytes::from(\"{}\"))\n        \
         .expect(\"request\");\n    let (status, body) = call(&runtime, request).await;\n",
    ] {
        assert!(tests.contains(carried), "the tests carry `{carried}`: {tests}");
    }

    let brief = &model.seen()[0].messages[0];
    for carried in [
        "- `crates/orders/Cargo.toml`: held.",
        "- `crates/orders/build.rs`, `crates/orders/guest.rs`, \
         `crates/orders/tests/support/mod.rs`: held, the stem's component harness \
         (`boot(backends)`); leave them as they stand.",
        "- `crates/orders/src/lib.rs`: held, `pub mod paying;` and `paying::handlers()` added \
         to its lists.",
        "- `crates/orders/src/paying.rs`: scaffolded. Fill its markers, listed below, through \
         `edit_files`.",
        "- `Cargo.toml`, `src/lib.rs`: the stem's lines already held:",
        "fill `PayInput` and `PayOutput` with the wire's fields, then replace this block with \
         the body. Its `Ok` is answered `200` as JSON; for another status, change the return \
         type to `Result<(StatusCode, Json<PayOutput>)>` and answer the pair, as the handlers \
         reference shows.",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// A stem's lines in the root lists are each one line added under the
// list's anchor and nothing else of the seed changed, so two stems first
// listed in one wave each add their line and the engine's union keeps both;
// the router's array stays one entry per line under the comment that heads
// it, however few entries it holds, and a second stem lands under the first.
#[tokio::test]
async fn second_stem() {
    let project = omnia_tree().await;
    let seed = omnia_seed("src/lib.rs");
    let first = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &first, &omnia_slice()).await.expect("the first stem's turn");
    first.assert_exhausted();
    let after_orders = text(&project, "src/lib.rs");

    let mut slice = slice_for("billing", &["billing.charge"]);
    slice.requirements[0].trigger = Some(routed("POST", "/charges"));
    slice.brief = vec!["Takes charges.".to_owned()];
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &model, &slice).await.expect("the second stem's turn");
    model.assert_exhausted();

    let added = |held: &str, now: &str| -> Vec<String> {
        now.lines()
            .filter(|line| !held.lines().any(|kept| kept == *line))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(
        added(&seed, &after_orders),
        ["        orders::handlers(),"],
        "the first stem's entry is one line added to the seed's array"
    );
    let root = text(&project, "src/lib.rs");
    assert_eq!(
        added(&after_orders, &root),
        ["        billing::handlers(),"],
        "the second stem's entry is one line added under the first"
    );
    assert_eq!(
        root,
        omnia_root_with_orders().replace(
            "        orders::handlers(),\n",
            "        orders::handlers(),\n        billing::handlers(),\n"
        ),
        "the array stays one entry per line under its comment"
    );
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders().replace(
            OMNIA_PATH_CRATE_ANCHOR,
            &format!("{OMNIA_PATH_CRATE_ANCHOR}billing = {{ path = \"crates/billing\" }}\n")
        ),
        "the root manifest's list holds the second stem's line where it sorts"
    );
    let brief = &model.seen()[0].messages[0];
    assert!(
        brief.contains(
            "- `Cargo.toml`, `src/lib.rs`: the stem's lines added: `billing = { path = \
             \"crates/billing\" }` in `Cargo.toml`, `billing::handlers()` in `src/lib.rs`."
        ),
        "the brief names the second stem's lines as added: {brief}"
    );
}

// A rule every route obeys that the plan's brief hands to `start`, or the
// design states as a gate or an error mapping, is the slice's to apply, so
// the brief says so, quotes the design's paragraphs on it, and lists the
// `pub fn`s the stems already in the tree export for it; a heading, a type
// block, and a paragraph naming a bearer alone are no rule.
#[tokio::test]
async fn start_rules() {
    let project = omnia_tree().await;
    let first = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &first, &omnia_slice()).await.expect("the first stem's turn");
    first.assert_exhausted();
    let module_edited = format!(
        "{OMNIA_MODULE}\n/// Checks the bearer against the deployment's token.\n///\n/// # \
         Errors\n///\n/// `unauthorized` for a bearer the deployment does not hold.\npub fn \
         authenticate(bearer: Option<&str>) -> Result<()> {{\n    let _ = bearer;\n    Ok(())\n}}\
         \n\nfn private_helper() {{}}\n"
    );
    project.write("crates/orders/src/reading.rs", module_edited.as_bytes());

    let mut slice = slice_for("payments", &["payments.charge"]);
    slice.requirements[0].trigger = Some(routed("POST", "/charges"));
    slice.brief = vec![
        "Takes charges. Assumes bearer authentication and the error mapping from `start`."
            .to_owned(),
    ];
    slice.design = "# Design\n\n## Authentication\n\nEvery route authenticates the request by \
                    its bearer before it reads the body.\n\n## Errors\n\nAn error answers \
                    `invalid-request` as 400, `not-found` as 404, and `conflict` as 409.\n\n## \
                    Data types\n\nType: payments.Charge\n```\ninterface Charge {\n  // an error \
                    here is 400 or 409\n  amount: number;\n}\n```\n\n## Transport\n\nThe bearer \
                    is read from the `Authorization` header.\n"
        .to_owned();
    let model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &model, &slice).await.expect("the second stem's turn");
    model.assert_exhausted();

    let brief = &model.seen()[0].messages[0];
    for carried in [
        "The rules every route obeys are this part's to apply: there is no `start` crate, so a \
         gate on the request or a mapping of failures to wire codes that the plan or the design \
         says `start` applies to this part's routes is written here. A gate is one `pub fn` of \
         the first stem that needs it, called at the top of each handler it guards; a later \
         stem depends on that crate (`<stem> = { path = \"../<stem>\" }` under its \
         `[dependencies]`) and calls it rather than writing its own.",
        "`Error::bad_request(\"<code>\", ..)` over the macro, which spells the default; a \
         status the host's `Error` lacks (`401`) is the part's own error type",
        "since axum's own rejection answers `422`, or a plain `400`, for a field that is missing \
         or malformed.\n\nThe design says of them:\n\n> Every route authenticates the request by \
         its bearer before it reads the body.\n\n> An error answers `invalid-request` as 400, \
         `not-found` as 404, and `conflict` as 409.\n\nExported by the stems already in the \
         tree, to call rather than write again:\n\n- `orders::reading::authenticate` \
         (`crates/orders/src/reading.rs:",
        "): `pub fn authenticate(bearer: Option<&str>) -> Result<()>` — Checks the bearer against \
         the deployment's token.\n\nThe check:",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
    for absent in
        ["> ## ", "> Type: ", "> interface Charge", "> The bearer is read", "private_helper"]
    {
        assert!(!brief.contains(absent), "no `{absent}` among the rules: {brief}");
    }
    assert!(!brief.contains("The gate under"), "a rule naming no prefix lays no gate: {brief}");
}
