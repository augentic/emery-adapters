//! Tests each shipped target adapter component against a scripted model.

#![cfg(not(target_arch = "wasm32"))]

#[path = "target/node.rs"]
mod node;
#[path = "target/omnia.rs"]
mod omnia;
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::symlink;
use std::path::Path;

use emery_sdk::Error;
use emery_sdk::spec::{Contract, Decision, Requirement, Scenario, Specification};
use emery_sdk::target::{
    Assignment, Metadata, Operation, Provenance, Report, Status, TargetAdapter, Verdict, capability,
};
use omnia_sdk::ErrorKind;
use omnia_test::host::{Lent, Scratch, ScriptedModel, scratch};
use omnia_test::{Seen, SeenWorker};
use support::toolchain::{Toolchain, exit};
use support::{Adapter, Edit, File, delete_files, edit_files, text, write_files};

struct Shipped {
    adapter: Adapter,
    metadata: fn() -> Metadata,
    // The commands a verification over a tree runs, each answering that it
    // passed, its test runs reporting every scenario test the tree holds
    // passed.
    passing: fn(&Scratch) -> Toolchain,
    // How long the adapter gives each command it runs, in milliseconds.
    timeout_ms: fn(&[String]) -> u32,
}

impl Shipped {
    // One `task` over `project`, through the component's export.
    async fn call(
        &self, project: &Scratch, task: &capability::Task, model: &ScriptedModel,
    ) -> Result<String, Error> {
        let json = serde_json::to_string(task).expect("task serialises");
        support::build_captured(
            self.adapter.component,
            project,
            &["scenario", &json],
            model.clone(),
        )
        .await
    }

    // One initialisation of `project`, as the component's export puts it
    // before any slice builds into the tree.
    async fn init(&self, project: &Scratch) -> Result<(), Error> {
        let stdout = self.call(project, &capability::Task::Init, &ScriptedModel::default()).await?;
        assert!(stdout.is_empty(), "an init writes nothing to stdout: {stdout}");
        Ok(())
    }

    async fn build(&self, project: &Scratch, model: &ScriptedModel) -> Result<Report, Error> {
        self.build_work(project, model, &work()).await
    }

    async fn build_work(
        &self, project: &Scratch, model: &ScriptedModel, work: &Work,
    ) -> Result<Report, Error> {
        self.build_assignment(project, model, work.assignment()).await
    }

    async fn build_assignment(
        &self, project: &Scratch, model: &ScriptedModel, assignment: Assignment,
    ) -> Result<Report, Error> {
        let task = capability::Task::Build {
            assignment,
            failures: Vec::new(),
        };
        let stdout = self.call(project, &task, model).await?;
        Ok(serde_json::from_str(&stdout)
            .unwrap_or_else(|err| panic!("report JSON: {err}: {stdout}")))
    }

    async fn verify(
        &self, project: &Scratch, model: &ScriptedModel, work: &Work,
    ) -> Result<Verdict, Error> {
        self.verify_assignment(project, model, work.assignment()).await
    }

    // One verify of `assignment` over `project` whose checks all pass.
    async fn verify_assignment(
        &self, project: &Scratch, model: &ScriptedModel, assignment: Assignment,
    ) -> Result<Verdict, Error> {
        let toolchain = (self.passing)(project);
        self.verify_scripted(project, model, &toolchain, assignment).await
    }

    // One verify of `assignment` over `project`, its commands answered by
    // `toolchain` alone, every one of which runs.
    async fn verify_scripted(
        &self, project: &Scratch, model: &ScriptedModel, toolchain: &Toolchain,
        assignment: Assignment,
    ) -> Result<Verdict, Error> {
        toolchain.install();
        let stdout = self.call(project, &capability::Task::Verify(assignment), model).await;
        toolchain.assert_exhausted();
        self.assert_policy(toolchain);
        let stdout = stdout?;
        Ok(serde_json::from_str(&stdout)
            .unwrap_or_else(|err| panic!("verdict JSON: {err}: {stdout}")))
    }

    fn granted(&self) -> Option<SeenWorker> {
        support::granted(&(self.metadata)().grants)
    }

