import type { ComponentType } from "react";

import type { Endpoint } from "./api.ts";

// One screen a stem shows: its route, the link the shell's bar shows for it
// where it has a label, and whether `/` opens it.
export type Screen = {
  path: string;
  label?: string;
  home?: boolean;
  Component: ComponentType;
};

// What a stem's index exports for the shell to find.
export type Module = {
  screens?: Screen[];
  fake?: () => Endpoint[];
};

function isModule(value: unknown): value is Module {
  return typeof value === "object" && value !== null;
}

// Every screen and every fresh fake endpoint the stems export, in name order.
export function collect(modules: Record<string, unknown> | unknown[]): {
  screens: Screen[];
  endpoints: Endpoint[];
} {
  const screens: Screen[] = [];
  const endpoints: Endpoint[] = [];
  for (const module of Object.values(modules)) {
    if (!isModule(module)) {
      continue;
    }
    screens.push(...(module.screens ?? []));
    endpoints.push(...(module.fake?.() ?? []));
  }
  return { screens, endpoints };
}
