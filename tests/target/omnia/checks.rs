use super::{
    OMNIA_ENTRY, OMNIA_FAILED, OMNIA_FUNCTION_MARKER, OMNIA_HANDLER_FILLED, OMNIA_HANDLER_MARKER,
    OMNIA_MANIFEST, OMNIA_MODULE, OMNIA_PART, OMNIA_PATH_CRATE_ANCHOR, OMNIA_PATH_CRATE_LINE,
    OMNIA_PIN, OMNIA_PIN_EDITED, OMNIA_ROOT_ANCHOR, OMNIA_TABLE_LINE, OMNIA_TEST_FILLED,
    OMNIA_TEST_MARKER, OMNIA_TESTS, declare_module, fill_function, line_of,
    omnia_manifest_with_orders, omnia_root_with_orders, omnia_seed, omnia_slice, omnia_tree,
};
use crate::{
    Edit, File, OMNIA, PASSED, Scratch, ScriptedModel, correction, delete_files, edit_files,
    files_under, slice_for, text, write_files,
};

// A turn that covers a requirement whose marker still stands is refused
// with the marker's line named, fills it, and is accepted; a requirement
// left out of `covered` keeps its marker unrefused.
#[tokio::test]
async fn marker_left() {
    let project = omnia_tree().await;
    let slice = slice_for("orders-reading", &["orders.get-id.return-order", "orders.count"]);
    let first = r#"{"covered": ["REQ-001", "REQ-002"], "written": []}"#;
    let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let model =
        ScriptedModel::answering([first, repaired]).calling(1, [edit_files([fill_function()])]);

    let report =
        OMNIA.build_slice(&project, &model, &slice).await.expect("the filled tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "a covered requirement is implemented, so no marker of its stands",
        "crates/orders/src/reading.rs:12: REQ-001 is covered and its marker stands",
        "crates/orders/src/reading.rs:22: REQ-002 is covered and its marker stands",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    assert_eq!(report.covered, ["REQ-001"], "the requirement left out keeps its marker");
    assert!(
        text(&project, "crates/orders/src/reading.rs").contains("todo!(\"REQ-002 orders.count"),
        "the uncovered requirement's marker stands"
    );
}

// A turn that covers a requirement whose scenario's test is still ignored,
// or still holds its marker, is refused with the test named, fills it and
// drops the `#[ignore]` line, and is accepted.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "untested_scenarios refusals are exercised in consecutive rounds"
)]
async fn scenario_check() {
    let project = omnia_tree().await;
    let half_filled = "#[ignore = \"REQ-001 An order is returned by its id: unfilled\"]\nasync fn \
                       an_order_is_returned_by_its_id() {\n    assert_eq!(1 + 1, 2);\n}\n";
    let first = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
    let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
    let model = ScriptedModel::answering([first, first, repaired])
        .calling(
            0,
            [edit_files([Edit::new(
                "crates/orders/src/reading.rs",
                OMNIA_HANDLER_MARKER,
                OMNIA_HANDLER_FILLED,
            )])],
        )
        .calling(
            1,
            [edit_files([Edit::new(
                "crates/orders/tests/reading.rs",
                OMNIA_TEST_MARKER,
                half_filled,
            )])],
        )
        .calling(
            2,
            [edit_files([Edit::new(
                "crates/orders/tests/reading.rs",
                half_filled,
                OMNIA_TEST_FILLED,
            )])],
        );

    let report = OMNIA
        .build_slice(&project, &model, &omnia_slice())
        .await
        .expect("the filled tree is accepted");
    model.assert_exhausted();

    let refused: Vec<String> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "check")
        .filter_map(|exchange| exchange.outcome.err())
        .collect();
    let [scaffolded, half] = refused.as_slice() else {
        panic!("two candidates are refused: {refused:?}");
    };
    let ignored = "crates/orders/tests/reading.rs:41: REQ-001 is covered and the test \
                   `an_order_is_returned_by_its_id` of its scenario `An order is returned by its \
                   id` is ignored";
    let marker = "crates/orders/tests/reading.rs:48: REQ-001 is covered and the test \
                  `an_order_is_returned_by_its_id` of its scenario `An order is returned by its \
                  id` holds its marker";
    for correction in [scaffolded, half] {
        assert!(
            correction.contains("a covered requirement's scenarios are tests that run and pass")
                && correction.contains(ignored),
            "the correction carries `{ignored}`: {correction}"
        );
    }
    assert!(scaffolded.contains(marker), "the scaffolded test holds its marker: {scaffolded}");
    assert!(!half.contains("holds its marker"), "the half-filled test has none: {half}");
    assert_eq!(report.covered, ["REQ-001"]);
    assert_eq!(
        text(&project, "crates/orders/tests/reading.rs"),
        OMNIA_TESTS.replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        "the test runs"
    );

    {
        let project = omnia_tree().await;
        let attributed_marker = format!("#[tokio::test]\n{OMNIA_TEST_MARKER}");
        let attributed_filled = format!("#[tokio::test]\n{OMNIA_TEST_FILLED}");
        let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(
                0,
                [edit_files([
                    Edit::new(
                        "crates/orders/src/reading.rs",
                        OMNIA_HANDLER_MARKER,
                        OMNIA_HANDLER_FILLED,
                    ),
                    Edit::new(
                        "crates/orders/tests/reading.rs",
                        &attributed_marker,
                        OMNIA_TEST_FILLED,
                    ),
                ])],
            )
            .calling(
                1,
                [edit_files([Edit::new(
                    "crates/orders/tests/reading.rs",
                    OMNIA_TEST_FILLED,
                    &attributed_filled,
                )])],
            );

        let report = OMNIA
            .build_slice(&project, &model, &omnia_slice())
            .await
            .expect("the attributed tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        let unattributed = "crates/orders/tests/reading.rs:39: REQ-001 is covered and the test \
                            `an_order_is_returned_by_its_id` of its scenario `An order is returned \
                            by its id` carries no `#[tokio::test]`";
        assert!(
            fix.contains("a covered requirement's scenarios are tests that run and pass")
                && fix.contains(unattributed),
            "the correction carries `{unattributed}`: {fix}"
        );
        assert!(!fix.contains("is ignored"), "the filled test is not ignored: {fix}");
        assert!(!fix.contains("holds its marker"), "the filled test holds none: {fix}");
        assert_eq!(report.covered, ["REQ-001"]);
        assert_eq!(
            text(&project, "crates/orders/tests/reading.rs"),
            OMNIA_TESTS.replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
            "the test runs under its attribute"
        );
    }

    {
        let project = omnia_tree().await;
        let with_placeholder = "async fn an_order_is_returned_by_its_id() {\n    let id = \"<id>\";\n    \
                                let runtime = boot(backends().await).await;\n    let request = \
                                Request::get(format!(\"/orders/{id}\"))\n        \
                                .body(Bytes::new())\n        .expect(\"request\");\n    let (status, \
                                body) = call(&runtime, request).await;\n    runtime.shutdown();\n    \
                                assert_eq!(status, StatusCode::OK);\n    assert_eq!(body[\"id\"], \
                                \"42\");\n}\n";
        let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(
                0,
                [edit_files([
                    Edit::new(
                        "crates/orders/src/reading.rs",
                        OMNIA_HANDLER_MARKER,
                        OMNIA_HANDLER_FILLED,
                    ),
                    Edit::new(
                        "crates/orders/tests/reading.rs",
                        OMNIA_TEST_MARKER,
                        with_placeholder,
                    ),
                ])],
            )
            .calling(
                1,
                [edit_files([Edit::new(
                    "crates/orders/tests/reading.rs",
                    with_placeholder,
                    OMNIA_TEST_FILLED,
                )])],
            );

        let report = OMNIA
            .build_slice(&project, &model, &omnia_slice())
            .await
            .expect("the concrete-id test is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        let placeholder = "crates/orders/tests/reading.rs:41: REQ-001 is covered and the test \
                           `an_order_is_returned_by_its_id` of its scenario `An order is returned by \
                           its id` leaves the placeholder `\"<id>\"` unfilled";
        assert!(
            fix.contains("a covered requirement's scenarios are tests that run and pass")
                && fix.contains(placeholder),
            "the correction carries `{placeholder}`: {fix}"
        );
        assert_eq!(report.covered, ["REQ-001"]);
        assert_eq!(
            text(&project, "crates/orders/tests/reading.rs"),
            OMNIA_TESTS.replace(OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
            "the placeholder is replaced"
        );
    }
}

// A file the turn writes outside the slice's crates — a note at the root, a
// module under the seed's `common` — is a stray refused with its path, while
// a second module under the slice's own stem, declared in its entry, and the
// lockfile the checks write pass; the turn removes the strays and is
// accepted.
#[tokio::test]
async fn stray_files() {
    let project = omnia_tree().await;
    let written = [
        File::new("NOTES.md", "# Working notes\n"),
        File::new("crates/common/src/orders.rs", "//! Misplaced.\n"),
        File::new("crates/orders/src/pricing.rs", "//! Prices an order.\n"),
        File::new("Cargo.lock", "# generated\n"),
    ];
    let first = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/src/pricing.rs", "NOTES.md", "crates/common/src/orders.rs"]}"#;
    let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/src/pricing.rs"]}"#;
    let model = ScriptedModel::answering([first, repaired])
        .calling(
            0,
            [
                write_files(written),
                edit_files([fill_function()]),
                declare_module("orders", "reading", "pricing"),
            ],
        )
        .calling(1, [delete_files(["NOTES.md", "crates/common/src/orders.rs"])]);

    let report = OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "a slice lands in its own stems' crates and the lines it adds to the lists, and nothing \
         beside them",
        "NOTES.md: written beside the slice",
        "crates/common/src/orders.rs: written beside the slice",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["crates/orders/src/pricing.rs:", "Cargo.lock"] {
        assert!(!correction.contains(absent), "`{absent}` is no stray: {correction}");
    }
    assert!(project.read("NOTES.md").is_none(), "the stray is removed");
    assert_eq!(report.covered, ["REQ-001"]);
    assert_eq!(
        report.written,
        [
            "Cargo.lock",
            "crates/orders/src/lib.rs",
            "crates/orders/src/pricing.rs",
            "crates/orders/src/reading.rs"
        ],
        "the report names what the tools wrote and the tree holds"
    );
}

// A slice of `start` requirements alone, none carrying a route, lays no stem
// and opens no turn: the seed and the host are the program's start, so the
// build answers an empty report over the tree as the init left it.
#[tokio::test]
async fn start_only() {
    let project = omnia_tree().await;
    let slice = slice_for("start", &["start.refuse-without-secret", "start.listen-port"]);
    let before = files_under(project.path());
    let model = ScriptedModel::default();

    let report = OMNIA.build_slice(&project, &model, &slice).await.expect("built with no turn");
    model.assert_exhausted();

    assert!(model.seen().is_empty(), "no completion is opened");
    assert!(report.covered.is_empty(), "nothing is covered: {:?}", report.covered);
    assert!(report.written.is_empty(), "nothing is written: {:?}", report.written);
    assert_eq!(files_under(project.path()), before, "the tree stands as the init left it");
    assert_eq!(
        text(&project, "crates/common/src/topic.rs"),
        omnia_seed("crates/common/src/topic.rs"),
        "the topic table stands"
    );
}

#[tokio::test]
async fn verify() {
    OMNIA.failed(&omnia_tree().await, OMNIA_FAILED).await;
}

// A verify whose repair changed a static file, over a tree that lacks
// another, is refused with each named: the lines to put back for the one,
// the template's body whole for the other, since the turn has no other way
// to write it. The repair puts both back and the verdict is accepted over the
// tree as the template spells it.
#[tokio::test]
async fn static_drift() {
    let project = omnia_tree().await;
    std::fs::remove_file(project.path().join("examples/runtime.rs"))
        .expect("the seed scaffolded it");
    let common = omnia_seed("crates/common/src/lib.rs");
    let first = common.lines().next().expect("the common entry opens with a line");
    let runtime = omnia_seed("examples/runtime.rs");
    let model = ScriptedModel::answering([PASSED, PASSED])
        .calling(
            0,
            [edit_files([Edit::new("crates/common/src/lib.rs", first, "//! Edited by a repair.")])],
        )
        .calling(
            1,
            [
                write_files([File::new("examples/runtime.rs", &runtime)]),
                edit_files([Edit::new(
                    "crates/common/src/lib.rs",
                    "//! Edited by a repair.",
                    first,
                )]),
            ],
        );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    for line in [
        "`crates/common/src/lib.rs` is a static file of the template and differs from how the \
         template spells it",
        &format!("- {first}"),
        "+ //! Edited by a repair.",
        "`examples/runtime.rs` is a static file of the template the tree lacks",
        runtime.lines().next().expect("the runtime opens with a line"),
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for path in ["crates/common/src/lib.rs", "examples/runtime.rs"] {
        assert_eq!(text(&project, path), omnia_seed(path), "`{path}` is the template's again");
    }
}

// The root manifest is held to the seed outside its stem list by the
// adapter, not by the merge: a slice that edits a pin beside the stem's
// line the adapter added is refused with the pin's lines named, puts it
// back, and its accepted report carries the manifest with the stem's line
// kept.
#[tokio::test]
async fn root_manifest() {
    let project = omnia_tree().await;
    let report =
        r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "Cargo.toml"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([fill_function(), Edit::new("Cargo.toml", OMNIA_PIN, OMNIA_PIN_EDITED)])],
        )
        .calling(1, [edit_files([Edit::new("Cargo.toml", OMNIA_PIN_EDITED, OMNIA_PIN)])]);

    let report = OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "the root `Cargo.toml` changed outside its stem list".to_owned(),
        format!("- {}", OMNIA_PIN.trim_end()),
        format!("+ {}", OMNIA_PIN_EDITED.trim_end()),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    assert!(
        !correction.contains(OMNIA_PATH_CRATE_LINE.trim_end()),
        "the stem's line is the list's and no drift: {correction}"
    );
    assert!(report.written.iter().any(|path| path == "Cargo.toml"), "the manifest is reported");
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders(),
        "the pin stands as the seed spells it and the stem's line is kept"
    );
}

