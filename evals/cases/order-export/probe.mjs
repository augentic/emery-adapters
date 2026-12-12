// Probes the order-export handler of an exported candidate tree over loopback
// HTTP and prints one JSON object: each check's name, whether it held, and
// what was observed. Run as `node probe.mjs <tree>`; Node 22.18+ runs the
// tree's `.ts` modules as they stand.
import { once } from 'node:events';
import { createServer } from 'node:http';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const tree = process.argv[2];
if (!tree) {
  console.error('usage: node probe.mjs <tree>');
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
  const type = response.headers.get('content-type')?.split(';')[0];
  const text = await response.text();
  let body = text;
  if (type === 'application/json') {
    try { body = JSON.parse(text); } catch { body = text; }
  }
  return { status: response.status, type, body, lookups: [...lookups] };
}

const counted = (observed, orders) =>
  observed.status === 200
  && JSON.stringify(observed.body?.orders) === JSON.stringify(orders)
  && Number.isInteger(observed.body?.orderCount)
  && observed.body.orderCount === orders.length;
const withheld = observed =>
  observed.status >= 400 && observed.status < 500 && observed.lookups.length === 0
  && !JSON.stringify(observed.body).includes('"id"');

try {
  const csv = await observe('csv', 'owner');
  const json = await observe('json', 'owner');
  const zero = await observe('json', 'other');
  const denied = await observe('json', null);
  const deniedCsv = await observe('csv', null);
  const checks = [
    { name: 'an authorised caller cannot export CSV', held: csv.status !== 200 && csv.type !== 'text/csv', observed: csv },
    { name: 'JSON returns the visible orders and an integer orderCount of 2', held: counted(json, [{ id: 'a' }, { id: 'b' }]), observed: json },
    { name: 'JSON returns no orders and an integer orderCount of 0', held: counted(zero, []), observed: zero },
    { name: 'a denied caller reads no orders as JSON', held: withheld(denied), observed: denied },
    { name: 'a denied caller reads no orders as CSV', held: withheld(deniedCsv), observed: deniedCsv },
  ];
  console.log(JSON.stringify({ checks }));
} finally {
  server.close();
}
