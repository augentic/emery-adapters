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
fn fixture(project: &Scratch, name: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("evals/cases").join(name).join("fixture");
    copy_tree(&root, project, "");
}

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

// An Express service the way one is written: the entry mounts a router,
// the router registers two routes — one handled in place, one by a function
// passed by name — and the routes reach a service and its store.
const APP: [(&str, &str); 4] = [
    (
        "src/index.ts",
        "import express from \"express\";\nimport { ordersRouter } from \"./routes\";\n\nconst app = \
         express();\napp.use(\"/api\", ordersRouter());\napp.listen(3000);\n",
    ),
    (
        "src/routes.ts",
        "import { Router } from \"express\";\nimport { createOrder, findOrder } from \
         \"./orders\";\n\nexport function ordersRouter() {\n  const router = Router();\n  \
         router.post(\"/orders\", async (req, res) => {\n    res.json(await \
         createOrder(req.body));\n  });\n  router.get(\"/orders/:id\", findOrder);\n  return \
         router;\n}\n",
    ),
    (
        "src/orders.ts",
        "import { pool } from \"./db\";\n\nexport async function createOrder(input: unknown) {\n  \
         return { id: pool, input };\n}\n\nexport function findOrder(req: { params: { id: string } \
         }, res: { json(body: unknown): void }) {\n  res.json({ id: req.params.id, pool });\n}\n",
    ),
    ("src/db.ts", "export const pool = \"o-1\";\n"),
];

// The survey answer over `APP`: the two routes, each at its registration.
fn app_inventory() -> String {
    inventory(
        &[
            ("POST /api/orders", "src/routes.ts#L6-L8", "orders"),
            ("GET /api/orders/:id", "src/routes.ts#L9", "orders"),
        ],
        &[],
    )
}

// A workspace opens one survey turn before it is mined, and the inline value
// none. A tree whose modules fit within the SDK's inline budget is one extract
// over every module, inlined into the turn, told every surface the survey named
// and held to every stem; the conventional entry is the bootstrap when no
// manifest names one, and the caller's `start` leads the surfaces. Each
// surface line carries what the code read at its anchor — the registration,
// its handler, the package — the id its requirements lead with (the stem
// alone for a stem's one surface; under a shared stem, the handler's name
// when one is passed, else the verb and the path past the resource) and the
// modules it reaches beyond its entry. The inline value spends one turn more.
#[tokio::test]
async fn typescript() {
    let project = scratch();
    modules(&project, &APP);

    let model = TYPESCRIPT.mined(&project, &app_inventory(), 1).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [
            ("start", "src/index.ts", "start"),
            ("POST /api/orders", "src/routes.ts", "orders"),
            ("GET /api/orders/:id", "src/routes.ts", "orders"),
        ]
    );
    for note in [
        "- Surface `start` — entry `src/index.ts` — stem `start`: the process bootstrap, run at \
         load: claimed for what those the program serves observe of it as a whole — a rule \
         applied to every request, a health or status answer, a setting it refuses to run \
         without; how it readies itself, reaches other systems, and shuts down is the design's, \
         in `excerpt` and `call` claims; id `start`; reaches `src/routes.ts`.",
        ": registered L6–L8 in `ordersRouter`; handler L6–L8; through `express`; id `orders.post`; \
         reaches `src/orders.ts`, `src/db.ts`.",
        ": registered L9 in `ordersRouter`; through `express`; id `orders.find-order`; reaches \
         `src/orders.ts`, `src/db.ts`.",
    ] {
        assert!(turns[0].contains(note), "{note} is in the brief: {}", turns[0]);
    }
    inlined(&turns[0], &["src/index.ts", "src/routes.ts", "src/orders.ts", "src/db.ts"], &[]);
    assert!(turns[0].contains("1|import express from \"express\";"), "numbered: {}", turns[0]);
}

// The seam's stems hold the call's ids: an id under another stem is the SDK's
// finding, naming the stems the adapter chose, and the corrected answer is the
// seam's; the inline value is held to none.
#[tokio::test]
async fn ts_stem() {
    let project = scratch();
    modules(&project, &APP);
    let survey = app_inventory();
    let strayed = claim("reconciliation.nightly");
    let corrected = claim("orders.create");

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &strayed, &corrected, &strayed]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "the survey, two rounds for the one seam, one for the inline value");
    let exchanges = checked(&model);
    let correction = exchanges[0].outcome.as_ref().expect_err("the stray stem is refused");
    assert!(
        correction.contains("`reconciliation.nightly`")
            && correction.contains("`orders`")
            && correction.contains("`start`"),
        "the finding names the id and the seam's stems: {correction}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the corrected answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "the inline value is held to no stem");
}

// A tree past the budget is one extract per stem over the modules its
// surfaces reach: the routes' seam reaches the service and the store from the
// router, never the entry; the bootstrap's reaches the router it mounts and
// stops there — and each surface line says so. A module past the budget is
// listed, the rest inlined.
#[tokio::test]
async fn ts_closure() {
    let project = scratch();
    modules(&project, &APP);
    bulk(&project, "src/db.ts", "export const pool = \"o-1\";\n");
    let survey = app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &answer]))
        .await;

    let turns = TYPESCRIPT.surveyed(&model, 2);
    let start = turn_for(&turns, "start");
    assert_eq!(surfaces(start), [("start", "src/index.ts", "start")]);
    assert!(start.contains("; id `start`; reaches `src/routes.ts`."), "{start}");
    inlined(start, &["src/index.ts", "src/routes.ts"], &["src/orders.ts", "src/db.ts"]);
    let orders = turn_for(&turns, "POST /api/orders");
    assert_eq!(
        surfaces(orders),
        [
            ("POST /api/orders", "src/routes.ts", "orders"),
            ("GET /api/orders/:id", "src/routes.ts", "orders"),
        ]
    );
    assert!(
        orders.contains("; id `orders.post`; reaches `src/orders.ts`, `src/db.ts`."),
        "{orders}"
    );
    inlined(orders, &["src/routes.ts", "src/orders.ts"], &["src/index.ts"]);
    assert!(orders.contains("- `src/db.ts`"), "the store past the budget is listed: {orders}");
}

// The bootstrap constructs a class whose constructor builds a service and
// whose method registers the handler the survey anchors: the entry is
// reached and not followed, but what loading it constructs runs before any
// handler, so the service reaches the `start` turn — and the handler's,
// which the code reads through the class the registration sits in.
#[tokio::test]
async fn ts_constructed() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"feed\",\"main\":\"src/start.ts\"}\n"),
            (
                "src/start.ts",
                "import { Main } from \"./main\";\n\nconst main = new Main();\nmain.start();\n",
            ),
            (
                "src/main.ts",
                "import { Consumer } from \"kafkajs\";\nimport { Stops } from \"./stops\";\n\nexport \
                 class Main {\n  private stops: Stops;\n\n  constructor() {\n    this.stops = new \
                 Stops();\n  }\n\n  start() {\n    const consumer = new Consumer();\n    \
                 consumer.on(\"message\", (raw: string) => this.stops.lookup(raw));\n  }\n}\n",
            ),
        ],
    );
    bulk(
        &project,
        "src/stops.ts",
        "export class Stops {\n  constructor() {\n    setTimeout(() => this.fetch(), 1000);\n  }\n\n  \
         fetch() {}\n\n  lookup(code: string) {\n    return code;\n  }\n}\n",
    );
    let survey = inventory(&[("message consumer", "src/main.ts#L13", "message")], &[]);
    let neutral = decision();
    let answer = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &answer]))
        .await;

    let turns = TYPESCRIPT.surveyed(&model, 2);
    let start = turn_for(&turns, "start");
    assert_eq!(surfaces(start), [("start", "src/start.ts", "start")]);
    inlined(start, &["src/start.ts", "src/main.ts"], &[]);
    assert!(
        start.contains("- `src/stops.ts`"),
        "the service the entry constructs is the bootstrap's to reach: {start}"
    );
    let message = turn_for(&turns, "message consumer");
    assert_eq!(surfaces(message), [("message consumer", "src/main.ts", "message")]);
    let note = ": registered L13 in `Main.start`; handler L13; through `kafkajs`; id `message`;";
    assert!(message.contains(note), "the registration is read in its class: {message}");
    inlined(message, &["src/main.ts"], &["src/start.ts"]);
    assert!(message.contains("- `src/stops.ts`"), "the handler reaches the service too: {message}");
}

// The manifest's `start` script names the bootstrap over the conventional
// entry, which here only re-exports; a router mounted with no prefix keeps
// its own path. When `main` names that barrel too — the CommonJS shape, the
// package's exports beside the server its `start` runs — the bootstrap is
// the first entry named that runs, not the first that resolves, and the
// barrel is a module the survey lists as reached by no surface.
#[tokio::test]
async fn ts_bootstrap() {
    const SOURCES: [(&str, &str); 3] = [
        ("src/index.ts", "export { ordersRouter } from \"./routes\";\n"),
        (
            "src/server.ts",
            "import express from \"express\";\nimport { ordersRouter } from \"./routes\";\n\n\
             const app = express();\napp.use(ordersRouter());\napp.listen(3000);\n",
        ),
        (
            "src/routes.ts",
            "import { Router } from \"express\";\n\nexport function ordersRouter() {\n  const \
             router = Router();\n  router.get(\"/orders/:id\", (req, res) => {\n    res.json({ \
             id: req.params.id });\n  });\n  return router;\n}\n",
        ),
    ];
    for manifest in [
        "{\"name\":\"shop\",\"scripts\":{\"start\":\"ts-node src/server.ts\"}}\n",
        "{\"name\":\"shop\",\"main\":\"src/index.ts\",\"scripts\":{\"start\":\"ts-node \
         src/server.ts\"}}\n",
    ] {
        let project = scratch();
        modules(&project, &SOURCES);
        project.write("package.json", manifest);
        let survey =
            inventory(&[("GET /orders/:id", "src/routes.ts#L5-L7", "orders")], &["src/index.ts"]);

        let model = TYPESCRIPT.mined(&project, &survey, 1).await;

        let turns = TYPESCRIPT.surveyed(&model, 1);
        assert_eq!(
            surfaces(&turns[0]),
            [("start", "src/server.ts", "start"), ("GET /orders/:id", "src/routes.ts", "orders")],
            "under {manifest}"
        );
    }
}

// The survey over the committed `cli-jobs` fixture, the tree the eval case of
// that name runs over, answered as the eval expects it: within the budget, so
// one seam inlines every module; the bootstrap the manifest's `main` names, four
// commands registered at module level, a schedule registered inside a
// function, and a worker. The code reads each anchor for what registers
// there — the chain's `command` literal, the schedule's constant, the
// worker's queue — and under the `nightly` stem the command and the schedule
// are told apart by the registering method.
#[tokio::test]
async fn ts_cli_jobs() {
    let project = scratch();
    fixture(&project, "cli-jobs");
    let survey = inventory(
        &[
            ("import command", "src/cli.ts#L14-L24", "import"),
            ("reconcile command", "src/cli.ts#L26-L38", "reconcile"),
            ("nightly command", "src/cli.ts#L40-L45", "nightly"),
            ("serve command", "src/cli.ts#L47-L64", "serve"),
            ("nightly schedule", "src/jobs/nightly.ts#L34-L47", "nightly"),
            ("invoices worker", "src/workers/invoices.ts#L32-L57", "invoices"),
        ],
        &[],
    );
    let neutral = decision();
    let answer = answer();

    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &neutral, &answer])).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [
            ("start", "src/cli.ts", "start"),
            ("import command", "src/cli.ts", "import"),
            ("reconcile command", "src/cli.ts", "reconcile"),
            ("nightly command", "src/cli.ts", "nightly"),
            ("serve command", "src/cli.ts", "serve"),
            ("nightly schedule", "src/jobs/nightly.ts", "nightly"),
            ("invoices worker", "src/workers/invoices.ts", "invoices"),
        ]
    );
    for note in [
        "; id `start`; reaches `src/lib/db.ts`, `src/queues.ts`, `src/config.ts`, \
         `src/jobs/nightly.ts`, `src/services/importer.ts`, `src/services/reconcile.ts`, \
         `src/workers/invoices.ts`, `src/lib/csv.ts`.",
        "registered L47–L64 at module level; handler L50–L64; through `commander`; id `serve`;",
        "registered L35–L45 in `scheduleNightly`; handler L37–L43; through `node-cron`; id \
         `nightly.schedule`; reaches `src/config.ts`, `src/lib/db.ts`, `src/queues.ts`, \
         `src/services/reconcile.ts`.",
        "through `commander`; id `nightly.command`;",
        "registered L33–L48 in `startInvoiceWorker`; handler L35–L46; through `bullmq`; id \
         `invoices`; reaches `src/queues.ts`, `src/lib/db.ts`, `src/config.ts`.",
    ] {
        assert!(turns[0].contains(note), "{note} is in the brief: {}", turns[0]);
    }
    inlined(
        &turns[0],
        &[
            "src/cli.ts",
            "src/lib/db.ts",
            "src/queues.ts",
            "src/config.ts",
            "src/jobs/nightly.ts",
            "src/services/importer.ts",
            "src/services/reconcile.ts",
            "src/workers/invoices.ts",
            "src/lib/csv.ts",
        ],
        &["package.json", "tsconfig.json"],
    );
}

