//! Builds a proposal's assignment as a React and MUI single-page app, and verifies the built tree.
//!
//! Initialises the repository with the root manifests and their lock, the
//! page entry, and the shell that runs every screen over an in-memory fake of
//! the server, and builds into that tree with one directory per stem under
//! `src/`. The build runs `npm install`, `tsc --noEmit`, and `npm test`; at
//! the verification a model reruns them, one check per ordinary obligation.
//! Each recorded example's replay is reported skipped, so a build that
//! requires one cannot pass. Both refuse a tree that lacks a test for a
//! scenario they answer for, a screen that leaves out a text such a scenario
//! quotes, or the entry a person starts the app through.

mod check;

use std::fs::{self, OpenOptions};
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
    ("package-lock.json", include_str!("../seed/package-lock.json")),
    ("tsconfig.json", include_str!("../seed/tsconfig.json")),
    ("vite.config.ts", include_str!("../seed/vite.config.ts")),
    ("index.html", include_str!("../seed/index.html")),
    ("src/main.tsx", include_str!("../seed/src/main.tsx")),
    ("src/shell/App.tsx", include_str!("../seed/src/shell/App.tsx")),
    ("src/shell/api.ts", include_str!("../seed/src/shell/api.ts")),
    ("src/shell/modules.ts", include_str!("../seed/src/shell/modules.ts")),
    ("test/setup.ts", include_str!("../seed/test/setup.ts")),
    ("test/render.tsx", include_str!("../seed/test/render.tsx")),
];

fn init(root: &str) -> Result<(), Error> {
    let root = Path::new(root);
    let mut scaffolded = 0;

    for (path, content) in FILES {
        let target = root.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| server_error!("creating the directory of `{path}`: {err}"))?;
        }
        match OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(mut file) => {
                file.write_all(content.as_bytes())
                    .map_err(|err| server_error!("writing `{path}`: {err}"))?;
                scaffolded += 1;
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(err) => return Err(server_error!("scaffolding `{path}`: {err}")),
        }
    }

    tracing::info!(scaffolded, "scaffolded the root manifests and the shell");
    Ok(())
}

/// The prompts and the reference embedded in the adapter.
pub static PROSE: &[Doc] =
    emery_sdk::prose!["../prose/build.md", "../prose/verify.md", "../prose/references/layout.md",];

#[cfg(target_arch = "wasm32")]
emery_sdk::export_target!(Adapter);
