//! Tests each shipped source adapter component against a scripted model.

#![cfg(not(target_arch = "wasm32"))]

mod support;

use std::path::Path;

use emery_sdk::survey::{Inventory, Surface};
use emery_sdk::{Claim, ClaimKind, Doc, Error, Evidence};
use omnia::ExitStatus;
use omnia_sdk::{ErrorBody, ErrorKind};
use omnia_test::host::{Scratch, ScriptedModel, scratch};
use omnia_test::{Exchange, Seen};

const BRIEF: &str = "Let users reset passwords by email.";

// The source name every input carries, and the value every run's second
// extract carries inline.
const KEY: &str = "source";
const INLINE: &str = "Ship the orders API with idempotent retries.";

// The prompts as this build compiled them in.
mod prompt {
    use emery_sdk::{Doc, body};

    pub fn extract(docs: &[Doc]) -> &'static str {
        prompt(docs, "extract.md")
    }

    pub fn survey(docs: &[Doc]) -> &'static str {
        prompt(docs, "survey.md")
    }

    fn prompt(docs: &[Doc], path: &str) -> &'static str {
        body(docs, path).unwrap_or_else(|| panic!("`{path}` is in the adapter's `PROSE`"))
    }
}

enum Input<'a> {
    Workspace(&'a Scratch),
    Value(&'a str),
}

// A shipped source adapter: its name, its built component, and the prose its
// turns open under.
struct Shipped {
    name: &'static str,
    component: &'static str,
    docs: &'static [Doc],
}

impl Shipped {
    const fn new(name: &'static str, component: &'static str, docs: &'static [Doc]) -> Self {
        Self {
            name,
            component,
            docs,
        }
    }

    // One `extract` over `input`, through the component's export.
    async fn call(&self, input: &Input<'_>, model: &ScriptedModel) -> Result<Evidence, Error> {
        let run = match *input {
            Input::Workspace(project) => {
                support::run_captured(self.component, project, &["evidence"], model.clone()).await
            }
            Input::Value(text) => {
                support::run_captured(
                    self.component,
                    &scratch(),
                    &["evidence", text],
                    model.clone(),
                )
                .await
            }
        };
        if run.status == ExitStatus::SUCCESS {
            Ok(serde_json::from_str(&run.stdout)
                .unwrap_or_else(|err| panic!("evidence JSON: {err}: {}", run.stdout)))
        } else {
            assert!(run.stdout.is_empty(), "a failure writes nothing to stdout: {}", run.stdout);
            let body: ErrorBody = serde_json::from_str(support::envelope(&run.stderr))
                .unwrap_or_else(|err| {
                    panic!("error envelope JSON (status {:?}): {err}: {}", run.status, run.stderr)
                });
            let kind = match run.status.code_u8() {
                1 => ErrorKind::BadRequest,
                2 => ErrorKind::NotFound,
                3 => ErrorKind::ServerError,
                4 => ErrorKind::BadGateway,
                5 => ErrorKind::Conflict,
                code => panic!("unexpected exit code {code}: {}", run.stderr),
            };
            Err(Error::new(kind, body.error, body.message))
        }
    }

    // A run over `project`: one extract over the tree lent as the source,
    // then one over an inline value, each held to the claim gate, the
    // script consumed exactly.
    async fn run(&self, project: &Scratch, model: ScriptedModel) -> ScriptedModel {
        support::run(self.component, project, &[], model).await
    }

    // One answer per workspace seam, and one for the inline value.
    async fn extract(&self, project: &Scratch, seams: usize) -> ScriptedModel {
        let answer = answer();
        let answers = std::iter::repeat_n(answer.as_str(), seams + 1);
        self.run(project, ScriptedModel::answering(answers)).await
    }

    // A surveying adapter's run over a workspace: the scripted survey answer,
    // then one answer per seam, and one for the inline value.
    async fn mined(&self, project: &Scratch, inventory: &str, seams: usize) -> ScriptedModel {
        let answer = answer();
        let answers =
            std::iter::once(inventory).chain(std::iter::repeat_n(answer.as_str(), seams + 1));
        self.run(project, ScriptedModel::answering(answers)).await
    }

    // A `bad_request` over the tree, or over `inline`, the script consumed exactly.
    async fn refused(
        &self, project: &Scratch, inline: Option<&str>, model: ScriptedModel,
    ) -> ScriptedModel {
        let input = inline.map_or_else(|| workspace(project), value);
        let refusal = self.call(&input, &model).await.expect_err("extract is refused");
        assert_eq!(
            refusal.kind(),
            ErrorKind::BadRequest,
            "`{}` refused with the wrong class: {}",
            self.name,
            refusal.description()
        );
        model.assert_exhausted();
        model
    }

    // The `type` claims the adapter joins by its own reading: over the
    // workspace, the declarations `names` and no other, each anchored at its
    // lines; over `inline`, its `exported` declaration alone, unanchored.
    #[expect(dead_code, reason = "ts and py type scenarios port in B5–B7")]
    async fn types(
        &self, project: &Scratch, inline: &str, exported: &str, names: &[&str],
        model: ScriptedModel,
    ) -> ScriptedModel {
        let evidence = self.accepted(&workspace(project), &model).await;
        check_evidence(&evidence);
        let mut expected = names.to_vec();
        expected.sort_unstable();
        assert_eq!(declared(&evidence), expected, "the workspace's declarations, and no other");
        for claim in evidence.claims.iter().filter(|claim| claim.kind == ClaimKind::Type) {
            let path = claim.path.as_deref().expect("a declaration of the tree is anchored");
            assert!(path.contains("#L"), "anchored at its lines: {path}");
        }

        let evidence = self.accepted(&value(inline), &model).await;
        check_evidence(&evidence);
        assert_eq!(
            declared(&evidence),
            [exported],
            "the value's exported declaration, and no other"
        );
        let inline = evidence.claims.iter().find(|claim| claim.kind == ClaimKind::Type);
        assert_eq!(inline.and_then(|claim| claim.path.clone()), None, "a value has no file");
        model.assert_exhausted();
        model
    }

    // The `contract` claims the adapter joins by its own reading: over the
    // workspace, one per surface with a trigger — the surface's id, the
    // extra the trigger is carried as and the trigger as the SDK spells it,
    // the anchor of its registration — and no other; over `inline`, none,
    // since a value is never surveyed.
    #[expect(dead_code, reason = "ts and py contract scenarios port in B5–B6")]
    async fn contracts(
        &self, project: &Scratch, inline: &str, triggered: &[(&str, &str, &str, &str)],
        model: ScriptedModel,
    ) -> ScriptedModel {
        let evidence = self.accepted(&workspace(project), &model).await;
        check_evidence(&evidence);
        assert_eq!(triggers(&evidence), triggered, "the surfaces with a trigger, and no other");

        let evidence = self.accepted(&value(inline), &model).await;
        check_evidence(&evidence);
        assert!(triggers(&evidence).is_empty(), "a value has no trigger");
        model.assert_exhausted();
        model
    }

    // Returns the workspace seams' turns of a run that surveys by code alone.
    fn prompted(&self, model: &ScriptedModel, seams: usize) -> Vec<String> {
        let seen = model.seen();
        assert_eq!(
            seen.len(),
            seams + 1,
            "each seam opens one completion, the inline value one more"
        );
        for request in &seen {
            system(request, prompt::extract(self.docs));
        }
        seen[..seams].iter().map(|request| request.messages[0].clone()).collect()
    }

    // Returns the workspace seams' turns of a surveying adapter's run, which
    // the survey turn opens under `survey.md` — one per workspace, none for
    // the inline value — before the seams' under `extract.md`.
    fn surveyed(&self, model: &ScriptedModel, seams: usize) -> Vec<String> {
        let seen = model.seen();
        assert_eq!(
            seen.len(),
            seams + 2,
            "the survey opens one completion, each seam one, the inline value one more and no \
             survey"
        );
        system(&seen[0], prompt::survey(self.docs));
        for request in &seen[1..] {
            system(request, prompt::extract(self.docs));
        }
        seen[1..=seams].iter().map(|request| request.messages[0].clone()).collect()
    }

    async fn accepted(&self, input: &Input<'_>, model: &ScriptedModel) -> Evidence {
        self.call(input, model).await.unwrap_or_else(|refusal| {
            panic!("`{}` refused `{KEY}`: {}", self.name, refusal.description())
        })
    }
}

const DOCUMENTATION: Shipped = Shipped::new(
    "documentation",
    test_programs::ADAPTER_EMERY_DOCUMENTATION,
    emery_documentation::PROSE,
);
const INTENT: Shipped =
    Shipped::new("intent", test_programs::ADAPTER_EMERY_INTENT, emery_intent::PROSE);
#[expect(dead_code, reason = "ts scenarios port in B4–B5")]
const TYPESCRIPT: Shipped =
    Shipped::new("typescript", test_programs::ADAPTER_EMERY_TYPESCRIPT, emery_typescript::PROSE);
#[expect(dead_code, reason = "py scenarios port in B6–B7")]
const PYTHON: Shipped =
    Shipped::new("python", test_programs::ADAPTER_EMERY_PYTHON, emery_python::PROSE);

const fn workspace(project: &Scratch) -> Input<'_> {
    Input::Workspace(project)
}

