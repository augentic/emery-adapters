//! Extracts claims from recorded passes through a user interface.
//!
//! The source is a workspace holding one or more behaviour recordings, each
//! a JSON file of schema `behaviour-recorder/behaviour@1` as
//! `behaviour-recorder collect behaviour` writes it, or one such recording
//! as an inline value. Every step is digested with the requests it sent and
//! what the screen showed before and after it. A recording within the
//! inline budget is mined in one call, and a larger one in one call per
//! scenario. The `endpoint` claims of the requests and the `type` claims of
//! the response bodies are read from the recordings themselves, in place of
//! any the model answers, and so is a `contract` for each request an
//! operation the model claims sent of its own: its method, path, statuses,
//! and the field names and types of the bodies sent and received, never
//! their values, applying to that operation's requirement. A request
//! repeated whatever the step did is background and no operation's, and so,
//! on a recording of one page, is a read nothing on the screen showed
//! beside one it did. A date or time the screen showed is masked as the
//! moment the pass ran, and no requirement or criterion keeps one. A source
//! holding no recording, or no step that sent a request of its own, is
//! refused.

mod survey;

use emery_sdk::{Context, Doc, Error, Evidence, Metadata, SourceAdapter, SourceKind};

/// The adapter implementation.
pub struct Adapter;

impl SourceAdapter for Adapter {
    fn metadata() -> Metadata {
        Metadata {
            kind: SourceKind::Behaviour,
        }
    }

    async fn extract(ctx: &Context) -> Result<Evidence, Error> {
        let recorded = survey::survey(&ctx.input)?;
        let evidence = emery_sdk::extract(ctx, PROSE, &recorded.survey.seams).await?;
        Ok(recorded.join(evidence))
    }
}

/// The prompt embedded in the adapter.
pub static PROSE: &[Doc] = emery_sdk::prose!["../prose/extract.md"];

#[cfg(target_arch = "wasm32")]
emery_sdk::export_source!(Adapter);