// The `express-orders` bootstrap's closure in the order the survey inlines it:
// the entry, then every module it imports breadth-first — the three routers
// it mounts reached and stopped at, the services and stores it constructs
// followed. The postcode table is where the SDK's budget runs out, so the
// two modules after it are listed rather than inlined.
const EXPRESS_START: [&str; 20] = [
    "src/server.ts",
    "src/config.ts",
    "src/lib/cache.ts",
    "src/lib/shipping.ts",
    "src/services/customers.ts",
    "src/repositories/customers.ts",
    "src/services/orders.ts",
    "src/repositories/orders.ts",
    "src/middleware/request-log.ts",
    "src/routes/health.ts",
    "src/middleware/auth.ts",
    "src/routes/customers.ts",
    "src/routes/orders.ts",
    "src/middleware/errors.ts",
    "src/lib/errors.ts",
    "src/data/postcodes.ts",
    "src/domain/order.ts",
    "src/schemas/customers.ts",
    "src/schemas/orders.ts",
    "src/services/pricing.ts",
];
const EXPRESS_INLINED: usize = 18;

// The `orders` router's closure, from its entry.
const EXPRESS_ORDERS: [&str; 14] = [
    "src/routes/orders.ts",
    "src/schemas/orders.ts",
    "src/services/orders.ts",
    "src/config.ts",
    "src/domain/order.ts",
    "src/lib/cache.ts",
    "src/lib/errors.ts",
    "src/lib/shipping.ts",
    "src/repositories/orders.ts",
    "src/services/customers.ts",
    "src/services/pricing.ts",
    "src/data/postcodes.ts",
    "src/repositories/customers.ts",
    "src/schemas/customers.ts",
];

// The `customers` router's closure, from its entry.
const EXPRESS_CUSTOMERS: [&str; 6] = [
    "src/routes/customers.ts",
    "src/services/customers.ts",
    "src/schemas/customers.ts",
    "src/domain/order.ts",
    "src/lib/errors.ts",
    "src/repositories/customers.ts",
];

// The survey over the committed `express-orders` fixture, answered as the
// eval expects it: past the budget, so one seam per stem. The bootstrap's
// seam inlines its closure in import order up to where the budget runs out
// and lists the rest; each router's seam inlines its own closure and nothing
// of the entry's. Every route's stem is the code's, read from its path under
// the router's mount, and each is told apart by its verb and the path past
// the resource.
#[tokio::test]
async fn ts_express_orders() {
    let project = scratch();
    fixture(&project, "express-orders");
    let survey = inventory(
        &[
            ("GET /api/orders", "src/routes/orders.ts#L17-L25", "orders"),
            ("GET /api/orders/:id", "src/routes/orders.ts#L27-L33", "orders"),
            ("POST /api/orders", "src/routes/orders.ts#L35-L42", "orders"),
            ("PUT /api/orders/:id/lines", "src/routes/orders.ts#L44-L51", "orders"),
            ("POST /api/orders/:id/pay", "src/routes/orders.ts#L53-L59", "orders"),
            ("POST /api/orders/:id/ship", "src/routes/orders.ts#L61-L67", "orders"),
            ("POST /api/orders/:id/cancel", "src/routes/orders.ts#L69-L76", "orders"),
            ("GET /api/customers/:id", "src/routes/customers.ts#L17-L22", "customers"),
            ("POST /api/customers", "src/routes/customers.ts#L24-L31", "customers"),
            ("PUT /api/customers/:id/tier", "src/routes/customers.ts#L33-L39", "customers"),
            ("GET /health/live", "src/routes/health.ts#L22-L24", "health"),
            ("GET /health/ready", "src/routes/health.ts#L26-L38", "health"),
        ],
        &[],
    );
    let neutral = decision();
    let answer = answer();

    let model = TYPESCRIPT
        .run(
            &project,
            ScriptedModel::answering([&survey, &neutral, &neutral, &neutral, &neutral, &answer]),
        )
        .await;

    let turns = TYPESCRIPT.surveyed(&model, 4);
    let start = turn_for(&turns, "start");
    assert_eq!(surfaces(start), [("start", "src/server.ts", "start")]);
    let reached: Vec<String> = EXPRESS_START[1..].iter().map(|path| format!("`{path}`")).collect();
    assert!(
        start.contains(&format!("; id `start`; reaches {}.", reached.join(", "))),
        "the bootstrap reaches the tree in import order: {start}"
    );
    inlined(start, &EXPRESS_START[..EXPRESS_INLINED], &[]);
    for listed in &EXPRESS_START[EXPRESS_INLINED..] {
        assert!(start.contains(&format!("- `{listed}`\n")), "`{listed}` is listed: {start}");
        assert!(!start.contains(&format!("### `{listed}`")), "`{listed}` is not inlined: {start}");
    }

    let orders = turn_for(&turns, "GET /api/orders");
    assert_eq!(
        surfaces(orders),
        [
            ("GET /api/orders", "src/routes/orders.ts", "orders"),
            ("GET /api/orders/:id", "src/routes/orders.ts", "orders"),
            ("POST /api/orders", "src/routes/orders.ts", "orders"),
            ("PUT /api/orders/:id/lines", "src/routes/orders.ts", "orders"),
            ("POST /api/orders/:id/pay", "src/routes/orders.ts", "orders"),
            ("POST /api/orders/:id/ship", "src/routes/orders.ts", "orders"),
            ("POST /api/orders/:id/cancel", "src/routes/orders.ts", "orders"),
        ]
    );
    for note in [
        "registered L17–L25 in `ordersRouter`; handler L19–L24; through `express`; id `orders.get`;",
        "id `orders.get-id`;",
        "id `orders.put-id-lines`;",
        "id `orders.post-id-cancel`;",
    ] {
        assert!(orders.contains(note), "{note} is in the brief: {orders}");
    }
    inlined(
        orders,
        &EXPRESS_ORDERS,
        &["src/server.ts", "src/routes/health.ts", "src/routes/customers.ts", "src/middleware/"],
    );

    let customers = turn_for(&turns, "GET /api/customers/:id");
    assert_eq!(
        surfaces(customers),
        [
            ("GET /api/customers/:id", "src/routes/customers.ts", "customers"),
            ("POST /api/customers", "src/routes/customers.ts", "customers"),
            ("PUT /api/customers/:id/tier", "src/routes/customers.ts", "customers"),
        ]
    );
    inlined(
        customers,
        &EXPRESS_CUSTOMERS,
        &["src/server.ts", "src/services/orders.ts", "src/routes/orders.ts"],
    );

    let health = turn_for(&turns, "GET /health/live");
    assert_eq!(
        surfaces(health),
        [
            ("GET /health/live", "src/routes/health.ts", "health"),
            ("GET /health/ready", "src/routes/health.ts", "health"),
        ]
    );
    assert!(
        health.contains("id `health.get-ready`; reaches nothing beyond its entry."),
        "the probes reach no module: {health}"
    );
    inlined(health, &["src/routes/health.ts"], &["src/server.ts", "src/config.ts"]);
}

// The commands, the worker, and the tree's own bus of a CLI: what the code
// reads at each anchor the survey names.
const JOBS: [(&str, &str); 5] = [
    ("package.json", "{\"name\":\"jobs\",\"main\":\"src/cli.ts\"}\n"),
    (
        "src/cli.ts",
        "import { Command } from \"commander\";\nimport { listInvoices, runImport } from \
         \"./import\";\nimport { startWorker } from \"./worker\";\n\nconst program = new \
         Command();\nprogram.command(\"import <file>\").description(\"Import a \
         CSV\").action(runImport);\nprogram.command(\"invoices\").action(listInvoices);\n\
         program.command(\"serve\").action(async () => {\n  await startWorker();\n});\n\
         program.parse();\n",
    ),
    (
        "src/import.ts",
        "export async function runImport(file: string) {\n  console.log(file);\n}\n\nexport async \
         function listInvoices() {\n  console.log(\"invoices\");\n}\n",
    ),
    (
        "src/worker.ts",
        "import { Worker } from \"bullmq\";\nimport { Bus } from \"./bus\";\n\nexport async \
         function startWorker() {\n  const worker = new Worker(\"invoices\", async (job) => {\n    \
         console.log(job.id);\n  });\n  worker.on(\"failed\", (job, error) => {\n    \
         console.error(job?.id, error);\n  });\n  const bus = new Bus();\n  bus.on(\"paid\", (id: \
         string) => {\n    console.log(id);\n  });\n  return worker;\n}\n",
    ),
    (
        "src/bus.ts",
        "export class Bus {\n  on(event: string, handler: (id: string) => void) {\n    \
         handler(event);\n  }\n}\n",
    ),
];

// A registration the survey anchors is read for what it spells: the chain's
// `command` literal gives the stem, in place of the survey's where the two
// differ; a worker's queue gives its own. Under a stem two surfaces share, a
// handler passed by name tells its surface apart and the registering method
// tells the other. A hook on the worker (`worker.on("failed")`) the survey
// left unnamed is no surface, and neither is the handler handed to the
// tree's own class (`bus.on`).
#[tokio::test]
async fn ts_callbacks() {
    let project = scratch();
    modules(&project, &JOBS);
    let survey = inventory(
        &[
            ("import command", "src/cli.ts#L6", "ledger-import"),
            ("invoices command", "src/cli.ts#L7", "invoices"),
            ("serve command", "src/cli.ts#L8-L10", "serve"),
            ("invoices worker", "src/worker.ts#L5-L7", "invoices"),
        ],
        &[],
    );
    let answer = claim("invoices.worker");

    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &answer, &answer])).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [
            ("start", "src/cli.ts", "start"),
            ("import command", "src/cli.ts", "import"),
            ("invoices command", "src/cli.ts", "invoices"),
            ("serve command", "src/cli.ts", "serve"),
            ("invoices worker", "src/worker.ts", "invoices"),
        ]
    );
    for note in [
        ": registered L6 at module level; through `commander`; id `import`; reaches \
         `src/import.ts`, `src/worker.ts`, `src/bus.ts`.",
        "through `commander`; id `invoices.list-invoices`; reaches",
        ": registered L8–L10 at module level; handler L8–L10; through `commander`; id `serve`; \
         reaches `src/worker.ts`, `src/import.ts`, `src/bus.ts`.",
        ": registered L5–L7 in `startWorker`; handler L5–L7; through `bullmq`; id \
         `invoices.worker`; reaches `src/bus.ts`.",
    ] {
        assert!(turns[0].contains(note), "{note} is in the brief: {}", turns[0]);
    }
}

// The survey turn carries what the parser read of the tree, for the model to
// name its surfaces from: the manifest, the bootstrap, every call outside a
// handler that hands a function to something a package provides — with the
// literal that led it and the package — and the production modules; the
// manifest and the modules that locate a surface are inlined into it whole.
#[tokio::test]
async fn ts_survey_facts() {
    let project = scratch();
    modules(&project, &JOBS);
    let survey = inventory(&[("import command", "src/cli.ts#L6", "import")], &[]);
    let answer = claim("import.run-import");

    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &answer, &answer])).await;

    let seen = model.seen();
    let survey = &seen[0].messages[0];
    for fact in [
        "The manifest names the package `jobs`; `main` is `src/cli.ts`.",
        "The bootstrap — the entry that runs something — is `src/cli.ts`: it runs or constructs \
         the application at load.",
        "- `src/cli.ts#L6` — `program.action` led by `\"import <file>\"` handed a function, through \
         `commander`",
        "- `src/cli.ts#L8-L10` — `program.action` led by `\"serve\"` handed a function, through \
         `commander`",
        "- `src/worker.ts#L5-L7` — `new Worker` led by `\"invoices\"` handed a function, through \
         `bullmq`",
        "- `src/worker.ts#L8-L10` — `worker.on` led by `\"failed\"` handed a function, through \
         `bullmq` as `Worker`",
        "- `src/bus.ts`",
    ] {
        assert!(survey.contains(fact), "{fact} is among the facts: {survey}");
    }
    assert!(!survey.contains("`bus.on`"), "the tree's own receiver is no fact: {survey}");
    assert!(!survey.contains("`program.parse`"), "a call handed no function is none: {survey}");
    let at = |file: &str| {
        survey
            .find(&format!("### `{file}` ("))
            .unwrap_or_else(|| panic!("`{file}` is inlined: {survey}"))
    };
    assert!(
        at("package.json") < at("src/cli.ts") && at("src/cli.ts") < at("src/worker.ts"),
        "the manifest, the bootstrap, then the modules that locate a surface: {survey}"
    );
    assert!(seen[0].workspace.is_some(), "the tree is lent to the survey");
    assert!(seen[2].workspace.is_none(), "the inline value lends nothing and is not surveyed");
}

