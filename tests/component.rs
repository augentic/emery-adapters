//! Exercises every shipped adapter component under the Omnia WebAssembly runtime.

#![cfg(not(target_arch = "wasm32"))]

mod support;

use emery_sdk::Doc;
use emery_sdk::survey::{Inventory, Surface};
use emery_sdk::target::TargetAdapter;
use omnia_test::Seen;
use omnia_test::host::{Scratch, ScriptedModel, scratch};
use support::{Edit, File, edit_files, granted, leads, text, write_files};

// Every shipped adapter component must have a matching test here.
test_programs::foreach_adapter!();
test_programs::foreach_target!();

const BRIEF: &str = "Let users reset passwords by email.";

// One requirement, unanchored, so one answer serves a workspace seam and the
// inline value alike.
const CLAIM: &str =
    r#"{"claims":[{"kind":"requirement","id":"orders.create","statement":"Creates an order."}]}"#;

const REPORT: &str = r#"{"covered": ["REQ-001", "ADR-001"], "written": ["src/orders/index.ts", "src/index.ts", "test/orders.test.ts"]}"#;
const REACT_MUI_REPORT: &str = r#"{"covered": ["REQ-001", "ADR-001"], "written": ["src/orders/index.ts", "src/index.ts", "test/orders.test.tsx", "README.md"]}"#;
const OMNIA_REPORT: &str = r#"{"covered": ["REQ-001", "ADR-001"], "written": ["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]}"#;
// The handler and test markers the omnia adapter scaffolds for the assignment
// the driver hands it, and the bodies the scripted turn puts in their place.
const OMNIA_HANDLER_MARKER: &str = r#"    let _ = &input;
    todo!("REQ-001 orders.create: the handler")
"#;
const OMNIA_HANDLER_FILLED: &str = r#"    let CreateInput {} = input;
    let _ = omnia_sdk::keyvalue::default().await?.read("orders").await?;
    Ok(Json(CreateOutput {}))
"#;
const OMNIA_TEST_MARKER: &str = r#"#[ignore = "REQ-001 SCN-001: unfilled"]
async fn an_order_is_placed_with_it() {
    let runtime = boot(backends().await).await;
    let request = Request::post("/orders")
        .header(CONTENT_TYPE, "application/json")
        .body(Bytes::from("{}"))
        .expect("request");
    let (status, body) = call(&runtime, request).await;
    runtime.shutdown();
    let _ = (&status, &body);
    todo!("REQ-001 SCN-001: arrange, act, assert")
}
"#;
const OMNIA_TEST_FILLED: &str = r"async fn an_order_is_placed_with_it() {
    assert_eq!(1 + 1, 2);
}
";
// The verdict meeting the driver's first assignment: the one scenario of
// `REQ-001`, the decision, and the contract fixing its route.
const PASSED: &str = r#"{"checks": [
    {"name": "REQ-001 SCN-001", "obligation": "REQ-001", "scenario": "SCN-001", "contracts": ["CON-001"], "command": "true", "status": "passed", "output": ""},
    {"name": "ADR-001 is followed", "obligation": "ADR-001", "command": "true", "status": "passed", "output": ""},
    {"name": "CON-001 is honoured", "obligation": "CON-001", "command": "true", "status": "passed", "output": ""}
]}"#;

// The survey answer a surveying adapter's first turn is scripted with: one
// surface at the anchor that registers it, nothing unreached.
fn inventory(name: &str, anchor: &str, stem: &str) -> String {
    let inventory = Inventory {
        surfaces: vec![Surface {
            name: name.to_owned(),
            anchor: anchor.to_owned(),
            stem: stem.to_owned(),
        }],
        unreached: Vec::new(),
    };
    serde_json::to_string(&inventory).expect("the SDK's inventory serialises")
}

