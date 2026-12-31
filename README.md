# Emery Adapters

[![CI](https://github.com/augentic/emery-adapters/actions/workflows/ci.yaml/badge.svg)](https://github.com/augentic/emery-adapters/actions/workflows/ci.yaml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

This repository houses the first-party WebAssembly (Wasm) source and target adapters for [Emery](https://github.com/augentic/emery). It is intended for contributors authoring, debugging, or evaluating Emery adapters.

## Contents

- [Do you need this repository?](#do-you-need-this-repository)
- [What an adapter is](#what-an-adapter-is)
  - [Source adapters](#source-adapters)
  - [Target adapters](#target-adapters)
- [Rust test loop](#rust-test-loop)
- [Live examples](#live-examples)
- [Graded live eval](#graded-live-eval)
- [Adapter development loop](#adapter-development-loop)
- [Troubleshooting](#troubleshooting)
- [Further reading](#further-reading)
- [License](#license)

## Do you need this repository?

- **Using Emery in a project?** You do not need to clone or build this repository. Reference any published adapter in your `emery.toml` (for example, `emery:documentation@0.12.0`). The `emery` CLI automatically downloads published releases from GitHub Container Registry (`ghcr.io/augentic/emery/<name>:<version>`) and caches them in `~/.emery/adapters`. See the [Emery documentation](https://emery.augentic.io/) to get started.
- **Authoring or debugging an adapter?** Use this workspace to edit extraction or build prompts and Rust survey/scaffolding code, run the deterministic test suites, test live runs against `examples/`, and benchmark prompt changes with `evals/`. To test a local build in an external project, copy the compiled `.wasm` artifact to `~/.emery/adapters/emery_<name>@<version>-dev.wasm`.

All adapters in this workspace share a single semantic version defined in `[workspace.package].version` in the root `Cargo.toml`.

## What an adapter is

Every adapter is a Rust crate under `adapters/<kind>` that compiles to a standalone `wasm32-wasip3` WebAssembly System Interface (WASI) component implementing the `emery:adapter` WebAssembly Interface Types (WIT) contract. Adapters are stateless and never manage revision storage or Git history directly.

### Source adapters

A source adapter implements the `source-adapter` world (`metadata` and `extract`). During `emery change`, the engine invokes `extract` for each configured source and reconciles the returned `Evidence` claims into a numbered change to the target's specification (`spec.json`), design (`design.json`), and contracts (`contracts.json`).

| Crate | Source kind | Default rank | What it extracts |
| --- | --- | --- | --- |
| `adapters/intent` | `intent` | `1` (highest) | Operator briefs and change directives as `requirement`, `criterion`, `decision`, and `retire` claims, and a `contract` where the brief requires a definition it spells out. |
| `adapters/documentation` | `documentation` | `2` | Written specifications, guides, and Architecture Decision Records (ADRs) as `requirement`, `criterion`, `decision`, and `retire` claims, and a `contract` where a document requires a definition it spells out. |
| `adapters/typescript` | `behaviour` | `3` | TypeScript and JavaScript codebases as `requirement` and `criterion` claims, plus `type`, `endpoint`, `call`, and `excerpt` claims. |
| `adapters/python` | `behaviour` | `3` | Python codebases (FastAPI, Flask, Django, Click, Celery, and libraries) as `requirement` and `criterion` claims, plus `type`, `endpoint`, `call`, and `excerpt` claims. |

The intent and documentation adapters never see the standing specification, so they never choose which record a withdrawal removes. A withdrawal named only in words (`Retire CSV order export.`) withdraws the requirement that states that behaviour. To withdraw one scenario and keep the rest of its requirement, supply its address:

1. Read the requirement and scenario IDs from `emery show spec` for the current specification.
2. Write one withdrawal per record: `Withdraw REQ-017/SCN-004.` A reason may cite other records (`Withdraw ADR-009; see REQ-017/SCN-004.`), but join no second record to it.
3. State separately whatever the withdrawal leaves stale. Restate the requirement's remaining behaviour positively, and replace a design choice in your own words (`Replace ADR-006: the only order export route is GET /orders/export/json.`). A keep (`Keep the existing authorization rules.`) preserves a behaviour but cannot revise it.

A scenario of a requirement the same change adds has no permanent address yet, so restate that addition or withdraw it whole. The qualified form needs a matching engine, as [CONTRIBUTING.md](CONTRIBUTING.md#engine-pin-and-sibling-co-development) describes.

### Target adapters

A target adapter implements the `target-adapter` world (`metadata` and `run` over `init`, `build`, and `verify`). During `emery build --change <number> --proposal <id>`, the engine hands the adapter one assignment: the requirements, decisions, and contracts the reviewed proposal adds, changes, or retires, the records it keeps, and the proposed specification as reference. A new target's tree is initialised first. The engine commits what the build left as a private candidate, then the adapter verifies a clean copy of it without changing it. A scenario check names the scenario by its `SCN-NNN` ID and the contracts it proves. A required recorded example needs a separate replay check naming the example, not a scenario. Each check records who decided it (`provenance`: `code` or `model`).

Both adapters verify in code first, through `emery_sdk::target::verify(&ctx, PROSE, decided, check)`:

- **Ordinary checks.** The adapter runs its toolchain's commands in the lent copy through the host's confined `emery:toolchain` (`VerifyContext::run`), keeps each transcript under an ignored directory, and hands the SDK each check those runs decide (`Decided::check`). The model reads only what is left, never a check code decided. Where code decides every check, no model turn opens.
- **Replays.** Each recorded example the assignment lists is replayed by the adapter's code, never the model's: it starts the service from the example's state in a fresh process, sends its request or delivers its message, and hands the SDK what followed (`Decided::observed`). The SDK compares that with the example and reports the replay check as `code`. A replay that cannot run is reported `skipped` with its reason (`Decided::skipped`), which keeps the verdict unmet. A replay is no ordinary check, and neither stands in for the other.

A passing verdict publishes the candidate to the target's result branch.

| Crate | Target output | Layout and verification |
| --- | --- | --- |
| `adapters/node` | Strict TypeScript on Node.js (`>= 22.18`) | Initializes root `package.json`, `tsconfig.json`, and `.gitignore`. Builds one workspace package per stem under `src/<stem>/` with `node:test` suites under `test/`. Verifies by running `npm install`, `npx tsc --noEmit`, and `npm test` in code: a scenario whose test failed, was skipped, or did not run is failed by code, and a model reads each passing test's assertion. Replays each request example against the application the modules' `register(app)` wire, served on loopback; one seeding or reading a store, recording upstream replies, or delivering or capturing a message, is skipped, since the layout has no interface for it. At both turns, refuses a tree that lacks a test titled `<REQ-NNN> <SCN-NNN>:` in a `*.test.ts` file for a scenario the turn answers for. |
| `adapters/omnia` | [Omnia](https://github.com/augentic/omnia) WASI HTTP & messaging guest in Rust | Initializes the [`omnia-template`](https://github.com/augentic/omnia-exemplar) workspace. Scaffolds one member crate per stem under `crates/<stem>/` with `axum` routes, messaging consumers, and `#[tokio::test]` suites. Verifies by running `cargo clippy`, `cargo test`, `cargo build --target wasm32-wasip3`, and the nightly formatter in code, then each scenario's test file alone: a scenario whose marked test passed is decided by code, one missing, ignored, or failed is failed by code, and a model reads a passing test's assertions against a contract. Replays each example through a native driver written beneath the ignored `target/`, which boots the built guest over fresh in-memory stores, recording doubles, and the example's recorded upstream replies, and reaches no network. A recorded reply with a JSON body arrives as `application/json` unless the reply names its own content type. A request with no recorded reply leaves the replay skipped, naming the request. Every recorded reply must be sendable as an HTTP response, a valid header name and value among it, or the replay is skipped before the guest runs, naming that reply. |

## Rust test loop

The automated test suites run offline and require no model API keys. All integration tests live in the root `emery-adapters` package:

- `tests/source.rs` (`tests/source/*.rs`) and `tests/target.rs` (`tests/target/*.rs`) drive each precompiled `.wasm` adapter component through the `source_extract` and `builder_build` guest drivers over `omnia_test::host` and `ScriptedModel` (`crates/test-programs` precompiles the components automatically on the first test run).
- `tests/component.rs` runs every compiled `.wasm` component end-to-end once under `omnia_test::host`.
- `tests/probe.rs` tests the WIT boundary and SDK error handling using fixture probe components.
- `tests/prose.rs` natively validates every adapter's embedded Markdown prompt corpus, relative links, and JSON worked examples.

```bash
make ci                                               # full CI gate: fmt-check, lint (host + wasm32-wasip3), test, test-docs, docs, vet, deny
cargo nextest run -p emery-adapters                   # all root suites: source, target, component, probe, and prose
cargo nextest run -p emery-adapters --test source     # source adapter scenarios over omnia_test::host
cargo nextest run -p emery-adapters --test target     # target adapter scenarios over omnia_test::host
cargo nextest run -p emery-adapters --test component  # end-to-end component smoke tests
```

## Live examples

Each directory under `examples/` contains an `emery.toml` configuration and sample inputs for running compiled adapters live through the `emery` CLI and Cursor backend. Running live examples requires a sibling `../emery` checkout (or installed `emery` binary), `cursor-sdk-bridge` on `PATH`, and `CURSOR_API_KEY`. See [examples/README.md](examples/README.md) for the complete walkthrough.

```bash
# 1. Build all Wasm adapter components in release mode
cargo build --workspace --target wasm32-wasip3 --release

# 2. Copy the built component into the local adapter cache
mkdir -p ~/.emery/adapters
cp target/wasm32-wasip3/release/emery_documentation.wasm ~/.emery/adapters/emery_documentation@0.12.0.wasm

# 3. Extract claims into a numbered change, then review it
emery change --config examples/documentation/emery.toml
emery show change 1 --config examples/documentation/emery.toml
```

## Graded live eval

The `evals/` crate is an operator-run benchmark harness that spawns the `emery` binary against real-world and synthetic fixtures in `evals/cases/`. It opens and reviews a change with `emery change` and `emery show change` multiple times per case, grades recall, surface discovery, authority status, and technology leaks against `expected.toml`, and optionally runs `emery build` of each reviewed proposal (`--build`) to grade the generated code. A journey case (`order-export`) amends a seeded target twice through `emery:node`, with real Git and HTTP. It covers wrong builds the verification must refuse, a broken build that must outlast the engine's repair, a retry that publishes, and a rerun that finds the change already published. See [evals/README.md](evals/README.md) for details.

```bash
cargo run -p evals -- orders express-orders                  # grade specific cases
cargo run -p evals -- python                                 # grade all cases for one source adapter
cargo run -p evals -- --build express-orders                 # change, review and build through emery:node
cargo run -p evals -- --build --target omnia express-orders  # change, review and build through emery:omnia
cargo run -p evals -- --build order-export                   # both order-export amendments, repair and retry
```

## Adapter development loop

1. Edit the adapter's prompts under `adapters/<kind>/prose/` or its Rust survey/scaffold logic under `adapters/<kind>/src/`.
2. Run `cargo nextest run -p emery-adapters` to verify prompt links, worked examples, and component behavior.
3. Rebuild the Wasm component and copy it to `~/.emery/adapters` to test live:

```bash
cargo build -p emery-<kind> --target wasm32-wasip3 --release
cp target/wasm32-wasip3/release/emery_<kind>.wasm ~/.emery/adapters/emery_<kind>@0.12.0.wasm
emery change --config examples/<kind>/emery.toml
```

## Troubleshooting

| Symptom | Resolution |
| --- | --- |
| `make` reports `mise` is not on `PATH` | Install [mise](https://mise.jdx.dev/getting-started.html). The root `Makefile` delegates tasks to `mise.toml` and does not install `mise` automatically. |
| `make fmt` fails | Install the nightly Rust formatter: `rustup toolchain install nightly --component rustfmt`. |
| The first `make test` takes a long time | `crates/test-programs/build.rs` precompiles all Wasm components for `wasm32-wasip3` on first run; subsequent runs are incremental. |
| Cargo patch resolution errors | Committed `[patch.crates-io]` entries fetch `augentic/emery` from Git. Use temporary local `path = "../emery/..."` overrides only when co-developing with a sibling `../emery` checkout, and never commit them. |

Report bugs or questions in [GitHub Issues](https://github.com/augentic/emery-adapters/issues).

## Further reading

- Contributor setup, prompt rules, engine pinning, and release publishing: [CONTRIBUTING.md](CONTRIBUTING.md)
- Live walkthrough (`change`, `show change`, `build`): [examples/README.md](examples/README.md)
- Live evaluation harness and scorecard metrics: [evals/README.md](evals/README.md)
- Workspace architecture and coding invariants: [AGENTS.md](AGENTS.md)

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option.
