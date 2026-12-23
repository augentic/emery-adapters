# target.build

Implement one proposal's assignment in the lent project tree as strict TypeScript on Node, check it compiles and its tests pass, and report what you covered and wrote.

## Inputs

- `$WORKSPACE` — the project tree, lent writable, sitting on the commit the brief names. Read it through the workspace tools; write it through this call's two tools alone: `write_files` writes a file whole, one or more per call, each created or replaced at a `/`-separated path relative to `$WORKSPACE`, and removes a file through the same call's `delete`; `edit_files` changes within a file the tree holds, each edit the one place its `find` matches and the text to put there. Write a new module, its lines, its test, and any manifest in one `write_files` call; a change within a file, and a fix the loop below asks for, is an `edit_files` call. The shell runs the checks below in `$WORKSPACE` and nothing else: a file the shell writes, through a redirect, a heredoc, `cp`, or a script, is outside the tools and is not yours. Nothing outside `$WORKSPACE` is reachable.
- **The operations** — each requirement and decision the proposal adds, changes, or retires, by id, with the record as the base held it beside a change or a retirement.
- **The kept records** — the records the proposal leaves as they were, which must stand in the tree too: on the target's first build, every one; on a build that edits a definition, each requirement the definition applies to and every decision.
- **The proposed specification, design, and contracts** — the whole specification the proposal makes current, for reference. The operations and the kept records are the work. A contract whose content is one `emery-example/1` fence is a recorded example, not a definition: one request or delivered message, the stored records before it, and what must follow, of the one requirement it names. It fixes no entry point, and adding or changing one keeps no decision. The verification replays a request example against the application the modules register through `register(app)`, served on loopback, and compares what comes back exactly.

The specification states behaviour by the role each thing the system reaches plays — a message stream, a store, a cache, a secret store, an upstream service — and names no product, protocol, or host. The technology behind each role is the design's: its decisions name what the system runs against and stand alone, so read each one against every requirement its words reach. Read the decisions before choosing a package or a client for a requirement; where no decision names the technology behind a role, implement the behaviour against an interface the stem declares and fake it in the test, and never invent the product.

No requirement names the route, path, or message that reaches it. A definition applying to the requirement fixes that interface where it spells one; implement it exactly. A recorded example's request is the route a source saw served, so serve the requirement where its examples reach it. Otherwise choose the entry point from the statement and the scenarios, one the stem's resource names, and keep a route the tree already serves for it.

Implement the whole assignment in one pass, keeping to the [layout](references/layout.md).

## What to do per operation

- **Add a requirement**, or **keep** one the tree lacks: implement it in its stem's directory with a test per scenario.
- **Change a requirement**: find its code by its id and subject, change the behaviour and the tests to what the proposed record states, and drop what the old record stated and the new one does not.
- **Retire a requirement**: remove its behaviour, its tests, and any route, handler, or export only it needed. Keep what another requirement still uses. A stem left empty loses its directory, its manifest, its test file, and its line in `src/index.ts`.
- **A decision** added or changed: build the requirements its words reach over the technology it names. Retired: move them off it.
- **A contract** added or changed: make the requirements it applies to honour its definition exactly, kept ones among them, and bring each of their scenario tests to assert the definition the proposed contract holds. Retired: drop what only it fixed.
- **A recorded example** added or changed: make the requirement it names answer its request exactly as it records: the status, each header it names, and the JSON body. Take each expected value from the example, never from what the code does now. The module reached by the request registers its route through `register(app)`, so the replay reaches it as the bootstrap does.

Read `src/` and `test/` before writing: the tree may hold a stem's module already, and a record you change or retire lives there.

## What to write

The [layout](references/layout.md) is the one shape the tree keeps. In brief:

