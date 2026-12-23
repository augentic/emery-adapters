// The one way a screen reaches the server: a method, a path, and a JSON body.
export type Answer = { status: number; body: unknown };
export type Api = (method: string, path: string, body?: unknown) => Promise<Answer>;

// A request the screens sent, as a test asserts it.
export type Sent = { method: string; path: string; body?: unknown };

// A request as a fake endpoint reads it.
export type Request = {
  method: string;
  path: string;
  params: Record<string, string>;
  query: URLSearchParams;
  body: unknown;
};

// One route of the in-memory fake: `path` may hold `:name` segments.
export type Endpoint = {
  method: string;
  path: string;
  answer: (request: Request) => Answer;
};

export type FakeApi = Api & { sent: Sent[] };

function match(pattern: string, path: string): Record<string, string> | undefined {
  const want = pattern.split("/").filter(Boolean);
  const have = path.split("/").filter(Boolean);
  if (want.length !== have.length) {
    return undefined;
  }
  const params: Record<string, string> = {};
  for (const [index, segment] of want.entries()) {
    const actual = have[index] ?? "";
    if (segment.startsWith(":")) {
      params[segment.slice(1)] = decodeURIComponent(actual);
    } else if (segment !== actual) {
      return undefined;
    }
  }
  return params;
}

// The in-memory server the app runs against in development and in tests.
// The first endpoint matching the method and path answers; none is a 404.
export function fakeApi(endpoints: Endpoint[]): FakeApi {
  const sent: Sent[] = [];
  const api: Api = async (method, path, body) => {
    sent.push(body === undefined ? { method, path } : { method, path, body });
    const url = new URL(path, "http://fake.invalid");
    for (const endpoint of endpoints) {
      if (endpoint.method !== method) {
        continue;
      }
      const params = match(endpoint.path, url.pathname);
      if (params !== undefined) {
        const answer = endpoint.answer({
          method,
          path: url.pathname,
          params,
          query: url.searchParams,
          body: body === undefined ? undefined : structuredClone(body),
        });
        return structuredClone(answer);
      }
    }
    return { status: 404, body: { detail: "Not found" } };
  };
  return Object.assign(api, { sent });
}

// The real server at `base`, for a build pointed at one with VITE_API_URL.
export function httpApi(base: string): Api {
  return async (method, path, body) => {
    const response = await fetch(new URL(path, base), {
      method,
      credentials: "include",
      headers: body === undefined ? {} : { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const type = response.headers.get("content-type") ?? "";
    const answer = type.includes("json") ? await response.json() : await response.text();
    return { status: response.status, body: answer };
  };
}