const fn value(text: &str) -> Input<'_> {
    Input::Value(text)
}

fn check_evidence(evidence: &Evidence) {
    assert!(!evidence.claims.is_empty(), "evidence carries no claims");
    let findings = evidence.findings();
    assert!(findings.is_empty(), "claim gate findings:\n{}", findings.join("\n"));
}

// The signature of the `type` claim declaring `name`.
#[expect(dead_code, reason = "ts and py type scenarios port in B5–B7")]
fn signature<'e>(evidence: &'e Evidence, name: &str) -> &'e str {
    evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Type)
        .find(|claim| claim.type_name() == Some(name))
        .and_then(Claim::signature)
        .unwrap_or_else(|| panic!("`{name}` is declared"))
}

// The `type` claims' declared names, sorted; every one carries a signature.
#[expect(dead_code, reason = "ts and py type scenarios port in B5–B7")]
fn declared(evidence: &Evidence) -> Vec<&str> {
    let mut names: Vec<&str> = evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Type)
        .map(|claim| {
            assert!(
                claim.signature().is_some_and(|s| !s.is_empty()),
                "a declaration carries its text"
            );
            claim.type_name().expect("a declaration is named")
        })
        .collect();
    names.sort_unstable();
    names
}

// The `contract` claims' ids, the extra each carries its trigger as with the
// trigger, and anchors, sorted by id.
#[expect(dead_code, reason = "ts and py contract scenarios port in B5–B6")]
fn triggers(evidence: &Evidence) -> Vec<(&str, &str, &str, &str)> {
    let mut triggers: Vec<(&str, &str, &str, &str)> = evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Contract)
        .map(|claim| {
            let id = claim.id.as_deref().expect("a contract carries its surface's id");
            let (key, value) = ["route", "message"]
                .into_iter()
                .find_map(|key| Some((key, claim.extras.get(key)?.as_str()?)))
                .expect("a contract carries its trigger");
            let path = claim.path.as_deref().expect("a contract is anchored at its surface");
            (id, key, value, path)
        })
        .collect();
    triggers.sort_unstable();
    triggers
}

