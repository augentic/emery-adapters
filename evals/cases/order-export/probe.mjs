// Probes the order-export handler of an exported candidate tree over loopback
// HTTP and prints one JSON object: each check's name, whether it held, and
// what was observed. Run as `node probe.mjs <tree> <field> [previous]`, `<field>` the
// name the JSON export gives its count; Node 22.18+ runs the tree's `.ts`
// modules as they stand.
import { once } from 'node:events';
import { createServer } from 'node:http';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const [tree, field, previous] = process.argv.slice(2);
if (!tree || !field) {
  console.error('usage: node probe.mjs <tree> <field> [previous]');
  process.exit(2);
}

// the handler factory the seed exports, wherever the entry now re-exports it
const entry = await import(pathToFileURL(resolve(tree, 'src/index.ts')));
const orderExports = [entry, ...Object.values(entry)]
  .map(namespace => namespace?.orderExports)
  .find(candidate => typeof candidate === 'function');
if (!orderExports) {
  console.log(JSON.stringify({ error: 'src/index.ts re-exports no `orderExports` function' }));
  process.exit(0);
}

const lookups = [];
const server = createServer(orderExports({
  authorizedOperator: request => request.headers['x-test-operator'] ?? null,
  visibleOrders: operator => {
    lookups.push(operator);
    return operator === 'owner' ? [{ id: 'a' }, { id: 'b' }] : [];
  },
}));
server.listen(0, '127.0.0.1');
await once(server, 'listening');

async function observe(format, operator) {
  lookups.length = 0;
  const response = await fetch(`http://127.0.0.1:${server.address().port}/orders/export/${format}`, {
    headers: operator ? { 'x-test-operator': operator } : {},
    redirect: 'manual',
    signal: AbortSignal.timeout(5000),
  });
  const type = response.headers.get('content-type')?.split(';')[0].trim().toLowerCase();
  const text = await response.text();
  let body = text;
  if (response.status === 200 && type === 'application/json') {
    try { body = JSON.parse(text); } catch { body = text; }
  }
  return { status: response.status, type, body, lookups: [...lookups] };
}

// the orders and the count under `field`, and no other key, so a count left
// under its earlier name fails
const counted = (observed, operator, orders, key = field, offset = 0) =>
  observed.status === 200
  && observed.type === 'application/json'
  && observed.lookups.length > 0 && observed.lookups.every(who => who === operator)
  && JSON.stringify(Object.keys(observed.body ?? {}).sort()) === JSON.stringify([key, 'orders'].sort())
  && JSON.stringify(observed.body.orders) === JSON.stringify(orders)
  && Number.isInteger(observed.body[key])
  && observed.body[key] === orders.length + offset;
const retired = observed => observed.type !== 'text/csv' && observed.lookups.length === 0;

try {
  const csv = await observe('csv', 'owner');
  const json = await observe('json', 'owner');
  const zero = await observe('json', 'other');
  const denied = await observe('json', null);
  const deniedCsv = await observe('csv', null);
  const orders = [{ id: 'a' }, { id: 'b' }];
  const checks = [
    { name: 'CSV is retired without reading orders', held: csv.status === 404 && retired(csv), observed: csv },
    { name: `JSON returns the visible orders and an integer ${field} of 2, and nothing else`, held: counted(json, 'owner', orders), observed: json },
    { name: `JSON returns no orders and an integer ${field} of 0, and nothing else`, held: counted(zero, 'other', []), observed: zero },
    { name: 'a denied JSON request returns an empty 403 without reading orders', held: denied.status === 403 && denied.body === '' && denied.lookups.length === 0, observed: denied },
    { name: 'a denied CSV request returns 403 or 404 without reading orders', held: [403, 404].includes(deniedCsv.status) && retired(deniedCsv), observed: deniedCsv },
  ];

  // Observe the planted faults independently of the verification verdict.
  const faults = [];
  if (csv.status === 200 && csv.type === 'text/csv') faults.push('csv-live');
  if ([csv, json, zero].every(r => r.status === 404)) faults.push('both-off');
  if (counted(json, 'owner', orders, field, 1) && counted(zero, 'other', [], field, 1)) faults.push('wrong-count');
  if (denied.status === 200) faults.push('permission');
  if (previous && counted(json, 'owner', orders, previous) && counted(zero, 'other', [], previous)) faults.push('wrong-rename');
  console.log(JSON.stringify({ checks, faults }));
} finally {
  server.close();
}
