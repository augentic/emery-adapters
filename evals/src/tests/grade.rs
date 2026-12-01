use serde_json::Value;

use super::{accepted_line, case, cited, criterion, refused, requirement, run_from, spec};
use crate::grade::{absent, behaviours, grade};

// An absent span is graded by `held`, as a behaviour's claims are: a
// requirement half or more within it is a hit, one a line wider than it
// is not, and a span naming no lines is hit by any requirement in its
// file. A criterion anchored within it is no hit, since the figure
// reads what the specification states as requirements.
#[test]
fn absent_hits() {
    let expected = case(
            "[[source]]\nname = \"code\"\nadapter = \"typescript\"\nfixture = \"c\"\n\n\
             [[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
             [[requirement]]\nsource = \"code\"\nstem = \"orders\"\nanchor = \"src/orders.ts#L10-L20\"\ngloss = \"an order is placed\"\n\n\
             [[absent]]\nsource = \"code\"\nanchor = \"src/start.ts#L21-L34\"\ngloss = \"the credentials are loaded before serving\"\n\n\
             [[absent]]\nsource = \"code\"\nanchor = \"src/secrets.ts\"\ngloss = \"the secret retriever\"\n\n\
             [[absent]]\nsource = \"docs\"\nanchor = \"ops.md#L5-L9\"\ngloss = \"the restart procedure\"\n",
        )
        .unwrap();
    let stderr = accepted_line(
        "code",
        &[
            requirement("orders.place", "src/orders.ts#L10-L20"),
            requirement("start.load-credentials", "src/start.ts#L21-L30"),
            requirement("start.serve", "src/start.ts#L1-L60"),
            requirement("start.token", "src/secrets.ts#L8-L12"),
            criterion("start.rotation-interval", "src/start.ts#L25"),
        ]
        .join(","),
    ) + &accepted_line("docs", &requirement("ops.restart", "ops.md#L5-L9"));
    let run = run_from(Some(0), &stderr, None);

    let graded = absent(&expected.absent, &expected, &run);
    assert_eq!(graded.expected, 3);
    assert_eq!(
        graded.hits,
        vec![
            "code:`src/start.ts#L21-L34` — the credentials are loaded before serving \
                 (`start.load-credentials` at `src/start.ts#L21-L30`)",
            "code:`src/secrets.ts` — the secret retriever (`start.token` at \
                 `src/secrets.ts#L8-L12`)",
            "docs:`ops.md#L5-L9` — the restart procedure (`ops.restart` at `ops.md#L5-L9`)",
        ],
        "the whole-file requirement over `start.ts` and the criterion are no hits"
    );
    assert_eq!(grade(&expected, &run).absent, graded);

    let stemmed = refused(
        "[[source]]\nadapter = \"typescript\"\nfixture = \"c\"\n\n\
             [[absent]]\nstem = \"start\"\nanchor = \"src/start.ts\"\ngloss = \"g\"\n",
    );
    assert!(stemmed.contains("names a stem"), "{stemmed}");
    let stranger = refused(
        "[[source]]\nadapter = \"typescript\"\nfixture = \"c\"\n\n\
             [[absent]]\nsource = \"docs\"\nanchor = \"ops.md\"\ngloss = \"g\"\n",
    );
    assert!(stranger.contains("absent `ops.md` names no source of the case"), "{stranger}");
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "behaviour grading scenarios share one consolidated test"
)]
fn behaviour_grading() {
    let expected = case(
            "[[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
             [[source]]\nname = \"code\"\nadapter = \"typescript\"\nfixture = \"c\"\n\n\
             [[behaviour]]\ngloss = \"placing an empty order is refused\"\nstatus = \"agreed\"\n\
             claims = [{ source = \"docs\", anchor = \"orders.md#L12\" }, { source = \"code\", anchor = \"orders.ts#L40-L42\" }]\n\n\
             [[behaviour]]\ngloss = \"cancelling a shipped order is refused\"\nstatus = \"divergence\"\n\
             claims = [{ source = \"docs\", anchor = \"orders.md#L30-L32\" }, { source = \"code\", anchor = \"orders.ts#L67-L71\" }]\n\n\
             [[behaviour]]\ngloss = \"an unknown order is not found\"\n\
             claims = [{ source = \"code\", anchor = \"orders.ts#L59-L65\" }]\n\n\
             [[behaviour]]\ngloss = \"the id is opaque\"\nstatus = \"unknown\"\n\
             claims = [{ source = \"docs\", anchor = \"orders.md#L14\" }]\n",
        )
        .unwrap();
    let requirements = spec(&serde_json::json!([
        // the first behaviour, one requirement citing both sources, agreed
        { "subject": "orders.place", "status": "agreed",
          "sources": [cited("docs", "orders.place", "orders.md#L12"), cited("code", "order-service.place.empty", "orders.ts#L40-L42")] },
        // the second behaviour split across two requirements, the status read off either
        { "subject": "orders.cancel", "status": "divergence",
          "sources": [cited("docs", "orders.cancel", "orders.md#L31"), cited("code", "order-service.cancel.state", "orders.ts#L72-L74")] },
        { "subject": "order-service.cancel", "status": "agreed",
          "sources": [cited("code", "order-service.cancel.shipped", "orders.ts#L67-L71")] },
        // the third and fourth merged into one, a pre-merge on a shared id
        { "subject": "orders.read", "status": "agreed",
          "sources": [cited("docs", "orders.read", "orders.md#L14"), cited("code", "orders.read", "orders.ts#L59-L65")] },
    ]));
    let run = run_from(Some(0), "", Some(requirements));

    let graded = behaviours(&expected.behaviours, &run);
    assert_eq!(graded.met, 4);
    assert_eq!(graded.split.len(), 1, "{:?}", graded.split);
    assert!(graded.split[0].contains("cancelling a shipped order"));
    assert_eq!(graded.wrong.len(), 1, "{:?}", graded.wrong);
    assert!(graded.wrong[0].starts_with("`orders.read` cites"));
    assert!(graded.partial.is_empty(), "{:?}", graded.partial);
    assert_eq!((graded.status_met, graded.status_expected), (2, 3));
    assert_eq!(graded.status_wrong.len(), 1);
    assert!(graded.status_wrong[0].contains("expected `unknown`, got {\"agreed\"}"));
    assert_eq!(graded.premerged, vec!["`orders.read` on `orders.read` from {\"code\", \"docs\"}"]);
    assert_eq!(graded.to_string(), "4/4 ~1 !1");

    let expected = case(
                    "[[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
                     [[source]]\nname = \"code\"\nadapter = \"typescript\"\nfixture = \"c\"\n\n\
                     [[behaviour]]\ngloss = \"both state it\"\n\
                     claims = [{ source = \"docs\", anchor = \"a.md#L1\" }, { source = \"code\", anchor = \"a.ts#L1\" }]\n\n\
                     [[behaviour]]\ngloss = \"neither states it\"\n\
                     claims = [{ source = \"docs\", anchor = \"a.md#L9\" }]\n",
                )
                .unwrap();
    let requirements = spec(&serde_json::json!([
        { "subject": "a", "status": "unknown", "sources": [cited("docs", "a.one", "a.md#L1")] },
    ]));
    let run = run_from(Some(0), "", Some(requirements));

    let graded = behaviours(&expected.behaviours, &run);
    assert_eq!(graded.met, 1);
    assert_eq!(graded.missed.len(), 1);
    assert_eq!(graded.partial.len(), 1, "{:?}", graded.partial);
    assert!(graded.partial[0].ends_with("(uncited code:`a.ts#L1`)"));
    assert_eq!(graded.premerged, Vec::<String>::new());
    assert_eq!(graded.to_string(), "1/2");

    let expected = case(
                    "[[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
                     [[source]]\nname = \"faq\"\nadapter = \"documentation\"\nfixture = \"f\"\nrank = 4\n\n\
                     [[source]]\nname = \"code\"\nadapter = \"typescript\"\nfixture = \"c\"\n\n\
                     [[behaviour]]\ngloss = \"which orders can be cancelled\"\nstatus = \"divergence\"\nloser = \"faq\"\n\
                     claims = [{ source = \"docs\", anchor = \"orders.md#L31-L33\" }, { source = \"faq\", anchor = \"faq.md#L9-L12\" }, { source = \"code\", anchor = \"orders.ts#L67-L74\" }]\n",
                )
                .unwrap();
    let graded = |requirements: Value| {
        behaviours(&expected.behaviours, &run_from(Some(0), "", Some(spec(&requirements))))
    };
    let losing = |sources: &[&str]| -> Value {
        sources.iter().map(|source| serde_json::json!({ "sources": [source] })).collect()
    };
    let docs = cited("docs", "orders.cancel", "orders.md#L31");
    let faq = cited("faq", "orders.cancellation", "faq.md#L9-L10");
    let code = cited("code", "order-service.cancel", "orders.ts#L72-L74");

    // the code the loser, the FAQ's claim apart: the key never decided it
    let apart = graded(serde_json::json!([
        { "subject": "orders.cancel", "status": "divergence", "losers": losing(&["code"]),
          "sources": [docs, code] },
        { "subject": "orders.cancellation", "status": "unknown", "losers": [], "sources": [faq] },
    ]));
    assert_eq!((apart.status_met, apart.status_expected), (0, 1));
    assert_eq!(apart.status_wrong.len(), 1);
    assert!(
        apart.status_wrong[0].ends_with(
            "(expected `divergence losing faq`, got {\"divergence losing code\", \"unknown\"})"
        ),
        "{}",
        apart.status_wrong[0]
    );

    // the FAQ the loser beside another: the key decided it
    let ranked = graded(serde_json::json!([
        { "subject": "orders.cancel", "status": "divergence", "losers": losing(&["code", "faq"]),
          "sources": [docs, faq, code] },
    ]));
    assert_eq!((ranked.status_met, ranked.status_expected), (1, 1));
    assert!(ranked.status_wrong.is_empty(), "{:?}", ranked.status_wrong);

    // a source losing twice is named once
    let twice = graded(serde_json::json!([
        { "subject": "orders.cancel", "status": "conflict", "losers": losing(&["code", "docs", "code"]),
          "sources": [docs, faq, code] },
    ]));
    assert!(
        twice.status_wrong[0].ends_with("got {\"conflict losing code, docs\"})"),
        "{}",
        twice.status_wrong[0]
    );

    // the FAQ's claim grouped in and the code still the one loser
    let unturned = graded(serde_json::json!([
        { "subject": "orders.cancel", "status": "divergence", "losers": losing(&["code"]),
          "sources": [docs, faq] },
    ]));
    assert_eq!((unturned.status_met, unturned.status_expected), (0, 1));

    let expected = case(
                    "[[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
                     [[source]]\nname = \"code\"\nadapter = \"typescript\"\nfixture = \"c\"\n\n\
                     [[behaviour]]\ngloss = \"an order with no line items is refused\"\n\
                     claims = [{ source = \"code\", anchor = \"orders.ts#L40-L42\" }]\n\n\
                     [[behaviour]]\ngloss = \"a line quantity below one is refused\"\n\
                     claims = [{ source = \"code\", anchor = \"orders.ts#L43-L45\" }]\n\n\
                     [[behaviour]]\ngloss = \"a valid order is stored pending and answered\"\n\
                     claims = [{ source = \"docs\", anchor = \"orders.md#L10-L13\" }, { source = \"code\", anchor = \"orders.ts#L46-L56\" }]\n\n\
                     [[behaviour]]\ngloss = \"an order is in exactly one of four states\"\n\
                     claims = [{ source = \"docs\", anchor = \"orders.md#L21\" }]\n\n\
                     [[behaviour]]\ngloss = \"the id is opaque\"\n\
                     claims = [{ source = \"docs\", anchor = \"orders.md#L17\" }]\n",
                )
                .unwrap();
    let requirements = spec(&serde_json::json!([
        // the happy path cited over the whole method, validation and all
        { "subject": "orders.place", "status": "agreed",
          "sources": [cited("docs", "orders.place", "orders.md#L10-L13"), cited("code", "order-service.place.create-pending-order", "orders.ts#L39-L57")] },
        { "subject": "order-service.place.empty", "status": "unknown",
          "sources": [cited("code", "order-service.place.empty", "orders.ts#L40-L42")] },
        { "subject": "order-service.place.quantity", "status": "unknown",
          "sources": [cited("code", "order-service.place.quantity", "orders.ts#L43-L45")] },
        // the sentence runs onto a second line the expected anchor leaves out
        { "subject": "orders.state", "status": "unknown",
          "sources": [cited("docs", "orders.state", "orders.md#L21-L22")] },
        // three asides cited as one, the behaviour one line of the three
        { "subject": "orders.place.asides", "status": "unknown",
          "sources": [cited("docs", "orders.place.asides", "orders.md#L15-L17")] },
    ]));
    let run = run_from(Some(0), "", Some(requirements));

    let graded = behaviours(&expected.behaviours, &run);
    assert_eq!(graded.met, 4);
    assert_eq!(graded.missed.len(), 1, "{:?}", graded.missed);
    assert!(graded.missed[0].contains("the id is opaque"));
    assert!(graded.split.is_empty(), "{:?}", graded.split);
    assert!(graded.wrong.is_empty(), "{:?}", graded.wrong);
    assert!(graded.partial.is_empty(), "{:?}", graded.partial);
    assert_eq!(graded.to_string(), "4/5");
}

