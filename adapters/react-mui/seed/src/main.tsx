import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter } from "react-router-dom";

import * as modules from "./index.ts";
import { App } from "./shell/App.tsx";
import { fakeApi, httpApi } from "./shell/api.ts";
import { collect } from "./shell/modules.ts";

const { screens, endpoints } = collect(modules);
const base: string | undefined = import.meta.env.VITE_API_URL;
const api = base ? httpApi(base) : fakeApi(endpoints);

const root = document.getElementById("root");
if (root === null) {
  throw new Error("index.html holds no #root element");
}
createRoot(root).render(
  <StrictMode>
    <BrowserRouter>
      <App api={api} screens={screens} />
    </BrowserRouter>
  </StrictMode>,
);