// The survey answer a surveying workspace's first turn is scripted with:
// the SDK's inventory as the model would answer it — each surface named at
// the anchor that registers or declares it, under the stem its ids lead
// with — and the modules no surface reaches.
fn inventory(surfaces: &[(&str, &str, &str)], unreached: &[&str]) -> String {
    let inventory = Inventory {
        surfaces: surfaces
            .iter()
            .map(|&(name, anchor, stem)| Surface {
                name: name.to_owned(),
                anchor: anchor.to_owned(),
                stem: stem.to_owned(),
            })
            .collect(),
        unreached: unreached.iter().map(|&path| path.to_owned()).collect(),
    };
    serde_json::to_string(&inventory).expect("the SDK's inventory serialises")
}

// Unanchored, so one answer serves a workspace seam and the inline value alike;
// what the SDK holds a `path` to is its own suite's.
fn answer() -> String {
    claim("orders.create")
}

// A requirement under `id`'s stem, for a seam the typescript adapter holds to it.
fn claim(id: &str) -> String {
    serde_json::json!({
        "claims": [{ "kind": "requirement", "id": id, "statement": "Creates an order." }]
    })
    .to_string()
}

// A claim no stem holds, for the seams a concurrent run consumes in any order.
fn decision() -> String {
    serde_json::json!({ "claims": [{ "kind": "decision", "statement": "Orders are rows." }] })
        .to_string()
}

fn tree(project: &Scratch, files: &[&str]) {
    for file in files {
        project.write(file, "");
    }
}

fn modules(project: &Scratch, files: &[(&str, &str)]) {
    for (file, text) in files {
        project.write(file, *text);
    }
}

// `head`, then padding past the SDK's inline budget, so the tree is cut by stem.
#[expect(dead_code, reason = "ts scenarios port in B4–B5")]
fn bulk(project: &Scratch, file: &str, head: &str) {
    padded(project, file, head, "// padding\n");
}

// `bulk`, for a Python module.
#[expect(dead_code, reason = "py scenarios port in B6–B7")]
fn py_bulk(project: &Scratch, file: &str, head: &str) {
    padded(project, file, head, "# padding\n");
}

fn padded(project: &Scratch, file: &str, head: &str, line: &str) {
    let count = usize::try_from(emery_sdk::INLINE_BYTES).expect("fits") / line.len() + 1;
    project.write(file, format!("{head}{}", line.repeat(count)));
}

// A committed fixture under `evals/cases/<name>/fixture`, copied whole into
// the scratch — less the `node_modules` and `dist` a checkout may hold — so
// the component runs over the real tree the eval's case of that name runs over.
#[expect(dead_code, reason = "ts scenarios port in B4–B5")]
fn fixture(project: &Scratch, name: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("evals/cases").join(name).join("fixture");
    copy_tree(&root, project, "");
}

#[expect(dead_code, reason = "ts scenarios port in B4–B5")]
fn copy_tree(from: &Path, project: &Scratch, under: &str) {
    let entries = std::fs::read_dir(from).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
    for entry in entries {
        let entry = entry.expect("a readable directory entry");
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(name.as_str(), "node_modules" | "dist") {
            continue;
        }
        let path = if under.is_empty() { name } else { format!("{under}/{name}") };
        if entry.file_type().expect("a file type").is_dir() {
            copy_tree(&entry.path(), project, &path);
        } else {
            project.write(&path, std::fs::read(entry.path()).expect("a readable fixture file"));
        }
    }
}

// The `check` rounds a surveying adapter's mining turns put, after the
// survey's — the run's first exchange, which accepted the scripted inventory
// at once.
fn checked(model: &ScriptedModel) -> Vec<Exchange> {
    let exchanges = model.exchanges();
    let (survey, mining) = exchanges.split_first().expect("the survey's check is recorded");
    assert_eq!(survey.tool, "check", "the survey's answer is checked before any seam opens");
    assert_eq!(survey.outcome, Ok(String::new()), "the inventory is accepted at once");
    mining.to_vec()
}

// What the SDK appends after the prompt is the SDK's fact, asserted over the
// `gated` probe.
fn system(request: &Seen, prompt: &str) {
    let system = request.system.as_deref().expect("a system prompt");
    assert!(system.starts_with(prompt), "the compiled-in prompt leads the system");
}

// The surface lines are the typescript adapter's own, so they are what the
// call is told: each surface's name, entry, and stem, in the turn's order.
#[expect(dead_code, reason = "ts and py scenarios port in B4–B7")]
fn surfaces(turn: &str) -> Vec<(&str, &str, &str)> {
    turn.lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("- Surface `")?;
            let (name, rest) = rest.split_once("` — entry `")?;
            let (entry, rest) = rest.split_once("` — stem `")?;
            let (stem, _) = rest.split_once("`:")?;
            Some((name, entry, stem))
        })
        .collect()
}

