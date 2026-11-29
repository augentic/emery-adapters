//! Guest driver exercising a source adapter's `metadata` and `extract` exports.

#![cfg(target_arch = "wasm32")]

use emery_sdk::{Evidence, SourceInput, SourceKind, capability};
use omnia_sdk::command::{Failure, Format, Response};
use test_programs::{ADAPTER, WORKSPACE, arguments, check_version, maximal};

const SOURCE: &str = "source";

omnia_sdk::command::export!(scenario);

async fn scenario() -> Response {
    let metadata = capability::metadata(ADAPTER);
    check_version(metadata.emery_version.as_deref());

    let args = arguments();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => {
            extract(&workspace()).await;
            extract(&value("Ship the orders API with idempotent retries.")).await;
            Response::success(Vec::new())
        }
        ["evidence", inline @ ..] => {
            let input = input_from(inline, "evidence");
            match capability::extract(ADAPTER, &input).await {
                Ok(evidence) => {
                    Response::success(serde_json::to_vec(&evidence).expect("evidence serialises"))
                }
                Err(error) => {
                    let failure = Failure::from(error);
                    Response::failure(Format::Json.encode(&failure).bytes, failure.exit_code())
                }
            }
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
            Response::success(Vec::new())
        }
        ["echoed"] => {
            assert_eq!(metadata.kind, SourceKind::Behaviour, "metadata carries the probe's kind");
            let evidence = extract(&value("")).await;
            assert_eq!(evidence, maximal(), "evidence survives the WIT round-trip intact");
            Response::success(Vec::new())
        }
        ["together"] => {
            let input = workspace();
            futures::join!(extract(&input), extract(&input));
            Response::success(Vec::new())
        }
        other => {
            panic!(
                "no argument, `evidence [<value>]`, `refused <code> [<value>]`, `echoed`, or \
                 `together`; got {other:?}"
            )
        }
    }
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
