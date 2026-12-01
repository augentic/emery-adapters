//! Tests each shipped target adapter component against a scripted model.

#![cfg(not(target_arch = "wasm32"))]

#[path = "target/node.rs"]
mod node;
#[path = "target/omnia.rs"]
mod omnia;
mod support;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::os::unix::fs::symlink;
use std::path::Path;

use emery_sdk::target::{
    DesignType, Metadata, Report, Requirement, Scenario, Slice, TargetAdapter, Verdict, capability,
};
use emery_sdk::{Error, Route, Trigger};
use omnia_sdk::ErrorKind;
use omnia_test::host::{Scratch, ScriptedModel, scratch};
use omnia_test::{Seen, SeenWorker};
use support::{Adapter, Edit, File, delete_files, edit_files, text, write_files};

const PASSED: &str = r#"{"passed": true, "failures": []}"#;

struct Shipped {
    adapter: Adapter,
    metadata: fn() -> Metadata,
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
        self.build_slice(project, model, &slice()).await
    }

    async fn build_slice(
        &self, project: &Scratch, model: &ScriptedModel, slice: &Slice,
    ) -> Result<Report, Error> {
        let stdout = self.call(project, &capability::Task::Build(slice.clone()), model).await?;
        Ok(serde_json::from_str(&stdout)
            .unwrap_or_else(|err| panic!("report JSON: {err}: {stdout}")))
    }

    async fn verify(&self, project: &Scratch, model: &ScriptedModel) -> Result<Verdict, Error> {
        let stdout = self.call(project, &capability::Task::Verify, model).await?;
        Ok(serde_json::from_str(&stdout)
            .unwrap_or_else(|err| panic!("verdict JSON: {err}: {stdout}")))
    }

    fn granted(&self) -> Option<SeenWorker> {
        support::granted(&(self.metadata)().grants)
    }

    fn assert_turn(&self, request: &Seen, prompt: &str) {
        self.adapter.leads(request, prompt);
        for tool in ["write_files", "edit_files"] {
            assert!(
                request.tools.iter().any(|declared| declared == tool),
                "`{prompt}` declares `{tool}`: {:?}",
                request.tools
            );
        }
    }

    // One initialisation of an empty tree, then one build of `slice` writing
    // `written` through one `write_files` call where there is any, then the
    // `edits` through one `edit_files` call, and answering `report`, then
    // one verify passing, with what every target shares asserted: the init
    // puts no turn; the build turn opens under the embedded `build.md` with
    // the tree lent and both write tools beside the reference tools, its
    // brief carrying the slice; what the model wrote through the tools is
    // what the tree holds and the report names; the verify turn opens under
    // `verify.md` over the same tree, both tools declared for its repairs;
    // each turn carries the adapter's worker grant. Answers the tree, for
    // what the target's own layout must hold.
    async fn built(
        &self, slice: &Slice, written: &[File], edits: &[Edit], report: &str,
    ) -> Scratch {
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
        let model = ScriptedModel::answering([report, PASSED]).calling(0, calls);

        let report =
            self.build_slice(&project, &model, slice).await.expect("build over the lent tree");
        let verdict = self.verify(&project, &model).await.expect("verify over the built tree");
        model.assert_exhausted();

        let findings = report.findings(slice);
        assert!(findings.is_empty(), "report gate findings:\n{}", findings.join("\n"));
        assert_eq!(report.covered, ["REQ-001"], "the slice's one requirement is covered");
        assert!(verdict.passed, "the scripted verdict passes");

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
            [Some(project.path().to_path_buf()), Some(project.path().to_path_buf())],
            "the scratch tree is lent to both turns"
        );
        for carried in [
            "SLICE-001",
            "PART-001",
            "orders-reading",
            "REQ-001",
            "0123456789abcdef0123456789abcdef01234567",
            "## Type: Order",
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

    // One verify over `project`, answering `failed`: a verdict that fails is
    // the adapter's answer, carried whole to the caller.
    async fn failed(&self, project: &Scratch, failed: &str) {
        let model = ScriptedModel::answering([failed]);

        let verdict = self
            .verify(project, &model)
            .await
            .expect("a failed verdict is an answer, not an error");
        model.assert_exhausted();

        let findings = verdict.findings();
        assert!(findings.is_empty(), "verdict gate findings:\n{}", findings.join("\n"));
        assert!(!verdict.passed, "the checks failed");
        assert_eq!(verdict.failures.len(), 1, "the failure the checks found is listed");
        let seen = model.seen();
        assert_eq!(seen.len(), 1, "one verify turn");
        self.assert_turn(&seen[0], "verify.md");
    }
}

const NODE: Shipped = Shipped {
    adapter: Adapter::new("node", test_programs::TARGET_EMERY_NODE, emery_node::PROSE),
    metadata: emery_node::Adapter::metadata,
};

const OMNIA: Shipped = Shipped {
    adapter: Adapter::new("omnia", test_programs::TARGET_EMERY_OMNIA, emery_omnia::PROSE),
    metadata: emery_omnia::Adapter::metadata,
};

// The slice every build is handed: one requirement under the `orders` stem,
// stating no route, in a slice named for a part of it.
fn slice() -> Slice {
    slice_for("orders-reading", &["orders.get-id.return-order"])
}

// A slice named `name` over one requirement per subject, `REQ-001` on, each
// stating the behaviour and no route, with no scenario, its specification
// cut rendering each under its heading as the engine does.
fn slice_for(name: &str, subjects: &[&str]) -> Slice {
    let requirements: Vec<Requirement> = subjects
        .iter()
        .enumerate()
        .map(|(index, subject)| Requirement {
            id: format!("REQ-{:03}", index + 1),
            subject: (*subject).to_owned(),
            statement: vec![format!("The behaviour `{subject}` states.")],
            scenarios: Vec::new(),
            trigger: None,
        })
        .collect();
    let mut spec = "# Specification\n".to_owned();
    for requirement in &requirements {
        let _ = write!(
            spec,
            "\n### Requirement: {}\n\nID: {}\n\n{}\n",
            requirement.subject, requirement.id, requirement.statement[0]
        );
    }
    let ids: Vec<&str> = requirements.iter().map(|requirement| requirement.id.as_str()).collect();
    Slice {
        id: "SLICE-001".to_owned(),
        part: "PART-001".to_owned(),
        name: name.to_owned(),
        index: 1,
        count: 1,
        base: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        spec,
        design: "# Design\n\n## Type: Order\n\nAn id and its items.\n".to_owned(),
        plan: format!(
            "## Part: {name}\n\nID: PART-001\nRequirements: [{}]\nTypes: [Order]\n",
            ids.join(", ")
        ),
        requirements,
        types: Vec::new(),
        brief: Vec::new(),
    }
}

fn routed(method: &str, path: &str) -> Trigger {
    Trigger::Http(Route {
        method: method.to_owned(),
        path: path.to_owned(),
    })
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
