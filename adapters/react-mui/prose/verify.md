# target.verify

Check the tree a build left against its assignment, without changing it, and answer one result per check.

## Inputs

- `$WORKSPACE` — a clean copy of the commit the engine made of the build, lent with the shell. Read it through the workspace tools and run the checks below in it. You cannot change it: this call has no tool that writes it, and the engine refuses the verdict when a tracked file differs after the turn. A repair is not yours: report the check as failed.
- **The assignment** — the operations, the kept records, and the proposed specification, design, and contracts, as the build had them. The kept records are those the proposal leaves as they were that must still stand: on the target's first build, every one; on a build that edits a contract, each requirement the contract applies to and every decision. The brief lists each obligation a check must judge.

Nothing outside `$WORKSPACE` is reachable.

## Checks

The tree is a React and MUI single-page app in strict TypeScript in the [layout](references/layout.md): one directory per stem under `src/`, each exporting its `screens` and its `fake`, the entry `src/index.ts`, the seeded shell, the tests under `test/`, and the README at the root.

First, in `$WORKSPACE`, in this order:

1. `npm install --ignore-scripts` — it writes `node_modules/`, which `.gitignore` keeps out of the tree, and leaves the seeded `package-lock.json` as the build committed it, or reports a lock it would rewrite.
2. `npx tsc --noEmit` — the whole tree under `strict`.
3. `npm test` — every test in `test/`, through the script alone.

Never start `npm run dev`: this turn opens no browser.

Then answer one check per obligation the brief lists:

- **A scenario of an added, changed, or kept requirement:** its test, titled `<REQ-NNN> <SCN-NNN>:` in `test/<stem>.test.tsx`, passed on the `npm test` run, and it shows the scenario's `THEN` as the proposed record holds it, by what a person sees and by what the app sent. Judge it by the visible result, the words, the rows, the notice, as the scenario spells them, and by the request in `api.sent`, the method, the path, and the body, in the shape the contracts applying to the requirement name. Do not judge it by a component's name, a role's name, or an element structure: a scenario's text shown in a `Typography`, a cell, or an `Alert` is the same result. The build wrote its tests, so a green test proves only what it asserts. Read the test before you judge it: one that passed but asserts something else or less, such as other words, another route, or a request it never reads, is failed. Name the test, and quote its line of the output and its assertion. A scenario with no test is failed. A scenario that opens a screen is also failed where that screen leaves out a navigation, a link, a field, or a heading the scenario names, or where the fake starts it with a record, a user, or an account no scenario shows: read the screen and `fake.ts` and quote the line.
- **A scenario the brief lists against a contract:** the same check, and its assertion also shows the request that contract fixes, as the proposed contract holds it. The check names the contract in `contracts`. A test that passed but asserts another route, or none, is failed.
- **A retired requirement:** its behaviour is gone. Find the screen, the control, and the route that served it by its id and subject, `grep -rn` them under `src/` and `test/`, then read that file: a path assembled from parts, such as `` `/orders/export/${format}` ``, still calls it. Anything left standing for it alone is failed.
- **A decision**, added, changed, or kept: the code of each requirement its words reach follows it. Read the screen and quote the line that shows it.
- **A contract:** the code of each requirement it applies to calls it exactly, and the fake answers it. Read the screen and quote the `useApi()` call that shows the method and path, or the line that contradicts it. Where the definition holds more than reading the code and running the tests can show, such as a table of every value or a format no test parses, the check is `unsupported`: say in `output` what you cannot check. It stands only where each scenario the brief lists against the contract has a passing check naming it.

A check whose step could not run because an earlier one failed is failed, with that step's output: a tree that does not install cannot compile, and one that does not compile cannot run its tests.

## Verdict

Answer exactly the obligations the brief lists, and nothing else: a check of a record it does not list, such as a decision the proposal retires, is sent back. The brief lists no recorded example. The adapter reports each example's replay itself, so never answer one.

Answer with one JSON object holding `checks`, one entry per check:

- `name` — the check, for a person to read.
- `obligation` — the id it judges, `REQ-NNN`, `ADR-NNN`, or `CON-NNN`.
- `scenario` — the id of the scenario it exercises, `SCN-NNN`, for a scenario check; omitted otherwise.
- `contracts` — the ids of the contracts it shows the requirement honours: each contract the brief lists the scenario against. Omitted where it names none.
- `command` — the command you ran.
- `status` — `passed` or `failed` as the command's own outcome showed, `skipped` when you did not run it, `unsupported` for a contract you could not judge.
- `output` — the tail of what it printed.

## Worked example

An assignment adding `REQ-030` with one scenario and the contract `CON-004` fixing the request it sends, and retiring `REQ-012`. The brief lists `REQ-030` scenario `SCN-001` against `CON-004`. Its test passed, the screen calls the contract's route as the definition spells it, and the export button still stands:

```json
{
  "checks": [
    {
      "name": "REQ-030 SCN-001: an order is shown by its id",
      "obligation": "REQ-030",
      "scenario": "SCN-001",
      "contracts": ["CON-004"],
      "command": "npm test",
      "status": "passed",
      "output": "✓ test/orders.test.tsx > REQ-030 SCN-001: an order is shown by its id\ntest/orders.test.tsx:12: expect(api.sent).toContainEqual({ method: \"GET\", path: \"/orders/o-1\" });"
    },
    {
      "name": "CON-004 the order read is called by its id",
      "obligation": "CON-004",
      "command": "grep -n 'api(\"GET\"' src/orders/OrderScreen.tsx",
      "status": "passed",
      "output": "src/orders/OrderScreen.tsx:14: void api(\"GET\", `/orders/${id}`).then(show);"
    },
    {
      "name": "REQ-012 orders.export is gone",
      "obligation": "REQ-012",
      "command": "grep -rn 'orders/export' src test",
      "status": "failed",
      "output": "src/orders/ExportButton.tsx:9: void api(\"GET\", `/orders/export/${format}`);"
    }
  ]
}
```

Report what ran, never what the tree should hold.
