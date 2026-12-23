# target.verify

Check the tree a build left against its assignment, without changing it.
Run the checks. Answer one result per check, as one JSON object, the verdict.

## Inputs

- `$WORKSPACE` — a clean copy of the commit the engine made of the build, lent with the shell. Read it through the workspace tools. Run the checks in it.
  You cannot change it: this call has no tool that writes it, and the engine refuses the verdict when a tracked file differs after the turn.
  A repair is not yours. A check that would need one is failed.
- **The assignment** — the operations, the kept records, and the proposed specification, design, and contracts, as the build had them. The brief lists each obligation a check must judge.
  The kept records are those the proposal leaves as they were that must still stand: on the target's first build, every one; on a build that edits a contract, each requirement the contract applies to and every decision.

The shell runs the checks and nothing else. Nothing outside `$WORKSPACE` is reachable.

## The tree

The tree is an omnia guest in the [layout](references/layout.md):

- the root package `guest`: `src/lib.rs`, whose `router()` composes every stem's `handlers()` in one `Handlers::from([..])` array and exports it to the host, and the two rungs under `tests/`;
- `crates/common`: the topic table;
- one crate per stem beside it, its entry composing its parts' `handlers()` the same way, each with its own manifest, its component harness (`build.rs`, `guest.rs`, `tests/support/mod.rs`), and its tests under `crates/<stem>/tests/`;
- the root `Cargo.toml`, pinning every shared crate and listing each stem's path.

The layout's own rules were held to the tree when the build reported, so do not read the tree for them. The adapter holds the tree to them again when you answer, and refuses the verdict where it breaks one.

## Checks

Run these in `$WORKSPACE`, in this order, and read what each prints:

1. **It lints.** `cargo clippy --workspace --all-targets -- -D warnings`.
   The first cargo run resolves the workspace and may write `target/`, which `.gitignore` keeps out.
2. **The tests pass.** `cargo test --workspace`: every stem's component suite and the two root rungs.
   A panic in `tests/routes.rs` naming an overlapping route is two handlers routing one path with one method.
   A panic in `tests/messaging.rs` naming a duplicate topic is two consumers of one topic.
3. **The guest builds.** `cargo build --target wasm32-wasip3`, and `target/wasm32-wasip3/debug/guest.wasm` exists.
4. **It is formatted.** `cargo +nightly fmt --all -- --check`, where `rustup run nightly rustfmt --version` succeeds.

A step that cannot run because an earlier one failed takes that step's output: a tree that does not compile cannot run its tests or build the guest.
A lint failure alone leaves the tests and the guest build worth running.
The checks are slow and the turn has one budget: run each once.

Then answer one check per obligation the brief lists, each read from what those runs printed or from the tree:

- **A scenario of an added, changed, or kept requirement:** its test under `crates/<stem>/tests/` passed on the `cargo test --workspace` run.
  The test sits under the `// REQ-NNN <subject>: SCN-NNN` comment naming the requirement and the scenario's id, or an `#[ignore = "REQ-NNN SCN-NNN: .."]` line.
  Quote its `test .. ok` line. A scenario whose test is missing, ignored, or failed is failed.
  Where the lint, the guest build, or the formatter failed, a scenario check of a stem that step names is failed too, with that step's output.
- **A scenario the brief lists against a contract:** the same check, and the test's assertions also show the definition of that contract, as the proposed contract holds it. Read the test and quote the assertion. The check names the contract in `contracts`. A test that passed but asserts the old definition, or none of it, is failed.
- **A retired requirement:** its code is gone. `grep -rn 'REQ-NNN' crates src` names nothing, and the route or message it served is registered by no `handlers()`.
  Quote what `grep` printed; anything standing for it is failed.
- **A decision**, added, changed, or kept: the code of each requirement its words reach follows it. Read the module and quote the import or call that shows it, or the line that contradicts it.
- **A contract:** the code of each requirement it applies to honours its definition exactly. Read the module and quote the route, field, or format that shows it, or the line that contradicts it.
  Where the definition holds more than reading the code and running the tests can show, such as a table of every value or a format no test parses, the check is `unsupported`: say in `output` what you cannot check.
  It stands only where each scenario the brief lists against the contract has a passing check naming it.

## Verdict

Answer exactly the obligations the brief lists, and nothing else: a check of a record it does not list, such as a decision the proposal retires, is sent back. The brief lists no recorded example. The adapter reports each example's replay itself, so never answer one.

Answer with one JSON object holding `checks`, one entry per check, and nothing else. No prose before it or after it.

- `name` — the check, for a person to read.
- `obligation` — the id it judges, `REQ-NNN`, `ADR-NNN`, or `CON-NNN`.
- `scenario` — the id of the scenario it exercises, `SCN-NNN`, for a scenario check; omitted otherwise.
- `contracts` — the ids of the contracts it shows the requirement honours: each contract the brief lists the scenario against. Omitted where it names none.
- `command` — the command you ran.
- `status` — `passed` or `failed` as the command's own outcome showed, `skipped` when you did not run it, `unsupported` for a contract you could not judge.
- `output` — the tail of what it printed: the test's line, the first error lines of `cargo`, or what `grep` found.

## Worked example

An assignment adding `REQ-030` with two scenarios, changing the contract `CON-004` that applies to it and to the kept `REQ-031`, and retiring `REQ-012`.
The brief lists every scenario of both requirements against `CON-004`, and `CON-004` itself.
The contract's definition is a table of every currency's rounding, which no test exercises whole.
The first scenario's test passed; the second's failed; the kept requirement's test passed; the retired requirement's code is gone:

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
      "name": "REQ-030 SCN-002: an unknown order is not found",
      "obligation": "REQ-030",
      "scenario": "SCN-002",
      "contracts": ["CON-004"],
      "command": "cargo test --workspace",
      "status": "failed",
      "output": "test an_unknown_order_is_requested_030 ... FAILED: expected 404, got 200"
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
      "command": "grep -rn 'REQ-012' crates src",
      "status": "passed",
      "output": ""
    }
  ]
}
```

Report what the checks found, never what the tree should hold.

Answer with one JSON object.
