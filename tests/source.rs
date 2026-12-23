//! Tests each shipped source adapter component against a scripted model.

#![cfg(not(target_arch = "wasm32"))]

#[path = "source/documentation.rs"]
mod documentation;
#[path = "source/intent.rs"]
mod intent;
#[path = "source/python.rs"]
mod python;
#[path = "source/recording.rs"]
mod recording;
mod support;
#[path = "source/typescript.rs"]
mod typescript;

use std::path::Path;

use emery_sdk::survey::{Inventory, Surface};
use emery_sdk::{Claim, ClaimKind, Error, Evidence};
use omnia_sdk::ErrorKind;
use omnia_test::host::{Scratch, ScriptedModel, scratch};
use omnia_test::{Exchange, Seen};
use support::Adapter;

// The source name `source_extract` hands the component.
const KEY: &str = "source";

#[derive(Clone, Copy)]
enum Input<'a> {
    Workspace(&'a Scratch),
    Value(&'a str),
}

struct Shipped(Adapter);

impl Shipped {
    fn leads(&self, request: &Seen, prompt: &str) {
        self.0.leads(request, prompt);
    }

    // One `extract` over `input`, through the component's export.
    async fn call(&self, input: Input<'_>, model: &ScriptedModel) -> Result<Evidence, Error> {
        let empty;
        let (project, args): (&Scratch, &[&str]) = match input {
            Input::Workspace(project) => (project, &["evidence"]),
            Input::Value(text) => {
                empty = scratch();
                (&empty, &["evidence", text])
            }
        };
        let stdout = support::run_captured(self.0.component, project, args, model.clone()).await?;
        Ok(serde_json::from_str(&stdout)
            .unwrap_or_else(|err| panic!("evidence JSON: {err}: {stdout}")))
    }

    // A run over `project`: one extract over the tree lent as the source,
    // then one over an inline value, each held to the claim gate, the
    // script consumed exactly.
    async fn run(&self, project: &Scratch, model: ScriptedModel) -> ScriptedModel {
        support::run(self.0.component, project, &[], model).await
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
        let input = inline.map_or(Input::Workspace(project), Input::Value);
        let refusal = self.call(input, &model).await.expect_err("extract is refused");
        assert_eq!(
            refusal.kind(),
            ErrorKind::BadRequest,
            "`{}` refused with the wrong class: {}",
            self.0.name,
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
        let evidence = self.accepted(Input::Workspace(project), &model).await;
        check_evidence(&evidence);
        let mut expected = names.to_vec();
        expected.sort_unstable();
        assert_eq!(declared(&evidence), expected, "the workspace's declarations, and no other");
        for claim in evidence.claims.iter().filter(|claim| claim.kind == ClaimKind::Type) {
            let path = claim.path.as_deref().expect("a declaration of the tree is anchored");
            assert!(path.contains("#L"), "anchored at its lines: {path}");
        }

        let evidence = self.accepted(Input::Value(inline), &model).await;
        check_evidence(&evidence);
        assert_eq!(
            declared(&evidence),
            [exported],
            "the value's exported declaration, and no other"
        );
        let inline = evidence.claims.iter().find(|claim| claim.kind == ClaimKind::Type);
        assert_eq!(inline.and_then(|claim| claim.path.as_deref()), None, "a value has no file");
        model.assert_exhausted();
        model
    }

    // The `endpoint` claims the adapter joins by its own reading: over the
    // workspace, one per surface with a trigger — the surface's id, the
    // extra the trigger is carried as and the trigger as the SDK spells it,
    // the anchor of its registration — and no other; over `inline`, none,
    // since a value is never surveyed. A trigger is evidence of what the
    // source serves, so the survey joins no `contract` binding a build to it.
    async fn endpoints(
        &self, project: &Scratch, inline: &str, triggered: &[(&str, &str, &str, &str)],
        model: ScriptedModel,
    ) -> ScriptedModel {
        let evidence = self.accepted(Input::Workspace(project), &model).await;
        check_evidence(&evidence);
        assert_eq!(triggers(&evidence), triggered, "the surfaces with a trigger, and no other");
        assert!(
            evidence.claims.iter().all(|claim| claim.kind != ClaimKind::Contract),
            "a trigger states no contract"
        );

        let evidence = self.accepted(Input::Value(inline), &model).await;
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
            self.leads(request, "extract.md");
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
        self.leads(&seen[0], "survey.md");
        for request in &seen[1..] {
            self.leads(request, "extract.md");
        }
        seen[1..=seams].iter().map(|request| request.messages[0].clone()).collect()
    }

    async fn accepted(&self, input: Input<'_>, model: &ScriptedModel) -> Evidence {
        self.call(input, model).await.unwrap_or_else(|refusal| {
            panic!("`{}` refused `{KEY}`: {}", self.0.name, refusal.description())
        })
    }
}

const DOCUMENTATION: Shipped = Shipped(Adapter::new(
    "documentation",
    test_programs::ADAPTER_EMERY_DOCUMENTATION,
    emery_documentation::PROSE,
));
const INTENT: Shipped =
    Shipped(Adapter::new("intent", test_programs::ADAPTER_EMERY_INTENT, emery_intent::PROSE));
const TYPESCRIPT: Shipped = Shipped(Adapter::new(
    "typescript",
    test_programs::ADAPTER_EMERY_TYPESCRIPT,
    emery_typescript::PROSE,
));
const PYTHON: Shipped =
    Shipped(Adapter::new("python", test_programs::ADAPTER_EMERY_PYTHON, emery_python::PROSE));
const RECORDING: Shipped = Shipped(Adapter::new(
    "recording",
    test_programs::ADAPTER_EMERY_RECORDING,
    emery_recording::PROSE,
));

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

// The `endpoint` claims' ids, the extra each carries its trigger as with the
// trigger, and anchors, sorted by id.
fn triggers(evidence: &Evidence) -> Vec<(&str, &str, &str, &str)> {
    let mut triggers: Vec<(&str, &str, &str, &str)> = evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Endpoint)
        .map(|claim| {
            let id = claim.id.as_deref().expect("an endpoint carries its surface's id");
            let (key, value) = [Claim::ROUTE, Claim::MESSAGE]
                .into_iter()
                .find_map(|key| Some((key, claim.extras.get(key)?.as_str()?)))
                .expect("an endpoint carries its trigger");
            let path = claim.path.as_deref().expect("an endpoint is anchored at its surface");
            (id, key, value, path)
        })
        .collect();
    triggers.sort_unstable();
    triggers
}

// Each `retire` claim's id and statement, with the records the engine's own
// reader takes it to withdraw, in claim order.
fn withdrawals(evidence: &Evidence) -> Vec<(&str, String, Vec<String>)> {
    evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Retire)
        .map(|claim| {
            let id = claim.id.as_deref().expect("a retire carries its id");
            let records = claim
                .withdrawn_records()
                .unwrap_or_else(|unclear| panic!("`{id}` withdraws plainly: {unclear}"));
            (id, claim.statement(), records)
        })
        .collect()
}

// The `requirement` claims' ids, sorted.
fn required(evidence: &Evidence) -> Vec<&str> {
    let mut ids: Vec<&str> = evidence
        .claims
        .iter()
        .filter(|claim| claim.kind == ClaimKind::Requirement)
        .map(|claim| claim.id.as_deref().expect("a requirement carries its id"))
        .collect();
    ids.sort_unstable();
    ids
}

// A `requirement` the model answers, anchored at `path`.
fn requirement(id: &str, statement: &str, path: &str) -> serde_json::Value {
    serde_json::json!({ "kind": "requirement", "id": id, "statement": statement, "path": path })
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

// `head`, then `line` repeated past the SDK's inline budget, so the tree is cut by stem.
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

// Each surface's name, entry, and stem, in the seam brief's order.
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