    // Every command ran under the adapter's united worker grant, and within
    // the time the adapter gives a command of its kind.
    fn assert_policy(&self, toolchain: &Toolchain) {
        let granted = self.granted().expect("a target grants its toolchain");
        for ran in toolchain.ran() {
            let (egress, read, env) = ran.grant.clone();
            assert_eq!(
                SeenWorker { egress, read, env },
                granted,
                "`{}` runs under the adapter's grant",
                ran.argv.join(" ")
            );
            assert_eq!(
                ran.timeout_ms,
                (self.timeout_ms)(&ran.argv),
                "`{}` runs within its kind's time",
                ran.argv.join(" ")
            );
        }
    }

    // The build turn declares both write tools; the verify turn declares
    // neither, since it may not change the tree it judges.
    fn assert_turn(&self, request: &Seen, prompt: &str) {
        self.adapter.leads(request, prompt);
        let writes = prompt == "build.md";
        for tool in ["write_files", "edit_files"] {
            assert_eq!(
                request.tools.iter().any(|declared| declared == tool),
                writes,
                "`{prompt}` declares `{tool}` only where it builds: {:?}",
                request.tools
            );
        }
    }

    // One initialisation of an empty tree, then one build of `work` writing
    // `written` through one `write_files` call where there is any, then the
    // `edits` through one `edit_files` call, and answering `report`, then
    // one verify meeting the assignment, with what every target shares
    // asserted: the init puts no turn; the build turn opens under the
    // embedded `build.md` with the tree lent and both write tools beside the
    // reference tools, its brief carrying the assignment; what the model
    // wrote through the tools is what the tree holds and the report names;
    // the verify turn opens under `verify.md` over the same tree with no
    // write tool; each turn carries the adapter's worker grant. Answers the
    // tree, for what the target's own layout must hold.
    async fn built(&self, work: &Work, written: &[File], edits: &[Edit], report: &str) -> Scratch {
        let project = scratch();
        self.init(&project).await.expect("init over the empty tree");
        let mut calls = Vec::new();
        if !written.is_empty() {
            calls.push(write_files(written));
        }
        if !edits.is_empty() {
            calls.push(edit_files(edits));
        }
        let calls_made = calls.len();
        let passed = work.passed();
        let model = ScriptedModel::answering([report, passed.as_str()]).calling(0, calls);

        let report =
            self.build_work(&project, &model, work).await.expect("build over the lent tree");
        let verdict =
            self.verify(&project, &model, work).await.expect("verify over the built tree");
        model.assert_exhausted();

        let assignment = work.assignment();
        let findings = report.findings(&assignment);
        assert!(findings.is_empty(), "report gate findings:\n{}", findings.join("\n"));
        assert_eq!(report.covered, ["REQ-001"], "the assignment's one requirement is covered");
        let unmet = verdict.unmet(&assignment);
        assert!(
            unmet.is_empty(),
            "the scripted verdict meets the assignment:\n{}",
            unmet.join("\n")
        );

        let seen = model.seen();
        assert_eq!(seen.len(), 2, "the init opens none, the build one completion, the verify one");
        self.assert_turn(&seen[0], "build.md");
        self.assert_turn(&seen[1], "verify.md");
        let granted = self.granted();
        for request in &seen {
            assert_eq!(request.workspace.as_deref(), Some(""), "the tree is lent to the turn");
            assert_eq!(request.worker, granted, "the turn's worker carries the adapter's grant");
        }
        assert_eq!(
            model.lent(),
            [Some(Lent::at(project.path(), true)), Some(Lent::at(project.path(), true))],
            "the scratch tree is lent to both turns"
        );
        for carried in [
            "Build proposal `proposal-1`",
            "### Add `REQ-001`",
            "0123456789abcdef0123456789abcdef01234567",
        ] {
            assert!(
                seen[0].messages[0].contains(carried),
                "the brief carries `{carried}`: {}",
                seen[0].messages[0]
            );
        }

        let calls: Vec<_> = model
            .exchanges()
            .into_iter()
            .filter(|exchange| exchange.tool == "write_files" || exchange.tool == "edit_files")
            .collect();
        assert_eq!(calls.len(), calls_made, "every scripted call reached its tool: {calls:?}");
        assert!(calls.iter().all(|call| call.outcome.is_ok()), "every call landed: {calls:?}");
        for file in written {
            assert!(
                project.read(&file.path).is_some(),
                "the tree holds `{}` from the one call",
                file.path
            );
            assert!(
                report.written.iter().any(|named| named == &file.path),
                "the report names `{}`",
                file.path
            );
        }
        for edit in edits {
            assert!(
                report.written.iter().any(|named| named == &edit.path),
                "the report names `{}`",
                edit.path
            );
        }
        project
    }

