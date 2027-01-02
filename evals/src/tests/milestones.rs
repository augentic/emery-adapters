use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{case, scratch, script, settings};
use crate::case::Case;
use crate::evaluate;
use crate::fidelity::Target;
use crate::stage::git;

// Every command the scripted `emery` answered, as `<directory> | <argv>`.
const CALLS: &str = "calls";

const PLANNED: &str = "[plan]\nbudget = 1\norder = [\"start\"]\n\n[[source]]\nadapter = \"intent\"\ndescription = \"d\"\n";

// The mined change's review: two requirements, one milestone each.
const MINED: &str = r#"{"revision": "p-whole", "document": {
  "changes": [{"operation": "add", "id": "REQ-001"}, {"operation": "add", "id": "REQ-002"}],
  "numbered": {"REQ-NEW-1": "REQ-001", "REQ-NEW-2": "REQ-002"},
  "spec": {"requirements": [{"id": "REQ-001", "subject": "start.gate"},
                            {"id": "REQ-002", "subject": "orders.place"}]},
  "contracts": {"contracts": []},
  "unproven": ["REQ-001", "REQ-002"],
  "milestones": [
    {"records": ["REQ-NEW-1"], "requirements": 1, "scenarios": 2, "examples": 0},
    {"records": ["REQ-NEW-2"], "requirements": 1, "scenarios": 3, "examples": 0}
  ]}}"#;

// The first milestone's review, opened as change 2.
const FIRST: &str = r#"{"revision": "p-first", "document": {
  "changes": [{"operation": "add", "id": "REQ-001"}],
  "numbered": {"REQ-NEW-1": "REQ-001"},
  "spec": {"requirements": [{"id": "REQ-001", "subject": "start.gate"}]},
  "contracts": {"contracts": []},
  "unproven": ["REQ-001"]}}"#;

// The mined change's review once carried past the first milestone.
const LAST: &str = r#"{"revision": "p-last", "document": {
  "changes": [{"operation": "add", "id": "REQ-002"}],
  "numbered": {"REQ-NEW-2": "REQ-002"},
  "spec": {"requirements": [{"id": "REQ-001", "subject": "start.gate"},
                            {"id": "REQ-002", "subject": "orders.place"}]},
  "contracts": {"contracts": []},
  "unproven": ["REQ-001", "REQ-002"]}}"#;

const REPO: &str = ".emery/vcs/repos/run-1";
const GIT: &str = "git -c user.name=t -c user.email=t@t.invalid -c commit.gpgsign=false";

// The scripted `emery` under `root`: each call is logged, then answered by
// the next numbered step script, run in the caller's directory. A call with
// no step left exits 99.
fn scripted(root: &Path, steps: &[String]) {
    let dir = root.join("steps");
    fs::create_dir_all(&dir).unwrap();
    for (index, step) in steps.iter().enumerate() {
        fs::write(dir.join(format!("{}.sh", index + 1)), step).unwrap();
    }
    fs::write(dir.join("next"), "1").unwrap();
    let steps = dir.display();
    script(
        &root.join("emery"),
        &format!(
            "n=$(cat '{steps}/next')\nprintf '%s | %s\\n' \"${{PWD##*/}}\" \"$*\" >> '{calls}'\n\
             [ -f '{steps}/'$n.sh ] || {{ echo \"unscripted call $n\" >&2; exit 99; }}\n\
             echo $((n + 1)) > '{steps}/next'\n. '{steps}/'$n.sh",
            calls = root.join(CALLS).display()
        ),
    );
}

// A step answering `stdout` on success.
fn answer(stdout: &str) -> String {
    format!("cat <<'EOF'\n{stdout}\nEOF\n")
}