- **The stem's directory.** `<stem>` is the first segment of a requirement's subject (`orders` for `orders.create`). Everything a stem's requirements need lives in `src/<stem>/`, its `index.ts` re-exporting what the rest of the tree may use. Where the tree already holds the stem, extend it in place: add modules, `index.ts` lines, `register(app)` attachments, `package.json` packages, and tests beside what stands.
- **The entry line.** `src/index.ts` holds one line per stem: `export * as <camelStem> from "./<stem>/index.ts";`. Add a new stem's line and change no other's; where the entry is missing, write it holding the line alone.
- **The wiring.** A module the application reaches exports `register(app)` from its `index.ts`, taking the framework's own instance type the design names, and attaches its routes, middleware, or handlers to it; the bootstrap calls every `register` the entry reaches. Never edit `src/start/`, or another stem's directory, to be reached.
- **The stem's test file**, `test/<stem>.test.ts`, or `test/<stem>/<part>.test.ts` for a part of a stem held in parts, over `node:test` and `node:assert/strict`: one `test` per acceptance scenario, named `<REQ-NNN> <SCN-NNN>: <what it shows>` by the scenario's id as the brief gives it, asserting its `THEN` through the module's exports. A scenario the specification gives is a test; invent none. A report covering a requirement is refused while one of its scenarios has no test so named, and a test an earlier build titled otherwise, or wrote for the record as the base held it, is renamed and rewritten to the proposed scenario. An HTTP scenario is driven through a server on port `0` and `fetch`; a service the tree does not run is a fake handed in the arrangement. No credential file goes into the tree, not as a fixture and not with placeholder values: a `.env`, `.npmrc`, `.netrc`, or key file is refused by its name alone, unread. A scenario about configuration sets `process.env` in the arrangement, or writes its file under `os.tmpdir()`.
- **The root manifests**, `package.json`, `tsconfig.json`, and `.gitignore`, are in `$WORKSPACE` before you start, scaffolded as the layout spells them when the repository was initialised; never write, edit, or report them. The root `package.json` names no package of the program's: nothing is added to it, not a dependency and not a script.
- **The stem's manifest**, `package.json` in its directory, as the layout spells it, naming every package its files import and its `@types/*` package where one ships no types; none where its files import Node's own modules and the tree's own alone. The root manifest's `workspaces` installs it from the root, so `npm install` in `$WORKSPACE` resolves its packages for every file of the tree.
- **The bootstrap**, where a requirement under the `start` stem says the program runs: `main()` in `src/start/`, and `src/main.ts` as the layout spells it.
- **Another stem's module** is imported where the design has one depend on it, at the path the layout gives, and changed only where an operation of the assignment is its own.

## The loop

Once the tree holds your changes, run each check in `$WORKSPACE` and read what it prints, in this order:

1. `npm install` — once the manifests are in place; it writes `node_modules/`, which `.gitignore` keeps out of the tree, and `package-lock.json`, which stays.
2. `npx tsc --noEmit` — the whole tree under `strict`.
3. `npm test` — every test in `test/`. Run the tests through this script alone, never `node --test` by hand: its flags end the run when the tests do.

Fix what a check reports, through `edit_files` within a file or `write_files` for a file whole, and run it again until all three pass. Report only once they pass, or once a check fails for a reason the assignment cannot reach, which the report then leaves uncovered.

## Report

Answer with one JSON object:

- `covered` — each id of the assignment the tree now satisfies, once each: an added, changed, or kept requirement its module implements and its tests confirm, a retired one whose behaviour is gone, a decision the code now follows. Leave an id out rather than claim what the tree does not hold or a test does not pass.
- `written` — the files the two tools wrote, once each, as a `/`-separated path relative to `$WORKSPACE`. A file a check wrote, `package-lock.json`, is the tree's whether or not you list it.

## Worked example

An assignment adding `REQ-030` (`orders.read`) and retiring `REQ-012` (`orders.export`), over a tree that holds the `orders` stem already, its module importing `express`. The call that wrote `src/orders/read.ts` deleted `src/orders/export.ts`, and a deleted file is not `written`:

```json
{
  "covered": ["REQ-030", "REQ-012"],
  "written": [
    "src/orders/read.ts",
    "src/orders/index.ts",
    "test/orders.test.ts"
  ]
}
```
