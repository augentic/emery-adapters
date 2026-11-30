//! Guest driver exercising a source adapter's `metadata` and `extract` exports.

#![cfg(target_arch = "wasm32")]

use emery_sdk::{Evidence, SourceInput, SourceKind, capability};
use omnia_sdk::command::Response;
use test_programs::{ADAPTER, Arguments, WORKSPACE, check_version, failure, maximal};

const SOURCE: &str = "source";

omnia_sdk::command::export!(scenario);

async fn scenario() -> Response {
    let metadata = capability::metadata(ADAPTER);
    check_version(metadata.emery_version.as_deref());

    let args = Arguments::read();
    match &*args.slices() {
        [] => {
            extract(&workspace()).await;
            extract(&value("Ship the orders API with idempotent retries.")).await;
        }
        ["evidence", inline @ ..] => {
            let input = input_from(inline, "evidence");
            return match capability::extract(ADAPTER, &input).await {
                Ok(evidence) => {
                    Response::success(serde_json::to_vec(&evidence).expect("evidence serialises"))
                }
                Err(error) => failure(error),
            };
        }
        ["refused", expected, inline @ ..] => {
            let input = input_from(inline, "refused <code>");
            let refusal =
                capability::extract(ADAPTER, &input).await.expect_err("extract is refused");
            assert_eq!(
                refusal.code(),
                *expected,
                "extract refused with the wrong class: {}",
                refusal.description()
            );
        }
        ["echoed"] => {
            assert_eq!(metadata.kind, SourceKind::Behaviour, "metadata carries the probe's kind");
            let evidence = extract(&value("")).await;
            assert_eq!(evidence, maximal(), "evidence survives the WIT round-trip intact");
        }
        ["together"] => {
            let input = workspace();
            futures::join!(extract(&input), extract(&input));
        }
        other => {
            panic!(
                "no argument, `evidence [<value>]`, `refused <code> [<value>]`, `echoed`, or \
                 `together`; got {other:?}"
            )
        }
    }
    Response::success(Vec::new())
}

fn input_from(inline: &[&str], usage: &str) -> SourceInput {
    match inline {
        [] => workspace(),
        [text] => value(text),
        more => panic!("`{usage}` takes one inline value at most; got {more:?}"),
    }
}

fn workspace() -> SourceInput {
    SourceInput::workspace(SOURCE, WORKSPACE)
}

fn value(text: &str) -> SourceInput {
    SourceInput::value(SOURCE, text)
}

async fn extract(input: &SourceInput) -> Evidence {
    let evidence = capability::extract(ADAPTER, input)
        .await
        .unwrap_or_else(|err| panic!("extract for `{}` failed: {err}", input.name));
    check_evidence(&evidence);
    evidence
}

fn check_evidence(evidence: &Evidence) {
    assert!(!evidence.claims.is_empty(), "evidence carries no claims");
    let findings = evidence.findings();
    assert!(findings.is_empty(), "claim gate findings:\n{}", findings.join("\n"));
}
