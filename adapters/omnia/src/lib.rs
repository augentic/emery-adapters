//! Builds a proposal's assignment into an Omnia guest in Rust, and verifies the built tree.
//!
//! Initialises the repository with the guest template of [`omnia_template`]
//! and gives each stem a member crate whose handlers the root component
//! merges. Before the build turn it lays the skeleton of each requirement the
//! tree's code does not hold yet, then holds the tree to the layout's rules.
//! A build of `start` requirements alone, with no route a contract fixes and
//! no stem to own them, gets one test per scenario in the root package's
//! `tests/start.rs` instead, run over the root package's own compiled
//! component and kept by later builds.
//! It asks for corrections when a build requires an unrequested caller
//! header or replaces a fixed upstream address with a required setting.
//! The build runs `cargo clippy`, `cargo test`, and the `wasm32-wasip3`
//! check. The verification runs them itself, decides each scenario its test
//! shows, and replays each recorded example over the built guest in a fresh
//! runtime that reaches no network, answering the guest's upstream requests
//! with the example's recorded replies alone; a model reads only what code
//! cannot decide, such as a test's assertions against a contract. A replay
//! that cannot run is reported skipped with its reason, and one whose guest
//! sends a request no reply records is skipped naming that request.

mod layout;
mod scaffold;
mod syntax;
mod tree;
mod verify;

use std::path::Path;

use emery_sdk::target::{
    self, BuildContext, Grant, Metadata, Outcome, Report, TargetAdapter, Task,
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
                Grant::new().env([("CARGO_INCREMENTAL", "0"), ("CARGO_PROFILE_DEV_DEBUG", "0")]),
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
            Task::Verify(ctx) => verify::verify(&ctx).await.map(Outcome::Verified),
        }
    }
}

async fn build(ctx: BuildContext) -> Result<Report, Error> {
    let root = Path::new(&ctx.workspace);
    let work = Work::of(&ctx.assignment, root)?;
    let plan = Scaffold::plan(&work, root)?;
    let standing = Tree::read(root)?.inputs();
    let scaffold = plan.write(root)?;
    tracing::info!(scaffolded = scaffold.written().len(), "scaffolded the build's skeleton");
    let ctx = ctx.with_scaffold(scaffold.prepare(PROSE));
    target::build(&ctx, PROSE, |report| {
        Tree::read(Path::new(&ctx.workspace))?.check_build(
            &scaffold,
            report,
            &standing,
            &ctx.assignment.specification,
        )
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