// The mining step: the engine starts the new target, then opens change 1.
fn mine() -> String {
    format!(
        "git init -q {REPO} && {GIT} -C {REPO} commit -q --allow-empty -m 'Start target run-1'\n{}",
        answer(r#"{"outcome": "opened", "change": 1, "changes": []}"#)
    )
}

// The engine's and the SDK's trace of one build: its start, each candidate
// committed and verified, 5 s for the first and 7 s for a repair's, and the
// repair between them where `repair` is set.
fn trace(repair: bool) -> String {
    let line = |at: &str, what: &str| format!("2027-01-02T04:{at}Z  INFO {what}\n");
    let mut trace = line("10:00", "emery_engine::build: building change=2")
        + &line("10:01", "emery_engine::build: committed candidate=aaaa")
        + &line("10:06", "emery_sdk::target::verify: verified checks=1 unmet=1");
    if repair {
        trace += &line(
            "10:07",
            "emery_engine::build: the verdict did not pass; building once more from the base",
        );
        trace += &line("11:00", "emery_engine::build: committed candidate=bbbb");
        trace += &line("11:07", "emery_sdk::target::verify: verified checks=1 unmet=0");
    }
    trace
}

// A build that publishes a candidate over the result branch, logging
// `trace`, with one check of each of `obligations`.
fn publish(change: u64, proposal: &str, trace: &str, obligations: &[&str]) -> String {
    let checks: Vec<String> = obligations
        .iter()
        .map(|id| {
            format!(
                r#"{{"name": "c", "obligation": "{id}", "status": "passed", "provenance": "code"}}"#
            )
        })
        .collect();
    published(change, proposal, trace, &checks)
}

// A build that publishes a candidate over the result branch, logging
// `trace`, with the verdict's `checks` as JSON.
fn published(change: u64, proposal: &str, trace: &str, checks: &[String]) -> String {
    format!(
        "cat >&2 <<'EOF'\n{trace}EOF\n\
         {GIT} -C {REPO} commit -q --allow-empty -m 'Build proposal {proposal}'\n\
         result=$(git -C {REPO} rev-parse HEAD)\n\
         {GIT} -C {REPO} update-ref refs/heads/emery/run-1 $result\n\
         cat <<EOF\n{{\"change\": {change}, \"proposal\": \"{proposal}\", \"repository\": \"./{REPO}\", \
         \"outcome\": \"published\", \"result\": \"$result\", \"keep\": [], \"unproven\": [], \
         \"covered\": [], \"written\": [], \"checks\": [{}]}}\nEOF\n",
        checks.join(", ")
    )
}

// A build whose repaired candidate failed its verification: the failure
// envelope among the log lines, its detail holding the last verdict.
fn verify_failed() -> String {
    format!(
        "cat >&2 <<'EOF'\n{}{{\n  \"error\": \"verify-failed\",\n  \"message\": \"unmet\",\n  \
         \"detail\": {{\"repaired\": \"aaaa\", \"checks\": [{{\"obligation\": \"REQ-001\", \
         \"status\": \"failed\", \"provenance\": \"code\"}}]}}\n}}\nEOF\nexit 1\n",
        trace(true)
    )
}

// The shape card `2027-01-02T04-07-01Z` recorded on its first attempt: the
// first verdict failed, and the repair's turn spent its budget before any
// second candidate, so the refusal is `bad_request` with no detail.
fn repair_exhausted() -> String {
    format!(
        "cat >&2 <<'EOF'\n{}2027-01-02T04:10:00Z  WARN emery_engine::build: the verdict did not \
         pass; building once more from the base candidate=aaaa\n{{\n  \"error\": \
         \"bad_request\",\n  \"message\": \"the responses budget is exhausted\"\n}}\nEOF\n\
         exit 1\n",
        trace(false)
    )
}

// A build whose repair committed a second candidate, then ended with a server
// error before that candidate's verdict.
fn unverified_repair() -> String {
    let repair = "2027-01-02T04:10:07Z  WARN emery_engine::build: the verdict did not pass; \
                  building once more from the base\n\
                  2027-01-02T04:11:00Z  INFO emery_engine::build: committed candidate=bbbb\n";
    format!(
        "cat >&2 <<'EOF'\n{}{repair}{{\n  \"error\": \"server_error\",\n  \"message\": \
         \"the verification copy failed\"\n}}\nEOF\nexit 3\n",
        trace(false)
    )
}

fn planned_settings(root: &Path) -> crate::Settings {
    let wasm = BTreeMap::from([
        ("intent".to_owned(), root.join("intent.wasm")),
        ("omnia".to_owned(), root.join("omnia.wasm")),
    ]);
    let mut settings = settings(root, wasm);
    settings.build = true;
    settings.target = Target::Omnia;
    settings.runs = 3;
    settings
}

fn planned_case() -> Case {
    Case {
        name: "orders".to_owned(),
        expected: case(PLANNED).unwrap(),
    }
}

// The one card the run wrote, and the case's directory beneath its results.
fn results(root: &Path) -> (String, PathBuf) {
    let results = root.join(".emery/eval");
    let card = fs::read_dir(&results)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "md"))
        .unwrap();
    let dir = results.join(card.file_stem().unwrap()).join("orders");
    (fs::read_to_string(card).unwrap(), dir)
}