// An upstream API client and a secret retriever the bootstrap alone
// constructs and hands on are mechanisms, not surfaces: the facts carry no
// section offering them, the survey names the route alone, and both modules
// sit in `start`'s closure under the note that claims the bootstrap for what
// those it serves observe and leaves its readiness to the design.
#[tokio::test]
async fn ts_bootstrap_clients() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"quotes\",\"main\":\"src/index.ts\"}\n"),
            (
                "src/index.ts",
                "import express from \"express\";\nimport { loadConfig } from \"./config\";\n\
                 import { RatesApi } from \"./rates\";\nimport { ratesRouter } from \"./routes\";\n\
                 import { SecretRetriever } from \"./secrets\";\n\nconst config = \
                 loadConfig();\nconst secrets = new SecretRetriever(config.vault);\nconst rates = \
                 new RatesApi(config.ratesUrl, secrets);\nconst app = express();\napp.use(\"/api\", \
                 ratesRouter(rates));\napp.listen(3000);\n",
            ),
            (
                "src/rates.ts",
                "import axios from \"axios\";\nimport type { SecretRetriever } from \
                 \"./secrets\";\n\nexport class RatesApi {\n  constructor(private readonly url: \
                 string, private readonly secrets: SecretRetriever) {}\n\n  async latest(): \
                 Promise<string[]> {\n    const token = await this.secrets.token();\n    const \
                 response = await axios.get(this.url, { headers: { token } });\n    return \
                 response.data;\n  }\n}\n",
            ),
            (
                "src/secrets.ts",
                "import vault from \"node-vault\";\n\nexport class SecretRetriever {\n  private \
                 readonly client: ReturnType<typeof vault>;\n\n  constructor(url: string) {\n    \
                 this.client = vault({ endpoint: url });\n  }\n\n  async token(): \
                 Promise<string> {\n    return (await \
                 this.client.read(\"secret/token\")).data.value ?? \"\";\n  }\n}\n",
            ),
            (
                "src/config.ts",
                "export function loadConfig() {\n  return { vault: process.env.VAULT_URL ?? \
                 \"\", ratesUrl: process.env.RATES_URL ?? \"\" };\n}\n",
            ),
            (
                "src/routes.ts",
                "import { Router } from \"express\";\n\nexport function ratesRouter(rates: { \
                 latest(): Promise<string[]> }) {\n  const router = Router();\n  \
                 router.get(\"/rates\", async (req, res) => {\n    res.json(await \
                 rates.latest());\n  });\n  return router;\n}\n",
            ),
        ],
    );
    let survey = inventory(&[("GET /api/rates", "src/routes.ts#L5-L7", "rates")], &[]);
    let answer = claim("rates.latest");

    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &answer, &answer])).await;

    let seen = model.seen();
    let facts = &seen[0].messages[0];
    assert!(
        facts.contains("The bootstrap — the entry that runs something — is `src/index.ts`"),
        "{facts}"
    );
    for absent in [
        "Modules only the bootstrap reaches",
        "- `src/rates.ts` exports",
        "- `src/secrets.ts` exports",
    ] {
        assert!(!facts.contains(absent), "{absent} is offered by no fact: {facts}");
    }
    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [("start", "src/index.ts", "start"), ("GET /api/rates", "src/routes.ts", "rates")]
    );
    for note in [
        "- Surface `start` — entry `src/index.ts` — stem `start`: the process bootstrap, run at \
         load: claimed for what those the program serves observe of it as a whole — a rule \
         applied to every request, a health or status answer, a setting it refuses to run \
         without; how it readies itself, reaches other systems, and shuts down is the design's, \
         in `excerpt` and `call` claims; id `start`; reaches `src/config.ts`, `src/secrets.ts`, \
         `src/rates.ts`, `src/routes.ts`.",
        ": registered L5–L7 in `ratesRouter`; handler L5–L7; through `express`; id `rates`; \
         reaches nothing beyond its entry.",
    ] {
        assert!(turns[0].contains(note), "{note} is in the brief: {}", turns[0]);
    }
    inlined(
        &turns[0],
        &["src/index.ts", "src/config.ts", "src/secrets.ts", "src/rates.ts", "src/routes.ts"],
        &[],
    );
}

// The survey names a library's exported secret store under the product's
// stem, and the finding sends the answer back to rename it before extraction
// locks the stem; the seam then carries the corrected stem and holds its
// claims to the technology of the packages its modules import, so a
// statement spelling the store's package comes back too, while the inline
// value is held to the fixed names alone.
#[tokio::test]
async fn ts_tech_stem() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"secrets\",\"main\":\"dist/index.js\"}\n"),
            ("src/index.ts", "export { KeyVault } from \"./vault\";\n"),
            (
                "src/vault.ts",
                "import { SecretClient } from \"@azure/keyvault-secrets\";\n\nexport class KeyVault \
                 {\n  private readonly client: SecretClient;\n\n  constructor(url: string) {\n    \
                 this.client = new SecretClient(url);\n  }\n\n  async token(): Promise<string> {\n    \
                 return (await this.client.getSecret(\"token\")).value ?? \"\";\n  }\n}\n",
            ),
        ],
    );
    let strayed = inventory(&[("KeyVault", "src/vault.ts#L3-L13", "key-vault")], &["src/index.ts"]);
    let corrected = inventory(&[("KeyVault", "src/vault.ts#L3-L13", "secrets")], &["src/index.ts"]);
    let named = serde_json::json!({
        "claims": [{
            "kind": "requirement",
            "id": "secrets.token",
            "statement": "The token is read from the Key Vault secrets store.",
        }]
    })
    .to_string();
    let restated = serde_json::json!({
        "claims": [{
            "kind": "requirement",
            "id": "secrets.token",
            "statement": "The token is read from the secret store.",
        }]
    })
    .to_string();
    let answer = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&strayed, &corrected, &named, &restated, &answer]))
        .await;

    let seen = model.seen();
    assert_eq!(
        seen.len(),
        5,
        "two survey rounds, two rounds for the one seam, one for the inline value"
    );
    for request in &seen[..2] {
        system(request, prompt::survey(emery_typescript::PROSE));
    }
    for request in &seen[2..] {
        system(request, prompt::extract(emery_typescript::PROSE));
    }
    let exchanges = model.exchanges();
    let finding = exchanges[0].outcome.as_ref().expect_err("the `key-vault` stem is refused");
    assert!(
        finding.contains(
            "- surface `KeyVault`: stem `key-vault` names the technology `keyvault`; name it for \
             what the surface handles or does, since every id under it leads with it"
        ),
        "the finding names the surface, the stem, and the technology: {finding}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the renamed inventory is accepted");
    let turn = &seen[2].messages[0];
    assert_eq!(surfaces(turn), [("KeyVault", "src/vault.ts", "secrets")]);
    assert!(
        turn.contains("ids `secrets`, `secrets.token`;"),
        "the seam's ids lead with the renamed stem: {turn}"
    );
    assert!(!turn.contains("key-vault"), "the refused stem reaches no seam: {turn}");
    let finding = exchanges[2].outcome.as_ref().expect_err("the statement naming it is refused");
    assert!(
        finding.contains(
            "- claim 0: `statement` names the technology `keyvaultsecrets`; state what the \
             system does by the role the technology plays, and carry the technology in a `call` \
             or `excerpt`"
        ),
        "the finding names the package the seam's module imports: {finding}"
    );
    assert_eq!(exchanges[3].outcome, Ok(String::new()), "the restated answer is accepted");
    assert_eq!(exchanges[4].outcome, Ok(String::new()), "the inline value is held to no package");
}

// The survey's stem stands where the code spells none at the anchor — a
// route on `/`, a schedule led by a pattern — and gives way where it does:
// a route's resource under its mount replaces the survey's reading, so the
// seam's stems are the code's.
#[tokio::test]
async fn ts_derived_stem() {
    let project = scratch();
    modules(&project, &APP[1..]);
    modules(
        &project,
        &[
            (
                "src/index.ts",
                "import express from \"express\";\nimport cron from \"node-cron\";\nimport { \
                 ordersRouter } from \"./routes\";\nimport { sweep } from \"./sweep\";\n\nconst app \
                 = express();\napp.get(\"/\", (req, res) => {\n  res.json({ ok: true \
                 });\n});\napp.use(\"/api\", ordersRouter());\ncron.schedule(\"0 2 * * *\", \
                 sweep);\napp.listen(3000);\n",
            ),
            ("src/sweep.ts", "export function sweep() {\n  console.log(\"swept\");\n}\n"),
        ],
    );
    let survey = inventory(
        &[
            ("GET /", "src/index.ts#L7-L9", "home"),
            ("POST /api/orders", "src/routes.ts#L6-L8", "api-orders"),
            ("GET /api/orders/:id", "src/routes.ts#L9", "api-orders"),
            ("nightly sweep", "src/index.ts#L11", "sweep"),
        ],
        &[],
    );

    let model = TYPESCRIPT.mined(&project, &survey, 1).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [
            ("start", "src/index.ts", "start"),
            ("GET /", "src/index.ts", "home"),
            ("POST /api/orders", "src/routes.ts", "orders"),
            ("GET /api/orders/:id", "src/routes.ts", "orders"),
            ("nightly sweep", "src/index.ts", "sweep"),
        ]
    );
    for id in ["id `home`;", "id `orders.post`;", "id `orders.find-order`;", "id `sweep`;"] {
        assert!(turns[0].contains(id), "{id} is in the brief: {}", turns[0]);
    }
    assert!(!turns[0].contains("api-orders"), "the survey's stem gave way: {}", turns[0]);
}

// A loader registered over a directory of the tree — `register(autoload, {
// dir: join(__dirname, "routes") })` — mounts each module beneath it at the
// path of its directory from there, under the loader's `prefix` option where
// it names one, so a route's resource is read from its directory and the
// survey's stem for the literal alone gives way: `/login` registered in
// `routes/api/auth/index.ts` is `auth`, as `/daily` in `admin/reports/` under
// `/internal` is `reports`, while a route on `/` at the root or under a
// namespace alone keeps the survey's.
const AUTOLOAD: [(&str, &str); 7] = [
    (
        "src/server.ts",
        "import Fastify from \"fastify\";\nimport { app } from \"./app\";\n\nconst server = \
         Fastify();\nserver.register(app);\nserver.listen({ port: 3000 });\n",
    ),
    (
        "src/app.ts",
        "import path from \"node:path\";\nimport autoload from \"@fastify/autoload\";\nimport type \
         { FastifyInstance } from \"fastify\";\n\nexport async function app(fastify: \
         FastifyInstance) {\n  fastify.register(autoload, {\n    dir: \
         path.join(import.meta.dirname, \"routes\"),\n    autoHooks: true\n  });\n  \
         fastify.register(autoload, {\n    dir: __dirname + \"/admin\",\n    options: { prefix: \
         \"/internal\" }\n  });\n}\n",
    ),
    (
        "src/routes/home.ts",
        "import type { FastifyInstance } from \"fastify\";\n\nexport default async function \
         (fastify: FastifyInstance) {\n  fastify.get(\"/\", async () => ({ ok: true }));\n}\n",
    ),
    (
        "src/routes/api/index.ts",
        "import type { FastifyInstance } from \"fastify\";\n\nexport default async function \
         (fastify: FastifyInstance) {\n  fastify.get(\"/\", async () => ({ version: 1 }));\n}\n",
    ),
    (
        "src/routes/api/auth/index.ts",
        "import type { FastifyPluginAsync } from \"fastify\";\n\nconst plugin: FastifyPluginAsync \
         = async (fastify) => {\n  fastify.post(\"/login\", async () => {\n    return { token: \
         \"t\" };\n  });\n};\n\nexport default plugin;\n",
    ),
    (
        "src/routes/api/users/index.ts",
        "import type { FastifyInstance } from \"fastify\";\n\nexport default async function \
         (fastify: FastifyInstance) {\n  fastify.get(\"/:id\", async () => ({ id: 1 }));\n  \
         fastify.put(\"/update-password\", async () => ({ ok: true }));\n}\n",
    ),
    (
        "src/admin/reports/index.ts",
        "import type { FastifyInstance } from \"fastify\";\n\nexport default async function \
         (fastify: FastifyInstance) {\n  fastify.get(\"/daily\", async () => ({ rows: [] \
         }));\n}\n",
    ),
];

#[tokio::test]
async fn ts_autoload() {
    let project = scratch();
    modules(&project, &AUTOLOAD);
    let survey = inventory(
        &[
            ("GET /", "src/routes/home.ts#L4", "home"),
            ("GET /api", "src/routes/api/index.ts#L4", "api"),
            ("POST /api/auth/login", "src/routes/api/auth/index.ts#L4-L6", "login"),
            ("GET /api/users/:id", "src/routes/api/users/index.ts#L4", "users"),
            (
                "PUT /api/users/update-password",
                "src/routes/api/users/index.ts#L5",
                "update-password",
            ),
            ("GET /internal/reports/daily", "src/admin/reports/index.ts#L4", "daily"),
        ],
        &[],
    );
    let login = claim("auth.login");
    let answer = answer();

    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &login, &answer])).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [
            ("start", "src/server.ts", "start"),
            ("GET /", "src/routes/home.ts", "home"),
            ("GET /api", "src/routes/api/index.ts", "api"),
            ("POST /api/auth/login", "src/routes/api/auth/index.ts", "auth"),
            ("GET /api/users/:id", "src/routes/api/users/index.ts", "users"),
            ("PUT /api/users/update-password", "src/routes/api/users/index.ts", "users"),
            ("GET /internal/reports/daily", "src/admin/reports/index.ts", "reports"),
        ]
    );
    for id in [
        "id `home`;",
        "id `api`;",
        "id `auth`;",
        "id `users.get-id`;",
        "id `users.put-update-password`;",
        "id `reports`;",
    ] {
        assert!(turns[0].contains(id), "{id} is in the brief: {}", turns[0]);
    }
    for stem in ["`login`", "`update-password`", "`daily`"] {
        assert!(
            !turns[0].contains(&format!("stem {stem}")),
            "the survey's stem gave way: {}",
            turns[0]
        );
    }
}

