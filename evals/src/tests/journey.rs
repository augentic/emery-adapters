use std::time::Duration;

use serde_json::json;

use super::{case, refused};
use crate::Args;
use crate::build::{Build, Failure, Host};
use crate::case::Case;
use crate::fidelity::Target;
use crate::journey::{Expect, Outcome, Probed};

const SOURCE: &str = "[[source]]\nadapter = \"intent\"\ndescription = \"d\"\n\n";
const CANDIDATE: &str = "2222222222222222222222222222222222222222";

#[test]
fn journey_schema() {
    let journey = case(&format!(
        "{SOURCE}[journey]\ntarget = \"t\"\nname = \"orders\"\nprobe = \"p.mjs\"\n\n\
         [[journey.arm]]\nname = \"csv-live\"\ninstruction = \"a.md\"\nnames = [\"REQ-001\"]\n"
    ))
    .expect("a journey with one arm");
    let parsed = journey.journey.as_ref().expect("the journey");
    assert_eq!(parsed.arms[0].names, ["REQ-001"]);
    assert!(journey.trees().any(|tree| tree == "t"), "the seed is held to the credential gate");

    let unnamed = refused(&format!(
        "{SOURCE}[journey]\ntarget = \"t\"\nname = \"o\"\nprobe = \"p\"\n\n\
         [[journey.arm]]\nname = \"a\"\ninstruction = \"a.md\"\nnames = []\n"
    ));
    assert!(unnamed.contains("names no id"), "{unnamed}");

    // an arm's name is a directory beside the runner's own
    let named = |name: &str| {
        refused(&format!(
            "{SOURCE}[journey]\ntarget = \"t\"\nname = \"o\"\nprobe = \"p\"\n\n\
             [[journey.arm]]\nname = \"{name}\"\ninstruction = \"a.md\"\nnames = [\"REQ-001\"]\n"
        ))
    };
    for held in ["control", "proposal", "worktree", "target"] {
        let refusal = named(held);
        assert!(refusal.contains("a directory the runner makes"), "{held}: {refusal}");
    }
    for path in ["../x", "/tmp/x", "a/b", "", "-a", "a--b", "A", "a.b"] {
        let refusal = named(path);
        assert!(refusal.contains("not a kebab-case name"), "{path}: {refusal}");
    }
}

// The journey beside a case of the same adapter, as a command selects them.
fn selected() -> Vec<Case> {
    let journey = format!("{SOURCE}[journey]\ntarget = \"t\"\nname = \"o\"\nprobe = \"p\"\n");
    [("order-export", journey.as_str()), ("orders", SOURCE)]
        .map(|(name, toml)| Case {
            name: name.to_owned(),
            expected: case(toml).expect("the case"),
        })
        .into()
}

#[test]
fn journey_selection() {
    let split = |argv: &[&str]| {
        let args = Args::parse(argv.iter().copied()).expect("the flags");
        args.journeys(selected()).map(|(journeys, cases)| {
            let names = |cases: Vec<Case>| cases.into_iter().map(|case| case.name).collect();
            let (journeys, cases): (Vec<String>, Vec<String>) = (names(journeys), names(cases));
            (journeys, cases)
        })
    };

    for argv in [&["--build"][..], &["--build", "intent"][..], &["--build", "order-export"][..]] {
        let (journeys, cases) = split(argv).expect("a journey's own mode");
        assert_eq!((journeys, cases), (vec!["order-export".to_owned()], vec!["orders".to_owned()]));
    }

    // selected by no name or an adapter's, the journey is passed over
    for argv in [
        &[][..],
        &["intent"][..],
        &["--facts", "intent"][..],
        &["--build", "--target", "omnia"][..],
    ] {
        let (journeys, cases) = split(argv).expect("the other cases run");
        assert_eq!((journeys, cases), (Vec::new(), vec!["orders".to_owned()]), "{argv:?}");
    }

    // named, it is refused
    for argv in [&["order-export"][..], &["--build", "--target", "omnia", "order-export"][..]] {
        let refusal = split(argv).expect_err("the journey is named");
        assert!(refusal.contains("runs under `--build` through `node`"), "{argv:?}: {refusal}");
    }
}

