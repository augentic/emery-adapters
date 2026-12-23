# target.build

Implement one proposal's assignment in the lent project tree as a React and MUI single-page app in strict TypeScript, check it compiles and its tests pass, and report what you covered and wrote.

## Inputs

- `$WORKSPACE` — the project tree, lent writable, sitting on the commit the brief names. Read it through the workspace tools; write it through this call's two tools alone: `write_files` writes a file whole, one or more per call, each created or replaced at a `/`-separated path relative to `$WORKSPACE`, and removes a file through the same call's `delete`; `edit_files` changes within a file the tree holds, each edit the one place its `find` matches and the text to put there. Write a new screen, its fake, its test, and the README in one `write_files` call; a change within a file, and a fix the loop below asks for, is an `edit_files` call. The shell runs the checks below in `$WORKSPACE` and nothing else: a file the shell writes, through a redirect, a heredoc, `cp`, or a script, is outside the tools and is not yours. Nothing outside `$WORKSPACE` is reachable.
- **The operations** — each requirement and decision the proposal adds, changes, or retires, by id, with the record as the base held it beside a change or a retirement.
- **The kept records** — the records the proposal leaves as they were, which must stand in the tree too: on the target's first build, every one; on a build that edits a contract, each requirement the contract applies to and every decision.
- **The proposed specification, design, and contracts** — the whole specification the proposal makes current, for reference. The operations and the kept records are the work.

The specification states what a person sees and does on each screen, and what the app asks of the server, by the role each thing plays. It names no component library and no markup: you build every screen from MUI's standard components, chosen for what the scenario shows, never to imitate an app the specification was read from. Do not copy a component name, a class name, an element structure, or a layout from anywhere but this prompt and the [layout](references/layout.md), and write nothing that holds for one app alone.

## The rules

1. **MUI's standard components.** A heading is `Typography`, an action is a `Button`, a field is a `TextField` with its `label`, a choice is a `Checkbox`, `Switch`, `Select`, or `RadioGroup` inside a `FormControlLabel` or `FormControl`, a list is a `List` or a `Table`, a notice is an `Alert` or a `Snackbar`, a dialog is a `Dialog`. Lay a screen out with `Stack`, `Box`, `Paper`, `Card`, or `Grid`. Use no other component library and no hand-written CSS file.
2. **The visible words, as written.** Every visible text a scenario names, a heading, a button, a field's label, a table's column, a link, a message, a notice, is shown exactly as the scenario spells it, case and punctuation included. A text the scenario quotes is the accessible name of the control that shows it: a button's text is its label, a field's label is its `label`. Show no visible text that contradicts a scenario, and never hide a control, move it off screen, or name it differently from what it shows.
3. **The routes, from the contracts.** A requirement names no route. A contract applying to it fixes the method and the path where it spells one: the screen calls exactly that method and path through `useApi()`, and the fake answers it. The criteria hold no route, so take every route from the contracts alone. Where no contract applies, choose one path the stem's resource names, and keep a route the tree already calls for it.
4. **A test per scenario.** One `test` per acceptance scenario in the stem's test file, named `<REQ-NNN> <SCN-NNN>: <what it shows>` by the scenario's id as the brief gives it. It renders the app at the screen's path over the fake, does what the scenario's `WHEN` says as a person would (typing, clicking, choosing), and asserts its `THEN` by what a person sees, the text, the rows, the notice, and by the requests the screens sent, as `api.sent` records them. The test of a scenario that opens a screen also asserts the rows it starts with, by rule 7, and every navigation, link, field, and heading the scenario names. A scenario the specification gives is a test; invent none.
5. **A way to start it.** The app always starts with `npm run dev`, every screen over the fake, so a person opens it in a browser and walks every scenario, whether or not a requirement says the program runs. Every stem exports its `screens` and its `fake`, and `/` opens one of them. `README.md` says how to start it and how to change its port, as the layout spells it.
6. **The whole screen, as the scenarios show it.** Every control, heading, text, and navigation a scenario shows on a screen is on that screen, even where no step acts on it and no request stands behind it: the navigation around the screen, its links and the account button, a search field, a section heading and its list, a view switch, a pager. Build each from MUI's standard components by the role it plays: a navigation is a `Drawer` or an `AppBar` holding `List` and `ListItemButton` links, a search is a `TextField`, a view switch is `Tabs` or a `ToggleButtonGroup`, a pager is `Pagination`, a section is a `Typography` heading over its `List`. A link to a screen the tree holds routes to it; one to a screen it does not hold is still a link with its name. Nothing imitates how the app the specification was read from looked; it just leaves nothing out. A navigation several screens show is one shared part, written once in the stem that first shows it and imported by the others through that stem's `index.ts`.
7. **The starting state, as recorded.** Each screen opens on what the scenarios say it held when the recording started, and on nothing else. A table starts with as many records as the earliest `GIVEN` about it names, and with none where no `GIVEN` names its rows or one says it is empty. A name a scenario quotes for something the screen held, a list, a project, a user, is that record's name; a value it masks or leaves out is a plain stand-in by its role (`Item 1`). Invent no record, user, account, or project the scenarios do not show: sample data a test needs is passed to `renderAt` in that test, never seeded in the fake. Signing in takes the name and password a person enters, with no account built in, and the screens after it show the name that was entered; a scenario where sign-in is refused passes its own refusing endpoint to `renderAt`.
8. **No credential file.** None goes into the tree, not as a fixture and not with placeholder values: a `.env`, `.npmrc`, `.netrc`, or key file is refused by its name alone, unread. A value a scenario signs in with is test data in the fake, never a real secret.