// A run over `project` and the inline value: `turns` workspace turns, the
// mount lent to each, then the inline value's under this build's
// `extract.md`, lending nothing.
async fn extracted(
    component: &str, docs: &[Doc], project: &Scratch, model: ScriptedModel, turns: usize,
) -> Vec<Seen> {
    let model = support::run(component, project, &[], model).await;
    let seen = model.seen();
    assert_eq!(seen.len(), turns + 1, "the workspace turns, then the inline value's");
    let lent = model.lent();
    assert!(lent[..turns].iter().all(Option::is_some), "the mount is lent to every workspace turn");
    assert!(lent[turns].is_none(), "the inline value lends nothing");
    leads(&seen[turns], docs, "extract.md");
    seen
}

// One `Init` + `Build` + `Verify` run of `component` over `project`, with
// both turns' prompts, workspace lends, and lowered worker grant checked.
async fn built<A: TargetAdapter>(
    component: &str, docs: &[Doc], project: &Scratch, model: ScriptedModel,
) -> Vec<Seen> {
    let model = support::build(component, project, &[], model).await;
    let seen = model.seen();
    assert_eq!(seen.len(), 2, "the init opens none, the build one completion, the verify one");
    leads(&seen[0], docs, "build.md");
    leads(&seen[1], docs, "verify.md");
    assert!(seen.iter().all(|request| request.workspace.is_some()), "the mount is lent to both");
    let grant = granted(&A::metadata().grants);
    assert!(grant.is_some(), "the shipped target spells what its worker reaches");
    for request in &seen {
        assert_eq!(request.worker, grant, "the turn carries the adapter's worker grant");
    }
    seen
}

fn assert_omnia_brief(brief: &str) {
    for needle in [
        "What the adapter scaffolded for this build before this turn:",
        "cargo check --target wasm32-wasip3",
        "- `crates/orders/build.rs`, `crates/orders/guest.rs`, \
         `crates/orders/tests/support/mod.rs`: scaffolded, the stem's component harness \
         (`boot(backends)`); leave them as they stand.",
        "the arrangement over `backends()`",
        "pub struct Context {",
        "pub mod config {",
        "pub const STATE_BUCKET: &str = \"default\";",
    ] {
        assert!(brief.contains(needle), "the brief and passages carry `{needle}`: {brief}");
    }
}

fn assert_omnia_stem(project: &Scratch) {
    for path in [
        "crates/orders/Cargo.toml",
        "crates/orders/build.rs",
        "crates/orders/guest.rs",
        "crates/orders/src/lib.rs",
        "crates/orders/tests/support/mod.rs",
    ] {
        assert!(
            project.read(path).is_some(),
            "the tree holds `{path}`, scaffolded through the lend"
        );
    }
    let manifest = text(project, "crates/orders/Cargo.toml");
    for line in [
        "name = \"orders-guest\"\npath = \"guest.rs\"\ncrate-type = [\"cdylib\"]\n",
        "omnia-test = { workspace = true, features = [\"build\"] }\n",
        "omnia-test = { workspace = true, features = [\"host\"] }\n",
        "omnia-wasi-websocket.workspace = true\n",
    ] {
        assert!(manifest.contains(line), "the stem manifest carries `{line}`: {manifest}");
    }
    assert!(
        text(project, "crates/orders/build.rs")
            .contains(".package(\"orders\")\n        .examples([\"orders-guest\"])"),
        "the stem's `build.rs` compiles `orders-guest`"
    );
    assert!(
        text(project, "crates/orders/guest.rs").contains("orders::handlers().into_router()"),
        "the stem's `guest.rs` exports the stem's handlers"
    );
    assert!(
        text(project, "crates/orders/src/lib.rs").contains(
            "use omnia_sdk::Handlers;\n\n/// The stem's handlers, merged onto the root \
             router.\npub fn handlers() -> Handlers {\n    Handlers::from([orders::handlers()])\n}"
        ),
        "the stem's entry exposes provider-free `handlers() -> Handlers`"
    );
    assert!(
        text(project, "crates/orders/tests/support/mod.rs")
            .contains("precompiled(ORDERS_GUEST).expect(\"guest precompiles\")"),
        "the stem's test support boots `ORDERS_GUEST`"
    );
    let tests = text(project, "crates/orders/tests/orders.rs");
    for line in [
        "mod support;\n",
        "use omnia_test::host::{Backends, send};\n",
        "use support::boot;\n",
        "async fn backends() -> Backends {\n    Backends::defaults().await\n}\n",
        "async fn call<B: Provides<WasiHttp>>(\n    runtime: &Runtime<B>, request: \
         Request<Bytes>,\n) -> (StatusCode, Value) {\n",
    ] {
        assert!(tests.contains(line), "the host-rung test prelude carries `{line}`: {tests}");
    }
}