    // One verify of `assignment` over `project`, which edits the contract
    // `contract` and keeps what it applies to, answering a verdict that names
    // the contract on each scenario judged against it and reports the
    // contract's own check `unsupported`. The adapter's check accepts the
    // tree, and the verdict comes back whole and meets the assignment.
    async fn contract_checked(&self, project: &Scratch, assignment: Assignment, contract: &str) {
        let answer = contract_judged(&assignment, contract);
        let model = ScriptedModel::answering([answer.as_str()]);

        let verdict = self
            .verify_assignment(project, &model, assignment.clone())
            .await
            .expect("the verdict is accepted over the tree");
        model.assert_exhausted();

        let findings = verdict.findings(&assignment);
        assert!(findings.is_empty(), "verdict gate findings:\n{}", findings.join("\n"));
        assert_eq!(verdict.failures(&assignment), [], "the verdict meets the assignment");
        let against: Vec<_> = assignment
            .judged()
            .into_iter()
            .filter(|judged| judged.contract == Some(contract))
            .map(|judged| (judged.id, judged.scenario))
            .collect();
        assert!(!against.is_empty(), "the assignment judges a scenario against `{contract}`");
        for (id, scenario) in against {
            assert!(
                verdict.checks.iter().any(|check| check.obligation == id
                    && check.scenario.as_deref() == scenario
                    && check.contracts.iter().any(|named| named == contract)),
                "a check of `{id}` {scenario:?} names `{contract}`"
            );
        }
        let own: Vec<_> =
            verdict.checks.iter().filter(|check| check.obligation == contract).collect();
        assert!(
            matches!(own.as_slice(), [check] if check.status == Status::Unsupported
                && check.output == UNSUPPORTED),
            "the contract's own check is `unsupported` and says what it cannot check: {own:?}"
        );
        assert!(
            verdict.checks.iter().all(|check| check.provenance == Provenance::Model),
            "code decides no ordinary check, so a model read each: {:?}",
            verdict.checks
        );
        let seen = model.seen();
        assert_eq!(seen.len(), 1, "one verify turn");
        self.assert_turn(&seen[0], "verify.md");
    }

    // One verify of `work` over `project`, which retires `retired`, answering
    // a reading that fails the retired requirement's check because the tree
    // still serves it. Code decides no ordinary check, so nothing overrides
    // the reading, and the verdict comes back unmet on it alone.
    async fn retired_served(&self, project: &Scratch, work: &Work, retired: &str) {
        let assignment = work.assignment();
        let verdict = self.failed(project, work, &retired_judged(&assignment, retired)).await;

        let check = verdict
            .checks
            .iter()
            .find(|check| check.obligation == retired)
            .unwrap_or_else(|| panic!("a check of `{retired}`: {:?}", verdict.checks));
        assert_eq!(
            (check.status, check.provenance, check.output.as_str()),
            (Status::Failed, Provenance::Model, STILL_SERVED),
            "the model's failed reading stands"
        );
        assert!(
            verdict.unmet(&assignment)[0].contains(retired),
            "the retired requirement still served is what is unmet"
        );
    }

    // One verify of `work` over `project`, answering `failed`: a verdict
    // whose check failed is the adapter's answer, carried whole to the
    // caller, which decides it unmet on that check alone. Answers the verdict.
    async fn failed(&self, project: &Scratch, work: &Work, failed: &str) -> Verdict {
        let model = ScriptedModel::answering([failed]);

        let verdict = self
            .verify(project, &model, work)
            .await
            .expect("a failed verdict is an answer, not an error");
        model.assert_exhausted();

        let assignment = work.assignment();
        let findings = verdict.findings(&assignment);
        assert!(findings.is_empty(), "verdict gate findings:\n{}", findings.join("\n"));
        assert_eq!(verdict.unmet(&assignment).len(), 1, "the failure the checks found is unmet");
        let seen = model.seen();
        assert_eq!(seen.len(), 1, "one verify turn");
        self.assert_turn(&seen[0], "verify.md");
        verdict
    }
}