// The turn that names `surface`, among a run's workspace turns.
#[expect(dead_code, reason = "ts and py scenarios port in B4–B7")]
fn turn_for<'t>(turns: &'t [String], surface: &str) -> &'t String {
    let naming: Vec<&String> =
        turns.iter().filter(|turn| turn.contains(&format!("- Surface `{surface}`"))).collect();
    assert_eq!(naming.len(), 1, "`{surface}` is one seam's alone, got {naming:?}");
    naming[0]
}

// The survey answer that names no subject, every document listed under
// `unreached`, so the documentation tree falls to the directory cut.
fn unplaced(files: &[&str]) -> String {
    inventory(&[], files)
}

// Every group appears together in exactly one turn.
fn partitioned(turns: &[String], groups: &[&[&str]]) {
    assert_eq!(turns.len(), groups.len(), "one turn per seam");
    for group in groups {
        let naming: Vec<&String> =
            turns.iter().filter(|turn| group.iter().any(|file| turn.contains(file))).collect();
        assert_eq!(naming.len(), 1, "{group:?} is one seam's alone, got {naming:?}");
        assert!(
            group.iter().all(|file| naming[0].contains(file)),
            "{group:?} is listed together: {}",
            naming[0]
        );
    }
}

// Every seam of a tree the survey named no subject in is told so.
fn unsurveyed(turns: &[String]) {
    for turn in turns {
        assert!(
            turn.contains("No subject was found in this tree"),
            "the seam is told no subject was found: {turn}"
        );
    }
}

// One document, one subject at its title: the survey turn opens first, over
// the document's outline, and the one seam is told the subject, the lines
// it spans, the stem, and the id its claims lead with, the document inlined.
#[tokio::test]
async fn documentation() {
    let project = scratch();
    project.write("docs/orders.md", "# Orders\n\nPOST /orders creates an order.\n");
    let survey = inventory(&[("Orders", "docs/orders.md#L1", "orders")], &[]);

    let model = DOCUMENTATION.mined(&project, &survey, 1).await;

    let turns = DOCUMENTATION.surveyed(&model, 1);
    let facts = &model.seen()[0].messages[0];
    for fact in ["- `docs/orders.md` — 3 lines; prose alone", "  - L1 # Orders"] {
        assert!(facts.contains(fact), "{fact} is among the facts: {facts}");
    }
    assert!(
        turns[0].contains(
            "Every subject of the source `source` — 1 subject in 1 document under the stem \
             `orders`."
        ),
        "the seam is led by its subjects: {}",
        turns[0]
    );
    assert!(
        turns[0].contains(
            "- `Orders` — `docs/orders.md#L1-L3` — stem `orders` — ids lead with `orders`"
        ),
        "the seam is told the subject: {}",
        turns[0]
    );
    assert!(
        turns[0].contains("### `docs/orders.md` (3 lines)"),
        "the document is inlined: {}",
        turns[0]
    );
}

// The survey turn carries every document that reads as text with its
// outline — its length, each heading at its line, what its body holds, or
// where it opens when it has no heading — and never a file that does not;
// from the accepted anchors the code derives each subject's span and lead,
// and the one seam within the budget is held to every stem, the document
// placed under no subject named as context and inlined for no call.
#[tokio::test]
async fn docs_subjects() {
    let project = scratch();
    modules(
        &project,
        &[
            (
                "README.md",
                "# Toolshed docs\n\n- [Returning a tool](guides/returning-a-tool.md)\n- \
                 [Accounts](reference/accounts.md)\n",
            ),
            (
                "features/invoices.feature",
                "Feature: Invoices\n\n  Scenario: Paying an invoice\n    Given an open invoice\n    \
                 When it is paid\n    Then it is closed\n",
            ),
            (
                "guides/returning-a-tool.md",
                "# Returning a tool\n\nBring the tool back to the counter.\n\n## At the \
                 counter\n\nStaff check it in.\n\n## Returning late\n\nA fee applies after the due \
                 date.\n",
            ),
            ("joining.md", "Members join at the counter.\n\nThey pay a fee.\n"),
            (
                "policies/late-returns.md",
                "# Late returns policy\n\n| Days late | Fee |\n| --- | --- |\n| 1 | 2 |\n",
            ),
            (
                "reference/accounts.md",
                "# Accounts\n\nEvery member has an account.\n\n## Membership\n\n- Members join at \
                 the counter.\n\n## Signing in\n\nA member signs in with a password.\n",
            ),
        ],
    );
    project.write("logo.png", [0x89, b'P', b'N', b'G', 0xFF, 0xFE]);
    let survey = inventory(
        &[
            ("Invoices", "features/invoices.feature#L1", "invoices"),
            ("Returning a tool", "guides/returning-a-tool.md#L1", "returns"),
            ("Joining", "joining.md#L1", "membership"),
            ("Late returns policy", "policies/late-returns.md#L1", "returns"),
            ("Membership", "reference/accounts.md#L5", "membership"),
            ("Signing in", "reference/accounts.md#L9", "sign-in"),
        ],
        &["README.md"],
    );
    let answer = claim("returns.late-returns-policy.fee");

    let model =
        DOCUMENTATION.run(&project, ScriptedModel::answering([&survey, &answer, &answer])).await;

    let turns = DOCUMENTATION.surveyed(&model, 1);
    let facts = &model.seen()[0].messages[0];
    for fact in [
        "- `README.md` — 4 lines; lists",
        "  - L1 # Toolshed docs",
        "- `features/invoices.feature` — 6 lines; steps",
        "  - L1 # Invoices",
        "  - L3 ### Paying an invoice",
        "- `joining.md` — 3 lines; prose alone",
        "  - no heading; opens at L1: Members join at the counter.",
        "- `policies/late-returns.md` — 5 lines; tables",
        "- `reference/accounts.md` — 11 lines; lists",
        "  - L5 ## Membership",
        "  - L9 ## Signing in",
        "### `reference/accounts.md` (11 lines)",
    ] {
        assert!(facts.contains(fact), "{fact} is among the facts: {facts}");
    }
    assert!(!facts.contains("logo.png"), "a file that is not text is no document: {facts}");
    let turn = &turns[0];
    for expected in [
        "Every subject of the source `source` — 6 subjects in 5 documents under the stems \
         `invoices`, `membership`, `returns`, `sign-in`.",
        "- `Invoices` — `features/invoices.feature#L1-L6` — stem `invoices` — ids lead with \
         `invoices`",
        "- `Returning a tool` — `guides/returning-a-tool.md#L1-L11` — stem `returns` — ids lead \
         with `returns.returning-a-tool`",
        "- `Joining` — `joining.md#L1-L3` — stem `membership` — ids lead with `membership.joining`",
        "- `Late returns policy` — `policies/late-returns.md#L1-L5` — stem `returns` — ids lead \
         with `returns.late-returns-policy`",
        "- `Membership` — `reference/accounts.md#L1-L8` — stem `membership` — ids lead with \
         `membership.accounts`",
        "- `Signing in` — `reference/accounts.md#L9-L11` — stem `sign-in` — ids lead with \
         `sign-in`",
        "The survey placed this document under no subject — an index, a readme, a glossary, a \
         changelog: `README.md`. It is in `$SOURCE_DIR` for context and never a `path`.",
        "### `joining.md` (3 lines)",
    ] {
        assert!(turn.contains(expected), "{expected} is in the turn: {turn}");
    }
    assert!(
        !turn.contains("### `README.md`"),
        "an unreached document is inlined for no call: {turn}"
    );
}

