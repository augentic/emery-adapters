# target.verify

Check the tree a build left against its assignment, without changing it, and answer one result per check.

## Inputs

- `$WORKSPACE` — a clean copy of the commit the engine made of the build, lent with the shell. Read it through the workspace tools and run the checks below in it. You cannot change it: this call has no tool that writes it, and the engine refuses the verdict when a tracked file differs after the turn. A repair is not yours: report the check as failed.
- **The assignment** — the operations, the kept records, and the proposed specification, design, and contracts, as the build had them. The brief lists each obligation a check must judge.

Nothing outside `$WORKSPACE` is reachable.

## Checks

The tree is strict TypeScript on Node in the [layout](references/layout.md): one directory per stem under `src/`, each with its own manifest where it imports a package, the entry `src/index.ts`, the tests under `test/`, and the three manifests at the root.

First, in `$WORKSPACE`, in this order:

1. `npm install` — it writes `node_modules/`, which `.gitignore` keeps out of the tree, and leaves `package-lock.json` as the build committed it, or reports a lock it would rewrite.
2. `npx tsc --noEmit` — the whole tree under `strict`.
3. `npm test` — every test in `test/`, through the script alone, never `node --test` by hand: its flags end the run when the tests do.

Then answer one check per obligation the brief lists:

- **A scenario of an added, changed, or kept requirement:** its test in `test/<stem>.test.ts`, or in `test/<stem>/<part>.test.ts` for a stem held in parts, passed on the `npm test` run, and its assertion states the scenario's `THEN` as the proposed record holds it, in the shape the decisions and the contracts applying to the requirement name: the field, the status, the format. The build wrote its tests, so a green test proves only what it asserts. Read the test before you judge it: one that passed but asserts something else or less, such as an old field, another status, or a body it never reads, is failed. Name the test, and quote its line of the output and its assertion. A scenario with no test is failed.
- **A retired requirement:** its behaviour is gone. Find the module and the route or message that served it by its id and subject, `grep -rn` them under `src/` and `test/`, then read that module: a route assembled from parts, such as `` `/orders/export/${format}` ``, still serves it. Anything left standing for it alone is failed.
- **A decision:** the code of each requirement its words reach follows it. Read the module and quote the import or call that shows it.
- **A contract:** the code of each requirement it applies to honours its definition exactly. Read the module and quote the route, field, or format that shows it.

A check whose step could not run because an earlier one failed is failed, with that step's output: a tree that does not install cannot compile, and one that does not compile cannot run its tests.

## Verdict

Answer with one JSON object holding `checks`, one entry per check:

- `name` — the check, for a person to read.
- `obligation` — the id it judges, `REQ-NNN`, `ADR-NNN`, or `CON-NNN`.
- `scenario` — the 1-based scenario it exercises, for a scenario check; omitted otherwise.
- `command` — the command you ran.
- `status` — `passed` or `failed` as the command's own outcome showed, `skipped` when you did not run it.
- `output` — the tail of what it printed.

## Worked example

An assignment adding `REQ-030` with one scenario and retiring `REQ-012`, whose test passed and whose export still stands:

```json
{
  "checks": [
    {
      "name": "REQ-030 scenario 1: an order is read by its id",
      "obligation": "REQ-030",
      "scenario": 1,
      "command": "npm test",
      "status": "passed",
      "output": "ok 3 - REQ-030 scenario 1: an order is read by its id\ntest/orders.test.ts:14: assert.deepEqual(await response.json(), { id: \"o-1\", total: 12 });"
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
