//! Validates each shipped adapter's embedded `PROSE` table against its `prose/` directory.

#![cfg(not(target_arch = "wasm32"))]

use std::path::Path;

use emery_sdk::spec::{Contract, Requirement, Scenario, Specification};
use emery_sdk::survey::Inventory;
use emery_sdk::target::{
    Assignment, Check, Item, Judgement, Operation, Provenance, Report, Verdict,
};
use emery_sdk::{ClaimKind, Doc, Evidence, Lexicon, RUNTIME, body, check};

// Every shipped adapter component must have a matching test here.
test_programs::foreach_adapter!();
test_programs::foreach_target!();

// `prompts` are the documents the SDK puts to the model: `extract.md` for every
// adapter, and `survey.md` for one that has the model name its surfaces.
fn corpus(docs: &[Doc], crate_dir: &str, prompts: &[&str]) {
    held(docs, crate_dir, prompts);

    let prompt = body(docs, "extract.md").expect("the extraction prompt is listed");
    capped("extract.md", prompt);
    gated("extract.md", fenced_json(prompt, "## Worked example"));

    let examples = docs.iter().filter(|doc| {
        doc.path.strip_prefix("references/examples/").is_some_and(|file| file != "README.md")
    });
    for example in examples {
        gated(example.path, fenced_json(example.body, "## Evidence"));
    }
}

// A target puts two prompts, `build.md` and `verify.md`. The build's worked
// example is the SDK's `Report`; the verify's is the model's reading of
// `worked`, the assignment its prose describes, with one check per ordinary
// obligation that assignment judges and the adapter's code left undecided,
// and nothing else: no replay, and none of `decided`.
fn target_corpus(
    docs: &[Doc], crate_dir: &str, worked: &Assignment, decided: &[(&str, Option<&str>)],
) {
    held(docs, crate_dir, &["build.md", "verify.md"]);

    let prompt = body(docs, "build.md").expect("the build prompt is listed");
    capped("build.md", prompt);
    let report: Report = serde_json::from_str(fenced_json(prompt, "## Worked example"))
        .unwrap_or_else(|err| {
            panic!("`build.md`: the worked example is not the SDK's Report: {err}")
        });
    assert!(!report.written.is_empty(), "`build.md`: the worked example wrote nothing");
    for path in &report.written {
        emery_sdk::beneath(path)
            .unwrap_or_else(|bad| panic!("`build.md`: the worked example's `{path}` {bad}"));
    }

    let prompt = body(docs, "verify.md").expect("the verify prompt is listed");
    capped("verify.md", prompt);
    let verdict = reading(fenced_json(prompt, "## Worked example"));
    assert!(!verdict.checks.is_empty(), "`verify.md`: the worked example ran no check");
    let findings = verdict.findings(worked);
    assert!(
        findings.is_empty(),
        "`verify.md`: the worked example fails the gate:\n{}",
        findings.join("\n")
    );
    let judged = worked.judged();
    assert!(
        judged.iter().any(|required| required.example.is_some()),
        "`verify.md`: the worked assignment replays an example"
    );
    let left: Vec<_> = judged
        .iter()
        .filter(|required| {
            required.example.is_none() && !decided.contains(&(required.id, required.scenario))
        })
        .collect();
    for required in &judged {
        let checks = verdict.checks.iter().filter(|check| check.judges(required)).count();
        let expected = usize::from(left.contains(&required));
        assert_eq!(
            checks, expected,
            "`verify.md`: the worked example has {checks} checks of {required}"
        );
    }
    for check in &verdict.checks {
        assert!(
            left.iter().any(|required| check.judges(required)),
            "`verify.md`: the worked example's `{}` judges nothing the brief lists",
            check.name
        );
    }
}

// The model's answer a worked `verify.md` example spells, as the SDK records
// it: `checks` alone, each a `Judgement` and so carrying neither a replay nor
// who decided it, marked the model's reading.
fn reading(json: &str) -> Verdict {
    let mut answer: serde_json::Map<String, serde_json::Value> = serde_json::from_str(json)
        .unwrap_or_else(|err| panic!("`verify.md`: the worked example is no JSON object: {err}"));
    let checks = answer.remove("checks").expect("`verify.md`: the worked example holds `checks`");
    assert!(
        answer.is_empty(),
        "`verify.md`: the worked example holds more than `checks`: {answer:?}"
    );
    let judgements: Vec<Judgement> = serde_json::from_value(checks).unwrap_or_else(|err| {
        panic!("`verify.md`: the worked example's checks are not the SDK's Judgement: {err}")
    });
    Verdict {
        checks: judgements
            .into_iter()
            .map(|judgement| Check {
                name: judgement.name,
                obligation: judgement.obligation,
                scenario: judgement.scenario,
                contracts: judgement.contracts,
                example: None,
                command: judgement.command,
                status: judgement.status,
                provenance: Provenance::Model,
                output: judgement.output,
            })
            .collect(),
    }
}

