# Layout

The one shape a React and MUI tree keeps, build after build, so each stem's screens have one home, the tree compiles as a whole, and a person can start it and walk every screen.

## The tree

```
.gitignore               seeded
package.json             seeded: names every package the app may import
package-lock.json        seeded: pins every package, kept as npm install leaves it
tsconfig.json            seeded
vite.config.ts           seeded: the dev server and the test runner
index.html               seeded: the page, loading src/main.tsx
README.md                how to start the app, and its screens
src/
  main.tsx               seeded: mounts the shell over the fake, or a real server
  index.ts               the entry: one line per stem
  shell/                 seeded: the app bar, the routes, the API and its fake
  <stem>/
    index.ts             the stem: its `screens` and its `fake`
    fake.ts              the in-memory endpoints its screens call
    <Screen>.tsx         one file per screen or shared part
test/
  setup.ts               seeded
  render.tsx             seeded: `renderAt`
  <stem>.test.tsx        one test per acceptance scenario of the stem's requirements
```

- `<stem>` is the first segment of a requirement's dotted id: `orders` for `orders.create`, `sign-in` for `sign-in.submit`.
- A stem's requirements all live in `src/<stem>/`, whichever build added them. A later build extends the directory in place and never creates a numbered directory (`src/<stem>-2/`).
- Relative imports name the file with its extension: `import { OrdersScreen } from "./OrdersScreen.tsx";`. A type-only import is spelled `import type`.
- A stem imports another stem through that stem's `index.ts` alone, and changes it only for an operation of the assignment that is its own.
- No file under `src/` names an app the specification was read from, copies its markup or class names, or holds a value a person typed when it was recorded.

## The entry

`src/index.ts` is a list, one line per stem, in any order:

```ts
export * as orders from "./orders/index.ts";
export * as signIn from "./sign-in/index.ts";
```

A new stem adds its line and changes no other; a retired stem's line goes with its directory. The camel-cased stem is the namespace.

## The shell

The seeded `src/shell/` is the program, and no build edits it:

- `modules.ts` — `Screen` (`path`, an optional `label` the app bar links, `home` for the screen `/` opens, and its `Component`) and `collect(modules)`, which gathers every stem's `screens` and calls every stem's `fake()`.
- `api.ts` — `Api`, called as `api(method, path, body?)` and answering `{ status, body }`; `Endpoint` (`method`, `path` with `:name` segments, and `answer(request)` reading `params`, `query`, and `body`); `fakeApi(endpoints)`, the in-memory server, which records each call in `sent` and answers `404` where no endpoint matches; and `httpApi(base)`, the real server.
- `App.tsx` — the theme, the app bar linking each labelled screen, the routes, and `useApi()`, which a screen calls for the server.

`src/main.tsx` mounts the shell over `fakeApi` of every stem's endpoints, or over `httpApi` when the dev server runs with `VITE_API_URL` set. So `npm run dev` opens every screen a stem exports, over its fake, with no server running.

## A stem

`src/<stem>/index.ts` exports exactly what the shell finds:

```ts
import type { Screen } from "../shell/modules.ts";
import { OrdersScreen } from "./OrdersScreen.tsx";

export { fake } from "./fake.ts";

export const screens: Screen[] = [
  { path: "/orders", label: "Orders", home: true, Component: OrdersScreen },
];
```

`src/<stem>/fake.ts` returns fresh state on every call, so each test and each page load starts from the same records, and answers each route the contracts fix in the shape they give. Its records are those the scenarios show the screen holding when the recording began and no others: here the recording opened on no orders, so the fake starts with none, and a test that needs an order passes its own endpoint to `renderAt`:

```ts
import type { Endpoint } from "../shell/api.ts";

type Order = { id: string; total: number };

export function fake(): Endpoint[] {
  const orders: Order[] = [];
  return [
    { method: "GET", path: "/orders", answer: () => ({ status: 200, body: orders }) },
    {
      method: "POST",
      path: "/orders",
      answer: ({ body }) => {
        const order = { id: `o-${orders.length + 1}`, total: Number((body as Order).total) };
        orders.push(order);
        return { status: 201, body: order };
      },
    },
  ];
}
```

A screen is a function component built from MUI's standard components, reaching the server through `useApi()` alone, never `fetch`:

```tsx
import { Alert, Button, Stack, TextField, Typography } from "@mui/material";
import { useState } from "react";

import { useApi } from "../shell/App.tsx";

export function OrdersScreen() {
  const api = useApi();
  const [total, setTotal] = useState("");
  const [notice, setNotice] = useState<string | undefined>();

  async function place() {
    const answer = await api("POST", "/orders", { total: Number(total) });
    setNotice(answer.status === 201 ? "Order placed" : "The order was refused");
  }

  return (
    <Stack spacing={2}>
      <Typography variant="h4" component="h1">Orders</Typography>
      {notice !== undefined && <Alert severity="info">{notice}</Alert>}
      <TextField label="Total" value={total} onChange={(event) => setTotal(event.target.value)} />
      <Button variant="contained" onClick={() => void place()}>Place order</Button>
    </Stack>
  );
}
```

