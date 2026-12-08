# Layout

The one shape a TypeScript tree keeps, build after build, so each stem's code has one home and the tree compiles as a whole.

## The tree

```
.gitignore
package.json             the root manifest: static, names no package of the program's
package-lock.json        written by npm install, never by hand
tsconfig.json
src/
  index.ts               the entry: one line per stem
  main.ts                the runner, where a `start` requirement says the program runs
  <stem>/
    package.json         the module's manifest: the packages its files import
    index.ts             the module: what the rest of the tree may import
    <more>.ts            the module's own files, re-exported from its index
test/
  <stem>.test.ts         one test per acceptance scenario of the stem's requirements
  <stem>/<part>.test.ts  a part's tests, for a stem held in parts
```

- `<stem>` is the first segment of a requirement's dotted id: `orders` for `orders.create`, `start` for `start.listen`.
- A stem's requirements all live in `src/<stem>/`, whichever build added them. A later build extends the directory in place, adding modules, `index.ts` re-exports, `register(app)` wiring, `package.json` dependencies, and tests beside what stands, and never creates a numbered directory (`src/<stem>-2/`, `src/<stem>/2/`).
- A tree an earlier version of this layout built may hold a stem in parts, `src/<stem>/<part>/` with the stem's `index.ts` a list of them. Keep that shape where it stands, and add a new requirement to the part its subject is nearest.
- A directory holds everything its requirements need: its files, and its manifest naming the packages they import. A file beside the `index.ts` is private to the directory until the `index.ts` re-exports it.
- Relative imports name the file with its extension: `import { createOrder } from "./create.ts";` within a directory, `import type { Order } from "../orders/index.ts";` across modules. Node runs the `.ts` files as they are, so a type-only import is spelled `import type`.
- A module imports another stem through that stem's `index.ts` alone, never a file beneath it; a part reaches a sibling part the same way, through their stem's `index.ts`.
- A module of another stem changes only for an operation of the assignment that is its own.

## The lists

`src/index.ts` is a list, one line per stem, in any order:

```ts
export * as orders from "./orders/index.ts";
export * as paymentMethods from "./payment-methods/index.ts";
export * as start from "./start/index.ts";
```

A new stem adds its line and changes no other; a retired stem's line goes with its directory. A line does nothing but re-export. The camel-cased stem is the namespace: `orders`, `paymentMethods`.

## The wiring

Where the specification has a `start` stem, its module is the program: `src/start/index.ts` exports `main()`, which builds the application the design names, wires every module into it, and runs it. The root manifest's `start` script runs `src/main.ts`, two lines written beside `main()`, byte for byte:

```ts
import { main } from "./start/index.ts";

await main();
```

A tree with no `start` stem is a library: its entry is `src/index.ts`, nothing runs it, and nothing writes `src/main.ts`.

The wiring is one surface, and the bootstrap never names a module. A module the application reaches — one that attaches routes, middleware, handlers, or subscribers — exports `register(app)`, taking the application the design names as the framework's own instance type (`import type { Express } from "express"`, a Fastify instance, a `node:http` server), and attaches its own to it. The bootstrap imports the entry whole (`../index.ts` from `src/start/`) and calls every `register` it finds, a stem's or, in a tree built in parts, a part's, in name order, since a module namespace lists its exports sorted:

```ts
import type { Express } from "express";

import * as modules from "../index.ts";

type Registering = { register: (app: Express) => void };

function registering(value: unknown): value is Registering {
  return typeof value === "object" && value !== null
    && typeof (value as Partial<Registering>).register === "function";
}

export function wire(app: Express): void {
  for (const stem of Object.values(modules)) {
    if (registering(stem)) {
      stem.register(app);
    } else if (typeof stem === "object" && stem !== null) {
      for (const part of Object.values(stem)) {
        if (registering(part)) {
          part.register(app);
        }
      }
    }
  }
}
```

So a stem wires itself into the application by exporting `register` from its own `index.ts` and its line in the entry, and never edits `src/start/` or another stem's directory to be reached; `src/start/` writes no module's files to reach it. What `main()` attaches itself — body parsing before `wire(app)`, the error handlers after it — is the bootstrap's own, in its own directory.

## The tests

`test/<stem>.test.ts` over Node's own runner, or `test/<stem>/<part>.test.ts` for a part of a stem held in parts:

```ts
import { test } from "node:test";
import assert from "node:assert/strict";

import { createOrder } from "../src/orders/index.ts";

test("REQ-001 scenario 1: an order with no items is refused", () => {
  assert.throws(() => createOrder("o-1", []), RangeError);
});
```

One `test` per acceptance scenario, named `<REQ-NNN> scenario <n>: <what it shows>` so the verification finds it by the requirement and the scenario's number, its `WHEN` the arrangement and its `THEN` the assertion. A test reaches the module through its `index.ts`, as any other module would.

A test drives an HTTP application through a server listening on port `0` and `fetch` against the port it took, closed when the test ends, never a hand-built socket or a call into the framework's request handling. A service the tree does not run — a database, a broker, a cache — is reached through a fake in place of its client, handed to the module in the test's arrangement, never a live connection: a client that retries a connection forever is a test that never ends.

## The manifests

The three root manifests are scaffolded byte for byte as below when the repository is initialised, before the first build, so every build finds them in the tree and none writes or edits one: the root `package.json` names the toolchain and no package of the program's, and nothing is ever added to it, not a dependency and not a script. Its `workspaces` makes each stem's directory, and each part's in a tree built in parts, a package of its own, so the packages a directory's files import are named in that directory's own `package.json`. `npm install` at the root installs every such manifest's packages into the root `node_modules`, where every file of the tree resolves them.

`package.json`:

```json
{
  "name": "app",
  "private": true,
  "type": "module",
  "workspaces": ["src/*", "src/*/*"],
  "scripts": {
    "check": "tsc --noEmit",
    "test": "node --test --test-force-exit --test-timeout=5000 'test/**/*.test.ts'",
    "start": "node src/main.ts"
  },
  "devDependencies": {
    "@types/node": "^24",
    "typescript": "^5.8"
  }
}
```

`src/<stem>/package.json`, written with the packages the stem's files import — the `@types/*` package of one that ships no types beside it — and nothing when the files import Node's own modules and the tree's own modules alone:

```json
{
  "name": "@app/orders",
  "private": true,
  "type": "module",
  "dependencies": {
    "express": "^5",
    "@types/express": "^5"
  }
}
```

`tsconfig.json`:

```json
{
  "compilerOptions": {
    "strict": true,
    "target": "ES2022",
    "module": "NodeNext",
    "moduleResolution": "NodeNext",
    "allowImportingTsExtensions": true,
    "verbatimModuleSyntax": true,
    "erasableSyntaxOnly": true,
    "noEmit": true,
    "types": ["node"],
    "skipLibCheck": true
  },
  "include": ["src", "test"]
}
```

`.gitignore`:

```
node_modules/
dist/
.emery/
```

`erasableSyntaxOnly` holds the code to what Node runs without a compile step: no `enum`, no `namespace`, no parameter properties on a constructor. `noEmit` with `allowImportingTsExtensions` lets every import name its `.ts` file. `tsc --noEmit` passing means `node` runs the tree as it stands. The test script's `--test-force-exit` ends the run when the tests do, whatever a test left open — a client retrying a connection, a server listening — and `--test-timeout` fails a test after five seconds rather than waiting on it; the tests are run through the script alone, never `node --test` by hand.
