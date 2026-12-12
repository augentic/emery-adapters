mod build;
mod case;
mod fidelity;
mod grade;
mod journey;
mod reference;
mod run;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::build::{Build, Host, failure};
use crate::case::Expected;
use crate::fidelity::Target;
use crate::run::{Run, accepted, completions, surveyed, unreached};
use crate::{Args, BUILD_RUNG, LADDER, Rung, tag};

const RUNG: Rung = Rung {
    timeout: 600,
    inactivity: 120,
};

// A run read from the lines the runner parses, as the backend and the
// SDK log them, with the specification `show` would answer.
fn run_from(exit: Option<i32>, stderr: &str, spec: Option<Value>) -> Run {
    Run {
        n: 1,
        rung: RUNG,
        wall: Duration::ZERO,
        exit,
        tail: String::new(),
        failure: failure(stderr),
        changes: Vec::new(),
        evidence: accepted(stderr),
        completions: completions(stderr),
        surveyed: surveyed(stderr),
        unreached: unreached(stderr),
        spec,
        design: None,
        dead: None,
        build: None,
    }
}

fn completion(label: &str, outcome: &str) -> String {
    timed(label, outcome, 10)
}

fn timed(label: &str, outcome: &str, duration_ms: u64) -> String {
    format!(
        "INFO complete{{n=1 model=\"m\" format=schema label=\"{label}\"}}: \
             omnia_cursor::model::observe: completion outcome=\"{outcome}\" attempts=1 \
             duration_ms={duration_ms} input_tokens=5 cache_read_tokens=0 output_tokens=2 \
             reasoning_tokens=0\n"
    )
}

// A build read from its log and envelope, as `build` reads them.
fn build_from(exit: i32, stdout: &str, stderr: &str) -> Build {
    Build {
        target: Target::Node,
        wall: Duration::ZERO,
        exit: Some(exit),
        envelope: serde_json::from_str(stdout).ok(),
        failure: failure(stderr),
        completions: completions(stderr),
        tail: String::new(),
        host: Host::Skipped,
    }
}
fn accepted_line(source: &str, claims: &str) -> String {
    format!("TRACE emery_sdk: accepted source={source} seam=0 evidence={{\"claims\":[{claims}]}}\n")
}

fn requirement(id: &str, path: &str) -> String {
    format!("{{\"kind\":\"requirement\",\"id\":\"{id}\",\"path\":\"{path}\",\"statement\":\"s\"}}")
}

fn criterion(id: &str, path: &str) -> String {
    format!("{{\"kind\":\"criterion\",\"id\":\"{id}\",\"path\":\"{path}\",\"criterion\":\"c\"}}")
}

fn case(toml: &str) -> Result<Expected, String> {
    let expected: Expected = toml::from_str(toml).map_err(|error| error.to_string())?;
    expected.check()?;
    Ok(expected)
}

// The error a case's text is refused with.
fn refused(toml: &str) -> String {
    match case(toml) {
        Ok(_) => panic!("the case parsed: {toml}"),
        Err(error) => error,
    }
}

#[test]
fn ladder_rungs() {
    let ladder: Vec<Rung> = LADDER
        .split(',')
        .map(|rung| Rung::parse(rung, "EVAL_LADDER"))
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(ladder.len(), 3);
    assert_eq!(ladder[1].to_string(), "1200/240");
    assert_eq!(Rung::parse(BUILD_RUNG, "EVAL_BUILD_RUNG").unwrap(), ladder[1]);
    assert!(Rung::parse("1200", "EVAL_LADDER").unwrap_err().starts_with("EVAL_LADDER:"));
    assert!(Rung::parse("a/b", "EVAL_BUILD_RUNG").unwrap_err().starts_with("EVAL_BUILD_RUNG:"));

    assert_eq!(tag(2, 0, RUNG), "run-2");

    let rung = Rung {
        timeout: 1200,
        inactivity: 240,
    };
    let tag = tag(1, 1, rung);
    assert_eq!(tag, "run-1@1200-240");
    assert!(!tag.contains('/'), "a tag names files beneath the case");
}

#[test]
fn cli_args() {
    let args = Args::parse(["--oracle", "card", "train"]).unwrap();
    assert_eq!(args.oracle.as_deref(), Some("card"));
    assert!(args.filter.contains("train"));
    assert!(!args.build, "the oracle builds nothing");
    assert_eq!(args.target, Target::default(), "every run proposes for a target");
    for argv in [
        &["--oracle", "card"][..],
        &["--oracle", "card", "--build", "train"][..],
        &["--oracle", "card", "--facts", "train"][..],
        &["--oracle", "card", "--target", "node", "train"][..],
        &["--oracle"][..],
    ] {
        assert!(Args::parse(argv.iter().copied()).is_err(), "{argv:?}");
    }
    let omnia = Args::parse(["--oracle", "card", "--target", "omnia", "train"]);
    assert!(omnia.is_ok(), "the oracle reads an omnia build");

    let build = Args::parse(["--build", "--target", "node", "express-orders"]).unwrap();
    assert!(build.build);
    assert_eq!(build.target, Target::Node);
    assert_eq!(build.filter, BTreeSet::from(["express-orders".to_owned()]));
    for argv in [
        &["--target", "omnia", "express-orders"][..],
        &["--facts", "--build", "express-orders"][..],
        &["--facts"][..],
        &["--build", "--target"][..],
        &["--build", "--target", "python", "express-orders"][..],
    ] {
        assert!(Args::parse(argv.iter().copied()).is_err(), "{argv:?}");
    }
}

// A scratch tree of the test's own under the host's temp dir, written from
// `(path, text)` pairs and removed first where an earlier run left it.
#[expect(
    clippy::disallowed_methods,
    reason = "a unit test writes its tree under the host's temp dir"
)]
fn scratch(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("emery-evals-{name}-{}", std::process::id()));
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    root
}

fn spec(requirements: &Value) -> Value {
    serde_json::json!({ "requirements": requirements })
}

fn cited(source: &str, claim: &str, path: &str) -> Value {
    serde_json::json!({ "source": source, "claim": claim, "path": path })
}