// A page whose rule names a product in passing: the requirement that quotes
// it is refused, and the answer that states the rule by role beside a
// `decision` carrying the line verbatim is accepted, the decision reaching
// the evidence anchored at the line, so the design lands the product and the
// specification keeps the rule.
#[tokio::test]
async fn docs_decision() {
    const RULE: &str = "Reset tokens are kept in Redis and expire with the link.";
    let project = scratch();
    project.write("docs/password-reset.md", format!("# Password reset\n\n{RULE}\n"));
    let survey =
        inventory(&[("Password reset", "docs/password-reset.md#L1", "password-reset")], &[]);
    let quoted = serde_json::json!({
        "claims": [{
            "kind": "requirement",
            "id": "password-reset.token-store",
            "path": "docs/password-reset.md#L3",
            "statement": RULE,
        }]
    })
    .to_string();
    let decided = serde_json::json!({
        "claims": [
            {
                "kind": "requirement",
                "id": "password-reset.token-store",
                "path": "docs/password-reset.md#L3",
                "statement": "Reset tokens are kept in the cache and expire with the link.",
            },
            { "kind": "decision", "path": "docs/password-reset.md#L3", "decision": RULE },
        ]
    })
    .to_string();
    let answer = answer();
    let model = ScriptedModel::answering([&survey, &quoted, &decided, &answer]);

    let evidence = DOCUMENTATION.accepted(&workspace(&project), &model).await;
    check_evidence(&evidence);
    let inline = DOCUMENTATION.accepted(&value(INLINE), &model).await;
    check_evidence(&inline);
    model.assert_exhausted();

    DOCUMENTATION.surveyed(&model, 2);
    let exchanges = checked(&model);
    let finding = exchanges[0].outcome.as_ref().expect_err("the statement naming it is refused");
    assert!(
        finding.contains("- claim 0: `statement` names the technology `redis`;"),
        "the finding names the claim and the technology: {finding}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the decided answer is accepted");
    let kinds: Vec<ClaimKind> = evidence.claims.iter().map(|claim| claim.kind).collect();
    assert_eq!(kinds, [ClaimKind::Requirement, ClaimKind::Decision]);
    let decision = &evidence.claims[1];
    assert_eq!(decision.decision(), Some(RULE), "the decision carries the line verbatim");
    assert_eq!(decision.path.as_deref(), Some("docs/password-reset.md#L3"), "anchored at the line");
    assert_eq!(decision.id, None, "a decision carries no id");
}

