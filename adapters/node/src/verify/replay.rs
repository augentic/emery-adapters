//! Replays each recorded example over the application the tree's modules
//! wire: the adapter's driver, written beneath the tree's ignored
//! `node_modules/`, serves it on loopback in a fresh process per example
//! through the confined toolchain and reports what came back.

use std::path::Path;
use std::time::Duration;

use emery_sdk::serde_json::{self, Value, json};
use emery_sdk::spec::{Example, Observed, When};
use emery_sdk::target::{Decided, VerifyContext};
use emery_sdk::{make_dirs, standing, tracing, write_whole};

use super::{Ran, holds};

const DRIVER: &str = "node_modules/.emery-replay";
const SCRIPT: &str = "node_modules/.emery-replay/replay.mjs";
const REPLAY_MJS: &str = include_str!("../../replay/replay.mjs");

// How long one replay may run.
const REPLAY: Duration = Duration::from_mins(2);

// The command a replay the driver never ran is reported under.
const NOT_RUN: &str = "not replayed";

// Adds to `decided` what each replay the assignment needs observed, or why
// it could not run: `blocking` is the step that left the tree unable to run.
pub async fn replay(
    ctx: &VerifyContext, root: &Path, blocking: Option<&Ran>, decided: Decided,
) -> Decided {
    let replays = ctx.replays();
    if replays.is_empty() {
        return decided;
    }
    let driver = match blocking {
        Some(blocking) => {
            Err(format!("`{}` failed, so no replay runs: {}", blocking.command, blocking.output()))
        }
        None if !holds(root, "src/index.ts") => {
            Err("the tree holds no `src/index.ts` for a replay to wire".to_owned())
        }
        None => prepare(root),
    };
    let mut decided = decided;
    for replay in replays {
        let id = replay.contract.id.as_str();
        decided = match (reachable(&replay.example), &driver) {
            (Err(why), _) => decided.skipped(id, NOT_RUN, why),
            (Ok(()), Err(why)) => decided.skipped(id, NOT_RUN, why),
            (Ok(()), Ok(())) => {
                let (command, observed) = observe(ctx, &replay.example).await;
                match observed {
                    Ok(observed) => decided.observed(id, command, observed),
                    Err(why) => decided.skipped(id, command, why),
                }
            }
        };
    }
    decided
}

// Whether the layout reaches what `example` states: no upstream reply it
// could answer with, no store a replay could seed or read, no consumer it
// could deliver to, and no sent message it could capture. Upstream replies
// come first, since Emery's reference requires the skip to say so.
fn reachable(example: &Example) -> Result<(), String> {
    if !example.given.http.is_empty() {
        return Err("the layout gives a replay no way to answer the service's upstream \
                    requests, and the example records upstream replies"
            .to_owned());
    }
    if !example.given.records.is_empty() || !example.then.records.is_empty() {
        return Err("the layout gives a replay no store to seed or read, and the example names \
                    records"
            .to_owned());
    }
    if matches!(example.when, When::Message(_)) {
        return Err(
            "the layout gives a replay no consumer to deliver the example's message to".to_owned()
        );
    }
    if example.then.messages.is_some() {
        return Err(
            "the layout gives a replay no way to capture the messages the example names".to_owned()
        );
    }
    Ok(())
}

fn prepare(root: &Path) -> Result<(), String> {
    make_dirs(root, DRIVER).map_err(|error| format!("making `{DRIVER}`: {error}"))?;
    let held =
        standing(root, SCRIPT).map_err(|refused| format!("writing `{SCRIPT}`: {refused}"))?;
    write_whole(root, SCRIPT, held, REPLAY_MJS.as_bytes())
        .map_err(|error| format!("writing `{SCRIPT}`: {error}"))
}

// Runs the driver over `example`'s state and stimulus, never what must
// follow: the command, then what came back or why the replay could not run.
async fn observe(ctx: &VerifyContext, example: &Example) -> (String, Result<Observed, String>) {
    let stimulus = stimulus(example).to_string();
    let ran = Ran::of(ctx, &["node", SCRIPT, &stimulus], REPLAY).await;
    let answer = answered(&ran, example);
    tracing::info!(command = %ran.command, observed = answer.is_ok(), "replayed an example");
    (ran.command, answer)
}

// The driver's one argument: the example's `given` and `when`, a request's
// body moved to `body-text` as its exact JSON text, which the driver sends
// unparsed so no number passes through a JavaScript one.
fn stimulus(example: &Example) -> Value {
    let mut when = json!(example.when);
    if let Some(request) = when.get_mut("request").and_then(Value::as_object_mut)
        && let Some(body) = request.remove("body")
    {
        request.insert("body-text".to_owned(), Value::String(body.to_string()));
    }
    json!({ "given": example.given, "when": when })
}

// What the driver's run answered, or why it answered nothing usable.
fn answered(ran: &Ran, example: &Example) -> Result<Observed, String> {
    if !ran.passed() {
        return Err(format!("the replay did not run: {}", ran.output()));
    }
    if ran.truncated() {
        return Err("the replay's output was cut, so what came back is unknown".to_owned());
    }
    // the driver's one line: `{"observed": ..}` or `{"unavailable": ".."}`
    let line = ran.stdout().lines().rev().find(|line| !line.trim().is_empty()).unwrap_or_default();
    let refused = |why: String| format!("the replay answered no observation ({why}): {line}");
    let Ok(Value::Object(mut answer)) = serde_json::from_str::<Value>(line) else {
        return Err(refused("no JSON object".to_owned()));
    };
    match (answer.remove("observed"), answer.remove("unavailable"), answer.is_empty()) {
        (Some(observed), None, true) => {
            let observed = parsed_body(observed)?;
            let observed = single_headers(observed, example)?;
            serde_json::from_value(observed).map_err(|error| refused(error.to_string()))
        }
        (None, Some(Value::String(why)), true) => Err(why),
        _ => Err(refused("neither one observation nor one reason".to_owned())),
    }
}

// The observation with the response's `body-text` read as the JSON value it
// holds exactly. A body that is no JSON is no observation, never its text,
// since an example's values compare as JSON.
fn parsed_body(mut observed: Value) -> Result<Value, String> {
    let Some(response) = observed.get_mut("response").and_then(Value::as_object_mut) else {
        return Ok(observed);
    };
    match response.remove("body-text") {
        None => {}
        Some(Value::String(text)) => {
            let body = serde_json::from_str::<Value>(&text).map_err(|error| {
                let excerpt: String = text.chars().take(200).collect();
                format!("the response body is no JSON ({error}): {excerpt}")
            })?;
            response.insert("body".to_owned(), body);
        }
        Some(other) => return Err(format!("the replay answered a body that is no text: {other}")),
    }
    Ok(observed)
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
