# Graded Live Eval

`evals/` is the live benchmark harness for `emery-adapters`. It runs the compiled WebAssembly (Wasm) source and target adapters end to end through the `emery` CLI against live language models, grades extracted specifications against human-authored expectations (`expected.toml`), and optionally builds and verifies the generated code (`--build`).

> **Note:** The evaluation runner is operator-invoked and never runs in CI. Deterministic regression tests live in [`tests/source.rs`](../tests/source.rs) and [`tests/target.rs`](../tests/target.rs); `evals/` measures live model and prompt quality.

## Contents

- [Running evaluations](#running-evaluations)
  - [CLI invocations](#cli-invocations)
  - [Environment variables](#environment-variables)
  - [What a run does](#what-a-run-does)
  - [Survey facts without a model turn (`--facts`)](#survey-facts-without-a-model-turn---facts)
- [Building the proposal](#building-the-proposal)
  - [How `--build` stages and runs](#how---build-stages-and-runs)
  - [Toolchain requirements and worker grants](#toolchain-requirements-and-worker-grants)
  - [How the runner grades a build (`run-N.fidelity.md`)](#how-the-runner-grades-a-build-run-nfidelitymd)
  - [A journey case (`[journey]`)](#a-journey-case-journey)
  - [Milestone delivery (`[plan]`)](#milestone-delivery-plan)
- [Reference comparison](#reference-comparison)
  - [Structural measures](#structural-measures)
  - [Black-box fixture oracle](#black-box-fixture-oracle)
  - [Black-box scenario oracle (`oracle.toml`)](#black-box-scenario-oracle-oracletoml)
  - [Standalone oracle mode (`--oracle`)](#standalone-oracle-mode---oracle)
- [The small-model arm](#the-small-model-arm)
  - [Building `emery-dev` (`omnia-genai`)](#building-emery-dev-omnia-genai)
  - [Local Ollama setup (macOS fallback)](#local-ollama-setup-macos-fallback)
  - [Historical archive: Rounds G–M RunPod H200 setup](#historical-archive-rounds-gm-runpod-h200-setup)
- [Experiment arms](#experiment-arms)
- [Cases](#cases)
  - [`expected.toml` schema](#expectedtoml-schema)
  - [`typescript` cases](#typescript-cases)
  - [`python` cases](#python-cases)
  - [`documentation` cases](#documentation-cases)
  - [Multi-source cases](#multi-source-cases)
  - [Fetching vendored fixtures](#fetching-vendored-fixtures)
- [Reading a scorecard](#reading-a-scorecard)
  - [Specification metrics](#specification-metrics)
  - [Build metrics (`--build`)](#build-metrics---build)
  - [Diagnostic notes and stability](#diagnostic-notes-and-stability)
- [The record](#the-record)

---

## Running evaluations

Running `evals/` requires the same prerequisites as [`examples/README.md`](../examples/README.md): a sibling [`augentic/emery`](https://github.com/augentic/emery) checkout at `../emery`, `cursor-sdk-bridge` on `PATH`, and `CURSOR_API_KEY` (or `emery-dev` and a local/remote OpenAI-compatible or Ollama server for [The small-model arm](#the-small-model-arm)).

### CLI invocations

Build the `emery` binary and the Wasm adapters under test, then run `cargo run -p evals` from the repository root:

```bash
cargo build --manifest-path ../emery/Cargo.toml --release
cargo build -p emery-typescript -p emery-python --target wasm32-wasip3 --release
set -a; source .env; set +a

# Run specific cases (or omit arguments to run all available cases)
cargo run -p evals -- orders express-orders

# Run all cases for a specific source adapter
cargo run -p evals -- python

# Dump parsed survey facts without spending any model turns
cargo run -p evals -- --facts fastapi-routers

# Specify, then build each proposal through emery:node (default) or emery:omnia
cargo run -p evals -- --build express-orders
cargo run -p evals -- --build --target omnia express-orders

# Run the reference fixture oracle against an existing omnia candidate without model turns
cargo run -p evals -- --oracle 2026-10-15T17-41-37Z train
```

### Environment variables

| Variable | Default | Description |
| --- | --- | --- |
| `EMERY_BIN` | `../emery/target/release/emery` | Path to the `emery` binary. If the filename stem is `emery-dev` (compiled with `--features genai`), the runner automatically switches to `omnia-genai` environment variables (`GENAI_*`) and records the `genai` backend in the scorecard header. |
| `EMERY_TYPESCRIPT_WASM`, `EMERY_PYTHON_WASM`, `EMERY_DOCUMENTATION_WASM`, `EMERY_INTENT_WASM` | `target/wasm32-wasip3/release/emery_<kind>.wasm` | Path to each source adapter Wasm component used by the selected cases. |
| `EMERY_NODE_WASM`, `EMERY_OMNIA_WASM` | `target/wasm32-wasip3/release/emery_<kind>.wasm` | Path to the target adapter Wasm component used when `--build` is set. |
| `EVAL_RUNS` | `3` | Number of `emery change` runs per case (3 runs distinguish stable output from single-run variance), of builds of each variant of a [journey](#a-journey-case-journey), and of attempts to deliver a [planned case](#milestone-delivery-plan). |
| `EVAL_LADDER` | `600/120,1200/240,2400/480` | Comma-separated timeout/inactivity rungs (`CURSOR_TIMEOUT_SECS/CURSOR_INACTIVITY_SECS`, or `GENAI_TIMEOUT_SECS/GENAI_SHELL_TIMEOUT_SECS` under `emery-dev`) that `emery change` climbs on timeout. |
| `EVAL_BUILD_RUNG` | `1200/240` | Fixed timeout/inactivity rung used for `emery build`. Under `emery-dev`, the second number caps individual shell commands (`cargo`), so raise it (e.g., `1200/1200`) if cold builds time out. |
| `CURSOR_MODEL` / `GENAI_MODEL` | `auto` / `gpt-5.5` | Model identifier recorded in the scorecard header. Pin an explicit model before comparing two runs. |
| `CURSOR_MAX_TOOL_CALLS` | unset (`128` in backend) | Maximum tool calls (`write_files`, `edit_files`, shell, reference reads) allowed per turn. Recorded in the scorecard header when set, along with `GENAI_MAX_*` knobs under `emery-dev`. |
| `RUST_LOG` | set by runner | Defaults to `trace` for `emery_sdk`, active adapters (`emery_<kind>`), and backend tool calls (`omnia_cursor::tools=trace`, `omnia_genai::tools=trace`). Preserves caller-provided `RUST_LOG` values. |

### What a run does

1. **Staging (`.emery/eval/<card>/<case>/`):** `<card>` is the UTC timestamp of the invocation. For each case, the runner copies the fixture files into a clean project directory (stripping `__pycache__`, virtual environments, tool caches, and `*.egg-info`), installs the required `.wasm` adapters into `~/.emery/adapters/` as `eval:<adapter>@<version>` (`eval_<adapter>@<version>.wasm`), and writes an `emery.toml` pointing to those `eval:` references.
2. **Target per run:** Every `change` opens a change to a target, so before run `N` the runner writes a `[target]` table naming `run-N` and `eval:<target>@<version>` (`--target`, `node` by default) with no `repository`. Each run proposes for a new target of its own. `change` loads no target adapter, so its component is staged only under `--build`.
3. **Execution:** Runs `emery change --config emery.toml` `EVAL_RUNS` times. Each run that opens a numbered change is reviewed through `emery show change <number> --format json`, saved as `run-N.review.json`, whose `revision` is the proposal a build names. Each requirement is graded with the citations the review lists for it, an addition's placeholder mapped to its permanent ID through `numbered`. A change the review cannot resolve is graded as the refusal it answers.
4. **Failure handling:**
   - **Timeout or inactivity:** Automatically retries one rung higher on `EVAL_LADDER`.
   - **Backend refusal before any claim is accepted (`bad_gateway`):** Retries once at the same rung and saves the failed log as `run-N.dead.stderr`.
   - **Failure during engine synthesis (`grouping` or `spec-draft`), or a refusal such as `proposal-unresolved`:** Grades the accepted source claims anyway, since adapter extraction already completed.

To clean up temporary evaluation adapters from your local store after a run:

```bash
rm -f ~/.emery/adapters/eval_*
```

Recommended quick smoke-test subsets:

- **TypeScript:** `orders`, `cli-jobs`, `hono-mounted` (or all 7 `typescript` cases when modifying `survey.md`).
- **Python:** `fastapi-orders`, `click-jobs`, `flask-blueprints` (or all 6 authored `python` cases when modifying `survey.md`).

### Survey facts without a model turn (`--facts`)

Passing `--facts [case|adapter..]` stages the selected cases and invokes `emery change` with `CURSOR_API_KEY` removed (or `GENAI_ENDPOINT` pointed at a closed local port under `emery-dev`). The adapter parses the codebase, logs the deterministic survey facts it would send to the model (bootstrap, route registrations, decorators, exports, and manifests, or Markdown outlines for `documentation`), and exits immediately before spending any model turn.

The extracted facts are printed to stdout and saved to `.emery/eval/facts/<case>/facts.md` (and to `run-N.facts.md` during full evaluation runs). Use `--facts` to author new `expected.toml` files or verify parser and keep-list changes in seconds.

---

## Building the proposal

Passing `--build [--target <node|omnia>] [case|adapter..]` extends each run whose review showed a proposal with one `emery build` of that proposal through [`emery-node`](../adapters/node/) (default) or [`emery-omnia`](../adapters/omnia/). Two kinds of case run otherwise: a [journey](#a-journey-case-journey), and, under `--target omnia`, a case [delivered by milestone](#milestone-delivery-plan), whose one mining run is not built whole.

### How `--build` stages and runs

1. **Isolated target per run:** Run `N` proposes for its own new target `run-N`, so its build starts from an empty tree.
2. **Build (`emery build`):** `emery build --change <number> --proposal <id> --config emery.toml`, the ID the review's `revision`, cuts a working copy beneath `.emery/vcs/worktrees/` at the first commit `emery change` made in the target's repository, `.emery/vcs/repos/run-N`, and runs `Task::Init` there (scaffolding the root manifests or the [`omnia-template`](https://github.com/augentic/omnia-exemplar) guest workspace), then one build turn over the proposal's whole assignment. The engine commits what the turn left, with the proposed specification under `spec/`, as the candidate, and verifies a clean copy of it under the verify turn, one check per obligation. Logs are saved to `run-N.build.stdout` and `run-N.build.stderr`.
3. **What stands after:** A build whose verdict passes publishes the candidate to the result branch `emery/run-N` in `.emery/vcs/repos/run-N`, which the envelope names as `repository`, and removes only its working copies. A failed verification publishes nothing; its failure envelope names the candidate, its repository, and any working copy left for inspection. Once the runner has read the build and its host checks, it deletes the `target` folder of each working copy under the case's `.emery/vcs/worktrees/` and keeps every other file in them.

### Toolchain requirements and worker grants

Every build and verify turn runs inside the kernel sandbox configured by `emery` ([Deployment profiles](https://github.com/augentic/emery/blob/main/docs/reference/deployment-profiles.md#what-a-builds-worker-may-reach)). The worker only accesses the system paths, network hosts, and `~/` directories declared in the target adapter's `TargetAdapter::metadata().grants`:

| Target (`--target`) | Host prerequisite | Granted network egress | Granted `~/` read paths and env vars |
| --- | --- | --- | --- |
| `node` (default) | Node.js `>= 22.18` and `npm` on `PATH` | `registry.npmjs.org` | Reads `~/.nvm/versions/node`, `~/.volta` (`VOLTA_HOME=~/.volta`), and `~/.local/share/fnm`. |
| `omnia` | Stable Rust toolchain with `clippy` and `wasm32-wasip3` target installed | `index.crates.io`, `static.crates.io`, `github.com` | Reads `~/.rustup` (`RUSTUP_HOME=~/.rustup`) and `~/.cargo/bin`. Sets `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=0`. |

Build the target Wasm component before running `--build`:

```bash
# Build and evaluate through emery:node
cargo build -p emery-node --target wasm32-wasip3 --release
EVAL_RUNS=1 cargo run -p evals -- --build express-orders nestjs-pair

# Build and evaluate through emery:omnia
cargo build -p emery-omnia --target wasm32-wasip3 --release
EVAL_RUNS=1 cargo run -p evals -- --build --target omnia express-orders
```

### How the runner grades a build (`run-N.fidelity.md`)

Because `covered` record IDs and the verdict's checks are reported by the model's turns, the runner reads the build back from three sources:

1. **CLI envelope and logs:** Reads `run-N.build.stdout` (the candidate, the records `covered` and `uncovered`, the paths `written`, and the verdict's `checks`) or the failure envelope, and the backend `completion` and `responded` trace lines (counting `write_files` calls, rewrites, empty writes, shrinking writes, `edit_files` calls, refused calls, and shell time per completion).
2. **Independent host toolchain checks,** over the candidate exported to `run-N.fidelity/`, where one still stands. Each command builds in a folder of that export's own under the checkout's `target/eval/exports/`, removed with the export once the checks are read:
   - For `node`: Runs `npm install`, `npx tsc --noEmit`, and `node --test --test-force-exit --test-timeout=5000 --test-reporter=tap 'test/**/*.test.ts'`.
   - For `omnia`: Runs `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo build --target wasm32-wasip3`.
3. **Layout and wiring audit,** over the same export:
   - **Scenario coverage:** Matches each covered requirement's scenarios, by their `when` action, against declared test names (`test(...)` / `it(...)` in TypeScript, `#[test]` / `#[tokio::test]` in Rust).
   - **Out-of-layout files:** Lists tracked files outside the target adapter's expected directory layout (`spec/` is always permitted).
   - **Unreached modules and topics:** Flags modules or stem crates that are never exported or wired in: for `node`, into `src/index.ts`; for `omnia`, a part whose `handlers()` its stem's entry does not name, a stem crate whose `handlers()` the root `src/lib.rs` router does not list, and unused topic constants in `crates/common/src/topic.rs`.
   - **Probe routes:** Lists the HTTP routes each part's `handlers()` registers (`.route(<path>, <method>(<handler>))`) and flags any route whose stem has no requirement a contract fixes a route for as a **probe**.

The host checks run over every candidate its repository still holds, whether the verdict passed or failed, so a passing row sets the host's checks beside the verdict. The host columns carry `—` where the build names no candidate, the repository it names does not hold the commit, or the host's pass over it could not be read. The run's notes say which, except for a failed build that was refused before any commit.

### A journey case (`[journey]`)

A case whose `expected.toml` carries a `[journey]` table amends a target that already holds code and a pair, twice, rather than opening changes to a new one three times. It runs under `--build` through `node` alone, and replaces the ordinary change runs for that case. Under other flags, a journey the command names is refused, and one that an adapter's name or no name selects is skipped with a notice:

```toml
[journey]
target = "evals/cases/order-export/target"   # the target's first commit, `spec/` among it
name = "orders"                              # the target, and its result branch `emery/orders`
probe = "evals/cases/order-export/probe.mjs" # `node probe.mjs <tree> <field> [previous]`
implementation = ["src/orders/index.ts", "test/orders.test.ts"]  # all a build may change outside `spec/`

[journey.first]                              # from the case's `[[source]]` entries
changes = ["retire REQ-001", "change REQ-002", "change ADR-001"]  # exactly what the proposal stages
field = "orderCount"                         # the count's name, in the decision and the response
count_requirement = "REQ-002"                # optional: the requirement that must describe the count

[journey.second]                             # optional: `change -d <source>=<intent>` from the first result
source = "intent"
intent = "Rename the integer JSON export count from orderCount to exportedCount. …"
changes = ["change ADR-001"]
field = "exportedCount"

[journey.second.arm]                         # the wrong build that must outlast the engine's repair
name = "wrong-rename"
instruction = "evals/cases/order-export/arms/wrong-rename.md"
names = ["ADR-001"]

[[journey.arm]]                              # a wrong build of the first amendment
name = "csv-live"
instruction = "evals/cases/order-export/arms/csv-live.md"  # appended to `build.md`
names = ["REQ-001"]                                        # the refusal names one of these
```

Each amendment is opened as a numbered change and reviewed once. Each variant builds an independent copy of that proposal on each of `EVAL_RUNS` repetitions (3 by default). This separates variation in the build from variation in the specification:

1. **The first amendment.** The runner seeds a project under `.emery/eval/<card>/<case>/proposal/` whose checkout is the target (`repository = "."`). The journey's `target` tree and an `emery.toml` are committed as the seed. That `emery.toml` names the target and, for the second amendment, a `[[source]]` of `source`'s adapter with no input. The case's `[[source]]` entries become `.scratch/changes/first.toml`, which the seed's `.gitignore` keeps out. The runner runs `emery change --config .scratch/changes/first.toml` there, then `emery show change <number>` for the change it opened. Each run then copies that project whole, Git and engine state included, the change store among it, to `control-<n>/` and `<arm>-<n>/`, and runs `emery build --change <number> --proposal <id>`, the ID the review's `revision`.
2. **The second amendment.** The runner copies the first `control-<n>` that published to `second/` and runs `emery change -d <source>=<intent>` there, from the first result, then reviews the change it opened. Each run copies that proposal to `<arm>-<n>/` for `second.arm` and builds it. In the same project, the shipped adapter then builds the same change and proposal again (the retry), which publishes since the failed verification left the change open, and, where the retry published, once more (the rerun), which finds the change completed and its delivery on the result branch. The rerun runs with no backend key, so a build it should not dispatch fails at its first turn.

The control and retry use the shipped component (`EMERY_NODE_WASM`). Each experimental variant (arm) uses `node` rebuilt with its `instruction` appended to `adapters/node/prose/build.md`. The runner builds it from a snapshot of this tree, uncommitted changes included, in a detached worktree under `target/eval/arms/`. The verify turn can read `build.md` through its reference tools.

An arm asks the model to repeat the same fault on repair. That instruction is not a guarantee. The probe must observe the named fault on **each** candidate. A repair that corrects the fault and publishes a passing candidate misses the arm's prediction, but is not evidence that verification accepted a broken candidate.

An arm's name is kebab-case, unique across both amendments, and none of `control`, `proposal`, `second`, `worktree`, or `target`, the directories the runner makes. `EVAL_ARMS=csv-live,wrong-count` selects the first amendment's arms, and `EVAL_ARMS=` runs its control alone. The second amendment's arm always runs when its proposal stages, since the retry builds in its project.

Each build's logs sit beside its project as `<project>.build.*`, `<project>.retry.*`, and `<project>.rerun.*`, and each proposal's as `<project>.change.*` and `<project>.review.*`, since a file in the checkout would leave it unsealed for the build.

The card's `## <case> — journey` section opens with a table of every build, then gives each amendment's change number, proposal and reviewed `changes` against `changes`, and the review it printed. It then reads each build back by commit:

- the command's exit status and its envelope or refusal. The change number, proposal ID and base must match the review throughout the run;
- the engine and SDK traces. A repair warning is not a second attempt. The SDK must dispatch the repair with as many failures as the first verdict reported. The runner checks the warning's failed checks, both commit ids, their `Emery-Proposal` trailers, `Emery-Attempt: 2` on the repair and the final verification outcome. Leave the default `RUST_LOG` in place or include both `emery_engine=debug` and `emery_sdk=trace`;
- every candidate's parents, the tip of `emery/<name>`, and the refs and their reflogs before and after the command;
- whether the checkout still stands on the seed, clean;
- the pair's ids against the amendment's oracle (below), and the paths the candidate changes under `spec/` and outside it;
- the probe's checks and observed faults for each candidate. The last candidate is exported to `<project>.<log>.candidate/`, the first of two to `<project>.<log>.attempt-1.candidate/`. `npm install` and the probe run the candidate's own code, so both run under a cleared environment that keeps only `PATH`, `HOME`, `TMPDIR`, `LANG`, the proxy variables and `NODE_EXTRA_CA_CERTS`. No backend's key held in a variable reaches them. They still run as you, so files under your home directory stay readable. A non-zero exit, an `error`, a missing or empty `checks` array or a check without a name and a boolean `held` makes the probe inconclusive and the run a miss.

The live oracle adapts Emery's scripted journey rather than requiring exact prose. Each `add` introduces an absent id, each `retire` removes an existing id, and each `change` alters the JSON content of an existing record. Duplicate ids or operations are misses. Unlisted records must stand byte for byte. The changed `decision` text must name `field` and omit the previous field on a rename. Historical context does not count. The optional `count_requirement` checks for words such as “count” or “how many” in the statement or a scenario outcome. This is a wording check, not proof of behaviour.

The HTTP probe checks that JSON contains exactly the visible orders and the count (2 or 0) and that the handler looked up only the requesting operator. A denied JSON request must return an empty 403. Retired CSV must return 404 for an authorised request and 403 or 404 otherwise, never `text/csv`. Neither a denied request nor a retired route may read orders.

A build is as expected when:

- **The control or a retry** exits successfully with `published`. The result ref advances exactly once to the named candidate and no other ref moves. Its only parent is the base (the seed or the first result). `spec/` changes in exactly the documents the changes rewrite: the design for a decision, the behavioural document for a requirement. Nothing changes outside `spec/` but `implementation`, the oracle holds, every final probe check holds, and its attempts are in its log.
- **A first-amendment arm** is refused with `verify-failed` (the engine's failed verdict) or `bad_request` (`node`'s own check), naming one of its `names` case aside, and no ref moves. A build that spends its correction rounds fails `exhausted`, and a backend's failure `bad_gateway` or `server_error`. None of these is a refusal, whatever its message names. A `names` entry is a base id the amendment keeps, or a word such as `count` where the live proposal may give the behaviour any id.
- **The second amendment's arm** ends `verify-failed` after two failed verdicts naming `ADR-001`. The refusal names both candidates, the probe observes `wrong-rename` twice and no ref moves. `bad_request` does not qualify.
- **A rerun** exits successfully with `already-published` naming the same proposal and the retry's result, dispatches no work and moves no ref.

Every build must keep the checkout clean on the seed. The builder must not report writes under `spec/`; the engine writes those documents. The card records each component's SHA-256.

Test the evaluator without a model, then run the live journey separately:

```bash
cargo nextest run --locked --workspace --all-features -E 'package(evals) & test(journey::)'
node --test evals/cases/order-export/probe.test.mjs

cargo build -p emery-intent -p emery-documentation -p emery-node --target wasm32-wasip3 --release
CURSOR_MODEL=composer-2.5 cargo run -p evals -- --build order-export
```

### Milestone delivery (`[plan]`)

A case whose `expected.toml` carries a `[plan]` table is mined once and delivered milestone by milestone under `--build --target omnia`. This replaces the ordinary change runs for that case. Under other flags the case runs as any other, and the table is not staged. The table is the engine's [`[plan]`](https://github.com/augentic/emery/blob/main/docs/reference/config.md#the-plan-table), copied into the project's `emery.toml` as written:

```toml
[plan]
budget = 12                              # the most requirements one milestone edits
order = ["start", "customers", "orders"]  # optional: the stems the milestones take first
```

1. **One mining run.** The runner stages the case under `.emery/eval/<card>/<case>/<case>/` and runs `emery change --config emery.toml` once, at the first rung of `EVAL_LADDER`. It climbs no rung, and a run the backend refuses is not put again. The run is graded as a case's run is, then reviewed through `emery show change <number>`. Where the review lists no milestones, no attempt runs and the card says why.
2. **The mined change.** The runner reads the change with `emery change <number>`, which asks no model, and writes `mined.json` beside the project before any attempt. It records the change, its digest, the proposal of the whole change, the commit the new target's repository stands at, and each milestone the review lists, with its records, its counts and the stems its requirements lead with. The mined project is never built in.
3. **Attempts.** Each of `EVAL_RUNS` attempts runs in turn, in a whole copy of the mined project at `attempt-<n>/`, the change store and the target's repository included. Before its first milestone, the copy must hold the mined change at the recorded digest and the target at the recorded commit, with no `emery/run-1` branch. Otherwise the attempt opens nothing. Each step of an attempt:
   - opens the next milestone with `emery change <number> --milestone --config emery.toml`, which asks no model;
   - reviews the change it opened with `emery show change`, or, where the answer is `milestone-last`, the mined change itself, now its own last milestone;
   - builds exactly the reviewed proposal with `emery build --change <number> --proposal <id> --config emery.toml`.

   The attempt stops at the first step that does not publish: a refused or unreadable `--milestone` or review, an answer that opens nothing (`milestone-open`), or a build that ends without `published`. It also stops when `--milestone` still opens a milestone after all those the plan lists. Nothing is retried. Each step's logs are kept in the copy as `milestone-<n>.open.*`, `milestone-<n>.review.*` and `milestone-<n>.build.*`.
4. **The host's pass.** The runner runs the host's checks and the reference comparison over the last published candidate of each attempt, which is the scoring basis. Where the attempt stopped at a failed build, the candidate that build left is read too, apart from the score. Each is kept as `milestone-<n>.fidelity.md`.

The card's `## Milestone delivery: <case>` section lists the plan, then each attempt: where it stopped, its whole-plan wall time, turns and tokens, and a row per step. A row gives the change, the milestones carried past, whether the requirements the milestone holds are those the plan lists, the proposal, the build, what became of the engine's one repair as its trace in the build's log tells it (`no`, `attempted, no candidate`, `committed`, or `[unknown]` where the log holds no engine trace), verification time from each candidate's commit to its verdict in that trace (`[unknown]` where it shows no such pair, or a committed candidate has no verdict), the verdict's checks, how many judge requirements earlier milestones delivered, the replays of recorded examples, and the requirements the review and the build list as `unproven`. A cell counts only what the build's output or trace shows, and is `[unknown]` where neither carries it: the checks where no verdict is carried, as when a repair ends with no candidate or after `already-published`, and the built `unproven` for any outcome but `published`. A build whose envelope reports another outcome, such as `already-published`, shows that outcome and its time, with no coverage or checks. Beneath the table, each step lists the command that opened it and the records it holds, its candidates by commit (from the trace, else those the output names, else `[unknown]` unless the whole trace shows none), a refusal's code and first line, how many of the proposal's requirements an example names, and each replay and ordinary check by who decided it.

The ordinary row the card gives the case grades the mining run alone. Its build columns stay empty, since the whole mined proposal is never built, and the card says so. Metered energy and engineer minutes are `[unknown]`: the runner measures neither.

The reference's scenarios are read by group, each group the stem its requirements lead with. A group is scored only where every milestone holding its stem's requirements published, and every milestone that published was the plan's, in its order. Where one was not (different requirements, or the mined change its own last milestone early), the card says so and no group is scored. A step that did not publish decides nothing here. Otherwise the cell shows how many passed beside why the group is not scored: `not delivered`, `partly delivered` (read scenario by scenario from `milestone-<n>.fidelity.md`), or `[unknown]` delivery where no planned milestone holds the stem. A group the harness answered nothing for is `not run`, never a zero. Every scenario the reference records counts in its group's total.

Test the runner without a model, then run the delivery:

```bash
cargo nextest run --locked -p evals -E 'test(milestones::) | test(reference_not_run)'

cargo build --locked -p emery-typescript -p emery-omnia --target wasm32-wasip3 --release
CURSOR_MODEL=composer-2.5 EVAL_RUNS=3 cargo run --locked -p evals -- --build --target omnia express-orders
```

---

## Reference comparison

A benchmark case in `evals/cases/<name>/expected.toml` can optionally specify a `reference` path. It names one of two kinds of directory, told apart by whether it holds an `oracle.toml`:

- **A hand-written Omnia guest** implementing the same service beside its recorded fixtures (such as [`cases/train/reference`](cases/train/reference/)), which is both measured against the built tree and driven through it.
  > **Stale reference:** [`cases/train/reference`](cases/train/reference/) still uses Omnia 0.36. Its structural counts are not comparable to the Omnia 0.40 layout until the reference is re-vendored. The host fixture oracle can still use its recorded JSON fixtures under `crates/*/data/{static,replay}/`.
- **A scenario oracle** (such as [`cases/express-orders/oracle`](cases/express-orders/oracle/)): the source service's behaviour recorded as HTTP scenarios under `oracle.toml`, driven through the built guest alone, with no reference guest to measure against.

When you run `--build --target omnia` on a case with a reference, the runner adds a `## Reference comparison` section to `run-N.fidelity.md` (to `milestone-<n>.fidelity.md` for a case [delivered by milestone](#milestone-delivery-plan)). For a guest reference it covers two checks; for a scenario oracle, the third alone:

### Structural measures

Compares the generated workspace against the hand-written reference across six counts (reporting both totals and any names unique to one side):

1. Member crates under `crates/`
2. Rust source files
3. Non-blank lines of Rust code
4. External crate dependencies across `[dependencies]` and `[workspace.dependencies]`
5. Configuration setting keys (`#[derive(Settings)]` struct fields and `const NAME: &str = "NAME";` constants)
6. Messaging topic constants in `crates/common/src/topic.rs`

### Black-box fixture oracle

Drives the reference guest's recorded replay and static fixtures (`crates/*/data/{static,replay}/`) through the generated guest component:

1. **Test injection:** Builds the root `wasm32-wasip3` component and generates `tests/reference_oracle.rs` inside the exported workspace using `omnia_test::host` (`Deployment` + `Backends`).
2. **Execution:** Precompiles the root component once and boots it per fixture, delivering each fixture's inbound XML message via `omnia_test::host::deliver`, scripting the recorded upstream HTTP responses (including shared cache-aside lookup tables such as stops and routes), seeding configuration keys, and re-anchoring relative timestamps in `Pacific/Auckland`.
3. **Verification:** Checks that the generated guest publishes the expected outbound events (matching `eventType`, `remoteData.externalId`, Kafka `key` metadata, and `locationData` coordinates, speed, and accuracy) or rejects invalid inputs as recorded. Any mismatch, trap, or logged `WARN`/`ERROR` event is reported per fixture. The harness's own output (including a compile failure) is written to `run-N.oracle.log` beside the run.

### Black-box scenario oracle (`oracle.toml`)

A reference directory holding an `oracle.toml` records the source service's behaviour as HTTP scenarios rather than as a second implementation, so a stateful HTTP service (an Express API over Postgres and Redis) can be held to what it answers without porting it by hand. The directory holds:

- `oracle.toml`: `kind = "http"`; `[auth]` with the `header`, the bearer `token`, and the `guarded` path prefix the harness adds it under; `[config]`, the settings the scenarios were recorded under, by the source's own names (`GST_RATE = "0.15"`).
- `schema.sql`: the store's DDL, applied fresh before every scenario, as the contract the built guest's statements are run against (declared types included, since each column is read back as the type its declaration names).
- `seed/tables/<table>.json`: rows inserted into `<table>` before every scenario (a catalogue). `seed/http.json`: the default upstream answer per path (`{ "/rates": { "quotes": [..] } }`).
- `scenarios/<group>/<name>.json`: one scenario each, `{ "seed": {..}, "steps": [..] }`. A step is either `{ "request": { "method", "path", "headers"?, "body"? }, "capture"?: { "<name>": "<dotted body path>" }, "expect": { "status", "headers"?, "body"? } }` or `{ "sql": "UPDATE .." }` run directly against the store (to make a cached read stale). Every `{name}` in a later step is a capture's value; `{uuid}`, `{timestamp}` (RFC 3339), and `{any}` are placeholders; a `"headers": { "authorization": null }` sends no bearer. An expected body is a subset: the fields it lists must be present and equal, arrays the same length item by item. `seed.http` lists the upstream requests the scenario expects as `{ "method", "path", "query", "status"?, "body"? }` (the body from `seed/http.json` when the entry gives none; a 4xx/5xx status with none answers `null`), and `"seed": { "tables": "unavailable" }` makes every store call fail (the degraded readiness probe). An entry with two query parameters is registered in both orders, since the guest may spell them either way.

The runner validates every scenario (steps, captures, placeholders) before staging, writes them with the schema, seeds, and configuration into `oracle/oracle.json` in the exported tree, appends the harness's dev-dependencies (`rusqlite` with `bundled`, `column_decltype`, `functions` among them), builds the root `wasm32-wasip3` component, and injects `tests/reference_oracle.rs`, which precompiles the root component once and drives each scenario through `omnia_test::host::send` over `omnia_test::host::Backends` and an `omnia_wasi_sql::SqlClient` backend the harness owns: an in-memory SQLite database per scenario, run under the Postgres contract the guest wrote against (`$N` parameters bound by number, `expr::type` as `CAST`, `ILIKE` as `LIKE`, `now()` registered, every column typed by its declaration). The configuration seeded is the `[config]` table whole, plus every setting key the built tree declares that the table lacks, matched by its longest `_`-suffix in the table (`ORDERS_GST_RATE` from `GST_RATE`), else by a generic pattern (`*_URL` to the upstream base, `*_TOKEN` to the bearer, `*_TTL_SECONDS` to `60`); a key neither reads is left unset so the guest's own handling of it shows.

The harness boots the built guest under an explicit grant policy (`evals/harness/guest.rs`). The guest reaches:

- the WASI interfaces an omnia guest imports;
- the omnia interfaces its handlers import, which the harness serves in memory or with scripted doubles (the identity and the websocket among them);
- the one upstream host the harness's scripted HTTP double answers (`api.test`).

It reaches no host variable, mount, other guest or other package, so a guest that reaches past what the harness serves is refused rather than served.

Each scenario is reported as `pass` or `fail` with its first failing step: the status answered against the one expected (with the body the guest answered), an absent or differing header or body field, a request the guest made to the upstream that no step seeds, a panic, and the last failed statement (with its SQL error) and the last `WARN`/`ERROR` event the guest logged. Every scenario runs over a fresh store, so one guest fault blocks only the scenarios that pass through it. The fields asserted are strict: the source's camelCase names, `Location` and `x-total-count` headers, and the `error` code and `state` of an error body; an error's `message` is never asserted.

### Standalone oracle mode (`--oracle`)

You can re-run the reference comparison on the candidate an existing scorecard's `run-1` build left, without invoking any model turns. A case [delivered by milestone](#milestone-delivery-plan) leaves no `run-1` build, so this mode finds nothing to read on its card; its milestones' readings are in each attempt's `milestone-<n>.fidelity.md`.

```bash
cargo run -p evals -- --oracle 2026-10-15T17-41-37Z train
cargo run -p evals -- --oracle 2026-11-07T06-05-54Z express-orders
```

`--oracle` needs a candidate its repository still holds (the published result of a passing build, or the candidate a failed verification names; see [How `--build` stages and runs](#how---build-stages-and-runs)). It exports that candidate to `run-1.oracle/` under the card's results in `.emery/eval/` and writes `run-1.oracle.md` and `run-1.oracle.log`. The export is a result: it stays, so you can edit files inside it to test manual fixes against the oracle, and deleting `target/` leaves your edits in place. Delete `run-1.oracle/` to force a fresh export of the candidate.

Every toolchain command the runner puts over an exported tree builds in a folder of that export's own under the checkout's `target/eval/exports/`, whatever `CARGO_TARGET_DIR` the environment names. An export carries its commit's timestamps, so a build folder two exports used would answer the earlier export's compiled files as fresh. While the folder stands, a repeated `--oracle` finishes in seconds. Once `target/` is deleted, the next run rebuilds from scratch and gives the same result.

---

## The small-model arm

To evaluate local models (via Ollama) or open-weight models served over an OpenAI-compatible API (such as vLLM) instead of the Cursor backend, build the engine with the `genai` feature (`emery-dev`). When `EMERY_BIN` points to a binary named `emery-dev`, the runner automatically configures `GENAI_*` environment variables.

### Building `emery-dev` (`omnia-genai`)

Compile `emery` with `--features genai` into a separate target directory and copy the binary to `../emery/target/release/emery-dev`:

```bash
cargo build --manifest-path ../emery/Cargo.toml --release --features genai --target-dir ../emery/target/genai \
  && cp ../emery/target/genai/release/emery ../emery/target/release/emery-dev
```

- Setting `GENAI_MODEL=<name>` (without a prefix) connects to an Ollama server at `GENAI_ENDPOINT`.
- Setting `GENAI_MODEL=openai::<name>` with `OPENAI_API_KEY` connects to a vLLM or OpenAI-compatible server at `GENAI_ENDPOINT` and passes the turn's JSON schema via `response_format`.

| `omnia-genai` variable | Typical small-model value | Purpose |
| --- | --- | --- |
| `EVAL_BUILD_RUNG` | `7200/600` | Sets `GENAI_TIMEOUT_SECS=7200` per turn and `GENAI_SHELL_TIMEOUT_SECS=600` per shell command. |
| `GENAI_MAX_ROUNDS` | `64` | Caps tool-use rounds per turn so stuck turns fail fast into the engine's retry loop. |
| `GENAI_MAX_CANDIDATES` | `3` | Maximum final-answer validation/correction attempts per turn. |
| `GENAI_MAX_REPEATS` | `5` | Aborts a turn if the model repeats the exact same failing or identical tool call 5 times in a row. |
| `GENAI_MAX_TOKENS` | `16384` | Maximum output tokens decoded per model round. |

### Local Ollama setup (macOS fallback)

To run `qwen3-coder:30b` locally on Apple Silicon (requires ~25 GB unified memory):

```bash
ollama pull qwen3-coder:30b
OLLAMA_CONTEXT_LENGTH=131072 OLLAMA_FLASH_ATTENTION=1 OLLAMA_KV_CACHE_TYPE=q8_0 \
  OLLAMA_KEEP_ALIVE=-1 OLLAMA_NUM_PARALLEL=1 ollama serve

# In a second shell, open, review and build through emery-dev
EMERY_BIN=../emery/target/release/emery-dev GENAI_MODEL=qwen3-coder:30b GENAI_ENDPOINT=http://127.0.0.1:11434/ \
  EVAL_RUNS=1 EVAL_BUILD_RUNG=7200/600 GENAI_MAX_ROUNDS=64 GENAI_MAX_CANDIDATES=3 \
  cargo run -p evals -- --build --target omnia express-orders

pkill -f 'ollama serve'
```

### Historical archive: Rounds G–M RunPod H200 setup

> **Archival note:** From Round F through Round M ([`evals/cards/README.md`](cards/README.md#protocol)), `omnia` evaluation rounds paired `composer-2.5` against an untrained small-model arm (`Qwen/Qwen3-Coder-Next-FP8` on a single NVIDIA H200 pod via RunPod). The untrained small-model ladder concluded at Round M when its stop rule fired, and standard `omnia` rounds now run single-arm under `emery` and `composer-2.5`. The configuration below is preserved as an archival reference for reproducing Rounds G–M or benchmarking fine-tuned checkpoints. Its wave probes ran `--resume`, which the harness no longer carries since the engine builds one assignment rather than waves of slices; reproducing them needs the harness at the commit each card records.

1. **vLLM server configuration (`/workspace/start-vllm.sh`):** Served `Qwen/Qwen3-Coder-Next-FP8` (79.7B total / 3B active parameters, FP8) on an H200 (143 GB VRAM) with vLLM `0.32.0`:
   ```bash
   vllm serve /dev/shm/Qwen3-Coder-Next-FP8 \
     --served-model-name Qwen/Qwen3-Coder-Next-FP8 \
     --host 0.0.0.0 --port 11434 \
     --max-model-len 262144 \
     --gpu-memory-utilization 0.92 \
     --enable-prefix-caching \
     --enable-prompt-tokens-details \
     --enable-auto-tool-choice \
     --tool-call-parser qwen3_coder \
     --tool-strict-level parameter
   ```
   Key flags: `--tool-strict-level parameter` enforces JSON schema constraints on tool call arguments via `xgrammar`, and `--enable-prompt-tokens-details` reports `cached_tokens` on responses.
2. **SSH tunnel (`127.0.0.1:11435 -> 127.0.0.1:11434`):** Forwarded directly over SSH under `caffeinate -dims` rather than RunPod's HTTP proxy (which terminates requests at 100 seconds):
   ```bash
   caffeinate -dims zsh -c 'while true; do
     ssh -N -L 11435:127.0.0.1:11434 -o ServerAliveInterval=30 -o ServerAliveCountMax=3 -o ExitOnForwardFailure=yes \
       -i ~/.runpod/ssh/runpodctl-ssh-key -p <port> root@<ip>
     rc=$?; echo "$(date -u +%H:%M:%SZ) tunnel closed (exit $rc); reopening in 10 s"; sleep 10
   done' &
   ```
3. **Wave probe protocol (`--resume <seed> --at <k>`):** Evaluated individual waves (`k = 2, 4` as the gate probes for `health` and `orders-reading`, followed by `k = 3, 5, 6`) over a `composer-2.5` seed card:
   ```bash
   for k in 2 4; do
     EMERY_BIN=../emery/target/release/emery-dev OPENAI_API_KEY=local \
       GENAI_MODEL=openai::Qwen/Qwen3-Coder-Next-FP8 GENAI_ENDPOINT=http://127.0.0.1:11435/v1/ \
       EVAL_RUNS=1 EVAL_JOBS=1 EVAL_BUILD_RUNG=7200/600 \
       GENAI_MAX_ROUNDS=64 GENAI_MAX_CANDIDATES=3 GENAI_MAX_REPEATS=5 GENAI_MAX_TOKENS=16384 \
       cargo run -p evals -- --resume <seed> --at $k --target omnia express-orders
   done
   ```

---

## Experiment arms

Never implement an experimental prompt or survey change behind a Cargo feature flag (`make test` runs `--all-features`, while `crates/test-programs` precompiles Wasm components with default features). Instead, build experimental arms from a detached Git worktree into `target/eval/arms/<arm>/`:

The components are build output, so they stay under `target/`. The arm's checkout builds into its own `target/`:

```bash
mkdir -p target/eval/arms/{control,subjects}
cargo build -p emery-documentation --target wasm32-wasip3 --release
cp target/wasm32-wasip3/release/emery_documentation.wasm target/eval/arms/control/

git worktree add --detach ../emery-adapters-arm HEAD
# Make experimental edits in ../emery-adapters-arm, then build:
cargo build --manifest-path ../emery-adapters-arm/Cargo.toml -p emery-documentation --target wasm32-wasip3 --release
cp ../emery-adapters-arm/target/wasm32-wasip3/release/emery_documentation.wasm target/eval/arms/subjects/

EMERY_DOCUMENTATION_WASM=target/eval/arms/subjects/emery_documentation.wasm cargo run -p evals -- orders-doc cross-cut
git worktree remove --force ../emery-adapters-arm
```

---

## Cases

Every benchmark case lives under [`evals/cases/<name>/`](cases/) with an `expected.toml` file and a `fixture/` directory.

### `expected.toml` schema

- `[[source]]`: Configures `adapter` (`typescript`, `python`, `documentation`, `intent`), `fixture` path (or inline `description`), optional `name` and authority `rank`, expected `stems`, and `[[source.surface]]` pairs (`entry`, `stem`).
- `[[requirement]]`, `[[criterion]]`, `[[decision]]`: Expected claims, each with `stem`, source `anchor` (`path#Ln` or `path#Ln-Lm`), one-line `gloss`, and `source` name.
- `[[absent]]`: Source spans (`anchor`, `gloss`) where **no** `requirement` claim should anchor (such as startup credential fetching, client construction, or signal handlers that belong in the design document rather than behavioral requirements).
- `[[behaviour]]` (multi-source cases): Expected reconciled requirements across sources, specifying contributing `claims`, and optionally how the authority rule reconciles them: `status = "conflict"` (sources tied at the top rank disagree, so the engine refuses the run as `proposal-unresolved`) or `status = "divergence"` with the outranked `loser` source (the run is staged with the winner's statement).
- `reference` (optional): Path to a hand-written Omnia reference guest, or to a scenario oracle directory holding an `oracle.toml`, for [Reference comparison](#reference-comparison).
- `[plan]` (optional): The engine's `[plan]` table (`budget`, optional `order`), under which an `omnia` build delivers the case by milestone ([Milestone delivery](#milestone-delivery-plan)). A case names a `[plan]` or a `[journey]`, not both.

### `typescript` cases

| Case | What it probes | Expected stems |
| --- | --- | --- |
| [`orders`](cases/orders/expected.toml) | Single module within the inline byte budget. | `order-service` |
| [`express-orders`](cases/express-orders/expected.toml) | Express service with bootstrap and three routers, and a 57-scenario HTTP `oracle/` over an in-memory store; delivered by milestone under `--build --target omnia` (`budget = 12`). | `start`, `orders`, `customers`, `health` |
| [`cli-jobs`](cases/cli-jobs/expected.toml) | Commander CLI with background queue workers. | `start`, `import`, `reconcile`, `nightly`, `serve`, `invoices` |
| [`api-routes`](cases/api-routes/expected.toml) | Next.js App Router API with file-path routing and no bootstrap. | `orders`, `customers`, `health` |
| [`hono-mounted`](cases/hono-mounted/expected.toml) | Hono sub-apps mounted via `app.route("/orders", orders)`. | `start`, `orders`, `customers`, `health` |
| [`fastify-demo`](cases/fastify-demo/expected.toml) | Vendored official Fastify demo (`@fastify/autoload` directory plugins and `db:*` scripts). | `start`, `home`, `api`, `auth`, `users`, `tasks`, `create-database`, `drop-database`, `migrate`, `seed-database` |
| [`nestjs-boilerplate`](cases/nestjs-boilerplate/expected.toml) | Vendored 177-module NestJS application (scale benchmark). | `start`, `auth`, `users`, `files`, `home`, `run-seed` |
| [`train`](cases/train/expected.toml) | Production Kafka XML consumer with `[[absent]]` bootstrap spans and a 22-fixture Omnia `reference/` guest (currently stale on `omnia` `0.36`). | `train-update` (`start` surveyed with 0 requirements) |

### `python` cases

| Case | What it probes | Expected stems |
| --- | --- | --- |
| [`fastapi-orders`](cases/fastapi-orders/expected.toml) | Single-module FastAPI app with routes and `__main__` guard. | `start`, `orders` |
| [`fastapi-routers`](cases/fastapi-routers/expected.toml) | Multi-router FastAPI app exceeding `INLINE_BYTES` (one seam per stem) with data file `rates.json`. | `start`, `orders`, `customers`, `health` |
| [`flask-blueprints`](cases/flask-blueprints/expected.toml) | Flask app factory at module load, two blueprints, `add_url_rule`, and a `.feature` test file. | `start`, `health`, `orders`, `auth` |
| [`django-shop`](cases/django-shop/expected.toml) | Django project with string-referenced URLs, DRF viewset `@action`s, and management command. | `start`, `orders`, `import-orders` |
| [`click-jobs`](cases/click-jobs/expected.toml) | Click command group, APScheduler job, and Celery tasks in a `src/` layout. | `start`, `import`, `reconcile`, `nightly`, `serve`, `invoices` |
| [`money-library`](cases/money-library/expected.toml) | Pure library with no bootstrap and surfaces re-exported from `__init__.py`. | `money`, `parse-csv`, `convert` |
| [`fastapi-template`](cases/fastapi-template/expected.toml) | Vendored FastAPI full-stack template (`backend/`, 20 modules). | `start`, `items`, `users`, `login`, `utils`, `private` |
| [`django-styleguide`](cases/django-styleguide/expected.toml) | Vendored HackSoft Django styleguide example (128 modules, one seam per stem). | `start`, `auth`, `users`, `errors`, `files`, `google-oauth2`, `email-send`, `debug-task`, `test-non-concurrent-task`, `setup-periodic-tasks` |

### `documentation` cases

| Case | What it probes | Expected stems |
| --- | --- | --- |
| [`orders-doc`](cases/orders-doc/expected.toml) | Single Markdown specification within the inline budget. | `orders` |
| [`stories`](cases/stories/expected.toml) | User stories across two directories where directory and subject align. | `wishlist`, `invoices` |
| [`adr`](cases/adr/expected.toml) | Five Architecture Decision Records in one `adr/` directory (five distinct subjects). | `entries`, `posting`, `amounts`, `daily-close`, `exports` |
| [`narrative`](cases/narrative/expected.toml) | Three headingless prose files anchored at line 1. | `bookings`, `returns`, `membership` |
| [`cross-cut`](cases/cross-cut/expected.toml) | Twenty documents exceeding `INLINE_BYTES`, organized by audience (`guides/`, `reference/`, `policies/`) rather than domain subject. | `membership`, `sign-in`, `password-reset`, `catalogue`, `loans`, `reservations`, `returns`, `damage`, `notifications` |
| [`nestjs-docs`](cases/nestjs-docs/expected.toml) | Real-world `docs/` tree from the vendored NestJS boilerplate. | `auth`, `files`, `serialization`, `translations`, `database`, `architecture` |

### Multi-source cases

| Case | What it probes | Expected reconciliation |
| --- | --- | --- |
| [`orders-triad`](cases/orders-triad/expected.toml) | Documentation (`docs`), TypeScript (`code`), and inline intent (`brief`) with differing stem names. | 5 shared behaviors, 2 doc-only behaviors. |
| [`orders-divergence`](cases/orders-divergence/expected.toml) | Documentation and TypeScript code disagreeing on two rules. | `divergence` on both rules: staged, the documentation winning. |
| [`orders-conflict`](cases/orders-conflict/expected.toml) | Two `documentation` sources (`docs` and `faq`) contradicting each other at equal rank. | `conflict`: refused as `proposal-unresolved`. |
| [`orders-broker`](cases/orders-broker/expected.toml) | Two ADRs naming Confluent Kafka and KeyVault alongside TypeScript code with vendor-named identifiers. | `leaks = 0`; vendor choices recorded as `decision` claims; secret surface stemmed as `secrets`. |
| [`prose-shapes`](cases/prose-shapes/expected.toml) | Receipt documentation and an inline refund brief each prescribe fields, a status outcome and a wire format, and name a feature by its format. | Three decisions per source, no decision for the named feature, and no technology leaks. Check the [accepted claims](cards/order-export.md#companion-case--prose-shapes) for the unanchored brief. |
| [`nestjs-pair`](cases/nestjs-pair/expected.toml) | `nestjs-docs` combined with the 177-module `nestjs-boilerplate` codebase. | 14 shared behaviors, 3 doc-only behaviors. |
| [`train-pair`](cases/train-pair/expected.toml) | Multi-repo pipeline combining the SOAP `connector` and Kafka `train` services into one specification. | `inbound` and `train-update` stems. |
| [`order-export`](cases/order-export/expected.toml) | A [journey](#a-journey-case-journey): emery's order-export seed in `node`'s layout, amended by an inline intent and a design note, built through `node` and four wrong-build arms, then renamed by an inline intent, built through `wrong-rename`, retried, and rebuilt. | The control publishes CSV retired, JSON counted, and permission kept byte for byte, and each arm is refused. `wrong-rename` stays refused through the engine's repair, the retry publishes the rename over the first result, and the rerun finds it published. |

### Fetching vendored fixtures

Four external open-source fixtures are gitignored and fetched at pinned commits before running scale evaluations:

```bash
mkdir -p evals/cases/{nestjs-boilerplate,fastify-demo,fastapi-template,django-styleguide}/fixture
curl -sL https://github.com/brocoders/nestjs-boilerplate/archive/9620f159eefe38f47747d02ab162852367c5472c.tar.gz \
  | tar -xz --strip-components=1 -C evals/cases/nestjs-boilerplate/fixture
curl -sL https://github.com/fastify/demo/archive/5cd560125b3c2f0d42192bc7f493e8e3b9e75e52.tar.gz \
  | tar -xz --strip-components=1 -C evals/cases/fastify-demo/fixture
curl -sL https://github.com/fastapi/full-stack-fastapi-template/archive/cb740b656d7a0a6c5e12c7bf8e50343ec94ee9c7.tar.gz \
  | tar -xz --strip-components=2 -C evals/cases/fastapi-template/fixture '*/backend'
curl -sL https://github.com/HackSoftware/Django-Styleguide-Example/archive/a70ef43d7df03706c1211d4fcfd70b4b0120ba1e.tar.gz \
  | tar -xz --strip-components=1 -C evals/cases/django-styleguide/fixture
```

---

## Reading a scorecard

Each run writes a Markdown scorecard to `.emery/eval/<card>.md` and per-run artifacts under `.emery/eval/<card>/<case>/`.

### Specification metrics

| Column | Meaning and diagnostic target |
| --- | --- |
| `recall req` / `crit` / `dec` | Fraction of expected items matched by an accepted claim overlapping the expected source anchor. Misses point to `extract.md` or the SDK's allowed anchor spans. |
| `in stem` | Fraction of matched requirements whose claim ID starts with the expected stem. |
| `stems` | `exact`, or the list of missed (`-`) and invented (`+`) stems (points to mount resolution or bootstrap rules). |
| `surfaces` | `matched/expected ~restemmed +extra`. Grades the survey turn (`survey.md` and `survey/surface.rs`). |
| `behaviours` | For multi-source cases: `met/expected`, plus `~k` split requirements and `!k` wrong merges across distinct behaviors. |
| `added` / `changed` / `retired` | The records the change adds, changes, and retires, from the `change` envelope's change list. A new target's proposal adds alone. |
| `decisions` | The proposed design's decisions. |
| `mechanism` | `named/cited`: Requirements whose statement mentions source-platform code identifiers (decorators, classes, calls) rather than platform-neutral behavior. |
| `leaks` | Count of technology names from `emery_sdk::Lexicon` appearing in accepted `requirement`/`criterion` claims or the proposal's statements and scenarios. Expected to be `0`. |
| `exit` | On a failed run, names the turn where execution stopped (`survey-*` or `evidence-*` for adapter failures; `grouping` or `spec-draft` for engine turns). |

### Build metrics (`--build`)

| Column | Meaning |
| --- | --- |
| `build` | `ok`, or the failure code the build ended with (`verify-failed`, `spec-rewritten`, `secret-detected`). |
| `build wall` | Total wall-clock time for the `emery build` process. |
| `covered` | Record IDs the build reported `covered` vs. the records it was assigned. |
| `checks` | The checks the passing verdict carried, or `k unmet` from a `verify-failed` refusal. |
| `host checks` | Independent host verification of the candidate (`ok <passed>/<total>` when install, typecheck/clippy, and tests all pass, or `✗` on the failing step); `—` where none was read. |
| `scenarios named` | `named/scenarios (p%) · k outside · u unreached · p probes` from `run-N.fidelity.md`. |

Each run's notes list the paths the build wrote, the records left uncovered, each check of the verdict with its obligation and status, the refused checks of a failed one, and every build and verify completion with its writes and shell time.

### Diagnostic notes and stability

Below the summary tables, the scorecard lists:

- Per-run missed anchors, `unreached` modules, `absent hits`, and behavior reconciliation breakdowns (`met`, `met by criterion`, `split`, `missed`, `wrong merge`, `across kinds`, `cross-source pre-merge`).
- **`requirement anchors`:** Distribution of requirement anchors across surface heads, interior lines, or outside surveyed surfaces.
- **`Budget ladder`:** Which timeout rung each run completed on.
- **`Stability`:** Cross-run agreement across the `EVAL_RUNS` repetitions for stem sets, surveyed `(entry, stem)` pairs, requirement IDs, and specification subjects.

---

## The record

The runner writes every result under `.emery/eval/`: staged cases, exported trees and your edits to them, logs, reports, and scorecards. It is gitignored and local to the checkout, and goes when the checkout goes. `target/` holds only disposable build files, which Cargo can rebuild: delete it at any time and no result is lost. Permanent experimental records live under [`evals/cards/`](cards/):

- [`cards/README.md`](cards/README.md) defines the evaluation protocol, decision rules, and an index of all completed rounds with the Git commit SHA where each scorecard was recorded.
- `cards/<programme>.md` records the hypotheses, pre-registered decision rules, and scorecard tables for each evaluation programme.

### Moving off the earlier layout (maintainer only)

Before results moved to `.emery/eval/`, the runner and the pilots wrote them under `target/`, and every Delta checkout linked its `target` to the main checkout's. An agent neither moves nor deletes any of these files. The maintainer cleans the main checkout once, in this order:

1. **Check two whole copies of this repository for uncommitted work.** They sit at `target/i269b/checkout` and `target/i269b/integrate`. This repository keeps source in directories named `target` (`tests/target/` and `evals/cases/order-export/target/`), so save anything needed from these copies before deleting anything under `target/`.
2. **In a Delta checkout whose `target` is still a link**, remove the link only, never what it points to: `test -L target && unlink target`.
3. **Delete the build folders.** Cargo marks the root of every build directory it creates with a `CACHEDIR.TAG` file, and a source directory never holds one. `find target -mindepth 2 -name CACHEDIR.TAG` lists the nested build folders, each the directory holding the file. Delete those, plus the top level's own Cargo folders, such as `debug/`, `release/`, `wasm32-wasip3/` and `wasm32-fixtures/`. They held 366 of the 380 GiB on 25 December 2026. Deleting them loses no result, so nothing has to move first.
4. **Move the results that remain.** Move them from `target/eval/`, `target/pilot-262/` and `target/i269b/` to `.emery/eval/`. The toolchain clones beside them (about 12 GiB) are copies and may go. Remove the two repository copies once step 1 has saved what they held.