// A page that withdraws a reset path: the `retire` whose id leads with
// another stem is refused, since the stem check reaches the kind, and the
// answer that leads it with the subject's stem is accepted, the withdrawal
// reaching the evidence anchored at the line under the id of the behaviour
// withdrawn.
#[tokio::test]
async fn docs_retire() {
    const WITHDRAWAL: &str =
        "Security questions are no longer offered as a way to reset a password.";
    let project = scratch();
    project.write(
        "docs/password-reset.md",
        format!(
            "# Password reset\n\nA user requests a reset link by email.\n\nDeprecated: \
             {WITHDRAWAL}\n"
        ),
    );
    let survey =
        inventory(&[("Password reset", "docs/password-reset.md#L1", "password-reset")], &[]);
    let claims = |id: &str| {
        serde_json::json!({
            "claims": [
                {
                    "kind": "requirement",
                    "id": "password-reset.request",
                    "path": "docs/password-reset.md#L3",
                    "statement": "A user requests a reset link by email.",
                },
                {
                    "kind": "retire",
                    "id": id,
                    "path": "docs/password-reset.md#L5",
                    "statement": WITHDRAWAL,
                },
            ]
        })
        .to_string()
    };
    let strayed = claims("accounts.security-questions");
    let corrected = claims("password-reset.security-questions");
    let answer = answer();
    let model = ScriptedModel::answering([&survey, &strayed, &corrected, &answer]);

    let evidence = DOCUMENTATION.accepted(&workspace(&project), &model).await;
    check_evidence(&evidence);
    let inline = DOCUMENTATION.accepted(&value(INLINE), &model).await;
    check_evidence(&inline);
    model.assert_exhausted();

    DOCUMENTATION.surveyed(&model, 2);
    let exchanges = checked(&model);
    let finding = exchanges[0].outcome.as_ref().expect_err("the strayed id is refused");
    assert!(
        finding.contains(
            "- claim 1: id `accounts.security-questions` leads with `accounts`, not a stem of \
             this seam (`password-reset`)"
        ),
        "the finding names the claim and the seam's stem: {finding}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the corrected answer is accepted");
    let kinds: Vec<ClaimKind> = evidence.claims.iter().map(|claim| claim.kind).collect();
    assert_eq!(kinds, [ClaimKind::Requirement, ClaimKind::Retire]);
    let retire = &evidence.claims[1];
    assert_eq!(
        retire.id.as_deref(),
        Some("password-reset.security-questions"),
        "the id names the behaviour withdrawn"
    );
    assert_eq!(retire.statement(), WITHDRAWAL, "the statement carries the withdrawal");
    assert_eq!(retire.path.as_deref(), Some("docs/password-reset.md#L5"), "anchored at the line");
}

// A tree past the inline budget is one seam per stem, each over the documents
// its subjects anchor in, held to that stem alone and told the others are
// other calls'.
#[tokio::test]
async fn docs_stems() {
    let project = scratch();
    padded(&project, "orders.md", "# Orders\n\n", "Orders are placed at the counter.\n");
    project.write("returns.md", "# Returns\n\nA tool is returned at the counter.\n");
    let survey = inventory(
        &[("Orders", "orders.md#L1", "orders"), ("Returns", "returns.md#L1", "returns")],
        &[],
    );
    let decision = decision();

    let model = DOCUMENTATION
        .run(&project, ScriptedModel::answering([&survey, &decision, &decision, &decision]))
        .await;

    let turns = DOCUMENTATION.surveyed(&model, 2);
    for (stem, other, subject) in [
        ("orders", "returns", "- `Orders` — `orders.md#L1-L"),
        (
            "returns",
            "orders",
            "- `Returns` — `returns.md#L1-L3` — stem `returns` — ids lead with `returns`",
        ),
    ] {
        let led = format!("Stem `{stem}` of the source `source` — 1 subject in 1 document.");
        let turn = turns
            .iter()
            .find(|turn| turn.contains(&led))
            .unwrap_or_else(|| panic!("one seam is `{stem}`'s: {turns:?}"));
        assert!(turn.contains(subject), "the seam is told its subject: {turn}");
        assert!(
            turn.contains(&format!(
                "The other stem of this tree — `{other}` — is other calls'; claim nothing under \
                 it, and nothing from a document this call does not list."
            )),
            "the other stem is other calls': {turn}"
        );
        assert!(
            !turn.contains(&format!("### `{other}.md`")),
            "the other stem's document is not inlined: {turn}"
        );
    }
}