// The assignment `node`'s worked verify example describes: `REQ-030` added
// with one scenario, the contract `CON-004` added fixing its answer, the
// recorded example `CON-009` of it added, and `REQ-012` retired.
fn node_worked() -> Assignment {
    Assignment {
        proposal: "worked".to_owned(),
        base: WORKED_BASE.to_owned(),
        operations: vec![
            Operation::Add {
                id: "REQ-030".to_owned(),
            },
            Operation::Add {
                id: "CON-004".to_owned(),
            },
            Operation::Add {
                id: "CON-009".to_owned(),
            },
            Operation::Retire {
                old: Item::Requirement(worked_requirement("REQ-012", 1)),
            },
        ],
        keep: Vec::new(),
        specification: Specification {
            requirements: vec![worked_requirement("REQ-030", 1)],
            contracts: vec![worked_contract("CON-004", &["REQ-030"]), worked_example("REQ-030")],
            ..Specification::default()
        },
    }
}

// The assignment `omnia`'s worked verify example describes: `REQ-030` added
// with two scenarios and the recorded example `CON-009` of it, the contract
// `CON-004` changed, applying to it and to the kept `REQ-031`, and `REQ-012`
// retired.
fn omnia_worked() -> Assignment {
    let contract = worked_contract("CON-004", &["REQ-030", "REQ-031"]);
    Assignment {
        proposal: "worked".to_owned(),
        base: WORKED_BASE.to_owned(),
        operations: vec![
            Operation::Add {
                id: "REQ-030".to_owned(),
            },
            Operation::Add {
                id: "CON-009".to_owned(),
            },
            Operation::Change {
                old: Item::Contract(Contract {
                    content: "The earlier rounding table.".to_owned(),
                    ..contract.clone()
                }),
            },
            Operation::Retire {
                old: Item::Requirement(worked_requirement("REQ-012", 1)),
            },
        ],
        keep: vec!["REQ-031".to_owned()],
        specification: Specification {
            requirements: vec![worked_requirement("REQ-030", 2), worked_requirement("REQ-031", 1)],
            contracts: vec![contract, worked_example("REQ-030")],
            ..Specification::default()
        },
    }
}

const WORKED_BASE: &str = "0123456789abcdef0123456789abcdef01234567";

fn worked_requirement(id: &str, scenarios: usize) -> Requirement {
    Requirement {
        id: id.to_owned(),
        subject: "orders.worked".to_owned(),
        statement: "The worked example's requirement.".to_owned(),
        scenarios: (1..=scenarios)
            .map(|number| worked_scenario(&format!("SCN-{number:03}")))
            .collect(),
    }
}

fn worked_contract(id: &str, requirements: &[&str]) -> Contract {
    Contract {
        id: id.to_owned(),
        name: "The worked example's contract".to_owned(),
        description: "What the worked example honours.".to_owned(),
        requirements: requirements.iter().map(|&id| id.to_owned()).collect(),
        content: "The worked definition.".to_owned(),
    }
}

// The recorded example `CON-009` of `requirement`.
fn worked_example(requirement: &str) -> Contract {
    Contract {
        id: "CON-009".to_owned(),
        name: "An order is read".to_owned(),
        description: "A recorded read of one order.".to_owned(),
        requirements: vec![requirement.to_owned()],
        content: "```emery-example/1\n{\"when\": {\"request\": {\"method\": \"GET\", \"path\": \"/orders/o-1\"}}, \"then\": {\"response\": {\"status\": 200, \"body\": {\"id\": \"o-1\", \"total\": 12}}}}\n```".to_owned(),
    }
}

fn worked_scenario(id: &str) -> Scenario {
    Scenario {
        id: id.to_owned(),
        name: "Run the worked example".to_owned(),
        given: Vec::new(),
        when: "the worked example runs".to_owned(),
        then: vec!["its check answers".to_owned()],
    }
}

// The list is held to the tree under `adapters/<crate>/prose` and to the
// prompts the SDK puts, with the SDK's runtime references as the imports.
fn held(docs: &[Doc], crate_dir: &str, prompts: &[&str]) {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("adapters").join(crate_dir).join("prose");
    let findings = check(docs, &tree, prompts, RUNTIME);
    assert!(
        findings.is_empty(),
        "`{crate_dir}`'s PROSE disagree with its tree:\n{}",
        findings.join("\n")
    );
}