// The survey turn opens first under `survey.md`, and the subject the code
// derives at the anchor the answer named reaches the seam: the outline
// reader ran as a guest over the lent tree.
#[tokio::test]
async fn emery_documentation() {
    let project = scratch();
    project.write("docs/orders.md", "# Orders\n\nPOST /orders creates an order.\n");
    let survey = inventory("Orders", "docs/orders.md#L1", "orders");

    let seen = extracted(
        test_programs::ADAPTER_EMERY_DOCUMENTATION,
        emery_documentation::PROSE,
        &project,
        ScriptedModel::answering([&survey, CLAIM, CLAIM]),
        2,
    )
    .await;

    leads(&seen[0], emery_documentation::PROSE, "survey.md");
    assert!(
        seen[0].messages[0].contains("- `docs/orders.md` — 3 lines; prose alone"),
        "the outline read from the lent tree: {}",
        seen[0].messages[0]
    );
    let subject = "- `Orders` — `docs/orders.md#L1-L3` — stem `orders` — ids lead with `orders`";
    assert!(
        seen[1].messages[0].contains(subject),
        "derived from the lent tree: {}",
        seen[1].messages[0]
    );
}

// The brief is read through the mount, so the file reaches the turn whole.
#[tokio::test]
async fn emery_intent() {
    let project = scratch();
    project.write("brief/intent.md", BRIEF);

    let seen = extracted(
        test_programs::ADAPTER_EMERY_INTENT,
        emery_intent::PROSE,
        &project,
        ScriptedModel::answering([CLAIM, CLAIM]),
        1,
    )
    .await;

    assert!(seen[0].messages[0].contains(BRIEF), "the brief read through the mount is the seam");
}

// The recording read through the mount is the seam: its brief names the
// anchor of the step that sent a request, and the routes the recorder saw
// join the answer as the adapter's own `endpoint` claims.
#[tokio::test]
async fn emery_recording() {
    const ITEMS: &str = r#"{"claims":[{"kind":"requirement","id":"items.add-item","statement":"Adds an item.","path":"items/behaviour.json#L282-L416"}]}"#;
    let project = scratch();
    project.write(
        "items/behaviour.json",
        include_str!("../examples/recording/recordings/items/behaviour.json"),
    );
    let model = ScriptedModel::answering([ITEMS]);

    let stdout = support::run_captured(
        test_programs::ADAPTER_EMERY_RECORDING,
        &project,
        &["evidence"],
        model.clone(),
    )
    .await
    .expect("the recording is accepted");

    let seen = model.seen();
    assert_eq!(seen.len(), 1, "one recording within the inline budget is one turn");
    assert!(model.lent()[0].is_some(), "the mount is lent to the turn");
    leads(&seen[0], emery_recording::PROSE, "extract.md");
    assert!(
        seen[0].messages[0].contains("— anchor `items/behaviour.json#L282-L416`"),
        "read from the lent tree: {}",
        seen[0].messages[0]
    );
    let evidence: emery_sdk::Evidence =
        serde_json::from_str(&stdout).unwrap_or_else(|err| panic!("evidence JSON: {err}"));
    assert!(
        evidence
            .claims
            .iter()
            .any(|claim| claim.extra(emery_sdk::Claim::ROUTE) == Some("POST /api/items")),
        "the recorded route is an endpoint: {stdout}"
    );
    let contract = evidence
        .claims
        .iter()
        .find(|claim| claim.kind == emery_sdk::ClaimKind::Contract)
        .unwrap_or_else(|| panic!("the operation's request is a contract: {stdout}"));
    assert_eq!(contract.requirements(), Some(vec!["items.add-item"]), "{stdout}");
    assert!(
        contract.content().is_some_and(|content| content.contains("POST /api/items\n")),
        "the contract defines the request: {stdout}"
    );
}

