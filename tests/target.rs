//! Tests each shipped target adapter component against a scripted model.

#![cfg(not(target_arch = "wasm32"))]

#[path = "target/node.rs"]
mod node;
#[path = "target/omnia.rs"]
mod omnia;
mod support;

use std::collections::BTreeSet;
use std::marker::PhantomData;
use std::os::unix::fs::symlink;
use std::path::Path;

use ::omnia::ExitStatus;
use emery_sdk::target::{
    DesignType, Grant, Report, Requirement, Scenario, Slice, TargetAdapter, Verdict, capability,
};
use emery_sdk::{Doc, Error, Route, Trigger, body};
use omnia_sdk::{ErrorBody, ErrorKind};
use omnia_test::SeenWorker;
use omnia_test::host::{Scratch, ScriptedModel, scratch};

const PASSED: &str = r#"{"passed": true, "failures": []}"#;

// A shipped target adapter: its name, its built component, the prose its turns
// open under, and the native `Adapter` whose `grants` its turns lower.
struct Shipped<A> {
    name: &'static str,
    component: &'static str,
    docs: &'static [Doc],
    adapter: PhantomData<fn() -> A>,
}

impl<A: TargetAdapter> Shipped<A> {
    const fn new(name: &'static str, component: &'static str, docs: &'static [Doc]) -> Self {
        Self {
            name,
            component,
            docs,
            adapter: PhantomData,
        }
    }