const NODE: Shipped = Shipped {
    adapter: Adapter::new("node", test_programs::TARGET_EMERY_NODE, emery_node::PROSE),
    metadata: emery_node::Adapter::metadata,
    passing: node::passing,
    timeout_ms: node::timeout_ms,
};

const OMNIA: Shipped = Shipped {
    adapter: Adapter::new("omnia", test_programs::TARGET_EMERY_OMNIA, emery_omnia::PROSE),
    metadata: emery_omnia::Adapter::metadata,
    passing: omnia::passing,
    timeout_ms: omnia::timeout_ms,
};

// What a test builds: the requirements a proposal adds over `BASE`, the
// design as the test spells it, each paragraph outside a heading or a fence
// one decision, and the contracts fixing a requirement's route or message.
#[derive(Clone)]
struct Work {
    // The target's first build, which keeps what the base holds rather than
    // changing it.
    first: bool,
    requirements: Vec<Requirement>,
    // The ids of `requirements` the base holds already: kept on a first
    // build, else changed.
    held: Vec<String>,
    // The requirements the base holds that the proposal withdraws.
    retired: Vec<Requirement>,
    design: String,
    // The definition of the one contract applying to each requirement that
    // has one, by the requirement's index in `requirements`. A contract
    // names the id its requirement holds when the assignment is built, so a
    // test may rename a requirement after contracting it.
    contracted: BTreeMap<usize, String>,
    // Contracts applying to several requirements at once, by their indexes.
    shared: Vec<(Vec<usize>, String)>,
}

impl Work {
    // Fixes the route `requirements[index]` is served at through a contract.
    fn route(&mut self, index: usize, method: &str, path: &str) {
        self.contract(index, format!("Route: {method} {path}"));
    }

    // Fixes the message `requirements[index]` consumes through a contract.
    fn message(&mut self, index: usize, name: &str) {
        self.contract(index, format!("Message: {name}"));
    }

    // Gives `requirements[index]` a contract of its own whose definition is
    // `content`, in place of any it had.
    fn contract(&mut self, index: usize, content: impl Into<String>) {
        self.contracted.insert(index, content.into());
    }

    // Gives `requirements` at `indexes` one contract whose definition is
    // `content`.
    fn contract_for(&mut self, indexes: &[usize], content: impl Into<String>) {
        self.shared.push((indexes.to_vec(), content.into()));
    }

    fn contracts(&self) -> Vec<Contract> {
        let single = self.contracted.iter().map(|(&index, content)| (vec![index], content));
        let shared = self.shared.iter().map(|(indexes, content)| (indexes.clone(), content));
        (1..)
            .zip(single.chain(shared))
            .map(|(number, (indexes, content))| {
                let requirements: Vec<String> =
                    indexes.iter().map(|&index| self.requirements[index].id.clone()).collect();
                Contract {
                    id: format!("CON-{number:03}"),
                    name: format!("The entry point of {}", requirements.join(", ")),
                    description: "What reaches the requirements.".to_owned(),
                    requirements,
                    content: content.clone(),
                }
            })
            .collect()
    }

    fn assignment(&self) -> Assignment {
        let decisions = decisions(&self.design);
        let contracts = self.contracts();
        let first = self.first;
        let mut operations = Vec::new();
        let mut keep = Vec::new();
        for requirement in &self.requirements {
            let id = requirement.id.clone();
            if !self.held.contains(&id) {
                operations.push(Operation::Add { id });
            } else if first {
                keep.push(id);
            } else {
                operations.push(Operation::Change {
                    old: emery_sdk::target::Item::Requirement(requirement.clone()),
                });
            }
        }
        operations.extend(self.retired.iter().map(|requirement| Operation::Retire {
            old: emery_sdk::target::Item::Requirement(requirement.clone()),
        }));
        operations.extend(
            decisions
                .iter()
                .map(|decision| &decision.id)
                .chain(contracts.iter().map(|contract| &contract.id))
                .map(|id| Operation::Add { id: id.clone() }),
        );
        Assignment {
            proposal: "proposal-1".to_owned(),
            base: BASE.to_owned(),
            operations,
            keep,
            specification: Specification {
                requirements: self.requirements.iter().cloned().map(numbered).collect(),
                decisions,
                contracts,
            },
        }
    }