// The survey turn opens first under `survey.md`, and the surface the code
// derives at the anchor the answer named reaches the seam: the parser and
// the recogniser ran as a guest over the lent tree.
#[tokio::test]
async fn emery_typescript() {
    let project = scratch();
    project.write(
        "src/index.ts",
        "import express from \"express\";\nimport { ordersRouter } from \"./routes\";\n\nconst app = \
         express();\napp.use(\"/api\", ordersRouter());\napp.listen(3000);\n",
    );
    project.write(
        "src/routes.ts",
        "import { Router } from \"express\";\n\nexport function ordersRouter() {\n  const router = \
         Router();\n  router.post(\"/orders\", async (req, res) => {\n    res.json(req.body);\n  \
         });\n  return router;\n}\n",
    );
    let survey = inventory("POST /api/orders", "src/routes.ts#L5-L7", "orders");

    let seen = extracted(
        test_programs::ADAPTER_EMERY_TYPESCRIPT,
        emery_typescript::PROSE,
        &project,
        ScriptedModel::answering([&survey, CLAIM, CLAIM]),
        2,
    )
    .await;

    leads(&seen[0], emery_typescript::PROSE, "survey.md");
    let surface = "- Surface `POST /api/orders` — entry `src/routes.ts` — stem `orders`";
    assert!(
        seen[1].messages[0].contains(surface),
        "derived from the lent tree: {}",
        seen[1].messages[0]
    );
}

#[tokio::test]
async fn emery_python() {
    let project = scratch();
    project.write("app/__init__.py", "");
    project.write(
        "app/main.py",
        "from fastapi import FastAPI\n\nfrom .routers import orders\n\napp = FastAPI()\n\
         app.include_router(orders.router, prefix=\"/api\")\n",
    );
    project.write("app/routers/__init__.py", "");
    project.write(
        "app/routers/orders.py",
        "from fastapi import APIRouter\n\nrouter = APIRouter(prefix=\"/orders\")\n\n\n\
         @router.post(\"\")\nasync def create(body: dict) -> dict:\n    return body\n",
    );
    let survey = inventory("POST /api/orders", "app/routers/orders.py#L6-L8", "orders");

    let seen = extracted(
        test_programs::ADAPTER_EMERY_PYTHON,
        emery_python::PROSE,
        &project,
        ScriptedModel::answering([&survey, CLAIM, CLAIM]),
        2,
    )
    .await;

    leads(&seen[0], emery_python::PROSE, "survey.md");
    let surface = "- Surface `POST /api/orders` — entry `app/routers/orders.py` — stem `orders`";
    assert!(
        seen[1].messages[0].contains(surface),
        "derived from the lent tree: {}",
        seen[1].messages[0]
    );
}

// The init scaffolds the root manifests in the lent tree with no turn, the
// build writes the mount through `write_files`, a test titled for the
// requirement's scenario among it, its turns carry the worker grant, and its
// report and the verdict lift back to the driver.
#[tokio::test]
async fn emery_node() {
    let project = scratch();
    let written = write_files([
        File::new("src/orders/index.ts", "export function createOrder() {}\n"),
        File::new("src/index.ts", "export * as orders from \"./orders/index.ts\";\n"),
        File::new(
            "test/orders.test.ts",
            "test(\"REQ-001 SCN-001: an order placed with an item is answered\", () => {});\n",
        ),
    ]);
    let model = ScriptedModel::answering([REPORT, PASSED]).calling(0, [written]);

    built::<emery_node::Adapter>(
        test_programs::TARGET_EMERY_NODE,
        emery_node::PROSE,
        &project,
        model,
    )
    .await;

    for path in ["src/orders/index.ts", "src/index.ts", "test/orders.test.ts"] {
        assert!(project.read(path).is_some(), "the tree holds `{path}` written through the lend");
    }
    assert_eq!(
        project.read("package.json").as_deref(),
        Some(include_bytes!("../adapters/node/seed/package.json").as_slice()),
        "the root manifest reached the host's tree through the init"
    );
}

