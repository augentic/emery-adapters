//! Probe adapter mining two seams concurrently.

#![cfg(target_arch = "wasm32")]

use emery_sdk::{Context, Doc, Error, Evidence, Metadata, Seam, SourceAdapter, SourceKind};

const PROSE: &[Doc] = &[Doc {
    path: "extract.md",
    body: "SYSTEM",
}];

struct Adapter;

impl SourceAdapter for Adapter {
    fn metadata() -> Metadata {
        Metadata {
            kind: SourceKind::Documentation,
        }
    }

    async fn extract(ctx: &Context) -> Result<Evidence, Error> {
        let seams = [
            Seam::note("The first half of the source."),
            Seam::note("The second half of the source."),
        ];
        emery_sdk::extract(ctx, PROSE, &seams).await
    }
}

emery_sdk::export_source!(Adapter);