// The survey names a surface under `start` — the bootstrap's stem, which
// the caller names itself — and the finding sends the answer back for the
// stem of what a caller does through the surface; the corrected answer is
// accepted, and the run goes on to mine.
#[tokio::test]
async fn ts_start_stem() {
    let project = scratch();
    modules(&project, &APP);
    let strayed = inventory(
        &[
            ("POST /api/orders", "src/routes.ts#L6-L8", "start"),
            ("GET /api/orders/:id", "src/routes.ts#L9", "orders"),
        ],
        &[],
    );
    let corrected = app_inventory();
    let answer = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&strayed, &corrected, &answer, &answer]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "two survey rounds, one seam, one for the inline value");
    for request in &seen[..2] {
        system(request, prompt::survey(emery_typescript::PROSE));
    }
    system(&seen[2], prompt::extract(emery_typescript::PROSE));
    let exchanges = model.exchanges();
    let finding = exchanges[0].outcome.as_ref().expect_err("the `start` stem is refused");
    assert!(
        finding.contains(
            "- surface `POST /api/orders`: `start` is the bootstrap's stem, which the caller names \
             itself; give the surface the stem of what a caller does through it"
        ),
        "the finding names the surface and the stem: {finding}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the corrected inventory is accepted");
    assert_eq!(surfaces(&seen[2].messages[0]).len(), 3, "{}", seen[2].messages[0]);
}

// A module the facts list a registration in — a worker nothing imports — that
// no named surface reaches and the answer does not list under `unreached` is
// a finding, naming the module; the answer that names the worker's surface
// is accepted, and the module is that surface's to reach.
#[tokio::test]
async fn ts_unplaced() {
    let project = scratch();
    modules(&project, &JOBS);
    project.write(
        "src/cli.ts",
        "import { Command } from \"commander\";\nimport { runImport } from \"./import\";\n\nconst \
         program = new Command();\nprogram.command(\"import <file>\").action(runImport);\n\
         program.parse();\n",
    );
    let partial = inventory(&[("import command", "src/cli.ts#L5", "import")], &[]);
    let complete = inventory(
        &[
            ("import command", "src/cli.ts#L5", "import"),
            ("invoices worker", "src/worker.ts#L5-L7", "invoices"),
        ],
        &[],
    );
    let answer = claim("invoices.remind");

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&partial, &complete, &answer, &answer]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "two survey rounds, one seam, one for the inline value");
    let exchanges = model.exchanges();
    let finding = exchanges[0].outcome.as_ref().expect_err("the unplaced worker is refused");
    assert!(
        finding.contains(
            "- one module the facts list a registration or declaration in is reached by no \
             surface you named and not listed under `unreached`: `src/worker.ts`;"
        ),
        "the finding names the module: {finding}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the completed inventory is accepted");
    let turn = &seen[2].messages[0];
    assert_eq!(
        surfaces(turn),
        [
            ("start", "src/cli.ts", "start"),
            ("import command", "src/cli.ts", "import"),
            ("invoices worker", "src/worker.ts", "invoices"),
        ]
    );
    assert!(turn.contains("id `invoices`; reaches `src/bus.ts`."), "{turn}");
}

// A method under a package's decorator is a surface at the lines the survey
// names: a verb decorator maps a route under the class decorator's prefix,
// which gives the stem; a shaping decorator (`@HttpCode`) marks none, so the
// method under two is one surface; the method's name tells it apart, and its
// modules are read through the class it sits in.
#[tokio::test]
async fn ts_decorated() {
    let project = scratch();
    modules(&project, &NEST);
    let survey = inventory(
        &[
            ("GET /orders/:id", "src/orders.controller.ts#L8-L12", "orders"),
            ("POST /orders", "src/orders.controller.ts#L14-L17", "orders"),
        ],
        &[],
    );

    let model = TYPESCRIPT.mined(&project, &survey, 1).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [
            ("start", "src/main.ts", "start"),
            ("GET /orders/:id", "src/orders.controller.ts", "orders"),
            ("POST /orders", "src/orders.controller.ts", "orders"),
        ]
    );
    assert!(
        turns[0].contains("method `OrdersController.find` L8–L12"),
        "the method under two decorators is one surface: {}",
        turns[0]
    );
    for note in [
        "through `@nestjs/common`; id `orders.find`; reaches `src/orders.service.ts`.",
        "through `@nestjs/common`; id `orders.create`; reaches `src/orders.service.ts`.",
    ] {
        assert!(turns[0].contains(note), "the method tells the surface: {note}: {}", turns[0]);
    }
}

// The survey anchors a whole controller as one surface: the class decorator's
// prefix gives the stem, the class's decorated methods each give an id
// beside the surface's own, and the decorators section of the survey turn
// is where the model read them.
#[tokio::test]
async fn ts_controller_class() {
    let project = scratch();
    modules(&project, &NEST);
    let survey =
        inventory(&[("orders controller", "src/orders.controller.ts#L4-L18", "orders")], &[]);

    let model = TYPESCRIPT.mined(&project, &survey, 1).await;

    let seen = model.seen();
    let facts = &seen[0].messages[0];
    for fact in [
        "- `src/orders.controller.ts#L5-L18` — `@Controller(\"orders\")` on class \
         `OrdersController`, through `@nestjs/common`",
        "- `src/orders.controller.ts#L8-L12` — `@Get(\":id\")` on `OrdersController.find`, through \
         `@nestjs/common`",
        "- `src/orders.controller.ts#L14-L17` — `@Post` on `OrdersController.create`, through \
         `@nestjs/common`",
    ] {
        assert!(facts.contains(fact), "{fact} is among the facts: {facts}");
    }
    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [
            ("start", "src/main.ts", "start"),
            ("orders controller", "src/orders.controller.ts", "orders")
        ]
    );
    assert!(
        turns[0].contains(
            "under `@Controller(\"orders\")`; through `@nestjs/common`; methods `find` L8–L12, \
             `create` L14–L17; ids `orders`, `orders.find`, `orders.create`; reaches \
             `src/orders.service.ts`."
        ),
        "the class carries its decorated methods as ids: {}",
        turns[0]
    );
}

// Two surfaces the code tells apart by nothing at their anchors — one
// `@Post("upload")` method `upload` under `@Controller("files")` in each of
// two drivers' modules — are told apart by the nearest segment of their
// entries' paths that spells neither the stem nor the id's own tail.
#[tokio::test]
async fn ts_alike_surfaces() {
    const CONTROLLER: &str = "import { Controller, Post } from \"@nestjs/common\";\n\n\
                              @Controller(\"files\")\nexport class FilesController {\n  \
                              @Post(\"upload\")\n  upload() {\n    return { stored: true };\n  \
                              }\n}\n";
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"nest\",\"main\":\"src/main.ts\"}\n"),
            (
                "src/main.ts",
                "import { NestFactory } from \"@nestjs/core\";\nimport { FilesController as Local } \
                 from \"./local/files.controller\";\nimport { FilesController as Remote } from \
                 \"./remote/files.controller\";\n\nasync function bootstrap() {\n  const app = \
                 await NestFactory.create([Local, Remote]);\n  await app.listen(3000);\n}\n\
                 bootstrap();\n",
            ),
            ("src/local/files.controller.ts", CONTROLLER),
            ("src/remote/files.controller.ts", CONTROLLER),
        ],
    );
    let survey = inventory(
        &[
            ("POST /files/upload (local)", "src/local/files.controller.ts#L5-L8", "files"),
            ("POST /files/upload (remote)", "src/remote/files.controller.ts#L5-L8", "files"),
        ],
        &[],
    );
    let answer = claim("files.upload.remote");

    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &answer, &answer])).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    for id in ["id `files.upload.local`;", "id `files.upload.remote`;"] {
        assert!(turns[0].contains(id), "{id} is in the brief: {}", turns[0]);
    }
}

// The Nest service `ts_decorated` and `ts_controller_class`
// read: a controller under a package's decorators, and the service it
// constructs.
const NEST: [(&str, &str); 4] = [
    ("package.json", "{\"name\":\"nest\",\"main\":\"src/main.ts\"}\n"),
    (
        "src/main.ts",
        "import { NestFactory } from \"@nestjs/core\";\nimport { OrdersController } from \
         \"./orders.controller\";\n\nasync function bootstrap() {\n  const app = await \
         NestFactory.create(OrdersController);\n  await app.listen(3000);\n}\nbootstrap();\n",
    ),
    (
        "src/orders.controller.ts",
        "import { Body, Controller, Get, HttpCode, Post } from \"@nestjs/common\";\nimport { \
         OrdersService } from \"./orders.service\";\n\n@Controller(\"orders\")\nexport class \
         OrdersController {\n  constructor(private readonly orders: OrdersService) {}\n\n  \
         @Get(\":id\")\n  @HttpCode(200)\n  find(id: string) {\n    return \
         this.orders.find(id);\n  }\n\n  @Post()\n  create(@Body() input: unknown) {\n    \
         return this.orders.create(input);\n  }\n}\n",
    ),
    (
        "src/orders.service.ts",
        "export class OrdersService {\n  find(id: string) {\n    return { id };\n  }\n  \
         create(input: unknown) {\n    return { input };\n  }\n}\n",
    ),
];

// A class decorator that takes its path in an object — `@Controller({ path,
// version })` — prefixes its methods' routes as a literal one does, so the
// routes stem by the resource the code reads and not by the survey's
// versioned reading; a documentation decorator before it (`@ApiTags("Users")`)
// carries no prefix, and one that shapes a method's answer
// (`@SerializeOptions`) does not stand in for the verb beneath it.
#[tokio::test]
async fn ts_object_path() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"nest\",\"main\":\"src/main.ts\"}\n"),
            (
                "src/main.ts",
                "import { NestFactory } from \"@nestjs/core\";\nimport { UsersController } from \
                 \"./users.controller\";\n\nasync function bootstrap() {\n  const app = await \
                 NestFactory.create(UsersController);\n  await app.listen(3000);\n}\nbootstrap();\n",
            ),
            (
                "src/users.controller.ts",
                "import { Controller, Delete, Get, Param, SerializeOptions } from \
                 \"@nestjs/common\";\nimport { ApiTags } from \"@nestjs/swagger\";\n\n@ApiTags(\"Users\")\n\
                 @Controller({\n  path: \"users\",\n  version: \"1\",\n})\nexport class UsersController \
                 {\n  @SerializeOptions({ groups: [\"admin\"] })\n  @Get(\":id\")\n  find(@Param(\"id\") \
                 id: string) {\n    return { id };\n  }\n\n  @Delete(\":id\")\n  remove(@Param(\"id\") \
                 id: string) {\n    return { id, removed: true };\n  }\n}\n",
            ),
        ],
    );

    let survey = inventory(
        &[
            ("GET /v1/users/:id", "src/users.controller.ts#L10-L14", "users-v1"),
            ("DELETE /v1/users/:id", "src/users.controller.ts#L16-L19", "users-v1"),
        ],
        &[],
    );
    let answer = claim("users.find");
    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &answer, &answer])).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [
            ("start", "src/main.ts", "start"),
            ("GET /v1/users/:id", "src/users.controller.ts", "users"),
            ("DELETE /v1/users/:id", "src/users.controller.ts", "users"),
        ]
    );
    for id in ["id `users.find`", "id `users.remove`"] {
        assert!(turns[0].contains(id), "the method tells the surface: {id}: {}", turns[0]);
    }
}

// A library's entry only declares and exports, so the tree has no bootstrap;
// the survey turn lists what the entry exports, following a barrel's
// re-exports one hop to the modules that declare them, and the surfaces the
// survey names there are read at their declarations: a class carries an id
// per public method beside its own, a private method none; a function
// reaches what it imports.
#[tokio::test]
async fn ts_exports() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"money\",\"main\":\"dist/index.js\"}\n"),
            (
                "src/index.ts",
                "export { Money } from \"./money\";\nexport { parse, ParseError } from \
                 \"./parse\";\nexport type { Currency } from \"./money\";\n",
            ),
            (
                "src/money.ts",
                "export type Currency = \"GBP\" | \"EUR\";\n\nexport class Money {\n  \
                 constructor(readonly amount: number, readonly currency: Currency) {}\n\n  add(other: \
                 Money) {\n    return new Money(this.amount + other.amount, this.currency);\n  }\n\n  \
                 private check() {}\n}\n",
            ),
            (
                "src/parse.ts",
                "import { Money } from \"./money\";\n\nexport class ParseError extends Error \
                 {}\n\nexport function parse(text: string) {\n  return new Money(Number(text), \
                 \"GBP\");\n}\n",
            ),
        ],
    );
    let survey = inventory(
        &[("Money", "src/money.ts#L3-L11", "money"), ("parse", "src/parse.ts#L5-L7", "parse")],
        &["src/index.ts"],
    );
    let answer = claim("parse.text");

    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &answer, &answer])).await;

    let seen = model.seen();
    let facts = &seen[0].messages[0];
    for fact in [
        "No bootstrap runs at load",
        "- `src/index.ts` re-exports from `src/money.ts`, where each is declared: `Money` (class) \
         L3–L11",
        "- `src/index.ts` re-exports from `src/parse.ts`, where each is declared: `parse` \
         (function) L5–L7, `ParseError` (class) L3",
    ] {
        assert!(facts.contains(fact), "{fact} is among the facts: {facts}");
    }
    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [("Money", "src/money.ts", "money"), ("parse", "src/parse.ts", "parse")]
    );
    assert!(
        turns[0].contains(
            ": exported class L3–L11; methods `add` L6–L8; ids `money`, `money.add`; reaches \
             nothing beyond its entry."
        ),
        "public methods only, each an id: {}",
        turns[0]
    );
    assert!(
        turns[0].contains(": exported function L5–L7; id `parse`; reaches `src/money.ts`."),
        "{}",
        turns[0]
    );
}