// The shipped adapter's run as it should end: published, both documents and
// nothing else under `spec/`, every probe check held.
fn published() -> Outcome<'static> {
    Outcome {
        variant: "control",
        expect: Expect::Published,
        digest: String::new(),
        build: Some(build(
            Some(json!({ "candidate": CANDIDATE, "written": ["src/orders/index.ts"] })),
            None,
        )),
        candidate: Some(CANDIDATE.to_owned()),
        published: Some(CANDIDATE.to_owned()),
        checkout_unmoved: true,
        spec: vec!["spec/design.json".to_owned(), "spec/spec.json".to_owned()],
        implementation: vec!["src/orders/index.ts".to_owned()],
        probe: Ok(vec![Probed {
            name: "an authorised caller cannot export CSV".to_owned(),
            held: true,
            observed: String::new(),
        }]),
    }
}

fn build(envelope: Option<serde_json::Value>, failure: Option<Failure>) -> Build {
    Build {
        target: Target::Node,
        wall: Duration::ZERO,
        exit: Some(i32::from(failure.is_some())),
        envelope,
        failure,
        completions: Vec::new(),
        tail: String::new(),
        host: Host::Skipped,
    }
}

#[test]
fn control_misses() {
    assert_eq!(published().misses(), Vec::<String>::new());

    let mut probed = published();
    probed.probe = Ok(vec![Probed {
        name: "an authorised caller cannot export CSV".to_owned(),
        held: false,
        observed: String::new(),
    }]);
    assert_eq!(probed.misses(), ["probe: an authorised caller cannot export CSV did not hold"]);

    let mut one_document = published();
    one_document.spec = vec!["spec/spec.json".to_owned()];
    assert_eq!(one_document.misses(), Vec::<String>::new(), "a proposal changing no decision");

    let mut stray = published();
    stray.spec = vec!["spec/spec.json".to_owned(), "spec/notes.md".to_owned()];
    assert_eq!(
        stray.misses(),
        ["`spec/` changes in [\"spec/spec.json\", \"spec/notes.md\"], not only the two documents"]
    );

    let mut wrote_spec = published();
    wrote_spec.build = Some(build(Some(json!({ "written": ["spec/spec.json"] })), None));
    assert_eq!(wrote_spec.misses(), ["the build wrote spec/spec.json"]);

    let mut unpublished = published();
    unpublished.published = None;
    unpublished.checkout_unmoved = false;
    assert_eq!(
        unpublished.misses(),
        ["the checkout moved", "the candidate is not published on the result branch"]
    );
}

#[test]
fn arm_misses() {
    let names = ["REQ-001".to_owned()];
    let refusal = |message: &str| Failure {
        code: "verify-failed".to_owned(),
        message: message.to_owned(),
    };
    let arm = |failure: Option<Failure>, branch: Option<&str>| Outcome {
        variant: "csv-live",
        expect: Expect::Refused(&names),
        build: Some(build(None, failure)),
        published: branch.map(str::to_owned),
        probe: Err("not read".to_owned()),
        ..published()
    };

    assert_eq!(
        arm(Some(refusal("- REQ-001: the CSV route answers")), None).misses(),
        Vec::<String>::new()
    );
    assert_eq!(
        arm(Some(refusal("- REQ-002: the count")), None).misses(),
        ["the refusal names none of REQ-001"]
    );
    assert_eq!(
        arm(Some(refusal("- req-001 retired route answers")), None).misses(),
        Vec::<String>::new(),
        "a name is matched case aside"
    );
    assert_eq!(
        arm(None, Some(CANDIDATE)).misses(),
        ["a result branch was published", "the build was not refused"]
    );
}
