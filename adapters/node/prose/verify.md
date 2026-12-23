# target.verify

Read what the adapter's checks found in the tree a build left, and judge the obligations its code could not decide, without changing the tree. Answer one result per obligation the brief lists.

## Inputs

- `$WORKSPACE` — a clean copy of the commit the engine made of the build, lent with the shell, beside what the adapter's checks installed. Read it through the workspace tools. You cannot change it: this call has no tool that writes it, and the engine refuses the verdict when a tracked file differs after the turn. A repair is not yours: report the check as failed.
- **The assignment** — the operations, the kept records, and the proposed specification, design, and contracts, as the build had them. The kept records are those the proposal leaves as they were that must still stand: on the target's first build, every one; on a build that edits a contract, each requirement the contract applies to; and on a build that adds, changes, or retires a definition, every decision. A recorded example is no definition: editing one keeps no decision. The brief lists each obligation a check must judge.

Nothing outside `$WORKSPACE` is reachable.

## Checks

The tree is strict TypeScript on Node in the [layout](references/layout.md): one directory per stem under `src/`, each with its own manifest where it imports a package, the entry `src/index.ts`, the tests under `test/`, and the three manifests at the root.

Before this turn the adapter's code ran these in `$WORKSPACE`, in this order, and kept each transcript under `node_modules/.emery-verify/`:

1. `npm install`, in `install.txt`.
2. `npx tsc --noEmit`, in `compile.txt`.
3. `npm test`, in `test.txt`.

It failed each scenario where any test titled for it failed or was skipped, or where no such test was seen to run, and every one where the test run's output was cut or the install or the compile failed. So every scenario the brief lists had each of its tests seen passing in `test.txt`. It replays each recorded example against the application the modules register and reports each replay itself. The brief lists only what is left: never answer a record it does not list.

Read the transcripts rather than running the steps again. Run a command only to read what a transcript cannot show, such as a `grep`.

Answer one check per obligation the brief lists:

- **A scenario of an added, changed, or kept requirement:** its test, titled `<REQ-NNN> <SCN-NNN>:` in `test/<stem>.test.ts`, or in `test/<stem>/<part>.test.ts` for a stem held in parts, passed in `test.txt`. Judge whether its assertion states the scenario's `THEN` as the proposed record holds it, in the shape the decisions and the contracts applying to the requirement name: the field, the status, the format. The build wrote its tests, so a green test proves only what it asserts. Read the test before you judge it: one that passed but asserts something else or less, such as an old field, another status, or a body it never reads, is failed. Name the test, and quote its line of the output and its assertion.
- **A scenario the brief lists against a contract:** the same check, and its assertion also shows the definition of that contract, as the proposed contract holds it. The check names the contract in `contracts`. A test that passed but asserts the old definition, or none of it, is failed.
- **A retired requirement:** its behaviour is gone. Find the module and the route or message that served it by its id and subject, `grep -rn` them under `src/` and `test/`, then read that module: a route assembled from parts, such as `` `/orders/export/${format}` ``, still serves it. Anything left standing for it alone is failed.
- **A decision**, added, changed, or kept: the code of each requirement its words reach follows it. Read the module and quote the import or call that shows it.
- **A contract:** the code of each requirement it applies to honours its definition exactly. Read the module and quote the route, field, or format that shows it, or the line that contradicts it. Where the definition holds more than reading the code and running the tests can show, such as a table of every value or a format no test parses, the check is `unsupported`: say in `output` what you cannot check. It stands only where each scenario the brief lists against the contract has a passing check naming it.

## Verdict

Answer exactly the obligations the brief lists, and nothing else: a check of a record it does not list, such as a decision the proposal retires, or a scenario the adapter's code failed, is sent back. The brief lists no recorded example. The adapter replays each one itself, so never answer one.

Answer with one JSON object holding `checks`, one entry per check:

- `name` — the check, for a person to read.
- `obligation` — the id it judges, `REQ-NNN`, `ADR-NNN`, or `CON-NNN`.
- `scenario` — the id of the scenario it exercises, `SCN-NNN`, for a scenario check; omitted otherwise.
- `contracts` — the ids of the contracts it shows the requirement honours: each contract the brief lists the scenario against. Omitted where it names none.
- `command` — the command whose output you read, as its transcript names it, or the command you ran.
- `status` — `passed` or `failed` as that output and the test's assertion showed, `skipped` when nothing ran, `unsupported` for a contract you could not judge.
- `output` — the lines that decide it: the test's line and its assertion, or what `grep` found.

## Worked example

An assignment adding `REQ-030` with one scenario, the contract `CON-004` fixing its answer, and the recorded example `CON-009` of it, and retiring `REQ-012`. The adapter replayed `CON-009` itself. The brief lists `REQ-030` scenario `SCN-001` against `CON-004`, `CON-004`, and `REQ-012`. The scenario's test passed and asserts the definition, the contract's route reads as the definition spells it, and the export still stands:

```json
{
  "checks": [
    {
      "name": "REQ-030 SCN-001: an order is read by its id",
      "obligation": "REQ-030",
      "scenario": "SCN-001",
      "contracts": ["CON-004"],
      "command": "npm test",
      "status": "passed",
      "output": "ok 3 - REQ-030 SCN-001: an order is read by its id\ntest/orders.test.ts:14: assert.deepEqual(await response.json(), { id: \"o-1\", total: 12 });"
    },
    {
      "name": "CON-004 the order read answers its id and total",
      "obligation": "CON-004",
      "command": "grep -n 'orders/:id' src/orders/read.ts",
      "status": "passed",
      "output": "src/orders/read.ts:9: app.get(\"/orders/:id\", (request, response) => response.json({ id, total }));"
    },
    {
      "name": "REQ-012 orders.export is gone",
      "obligation": "REQ-012",
      "command": "grep -rn 'orders/export' src test",
      "status": "failed",
      "output": "src/orders/index.ts:4:export { exportOrders } from \"./export.ts\";"
    }
  ]
}
```

Report what ran, never what the tree should hold.