    fn passed(&self) -> String {
        passed(&self.assignment())
    }
}

// `requirement` with its scenarios numbered `SCN-001` on, in order, as a
// specification keeps a scenario id unique within its requirement.
fn numbered(mut requirement: Requirement) -> Requirement {
    for (number, scenario) in (1..).zip(&mut requirement.scenarios) {
        scenario.id = format!("SCN-{number:03}");
    }
    requirement
}

// The contract `id` holding one recorded example of `requirement`, whose
// JSON is `example`.
fn recorded_example(id: &str, requirement: &str, example: &str) -> Contract {
    Contract {
        id: id.to_owned(),
        name: format!("The recorded example {id}"),
        description: "What a source recorded the service doing.".to_owned(),
        requirements: vec![requirement.to_owned()],
        content: format!("```emery-example/1\n{example}\n```\n"),
    }
}

// The state, stimulus, and what must follow, as the adapter's driver is
// handed them: `example` without its `then`.
fn stimulus(contract: &Contract) -> emery_sdk::spec::Example {
    contract.example().expect("a well-formed example").expect("an example")
}

// Each replay check of `verdict`: its example, status, provenance, and
// output, in order.
fn replays(verdict: &Verdict) -> Vec<(&str, Status, Provenance, &str)> {
    verdict
        .checks
        .iter()
        .filter_map(|check| {
            let example = check.example.as_deref()?;
            assert!(
                check.scenario.is_none() && check.contracts.is_empty(),
                "a replay names no scenario or contract: {check:?}"
            );
            Some((example, check.status, check.provenance, check.output.as_str()))
        })
        .collect()
}

// What a contract's own `unsupported` check says it cannot check.
const UNSUPPORTED: &str = "the tests read the fields their scenarios name, not every field the \
                           definition's response holds";

// The verdict meeting `assignment`: one passing check per obligation it
// judges, naming the contract it is judged against.
fn passed(assignment: &Assignment) -> String {
    reading(assignment, |_| ("passed", ""))
}

// The verdict meeting `assignment` as `passed` does, except that the check of
// the contract `unsupported` names is `unsupported`, saying what it cannot
// check, with every scenario judged against that contract passing.
fn contract_judged(assignment: &Assignment, unsupported: &str) -> String {
    reading(assignment, |id| {
        if id == unsupported { ("unsupported", UNSUPPORTED) } else { ("passed", "") }
    })
}

// The verdict `passed` answers for `assignment`, leaving out each obligation
// `(id, scenario)` in `decided`, which the adapter's code decides.
fn reading_without(assignment: &Assignment, decided: &[(&str, Option<&str>)]) -> String {
    let mut reading: serde_json::Value =
        serde_json::from_str(&passed(assignment)).expect("the reading is JSON");
    if let Some(checks) = reading["checks"].as_array_mut() {
        checks.retain(|check| {
            !decided.iter().any(|(id, scenario)| {
                check["obligation"] == *id && check["scenario"].as_str() == *scenario
            })
        });
    }
    reading.to_string()
}

// What a retired requirement's failed check says still serves it.
const STILL_SERVED: &str = "the retired route is still registered";

// The verdict passing every check of `assignment` but the retired
// requirement `retired`'s, which failed because the tree still serves it.
fn retired_judged(assignment: &Assignment, retired: &str) -> String {
    reading(assignment, |id| if id == retired { ("failed", STILL_SERVED) } else { ("passed", "") })
}

// The model's reading of `assignment`: one check per ordinary obligation it
// judges, naming the contract it is judged against, its status and output
// what `outcome` answers for the obligation's id. A model never answers a
// replay of a recorded example.
fn reading(
    assignment: &Assignment, outcome: impl Fn(&str) -> (&'static str, &'static str),
) -> String {
    let checks: Vec<serde_json::Value> = assignment
        .judged()
        .into_iter()
        .filter(|judged| judged.example.is_none())
        .map(|judged| {
            let (status, output) = outcome(judged.id);
            serde_json::json!({
                "name": judged.to_string(),
                "obligation": judged.id,
                "scenario": judged.scenario,
                "contracts": judged.contract.into_iter().collect::<Vec<_>>(),
                "command": "cargo test --workspace",
                "status": status,
                "output": output,
            })
        })
        .collect();
    serde_json::json!({ "checks": checks }).to_string()
}