A navigation the scenarios show around several screens, with its links and its account button, is one part in the stem that first shows it, exported through that stem's `index.ts`, and each screen that shows it renders it. A link to a screen the tree does not hold keeps its name and its own path:

```tsx
import { Box, Button, Drawer, List, ListItemButton, ListItemText } from "@mui/material";
import type { ReactNode } from "react";
import { Link as RouterLink } from "react-router-dom";

const links = [
  { name: "Home", path: "/" },
  { name: "Orders", path: "/orders" },
];

export function Navigation({ account, children }: { account?: string; children: ReactNode }) {
  return (
    <Box sx={{ display: "flex", gap: 3 }}>
      <Drawer variant="permanent" sx={{ "& .MuiDrawer-paper": { position: "static" } }}>
        <List component="nav" aria-label="Main">
          {links.map(({ name, path }) => (
            <ListItemButton key={name} component={RouterLink} to={path}>
              <ListItemText primary={name} />
            </ListItemButton>
          ))}
        </List>
        {account !== undefined && <Button>{account}</Button>}
      </Drawer>
      <Box sx={{ flexGrow: 1 }}>{children}</Box>
    </Box>
  );
}
```

## The tests

`test/<stem>.test.tsx`, over `vitest` and Testing Library, rendering the whole app at the screen's path through `renderAt`:

```tsx
import { screen } from "@testing-library/react";
import { expect, test } from "vitest";

import * as modules from "../src/index.ts";
import { renderAt } from "./render.tsx";

test("REQ-001 SCN-001: a placed order is announced", async () => {
  const { api, user } = renderAt("/orders", modules);
  await user.type(screen.getByLabelText("Total"), "12");
  await user.click(screen.getByRole("button", { name: "Place order" }));
  expect(await screen.findByText("Order placed")).toBeInTheDocument();
  expect(api.sent).toContainEqual({ method: "POST", path: "/orders", body: { total: 12 } });
});

test("REQ-001 SCN-002: a refused order says so", async () => {
  const refuse = { method: "POST", path: "/orders", answer: () => ({ status: 422, body: {} }) };
  const { user } = renderAt("/orders", modules, [refuse]);
  await user.click(screen.getByRole("button", { name: "Place order" }));
  expect(await screen.findByText("The order was refused")).toBeInTheDocument();
});
```

One `test` per acceptance scenario, named `<REQ-NNN> <SCN-NNN>: <what it shows>` so the verification finds it by the requirement and the scenario's id, its `WHEN` what the person does and its `THEN` the assertion. Find a control the way a person does, by the words it shows (`getByRole` with its `name`, `getByLabelText`, `getByText`), and wait for what appears after a request with `findBy…`. Assert each request the scenario sends through `api.sent`. A test never calls a screen's internals, never mocks `useApi`, and never reaches a real server.

## The README

`README.md` at the root, written by the build and kept current, opens with this section, word for word, then lists each screen's path and what it shows:

````md
## Run

```bash
npm install --ignore-scripts
npm run dev
```

Open http://127.0.0.1:5173/. Every screen runs over an in-memory fake of the server, so nothing else needs to run. Set `PORT` to use another port (`PORT=5180 npm run dev`), and `VITE_API_URL` to call a real server instead of the fake.

`npm test` runs one test per acceptance scenario.
````

## The manifests

The seeded files are scaffolded when the repository is initialised, before the first build, so every build finds them in the tree and none writes or edits one. Each `npm install` runs with `--ignore-scripts`: no package's install script runs, and none is needed. The seeded `package-lock.json` pins every package `package.json` names, so an install over it changes nothing; a build adds no package and never edits the lock.

`package.json`:

```json
{
  "name": "app",
  "private": true,
  "type": "module",
  "scripts": {
    "dev": "vite",
    "build": "vite build",
    "check": "tsc --noEmit",
    "test": "vitest run"
  },
  "dependencies": {
    "@emotion/react": "^11.14",
    "@emotion/styled": "^11.14",
    "@mui/material": "^9",
    "react": "^19",
    "react-dom": "^19",
    "react-router-dom": "^7"
  },
  "devDependencies": {
    "@testing-library/dom": "^10",
    "@testing-library/jest-dom": "^8",
    "@testing-library/react": "^16",
    "@testing-library/user-event": "^14",
    "@types/node": "^26",
    "@types/react": "^19",
    "@types/react-dom": "^19",
    "@vitejs/plugin-react": "^6",
    "jsdom": "^31",
    "typescript": "^6",
    "vite": "^8",
    "vitest": "^5"
  }
}
```
