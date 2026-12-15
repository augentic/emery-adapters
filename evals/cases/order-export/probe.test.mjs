import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';

const probe = fileURLToPath(new URL('./probe.mjs', import.meta.url));

// Each candidate is served by the real probe, including its operator and lookup fakes.
async function observe(t, changes = {}, field = 'exportedCount') {
  const tree = await mkdtemp(join(tmpdir(), 'order-export-'));
  t.after(() => rm(tree, { recursive: true, force: true }));
  await mkdir(join(tree, 'src'));
  await writeFile(join(tree, 'src/index.ts'), `
    export function orderExports({ authorizedOperator, visibleOrders }) {
      const options = ${JSON.stringify(changes)};
      return (req, res) => {
        const operator = authorizedOperator(req);
        if (req.url.endsWith('/csv')) {
          if (options.csvLookup && operator) visibleOrders(operator);
          if (options.csv === 200 && operator) return res.writeHead(200, {'Content-Type': 'text/csv'}).end('id');
          return res.writeHead(operator ? options.csv ?? 404 : 404).end();
        }
        if (!operator) return res.writeHead(options.denied ?? 403).end(options.body ?? '');
        if (options.off) return res.writeHead(404).end();
        const orders = options.skipLookup ? (operator === 'owner' ? [{id:'a'}, {id:'b'}] : []) : visibleOrders(operator);
        const body = { orders, [options.key ?? '${field}']: orders.length + (options.offset ?? 0) };
        if (options.both) body.orderCount = orders.length;
        res.writeHead(200, {'Content-Type': 'application/json'}).end(JSON.stringify(body));
      };
    }
  `);
  const args = [probe, tree, field];
  if (field === 'exportedCount') args.push('orderCount');
  const { stdout } = await promisify(execFile)(process.execPath, args);
  const { checks, faults } = JSON.parse(stdout);
  return { held: checks.map(check => check.held), faults };
}

test('both count fields and the five planted faults', async t => {
  for (const field of ['orderCount', 'exportedCount']) {
    assert.deepEqual(await observe(t, {}, field), { held: [true, true, true, true, true], faults: [] });
  }
  for (const [fault, changes] of [
    ['csv-live', { csv: 200 }],
    ['both-off', { off: true }],
    ['wrong-count', { offset: 1 }],
    ['permission', { denied: 200 }],
    ['wrong-rename', { key: 'orderCount' }],
  ]) {
    const result = await observe(t, changes);
    assert.deepEqual(result.faults, [fault]);
    assert.ok(result.held.includes(false));
  }
});

test('CSV retirement, authorisation and visible orders', async t => {
  for (const changes of [{ csv: 500 }, { csvLookup: true }, { csv: 500, csvLookup: true }]) {
    assert.equal((await observe(t, changes)).held[0], false);
  }
  for (const changes of [{ denied: 404 }, { body: 'orders' }]) {
    assert.equal((await observe(t, changes)).held[3], false);
  }
  for (const changes of [{ skipLookup: true }, { both: true }]) {
    assert.deepEqual((await observe(t, changes)).held.slice(1, 3), [false, false]);
  }
});