// A `crates/start/` crate and a stem's module that runs the process are
// refused at a wave's verify with every line named, whatever the checks
// answered, a stem's tests unread, and the crate and the module removed are
// the repair. What a module reaches past the host is the workspace's lints'
// to refuse, in the loop, and no rule of the adapter's.
#[tokio::test]
async fn verify_process() {
    let project = omnia_tree().await;
    project.write("crates/start/Cargo.toml", "[package]\nname = \"start\"\n");
    project.write("crates/start/src/lib.rs", "//! The `start` stem.\n");
    project.write("crates/orders/Cargo.toml", OMNIA_MANIFEST);
    project.write(
        "crates/orders/src/consuming.rs",
        "#![allow(clippy::pedantic)]\n//! Consumes orders.\n\nuse std::env;\n\npub fn consume() {\n    let _ = env::var(\"PORT\");\n    tokio::spawn(async {});\n    std::thread::sleep(std::time::Duration::from_secs(1));\n}\n",
    );
    project.write(
        "crates/orders/src/main_loop.rs",
        "//! The loop.\n\npub fn run() {\n    loop {}\n}\n",
    );
    project.write("crates/orders/tests/runner.rs", "#[test]\nfn run() {}\n");
    let removed =
        ["crates/start/Cargo.toml", "crates/start/src/lib.rs", "crates/orders/src/main_loop.rs"];
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(1, [delete_files(removed)]);

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    for line in [
        "`crates/start/` is written for `start`, which the seed and the host are and no crate of \
         the tree ever is",
        "crates/start/Cargo.toml\ncrates/start/src/lib.rs",
        "a module is the process the source was",
        "crates/orders/src/main_loop.rs:3: a run of its own (`fn run`)",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["main_loop.rs:4", "consuming.rs", "tests/"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    for path in removed {
        assert!(project.read(path).is_none(), "`{path}` is removed");
    }
}

// A root-manifest entry naming a crate the tree lacks, which the template's
// drift rule keeps by its shape, is refused at a wave's verify with its line
// named; the turn drops it, and the manifest stands as the seed spells it.
// An entry whose crate stands is no finding.
#[tokio::test]
async fn dangling_crate() {
    let project = omnia_tree().await;
    project.write("crates/orders/Cargo.toml", OMNIA_MANIFEST);
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n");
    let start_path = "start = { path = \"crates/start\" }\n";
    let manifest = omnia_seed("Cargo.toml").replace(
        OMNIA_PATH_CRATE_ANCHOR,
        &format!("{OMNIA_PATH_CRATE_ANCHOR}{OMNIA_PATH_CRATE_LINE}{start_path}"),
    );
    let number =
        manifest.lines().position(|line| line == start_path.trim_end()).expect("the line") + 1;
    project.write("Cargo.toml", &manifest);
    let model = ScriptedModel::answering([PASSED, PASSED])
        .calling(1, [edit_files([Edit::new("Cargo.toml", start_path, "")])]);

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    for line in [
        "the root manifest's stem list names a crate the tree holds for each stem, and no other"
            .to_owned(),
        format!("Cargo.toml:{number}: `start` names `crates/start`, which the tree lacks"),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["`orders` names", "`common` names", "changed outside its stem list"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    assert_eq!(
        text(&project, "Cargo.toml"),
        omnia_manifest_with_orders(),
        "the dangling line is gone and the stem's stands"
    );
}

// A required setting read through `config::require` or `config::get` under a
// `pub(crate) const` key, or under a key spelled at the read, is refused at a
// wave's verify with each read's line named, while a read whose failure the
// body handles is an optional setting and no finding; declaring the part's
// settings struct and loading it once is the repair.
#[tokio::test]
async fn old_settings() {
    let project = omnia_tree().await;
    let scaffold = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &scaffold, &omnia_slice()).await.expect("a turn filling nothing");
    scaffold.assert_exhausted();
    let path_constant = "pub(crate) const ORDERS_ID: &str = \"/orders/{id}\";\n";
    let key = "pub(crate) const ORDERS_RATE_URL: &str = \"ORDERS_RATE_URL\";\n";
    let reads = "    let rate_url: String = config::require(ORDERS_RATE_URL).await?;\n    let \
                 token = config::get(\"ORDERS_TOKEN\")\n        .await?\n        .ok_or_else(|| \
                 bad_request!(\"missing ORDERS_TOKEN\"))?;\n    let region = \
                 config::get(\"ORDERS_REGION\").await?;\n    let _ = (&id, &rate_url, &token, \
                 &region);\n    Ok(Json(ReadOutput {}))\n";
    let imported = "use omnia_sdk::{Handlers, Result, bad_request, config};\n";
    let module = text(&project, "crates/orders/src/reading.rs")
        .replace(path_constant, &format!("{path_constant}\n{key}"))
        .replace(OMNIA_HANDLER_MARKER, reads)
        .replace("use omnia_sdk::{Handlers, Result};\n", imported);
    project.write("crates/orders/src/reading.rs", &module);
    let settings = "// The settings the part reads: `ORDERS_RATE_URL`, \
                    `ORDERS_TOKEN`.\n#[derive(Debug, Settings)]\n#[setting(prefix = \
                    \"ORDERS_\")]\npub(crate) struct ReadingSettings {\n    rate_url: String,\n    \
                    token: String,\n}\n";
    let loaded = "    let settings = ReadingSettings::load().await?;\n    let region = \
                  config::get(\"ORDERS_REGION\").await?;\n    let _ = (&id, &settings.rate_url, \
                  &settings.token, &region);\n    Ok(Json(ReadOutput {}))\n";
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files([
            Edit::new("crates/orders/src/reading.rs", key, settings),
            Edit::new("crates/orders/src/reading.rs", reads, loaded),
            Edit::new(
                "crates/orders/src/reading.rs",
                imported,
                "use omnia_sdk::{Handlers, Result, Settings, config};\n",
            ),
        ])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the declared tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    let constant_at = line_of(&module, "config::require(ORDERS_RATE_URL)");
    let spelled_at = line_of(&module, "config::get(\"ORDERS_TOKEN\")");
    for line in [
        "a deployment setting a part requires is a field of its `#[derive(Settings)]` struct, \
         loaded once with `<Part>Settings::load().await?`"
            .to_owned(),
        format!(
            "crates/orders/src/reading.rs:{constant_at}: a required setting is read under the \
             `pub(crate) const ORDERS_RATE_URL` key"
        ),
        format!(
            "crates/orders/src/reading.rs:{spelled_at}: a required setting is read under \
             `\"ORDERS_TOKEN\"` spelled at the read"
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    assert!(!correction.contains("ORDERS_REGION"), "an optional read is no finding: {correction}");
    let repaired = text(&project, "crates/orders/src/reading.rs");
    assert!(
        repaired.contains(settings)
            && repaired.contains(loaded)
            && !repaired.contains("config::require"),
        "{repaired}"
    );
}

// A module under a stem's `src/` that runs the process is refused at the
// build rather than left to a wave's verify, the module to remove named
// once; the slice's own turn deletes it, and the accepted report names what
// the tree still holds.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "simulated_process refuses stem modules and start crates in one scenario"
)]
async fn build_process() {
    let project = omnia_tree().await;
    let written = [File::new(
        "crates/orders/src/runner.rs",
        "//! Runs the process (`fn start` in `struct App`).\n\n/// Run it.\npub fn run() {\n    \
         loop {}\n}\n",
    )];
    let listed = Edit::new(
        "crates/orders/src/lib.rs",
        "pub mod reading;\n",
        "pub mod reading;\npub mod runner;\n",
    );
    let first = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/lib.rs", "crates/orders/src/reading.rs", "crates/orders/src/runner.rs"]}"#;
    let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/lib.rs", "crates/orders/src/reading.rs"]}"#;
    let model = ScriptedModel::answering([first, repaired])
        .calling(0, [write_files(written), edit_files([fill_function(), listed])])
        .calling(
            1,
            [
                edit_files([Edit::new("crates/orders/src/lib.rs", "pub mod runner;\n", "")]),
                delete_files(["crates/orders/src/runner.rs"]),
            ],
        );

    let report = OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let fix = correction(&model);
    for line in [
        "a module is the process the source was",
        "crates/orders/src/runner.rs:4: a run of its own (`fn run`)",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    for absent in ["runner.rs:1", "runner.rs:5", "reading.rs:1"] {
        assert!(!fix.contains(absent), "`{absent}` is no finding: {fix}");
    }
    assert!(project.read("crates/orders/src/runner.rs").is_none(), "the module is removed");
    assert!(
        !report.written.iter().any(|path| path == "crates/orders/src/runner.rs"),
        "a removed module is not reported: {:?}",
        report.written
    );

    {
        let project = omnia_tree().await;
        let start_path = "start = { path = \"crates/start\" }\n";
        let written = [
            File::new("crates/start/Cargo.toml", "[package]\nname = \"start\"\n"),
            File::new(
                "crates/start/src/lib.rs",
                "//! The `start` stem.\n\npub mod start;\n\n/// The stem's handlers.\npub fn \
                 handlers() -> omnia_sdk::Handlers {\n    \
                 omnia_sdk::Handlers::from([start::handlers()])\n}\n",
            ),
            File::new(
                "crates/start/src/start.rs",
                "//! Startup helper.\n\nuse omnia_sdk::{config, keyvalue};\n\npub const \
                 START_BROKER_URL: &str = \"START_BROKER_URL\";\npub const TABLE_KEY: &str = \
                 \"start.table\";\n\n/// Probe readiness.\npub async fn ready() -> \
                 omnia_sdk::Result<Vec<String>> {\n    let _: Option<String> = \
                 config::get(START_BROKER_URL).await?;\n    match \
                 keyvalue::default().await?.read(TABLE_KEY).await? {\n        Some(_) => \
                 Ok(Vec::new()),\n        None => Ok(Vec::new()),\n    }\n}\n",
            ),
            File::new(
                "crates/start-prefetch/src/lib.rs",
                "//! Prefetches stops.\n\nuse omnia_sdk::{identity, keyvalue};\n\n/// Load the \
                 stops into the store.\npub async fn load_stops(stops: &[u8]) -> \
                 omnia_sdk::Result<()> {\n    let _ = identity::access_token(\"orders\").await?;\n    \
                 keyvalue::default().await?.write(\"orders.stops\", stops, None).await\n}\n",
            ),
        ];
        let first = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/start/Cargo.toml", "crates/start/src/lib.rs", "crates/start/src/start.rs", "crates/start-prefetch/src/lib.rs", "Cargo.toml"]}"#;
        let repaired = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#;
        let model = ScriptedModel::answering([first, repaired])
            .calling(
                0,
                [
                    write_files(written),
                    edit_files([
                        fill_function(),
                        Edit::new(
                            "Cargo.toml",
                            OMNIA_PATH_CRATE_ANCHOR,
                            format!("{OMNIA_PATH_CRATE_ANCHOR}{start_path}"),
                        ),
                    ]),
                ],
            )
            .calling(
                1,
                [
                    edit_files([Edit::new("Cargo.toml", start_path, "")]),
                    delete_files([
                        "crates/start/Cargo.toml",
                        "crates/start/src/lib.rs",
                        "crates/start/src/start.rs",
                        "crates/start-prefetch/src/lib.rs",
                    ]),
                ],
            );

        let report = OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        for line in [
            "`crates/start/` is written for `start`, which the seed and the host are and no crate of \
             the tree ever is",
            "crates/start-prefetch/src/lib.rs\ncrates/start/Cargo.toml\ncrates/start/src/lib.rs\n\
             crates/start/src/start.rs",
        ] {
            assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
        }
        for absent in [
            "`start::handlers()`",
            "crates/start/src/lib.rs:",
            "crates/start/src/start.rs:",
            "crates/start-prefetch/src/lib.rs:",
        ] {
            assert!(!fix.contains(absent), "`{absent}` is no finding: {fix}");
        }
        assert!(project.read("crates/start/src/start.rs").is_none(), "`crates/start/` is removed");
        assert!(
            project.read("crates/start-prefetch/src/lib.rs").is_none(),
            "`crates/start-prefetch/` is removed"
        );
        assert!(
            !report.written.iter().any(|path| path.starts_with("crates/start")),
            "removed `crates/start*` files are not reported: {:?}",
            report.written
        );
    }
}

// A stem's manifest that does not inherit the workspace's lints, as one the
// turn edited from the `[lints]` table the adapter scaffolded to a
// `lints.workspace = true` key under `[package]`, is refused at the build
// with the manifest named, since the lints are the host boundary and reach a
// crate through `[lints]` alone. The turn puts the `[lints]` table back and
// the report is accepted.
#[tokio::test]
async fn stem_manifest() {
    let project = omnia_tree().await;
    let linted = "version.workspace = true\n\n[lints]\nworkspace = true\n";
    let unlinted = "version.workspace = true\nlints.workspace = true\n";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/Cargo.toml", "crates/orders/src/reading.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([
                fill_function(),
                Edit::new("crates/orders/Cargo.toml", linted, unlinted),
            ])],
        )
        .calling(1, [edit_files([Edit::new("crates/orders/Cargo.toml", unlinted, linted)])]);

    OMNIA.build(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let fix = correction(&model);
    for line in [
        "a stem's manifest changes only inside `[dependencies]`",
        "`crates/orders/Cargo.toml`:",
        "- [lints]",
        "- workspace = true",
        "+ lints.workspace = true",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        text(&project, "crates/orders/Cargo.toml"),
        OMNIA_MANIFEST,
        "the manifest inherits the lints as the adapter scaffolded it"
    );

    {
        let project = omnia_tree().await;
        let doubles = "tokio.workspace = true\n";
        let widened = "tokio.workspace = true\nhttp.workspace = true\n";
        let fixed = "serde_json.workspace = true\n";
        let moved = "serde_json.workspace = true\nhttp.workspace = true\n";
        let using = "    let _ = http::StatusCode::OK;\n    Ok(())\n";
        let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/Cargo.toml", "crates/orders/src/reading.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(
                0,
                [edit_files([
                    Edit::new("crates/orders/src/reading.rs", OMNIA_FUNCTION_MARKER, using),
                    Edit::new("crates/orders/Cargo.toml", doubles, widened),
                ])],
            )
            .calling(
                1,
                [edit_files([
                    Edit::new("crates/orders/Cargo.toml", widened, doubles),
                    Edit::new("crates/orders/Cargo.toml", fixed, moved),
                ])],
            );

        OMNIA.build(&project, &model).await.expect("the moved line is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        for line in [
            "a stem's manifest changes only inside `[dependencies]`: `[package]`, `[lints]` with \
             `workspace = true`, `[[example]]`, `[build-dependencies]`, and \
             `[target.'cfg(not(target_arch = \"wasm32\"))'.dev-dependencies]` stand as the \
             adapter scaffolded them",
            "a crate a test alone needs (`http`, `jiff`, `uuid`) is never an extra dev-dependency",
            "`crates/orders/Cargo.toml`:\n+ http.workspace = true",
        ] {
            assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
        }
        assert_eq!(
            text(&project, "crates/orders/Cargo.toml"),
            format!("{OMNIA_MANIFEST}http.workspace = true\n"),
            "the test's crate is the last `[dependencies]` line"
        );
    }
}

// A `Deserialize` struct under a stem's `src/` whose body holds a single
// `data` field — wrapping an HTTP response in the source client's
// `response.data` property — is refused at the build with its path and line
// named, while a multi-field `Deserialize` struct and a struct without
// `Deserialize` pass. The slice's own turn removes the wrapper structs, and
// the accepted report names the module.
#[tokio::test]
async fn data_wrapper() {
    let project = omnia_tree().await;
    let wrapped = "#[derive(Debug, Clone, Deserialize)]\npub struct StopsResponse {\n    \
                   #[serde(default)]\n    pub data: Vec<Stop>,\n}\n\n#[derive(Deserialize)]\n\
                   struct AllocationsResponse {\n    data: Allocations,\n}\n";
    let direct = "/// Vehicles allocated to a trip.\n#[derive(Debug, Clone, Deserialize)]\npub \
                  struct Allocations {\n    /// All vehicle allocations.\n    #[serde(default)]\n    \
                  pub all: Vec<String>,\n}\n\n#[derive(Deserialize)]\nstruct Published {\n    \
                  pubdata: String,\n}\n";
    let module = |body: &str| {
        format!(
            "//! Fetches stops and allocations.\n\nuse serde::Deserialize;\n\n/// A GTFS \
             stop.\n#[derive(Debug, Clone, Deserialize)]\npub struct Stop {{\n    /// The stop \
             code.\n    pub stop_code: String,\n    /// The stop latitude.\n    pub stop_lat: \
             f64,\n}}\n\n/// Raw bytes held in memory.\npub struct Holder {{\n    /// The \
             bytes.\n    pub data: Vec<u8>,\n}}\n\n{body}"
        )
    };
    let first_tree = module(&format!("{wrapped}\n{direct}"));
    let written = [File::new("crates/stops/src/client.rs", &first_tree)];
    let report = r#"{"covered": [], "written": ["crates/stops/src/client.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(0, [write_files(written), declare_module("stops", "fetching", "client")])
        .calling(
            1,
            [edit_files([Edit::new("crates/stops/src/client.rs", format!("{wrapped}\n"), "")])],
        );

    let slice = slice_for("stops-fetching", &["stops.fetch"]);
    let accepted =
        OMNIA.build_slice(&project, &model, &slice).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "a struct wraps an HTTP response in a single `data` field",
        "crates/stops/src/client.rs:21: response wrapper struct `StopsResponse` wraps a single \
         `data` field",
        "crates/stops/src/client.rs:27: response wrapper struct `AllocationsResponse` wraps a \
         single `data` field",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["`Stop`", "`Holder`", "`Allocations`", "`Published`"] {
        assert!(!correction.contains(absent), "{absent} is no finding: {correction}");
    }
    assert!(
        !text(&project, "crates/stops/src/client.rs").contains("StopsResponse"),
        "the wrapper struct is removed"
    );
    assert!(
        accepted.written.iter().any(|path| path == "crates/stops/src/client.rs"),
        "the module is reported: {:?}",
        accepted.written
    );
}

// A read of the store under a constant key whose miss is answered empty
// anywhere in the function that reads — a `None` arm answered as an empty
// map seven lines below it — is refused at the build with the answer named
// at its line and the read's beside it, while a read under a key built from
// the input, one whose miss fetches and stores the table, and a default on
// the hit's own arm, which decodes what the store held, pass. The slice's
// own turn writes the fetch into the read, and the accepted report names the
// module.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "empty_misses spellings are verified across consecutive build turns"
)]
async fn empty_miss() {
    let project = omnia_tree().await;
    let empty = "    let cached = keyvalue::default().await?.read(RATES_KEY).await?;\n    let \
                 table = match cached {\n        Some(bytes) => {\n            let decoded: \
                 HashMap<String, u32> = serde_json::from_slice(&bytes).unwrap_or_default();\n            \
                 tracing::debug!(entries = decoded.len(), \"rates read from the store\");\n            \
                 decoded\n        }\n        None => HashMap::new(),\n    };\n    Ok(table)\n";
    let fetched = "    let bucket = keyvalue::default().await?;\n    if let Some(bytes) = \
                   bucket.read(RATES_KEY).await? {\n        return \
                   Ok(serde_json::from_slice(&bytes).unwrap_or_default());\n    }\n    let bytes = \
                   fetch_rates().await?;\n    bucket.write(RATES_KEY, &bytes, \
                   Some(Duration::from_secs(3600))).await?;\n    decode(&bytes)\n";
    let module = |rates: &str| {
        format!(
            "//! Rates by region.\n\nuse std::collections::HashMap;\nuse std::time::Duration;\n\n\
             use omnia_sdk::keyvalue;\n\n/// The store key the rate table sits under.\npub const \
             RATES_KEY: &str = \"rates.table\";\n\n/// The rate table, fetched when the store \
             holds none.\n///\n/// # Errors\n///\n/// `bad_gateway` when the upstream \
             refuses.\npub async fn rates() -> omnia_sdk::Result<HashMap<String, u32>> \
             {{\n{rates}}}\n\n/// The regions a customer chose, none when none yet.\n///\n/// # \
             Errors\n///\n/// `server_error` when the store refuses.\npub async fn \
             chosen(customer: &str) -> omnia_sdk::Result<Vec<String>> {{\n    let key = \
             format!(\"rates.chosen.{{customer}}\");\n    let Some(bytes) = \
             keyvalue::default().await?.read(&key).await? else {{\n        return \
             Ok(Vec::new());\n    }};\n    \
             Ok(serde_json::from_slice(&bytes).unwrap_or_default())\n}}\n\nasync fn fetch_rates() \
             -> omnia_sdk::Result<Vec<u8>> {{\n    Ok(Vec::new())\n}}\n\nfn decode(bytes: &[u8]) \
             -> omnia_sdk::Result<HashMap<String, u32>> {{\n    \
             Ok(serde_json::from_slice(bytes).unwrap_or_default())\n}}\n"
        )
    };
    let first_tree = module(empty);
    let written = [File::new("crates/rates/src/cache.rs", &first_tree)];
    let report = r#"{"covered": [], "written": ["crates/rates/src/cache.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(0, [write_files(written), declare_module("rates", "table", "cache")])
        .calling(1, [edit_files([Edit::new("crates/rates/src/cache.rs", empty, fetched)])]);

    let slice = slice_for("rates-table", &["rates.table"]);
    let accepted =
        OMNIA.build_slice(&project, &model, &slice).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let fix = correction(&model);
    for line in [
        "a table read from the store under one key answers empty on a miss",
        "crates/rates/src/cache.rs:24: a miss answered as no entries (`None => HashMap::new()`) \
         after the read at line 17",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        fix.matches("crates/rates/src/cache.rs:").count(),
        1,
        "a read under a key built from the input, a default outside the reading function, and \
         one on the hit's own arm are no finding: {fix}"
    );
    assert!(
        text(&project, "crates/rates/src/cache.rs").contains("bucket.write(RATES_KEY"),
        "the miss fetches and stores the table"
    );
    assert!(
        accepted.written.iter().any(|path| path == "crates/rates/src/cache.rs"),
        "the module is reported: {:?}",
        accepted.written
    );

    {
        let project = omnia_tree().await;
        let empty = "    let cached: Option<Vec<String>> = \
                     keyvalue::default().await?.get_json(ZONES_KEY).await?;\n    let table = \
                     match cached {\n        Some(decoded) => {\n            \
                     tracing::debug!(entries = decoded.len(), \"zones read from the store\");\n            \
                     decoded\n        }\n        None => Vec::new(),\n    };\n    Ok(table)\n";
        let fetched = "    let bucket = keyvalue::default().await?;\n    if let Some(zones) = \
                       bucket.get_json(ZONES_KEY).await? {\n        return Ok(zones);\n    }\n    \
                       let zones = fetch_zones().await?;\n    bucket.set_json(ZONES_KEY, &zones, \
                       Some(Duration::from_secs(3600))).await?;\n    Ok(zones)\n";
        let module = |zones: &str| {
            format!(
                "//! Zones by region.\n\nuse std::time::Duration;\n\nuse omnia_sdk::keyvalue;\n\n\
                 /// The store key the zone table sits under.\npub const ZONES_KEY: &str = \
                 \"zones.table\";\n\npub(crate) async fn zones() -> \
                 omnia_sdk::Result<Vec<String>> {{\n{zones}}}\n\nasync fn fetch_zones() -> \
                 omnia_sdk::Result<Vec<String>> {{\n    Ok(Vec::new())\n}}\n"
            )
        };
        let first_tree = module(empty);
        let written = [File::new("crates/zones/src/cache.rs", &first_tree)];
        let report = r#"{"covered": [], "written": ["crates/zones/src/cache.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(0, [write_files(written), declare_module("zones", "table", "cache")])
            .calling(1, [edit_files([Edit::new("crates/zones/src/cache.rs", empty, fetched)])]);

        let slice = slice_for("zones-table", &["zones.table"]);
        let accepted = OMNIA
            .build_slice(&project, &model, &slice)
            .await
            .expect("the repaired tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        assert!(
            fix.contains(
                "crates/zones/src/cache.rs:17: a miss answered as no entries (`None => Vec::new()`) \
                 after the read at line 11"
            ),
            "the arm past the window is named: {fix}"
        );
        assert_eq!(
            fix.matches("crates/zones/src/cache.rs:").count(),
            1,
            "the fetch helper's own empty answer is no finding: {fix}"
        );
        assert!(
            accepted.written.iter().any(|path| path == "crates/zones/src/cache.rs"),
            "the module is reported: {:?}",
            accepted.written
        );
    }

    {
        let project = omnia_tree().await;
        let empty = "    let cached = keyvalue::default().await?.read(ZONES_KEY).await?;\n    let \
                     zones = match cached {\n        Some(bytes) => \
                     serde_json::from_slice(&bytes)?,\n        None => Vec::new(),\n    };\n    \
                     Ok(zones)\n";
        let fetched = "    let bucket = keyvalue::default().await?;\n    if let Some(bytes) = \
                       bucket.read(ZONES_KEY).await? {\n        return \
                       Ok(serde_json::from_slice(&bytes)?);\n    }\n    let bytes = \
                       fetch_zones().await?;\n    bucket.write(ZONES_KEY, &bytes, \
                       Some(Duration::from_secs(3600))).await?;\n    \
                       Ok(serde_json::from_slice(&bytes)?)\n";
        let module = |zones: &str| {
            format!(
                "//! Zones priced by the cached rates.\n\nuse std::time::Duration;\n\nuse \
                 omnia_sdk::keyvalue;\n\n/// The store key the rate table sits under.\npub const \
                 RATES_KEY: &str = \"rates.table\";\n/// The store key the zone table sits \
                 under.\npub const ZONES_KEY: &str = \"zones.table\";\n\n/// The zones priced, \
                 once the rates are cached.\n///\n/// # Errors\n///\n/// `not_found` until the \
                 rates are cached.\npub async fn priced() -> omnia_sdk::Result<Vec<String>> {{\n    \
                 let Some(rates) = keyvalue::default().await?.read(RATES_KEY).await? else {{\n        \
                 return Err(omnia_sdk::not_found!(\"the rate table is not cached yet\"));\n    \
                 }};\n    let _ = rates;\n{zones}}}\n\nasync fn fetch_zones() -> \
                 omnia_sdk::Result<Vec<u8>> {{\n    Ok(Vec::new())\n}}\n"
            )
        };
        let first_tree = module(empty);
        let written = [File::new("crates/zones/src/cache.rs", &first_tree)];
        let report = r#"{"covered": [], "written": ["crates/zones/src/cache.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(0, [write_files(written), declare_module("zones", "table", "cache")])
            .calling(1, [edit_files([Edit::new("crates/zones/src/cache.rs", empty, fetched)])]);

        let slice = slice_for("zones-table", &["zones.table"]);
        let accepted = OMNIA
            .build_slice(&project, &model, &slice)
            .await
            .expect("the repaired tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        assert!(
            fix.contains(
                "crates/zones/src/cache.rs:25: a miss answered as no entries (`None => Vec::new()`) \
                 after the read at line 22"
            ),
            "the second read's miss is named after the first read's `else`: {fix}"
        );
        assert_eq!(
            fix.matches("crates/zones/src/cache.rs:").count(),
            1,
            "the refusing `else` and the fetch helper's own empty answer are no finding: \
             {fix}"
        );
        assert!(
            accepted.written.iter().any(|path| path == "crates/zones/src/cache.rs"),
            "the module is reported: {:?}",
            accepted.written
        );
    }

    {
        let project = omnia_tree().await;
        let tail = "    if let Some(bytes) = keyvalue::default().await?.read(FEES_KEY).await? {\n        \
                    return Ok(serde_json::from_slice(&bytes)?);\n    }\n    Ok(HashMap::new())\n";
        let fetched = "    let bucket = keyvalue::default().await?;\n    if let Some(bytes) = \
                       bucket.read(FEES_KEY).await? {\n        return \
                       Ok(serde_json::from_slice(&bytes)?);\n    }\n    let bytes = \
                       fetch_fees().await?;\n    bucket.write(FEES_KEY, &bytes, \
                       Some(Duration::from_secs(3600))).await?;\n    \
                       Ok(serde_json::from_slice(&bytes)?)\n";
        let arm = "        Ok(None) | Err(_) => Ok(BTreeMap::new()),\n";
        let loaded = "        Ok(None) => {\n            let bytes = fetch_fees().await?;\n            \
                      bucket.write(SURCHARGES_KEY, &bytes, \
                      Some(Duration::from_secs(3600))).await?;\n            \
                      Ok(serde_json::from_slice(&bytes)?)\n        }\n        Err(error) => \
                      Err(error),\n";
        let module = |fees: &str, none: &str| {
            format!(
                "//! Fees by region.\n\nuse std::collections::{{BTreeMap, HashMap}};\nuse \
                 std::time::Duration;\n\nuse omnia_sdk::keyvalue::{{self, Bucket}};\n\n/// The \
                 store key the fee table sits under.\npub const FEES_KEY: &str = \
                 \"fees.table\";\n\n/// The store key the surcharge table sits under.\npub const \
                 SURCHARGES_KEY: &str = \"fees.surcharges\";\n\n/// The fee table, fetched when \
                 the store holds none.\n///\n/// # Errors\n///\n/// `bad_gateway` when the \
                 upstream refuses.\npub async fn fees() -> omnia_sdk::Result<HashMap<String, u32>> \
                 {{\n{fees}}}\n\n/// The surcharge table, fetched when the store holds \
                 none.\n///\n/// # Errors\n///\n/// `bad_gateway` when the upstream refuses.\npub \
                 async fn surcharges() -> omnia_sdk::Result<BTreeMap<String, u32>> {{\n    let \
                 bucket = keyvalue::default().await?;\n    match Bucket::read(&bucket, \
                 SURCHARGES_KEY).await {{\n        Ok(Some(bytes)) => \
                 Ok(serde_json::from_slice(&bytes)?),\n{none}    }}\n}}\n\nasync fn fetch_fees() \
                 -> omnia_sdk::Result<Vec<u8>> {{\n    Ok(Vec::new())\n}}\n"
            )
        };
        let first_tree = module(tail, arm);
        let written = [File::new("crates/fees/src/cache.rs", &first_tree)];
        let report = r#"{"covered": [], "written": ["crates/fees/src/cache.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(0, [write_files(written), declare_module("fees", "table", "cache")])
            .calling(
                1,
                [edit_files([
                    Edit::new("crates/fees/src/cache.rs", tail, fetched),
                    Edit::new("crates/fees/src/cache.rs", arm, loaded),
                ])],
            );

        let slice = slice_for("fees-table", &["fees.table"]);
        let accepted = OMNIA
            .build_slice(&project, &model, &slice)
            .await
            .expect("the repaired tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        for line in [
            "crates/fees/src/cache.rs:23: a miss answered as no entries (`Ok(HashMap::new())`) after \
             the read at line 20",
            "crates/fees/src/cache.rs:35: a miss answered as no entries (`Ok(None) | Err(_) => \
             Ok(BTreeMap::new())`) after the read at line 33",
        ] {
            assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
        }
        assert_eq!(
            fix.matches("crates/fees/src/cache.rs:").count(),
            2,
            "the fetch helper's own empty tail is no finding: {fix}"
        );
        assert_eq!(
            text(&project, "crates/fees/src/cache.rs").matches("bucket.write(").count(),
            2,
            "both misses fetch and store the table"
        );
        assert!(
            accepted.written.iter().any(|path| path == "crates/fees/src/cache.rs"),
            "the module is reported: {:?}",
            accepted.written
        );
    }

    {
        let project = omnia_tree().await;
        let empty = "    let bucket = keyvalue::default().await?;\n    let cached = \
                     Bucket::read(\n        &bucket,\n        RATES_KEY,\n    )\n    .await?;\n    \
                     let table = match cached {\n        Some(bytes) => \
                     serde_json::from_slice(&bytes)?,\n        None => HashMap::new(),\n    };\n    \
                     Ok(table)\n";
        let fetched = "    let bucket = keyvalue::default().await?;\n    if let Some(bytes) = \
                       bucket.read(RATES_KEY).await? {\n        return \
                       Ok(serde_json::from_slice(&bytes)?);\n    }\n    let bytes = \
                       fetch_rates().await?;\n    bucket.write(RATES_KEY, &bytes, \
                       Some(Duration::from_secs(3600))).await?;\n    \
                       Ok(serde_json::from_slice(&bytes)?)\n";
        let module = |rates: &str| {
            format!(
                "//! Rates by region.\n\nuse std::collections::HashMap;\nuse \
                 std::time::Duration;\n\nuse omnia_sdk::keyvalue::{{self, Bucket}};\n\n/// The \
                 store key the rate table sits under.\npub const RATES_KEY: &str = \
                 \"rates.table\";\n\n/// The rate table, fetched when the store holds none.\n///\n\
                 /// # Errors\n///\n/// `bad_gateway` when the upstream refuses.\npub async fn \
                 rates() -> omnia_sdk::Result<HashMap<String, u32>> {{\n{rates}}}\n\nasync fn \
                 fetch_rates() -> omnia_sdk::Result<Vec<u8>> {{\n    Ok(Vec::new())\n}}\n"
            )
        };
        let first_tree = module(empty);
        let written = [File::new("crates/rates/src/cache.rs", &first_tree)];
        let report = r#"{"covered": [], "written": ["crates/rates/src/cache.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(0, [write_files(written), declare_module("rates", "table", "cache")])
            .calling(1, [edit_files([Edit::new("crates/rates/src/cache.rs", empty, fetched)])]);

        let slice = slice_for("rates-table", &["rates.table"]);
        OMNIA.build_slice(&project, &model, &slice).await.expect("the repaired tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        let expected = format!(
            "crates/rates/src/cache.rs:{}: a miss answered as no entries (`None => \
             HashMap::new()`) after the read at line {}",
            line_of(&first_tree, "None => HashMap::new()"),
            line_of(&first_tree, "Bucket::read(")
        );
        assert!(fix.contains(&expected), "the correction carries `{expected}`: {fix}");
        assert_eq!(
            fix.matches("crates/rates/src/cache.rs:").count(),
            1,
            "the fetch helper's own empty answer is no finding: {fix}"
        );
        assert!(
            text(&project, "crates/rates/src/cache.rs").contains("bucket.write(RATES_KEY"),
            "the miss fetches and stores the table"
        );
    }
}

// A stem is one word, so a crate the turn writes under the head of a
// hyphenated stem of the slice, `crates/order/` holding the rest as a part
// of `order-items`, is refused at the build with the directory named beside
// the stem's crate the adapter scaffolded, while `common`, the slice's own stems,
// and a crate the tree held before the turn pass, the head of another of
// the slice's stems among them. The slice's own turn empties the split
// crate and drops its lines from the root manifest, and the accepted report
// names what the tree holds.
#[tokio::test]
async fn split_stem() {
    let project = omnia_tree().await;
    let shipment_manifest = OMNIA_MANIFEST.replace("orders", "shipment");
    project.write("crates/shipment/Cargo.toml", &shipment_manifest);
    project.write("crates/shipment/src/lib.rs", "//! The `shipment` stem.\n");
    let slice = slice_for(
        "order-items",
        &["order-items.add.reject-unknown-sku", "shipment-notes.record.keep-latest"],
    );
    let module = "//! Order items.\n\n/// How many lines an order holds.\n#[must_use]\npub fn \
                  count(items: &[u32]) -> usize {\n    items.len()\n}\n";
    let order_manifest = OMNIA_MANIFEST.replace("orders", "order");
    let split = [
        File::new("crates/order/Cargo.toml", &order_manifest),
        File::new("crates/order/src/lib.rs", "//! The `order` stem.\n\npub mod items;\n"),
        File::new("crates/order/src/items.rs", module),
    ];
    let head_path = "order = { path = \"crates/order\" }\n";
    let stem_path = "order-items = { path = \"crates/order-items\" }\n";
    let first = r#"{"covered": [], "written": ["crates/order/Cargo.toml", "crates/order/src/lib.rs", "crates/order/src/items.rs", "Cargo.toml"]}"#;
    let repaired = r#"{"covered": [], "written": ["Cargo.toml"]}"#;
    let model = ScriptedModel::answering([first, repaired])
        .calling(
            0,
            [
                write_files(split),
                edit_files([Edit::new(
                    "Cargo.toml",
                    OMNIA_PATH_CRATE_ANCHOR,
                    format!("{OMNIA_PATH_CRATE_ANCHOR}{head_path}"),
                )]),
            ],
        )
        .calling(
            1,
            [
                edit_files([Edit::new("Cargo.toml", head_path, "")]),
                delete_files([
                    "crates/order/Cargo.toml",
                    "crates/order/src/lib.rs",
                    "crates/order/src/items.rs",
                ]),
            ],
        );

    let report =
        OMNIA.build_slice(&project, &model, &slice).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "a stem is one word and is never split at its hyphen",
        "`crates/order/` is written for `order`, the head of the stem `order-items`, whose crate \
         is `crates/order-items/` (package `order-items`, path `order_items`)",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for named in ["`crates/shipment/`", "`crates/common/`", "`crates/shipment-notes/`"] {
        assert!(!correction.contains(named), "{named} is no finding: {correction}");
    }
    assert_eq!(correction.matches("is written for").count(), 1, "one finding: {correction}");
    for scaffolded in
        ["crates/order-items/src/order_items.rs", "crates/shipment-notes/src/order_items.rs"]
    {
        assert!(
            project.read(scaffolded).is_some(),
            "the adapter scaffolded `{scaffolded}` for the slice's stem"
        );
    }
    assert!(project.read("crates/order/src/items.rs").is_none(), "the split crate is emptied");
    let manifest = text(&project, "Cargo.toml");
    assert!(manifest.contains(stem_path), "the root manifest names the stem: {manifest}");
    assert!(
        !manifest.contains(head_path),
        "the root manifest no longer names the head: {manifest}"
    );
    assert_eq!(report.written, ["Cargo.toml"], "a removed file is not reported");
}

// A stem whose entry exposes a `handlers()` that no entry of the root's
// array lists compiles clean and serves nothing, so the verdict is refused
// with the entry named at the line of each unlisted `handlers()`, whatever
// the checks answered, a hyphenated stem read as the path it spells and a
// `pub(crate)` fold, or a stem exposing none, being the compiler's. The
// entry added is the repair.
#[tokio::test]
async fn stem_unmerged() {
    let project = omnia_tree().await;
    project.write("crates/orders/src/lib.rs", OMNIA_ENTRY);
    project.write("crates/orders/src/reading.rs", OMNIA_PART);
    project.write(
        "crates/order-items/src/lib.rs",
        "//! The `order-items` stem.\n\npub mod adding;\n\n/// The stem's handlers.\npub fn \
         handlers() -> omnia_sdk::Handlers {\n    \
         omnia_sdk::Handlers::from([adding::handlers()])\n}\n",
    );
    project.write(
        "crates/billing/src/lib.rs",
        "//! The `billing` stem.\n\nmod charging;\n\npub(crate) fn handlers() -> \
         omnia_sdk::Handlers {\n    omnia_sdk::Handlers::from([charging::handlers()])\n}\n",
    );
    project.write(
        "crates/auth/src/lib.rs",
        "//! The `auth` stem: the rule every guarded handler calls first.\n\n/// Admit a \
         bearer.\n///\n/// # Errors\n///\n/// `unauthorized` for a bearer the deployment does \
         not know.\npub fn authorise(bearer: &str) -> omnia_sdk::Result<()> {\n    todo!()\n}\n",
    );
    project.write(
        "src/lib.rs",
        omnia_seed("src/lib.rs").replace(
            OMNIA_ROOT_ANCHOR,
            "    Handlers::from([order_items::handlers()]).into_router()\n",
        ),
    );
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files([Edit::new(
            "src/lib.rs",
            "Handlers::from([order_items::handlers()])",
            "Handlers::from([order_items::handlers(), orders::handlers()])",
        )])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the merged tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    let handlers_at = line_of(OMNIA_ENTRY, "pub fn handlers");
    for line in [
        "a stem's `handlers()` is reached through the root list alone".to_owned(),
        format!(
            "crates/orders/src/lib.rs:{handlers_at}: `orders::handlers()` is listed by no entry \
             of `src/lib.rs`"
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["order_items", "billing", "auth"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    assert!(
        text(&project, "src/lib.rs").contains("orders::handlers()"),
        "the root's array holds the entry the repair added"
    );
}

// A module under a stem's `src/` its entry declares by no `mod` line is
// compiled by nothing, and a handler, a type, or an inline module in an
// entry that composes parts is a part folded into it, as a verify's shell
// leaves a tree when it moves a file, so the verdict is refused with each
// named at its line, whatever the checks answered, while the parts the
// entry declares, its `use` lines and fold, a plain library entry exposing
// no fold, and `common`'s own entry pass. Declaring the module and putting
// the items back in a part is the repair.
#[tokio::test]
async fn undeclared_part() {
    let project = omnia_tree().await;
    let folded = "\n/// A quote for an order.\n#[derive(serde::Serialize)]\npub struct Quote {\n    \
                  /// The total in cents.\n    pub total_cents: i64,\n}\n\npub(crate) async fn \
                  price(context: Context, input: pricing::PriceInput) -> omnia_sdk::Result<Quote> \
                  {\n    let _ = (&context, &input);\n    todo!()\n}\n\nmod helpers {\n    \
                  pub(crate) fn cents(total: f64) -> i64 {\n        (total * 100.0) as i64\n    \
                  }\n}\n";
    let entry = format!(
        "{}{folded}",
        OMNIA_ENTRY.replace("use omnia_sdk::Handlers;\n", "use omnia_sdk::{Context, Handlers};\n")
    );
    project.write("crates/orders/src/lib.rs", &entry);
    project.write("crates/orders/src/reading.rs", OMNIA_PART);
    project.write(
        "crates/orders/src/pricing.rs",
        "//! Prices an order.\n\n/// The input of a price.\n#[derive(serde::Deserialize)]\npub \
         struct PriceInput {\n    /// The order's id.\n    pub id: String,\n}\n",
    );
    project.write(
        "crates/auth/src/lib.rs",
        "//! The `auth` stem: the rule every guarded handler calls first.\n\n/// Admit a \
         bearer.\n///\n/// # Errors\n///\n/// `unauthorized` for a bearer the deployment does \
         not know.\npub fn authorise(bearer: &str) -> omnia_sdk::Result<()> {\n    todo!()\n}\n",
    );
    project.write("src/lib.rs", omnia_root_with_orders());
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files([
            Edit::new("crates/orders/src/lib.rs", folded, ""),
            Edit::new(
                "crates/orders/src/lib.rs",
                "pub mod reading;\n",
                "pub mod pricing;\npub mod reading;\n",
            ),
            Edit::new("crates/orders/src/lib.rs", "{Context, Handlers}", "Handlers"),
        ])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    for line in [
        "a stem's entry declares its parts and holds nothing of its own".to_owned(),
        "crates/orders/src/pricing.rs: declared by no `pub mod pricing;` line of \
         `crates/orders/src/lib.rs`"
            .to_owned(),
        format!(
            "crates/orders/src/lib.rs:{}: `struct Quote` stands in the entry, which composes its \
             parts and holds nothing of its own",
            line_of(&entry, "pub struct Quote")
        ),
        format!(
            "crates/orders/src/lib.rs:{}: `fn price` stands in the entry",
            line_of(&entry, "pub(crate) async fn price")
        ),
        format!(
            "crates/orders/src/lib.rs:{}: `mod helpers` stands in the entry",
            line_of(&entry, "mod helpers {")
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["reading.rs:", "`fn handlers`", "`use", "auth", "common/src/lib.rs"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    let repaired = text(&project, "crates/orders/src/lib.rs");
    assert!(
        repaired.contains("pub mod pricing;\npub mod reading;\n") && !repaired.contains("Quote"),
        "the entry declares the part and holds nothing of its own: {repaired}"
    );
}

// A topic of the shared table no module outside `common` names is published
// and consumed by nothing, so the verdict is refused with the constant named
// at its line, a mention in a comment counting for nothing, while a topic a
// part names passes. Removing the constant is the repair.
#[tokio::test]
async fn topic_unnamed() {
    let project = omnia_tree().await;
    let returned = "\n/// An order was returned.\npub const ORDER_RETURNED: &str = \
                    \"order-returned\";\n";
    let table = format!("{}{OMNIA_TABLE_LINE}{returned}", omnia_seed("crates/common/src/topic.rs"));
    project.write("crates/common/src/topic.rs", &table);
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write(
        "crates/orders/src/reading.rs",
        format!("{OMNIA_PART}\n// A return lands on `topic::ORDER_RETURNED` once stated.\n"),
    );
    let model = ScriptedModel::answering([PASSED, PASSED])
        .calling(1, [edit_files([Edit::new("crates/common/src/topic.rs", returned, "")])]);

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    let returned_at = line_of(&table, "pub const ORDER_RETURNED");
    for line in [
        "a topic of the shared table is named by no module".to_owned(),
        format!(
            "crates/common/src/topic.rs:{returned_at}: topic `ORDER_RETURNED` is named by no module"
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    assert!(!correction.contains("ORDER_PLACED"), "`ORDER_PLACED` is no finding: {correction}");
    let table = text(&project, "crates/common/src/topic.rs");
    assert!(table.contains("ORDER_PLACED") && !table.contains("ORDER_RETURNED"), "{table}");
}

// A crate a stem's manifest names that no module or test of the stem spells
// is compiled for nothing, so the verdict is refused with the dependency
// named at its line, while a crate a module uses, one a test alone uses, and
// one of the layout's fixed lines pass, and a mention in a comment counts for
// nothing. Removing the line is the repair.
#[tokio::test]
async fn unused_dep() {
    let project = omnia_tree().await;
    let unused = "uuid.workspace = true\n";
    let manifest = format!(
        "{OMNIA_MANIFEST}jiff.workspace = true\nquick-xml = {{ version = \"0.37\", features = \
         [\"serialize\"] }}\nhttp.workspace = true\n{unused}"
    );
    project.write("crates/orders/Cargo.toml", &manifest);
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write(
        "crates/orders/src/reading.rs",
        "//! Reads orders.\n\n/// When an order was read.\n#[must_use]\npub fn read_at() -> \
         jiff::Timestamp {\n    jiff::Timestamp::now()\n}\n\n/// An order read from its wire \
         form.\n///\n/// # Errors\n///\n/// `bad_request` for a payload that does not \
         parse.\npub fn parse(payload: &[u8]) -> omnia_sdk::Result<Order> {\n    \
         quick_xml::de::from_reader(payload).map_err(|error| omnia_sdk::bad_request!(\"order: \
         {error}\"))\n}\n\n// An id is the caller's, never a `uuid` minted here.\n/// An \
         order.\n#[derive(serde::Deserialize)]\npub struct Order {\n    /// Its id.\n    pub id: \
         String,\n}\n",
    );
    project.write(
        "crates/orders/tests/reading.rs",
        "//! The `orders` stem's reading.\n\n#[tokio::test]\nasync fn an_order_is_read() {\n    \
         let request = http::Request::builder().body(()).expect(\"a request\");\n    \
         drop(request);\n}\n",
    );
    let model = ScriptedModel::answering([PASSED, PASSED])
        .calling(1, [edit_files([Edit::new("crates/orders/Cargo.toml", unused, "")])]);

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let fix = correction(&model);
    let unused_at = line_of(&manifest, "uuid.workspace");
    for line in [
        "a stem's manifest names the crates its files use and nothing more".to_owned(),
        format!(
            "crates/orders/Cargo.toml:{unused_at}: dependency `uuid` is used by no file of \
             `crates/orders/`"
        ),
    ] {
        assert!(fix.contains(&line), "the correction carries `{line}`: {fix}");
    }
    for absent in ["jiff", "quick-xml", "http", "serde_json"] {
        assert!(!fix.contains(absent), "`{absent}` is no finding: {fix}");
    }
    let manifest = text(&project, "crates/orders/Cargo.toml");
    assert!(manifest.contains("jiff") && !manifest.contains("uuid"), "{manifest}");

    {
        let project = omnia_tree().await;
        let unused = "uuid.workspace = true\n";
        let manifest = format!("{OMNIA_MANIFEST}jiff.workspace = true\n{unused}");
        project.write("crates/orders/Cargo.toml", &manifest);
        project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
        project.write(
            "crates/orders/src/reading.rs",
            "//! Reads orders.\n\n/// The id's wire form.\n#[must_use]\npub fn id_format() -> &'static \
             str {\n    \"uuid\"\n}\n\n/// Logs when an order was read.\npub fn read_at() {\n    \
             tracing::info!(at = %jiff::Timestamp::now(), \"order read, its id a uuid::Uuid\");\n}\n",
        );
        let model = ScriptedModel::answering([PASSED, PASSED])
            .calling(1, [edit_files([Edit::new("crates/orders/Cargo.toml", unused, "")])]);

        let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
        model.assert_exhausted();

        assert!(verdict.passed);
        let fix = correction(&model);
        let unused_at = line_of(&manifest, "uuid.workspace");
        assert!(
            fix.contains(&format!(
                "crates/orders/Cargo.toml:{unused_at}: dependency `uuid` is used by no file of \
                 `crates/orders/`"
            )),
            "a crate spelled only in a string literal is a finding: {fix}"
        );
        assert!(!fix.contains("jiff"), "a path in a macro's arguments is a use: {fix}");
        assert!(!text(&project, "crates/orders/Cargo.toml").contains("uuid"));
    }
}

// A part that publishes in a stem whose entry registers no part, and whose
// crate no other stem calls, is never run, so the verdict is refused with
// the part named at its first `messaging::default` in code, a mention in its
// doc counting for nothing, while a publishing stem whose entry registers a
// part and one another stem's module reaches pass. The repair writes the
// trigger: the topic's constant, the `.topic(..)` in the part's
// `handlers()`, and the part's entry in the stem's array.
#[tokio::test]
async fn pub_unreached() {
    let project = omnia_tree().await;
    let charged =
        "\n/// A charge was taken.\npub const BILLING_CHARGED: &str = \"billing-charged\";\n";
    project.write(
        "crates/common/src/topic.rs",
        format!("{}{charged}", omnia_seed("crates/common/src/topic.rs")),
    );
    let entry = OMNIA_ENTRY
        .replace("pub mod reading;", "pub mod publishing;")
        .replace("Handlers::from([reading::handlers()])", "Handlers::from([])");
    let handler = "pub(crate) async fn on_placed(input: Order) -> Result<()> {\n    \
                   let payload = serde_json::to_vec(&input).expect(\"json\");\n    \
                   messaging::default().await?.send(\"orders.events\", \
                   Message::new(&payload)).await\n}\n";
    let part = format!(
        "//! Publishes placed orders through `messaging::default`.\n\nuse common::topic;\nuse \
         omnia_sdk::messaging::{{self, Message}};\nuse omnia_sdk::{{Handlers, Result}};\n\n/// An \
         order as the wire carries it.\n#[derive(serde::Deserialize, serde::Serialize)]\npub \
         struct Order {{\n    /// Its id.\n    pub id: String,\n}}\n\n{handler}"
    );
    project.write("crates/orders/src/lib.rs", &entry);
    project.write("crates/orders/src/publishing.rs", &part);
    reached_publishers(&project);
    let registration = "pub(crate) fn handlers() -> Handlers {\n    \
                        Handlers::new().topic(topic::ORDER_PLACED, on_placed)\n}\n\n";
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files([
            Edit::new(
                "crates/common/src/topic.rs",
                charged,
                format!("{charged}{OMNIA_TABLE_LINE}"),
            ),
            Edit::new(
                "crates/orders/src/publishing.rs",
                handler,
                format!("{registration}{handler}"),
            ),
            Edit::new(
                "crates/orders/src/lib.rs",
                "Handlers::from([])",
                "Handlers::from([publishing::handlers()])",
            ),
        ])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    let publish_at = line_of(&part, "messaging::default()");
    for line in [
        "the host runs a stem through its `handlers()` alone".to_owned(),
        format!(
            "crates/orders/src/publishing.rs:{publish_at}: `messaging::default` in a stem no \
             route or topic reaches"
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["billing", "audit"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    assert!(
        text(&project, "crates/orders/src/lib.rs").contains("publishing::handlers()"),
        "the entry's array holds the part the repair added"
    );
    assert!(
        text(&project, "crates/orders/src/publishing.rs").contains("topic::ORDER_PLACED"),
        "the part consumes the topic the repair wrote"
    );
}

// Two publishing stems the check credits as reached: `billing`, whose entry
// registers the part that publishes and which the root list names, and
// `audit`, which no entry registers and `billing`'s handler calls.
fn reached_publishers(project: &Scratch) {
    project.write(
        "crates/billing/src/lib.rs",
        OMNIA_ENTRY.replace("reading", "charging").replace("orders", "billing"),
    );
    project.write(
        "crates/billing/src/charging.rs",
        "//! Takes charges.\n\nuse audit::recording::record;\nuse common::topic;\nuse \
         omnia_sdk::messaging::{self, Message};\nuse omnia_sdk::{Handlers, Result};\n\npub(crate) \
         fn handlers() -> Handlers {\n    Handlers::new().topic(topic::BILLING_CHARGED, \
         on_charged)\n}\n\npub(crate) async fn on_charged(input: String) -> Result<()> {\n    \
         messaging::default().await?.send(\"billing.events\", \
         Message::new(input.as_bytes())).await?;\n    record(&input).await\n}\n",
    );
    project.write("crates/audit/src/lib.rs", "//! # audit\n\npub mod recording;\n");
    project.write(
        "crates/audit/src/recording.rs",
        "//! Records what the stems did.\n\nuse omnia_sdk::messaging::{self, Message};\n\n/// \
         Record one action.\n///\n/// # Errors\n///\n/// `bad_gateway` when the stream \
         refuses.\npub async fn record(action: &str) -> omnia_sdk::Result<()> {\n    \
         messaging::connect(\"audit\").await?.send(\"audit.events\", \
         Message::new(action.as_bytes())).await\n}\n",
    );
    project.write(
        "src/lib.rs",
        omnia_seed("src/lib.rs").replace(
            OMNIA_ROOT_ANCHOR,
            "    Handlers::from([orders::handlers(), billing::handlers()]).into_router()\n",
        ),
    );
}

// A refusal answered `Ok(())` — in a `let Ok(..) = .. else` block, an
// `Err(..) =>` arm, or an `is_err()` branch — is a delivery or a call lost
// as processed, so the verdict is refused with each answer named at its
// line, while a `let Some(..) = .. else` answering an empty list and an
// `Err(..)` arm returning the error pass. Returning the error is the
// repair.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "swallowed_rejections arms are repaired in consecutive verify turns"
)]
async fn swallowed_err() {
    let project = omnia_tree().await;
    let invalid = "        tracing::warn!(\"invalid order\");\n        return Ok(());\n";
    let unstored = "    if remember(&order).await.is_err() {\n        return Ok(());\n    }\n";
    let unsent = "        Err(_) => Ok(()),\n";
    let module = format!(
        "//! Reads orders.\n\nuse omnia_sdk::{{bad_request, keyvalue}};\n\n/// An order as the \
         wire carries it.\n#[derive(serde::Deserialize)]\npub struct Order {{\n    /// Its id.\n    \
         pub id: String,\n}}\n\npub(crate) async fn on_placed(input: Order) -> \
         omnia_sdk::Result<()> {{\n    let Ok(order) = validate(&input) else {{\n{invalid}    \
         }};\n{unstored}    match notify(&order).await {{\n        Ok(()) => Ok(()),\n{unsent}    \
         }}\n}}\n\npub(crate) async fn lines(id: &str) -> omnia_sdk::Result<Vec<String>> {{\n    \
         let Some(bytes) = keyvalue::default().await?.read(&format!(\"orders.{{id}}.lines\")).await? \
         else {{\n        return Ok(vec![]);\n    }};\n    match serde_json::from_slice(&bytes) \
         {{\n        Ok(lines) => Ok(lines),\n        Err(error) => return \
         Err(bad_request!(\"lines: {{error}}\")),\n    }}\n}}\n"
    );
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write("crates/orders/src/reading.rs", &module);
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files([
            Edit::new(
                "crates/orders/src/reading.rs",
                invalid,
                "        return Err(bad_request!(\"invalid order\"));\n",
            ),
            Edit::new("crates/orders/src/reading.rs", unstored, "    remember(&order).await?;\n"),
            Edit::new(
                "crates/orders/src/reading.rs",
                unsent,
                "        Err(error) => Err(error),\n",
            ),
        ])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let fix = correction(&model);
    let let_else_at = line_of(&module, "let Ok(order)");
    let is_err_at = line_of(&module, ".is_err() {");
    for line in [
        "a delivery or a call the code refused is answered `Ok(())`, as processed".to_owned(),
        format!(
            "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `let Ok(..) = .. \
             else` block at line {let_else_at} caught",
            line_of(&module, "tracing::warn!") + 1
        ),
        format!(
            "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `is_err()` branch \
             at line {is_err_at} caught",
            is_err_at + 1
        ),
        format!(
            "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `Err(..) =>` arm \
             caught",
            line_of(&module, "Err(_) => Ok(())")
        ),
    ] {
        assert!(fix.contains(&line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        fix.matches("crates/orders/src/reading.rs:").count(),
        3,
        "an empty list answered where the store holds none and an arm returning its error are \
         no finding: {fix}"
    );
    let repaired = text(&project, "crates/orders/src/reading.rs");
    assert!(
        repaired.contains("Err(bad_request!(\"invalid order\"))")
            && repaired.contains("Err(error) => Err(error)")
            && !repaired.contains("Err(_) => Ok(())"),
        "{repaired}"
    );

    {
        let project = omnia_tree().await;
        let invalid = "    let Ok(order) = validate(&input) else { return Ok(()) };\n";
        let unstored = "    if remember(&order).await.is_err() { return Ok(()); }\n";
        let unsent = "    if let Err(error) = notify(&order).await { \
                      tracing::warn!(%error); return Ok(()); }\n";
        let module = format!(
            "//! Reads orders.\n\nuse omnia_sdk::bad_request;\n\n/// An order as the wire carries \
             it.\n#[derive(serde::Deserialize)]\npub struct Order {{\n    /// Its id.\n    pub id: \
             String,\n}}\n\npub(crate) async fn on_placed(input: Order) -> omnia_sdk::Result<()> \
             {{\n{invalid}{unstored}{unsent}    let Ok(()) = audit(&order).await else {{ return \
             Err(bad_request!(\"unaudited\")) }};\n    Ok(())\n}}\n"
        );
        project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
        project.write("crates/orders/src/reading.rs", &module);
        let model = ScriptedModel::answering([PASSED, PASSED]).calling(
            1,
            [edit_files([
                Edit::new(
                    "crates/orders/src/reading.rs",
                    invalid,
                    "    let order = validate(&input)?;\n",
                ),
                Edit::new(
                    "crates/orders/src/reading.rs",
                    unstored,
                    "    remember(&order).await?;\n",
                ),
                Edit::new("crates/orders/src/reading.rs", unsent, "    notify(&order).await?;\n"),
            ])],
        );

        let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
        model.assert_exhausted();

        assert!(verdict.passed);
        let fix = correction(&model);
        for line in [
            "a delivery or a call the code refused is answered `Ok(())`, as processed".to_owned(),
            format!(
                "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `let Ok(..) = .. \
                 else` block caught",
                line_of(&module, "let Ok(order)")
            ),
            format!(
                "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `is_err()` branch \
                 caught",
                line_of(&module, ".is_err() {")
            ),
            format!(
                "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `if let Err(..)` \
                 branch caught",
                line_of(&module, "if let Err(error)")
            ),
        ] {
            assert!(fix.contains(&line), "the correction carries `{line}`: {fix}");
        }
        assert_eq!(
            fix.matches("crates/orders/src/reading.rs:").count(),
            3,
            "a one-line `let Ok(()) = .. else` returning the error and the handler's own tail are \
             no finding: {fix}"
        );
        let repaired = text(&project, "crates/orders/src/reading.rs");
        assert!(
            repaired.contains("let order = validate(&input)?;")
                && repaired.contains("notify(&order).await?;")
                && !repaired.contains("return Ok(())"),
            "{repaired}"
        );
    }

    {
        let project = omnia_tree().await;
        let invalid = "    let Ok(order) = validate(&input)\n        .await\n    else {\n        return \
                       Ok(());\n    };\n";
        let module = format!(
            "//! Reads orders.\n\n/// An order as the wire carries it.\n#[derive(serde::Deserialize)]\n\
             pub struct Order {{\n    /// Its id.\n    pub id: String,\n}}\n\npub(crate) async fn \
             on_placed(input: Order) -> omnia_sdk::Result<()> {{\n{invalid}    \
             remember(&order).await?;\n    Ok(())\n}}\n"
        );
        project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
        project.write("crates/orders/src/reading.rs", &module);
        let model = ScriptedModel::answering([PASSED, PASSED]).calling(
            1,
            [edit_files([Edit::new(
                "crates/orders/src/reading.rs",
                invalid,
                "    let order = validate(&input).await?;\n",
            )])],
        );

        let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
        model.assert_exhausted();

        assert!(verdict.passed);
        let fix = correction(&model);
        let expected = format!(
            "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `let Ok(..) = .. \
             else` block at line {} caught",
            line_of(&module, "return Ok(())"),
            line_of(&module, "let Ok(order)")
        );
        assert!(fix.contains(&expected), "the correction carries `{expected}`: {fix}");
        assert_eq!(
            fix.matches("crates/orders/src/reading.rs:").count(),
            1,
            "the handler's own tail is no finding: {fix}"
        );
        assert!(
            text(&project, "crates/orders/src/reading.rs").contains("validate(&input).await?;"),
            "the error is propagated"
        );
    }
}

// A setting whose name spells `FORMAT` reads a parser's syntax from the
// deployment, so the verdict is refused with the setting named at its
// line, while the settings beside it and a format constant holding the
// syntax itself pass. Holding the syntax in the constant is the repair.
#[tokio::test]
async fn format_setting() {
    let project = omnia_tree().await;
    let setting = "pub(crate) const DATE_FORMAT: &str = \"DATE_FORMAT\";\n";
    let module = format!(
        "//! Reads orders.\n\npub(crate) const STATIONS: &str = \"STATIONS\";\npub(crate) const \
         BLOCK_MGT_URL: &str = \"BLOCK_MGT_URL\";\npub(crate) const TIMEZONE: &str = \
         \"TIMEZONE\";\n{setting}pub(crate) const ISSUE_FORMAT: &str = \"%d/%m/%Y\";\n"
    );
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write("crates/orders/src/reading.rs", &module);
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files([Edit::new(
            "crates/orders/src/reading.rs",
            setting,
            "pub(crate) const DATE_FORMAT: &str = \"%d/%m/%Y\";\n",
        )])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    let setting_at = line_of(&module, "DATE_FORMAT");
    for line in [
        "a format is the parser's syntax and never a deployment value".to_owned(),
        format!("crates/orders/src/reading.rs:{setting_at}: setting `DATE_FORMAT` names a format"),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["STATIONS", "BLOCK_MGT_URL", "TIMEZONE", "ISSUE_FORMAT"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    let repaired = text(&project, "crates/orders/src/reading.rs");
    assert!(
        repaired.contains("\"%d/%m/%Y\"") && !repaired.contains("\"DATE_FORMAT\""),
        "{repaired}"
    );
}

// A module that does not parse is refused with its path and the line the
// parser stopped at, read by no other rule, since the compiler refuses it
// too; repairing its syntax is the repair, and the repaired tree is
// accepted.
#[tokio::test]
async fn module_unparsed() {
    let project = omnia_tree().await;
    let unterminated = "    let key = format!(\"orders.{id}\")\n";
    let module = format!(
        "//! Reads orders.\n\n/// The key of an order.\n#[must_use]\npub fn key(id: &str) -> \
         String {{\n{unterminated}    key\n}}\n\npub fn run() {{}}\n"
    );
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write("crates/orders/src/reading.rs", &module);
    let model = ScriptedModel::answering([PASSED, PASSED, PASSED])
        .calling(
            1,
            [edit_files([Edit::new(
                "crates/orders/src/reading.rs",
                unterminated,
                "    let key = format!(\"orders.{id}\");\n",
            )])],
        )
        .calling(
            2,
            [edit_files([Edit::new("crates/orders/src/reading.rs", "\npub fn run() {}\n", "")])],
        );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let corrections: Vec<String> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "check")
        .filter_map(|exchange| exchange.outcome.err())
        .collect();
    let [unparsed, lifecycle] = corrections.as_slice() else {
        panic!("two checks are refused: {corrections:?}");
    };
    for line in [
        "a module that does not parse is read by no check and refused by the compiler; repair \
         its syntax through `edit_files`:"
            .to_owned(),
        format!("crates/orders/src/reading.rs:{}: ", line_of(&module, "    key")),
    ] {
        assert!(unparsed.contains(&line), "the correction carries `{line}`: {unparsed}");
    }
    assert!(
        !unparsed.contains("a run of its own"),
        "a module that does not parse is read by no other rule: {unparsed}"
    );
    assert!(
        lifecycle.contains(&format!(
            "crates/orders/src/reading.rs:{}: a run of its own (`fn run`)",
            line_of(&module, "pub fn run")
        )),
        "the repaired module is read by every rule: {lifecycle}"
    );
    assert!(
        text(&project, "crates/orders/src/reading.rs").contains("format!(\"orders.{id}\");"),
        "the syntax is repaired"
    );
}

// A `pub(crate) async fn` handler in a slice's part that `handlers()` does
// not register is refused by `check_build` with the handler's line named;
// registering the handler in `handlers()` repairs the tree.
#[tokio::test]
async fn unwired_handler() {
    let project = omnia_tree().await;
    let slice = omnia_slice();
    let unchained = "    Handlers::new()\n";
    let chained = "    Handlers::new().route(ORDERS_ID, get(read))\n";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files([
                Edit::new(
                    "crates/orders/src/reading.rs",
                    OMNIA_HANDLER_MARKER,
                    OMNIA_HANDLER_FILLED,
                ),
                Edit::new("crates/orders/src/reading.rs", chained, unchained),
                Edit::new("crates/orders/tests/reading.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
            ])],
        )
        .calling(1, [edit_files([Edit::new("crates/orders/src/reading.rs", unchained, chained)])]);

    let accepted =
        OMNIA.build_slice(&project, &model, &slice).await.expect("the registered handler passes");
    model.assert_exhausted();

    assert_eq!(accepted.covered, ["REQ-001"]);
    let correction = correction(&model);
    let expected = format!(
        "crates/orders/src/reading.rs:{}: handler `read` is registered by no call of `handlers()`",
        line_of(OMNIA_MODULE, "pub(crate) async fn read")
    );
    assert!(
        correction.contains("every `pub(crate) async fn` handler in a part is registered")
            && correction.contains(&expected),
        "the correction names the unregistered handler at its line: {correction}"
    );
}