// The decisions a test's design spells: each block outside a heading or a
// fence, its `Consequence: ` lines its consequences and a `Title: ` line its
// title.
fn decisions(design: &str) -> Vec<Decision> {
    let mut decisions = Vec::new();
    let mut fenced = false;
    let mut block: Vec<&str> = Vec::new();
    let flush = |block: &mut Vec<&str>, decisions: &mut Vec<Decision>| {
        if block.is_empty() {
            return;
        }
        let number = decisions.len() + 1;
        let mut title = format!("Decision {number}");
        block.retain(|line| {
            line.strip_prefix("Title: ").is_none_or(|given| {
                given.clone_into(&mut title);
                false
            })
        });
        let (consequences, said): (Vec<&str>, Vec<&str>) =
            block.drain(..).partition(|line| line.starts_with("Consequence: "));
        let text = said.join("\n");
        let consequences = consequences
            .iter()
            .filter_map(|line| line.strip_prefix("Consequence: "))
            .map(str::to_owned)
            .collect();
        decisions.push(Decision {
            id: format!("ADR-{number:03}"),
            title,
            context: String::new(),
            decision: text,
            consequences,
        });
    };
    for line in design.lines() {
        if line.starts_with("```") {
            fenced = !fenced;
            flush(&mut block, &mut decisions);
            continue;
        }
        if fenced {
            continue;
        }
        if line.trim().is_empty() || line.starts_with('#') || line.starts_with("Type: ") {
            flush(&mut block, &mut decisions);
        } else {
            block.push(line);
        }
    }
    flush(&mut block, &mut decisions);
    decisions
}

// The commit every assignment's tree sits on.
const BASE: &str = "0123456789abcdef0123456789abcdef01234567";

// The build every build is handed: one requirement under the `orders` stem,
// stating no route, added to a target whose base commit the brief names.
fn work() -> Work {
    work_for(&["orders.get-id.return-order"])
}

// A build laying nothing: the assignment adds no requirement.
fn no_work() -> Work {
    work_for(&[])
}

// One requirement per subject, `REQ-001` on, each stating the behaviour,
// with no scenario, added over a base with no design and no contract.
fn work_for(subjects: &[&str]) -> Work {
    let requirements: Vec<Requirement> = subjects
        .iter()
        .enumerate()
        .map(|(index, subject)| Requirement {
            id: format!("REQ-{:03}", index + 1),
            subject: (*subject).to_owned(),
            statement: format!("The behaviour `{subject}` states."),
            scenarios: Vec::new(),
        })
        .collect();
    Work {
        first: false,
        requirements,
        held: Vec::new(),
        retired: Vec::new(),
        design: String::new(),
        contracted: BTreeMap::new(),
        shared: Vec::new(),
    }
}

// The correction the adapter's check put to the model: the one `check`
// exchange the script refused.
fn correction(model: &ScriptedModel) -> String {
    let refused: Vec<String> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "check")
        .filter_map(|exchange| exchange.outcome.err())
        .collect();
    let [correction] = refused.as_slice() else {
        panic!("one candidate is refused: {refused:?}");
    };
    correction.clone()
}

// Every regular file beneath `root`, root-relative, in path order; a link
// is none.
fn files_under(root: &Path) -> BTreeSet<String> {
    fn walk(root: &Path, dir: &Path, files: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).expect("a readable directory") {
            let path = entry.expect("a readable entry").path();
            let kind = std::fs::symlink_metadata(&path).expect("a readable entry").file_type();
            if kind.is_dir() {
                walk(root, &path, files);
            } else if kind.is_file() {
                let relative = path.strip_prefix(root).expect("beneath the root");
                files.insert(relative.to_str().expect("a UTF-8 path").to_owned());
            }
        }
    }
    let mut files = BTreeSet::new();
    walk(root, root, &mut files);
    files
}