// Two subjects at one line, and a document neither named as a subject's
// entry nor listed as unreached, are findings the answer comes back with
// together; the corrected answer is accepted, and the run goes on to mine.
#[tokio::test]
async fn docs_survey_check() {
    let project = scratch();
    modules(
        &project,
        &[
            ("api/orders.md", "# Orders\n\nPlace an order.\n"),
            ("guide/intro.md", "# Intro\n\nStart here.\n"),
            ("guide/setup.md", "# Setup\n\nInstall it.\n"),
        ],
    );
    let strayed = inventory(
        &[("Orders", "api/orders.md#L1", "orders"), ("Placing", "api/orders.md#L1", "orders")],
        &["guide/intro.md"],
    );
    let corrected = inventory(
        &[("Orders", "api/orders.md#L1", "orders"), ("Setup", "guide/setup.md#L1", "setup")],
        &["guide/intro.md"],
    );
    let answer = answer();

    let model = DOCUMENTATION
        .run(&project, ScriptedModel::answering([&strayed, &corrected, &answer, &answer]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "two survey rounds, one seam, one for the inline value");
    for request in &seen[..2] {
        system(request, prompt::survey(emery_documentation::PROSE));
    }
    system(&seen[2], prompt::extract(emery_documentation::PROSE));
    let exchanges = model.exchanges();
    let finding = exchanges[0].outcome.as_ref().expect_err("the strayed answer is refused");
    for named in [
        "- subjects `Orders` and `Placing` both anchor at `api/orders.md#L1`; a subject anchors at \
         the heading, or the first line, that introduces it, one subject to a line",
        "- `guide/setup.md` is neither a subject's entry nor listed under `unreached`; name the \
         subject it introduces, anchored at its heading or first line, or list it",
    ] {
        assert!(finding.contains(named), "the finding names it: {finding}");
    }
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the corrected inventory is accepted");
    let turn = &seen[2].messages[0];
    assert!(
        turn.contains("- `Setup` — `guide/setup.md#L1-L3` — stem `setup` — ids lead with `setup`"),
        "the corrected subject reaches the seam: {turn}"
    );
}

// A survey that names no subject falls to the directory cut, every seam told
// so. The cut is the first path segment: `guide/advanced/` has two documents
// of its own but is no seam, and the root's own document folds in with a
// directory of one; a dot entry is no document.
#[tokio::test]
async fn docs_dir_cut() {
    let project = scratch();
    let docs = [
        "README.md",
        "api/orders.md",
        "api/users.md",
        "guide/advanced/setup.md",
        "guide/advanced/topics.md",
        "guide/intro.md",
        "notes/todo.md",
    ];
    tree(&project, &docs);
    tree(&project, &[".github/workflows/ci.yml", "guide/.draft.md"]);

    let model = DOCUMENTATION.mined(&project, &unplaced(&docs), 3).await;

    let turns = DOCUMENTATION.surveyed(&model, 3);
    unsurveyed(&turns);
    partitioned(
        &turns,
        &[
            &["README.md", "notes/todo.md"],
            &["api/orders.md", "api/users.md"],
            &["guide/advanced/setup.md", "guide/advanced/topics.md", "guide/intro.md"],
        ],
    );
    for turn in &turns {
        assert!(
            !turn.contains(".github") && !turn.contains(".draft.md"),
            "a dot entry is in no seam: {turn}"
        );
    }
    let facts = &model.seen()[0].messages[0];
    assert!(!facts.contains(".draft.md"), "a dot entry is no document: {facts}");
}

// Under the directory cut, a directory of more than sixteen documents is cut
// once more by its subdirectories, one level only and only where it can.
#[tokio::test]
async fn docs_subdir_cut() {
    let v1: Vec<String> = (0..10).map(|i| format!("api/v1/endpoint-{i:02}.md")).collect();
    let v2: Vec<String> = (0..8).map(|i| format!("api/v2/endpoint-{i:02}.md")).collect();
    let v1: Vec<&str> = v1.iter().map(String::as_str).collect();
    let v2: Vec<&str> = v2.iter().map(String::as_str).collect();
    let guide = ["guide/intro.md", "guide/setup.md"];

    // nested: the directory's own documents and the folded subdirectory of one are a seam
    let project = scratch();
    let own = ["api/README.md", "api/CHANGELOG.md", "api/misc/glossary.md"];
    tree(&project, &own);
    tree(&project, &v1);
    tree(&project, &v2);
    tree(&project, &guide);
    let docs: Vec<&str> = own.iter().chain(&v1).chain(&v2).chain(&guide).copied().collect();

    let model = DOCUMENTATION.mined(&project, &unplaced(&docs), 4).await;

    let turns = DOCUMENTATION.surveyed(&model, 4);
    unsurveyed(&turns);
    partitioned(&turns, &[&own, &v1, &v2, &guide]);

    // flat: nothing cuts, so the directory stays one seam whatever its size
    let flat: Vec<String> = (0..20).map(|i| format!("api/endpoint-{i:02}.md")).collect();
    let flat: Vec<&str> = flat.iter().map(String::as_str).collect();
    let project = scratch();
    tree(&project, &flat);
    tree(&project, &guide);
    let docs: Vec<&str> = flat.iter().chain(&guide).copied().collect();

    let model = DOCUMENTATION.mined(&project, &unplaced(&docs), 2).await;

    let turns = DOCUMENTATION.surveyed(&model, 2);
    unsurveyed(&turns);
    partitioned(&turns, &[&flat, &guide]);

    // a remainder of one joins the first subdirectory's seam
    let project = scratch();
    tree(&project, &["api/misc/glossary.md"]);
    tree(&project, &v1);
    tree(&project, &v2);
    tree(&project, &guide);
    let docs: Vec<&str> = std::iter::once("api/misc/glossary.md")
        .chain(v1.iter().copied())
        .chain(v2.iter().copied())
        .chain(guide)
        .collect();

    let model = DOCUMENTATION.mined(&project, &unplaced(&docs), 3).await;

    let turns = DOCUMENTATION.surveyed(&model, 3);
    unsurveyed(&turns);
    let joined: Vec<&str> = v1.iter().copied().chain(["api/misc/glossary.md"]).collect();
    partitioned(&turns, &[&joined, &v2, &guide]);
}

// A tree holding no document that reads as text puts no survey turn: it is
// cut by directory, and a tree of one file is one seam over the whole.
#[tokio::test]
async fn docs_no_text() {
    let project = scratch();
    project.write("logo.png", [0x89, b'P', b'N', b'G', 0xFF, 0xFE]);

    let model = DOCUMENTATION.extract(&project, 1).await;

    DOCUMENTATION.prompted(&model, 1);
}

// Every module is inlined into the turn, and nothing else is.
#[expect(dead_code, reason = "ts and py scenarios port in B4–B7")]
fn inlined(turn: &str, modules: &[&str], refused: &[&str]) {
    for module in modules {
        assert!(turn.contains(&format!("### `{module}` (")), "`{module}` is inlined: {turn}");
    }
    for file in refused {
        assert!(!turn.contains(file), "`{file}` is not a module: {turn}");
    }
}

// The engine's own output and the dot entries an editor or `git` leaves
// beside the brief are not files of the tree, so the tree is still one file.
#[tokio::test]
async fn intent() {
    let project = scratch();
    project.write("brief/intent.md", BRIEF);
    project.write("brief/.gitkeep", "");
    project.write(".DS_Store", "");
    project.write("spec.md", "# Spec");
    project.write("design.md", "# Design");
    project.write(".emery/store.json", "{}");

    let model = INTENT.extract(&project, 1).await;

    let turns = INTENT.prompted(&model, 1);
    assert!(turns[0].contains(BRIEF), "the brief read through the mount is the seam: {}", turns[0]);
    assert!(!turns[0].contains("# Spec"), "the projection is not the brief: {}", turns[0]);
}

#[tokio::test]
async fn intent_not_one_file() {
    let empty = scratch();
    let model = INTENT.refused(&empty, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on an empty tree");

    let several = scratch();
    several.write("one.md", "first");
    several.write("two.md", "second");
    let model = INTENT.refused(&several, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a tree of several files");
}

// A brief that prescribes a technology: the requirement that names it is
// refused, and the answer that states the behaviour by role and carries the
// prescription as a `decision` is accepted, the decision reaching the
// evidence unanchored and without an id, over the tree and the value alike.
#[tokio::test]
async fn intent_decision() {
    const DIRECTIVE: &str = "Publish each order event to Kafka.";
    let project = scratch();
    project.write("intent.md", DIRECTIVE);
    let named = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": DIRECTIVE },
            {
                "kind": "requirement",
                "id": "orders.publish-events",
                "statement": "Each order event is published to Kafka.",
            },
        ]
    })
    .to_string();
    let decided = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": DIRECTIVE },
            {
                "kind": "requirement",
                "id": "orders.publish-events",
                "statement": "Each order event is published to the outbound stream.",
            },
            { "kind": "decision", "decision": DIRECTIVE },
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&named, &decided, &decided]);

    let evidence = INTENT.accepted(&workspace(&project), &model).await;
    check_evidence(&evidence);
    let inline = INTENT.accepted(&value(DIRECTIVE), &model).await;
    check_evidence(&inline);
    model.assert_exhausted();

    INTENT.prompted(&model, 2);
    let exchanges = model.exchanges();
    let finding = exchanges[0].outcome.as_ref().expect_err("the statement naming it is refused");
    assert!(
        finding.contains("- claim 1: `statement` names the technology `kafka`;"),
        "the finding names the claim and the technology: {finding}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the decided answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "and over the value");
    for evidence in [&evidence, &inline] {
        let kinds: Vec<ClaimKind> = evidence.claims.iter().map(|claim| claim.kind).collect();
        assert_eq!(kinds, [ClaimKind::Intent, ClaimKind::Requirement, ClaimKind::Decision]);
        let decision = &evidence.claims[2];
        assert_eq!(
            decision.decision(),
            Some(DIRECTIVE),
            "the decision carries the directive verbatim"
        );
        assert_eq!(decision.id, None, "a decision carries no id");
        assert_eq!(decision.path, None, "an intent claim has no file");
    }
}