// The init scaffolds the root manifests and the shell in the lent tree with
// no turn, the build writes a stem's screen, its test, and the README
// through `write_files`, its turns carry the worker grant, and its report and
// the verdict lift back to the driver.
#[tokio::test]
async fn emery_react_mui() {
    let project = scratch();
    let written = write_files([
        File::new("src/orders/index.ts", "export const screens = [];\n"),
        File::new("src/index.ts", "export * as orders from \"./orders/index.ts\";\n"),
        File::new(
            "test/orders.test.tsx",
            "test(\"REQ-001 SCN-001: an order placed with an item is answered\", () => {});\n",
        ),
        File::new("README.md", "## Run\n\n    npm run dev\n"),
    ]);
    let model = ScriptedModel::answering([REACT_MUI_REPORT, PASSED]).calling(0, [written]);

    built::<emery_react_mui::Adapter>(
        test_programs::TARGET_EMERY_REACT_MUI,
        emery_react_mui::PROSE,
        &project,
        model,
    )
    .await;

    for path in ["src/orders/index.ts", "src/index.ts", "test/orders.test.tsx", "README.md"] {
        assert!(project.read(path).is_some(), "the tree holds `{path}` written through the lend");
    }
    assert_eq!(
        project.read("src/main.tsx").as_deref(),
        Some(include_bytes!("../adapters/react-mui/seed/src/main.tsx").as_slice()),
        "the entry reached the host's tree through the init"
    );
}

