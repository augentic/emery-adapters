//! Builds a proposal's assignment into an Omnia guest in Rust, and verifies the built tree.
//!
//! Initialises the repository with the guest template of [`omnia_template`]
//! and gives each stem a member crate whose handlers the root component
//! merges. Before the build turn it lays the skeleton of each requirement the
//! tree's code does not hold yet, then holds the tree to the layout's rules.
//! The build runs `cargo clippy`, `cargo test`, and the `wasm32-wasip3`
//! check; at the verification a model reruns them, one check per ordinary
//! obligation. Each recorded example's replay is reported skipped, so a
//! build that requires one cannot pass.

mod layout;
mod scaffold;
mod syntax;
mod tree;

use std::path::Path;

use emery_sdk::target::{
    self, BuildContext, Decided, Grant, Metadata, Outcome, Report, TargetAdapter, Task,
};
use emery_sdk::{Doc, Error, tracing};

use self::scaffold::{Scaffold, Work};
use self::tree::Tree;

/// The adapter implementation.
pub struct Adapter;

impl TargetAdapter for Adapter {
    fn metadata() -> Metadata {
        Metadata {
            grants: vec![
                Grant::new().egress(["index.crates.io", "static.crates.io", "github.com"]),
                Grant::new()
                    .read(["~/.rustup", "~/.cargo/bin"])
                    .env([("RUSTUP_HOME", "~/.rustup")]),
            ],
        }
    }

    async fn run(task: Task) -> Result<Outcome, Error> {
        match task {
            Task::Init(ctx) => {
                let scaffolded = omnia_template::scaffold(Path::new(&ctx.workspace))
                    .map_err(|err| layout::refusal(&err))?;
                tracing::info!(scaffolded = scaffolded.len(), "scaffolded the guest template");
                Ok(Outcome::Initialised)
            }
            Task::Build(ctx) => build(ctx).await.map(Outcome::Built),
            Task::Verify(ctx) => {
                let root = Path::new(&ctx.workspace);
                target::verify(&ctx, PROSE, Decided::new(), |_| Tree::read(root)?.check_verify())
                    .await
                    .map(Outcome::Verified)
            }
        }
    }
}

async fn build(ctx: BuildContext) -> Result<Report, Error> {
    let root = Path::new(&ctx.workspace);
    let work = Work::of(&ctx.assignment, root)?;
    let scaffold = Scaffold::plan(&work, root)?.write(root)?;
    tracing::info!(scaffolded = scaffold.written().len(), "scaffolded the build's skeleton");
    let ctx = ctx.with_scaffold(scaffold.prepare(PROSE));
    target::build(&ctx, PROSE, |report| {
        Tree::read(Path::new(&ctx.workspace))?.check_build(&scaffold, report)
    })
    .await
}

/// The prompts and the references embedded in the adapter.
pub static PROSE: &[Doc] = emery_sdk::prose![
    "../prose/build.md",
    "../prose/verify.md",
    "../prose/references/layout.md",
    "../prose/references/handlers.md",
    "../prose/references/omnia-api.md",
    "../prose/references/testing.md",
    "../prose/references/guardrails.md",
    "../prose/references/translation.md",
];

#[cfg(target_arch = "wasm32")]
emery_sdk::export_target!(Adapter);