// One mine, then three attempts over fresh copies: the first delivers both
// milestones, the last through the mined change itself after a repair, its
// first build's log carrying no engine trace; the second publishes its
// first milestone, then stops at the failed build of the last; the third's
// copy no longer holds the mined digest, so it opens nothing.
#[test]
fn delivery() {
    let root = scratch("delivery", &[("intent.wasm", ""), ("omnia.wasm", "")]);
    let read = |digest: &str| answer(&format!(r#"{{"outcome": "read", "digest": "{digest}"}}"#));
    let opened = answer(
        r#"{"outcome": "opened", "change": 2, "changes": [{"operation": "add", "id": "REQ-NEW-1"}]}"#,
    );
    scripted(
        &root,
        &[
            mine(),
            answer(MINED),
            read("d1"),
            read("d1"),
            opened.clone(),
            answer(FIRST),
            publish(2, "p-first", "", &["REQ-001"]),
            answer(r#"{"outcome": "milestone-last", "carried": [2]}"#),
            answer(LAST),
            publish(1, "p-last", &trace(true), &["REQ-001", "REQ-002"]),
            read("d1"),
            opened,
            answer(FIRST),
            publish(2, "p-first", &trace(false), &["REQ-001"]),
            answer(r#"{"outcome": "milestone-last", "carried": [2]}"#),
            answer(LAST),
            verify_failed(),
            read("d2"),
        ],
    );
    let settings = planned_settings(&root);

    evaluate(&settings, &[], &[planned_case()]).unwrap();

    let calls = fs::read_to_string(root.join(CALLS)).unwrap();
    let calls: Vec<&str> = calls.lines().collect();
    let milestone = "--format json change 1 --milestone --config emery.toml";
    assert_eq!(
        calls,
        [
            "orders | --format json change --config emery.toml",
            "orders | --format json show change 1",
            "orders | --format json change 1",
            "attempt-1 | --format json change 1",
            &format!("attempt-1 | {milestone}"),
            "attempt-1 | --format json show change 2",
            "attempt-1 | --format json build --change 2 --proposal p-first --config emery.toml",
            &format!("attempt-1 | {milestone}"),
            "attempt-1 | --format json show change 1",
            "attempt-1 | --format json build --change 1 --proposal p-last --config emery.toml",
            "attempt-2 | --format json change 1",
            &format!("attempt-2 | {milestone}"),
            "attempt-2 | --format json show change 2",
            "attempt-2 | --format json build --change 2 --proposal p-first --config emery.toml",
            &format!("attempt-2 | {milestone}"),
            "attempt-2 | --format json show change 1",
            "attempt-2 | --format json build --change 1 --proposal p-last --config emery.toml",
            "attempt-3 | --format json change 1",
        ]
    );

    // the mined project kept as it stood, its change recorded before any attempt
    let (card, dir) = results(&root);
    let mined = dir.join("orders");
    let config = fs::read_to_string(mined.join("emery.toml")).unwrap();
    let plan = config.find("[plan]\nbudget = 1\norder = [\"start\"]").unwrap();
    assert!(plan < config.find("[target]").unwrap(), "{config}");
    let branch = ["rev-parse", "--verify", "--quiet", "refs/heads/emery/run-1"];
    assert!(git(&mined.join(REPO), &branch).is_err(), "the mined target stays empty");
    let record: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("mined.json")).unwrap()).unwrap();
    assert_eq!(record["digest"], "d1");
    assert_eq!(record["proposal"], "p-whole");
    assert_eq!(record["milestones"][0]["stems"], serde_json::json!(["start"]));
    let untraced = git(&dir.join("attempt-1").join(REPO), &["rev-parse", "emery/run-1~1"]).unwrap();

    // the card: the plan, each attempt's steps and where each stopped
    assert!(card.contains("| 1 | 1 | 2 | 0 | start | REQ-NEW-1 |"), "{card}");
    assert!(card.contains("| 2 | 1 | 3 | 0 | orders | REQ-NEW-2 |"), "{card}");
    assert!(card.contains("every milestone published (2)"), "{card}");
    let row = |prefix: &str| card.lines().find(|line| line.starts_with(prefix)).unwrap();
    let first = row("| 1 | 2 | — | yes | `p-first` |");
    assert!(first.contains("| [unknown] | [unknown] | 1 | 0 |"), "{first}");
    let last = row("| 2 | 1 (the mined change) | 2 | yes | `p-last` |");
    assert!(last.contains("| committed | 12s | 2 | 1 | 0 of 0 examples"), "{last}");
    assert!(card.contains("  - Candidates: `aaaa`, `bbbb`."), "{card}");
    let published = format!("  - Candidates: `{}`.", &untraced[..8]);
    assert!(card.contains(&published), "the untraced publication names its result: {card}");
    assert!(card.contains("grades this mining run alone, with no build columns"), "{card}");
    assert!(card.contains("a case with a `[plan]` is mined once at the first rung"), "{card}");
    let header = card.lines().find(|line| line.starts_with("| run |")).unwrap();
    assert!(!header.contains("build"), "{header}");
    assert!(card.contains("1 published, then stopped: the build of change 1 did not publish"));
    let failed = card
        .lines()
        .filter(|line| line.starts_with("| 2 | 1 (the mined change) | 2 | yes |"))
        .nth(1)
        .unwrap();
    assert!(
        failed.contains("`verify-failed`") && failed.contains("| committed | 12s | 1 | 1 |"),
        "{failed}"
    );
    assert!(card.contains("#### The oracle over milestone-1"), "{card}");
    assert!(card.contains("#### The failed candidate of milestone-2, read apart"), "{card}");
    assert!(card.contains("0 published, then stopped: the copy is not the mined project: the copy holds change 1 at digest `d2`"), "{card}");
    assert!(card.contains("metered Wh `[unknown]`"), "{card}");
    fs::remove_dir_all(root).unwrap();
}

// A mining run the backend refuses before any claim is not put again: one
// call, no attempt.
#[test]
fn stillborn_mining() {
    let root = scratch("stillborn-mining", &[("intent.wasm", ""), ("omnia.wasm", "")]);
    let refusal = "cat >&2 <<'EOF'\n{\n  \"error\": \"bad_gateway\",\n  \"message\": \"down\"\n}\nEOF\nexit 4\n";
    scripted(&root, &[refusal.to_owned()]);

    evaluate(&planned_settings(&root), &[], &[planned_case()]).unwrap();

    let calls = fs::read_to_string(root.join(CALLS)).unwrap();
    assert_eq!(
        calls.lines().collect::<Vec<_>>(),
        ["orders | --format json change --config emery.toml"]
    );
    let (card, dir) = results(&root);
    assert!(card.contains("- No attempt ran: the mining run reviewed no change"), "{card}");
    assert!(!dir.join("attempt-1").exists());
    fs::remove_dir_all(root).unwrap();
}

// A `--milestone` that opens nothing new stops the attempt, and so does one
// still opening milestones past those the plan lists; neither is asked again.
#[test]
fn guards() {
    let root = scratch("guards", &[("intent.wasm", ""), ("omnia.wasm", "")]);
    let read = answer(r#"{"outcome": "read", "digest": "d1"}"#);
    let opened = |change: u64, record: &str| {
        answer(&format!(
            r#"{{"outcome": "opened", "change": {change}, "changes": [{{"operation": "add", "id": "{record}"}}]}}"#
        ))
    };
    scripted(
        &root,
        &[
            mine(),
            answer(MINED),
            read.clone(),
            read.clone(),
            answer(
                r#"{"outcome": "milestone-open", "milestones": [{"change": 2, "state": "open"}]}"#,
            ),
            read,
            opened(2, "REQ-NEW-1"),
            answer(FIRST),
            publish(2, "p-first", &trace(false), &["REQ-001"]),
            opened(3, "REQ-NEW-2"),
            answer(&LAST.replace("p-last", "p-second")),
            publish(3, "p-second", &trace(false), &["REQ-002"]),
        ],
    );
    let mut settings = planned_settings(&root);
    settings.runs = 2;

    evaluate(&settings, &[], &[planned_case()]).unwrap();

    let calls = fs::read_to_string(root.join(CALLS)).unwrap();
    assert_eq!(calls.lines().count(), 12, "{calls}");
    let (card, _) = results(&root);
    assert!(card.contains("answered `milestone-open`, opening nothing"), "{card}");
    assert!(
        card.contains("2 published, then stopped: `--milestone` still opened a milestone after the 2 the plan lists"),
        "{card}"
    );
    fs::remove_dir_all(root).unwrap();
}

// The first attempt of card `2027-01-02T04-07-01Z`: the repair was
// attempted and committed no candidate, which its refusal's envelope cannot
// say, so the card reads it from the engine's trace. A log cut short after
// the build started shows no repair either way. A repair candidate whose
// verification never answered leaves the verification time unmeasured.
#[test]
fn repair_uncommitted() {
    let root = scratch("repair-uncommitted", &[("intent.wasm", ""), ("omnia.wasm", "")]);
    let read = answer(r#"{"outcome": "read", "digest": "d1"}"#);
    let opened = answer(
        r#"{"outcome": "opened", "change": 2, "changes": [{"operation": "add", "id": "REQ-NEW-1"}]}"#,
    );
    let cut = "printf '2027-01-02T04:10:00Z  INFO emery_engine::build: building change=2\\n' >&2\n\
               exit 1\n";
    scripted(
        &root,
        &[
            mine(),
            answer(MINED),
            read.clone(),
            read.clone(),
            opened.clone(),
            answer(FIRST),
            repair_exhausted(),
            read.clone(),
            opened.clone(),
            answer(FIRST),
            cut.to_owned(),
            read,
            opened,
            answer(FIRST),
            unverified_repair(),
        ],
    );
    let mut settings = planned_settings(&root);
    settings.runs = 3;

    evaluate(&settings, &[], &[planned_case()]).unwrap();

    let (card, _) = results(&root);
    let row =
        card.lines().find(|line| line.starts_with("| 1 | 2 | — | yes | `p-first` |")).unwrap();
    assert!(
        row.contains("`bad_request`")
            && row.contains(
                "| attempted, no candidate | 5s | [unknown] | [unknown] | [unknown] of 0"
            ),
        "{row}"
    );
    assert!(card.contains("  - Checks: `[unknown]`, the build's output carries no verdict."));
    let cut =
        card.lines().filter(|line| line.starts_with("| 1 | 2 | — | yes | `p-first` |")).nth(1);
    assert!(cut.unwrap().contains("| exit 1 after 0s | [unknown] | [unknown] |"), "{card}");
    let unverified =
        card.lines().filter(|line| line.starts_with("| 1 | 2 | — | yes | `p-first` |")).nth(2);
    assert!(unverified.unwrap().contains("| committed | [unknown] |"), "{card}");
    assert!(card.contains("0 published, then stopped: the build of change 2 did not publish"));
    fs::remove_dir_all(root).unwrap();
}

// A copy whose target holds a result branch, or stands at another commit,
// opens nothing. Each copy is changed by its own digest read, which runs in
// the copy's directory before the runner reads its repository.
#[test]
fn unfaithful_copies() {
    let root = scratch("unfaithful-copies", &[("intent.wasm", ""), ("omnia.wasm", "")]);
    let read = answer(r#"{"outcome": "read", "digest": "d1"}"#);
    let branched = format!("{GIT} -C {REPO} branch emery/run-1\n{read}");
    let moved = format!("{GIT} -C {REPO} commit -q --allow-empty -m moved\n{read}");
    scripted(&root, &[mine(), answer(MINED), read, branched, moved]);
    let mut settings = planned_settings(&root);
    settings.runs = 2;

    evaluate(&settings, &[], &[planned_case()]).unwrap();

    let calls = fs::read_to_string(root.join(CALLS)).unwrap();
    assert_eq!(calls.lines().count(), 5, "{calls}");
    let (card, _) = results(&root);
    assert!(card.contains("the copy's target already has `emery/run-1`"), "{card}");
    assert!(card.contains("the copy's target stands at `"), "{card}");
    fs::remove_dir_all(root).unwrap();
}

// Milestones that are not the plan's, in its order, are built as opened, and
// no group is scored where one published: the first attempt opens the second
// planned milestone first, and the second finds the mined change its own last
// milestone at once. The third publishes the plan's first milestone, then
// fails on one it does not list, which leaves that published one scored.
#[test]
fn unplanned_milestones() {
    let root = scratch("unplanned-milestones", &[("intent.wasm", ""), ("omnia.wasm", "")]);
    let read = answer(r#"{"outcome": "read", "digest": "d1"}"#);
    let second = answer(
        r#"{"outcome": "opened", "change": 2, "changes": [{"operation": "add", "id": "REQ-NEW-2"}]}"#,
    );
    let last = answer(r#"{"outcome": "milestone-last", "carried": []}"#);
    scripted(
        &root,
        &[
            mine(),
            answer(MINED),
            read.clone(),
            read.clone(),
            second,
            answer(&FIRST.replace("p-first", "p-second")),
            publish(2, "p-second", &trace(false), &["REQ-002"]),
            last.clone(),
            answer(LAST),
            publish(1, "p-last", &trace(false), &["REQ-001"]),
            read.clone(),
            last,
            answer(MINED),
            publish(1, "p-whole", &trace(false), &["REQ-001", "REQ-002"]),
            read,
            answer(
                r#"{"outcome": "opened", "change": 2, "changes": [{"operation": "add", "id": "REQ-NEW-1"}]}"#,
            ),
            answer(FIRST),
            publish(2, "p-first", &trace(false), &["REQ-001"]),
            answer(
                r#"{"outcome": "opened", "change": 3, "changes": [{"operation": "add", "id": "REQ-NEW-9"}]}"#,
            ),
            answer(&FIRST.replace("p-first", "p-odd")),
            verify_failed(),
        ],
    );
    let mut settings = planned_settings(&root);
    settings.runs = 3;

    evaluate(&settings, &[], &[planned_case()]).unwrap();

    let (card, _) = results(&root);
    assert!(card.contains("| 2 | 3 | — | no | `p-odd` |"), "{card}");
    assert!(card.contains("| 1 | 2 | — | no | `p-second` |"), "{card}");
    assert!(card.contains("| 1 | 1 (the mined change) | — | no | `p-whole` |"), "{card}");
    let unscored = "not the plan's, in its order, so which behaviour a published milestone \
                    delivered is `[unknown]` and no group is scored";
    assert_eq!(card.matches(unscored).count(), 2, "{card}");
    fs::remove_dir_all(root).unwrap();
}

// A milestone the result branch already delivers is built no further: its
// envelope reports no verification, so nothing it did not observe is counted.
#[test]
fn already_published() {
    let root = scratch("already-published", &[("intent.wasm", ""), ("omnia.wasm", "")]);
    let read = answer(r#"{"outcome": "read", "digest": "d1"}"#);
    let opened = answer(
        r#"{"outcome": "opened", "change": 2, "changes": [{"operation": "add", "id": "REQ-NEW-1"}]}"#,
    );
    let delivered = format!(
        "{GIT} -C {REPO} commit -q --allow-empty -m delivered\n\
         result=$(git -C {REPO} rev-parse HEAD)\n\
         cat <<EOF\n{{\"change\": 2, \"proposal\": \"p-first\", \"repository\": \"./{REPO}\", \
         \"branch\": \"emery/run-1\", \"base\": \"$result\", \"result\": \"$result\", \
         \"outcome\": \"already-published\"}}\nEOF\n"
    );
    scripted(&root, &[mine(), answer(MINED), read.clone(), read, opened, answer(FIRST), delivered]);
    let mut settings = planned_settings(&root);
    settings.runs = 1;

    evaluate(&settings, &[], &[planned_case()]).unwrap();

    let calls = fs::read_to_string(root.join(CALLS)).unwrap();
    assert_eq!(calls.lines().count(), 7, "{calls}");
    let (card, _) = results(&root);
    let row =
        card.lines().find(|line| line.starts_with("| 1 | 2 | — | yes | `p-first` |")).unwrap();
    assert!(
        row.contains(
            "| [unknown] | [unknown] | [unknown] of 0 examples | 1 reviewed, [unknown] built |"
        ),
        "{row}"
    );
    assert!(row.contains("| `already-published` in 0s |"), "{row}");
    assert!(!row.contains("0 checks") && !row.contains("covered 0/0"), "{row}");
    assert!(card.contains("did not publish: `already-published` in 0s"), "{card}");
    assert!(card.contains("  - Candidates: `[unknown]`."), "{card}");
    assert!(card.contains("  - Checks: `[unknown]`, the build's output carries no verdict."));
    fs::remove_dir_all(root).unwrap();
}

// Every fence the recorded-example rule accepts counts toward the total,
// whatever the build reports. The first attempt replays all four, the
// second reports no verdict, and the third's review holds a contract the
// pinned record refuses, so its total is not read at all.
#[test]
fn example_fences() {
    let root = scratch("example-fences", &[("intent.wasm", ""), ("omnia.wasm", "")]);
    let read = answer(r#"{"outcome": "read", "digest": "d1"}"#);
    let opened = answer(
        r#"{"outcome": "opened", "change": 2, "changes": [{"operation": "add", "id": "REQ-NEW-1"}]}"#,
    );
    let example = r#"{"when": {"request": {"method": "GET", "path": "/orders/o-1"}}, "then": {"response": {"status": 200, "body": {"id": "o-1"}}}}"#;
    let contract = |id: &str, content: String| {
        json!({
            "id": id,
            "name": "Order read",
            "description": "An order read by its ID.",
            "requirements": ["REQ-001"],
            "content": content,
        })
    };
    let mut contracts = vec![
        contract("CON-001", format!("```emery-example/1\n{example}\n```")),
        contract("CON-002", format!("~~~emery-example/1\n{example}\n~~~")),
        contract("CON-003", format!("````emery-example/1\n{example}\n````")),
        contract("CON-004", format!("``` emery-example/1\n{example}\n```")),
        contract("CON-005", "| field | type |\n| --- | --- |\n| id | string |".to_owned()),
    ];
    let review = |proposal: &str, contracts: &[Value]| {
        answer(
            &json!({"revision": proposal, "document": {
                "changes": [{"operation": "add", "id": "REQ-001"}],
                "numbered": {"REQ-NEW-1": "REQ-001"},
                "spec": {"requirements": [{"id": "REQ-001", "subject": "start.gate"}]},
                "contracts": {"contracts": contracts},
                "unproven": [],
            }})
            .to_string(),
        )
    };
    let replays: Vec<String> = (1..=4)
        .map(|n| {
            format!(
                r#"{{"name": "c", "example": "CON-00{n}", "status": "passed", "provenance": "code"}}"#
            )
        })
        .collect();
    let delivered = |proposal: &str| {
        format!(
            "{GIT} -C {REPO} commit -q --allow-empty -m delivered\n\
             result=$(git -C {REPO} rev-parse HEAD)\n\
             cat <<EOF\n{{\"change\": 2, \"proposal\": \"{proposal}\", \"repository\": \"./{REPO}\", \
             \"branch\": \"emery/run-1\", \"base\": \"$result\", \"result\": \"$result\", \
             \"outcome\": \"already-published\"}}\nEOF\n"
        )
    };
    let readable = review("p-fences", &contracts);
    let silent = review("p-silent", &contracts);
    contracts.push(
        json!({"id": "CON-006", "name": "Order list", "requirements": ["REQ-001"], "content": "-"}),
    );
    scripted(
        &root,
        &[
            mine(),
            answer(MINED),
            read.clone(),
            read.clone(),
            opened.clone(),
            readable,
            published(2, "p-fences", "", &replays),
            answer(r#"{"outcome": "milestone-last", "carried": [2]}"#),
            answer(LAST),
            verify_failed(),
            read.clone(),
            opened.clone(),
            silent,
            delivered("p-silent"),
            read,
            opened,
            review("p-broken", &contracts),
            delivered("p-broken"),
        ],
    );

    evaluate(&planned_settings(&root), &[], &[planned_case()]).unwrap();

    let (card, _) = results(&root);
    let row = |proposal: &str| {
        let prefix = format!("| 1 | 2 | — | yes | `{proposal}` |");
        card.lines().find(|line| line.starts_with(&prefix)).unwrap().to_owned()
    };
    let replayed = row("p-fences");
    assert!(replayed.contains("| 4 of 4 examples |"), "{replayed}");
    let silent = row("p-silent");
    assert!(silent.contains("| [unknown] of 4 examples |"), "{silent}");
    let unread = row("p-broken");
    assert!(unread.contains("| [unknown] of [unknown] examples |"), "{unread}");
    fs::remove_dir_all(root).unwrap();
}
