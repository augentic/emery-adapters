//! Builds each slice of a plan into an Omnia guest in Rust, and verifies the integrated tree.
//!
//! Initialises the repository with the guest template of [`omnia_template`],
//! scaffolds each slice into its stem's member crate whose handlers the root
//! component merges, holds the tree to the layout's rules before accepting a
//! report or verdict, and runs `cargo clippy`, `cargo test`, and the
//! `wasm32-wasip3` check at each slice and wave.

mod layout;
mod scaffold;
mod syntax;
mod tree;

use std::path::Path;

use emery_sdk::target::{self, Grant, MergeRule, Metadata, Outcome, Report, TargetAdapter, Task};
use emery_sdk::{Error, tracing};

use self::scaffold::Scaffold;
use self::tree::Tree;

/// The adapter implementation.
pub struct Adapter;

impl TargetAdapter for Adapter {
    fn metadata() -> Metadata {
        Metadata {
            rules: vec![
                MergeRule::ours("Cargo.lock"),
                MergeRule::union("Cargo.toml"),
                MergeRule::union("src/lib.rs"),
                MergeRule::union("crates/common/src/topic.rs"),
                MergeRule::union("crates/*/Cargo.toml"),
                MergeRule::union("crates/*/src/lib.rs"),
            ],
            grants: vec![
                Grant::new().egress(["index.crates.io", "static.crates.io", "github.com"]),
                Grant::new()
                    .read(["~/.rustup", "~/.cargo/bin"])
                    .env([("RUSTUP_HOME", "~/.rustup")]),
            ],
            budget: Some(12),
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
            Task::Build(ctx) => {
                let plan = Scaffold::plan(&ctx.slice, Path::new(&ctx.workspace))?;
                if plan.is_empty() {
                    tracing::info!(
                        slice = ctx.slice.id,
                        "every requirement is `start`'s and none carries a route; no turn"
                    );
                    return Ok(Outcome::Built(Report {
                        covered: Vec::new(),
                        written: Vec::new(),
                    }));
                }
                let scaffold = plan.write(Path::new(&ctx.workspace))?;
                tracing::info!(
                    scaffolded = scaffold.written().len(),
                    "scaffolded the slice's skeleton"
                );
                let ctx = ctx.with_scaffold(scaffold.prepare(PROSE));
                let root = Path::new(&ctx.workspace);
                target::build(&ctx, PROSE, |report| {
                    Tree::read(root)?.check_build(&scaffold, report)
                })
                .await
                .map(Outcome::Built)
            }
            Task::Verify(ctx) => {
                let root = Path::new(&ctx.workspace);
                target::verify(&ctx, PROSE, |_| Tree::read(root)?.check_verify())
                    .await
                    .map(Outcome::Verified)
            }
        }
    }
}

/// The prompts and the references embedded in the adapter.
pub static PROSE: &[emery_sdk::Doc] = emery_sdk::prose![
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