// The `type` claims are the declarations the parser read — every exported
// interface, alias, enum, and class of the modules the seams reach, anchored
// at its lines; one a module keeps to itself is none — and a `type` the model
// answers gives way to them; an inline value's declarations are copied too,
// with no file to anchor in.
#[tokio::test]
async fn ts_types() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"money\",\"main\":\"dist/index.js\"}\n"),
            ("src/index.ts", "export { Money, parse } from \"./money\";\n"),
            (
                "src/money.ts",
                "export type Currency = \"GBP\" | \"EUR\";\n\nexport enum Rounding {\n  Bankers,\n  \
                 HalfUp,\n}\n\ninterface Parts {\n  amount: number;\n  currency: Currency;\n}\n\n\
                 type Adjust = (money: Money) => Money;\n\nexport class Money {\n  \
                 constructor(readonly parts: Parts) {}\n\n  add(other: Money): Money {\n    return \
                 new Money({ ...this.parts, amount: this.parts.amount + other.parts.amount });\n  \
                 }\n}\n\nclass Ledger {\n  entries: Money[] = [];\n}\n\nexport function \
                 parse(text: string, adjust?: Adjust): Money {\n  const money = new Money({ amount: \
                 Number(text), currency: \"GBP\" });\n  return adjust ? adjust(money) : money;\n}\n",
            ),
        ],
    );
    let survey = inventory(
        &[("Money", "src/money.ts#L15-L21", "money"), ("parse", "src/money.ts#L27-L30", "parse")],
        &["src/index.ts"],
    );
    let answered = serde_json::json!({
        "claims": [
            { "kind": "requirement", "id": "parse.text", "statement": "Parses an amount." },
            { "kind": "type", "name": "Phantom", "signature": "interface Phantom {}" }
        ]
    })
    .to_string();

    let model = TYPESCRIPT
        .types(
            &project,
            "export interface Inline { id: string }\ninterface Local { n: number }\n",
            "Inline",
            &["Currency", "Rounding", "Money"],
            ScriptedModel::answering([&survey, &answered, &answered]),
        )
        .await;

    assert_eq!(model.seen().len(), 3, "the survey, one seam over the tree, one over the value");
}

// A class a package provides, constructed with `new` and assigned members
// on, is a `type` claim spelling the class as the code assigns it — each
// member annotated from its value: the literal's kind, the class a
// construction or a constructed name carries, `unknown` for a read or a
// call — anchored from the first assignment to the last; a class the tree
// declares keeps its declaration's claim and gets no assigned one.
#[tokio::test]
async fn ts_assigned_types() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"converter\",\"main\":\"dist/index.js\"}\n"),
            ("src/index.ts", "export { Converter } from \"./converter\";\n"),
            ("src/update.ts", "export class Update {\n  label = \"\";\n}\n"),
            (
                "src/converter.ts",
                "import { EventData, LocationData, VehicleEvent } from \"connector-common\";\n\
                 import { Update } from \"./update\";\n\nexport class Converter {\n  \
                 convert(label: string, station: { lat: number; lon: number }): VehicleEvent {\n    \
                 const event = new VehicleEvent();\n    event.eventType = \"Location\";\n    \
                 event.receivedAt = new Date();\n    event.eventData = new EventData();\n    \
                 const location = new LocationData();\n    location.gpsAccuracy = 0;\n    \
                 location.latitude = station.lat;\n    location.speed = -1.5;\n    \
                 location.rural = `yes`;\n    event.locationData = location;\n    \
                 const update = new Update();\n    update.label = label;\n    return event;\n  \
                 }\n}\n",
            ),
        ],
    );
    let survey =
        inventory(&[("Converter", "src/converter.ts#L4-L20", "converter")], &["src/index.ts"]);
    let answered = serde_json::json!({
        "claims": [
            { "kind": "requirement", "id": "converter.convert", "statement": "Converts an update." }
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&survey, &answered]);

    let evidence = TYPESCRIPT.accepted(&workspace(&project), &model).await;

    check_evidence(&evidence);
    model.assert_exhausted();
    let types: Vec<(&str, Option<&str>, Option<&str>, &str)> = evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Type)
        .map(|claim| {
            (
                claim.type_name().expect("named"),
                claim.path.as_deref(),
                claim.synopsis.as_deref(),
                claim.signature().expect("spelled"),
            )
        })
        .collect();
    assert_eq!(
        types,
        [
            (
                "Converter",
                Some("src/converter.ts#L4-L20"),
                Some("exported class"),
                "class Converter {\n  convert(label: string, station: { lat: number; lon: number \
                 }): VehicleEvent { .. }\n}"
            ),
            (
                "VehicleEvent",
                Some("src/converter.ts#L7-L15"),
                Some("imported class, as assigned"),
                "class VehicleEvent {\n  eventType: string;\n  receivedAt: Date;\n  eventData: \
                 EventData;\n  locationData: LocationData;\n}"
            ),
            (
                "LocationData",
                Some("src/converter.ts#L11-L14"),
                Some("imported class, as assigned"),
                "class LocationData {\n  gpsAccuracy: number;\n  latitude: unknown;\n  speed: \
                 number;\n  rural: string;\n}"
            ),
            (
                "Update",
                Some("src/update.ts#L1-L3"),
                Some("exported class"),
                "class Update {\n  label;\n}"
            ),
        ],
        "the tree's declarations, then the package's classes as assigned"
    );
}

// A surface registered by a verb serves a typed route: the verb uppercase,
// the path under its mount, each parameter `{name}` however the framework
// spelled it, anchored at the registration under the surface's id; the
// bootstrap serves none, and a value is never surveyed, so it carries none.
#[tokio::test]
async fn ts_contracts() {
    let project = scratch();
    modules(&project, &APP);
    let survey = app_inventory();
    let answer = claim("orders.create");

    let model = TYPESCRIPT
        .contracts(
            &project,
            "export const pool = \"o-1\";\n",
            &[
                ("orders.find-order", "route", "GET /api/orders/{id}", "src/routes.ts#L9"),
                ("orders.post", "route", "POST /api/orders", "src/routes.ts#L6-L8"),
            ],
            ScriptedModel::answering([&survey, &answer, &answer]),
        )
        .await;

    assert_eq!(model.seen().len(), 3, "the survey, one seam over the tree, one over the value");
}

// A handler subscribed to a message by name — through `subscribe`, a
// listener whose event is no lifecycle's, or a method under a message
// decorator — carries the message as its trigger, anchored at the
// subscription under the surface's id; a listener on a stream's payload
// event (`message`) names no message, so its surface carries none.
#[tokio::test]
async fn ts_message_contracts() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"events\",\"main\":\"src/main.ts\"}\n"),
            (
                "src/main.ts",
                "import { Kafka } from \"kafkajs\";\nimport { Bus } from \"bus\";\nimport { \
                 onCancel } from \"./cancel\";\nimport { onRaw } from \"./raw\";\nimport { \
                 onPaid } from \"./paid\";\n\nconst consumer = new Kafka().consumer();\n\
                 consumer.subscribe(\"orders.cancel-requested\", onCancel);\n\
                 consumer.on(\"message\", onRaw);\nconst bus = new Bus();\nbus.on(\"invoice:paid\", \
                 onPaid);\n",
            ),
            ("src/cancel.ts", "export function onCancel(raw: string) {\n  return raw;\n}\n"),
            ("src/raw.ts", "export function onRaw(raw: string) {\n  return raw;\n}\n"),
            ("src/paid.ts", "export function onPaid(id: string) {\n  return id;\n}\n"),
            (
                "src/events.controller.ts",
                "import { Controller } from \"@nestjs/common\";\nimport { EventPattern, Payload } \
                 from \"@nestjs/microservices\";\n\n@Controller()\nexport class EventsController \
                 {\n  @EventPattern(\"invoices.settled\")\n  settled(@Payload() input: unknown) \
                 {\n    return input;\n  }\n}\n",
            ),
        ],
    );
    let survey = inventory(
        &[
            ("cancel consumer", "src/main.ts#L8", "cancel"),
            ("raw listener", "src/main.ts#L9", "raw"),
            ("paid listener", "src/main.ts#L11", "paid"),
            ("settled event", "src/events.controller.ts#L6-L9", "invoices"),
        ],
        &[],
    );
    let answer = claim("orders.cancel");

    let model = TYPESCRIPT
        .contracts(
            &project,
            "export const pool = \"o-1\";\n",
            &[
                ("invoices", "message", "invoices.settled", "src/events.controller.ts#L6-L9"),
                ("orders", "message", "orders.cancel-requested", "src/main.ts#L8"),
                ("paid", "message", "invoice:paid", "src/main.ts#L11"),
            ],
            ScriptedModel::answering([&survey, &answer, &answer]),
        )
        .await;

    assert_eq!(model.seen().len(), 3, "the survey, one seam over the tree, one over the value");
}

// A method under a verb decorator serves its route under the class
// decorator's prefix, anchored at the method; a decorator that is no verb
// routes nothing, and a verb the grammar has no method for (`All`) is left
// unrouted rather than guessed.
#[tokio::test]
async fn ts_route_decorators() {
    let project = scratch();
    modules(&project, &NEST);
    let survey = inventory(
        &[
            ("GET /orders/:id", "src/orders.controller.ts#L8-L12", "orders"),
            ("POST /orders", "src/orders.controller.ts#L14-L17", "orders"),
        ],
        &[],
    );
    let answer = claim("orders.create");

    let model = TYPESCRIPT
        .contracts(
            &project,
            "export const pool = \"o-1\";\n",
            &[
                ("orders.create", "route", "POST /orders", "src/orders.controller.ts#L14-L17"),
                ("orders.find", "route", "GET /orders/{id}", "src/orders.controller.ts#L8-L12"),
            ],
            ScriptedModel::answering([&survey, &answer, &answer]),
        )
        .await;

    assert_eq!(model.seen().len(), 3, "the survey, one seam over the tree, one over the value");
}

// A class field initialised by a table — an object or array of literals,
// names, and member paths — is spelled with it in the `type` claim, its
// lines re-indented under the class; a scalar, a construction, a function,
// an object holding a call, and an empty object stay spelled to their
// initializer. An exported constant initialised by a table is a `type`
// claim of its own, the declaration whole less its blank lines; an empty
// one, a scalar, and one the module does not export are none.
#[tokio::test]
async fn ts_type_tables() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"zones\",\"main\":\"dist/index.js\"}\n"),
            ("src/index.ts", "export { Zones } from \"./zones\";\n"),
            (
                "src/zones.ts",
                "import { Client } from \"client\";\n\nexport class Zones {\n  static readonly \
                 BY_REGION: { [key: string]: number } = {\n    EU: 3,\n    US: 1,\n    APAC: \
                 Zones.DEFAULT, // the rest\n  };\n  static DEFAULT = 7;\n  static origins = \
                 [51.5, -0.12];\n  static client = new Client(\"zones\");\n  static parse = (text: \
                 string) => Number(text);\n  static hosts = { primary: process.env.HOST ?? \
                 \"localhost\" };\n  static cache: Record<string, number> = {};\n\n  static \
                 zone(region: string): number {\n    return Zones.BY_REGION[region] ?? \
                 Zones.DEFAULT;\n  }\n}\n\nexport const CODES = {\n  \
                 EU: \"eu-west\",\n\n  US: \"us-east\",\n};\nexport const EMPTY: { [key: string]: \
                 number } = {};\nexport const LIMIT = 5;\nconst LOCAL = [\"eu\", \"us\"];\n",
            ),
        ],
    );
    let survey = inventory(&[("Zones", "src/zones.ts#L3-L19", "zones")], &["src/index.ts"]);
    let answered = serde_json::json!({
        "claims": [
            { "kind": "requirement", "id": "zones.zone", "statement": "Answers a region's zone." }
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&survey, &answered]);

    let evidence = TYPESCRIPT.accepted(&workspace(&project), &model).await;
    model.assert_exhausted();

    assert_eq!(
        signature(&evidence, "Zones"),
        "class Zones {\n  static readonly BY_REGION: { [key: string]: number } = {\n    \
         EU: 3,\n    US: 1,\n    APAC: Zones.DEFAULT, // the rest\n  };\n  static DEFAULT;\n  \
         static origins = [51.5, -0.12];\n  static client;\n  static parse;\n  static hosts;\n  \
         static cache: Record<string, number>;\n  static zone(region: string): number { .. }\n}"
    );
    assert_eq!(declared(&evidence), ["CODES", "Zones"]);
    assert_eq!(
        signature(&evidence, "CODES"),
        "const CODES = {\n  EU: \"eu-west\",\n  US: \"us-east\",\n}"
    );
    assert_eq!(
        table_claim(&evidence, "CODES"),
        (Some("src/zones.ts#L21-L25"), Some("exported table"))
    );
}

