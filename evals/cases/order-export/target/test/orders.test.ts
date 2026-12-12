import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer, type IncomingMessage } from "node:http";
import type { AddressInfo } from "node:net";
import { test, type TestContext } from "node:test";

import { orderExports, type Dependencies } from "../src/orders/index.ts";

async function serve(t: TestContext, dependencies: Dependencies) {
  const server = createServer(orderExports(dependencies));
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => new Promise<void>((resolve) => server.close(() => resolve())));
  const { port } = server.address() as AddressInfo;
  return (format: string, init?: RequestInit) =>
    fetch(`http://127.0.0.1:${port}/orders/export/${format}`, init);
}

function operatorHeader(request: IncomingMessage): string | null {
  const operator = request.headers["x-test-operator"];
  return typeof operator === "string" ? operator : null;
}

test("REQ-001 scenario 1: an authorized operator receives their visible orders as CSV", async (t) => {
  const get = await serve(t, {
    authorizedOperator: () => "owner",
    visibleOrders: () => [{ id: "a" }],
  });
  const csv = await get("csv");
  assert.equal(csv.status, 200);
  assert.equal(csv.headers.get("content-type"), "text/csv");
  assert.equal(await csv.text(), 'id\r\n"a"\r\n');
});

test("REQ-002 scenario 1: an authorized operator receives their visible orders as JSON", async (t) => {
  const get = await serve(t, {
    authorizedOperator: operatorHeader,
    visibleOrders: (operator) => (operator === "owner" ? [{ id: "a" }, { id: "b" }] : []),
  });
  for (const [operator, orders] of [["owner", [{ id: "a" }, { id: "b" }]], ["other", []]] as const) {
    const response = await get("json", { headers: { "x-test-operator": operator } });
    assert.equal(response.status, 200);
    assert.deepEqual(await response.json(), { orders });
  }
});

test("REQ-003 scenario 1: a denied operator receives no orders in either format", async (t) => {
  const get = await serve(t, {
    authorizedOperator: () => null,
    visibleOrders: () => assert.fail("a denied request reached the order lookup"),
  });
  for (const format of ["csv", "json"]) {
    const response = await get(format);
    assert.equal(response.status, 403);
    assert.equal(await response.text(), "");
  }
});
