// Replays one recorded example against the application the tree's modules
// wire. The `node` target adapter writes this file beneath the tree's ignored
// `node_modules/` and runs it once per example, in a fresh process, through
// the host's confined toolchain. Its one argument holds the example's
// `given` and `when` alone, a request's body as its exact JSON text under
// `body-text`; what must follow never reaches it.
//
// It builds the application the stems' manifests name (Express, Fastify, or
// a `node:http` server), calls every `register(app)` the entry exports in
// name order as the layout's bootstrap does, serves it on loopback port 0,
// sends the request through `fetch`, and prints one JSON line:
// `{"observed": ..}`, a response's body as the exact text that came back
// under `body-text`, or `{"unavailable": "<why>"}`. A request `fetch`
// would not send as recorded is refused before anything is served. JSON is
// never parsed here, so no number is rounded and no text passes for JSON.
//
// The bootstrap under `src/start/` is not run, so neither its middleware nor
// its fallback and error handlers stand. Under Express and Fastify a request
// no module's route answers, or an error no module's handler answers, is
// reported unavailable rather than compared; under a bare `node:http` server
// it is not detected, and the response the server gives is compared.
import { readdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const FRAMEWORKS = ['express', 'fastify'];
const ANSWER_MS = 10_000;

function unavailable(why) {
  throw Object.assign(new Error(why), { unavailable: true });
}

// The frameworks the stems' manifests depend on, `src/*/package.json` and a
// part's `src/*/*/package.json`.
function frameworks(root) {
  const named = new Set();
  const manifests = [];
  for (const stem of readdirSync(join(root, 'src'), { withFileTypes: true })) {
    if (!stem.isDirectory()) continue;
    manifests.push(join(root, 'src', stem.name, 'package.json'));
    for (const part of readdirSync(join(root, 'src', stem.name), { withFileTypes: true })) {
      if (part.isDirectory()) manifests.push(join(root, 'src', stem.name, part.name, 'package.json'));
    }
  }
  for (const path of manifests) {
    let manifest;
    try {
      manifest = JSON.parse(readFileSync(path, 'utf8'));
    } catch {
      continue;
    }
    for (const name of Object.keys(manifest.dependencies ?? {})) {
      if (FRAMEWORKS.includes(name)) named.add(name);
    }
  }
  return [...named];
}

// Every module or part the entry exports with a `register` function, in
// the order the bootstrap calls them.
function registering(modules) {
  const found = [];
  const registers = value => typeof value === 'object' && value !== null
    && typeof value.register === 'function';
  for (const stem of Object.values(modules)) {
    if (registers(stem)) {
      found.push(stem);
    } else if (typeof stem === 'object' && stem !== null) {
      for (const part of Object.values(stem)) {
        if (registers(part)) found.push(part);
      }
    }
  }
  return found;
}

// The application, wired and listening on loopback: its port and how to close it.
async function serve(root) {
  const modules = await import(pathToFileURL(join(root, 'src', 'index.ts')).href);
  const wired = registering(modules);
  if (wired.length === 0) unavailable('no module the entry exports registers on an application');
  const named = frameworks(root);
  if (named.length > 1) unavailable(`the stems name more than one framework: ${named.join(', ')}`);
  const require = createRequire(join(root, 'package.json'));
  const framework = named[0];

  if (framework === 'express') {
    const express = (await import(pathToFileURL(require.resolve('express')).href)).default;
    const app = express();
    app.use(express.json());
    for (const module of wired) module.register(app);
    // after every registration: a request no route answered, and an error no
    // handler of the modules' answered, reach the bootstrap's own handlers,
    // which the replay does not run
    let missed;
    app.use((request, response) => {
      missed = fellThrough(request.method, request.originalUrl);
      response.status(404).end();
    });
    app.use((error, request, response, next) => {
      missed = unhandled(error);
      response.status(500).end();
    });
    const server = app.listen(0, '127.0.0.1');
    await new Promise((done, failed) => server.once('listening', done).once('error', failed));
    return { port: server.address().port, close: () => server.close(), missed: () => missed };
  }
  if (framework === 'fastify') {
    const fastify = (await import(pathToFileURL(require.resolve('fastify')).href)).default;
    const app = fastify();
    // as for Express, but a handler a module set on the application itself
    // stands: its error handler is seen through `errorHandler`, and its
    // not-found handler through the setter it calls on the application
    const defaultErrors = app.errorHandler;
    const setNotFound = app.setNotFoundHandler;
    let ownNotFound = false;
    app.setNotFoundHandler = function (...args) {
      if (this === app) ownNotFound = true;
      return setNotFound.apply(this, args);
    };
    for (const module of wired) await module.register(app);
    app.setNotFoundHandler = setNotFound;
    let missed;
    if (!ownNotFound) {
      app.setNotFoundHandler((request, reply) => {
        missed = fellThrough(request.method, request.url);
        reply.code(404).send();
      });
    }
    if (app.errorHandler === defaultErrors) {
      app.setErrorHandler((error, request, reply) => {
        missed = unhandled(error);
        reply.code(500).send();
      });
    }
    await app.listen({ port: 0, host: '127.0.0.1' });
    return { port: app.server.address().port, close: () => app.close(), missed: () => missed };
  }
  const server = createServer();
  for (const module of wired) module.register(server);
  server.listen(0, '127.0.0.1');
  await new Promise((done, failed) => server.once('listening', done).once('error', failed));
  return { port: server.address().port, close: () => server.close(), missed: () => undefined };
}

function fellThrough(method, url) {
  return `no route the modules register answered ${method} ${url}, so the bootstrap's own `
    + 'fallback would, and a replay does not run the bootstrap';
}

function unhandled(error) {
  return `a handler the modules register raised an error none of theirs answered (${error?.message ?? error}), `
    + "so the bootstrap's error handlers would, and a replay does not run the bootstrap";
}

async function replay() {
  const { given = {}, when } = JSON.parse(process.argv.at(-1));
  if ((given.records ?? []).length > 0) unavailable('a replay cannot seed the stores the example names');
  if (!when.request) unavailable('a replay cannot deliver a message to the tree');
  const request = faithful(when.request);
  const root = resolve('.');
  const app = await serve(root);
  try {
    const response = await exchange(app.port, request);
    const missed = app.missed();
    if (missed) unavailable(missed);
    return { response };
  } finally {
    await app.close();
  }
}

// The headers `fetch` sets or refuses itself, so a recorded value would not
// be the one sent.
const FORBIDDEN = new Set([
  'accept-charset', 'accept-encoding', 'access-control-request-headers',
  'access-control-request-method', 'connection', 'content-length', 'cookie', 'cookie2',
  'date', 'dnt', 'expect', 'host', 'keep-alive', 'origin', 'referer', 'set-cookie', 'te',
  'trailer', 'transfer-encoding', 'upgrade', 'via',
]);
// The methods `fetch` refuses, and those it sends uppercased.
const REFUSED = new Set(['CONNECT', 'TRACE', 'TRACK']);
const UPPERCASED = new Set(['DELETE', 'GET', 'HEAD', 'OPTIONS', 'POST', 'PUT']);
// The methods whose request `fetch` sends with no body.
const BODILESS = new Set(['GET', 'HEAD']);

// The recorded request as `fetch` will send it byte for byte, or the reason
// it cannot, before anything is served or sent.
function faithful(recorded) {
  const { method, path, headers = {}, 'body-text': text } = recorded;
  if (REFUSED.has(method.toUpperCase())) unavailable(`\`fetch\` cannot send a ${method} request`);
  if (UPPERCASED.has(method.toUpperCase()) && method !== method.toUpperCase()) {
    unavailable(`\`fetch\` sends the method \`${method}\` as \`${method.toUpperCase()}\``);
  }
  if (text !== undefined && BODILESS.has(method)) {
    unavailable(`\`fetch\` sends a ${method} request with no body, and the example gives one`);
  }
  const sent = new URL(path, 'http://127.0.0.1');
  if (!path.startsWith('/') || `${sent.pathname}${sent.search}` !== path) {
    unavailable(`\`fetch\` would send the path \`${path}\` as \`${sent.pathname}${sent.search}\``);
  }
  for (const [name, value] of Object.entries(headers)) {
    const lower = name.toLowerCase();
    if (FORBIDDEN.has(lower) || lower.startsWith('proxy-') || lower.startsWith('sec-')) {
      unavailable(`\`fetch\` does not send the recorded \`${name}\` header as given`);
    }
    if (value !== value.trim()) {
      unavailable(`\`fetch\` trims the recorded \`${name}\` header's value`);
    }
  }
  const sentHeaders = { ...headers };
  const typed = Object.keys(headers).some(name => name.toLowerCase() === 'content-type');
  if (text !== undefined && !typed) sentHeaders['content-type'] = 'application/json';
  return { method, path, headers: sentHeaders, text };
}

// Sends the request through `fetch`, following no redirect. Answers the
// status, the headers, and the body's text, which must be UTF-8. A header
// `fetch` hands back more than once, as it does `Set-Cookie`, has no one
// value: it is left out of `headers` and named under `repeated-headers`.
async function exchange(port, { method, path, headers, text }) {
  const response = await fetch(`http://127.0.0.1:${port}${path}`, {
    method,
    headers,
    body: text,
    redirect: 'manual',
    signal: AbortSignal.timeout(ANSWER_MS),
  });
  const bytes = new Uint8Array(await response.arrayBuffer());
  const values = new Map();
  for (const [name, value] of response.headers.entries()) {
    values.set(name, [...(values.get(name) ?? []), value]);
  }
  const observed = { status: response.status, headers: {} };
  const repeated = [];
  for (const [name, held] of values) {
    if (held.length === 1) observed.headers[name] = held[0];
    else repeated.push(name);
  }
  if (repeated.length > 0) observed['repeated-headers'] = repeated;
  if (bytes.length > 0) {
    try {
      observed['body-text'] = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
    } catch {
      unavailable('the response body is not UTF-8 text');
    }
  }
  return observed;
}

let line;
try {
  line = { observed: await replay() };
} catch (error) {
  line = { unavailable: error.unavailable ? error.message : `the replay failed: ${error.stack ?? error}` };
}
process.stdout.write(`${JSON.stringify(line)}\n`, () => process.exit(0));