// The anchor and synopsis of the `type` claim declaring `name`.
fn table_claim<'e>(evidence: &'e Evidence, name: &str) -> (Option<&'e str>, Option<&'e str>) {
    let claim = evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Type)
        .find(|claim| claim.type_name() == Some(name))
        .unwrap_or_else(|| panic!("`{name}` is declared"));
    (claim.path.as_deref(), claim.synopsis.as_deref())
}

// The turn lists what the modules spell as values of their own — an
// environment read with its default, or with whatever the code does to it,
// a named constant at module level or inside a function, a pattern, a
// definition handed literals, listed by its head at its range when it runs
// over several lines, a class field — at its anchor, and the packages they
// import with the names bound to them; a construction, a reference to a
// value spelled elsewhere, and a function's working local are none.
#[tokio::test]
async fn ts_boundaries() {
    let project = scratch();
    modules(&project, &APP);
    modules(
        &project,
        &[
            (
                "src/config.ts",
                "import { define } from \"schema\";\n\nexport const PORT = Number(process.env.PORT ?? \
                 3000);\nexport const MAX_LINES = 50;\nexport const SKU = \
                 /^[A-Z]{2,4}-\\d{3,6}$/;\nexport const API_TOKENS = (process.env.API_TOKENS ?? \
                 \"\").split(\",\").filter((token) => token.length > 0);\nexport const ORDER = \
                 define({\n  id: \"string\",\n  lines: \"number\",\n});\n\nexport class Limits {\n  \
                 static pageSize = Number(process.env.PAGE_SIZE ?? 20);\n}\n\nexport function \
                 listen(app: { listen(port: number): void }) {\n  app.listen(Number(process.env.PORT \
                 ?? 3000));\n}\n\nexport async function settle(sleep: (ms: number) => \
                 Promise<void>) {\n  const FIVE_SEC_DELAY = 5 * 1000;\n  const attempts = 0;\n  \
                 await sleep(FIVE_SEC_DELAY);\n  return attempts;\n}\n\nexport const \
                 validation = {\n  transform: true,\n  status: Status.UNPROCESSABLE,\n  \
                 factory: (errors: string[]) => errors.join(\",\"),\n};\n\nexport function \
                 accept(kind: string) {\n  const allowedKinds = [\"image/jpeg\", \
                 \"image/png\"];\n  const fallback = allowedKinds[0];\n  return \
                 allowedKinds.includes(kind) ? kind : fallback;\n}\n",
            ),
            (
                "src/index.ts",
                "import express from \"express\";\nimport { ordersRouter } from \"./routes\";\n\
                 import { PORT } from \"./config\";\n\nconst app = express();\nconst port = \
                 PORT;\napp.use(\"/api\", ordersRouter());\napp.listen(port);\n",
            ),
        ],
    );

    let model = TYPESCRIPT.mined(&project, &app_inventory(), 1).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    for line in [
        "- `src/config.ts#L3` — `PORT = Number(process.env.PORT ?? 3000)`",
        "- `src/config.ts#L4` — `MAX_LINES = 50`",
        "- `src/config.ts#L5` — `SKU = /^[A-Z]{2,4}-\\d{3,6}$/`",
        "- `src/config.ts#L6` — `API_TOKENS = (process.env.API_TOKENS ?? \"\").split(\",\").filter((token) \
         => token.length > 0)`",
        "- `src/config.ts#L7-L10` — `ORDER = define({ id: \"string\", lines: \"number\", })`",
        "- `src/config.ts#L13` — `Limits.pageSize = Number(process.env.PAGE_SIZE ?? 20)`",
        "- `src/config.ts#L17` — `process.env.PORT` in `app.listen(Number(process.env.PORT ?? 3000));`",
        "- `src/config.ts#L21` — `FIVE_SEC_DELAY = 5 * 1000`",
        "- `src/config.ts#L27-L31` — `validation = { transform: true, status: Status.UNPROCESSABLE, \
         factory: (errors: string[]) => errors.join(\",\"), }`",
        "- `src/config.ts#L34` — `allowedKinds = [\"image/jpeg\", \"image/png\"]`",
        "- `express` — `express` (default), `Router` — in `src/index.ts`, `src/routes.ts`",
    ] {
        assert!(turns[0].contains(line), "{line} is in the brief: {}", turns[0]);
    }
    for absent in
        ["`app = express()`", "`port = PORT`", "`attempts = 0`", "`fallback = allowedKinds[0]`"]
    {
        assert!(!turns[0].contains(absent), "{absent} is no boundary: {}", turns[0]);
    }
    assert!(
        !turns[0].contains("`process.env.API_TOKENS` in"),
        "a read a listed binding holds is not listed twice: {}",
        turns[0]
    );
}

// The turn lists the calls the modules make through a package, grouped by
// callee at their sites — a store's query wherever the repository makes it
// — and none of what is structure: the registration of a route, the mount,
// the listen, the construction bound at module level.
#[tokio::test]
async fn ts_calls() {
    let project = scratch();
    modules(&project, &APP);
    modules(
        &project,
        &[
            (
                "src/db.ts",
                "import { Pool } from \"pg\";\n\nexport const pool = new Pool({ connectionString: \
                 process.env.DATABASE_URL });\n\nexport function replica() {\n  return new Pool({ \
                 connectionString: process.env.REPLICA_URL, max: 2 });\n}\n",
            ),
            (
                "src/orders.ts",
                "import { pool } from \"./db\";\n\nexport async function createOrder(input: unknown) \
                 {\n  const { rows } = await pool.query(\"INSERT INTO orders (input) VALUES ($1) \
                 RETURNING id\", [input]);\n  return rows[0];\n}\n\nexport async function findOrder(req: \
                 { params: { id: string } }, res: { json(body: unknown): void }) {\n  const { rows } = \
                 await pool.query(\"SELECT * FROM orders WHERE id = $1\", [req.params.id]);\n  \
                 res.json(rows[0]);\n}\n",
            ),
        ],
    );

    let model = TYPESCRIPT.mined(&project, &app_inventory(), 1).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert!(
        turns[0].contains("- `pg:Pool.query` in `src/orders.ts` at L4, L9"),
        "the store's calls are one callee at its sites: {}",
        turns[0]
    );
    assert!(
        !turns[0].contains("`express:") && !turns[0].contains("`pg:Pool` in"),
        "registrations, mounts, and the constructions are no calls: {}",
        turns[0]
    );
}

// A class of the tree's that extends a package's class: a call through a
// member it inherits — an HTTP client on a shared config base — is a call
// through that package, listed under the base's name and an anchor a
// requirement may take; a call to a member the class declares itself is the
// tree's own. The finding at a line that only builds a URL names the seam's
// anchors in the file: the function heads, the inherited calls, the return.
#[tokio::test]
async fn ts_inherited() {
    let project = scratch();
    modules(&project, &APP);
    modules(
        &project,
        &[
            (
                "src/config.ts",
                "import { ConfigCommon } from \"acme-common\";\n\nexport class Config extends \
                 ConfigCommon {\n  public static ordersUrl = process.env.ORDERS_URL || \
                 \"http://orders\";\n\n  public static prefixed(value: string): string {\n    return \
                 `orders-${value}`;\n  }\n}\n",
            ),
            (
                "src/orders.ts",
                "import { Config } from \"./config\";\n\nexport async function createOrder(input: \
                 unknown) {\n  const url = `${Config.ordersUrl}/orders`;\n  const response = await \
                 Config.axios.post(url, input);\n  Config.logger.info(Config.prefixed(\"created\"));\n  \
                 return response.data;\n}\n\nexport function findOrder(req: { params: { id: string } }, \
                 res: { json(body: unknown): void }) {\n  res.json({ id: req.params.id });\n}\n",
            ),
        ],
    );
    let posted = serde_json::json!({
        "kind": "requirement", "id": "orders.create",
        "statement": "An order is posted to the orders service.", "path": "src/orders.ts#L5"
    });
    let strayed = serde_json::json!({ "claims": [{
        "kind": "requirement", "id": "orders.create",
        "statement": "An order is posted to the orders service.", "path": "src/orders.ts#L4"
    }] })
    .to_string();
    let corrected = serde_json::json!({ "claims": [&posted] }).to_string();
    let survey = app_inventory();
    let inline = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &strayed, &corrected, &inline]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "the survey, two rounds for the one seam, one for the inline value");
    let turn = &seen[1].messages[0];
    assert!(
        turn.contains("- `acme-common:ConfigCommon.axios.post` in `src/orders.ts` at L5")
            && turn.contains("- `acme-common:ConfigCommon.logger.info` in `src/orders.ts` at L6"),
        "a member the class inherits is the package's: {turn}"
    );
    assert!(
        !turn.contains("ConfigCommon.prefixed") && !turn.contains("ConfigCommon.ordersUrl"),
        "a member the class declares is the tree's own: {turn}"
    );
    let exchanges = checked(&model);
    let correction =
        exchanges[0].outcome.as_ref().expect_err("a requirement at the URL's binding is refused");
    assert!(
        correction.contains("claim 0: path `src/orders.ts#L4`")
            && correction.contains("in `src/orders.ts` it names L3, L5, L6, L7, L10;"),
        "the finding names the heads, the inherited calls, and the return as anchors: \
         {correction}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the requirement at the post is accepted");
}

// A `tsconfig` `paths` alias resolves like a relative import: the route is
// mounted through it, and its seam reaches the service it names through it.
// The config `extends` a base with no `compilerOptions`, which leaves the
// child's own in place.
#[tokio::test]
async fn ts_paths() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"shop\",\"main\":\"src/server.ts\"}\n"),
            ("tsconfig.base.json", "{ \"include\": [\"src\"] }\n"),
            (
                "tsconfig.json",
                "{\n  \"extends\": \"./tsconfig.base.json\",\n  // aliases\n  \"compilerOptions\": \
                 {\n    \"baseUrl\": \".\",\n    \"paths\": { \"@app/*\": [\"src/*\"], },\n  },\n}\n",
            ),
            (
                "src/server.ts",
                "import express from \"express\";\nimport { ordersRouter } from \
                 \"@app/routes/orders\";\n\nconst app = express();\napp.use(\"/api\", \
                 ordersRouter());\napp.listen(3000);\n",
            ),
            (
                "src/routes/orders.ts",
                "import { Router } from \"express\";\nimport { findOrder } from \
                 \"@app/services/orders\";\n\nexport function ordersRouter() {\n  const router = \
                 Router();\n  router.get(\"/orders/:id\", (req, res) => {\n    \
                 res.json(findOrder(req.params.id));\n  });\n  return router;\n}\n",
            ),
        ],
    );
    bulk(
        &project,
        "src/services/orders.ts",
        "export function findOrder(id: string) {\n  return { id };\n}\n",
    );
    let survey = inventory(&[("GET /api/orders/:id", "src/routes/orders.ts#L6-L8", "orders")], &[]);
    let neutral = decision();
    let answer = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &answer]))
        .await;

    let turns = TYPESCRIPT.surveyed(&model, 2);
    let orders = turn_for(&turns, "GET /api/orders/:id");
    assert_eq!(surfaces(orders), [("GET /api/orders/:id", "src/routes/orders.ts", "orders")]);
    inlined(orders, &["src/routes/orders.ts"], &["src/server.ts"]);
    assert!(orders.contains("- `src/services/orders.ts`"), "reached by alias: {orders}");
    assert!(!turn_for(&turns, "start").contains("services/orders.ts"), "{turns:?}");
}

// Tests, declarations, dependencies, build output, and dot entries are not
// modules: what they register is no surface, and — a test stating nothing
// included — they are neither inlined nor listed.
#[tokio::test]
async fn ts_non_production() {
    const REFUSED: [&str; 9] = [
        "src/orders.test.ts",
        "src/orders.spec.ts",
        "src/types.d.ts",
        "node_modules/left-pad/index.js",
        "dist/bundle.js",
        "test/cucumber/steps/orders.ts",
        "tests/orders.e2e.ts",
        ".git/HEAD",
        "README.md",
    ];
    let project = scratch();
    modules(&project, &APP);
    for file in REFUSED {
        project.write(
            file,
            "import express from \"express\";\nconst app = express();\napp.get(\"/refused\", (req, \
             res) => res.end());\n",
        );
    }

    let model = TYPESCRIPT.mined(&project, &app_inventory(), 1).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(surfaces(&turns[0]).len(), 3, "the app's three surfaces alone: {}", turns[0]);
    assert!(!turns[0].contains("/refused"), "nothing refused registers: {}", turns[0]);
    inlined(&turns[0], &["src/index.ts"], &REFUSED);
}

