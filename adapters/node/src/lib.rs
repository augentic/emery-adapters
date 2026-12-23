//! Builds a proposal's assignment as strict TypeScript on Node, and verifies the built tree.
//!
//! Initialises the repository with the three root manifests and builds into
//! that tree with one directory and manifest per stem under the root
//! `workspaces`. The build runs `npm install`, `tsc --noEmit`, and
//! `npm test`; at the verification a model reruns them, one check per
//! ordinary obligation. Each recorded example's replay is reported skipped,
//! so a build that requires one cannot pass. Both
//! refuse a tree that lacks a test for a scenario they answer for.

mod check;

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write as _};
use std::path::Path;

use emery_sdk::target::{
    self, Decided, Grant, Metadata, Outcome, Report, TargetAdapter, Task, Verdict,
};
use emery_sdk::{Doc, Error, server_error, tracing};

use self::check::Tree;

/// The adapter implementation.
pub struct Adapter;

impl TargetAdapter for Adapter {
    fn metadata() -> Metadata {
        Metadata {
            grants: vec![
                Grant::new().egress(["registry.npmjs.org"]),
                Grant::new().read(["~/.nvm/versions/node"]),
                Grant::new().read(["~/.volta"]).env([("VOLTA_HOME", "~/.volta")]),
                Grant::new().read(["~/.local/share/fnm"]),
            ],
        }
    }

    async fn run(task: Task) -> Result<Outcome, Error> {
        match task {
            Task::Init(ctx) => init(&ctx.workspace).map(|()| Outcome::Initialised),
            Task::Build(ctx) => {
                let covers = |report: &Report| {
                    let tree = Tree::read(&ctx.workspace)?;
                    Ok(tree.findings(&ctx.assignment, |id| report.covered.iter().any(|c| c == id)))
                };
                target::build(&ctx, PROSE, covers).await.map(Outcome::Built)
            }
            Task::Verify(ctx) => {
                let judges = |_: &Verdict| {
                    Ok(Tree::read(&ctx.workspace)?.findings(&ctx.assignment, |_| true))
                };
                target::verify(&ctx, PROSE, Decided::new(), judges).await.map(Outcome::Verified)
            }
        }
    }
}

const FILES: &[(&str, &str)] = &[
    (".gitignore", include_str!("../seed/.gitignore")),
    ("package.json", include_str!("../seed/package.json")),
    ("tsconfig.json", include_str!("../seed/tsconfig.json")),
];

fn init(root: &str) -> Result<(), Error> {
    let root = Path::new(root);
    let mut scaffolded = 0;

    for (path, content) in FILES {
        match OpenOptions::new().write(true).create_new(true).open(root.join(path)) {
            Ok(mut file) => {
                file.write_all(content.as_bytes())
                    .map_err(|err| server_error!("writing `{path}`: {err}"))?;
                scaffolded += 1;
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(err) => return Err(server_error!("scaffolding `{path}`: {err}")),
        }
    }

    tracing::info!(scaffolded, "scaffolded the root manifests");
    Ok(())
}

/// The prompts and the reference embedded in the adapter.
pub static PROSE: &[Doc] =
    emery_sdk::prose!["../prose/build.md", "../prose/verify.md", "../prose/references/layout.md",];

#[cfg(target_arch = "wasm32")]
emery_sdk::export_target!(Adapter);