// The init scaffolds the template in the lent tree with no turn, the build
// scaffolds the assignment's skeleton from the typed assignment the driver
// lowered — the stem's crate and its lines in the seeded lists — before its
// turn, the handler from the typed route the driver lowered, which the turn
// fills with the test through `edit_files`, its turns carry the worker grant,
// and its report and the verdict lift back to the driver, the verify's check
// finding the static files standing as the template spells them.
#[tokio::test]
async fn emery_omnia() {
    let project = scratch();
    let edits = edit_files([
        Edit::new("crates/orders/src/orders.rs", OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
        Edit::new("crates/orders/tests/orders.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
    ]);
    let model = ScriptedModel::answering([OMNIA_REPORT, PASSED]).calling(0, [edits]);

    let seen = built::<emery_omnia::Adapter>(
        test_programs::TARGET_EMERY_OMNIA,
        emery_omnia::PROSE,
        &project,
        model,
    )
    .await;

    assert_omnia_brief(&seen[0].messages[0]);
    assert_omnia_stem(&project);
    let module = text(&project, "crates/orders/src/orders.rs");
    assert!(
        module.contains(OMNIA_HANDLER_FILLED) && !module.contains(OMNIA_HANDLER_MARKER),
        "the handler the guest scaffolded holds the body the turn filled: {module}"
    );
    for line in [
        "use omnia_sdk::{Handlers, Result};\n",
        "pub(crate) const ORDERS: &str = \"/orders\";\n",
        "pub(crate) fn handlers() -> Handlers {\n    Handlers::new().route(ORDERS, post(create))\n}\n",
        "pub(crate) async fn create(Json(input): Json<CreateInput>) -> Result<Json<CreateOutput>> {\n",
    ] {
        assert!(
            module.contains(line),
            "the typed route the driver lowered reached the skeleton as `{line}`: {module}"
        );
    }
    let tests = text(&project, "crates/orders/tests/orders.rs");
    assert!(
        tests.contains(OMNIA_TEST_FILLED) && !tests.contains("#[ignore"),
        "the test the guest scaffolded is filled and run: {tests}"
    );
    assert!(
        text(&project, "src/lib.rs").contains(
            "    Handlers::from([\n        // one `<stem>::handlers(),` per stem, each added at \
             the end\n        orders::handlers(),\n    ])\n    \
             .into_router()\n"
        ),
        "the seeded root router holds the stem's entry the guest added under its comment"
    );
    let seeded = |path: &str| {
        omnia_template::entry(path).unwrap_or_else(|| panic!("`{path}` is a seed")).body.as_bytes()
    };
    for path in ["crates/common/src/lib.rs", ".gitignore"] {
        assert_eq!(
            project.read(path).as_deref(),
            Some(seeded(path)),
            "`{path}` reached the host's tree through the init, as the template spells it"
        );
    }
    assert!(
        project.read(".github/workflows/ci.yaml").is_some(),
        "a seed under a hidden directory reached the host's tree"
    );
}

// Two proposals built over one tree: the first scaffolds the stem's part, and
// the second, adding a read beside the create the code already names, extends
// the held module and test file in place with its route, handler, and test
// without laying the create again or creating a numbered module.
#[tokio::test]
async fn emery_omnia_amended() {
    let project = scratch();
    let first_edits = edit_files([
        Edit::new(
            "crates/orders/src/orders.rs",
            "REQ-001 orders.create: the handler",
            OMNIA_HANDLER_FILLED.trim_end(),
        ),
        Edit::new(
            "crates/orders/tests/orders.rs",
            "REQ-001 SCN-001: arrange, act, assert",
            OMNIA_TEST_FILLED.trim_end(),
        ),
    ]);
    let second_edits = edit_files([
        Edit::new(
            "crates/orders/src/orders.rs",
            "REQ-002 orders.read: the handler",
            "    let _ = (&id, omnia_sdk::keyvalue::default().await?.read(\"orders\").await?);\n    Ok(Json(ReadOutput {}))",
        ),
        Edit::new(
            "crates/orders/tests/orders.rs",
            "REQ-002 SCN-001: arrange, act, assert",
            "async fn an_order_is_read_by_its_id() {\n    assert_eq!(2 + 2, 4);\n}",
        ),
    ]);
    let second_report = r#"{"covered": ["REQ-002"], "written": ["crates/orders/src/orders.rs", "crates/orders/tests/orders.rs"]}"#;
    let second_passed = r#"{"checks": [{"name": "REQ-002 SCN-001", "obligation": "REQ-002", "scenario": "SCN-001", "contracts": ["CON-002"], "command": "true", "status": "passed", "output": ""}, {"name": "ADR-001 is followed", "obligation": "ADR-001", "command": "true", "status": "passed", "output": ""}, {"name": "CON-002 is honoured", "obligation": "CON-002", "command": "true", "status": "passed", "output": ""}]}"#;
    let model = ScriptedModel::answering([OMNIA_REPORT, PASSED, second_report, second_passed])
        .calling(0, [first_edits])
        .calling(2, [second_edits]);

    let model =
        support::build(test_programs::TARGET_EMERY_OMNIA, &project, &["amended"], model).await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "each proposal's build completion, then its verify");
    assert!(
        seen[2].messages[0].contains("- `crates/orders/src/orders.rs`: held, extended."),
        "the brief names the held module as extended: {}",
        seen[2].messages[0]
    );
    let module = text(&project, "crates/orders/src/orders.rs");
    for carried in [
        "Handlers::new().route(ORDERS, post(create)).route(ORDERS_ID, get(read))",
        "pub(crate) async fn create(Json(input): Json<CreateInput>) -> Result<Json<CreateOutput>>",
        "pub(crate) async fn read(Path(id): Path<String>) -> Result<Json<ReadOutput>>",
    ] {
        assert!(module.contains(carried), "the extended module carries `{carried}`: {module}");
    }
    assert_eq!(
        module.matches("REQ-001 orders.create").count(),
        1,
        "the create is laid once: {module}"
    );
    let tests = text(&project, "crates/orders/tests/orders.rs");
    for carried in
        ["async fn an_order_is_placed_with_it()", "async fn an_order_is_read_by_its_id()"]
    {
        assert!(tests.contains(carried), "the extended test file carries `{carried}`: {tests}");
    }
    assert!(!tests.contains("#[ignore"), "both scenario tests are filled: {tests}");
}
