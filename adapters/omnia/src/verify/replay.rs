//! Replays each recorded example over the built guest: the adapter's driver,
//! written beneath the tree's ignored `target/`, boots the component in a
//! fresh process per example through the confined toolchain and reports
//! what followed.

use std::path::Path;
use std::time::Duration;

use emery_sdk::serde_json::{self, Value, json};
use emery_sdk::spec::{Example, Observed};
use emery_sdk::target::{Decided, VerifyContext};
use emery_sdk::{Standing, make_dirs, standing, tracing, write_whole};

use super::{Ran, STEP};

// Where the driver is written and built, beneath the target directory the
// tree's `.gitignore` keeps out.
const DRIVER: &str = "target/emery-replay";
const MAIN: &str = include_str!("../../replay/main.rs");
const MANIFEST: &str = include_str!("../../replay/manifest.toml");

// How long one replay may run, its driver already built.
const REPLAY: Duration = Duration::from_mins(5);

// The command a replay the driver never ran is reported under.
const NOT_RUN: &str = "not replayed";

// Adds to `decided` what each replay the assignment needs observed, or why
// it could not run: `guest` is the built component, or why there is none.
pub async fn replay(
    ctx: &VerifyContext, root: &Path, guest: Result<&str, String>, decided: Decided,
) -> Decided {
    let replays = ctx.replays();
    if replays.is_empty() {
        return decided;
    }
    let driver = match guest {
        Ok(wasm) => prepare(ctx, root).await.map(|()| wasm),
        Err(why) => Err(format!("the guest is not built, so no replay runs: {why}")),
    };
    let mut decided = decided;
    for replay in replays {
        let id = replay.contract.id.as_str();
        decided = match &driver {
            Err(why) => decided.skipped(id, NOT_RUN, why),
            Ok(wasm) => {
                let (command, observed) = observe(ctx, root, id, wasm, &replay.example).await;
                match observed {
                    Ok(observed) => decided.observed(id, command, observed),
                    Err(why) => decided.skipped(id, command, why),
                }
            }
        };
    }
    decided
}

// Writes the driver beside a copy of the tree's `Cargo.lock` and builds it.
async fn prepare(ctx: &VerifyContext, root: &Path) -> Result<(), String> {
    let lock = match standing(root, "Cargo.lock") {
        Ok(Standing::File) => Some(
            std::fs::read(root.join("Cargo.lock"))
                .map_err(|error| format!("reading `Cargo.lock`: {error}"))?,
        ),
        _ => None,
    };
    make_dirs(root, DRIVER).map_err(|error| format!("making `{DRIVER}`: {error}"))?;
    let files = [
        ("Cargo.toml", Some(MANIFEST.as_bytes())),
        ("main.rs", Some(MAIN.as_bytes())),
        ("Cargo.lock", lock.as_deref()),
    ];
    for (name, bytes) in files {
        let Some(bytes) = bytes else { continue };
        let path = format!("{DRIVER}/{name}");
        let held =
            standing(root, &path).map_err(|refused| format!("writing `{path}`: {refused}"))?;
        write_whole(root, &path, held, bytes)
            .map_err(|error| format!("writing `{path}`: {error}"))?;
    }
    let manifest = format!("{DRIVER}/Cargo.toml");
    let built = Ran::of(
        ctx,
        &["cargo", "build", "--quiet", "--manifest-path", &manifest, "--target-dir", "target"],
        STEP,
    )
    .await;
    built.keep(root, "replay-driver");
    if built.passed() {
        Ok(())
    } else {
        Err(format!("the replay driver did not build, so no replay runs: {}", built.output()))
    }
}

// Runs the driver over `example`'s state and stimulus, and the records and
// messages it names, never what must follow: the command, then what
// followed or why the replay could not run. The run's transcript, which
// names each upstream request the guest sent, is kept as `replay-<id>`.
async fn observe(
    ctx: &VerifyContext, root: &Path, id: &str, wasm: &str, example: &Example,
) -> (String, Result<Observed, String>) {
    let read: Vec<_> = example
        .then
        .records
        .iter()
        .map(|record| json!({ "store": record.store, "key": record.key }))
        .collect();
    let stimulus = json!({
        "given": example.given,
        "when": example.when,
        "read": read,
        "messages": example.then.messages.is_some(),
    })
    .to_string();
    let manifest = format!("{DRIVER}/Cargo.toml");
    let ran = Ran::of(
        ctx,
        &[
            "cargo",
            "run",
            "--quiet",
            "--manifest-path",
            &manifest,
            "--target-dir",
            "target",
            "--",
            wasm,
            &stimulus,
        ],
        REPLAY,
    )
    .await;
    ran.keep(root, &format!("replay-{id}"));
    let answer = answered(&ran, example);
    tracing::info!(command = %ran.command, observed = answer.is_ok(), "replayed an example");
    (ran.command, answer)
}

// What the driver's run answered, or why it answered nothing usable.
fn answered(ran: &Ran, example: &Example) -> Result<Observed, String> {
    if !ran.passed() {
        return Err(format!("the replay did not run: {}", ran.output()));
    }
    if ran.truncated() {
        return Err("the replay's output was cut, so what followed is unknown".to_owned());
    }
    // the driver's one line: `{"observed": ..}` or `{"unavailable": ".."}`
    let line = ran.stdout().lines().rev().find(|line| !line.trim().is_empty()).unwrap_or_default();
    let refused = |why: String| format!("the replay answered no observation ({why}): {line}");
    let Ok(Value::Object(mut answer)) = serde_json::from_str::<Value>(line) else {
        return Err(refused("no JSON object".to_owned()));
    };
    match (answer.remove("observed"), answer.remove("unavailable"), answer.is_empty()) {
        (Some(observed), None, true) => {
            let observed = single_headers(observed, example)?;
            serde_json::from_value(observed).map_err(|error| refused(error.to_string()))
        }
        (None, Some(Value::String(why)), true) => Err(why),
        _ => Err(refused("neither one observation nor one reason".to_owned())),
    }
}

// The observation without its `repeated-headers`: the names of headers that
// came back more than once and so have no one value to compare. A repeated
// header the example names leaves the replay unobserved; one it does not
// name is no part of what it judges.
fn single_headers(mut observed: Value, example: &Example) -> Result<Value, String> {
    let Some(response) = observed.get_mut("response").and_then(Value::as_object_mut) else {
        return Ok(observed);
    };
    let Some(repeated) = response.remove("repeated-headers") else {
        return Ok(observed);
    };
    let Value::Array(repeated) = repeated else {
        return Err(format!("the replay answered repeated headers that are no list: {repeated}"));
    };
    let named = example.then.response.as_ref().map(|response| &response.headers);
    for name in &repeated {
        let Value::String(name) = name else {
            return Err(format!("the replay answered a repeated header that is no name: {name}"));
        };
        if named.is_some_and(|named| named.keys().any(|held| held.eq_ignore_ascii_case(name))) {
            return Err(format!(
                "the response sent the `{name}` header more than once, so it has no one value \
                 to compare with the example's"
            ));
        }
    }
    Ok(observed)
}
