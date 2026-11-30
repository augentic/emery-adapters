//! Tests each shipped source adapter component against a scripted model.

#![cfg(not(target_arch = "wasm32"))]

#[path = "source/documentation.rs"]
mod documentation;
#[path = "source/intent.rs"]
mod intent;
#[path = "source/python.rs"]
mod python;
mod support;
#[path = "source/typescript.rs"]
mod typescript;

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

// Every module is inlined into the turn, and nothing else is.
fn inlined(turn: &str, modules: &[&str], refused: &[&str]) {
    for module in modules {
        assert!(turn.contains(&format!("### `{module}` (")), "`{module}` is inlined: {turn}");
    }
    for file in refused {
        assert!(!turn.contains(file), "`{file}` is not a module: {turn}");
    }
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
