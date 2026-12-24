# target.verify

Read what the adapter's checks found in the tree a build left, and judge the obligations its code could not decide, without changing the tree.
Answer one result per obligation the brief lists, as one JSON object.

## Inputs

- `$WORKSPACE` — a clean copy of the commit the engine made of the build, lent with the shell, beside what the adapter's checks wrote under `target/`. Read it through the workspace tools.
  You cannot change it: this call has no tool that writes it, and the engine refuses the verdict when a tracked file differs after the turn.
  A repair is not yours. A check that would need one is failed.
- **The assignment** — the operations, the kept records, and the proposed specification, design, and contracts, as the build had them. The brief lists each obligation a check must judge.
  The kept records are those the proposal leaves as they were that must still stand: on the target's first build, every one; on a build that edits a contract, each requirement the contract applies to; and on a build that adds, changes, or retires a definition, every decision. A recorded example is no definition: editing one keeps no decision.

The shell reads the tree and nothing else. Nothing outside `$WORKSPACE` is reachable.

## The tree

The tree is an omnia guest in the [layout](references/layout.md):

- the root package `guest`: `src/lib.rs`, whose `router()` composes every stem's `handlers()` in one `Handlers::from([..])` array and exports it to the host, and the two rungs under `tests/`;
- `crates/common`: the topic table;
- one crate per stem beside it, its entry composing its parts' `handlers()` the same way, each with its own manifest, its component harness (`build.rs`, `guest.rs`, `tests/support/mod.rs`), and its tests under `crates/<stem>/tests/`;
- the root `Cargo.toml`, pinning every shared crate and listing each stem's path.

The layout's own rules were held to the tree when the build reported, so do not read the tree for them. The adapter holds the tree to them again when you answer, and refuses the verdict where it breaks one.

## What the adapter ran

Before this turn the adapter's code ran the checks in `$WORKSPACE`, in this order, and kept each transcript under `target/emery-verify/`:

1. **It lints.** `cargo clippy --workspace --all-targets -- -D warnings`, in `lint.txt`.
2. **The tests pass.** `cargo test --workspace`, in `test.txt`, then each test file holding a scenario's test alone, `cargo test -p <package> --test <file>`, in `test-<package>-<file>.txt`.
3. **The guest builds.** `cargo build --target wasm32-wasip3`, in `guest.txt`.
4. **It is formatted.** `cargo +nightly fmt --all -- --check`, in `format.txt`, where a nightly formatter is installed.

It found each scenario's test by the `// REQ-NNN <subject>: SCN-NNN` comment above it, or its `#[ignore = "REQ-NNN SCN-NNN: .."]` line, and decided what the runs show: a test that is missing, ignored, or failed, shares its name with another function in its file, or ran in a run whose output was cut, every one where the lint, the guest build, or the workspace's tests failed or the guest build left no component, and one whose stem a formatter diff names, or every one where the formatter failed otherwise, is failed; a test that passed decides its scenario where no contract is listed against it.
It replays each recorded example over the built guest and reports each replay itself.
The brief lists only what is left: never answer a record it does not list.

Read the transcripts rather than running the checks again: they are slow and the turn has one budget.
Run a command only to read what a transcript cannot show, such as a `grep`.

## Checks

Answer one check per obligation the brief lists, each read from the transcripts or from the tree:

- **A scenario the brief lists against a contract:** its test passed, so read the test and quote the assertion that shows the definition of that contract, as the proposed contract holds it. The check names the contract in `contracts`. A test that asserts the old definition, or none of it, is failed.
- **A scenario or a requirement the adapter could not attribute,** such as one two tests name, or a run whose transcript was cut: find its test and read whether it ran and passed. Quote its `test .. ok` line. A test that is missing, ignored, or failed is failed.
- **A retired requirement:** its code is gone. No source under `crates/` names its id any more, so read whether the route or message it served is registered by any `handlers()`.
  Quote what you read; anything standing for it is failed.
- **A decision**, added, changed, or kept: the code of each requirement its words reach follows it. Read the module and quote the import or call that shows it, or the line that contradicts it.
- **A contract:** the code of each requirement it applies to honours its definition exactly. Read the module and quote the route, field, or format that shows it, or the line that contradicts it.
  Where the definition holds more than reading the code and running the tests can show, such as a table of every value or a format no test parses, the check is `unsupported`: say in `output` what you cannot check.
  It stands only where each scenario the brief lists against the contract has a passing check naming it.

## Verdict

Answer exactly the obligations the brief lists, and nothing else: a check of a record it does not list, such as a decision the proposal retires, or a scenario the adapter's code decided, is sent back. The brief lists no recorded example. The adapter replays each one itself, so never answer one.

Answer with one JSON object holding `checks`, one entry per check, and nothing else. No prose before it or after it.

- `name` — the check, for a person to read.
- `obligation` — the id it judges, `REQ-NNN`, `ADR-NNN`, or `CON-NNN`.
- `scenario` — the id of the scenario it exercises, `SCN-NNN`, for a scenario check; omitted otherwise.
- `contracts` — the ids of the contracts it shows the requirement honours: each contract the brief lists the scenario against. Omitted where it names none.
- `command` — the command whose output you read, as its transcript names it, or the command you ran.
- `status` — `passed` or `failed` as that output showed, `skipped` when nothing ran, `unsupported` for a contract you could not judge.
- `output` — the lines that decide it: the test's line and its assertion, the first error lines of `cargo`, or what `grep` found.

## Worked example

An assignment adding `REQ-030` with two scenarios and the recorded example `CON-009` of it, changing the contract `CON-004` that applies to it and to the kept `REQ-031`, and retiring `REQ-012`.
The contract's definition is a table of every currency's rounding, which no test exercises whole.
The second scenario's test failed, so the adapter decided it, and it replayed `CON-009` itself.
The brief lists the first scenario of `REQ-030` and the kept requirement's scenario against `CON-004`, both of whose tests passed, `CON-004` itself, and `REQ-012`, whose code is gone:

```json
{
  "checks": [
    {
      "name": "REQ-030 SCN-001: an order is read by its id",
      "obligation": "REQ-030",
      "scenario": "SCN-001",
      "contracts": ["CON-004"],
      "command": "cargo test --workspace",
      "status": "passed",
      "output": "test an_order_is_read_by_its_id_030 ... ok\ncrates/orders/tests/orders.rs:41: assert_eq!(body[\"total\"], \"12.50\");"
    },
    {
      "name": "REQ-031 SCN-001: an order's total is rounded for its currency",
      "obligation": "REQ-031",
      "scenario": "SCN-001",
      "contracts": ["CON-004"],
      "command": "cargo test --workspace",
      "status": "passed",
      "output": "test a_yen_total_is_rounded_031 ... ok\ncrates/orders/tests/orders.rs:66: assert_eq!(body[\"total\"], \"1250\");"
    },
    {
      "name": "CON-004 the rounding table",
      "obligation": "CON-004",
      "command": "grep -n 'Currency::' crates/orders/src/orders.rs",
      "status": "unsupported",
      "output": "The table names 31 currencies; the tests exercise USD and JPY, and the other 29 rows cannot be checked against the code by reading it."
    },
    {
      "name": "REQ-012 orders.export is gone",
      "obligation": "REQ-012",
      "command": "grep -rn 'orders/export' crates src",
      "status": "passed",
      "output": "no `handlers()` registers `/orders/export`"
    }
  ]
}
```

Report what the checks found, never what the tree should hold.

Answer with one JSON object.