    // One `task` over `project`, through the component's export.
    async fn call(
        &self, project: &Scratch, task: &capability::Task, model: &ScriptedModel,
    ) -> Result<String, Error> {
        let json = serde_json::to_string(task).expect("task serialises");
        let run =
            support::build_captured(self.component, project, &["scenario", &json], model.clone())
                .await;
        if run.status == ExitStatus::SUCCESS {
            Ok(run.stdout)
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

    // One initialisation of `project`, as the component's export puts it
    // before any slice builds into the tree.
    async fn init(&self, project: &Scratch) -> Result<(), Error> {
        let stdout = self.call(project, &capability::Task::Init, &ScriptedModel::default()).await?;
        assert!(stdout.is_empty(), "an init writes nothing to stdout: {stdout}");
        Ok(())
    }

    // One build of the slice into `project`, as the component's export puts it.
    async fn build(&self, project: &Scratch, model: &ScriptedModel) -> Result<Report, Error> {
        self.build_slice(project, model, &slice()).await
    }

    // One build of `slice` into `project`, for a scenario over a slice of its own.
    async fn build_slice(
        &self, project: &Scratch, model: &ScriptedModel, slice: &Slice,
    ) -> Result<Report, Error> {
        let stdout = self.call(project, &capability::Task::Build(slice.clone()), model).await?;
        Ok(serde_json::from_str(&stdout)
            .unwrap_or_else(|err| panic!("report JSON: {err}: {stdout}")))
    }

    // One verification of `project`, as the component's export puts it.
    async fn verify(&self, project: &Scratch, model: &ScriptedModel) -> Result<Verdict, Error> {
        let stdout = self.call(project, &capability::Task::Verify, model).await?;
        Ok(serde_json::from_str(&stdout)
            .unwrap_or_else(|err| panic!("verdict JSON: {err}: {stdout}")))
    }

    // The grant the adapter's `grants` put on a turn, as the script records it.
    fn granted() -> Option<SeenWorker> {
        let grants = A::metadata().grants;
        assert_eq!(Grant::findings(&grants), Vec::<String>::new());
        Grant::union(&grants).map(|grant| SeenWorker {
            egress: grant.egress,
            read: grant.read,
            env: grant.env,
        })
    }

    // The prompt at `path` as this build compiled it in.
    fn prompt(&self, path: &str) -> &'static str {
        body(self.docs, path).unwrap_or_else(|| panic!("`{path}` is in `{}`'s PROSE", self.name))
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
        &self, slice: &Slice, written: &[(&str, &str)], edits: &[(&str, &str, &str)], report: &str,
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
        let build = &seen[0];
        assert!(
            build
                .system
                .as_deref()
                .is_some_and(|system| system.starts_with(self.prompt("build.md"))),
            "the compiled-in build prompt leads the system"
        );
        assert_eq!(build.workspace.as_deref(), Some(""), "the tree is lent to the build");
        for tool in ["write_files", "edit_files"] {
            assert!(
                build.tools.iter().any(|declared| declared == tool),
                "the build writes through `{tool}`: {:?}",
                build.tools
            );
        }
        assert_eq!(build.worker, Self::granted(), "the build's worker carries the adapter's grant");
        for carried in [
            "SLICE-001",
            "PART-001",
            "orders-reading",
            "REQ-001",
            "0123456789abcdef0123456789abcdef01234567",
            "## Type: Order",
        ] {
            assert!(
                build.messages[0].contains(carried),
                "the brief carries `{carried}`: {}",
                build.messages[0]
            );
        }

        let verify = &seen[1];
        assert!(
            verify
                .system
                .as_deref()
                .is_some_and(|system| system.starts_with(self.prompt("verify.md"))),
            "the compiled-in verify prompt leads the system"
        );
        assert_eq!(
            verify.workspace.as_deref(),
            Some(""),
            "the integrated tree is lent to the verify"
        );
        assert_eq!(
            model.lent(),
            [Some(project.path().to_path_buf()), Some(project.path().to_path_buf())],
            "the scratch tree is lent to both turns"
        );
        for tool in ["write_files", "edit_files"] {
            assert!(
                verify.tools.iter().any(|declared| declared == tool),
                "a verify turn repairs through `{tool}`: {:?}",
                verify.tools
            );
        }
        assert_eq!(verify.worker, Self::granted(), "the verify's worker carries the same grant");

        let calls: Vec<_> = model
            .exchanges()
            .into_iter()
            .filter(|exchange| exchange.tool == "write_files" || exchange.tool == "edit_files")
            .collect();
        assert_eq!(calls.len(), calls_made, "every scripted call reached its tool: {calls:?}");
        assert!(calls.iter().all(|call| call.outcome.is_ok()), "every call landed: {calls:?}");
        for (path, _) in written {
            assert!(project.read(path).is_some(), "the tree holds `{path}` from the one call");
            assert!(report.written.iter().any(|named| named == path), "the report names `{path}`");
        }
        for (path, _, _) in edits {
            assert!(report.written.iter().any(|named| named == path), "the report names `{path}`");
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
        assert!(
            seen[0]
                .system
                .as_deref()
                .is_some_and(|system| system.starts_with(self.prompt("verify.md"))),
            "the compiled-in verify prompt leads the system"
        );
        for tool in ["write_files", "edit_files"] {
            assert!(
                seen[0].tools.iter().any(|declared| declared == tool),
                "a verify turn repairs through `{tool}`: {:?}",
                seen[0].tools
            );
        }
    }
}

const NODE: Shipped<emery_node::Adapter> =
    Shipped::new("node", test_programs::TARGET_EMERY_NODE, emery_node::PROSE);

const OMNIA: Shipped<emery_omnia::Adapter> =
    Shipped::new("omnia", test_programs::TARGET_EMERY_OMNIA, emery_omnia::PROSE);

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
    let spec = requirements
        .iter()
        .map(|requirement| {
            format!(
                "\n### Requirement: {}\n\nID: {}\n\n{}\n",
                requirement.subject, requirement.id, requirement.statement[0]
            )
        })
        .fold("# Specification\n".to_owned(), |spec, block| spec + &block);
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

// The typed route a requirement carries, as the engine lowers it.
fn routed(method: &str, path: &str) -> Trigger {
    Trigger::Http(Route {
        method: method.to_owned(),
        path: path.to_owned(),
    })
}

// One `write_files` call writing `files`, as the model would put it.
fn write_files(files: &[(&str, &str)]) -> (&'static str, String) {
    let files: Vec<_> = files
        .iter()
        .map(|(path, content)| serde_json::json!({ "path": path, "content": content }))
        .collect();
    ("write_files", serde_json::json!({ "files": files }).to_string())
}

// One `edit_files` call putting `replace` where `find` stands in each file,
// as the model would put it.
fn edit_files(edits: &[(&str, &str, &str)]) -> (&'static str, String) {
    let edits: Vec<_> = edits
        .iter()
        .map(|(path, find, replace)| {
            serde_json::json!({ "path": path, "find": find, "replace": replace })
        })
        .collect();
    ("edit_files", serde_json::json!({ "edits": edits }).to_string())
}

// One `write_files` call removing `paths`, as the model would put it.
fn delete_files(paths: &[&str]) -> (&'static str, String) {
    ("write_files", serde_json::json!({ "delete": paths }).to_string())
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

fn text(project: &Scratch, path: &str) -> String {
    let bytes = project.read(path).unwrap_or_else(|| panic!("the tree holds `{path}`"));
    String::from_utf8(bytes).expect("UTF-8")
}