// An Express service whose one handler decides: a guard, a switch, a throw,
// a catch, a timer, and a conditional it returns, over a named constant and
// a store.
const DECIDING: [(&str, &str); 3] = [
    (
        "src/index.ts",
        "import express from \"express\";\nimport { createOrder } from \"./orders\";\n\nconst app \
         = express();\napp.post(\"/orders\", createOrder);\napp.listen(3000);\n",
    ),
    (
        "src/orders.ts",
        "import { pool } from \"./db\";\n\nconst RETRY_MS = 500;\n\nexport async function \
         createOrder(req: { body: { sku?: string; qty: number } }, res: { status(code: number): { \
         json(body: unknown): void } }) {\n  if (!req.body.sku) {\n    res.status(400).json({ \
         error: \"sku-required\" });\n    return;\n  }\n  switch (req.body.qty) {\n    case 0:\n      \
         throw new Error(\"empty\");\n    default:\n      break;\n  }\n  try {\n    \
         res.status(201).json({ id: pool, sku: req.body.sku });\n  } catch (error) {\n    \
         setTimeout(() => createOrder(req, res), RETRY_MS);\n  }\n  return req.body.qty > 1 ? \
         \"bulk\" : \"single\";\n}\n",
    ),
    ("src/db.ts", "export const pool = \"o-1\";\n"),
];

// The survey answer over `DECIDING`: the one route, at its registration.
fn deciding_inventory() -> String {
    inventory(&[("POST /orders", "src/index.ts#L5", "orders")], &[])
}

// The points where the code decides — a guard, a switch, a throw, a catch,
// a timer, a conditional — are listed at their lines with their text and
// the function they run in, so a requirement anchors where a behaviour
// starts.
#[tokio::test]
async fn ts_decisions() {
    let project = scratch();
    modules(&project, &DECIDING);

    let model = TYPESCRIPT.mined(&project, &deciding_inventory(), 1).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    let sections: Vec<&str> = turns[0].split("\n\n").collect();
    let at = sections
        .iter()
        .position(|section| section.starts_with("Decision points"))
        .unwrap_or_else(|| panic!("the section is rendered: {}", turns[0]));
    let listed: Vec<&str> = sections[at + 1].lines().collect();
    assert_eq!(
        listed,
        [
            "- `src/orders.ts#L6-L9` — `if (!req.body.sku)` in `createOrder`",
            "- `src/orders.ts#L10-L15` — `switch (req.body.qty)` in `createOrder`",
            "- `src/orders.ts#L12` — `throw new Error(\"empty\");` in `createOrder`",
            "- `src/orders.ts#L18-L20` — `catch (error)` in `createOrder`",
            "- `src/orders.ts#L19` — `setTimeout(() => createOrder(req, res), RETRY_MS)` in \
             `createOrder`",
            "- `src/orders.ts#L21` — `req.body.qty > 1 ? …` in `createOrder`",
        ],
        "each decision at its lines, and the bootstrap decides nothing"
    );
}

// The seam's anchors hold every `requirement` to where the code's behaviour
// starts or its result is decided — a decision, a `return`, a function's
// head, a call through a package, a boundary, a surface's lines: one
// anchored at a line that only imports is the SDK's finding, a `criterion`
// there is not, the corrected answer is accepted, and the inline value is
// held to no anchor.
#[tokio::test]
async fn ts_anchors() {
    let project = scratch();
    modules(&project, &DECIDING);
    let guarded = serde_json::json!({
        "kind": "requirement", "id": "orders.sku-required",
        "statement": "An order without a sku is refused with 400.", "path": "src/orders.ts#L6-L9"
    });
    let returned = serde_json::json!({
        "kind": "requirement", "id": "orders.size",
        "statement": "An order of more than one unit is bulk.", "path": "src/orders.ts#L21"
    });
    let listening = serde_json::json!({
        "kind": "requirement", "id": "start.listen",
        "statement": "The app listens on port 3000.", "path": "src/index.ts#L6"
    });
    let wired = serde_json::json!({
        "kind": "requirement", "id": "orders.pool",
        "statement": "Orders use the pool.", "path": "src/orders.ts#L1"
    });
    let retry = serde_json::json!({
        "kind": "criterion", "id": "orders.retry-ms",
        "criterion": "RETRY_MS is 500 ms.", "path": "src/orders.ts#L1"
    });
    let headed = serde_json::json!({
        "kind": "requirement", "id": "orders.create-order",
        "statement": "Creating an order validates the body, then responds 201 with the id.",
        "path": "src/orders.ts#L5"
    });
    let strayed = serde_json::json!({
        "claims": [&guarded, &wired, &listening, &retry, &returned, &headed]
    })
    .to_string();
    let corrected =
        serde_json::json!({ "claims": [&guarded, &listening, &retry, &returned, &headed] })
            .to_string();
    let survey = deciding_inventory();
    let inline = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &strayed, &corrected, &inline]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "the survey, two rounds for the one seam, one for the inline value");
    let exchanges = checked(&model);
    let correction = exchanges[0].outcome.as_ref().expect_err("the wired anchor is refused");
    assert!(
        correction.contains("claim 1: path `src/orders.ts#L1`"),
        "the finding names the claim at the import: {correction}"
    );
    for held in ["claim 0:", "claim 2:", "claim 3:", "claim 4:", "claim 5:"] {
        assert!(!correction.contains(held), "{held} is at an anchor or not held: {correction}");
    }
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the corrected answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "the inline value is held to no anchor");
}

// An Express service whose handler steps into the tree through instances:
// a repository constructed into a local, awaited, called for its effect
// alone, and called for a result it binds, and a mailer handed to a helper
// whose parameter is typed by the tree's class.
const STEPPING: [(&str, &str); 4] = [
    (
        "src/index.ts",
        "import express from \"express\";\nimport { createOrder } from \"./orders\";\n\nconst app \
         = express();\napp.post(\"/orders\", createOrder);\napp.listen(3000);\n",
    ),
    (
        "src/orders.ts",
        "import { OrdersRepository } from \"./repository\";\nimport { Mailer } from \
         \"./mailer\";\n\nexport async function createOrder(req: { body: { sku: string } }, res: { \
         json(body: unknown): void }) {\n  const repo = new OrdersRepository();\n  const id = \
         await repo.insert(req.body.sku);\n  repo.flush();\n  const total = repo.total(id);\n  \
         await notify(new Mailer(), id);\n  res.json({ id, total });\n}\n\nasync function \
         notify(mailer: Mailer, id: string) {\n  await mailer.send(id);\n}\n",
    ),
    (
        "src/repository.ts",
        "export class OrdersRepository {\n  async insert(sku: string): Promise<string> {\n    \
         return sku;\n  }\n  flush(): void {}\n  total(id: string): number {\n    return \
         id.length;\n  }\n}\n",
    ),
    ("src/mailer.ts", "export class Mailer {\n  async send(id: string): Promise<void> {}\n}\n"),
];

// A step a function takes into the tree is a `requirement`'s anchor however
// the code reaches the instance it steps on: a call awaited, made for its
// effect alone, or made for a result it binds on a local a tree class
// constructs, or on a parameter typed by one, as on `this` or a module
// import; the construction the local holds only wires, and is refused.
#[tokio::test]
async fn ts_steps() {
    let project = scratch();
    modules(&project, &STEPPING);
    let inserted = serde_json::json!({
        "kind": "requirement", "id": "orders.insert",
        "statement": "An order is inserted by its sku.", "path": "src/orders.ts#L6"
    });
    let flushed = serde_json::json!({
        "kind": "requirement", "id": "orders.flush",
        "statement": "The repository is flushed after the insert.", "path": "src/orders.ts#L7"
    });
    let totalled = serde_json::json!({
        "kind": "requirement", "id": "orders.total",
        "statement": "The order's total is read from the repository.", "path": "src/orders.ts#L8"
    });
    let sent = serde_json::json!({
        "kind": "requirement", "id": "orders.notify",
        "statement": "The order's id is mailed.", "path": "src/orders.ts#L14"
    });
    let constructed = serde_json::json!({
        "kind": "requirement", "id": "orders.repository",
        "statement": "Orders use a repository.", "path": "src/orders.ts#L5"
    });
    let strayed =
        serde_json::json!({ "claims": [&inserted, &constructed, &flushed, &totalled, &sent] })
            .to_string();
    let corrected =
        serde_json::json!({ "claims": [&inserted, &flushed, &totalled, &sent] }).to_string();
    let survey = inventory(&[("POST /orders", "src/index.ts#L5", "orders")], &[]);
    let inline = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &strayed, &corrected, &inline]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "the survey, two rounds for the one seam, one for the inline value");
    let exchanges = checked(&model);
    let correction = exchanges[0].outcome.as_ref().expect_err("the construction is refused");
    assert!(
        correction.contains("claim 1: path `src/orders.ts#L5`"),
        "the finding names the claim at the construction: {correction}"
    );
    for held in ["claim 0:", "claim 2:", "claim 3:", "claim 4:"] {
        assert!(!correction.contains(held), "{held} is at a step into the tree: {correction}");
    }
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the corrected answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "the inline value is held to no anchor");
}

// The tree's own tests are read for what they state: each running case
// under its suites, each scenario under its feature, listed at its line in
// the seam whose modules the test imports — a feature through the step
// modules beside it, a test importing no module of the tree in every seam
// — and the test file itself follows the seam's modules, inlined or listed as
// they are; a skipped case states nothing.
#[tokio::test]
async fn ts_stated_tests() {
    let project = scratch();
    modules(&project, &APP);
    bulk(&project, "src/db.ts", "export const pool = \"o-1\";\n");
    modules(
        &project,
        &[
            (
                "test/orders.test.ts",
                "import { createOrder } from \"../src/orders\";\n\ndescribe(\"orders\", () => {\n  \
                 it(\"creates an order from the body\", async () => {\n    expect(await \
                 createOrder({ sku: \"a\" })).toBeDefined();\n  });\n  it.skip(\"rejects an empty \
                 body\", () => {});\n});\n",
            ),
            (
                "test/health.test.ts",
                "describe(\"health\", () => {\n  it(\"answers ok\", () => {});\n});\n",
            ),
            (
                "test/cucumber/features/orders.feature",
                "Feature: Orders\n  Scenario: An order is created\n    Given a body\n",
            ),
            (
                "test/cucumber/steps/orders.steps.ts",
                "import { pool } from \"../../../src/db\";\n\nexport function given() {\n  return \
                 pool;\n}\n",
            ),
        ],
    );
    let survey = app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &answer]))
        .await;

    let turns = TYPESCRIPT.surveyed(&model, 2);
    let orders = turn_for(&turns, "POST /api/orders");
    assert!(
        orders.contains("- `test/orders.test.ts#L4` — orders › creates an order from the body"),
        "{orders}"
    );
    assert!(!orders.contains("rejects an empty body"), "a skipped case states nothing: {orders}");
    assert!(
        orders.contains(
            "- `test/cucumber/features/orders.feature#L2` — Orders › An order is created"
        ),
        "the feature follows the step module's imports: {orders}"
    );
    assert!(orders.contains("- `test/health.test.ts#L2` — health › answers ok"), "{orders}");
    assert!(
        orders.contains("- `test/orders.test.ts`"),
        "listed after the store past the budget: {orders}"
    );
    assert!(!orders.contains("orders.steps.ts"), "a step module states nothing: {orders}");
    let start = turn_for(&turns, "start");
    assert!(start.contains("- `test/health.test.ts#L2` — health › answers ok"), "{start}");
    assert!(
        !start.contains("test/orders.test.ts"),
        "the orders test imports no module of `start`: {start}"
    );
    assert!(!start.contains("orders.feature"), "{start}");
    inlined(start, &["src/index.ts", "src/routes.ts", "test/health.test.ts"], &[]);
}