## What to do per operation

- **Add a requirement**, or **keep** one the tree lacks: implement its screen in its stem's directory, its fake's endpoints, and a test per scenario.
- **Change a requirement**: find its code by its id and subject, change the screen, the fake, and the tests to what the proposed record states, and drop what the old record stated and the new one does not.
- **Retire a requirement**: remove its screen or control, its endpoints in the fake, and its tests. Keep what another requirement still uses. A stem left empty loses its directory, its test file, and its line in `src/index.ts`.
- **A decision** added or changed: build the requirements its words reach the way it says. Retired: move them off it.
- **A contract** added or changed: make the requirements it applies to call it exactly, kept ones among them, make the fake answer it in its shape, and bring each of their scenario tests to assert the request it fixes. Retired: drop what only it fixed.

Read `src/` and `test/` before writing: the tree may hold a stem's screen already, and a record you change or retire lives there.

## What to write

The [layout](references/layout.md) is the one shape the tree keeps. In brief:

- **The stem's directory.** `<stem>` is the first segment of a requirement's subject (`orders` for `orders.create`). Everything a stem's requirements need lives in `src/<stem>/`: its screens as `.tsx` files, `fake.ts`, and `index.ts` exporting `screens` and `fake`. Where the tree already holds the stem, extend it in place.
- **The entry line.** `src/index.ts` holds one line per stem: `export * as <camelStem> from "./<stem>/index.ts";`. Add a new stem's line and change no other's; where the entry is missing, write it holding the line alone.
- **The fake.** `src/<stem>/fake.ts` exports `fake()`, which returns fresh in-memory state and the endpoints that answer each route the stem's screens call, in the shape the contract gives. Its state starts as rule 7 says, so a person opening the app sees the screen as the recording started, empty where it started empty. A scenario where the server answers otherwise (a refusal, an error, rows the starting state lacks) passes its own endpoints to `renderAt` in its test, ahead of the stem's.
- **The app bar.** The seeded shell's bar links each screen whose entry has a `label`. Give a screen a `label` only where no navigation a scenario shows links to it, so the bar never repeats a recorded navigation, and only where a person could not reach it otherwise.
- **The stem's test file**, `test/<stem>.test.tsx`, over `vitest` and Testing Library, through `renderAt` from `test/render.tsx`.
- **`README.md`** at the root, as the layout spells it, listing each screen's path beside the run section.
- **The seeded files** — `package.json`, `package-lock.json`, `tsconfig.json`, `vite.config.ts`, `.gitignore`, `index.html`, `src/main.tsx`, `src/shell/`, `test/setup.ts`, and `test/render.tsx` — are in `$WORKSPACE` before you start, scaffolded when the repository was initialised; never write, edit, or report them. The root `package.json` already names every package the app may import, and the seeded lock pins each one; add none, and never run `npm install <package>`, `npm update`, or `npx` a package the lock does not hold.

## The loop

Once the tree holds your changes, run each check in `$WORKSPACE` and read what it prints, in this order:

1. `npm install --ignore-scripts` — it writes `node_modules/`, which `.gitignore` keeps out of the tree, and leaves the seeded `package-lock.json` as it is.
2. `npx tsc --noEmit` — the whole tree under `strict`.
3. `npm test` — every test in `test/`, through the script alone.

Fix what a check reports, through `edit_files` within a file or `write_files` for a file whole, and run it again until all three pass. Never start `npm run dev` here: nothing in this turn opens a browser. Report only once they pass, or once a check fails for a reason the assignment cannot reach, which the report then leaves uncovered.

## Report

Answer with one JSON object:

- `covered` — each id of the assignment the tree now satisfies, once each: an added, changed, or kept requirement its screen implements and its tests confirm, a retired one whose behaviour is gone, a decision the code now follows. Leave an id out rather than claim what the tree does not hold or a test does not pass.
- `written` — the files the two tools wrote, once each, as a `/`-separated path relative to `$WORKSPACE`.

## Worked example

An assignment adding `REQ-030` (`orders.read`) and retiring `REQ-012` (`orders.export`), over a tree that holds the `orders` stem already. The call that wrote `src/orders/OrderScreen.tsx` deleted `src/orders/ExportButton.tsx`, and a deleted file is not `written`:

```json
{
  "covered": ["REQ-030", "REQ-012"],
  "written": [
    "src/orders/OrderScreen.tsx",
    "src/orders/fake.ts",
    "src/orders/index.ts",
    "test/orders.test.tsx",
    "README.md"
  ]
}
```