// The SDK holds a `requirement` or `criterion` to the seam's lexicon, so a
// worked example naming a technology teaches what the gate returns.
fn gated(path: &str, json: &str) {
    let evidence: Evidence = serde_json::from_str(json).unwrap_or_else(|err| {
        panic!("`{path}`: the worked example is not the SDK's Evidence: {err}")
    });
    assert!(!evidence.claims.is_empty(), "`{path}`: the worked example carries no claims");
    let findings = evidence.findings();
    assert!(
        findings.is_empty(),
        "`{path}`: the worked example fails the gate:\n{}",
        findings.join("\n")
    );
    let lexicon = Lexicon::default();
    for claim in &evidence.claims {
        if !matches!(claim.kind, ClaimKind::Requirement | ClaimKind::Criterion) {
            continue;
        }
        let body = claim.extras.get("statement").or_else(|| claim.extras.get("criterion"));
        for text in claim.id.as_deref().into_iter().chain(body.and_then(|b| b.as_str())) {
            let named = lexicon.names(text);
            assert!(
                named.is_empty(),
                "`{path}`: `{text}` names the technology {}",
                named.join(", ")
            );
        }
    }
}

fn capped(path: &str, prompt: &str) {
    let lines = prompt.lines().filter(|line| !line.trim().is_empty()).count();
    assert!(lines <= 800, "`{path}` carries {lines} non-blank lines (cap 800)");
}

fn fenced_json<'d>(doc: &'d str, heading: &str) -> &'d str {
    let (_, section) = doc
        .split_once(&format!("\n{heading}"))
        .unwrap_or_else(|| panic!("the document carries no `{heading}` section"));
    let (_, fenced) = section.split_once("```json\n").expect("the section carries a JSON fence");
    let (json, _) = fenced.split_once("\n```").expect("the JSON fence closes");
    json
}

// The body of the first fence after `label`'s line, whatever its language tag.
fn fenced_after<'d>(doc: &'d str, label: &str) -> &'d str {
    let (_, section) = doc
        .split_once(&format!("\n{label}\n"))
        .unwrap_or_else(|| panic!("the document carries no `{label}` line"));
    let (_, fenced) = section.split_once("```").expect("the label is followed by a fence");
    let (_, body) = fenced.split_once('\n').expect("the fence opens on a line of its own");
    let (body, _) = body.split_once("\n```").expect("the fence closes");
    body
}

fn surveying(docs: &[Doc]) {
    let prompt = body(docs, "survey.md").expect("the survey prompt is listed");
    capped("survey.md", prompt);
    let inventory: Inventory = serde_json::from_str(fenced_json(prompt, "## Worked example"))
        .unwrap_or_else(|err| {
            panic!("`survey.md`: the worked example is not the SDK's Inventory: {err}")
        });
    assert!(!inventory.surfaces.is_empty(), "`survey.md`: the worked example names no surface");
    for surface in &inventory.surfaces {
        surface.anchor().unwrap_or_else(|err| {
            panic!("`survey.md`: surface `{}`'s anchor `{}` {err}", surface.name, surface.anchor)
        });
        assert!(
            emery_sdk::is_kebab(&surface.stem),
            "`survey.md`: surface `{}`'s stem `{}` is not kebab-case",
            surface.name,
            surface.stem
        );
    }
}

#[test]
fn emery_documentation() {
    corpus(emery_documentation::PROSE, "documentation", &["extract.md", "survey.md"]);
    surveying(emery_documentation::PROSE);
}

#[test]
fn emery_intent() {
    corpus(emery_intent::PROSE, "intent", &["extract.md"]);
}

// `survey.md` is the prompt of the one survey turn a workspace opens, so its
// worked example is held to the SDK's survey answer the same way
// `extract.md`'s is held to its Evidence.
#[test]
fn emery_typescript() {
    corpus(emery_typescript::PROSE, "typescript", &["extract.md", "survey.md"]);
    surveying(emery_typescript::PROSE);
}

#[test]
fn emery_python() {
    corpus(emery_python::PROSE, "python", &["extract.md", "survey.md"]);
    surveying(emery_python::PROSE);
}

// The three root files the init scaffolds are fenced in `layout.md` as what the
// tree holds, so the file the crate embeds and the fence the model reads are
// held to one body.
#[test]
fn emery_node() {
    target_corpus(emery_node::PROSE, "node", &node_worked(), &[]);

    let layout = body(emery_node::PROSE, "references/layout.md").expect("the layout is listed");
    for (file, scaffolded) in [
        ("package.json", include_str!("../adapters/node/seed/package.json")),
        ("tsconfig.json", include_str!("../adapters/node/seed/tsconfig.json")),
        (".gitignore", include_str!("../adapters/node/seed/.gitignore")),
    ] {
        let fenced = fenced_after(layout, &format!("`{file}`:"));
        assert_eq!(
            scaffolded.trim_end_matches('\n'),
            fenced,
            "`layout.md` fences `{file}` as `adapters/node/seed/{file}` spells it"
        );
    }
}

#[test]
fn emery_omnia() {
    // the second scenario's test failed, which the adapter's code decides
    target_corpus(emery_omnia::PROSE, "omnia", &omnia_worked(), &[("REQ-030", Some("SCN-002"))]);
}