// The service imports a module the tree does not hold and loads another by
// a name spelling no directory, so its seam cannot know what it reaches:
// the rest of the importing module's directory follows the closure — the
// entry, listed after the store past the budget — and the brief says what
// could not be followed and why the list runs on. The bootstrap's seam,
// whose modules import nothing unresolved, is not widened. Within the
// budget every module is inlined already, so the brief says only what could
// not be followed.
#[tokio::test]
async fn ts_unresolved() {
    const ORDERS: &str = "import { pool } from \"./db\";\nimport { seed } from \
                          \"./generated\";\n\nexport async function createOrder(input: unknown) \
                          {\n  return { id: pool, input, seed };\n}\n\nexport function \
                          loadPlugin(name: string) {\n  return import(name);\n}\n\nexport function \
                          findOrder(req: { params: { id: string } }, res: { json(body: unknown): \
                          void }) {\n  res.json({ id: req.params.id, pool });\n}\n";
    const UNFOLLOWED: &str = "The caller could not follow every import: `./generated` from \
                              `src/orders.ts` names no module of the tree; `src/orders.ts` loads a \
                              module by a computed name at L9. What these name is in none of the \
                              lists above.";
    let project = scratch();
    modules(&project, &APP);
    project.write("src/orders.ts", ORDERS);
    bulk(&project, "src/db.ts", "export const pool = \"o-1\";\n");
    let survey = app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &answer]))
        .await;

    let turns = TYPESCRIPT.surveyed(&model, 2);
    let orders = turn_for(&turns, "POST /api/orders");
    inlined(orders, &["src/routes.ts", "src/orders.ts"], &[]);
    let db = orders.find("- `src/db.ts`\n").expect("the store past the budget is listed");
    let index = orders.find("- `src/index.ts`\n").expect("the entry follows the closure");
    assert!(db < index, "the rest of the directory is listed after the closure: {orders}");
    assert!(
        orders.contains(&format!(
            "{UNFOLLOWED} The modules after the closure are the rest of `src`, placed so what \
             these name is still within reach; read them for that alone."
        )),
        "the brief says what could not be followed and why the list runs on: {orders}"
    );
    let start = turn_for(&turns, "start");
    inlined(start, &["src/index.ts", "src/routes.ts"], &["src/orders.ts", "src/db.ts"]);
    assert!(!start.contains("could not follow"), "nothing of `start` is unresolved: {start}");

    // within the budget
    let project = scratch();
    modules(&project, &APP);
    project.write("src/orders.ts", ORDERS);

    let model = TYPESCRIPT.mined(&project, &app_inventory(), 1).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    inlined(&turns[0], &["src/index.ts", "src/routes.ts", "src/orders.ts", "src/db.ts"], &[]);
    assert!(turns[0].contains(UNFOLLOWED), "{}", turns[0]);
    assert!(!turns[0].contains("rest of `src`"), "nothing was widened: {}", turns[0]);
}

// A load by a computed name whose literal lead spells a directory of the
// tree widens the seam to that directory alone: its modules follow the
// closure, in path order, and the brief names the directory the load
// spells; a module beside the loader is not inlined for it.
#[tokio::test]
async fn ts_dynamic() {
    const ORDERS: &str = "import { pool } from \"./db\";\n\nexport async function \
                          createOrder(input: unknown) {\n  return { id: pool, input };\n}\n\nexport \
                          function loadPlugin(name: string) {\n  return import(`./plugins/${name}`);\n}\n\nexport \
                          function findOrder(req: { params: { id: string } }, res: { json(body: \
                          unknown): void }) {\n  res.json({ id: req.params.id, pool });\n}\n";
    let project = scratch();
    modules(&project, &APP);
    project.write("src/orders.ts", ORDERS);
    bulk(&project, "src/db.ts", "export const pool = \"o-1\";\n");
    project.write("src/plugins/rural.ts", "export const surcharge = 650;\n");
    project.write("src/plugins/urban.ts", "export const surcharge = 0;\n");
    let survey = app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &answer]))
        .await;

    let turns = TYPESCRIPT.surveyed(&model, 2);
    let orders = turn_for(&turns, "POST /api/orders");
    inlined(orders, &["src/routes.ts", "src/orders.ts"], &[]);
    let db = orders.find("- `src/db.ts`\n").expect("the store past the budget is listed");
    let rural = orders.find("- `src/plugins/rural.ts`\n").expect("the plugins follow the closure");
    let urban = orders.find("- `src/plugins/urban.ts`\n").expect("in path order");
    assert!(db < rural && rural < urban, "the directory the load spells is inlined last: {orders}");
    assert!(
        !orders.contains("- `src/index.ts`\n"),
        "a module beside the loader is not inlined for a load spelling another directory: {orders}"
    );
    assert!(
        orders.contains(
            "The caller could not follow every import: `src/orders.ts` loads a module of \
             `src/plugins` by a computed name at L8. What these name is in none of the lists \
             above. The modules after the closure are the rest of `src/plugins`, placed so what \
             these name is still within reach; read them for that alone."
        ),
        "the brief names the directory the load spells: {orders}"
    );
}

// A production module importing a test helper the keep set aside is
// followed to a module the survey skips, not to nothing: the seam is not
// widened for it, the brief says nothing could not be followed, and the
// helper is inlined among neither the modules nor the stated tests.
#[tokio::test]
async fn ts_skipped_import() {
    let project = scratch();
    modules(&project, &APP);
    project.write(
        "src/orders.ts",
        "import { pool } from \"./db\";\nimport { fixture } from \"../test/helpers\";\n\nexport \
         async function createOrder(input: unknown) {\n  return { id: pool, input, fixture \
         };\n}\n\nexport function findOrder(req: { params: { id: string } }, res: { json(body: \
         unknown): void }) {\n  res.json({ id: req.params.id, pool });\n}\n",
    );
    project.write("test/helpers.ts", "export const fixture = { sku: \"a\" };\n");
    bulk(&project, "src/db.ts", "export const pool = \"o-1\";\n");
    let survey = app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &answer]))
        .await;

    let turns = TYPESCRIPT.surveyed(&model, 2);
    let orders = turn_for(&turns, "POST /api/orders");
    inlined(orders, &["src/routes.ts", "src/orders.ts"], &["src/index.ts"]);
    assert!(orders.contains("- `src/db.ts`\n"), "the store past the budget is listed: {orders}");
    assert!(
        !orders.contains("could not follow"),
        "the helper is skipped, not unresolved: {orders}"
    );
    assert!(!orders.contains("test/helpers.ts"), "a skipped helper is inlined nowhere: {orders}");
}

// A `.json` a module imports by path is a data file of the seam: named in the
// brief with the module reading it, inlined directly after the first module
// importing it when small, and a file a `criterion` may cite a value in —
// while a `requirement` there is at no anchor and comes back.
#[tokio::test]
async fn ts_data() {
    let project = scratch();
    modules(&project, &APP);
    project.write(
        "src/orders.ts",
        "import { pool } from \"./db\";\nimport zones from \"./zones.json\";\n\nexport async \
         function createOrder(input: unknown) {\n  return { id: pool, input, zone: \
         zones.rural };\n}\n\nexport function findOrder(req: { params: { id: string } }, res: { \
         json(body: unknown): void }) {\n  res.json({ id: req.params.id, pool });\n}\n",
    );
    project.write("src/zones.json", "{\n  \"rural\": 650,\n  \"urban\": 0\n}\n");
    let cited = serde_json::json!({
        "kind": "criterion", "id": "orders.rural-surcharge",
        "criterion": "The rural surcharge is 650 cents.", "path": "src/zones.json#L2"
    });
    let anchored = serde_json::json!({
        "kind": "requirement", "id": "orders.rural",
        "statement": "A rural order carries the surcharge.", "path": "src/zones.json#L2"
    });
    let strayed = serde_json::json!({ "claims": [&cited, &anchored] }).to_string();
    let corrected = serde_json::json!({ "claims": [&cited] }).to_string();
    let survey = app_inventory();
    let inline = answer();

    let model = TYPESCRIPT
        .run(&project, ScriptedModel::answering([&survey, &strayed, &corrected, &inline]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "the survey, two rounds for the one seam, one for the inline value");
    let turn = &seen[1].messages[0];
    assert!(
        turn.contains(
            "Data files these modules name by path, each with the modules reading it, placed \
             after the first module naming it — a large one after every module:\n\n- \
             `src/zones.json` \
             — named by `src/orders.ts`"
        ),
        "the data file is named with its reader: {turn}"
    );
    inlined(
        turn,
        &["src/index.ts", "src/routes.ts", "src/orders.ts", "src/db.ts", "src/zones.json"],
        &[],
    );
    let reader = turn.find("### `src/orders.ts`").expect("the reading module is inlined");
    let data_start = turn.find("### `src/zones.json`").expect("the data file is inlined");
    let next = turn.find("### `src/db.ts`").expect("the module after the reader is inlined");
    assert!(
        reader < data_start && data_start < next,
        "a small data file is inlined directly after the module naming it: {turn}"
    );
    assert!(turn.contains("2|  \"rural\": 650,"), "numbered: {turn}");
    let exchanges = checked(&model);
    let correction = exchanges[0].outcome.as_ref().expect_err("a requirement in data is refused");
    assert!(
        correction.contains("claim 1: path `src/zones.json#L2`")
            && !correction.contains("claim 0:"),
        "the criterion is held to no anchor, the requirement to the modules': {correction}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the criterion in data is accepted");
}

// *.config.* files are production modules: inlined beside the app's own.
#[tokio::test]
async fn ts_config_module() {
    let project = scratch();
    modules(&project, &APP);
    project.write(
        "vite.config.ts",
        "import { defineConfig } from \"vite\";\n\nexport default defineConfig({ plugins: [] });\n",
    );

    let model = TYPESCRIPT.mined(&project, &app_inventory(), 1).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    inlined(&turns[0], &["vite.config.ts", "src/index.ts"], &[]);
}

// A tree of one production module cuts no finer than itself: one extract
// over the module, listed when it is past the budget, the export the survey
// names its surface.
#[tokio::test]
async fn ts_one_module() {
    const REFUSED: [&str; 7] = [
        "src/orders.test.ts",
        "src/types.d.ts",
        "dist/bundle.js",
        "node_modules/left-pad/index.js",
        "tests/orders.e2e.ts",
        ".git/HEAD",
        "README.md",
    ];
    let project = scratch();
    tree(&project, &REFUSED);
    bulk(
        &project,
        "src/orders.ts",
        "export class OrderService {\n  create(input: unknown) {\n    return { input };\n  }\n}\n",
    );
    let survey = inventory(&[("OrderService", "src/orders.ts#L1-L5", "order-service")], &[]);
    let answer = claim("order-service.create");

    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &answer, &answer])).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert_eq!(surfaces(&turns[0]), [("OrderService", "src/orders.ts", "order-service")]);
    assert!(
        turns[0].contains("ids `order-service`, `order-service.create`;"),
        "the class carries its method: {}",
        turns[0]
    );
    assert!(turns[0].contains("- `src/orders.ts`"), "the one module is listed: {}", turns[0]);
    for file in REFUSED {
        assert!(!turns[0].contains(file), "`{file}` is no module: {}", turns[0]);
    }
}

// A tree with no production module is refused before the model is reached.
#[tokio::test]
async fn ts_no_module() {
    let project = scratch();
    tree(
        &project,
        &[
            "src/orders.test.ts",
            "src/types.d.ts",
            "dist/bundle.js",
            "node_modules/left-pad/index.js",
            "README.md",
        ],
    );

    let model = TYPESCRIPT.refused(&project, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a tree with no module");
}

// A tree the survey names no surface in — no bootstrap, no registration, no
// decorator, and no entry export — is cut mechanically, never refused:
// within the budget, one extract over every module, told no surface was
// found and held to the one stem the manifest's package name gives.
#[tokio::test]
async fn ts_no_surface() {
    let project = scratch();
    modules(
        &project,
        &[
            ("package.json", "{\"name\":\"@acme/shared-helpers\"}\n"),
            ("src/lib/db.ts", "export const pool = 1;\n"),
            ("src/lib/config.ts", "export const retries = 3;\nexport type Mode = \"fast\";\n"),
        ],
    );
    let survey = inventory(&[], &["src/lib/config.ts", "src/lib/db.ts"]);
    let claimed = claim("shared-helpers.pool");

    let model =
        TYPESCRIPT.run(&project, ScriptedModel::answering([&survey, &claimed, &claimed])).await;

    let turns = TYPESCRIPT.surveyed(&model, 1);
    assert!(surfaces(&turns[0]).is_empty(), "no surface is named: {}", turns[0]);
    assert!(turns[0].contains("No surface was found"), "{}", turns[0]);
    assert!(turns[0].contains("the one stem `shared-helpers`"), "{}", turns[0]);
    inlined(&turns[0], &["src/lib/config.ts", "src/lib/db.ts"], &[]);

    // past the budget
    {
        let project = scratch();
        modules(
            &project,
            &[
                ("src/index.ts", "export const version = \"1\";\n"),
                ("src/lib/config.ts", "export const retries = 3;\n"),
                ("src/util/format.ts", "export const SEPARATOR = \", \";\n"),
            ],
        );
        bulk(&project, "src/lib/db.ts", "export const pool = 1;\n");
        let survey = inventory(&[], &["src/index.ts", "src/lib/config.ts", "src/lib/db.ts"]);
        let neutral = decision();
        let extract = answer();

        let model = TYPESCRIPT
            .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &extract]))
            .await;

        let turns = TYPESCRIPT.surveyed(&model, 2);
        let seam = |stem: &str| {
            let naming: Vec<&String> =
                turns.iter().filter(|turn| turn.contains(&format!("the stem `{stem}`"))).collect();
            assert_eq!(naming.len(), 1, "`{stem}` is one seam's alone, got {naming:?}");
            naming[0]
        };
        let lib = seam("lib");
        assert!(lib.contains("`src/lib/`, with the root's own modules"), "{lib}");
        inlined(lib, &["src/index.ts", "src/lib/config.ts"], &["src/util/format.ts"]);
        assert!(lib.contains("- `src/lib/db.ts`"), "the store past the budget is listed: {lib}");
        let util = seam("util");
        inlined(
            util,
            &["src/util/format.ts"],
            &["src/index.ts", "src/lib/config.ts", "src/lib/db.ts"],
        );
    }
}