// A brief that withdraws a behaviour: the `retire` whose statement names
// the technology is refused, since the technology gate reaches the kind, and
// the answer that states the withdrawal by role beside a `decision` carrying
// the directive is accepted, the withdrawal reaching the evidence under the
// id of the behaviour withdrawn, with no requirement stating the negative,
// over the tree and the value alike.
#[tokio::test]
async fn intent_retire() {
    const DIRECTIVE: &str = "Stop publishing order events to Kafka.";
    const WITHDRAWAL: &str = "Order events are no longer published to the outbound stream.";
    let project = scratch();
    project.write("intent.md", DIRECTIVE);
    let named = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": DIRECTIVE },
            {
                "kind": "retire",
                "id": "orders.publish-events",
                "statement": "Order events are no longer published to Kafka.",
            },
        ]
    })
    .to_string();
    let retired = serde_json::json!({
        "claims": [
            { "kind": "intent", "id": KEY, "statement": DIRECTIVE },
            {
                "kind": "retire",
                "id": "orders.publish-events",
                "statement": WITHDRAWAL,
            },
            { "kind": "decision", "decision": DIRECTIVE },
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&named, &retired, &retired]);

    let evidence = INTENT.accepted(&workspace(&project), &model).await;
    check_evidence(&evidence);
    let inline = INTENT.accepted(&value(DIRECTIVE), &model).await;
    check_evidence(&inline);
    model.assert_exhausted();

    INTENT.prompted(&model, 2);
    let exchanges = model.exchanges();
    let finding = exchanges[0].outcome.as_ref().expect_err("the statement naming it is refused");
    assert!(
        finding.contains("- claim 1: `statement` names the technology `kafka`;"),
        "the finding names the claim and the technology: {finding}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the retired answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "and over the value");
    for evidence in [&evidence, &inline] {
        let kinds: Vec<ClaimKind> = evidence.claims.iter().map(|claim| claim.kind).collect();
        assert_eq!(kinds, [ClaimKind::Intent, ClaimKind::Retire, ClaimKind::Decision]);
        let retire = &evidence.claims[1];
        assert_eq!(
            retire.id.as_deref(),
            Some("orders.publish-events"),
            "the id names the behaviour withdrawn"
        );
        assert_eq!(retire.statement(), WITHDRAWAL, "the statement carries the withdrawal by role");
        assert_eq!(retire.path, None, "an intent claim has no file");
    }
}

// An intent source is never legitimately empty.
#[tokio::test]
async fn intent_empty_brief() {
    let project = scratch();
    project.write("intent.md", "\n\t \n");
    let model = INTENT.refused(&project, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a blank file");

    let none = scratch();
    let model = INTENT.refused(&none, Some("  \n"), ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a blank value");
}