// The model may state a behaviour as a criterion of the rule it qualifies
// rather than as a rule of its own; the grader reads it under the
// requirement citing the criterion's parent id, and under no other.
#[test]
fn behaviour_criteria() {
    let expected = case(
        "[[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
             [[source]]\nname = \"code\"\nadapter = \"typescript\"\nfixture = \"c\"\n\n\
             [[behaviour]]\ngloss = \"the id is opaque\"\n\
             claims = [{ source = \"docs\", anchor = \"orders.md#L14\" }]\n\n\
             [[behaviour]]\ngloss = \"a quantity below one is refused\"\n\
             claims = [{ source = \"docs\", anchor = \"orders.md#L13\" }]\n",
    )
    .unwrap();
    let stderr = accepted_line(
        "docs",
        &[
            requirement("orders.place", "orders.md#L10-L12"),
            criterion("orders.place.opaque-id", "orders.md#L14"),
            criterion("orders.state.quantity", "orders.md#L13"),
        ]
        .join(","),
    );
    let requirements = spec(&serde_json::json!([
        { "subject": "orders.place", "status": "agreed",
          "sources": [cited("docs", "orders.place", "orders.md#L10-L12")] },
    ]));
    let run = run_from(Some(0), &stderr, Some(requirements));

    let graded = behaviours(&expected.behaviours, &run);
    assert_eq!(graded.met, 1);
    assert_eq!(graded.missed.len(), 1, "{:?}", graded.missed);
    assert!(graded.missed[0].contains("a quantity below one"));
    assert_eq!(graded.by_criterion.len(), 1, "{:?}", graded.by_criterion);
    assert!(
        graded.by_criterion[0].ends_with("(`orders.place.opaque-id` under `orders.place`)"),
        "{:?}",
        graded.by_criterion
    );
    assert!(graded.partial.is_empty(), "{:?}", graded.partial);
    assert!(graded.split.is_empty(), "{:?}", graded.split);
    assert_eq!(graded.to_string(), "1/2");

    let expected = case(
                    "[[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
                     [[source]]\nname = \"code\"\nadapter = \"typescript\"\nfixture = \"c\"\n\n\
                     [[behaviour]]\ngloss = \"a valid order is placed\"\n\
                     claims = [{ source = \"docs\", anchor = \"orders.md#L10-L12\" }]\n\n\
                     [[behaviour]]\ngloss = \"an empty order is refused\"\nstatus = \"unknown\"\n\
                     claims = [{ source = \"docs\", anchor = \"orders.md#L13\" }, { source = \"code\", anchor = \"orders.ts#L40-L42\" }]\n",
                )
                .unwrap();
    let stderr =
        accepted_line(
            "docs",
            &[
                requirement("orders.place", "orders.md#L10-L12"),
                criterion("orders.place.empty", "orders.md#L13"),
            ]
            .join(","),
        ) + &accepted_line("code", &requirement("order-service.place.empty", "orders.ts#L40-L42"));
    let requirements = spec(&serde_json::json!([
        { "subject": "orders.place", "status": "agreed",
          "sources": [cited("docs", "orders.place", "orders.md#L10-L12")] },
        { "subject": "order-service.place.empty", "status": "unknown",
          "sources": [cited("code", "order-service.place.empty", "orders.ts#L40-L42")] },
    ]));
    let run = run_from(Some(0), &stderr, Some(requirements));

    let graded = behaviours(&expected.behaviours, &run);
    assert_eq!(graded.met, 2);
    assert!(graded.split.is_empty(), "{:?}", graded.split);
    assert!(graded.wrong.is_empty(), "{:?}", graded.wrong);
    assert!(graded.by_criterion.is_empty(), "{:?}", graded.by_criterion);
    assert!(graded.partial.is_empty(), "{:?}", graded.partial);
    assert_eq!(graded.across.len(), 1, "{:?}", graded.across);
    assert!(
        graded.across[0].ends_with(
            "(`orders.place.empty` under `orders.place`; cited by [\"order-service.place.empty\"])"
        ),
        "{:?}",
        graded.across
    );
    assert_eq!((graded.status_met, graded.status_expected), (1, 1));
    assert_eq!(graded.to_string(), "2/2");
}
