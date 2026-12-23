import { render } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";

import { App } from "../src/shell/App.tsx";
import { type Endpoint, type FakeApi, fakeApi } from "../src/shell/api.ts";
import { collect } from "../src/shell/modules.ts";

// Renders the app at `path` over a fresh fake of every stem in `modules`.
// `before` endpoints answer ahead of the stems' own, for a scenario whose
// server answers otherwise.
export function renderAt(
  path: string,
  modules: Record<string, unknown> | unknown[],
  before: Endpoint[] = [],
): { api: FakeApi; user: UserEvent } {
  const { screens, endpoints } = collect(modules);
  const api = fakeApi([...before, ...endpoints]);
  const user = userEvent.setup();
  render(
    <MemoryRouter initialEntries={[path]}>
      <App api={api} screens={screens} />
    </MemoryRouter>,
  );
  return { api, user };
}
