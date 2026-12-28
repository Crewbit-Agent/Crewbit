import { expect, test } from '@playwright/test';

// E2E isolation guard (#207 Slice 3a). The Playwright suite shares one disposable server and SQLite database (workers: 1),
// so a test that leaves an Integration or Crew Member behind silently changes what later tests see (this is how
// `integrations.ts` once saw an unexpected "Active" card). After every test the guard looks at the real API: anything
// that was not present when the suite started is reported *with the test's title*, removed through the real owner API,
// and the removal is asserted. The test that leaked fails, so the leak is fixed where it is created instead of
// surfacing later in an unrelated test. Only data created during this run (never a pre-existing id) is removed.
const secret = process.env.CREWBIT_E2E_OWNER!;
type Item = { id: string };
let baseline: { integrations: Set<string>; crew: Set<string> } | null = null;

type Req = import('@playwright/test').APIRequestContext;
/** The very first tests run before the owner exists: the guard stays inactive until a real owner login works. */
async function session(request: Req, origin: string) {
  const login = await request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return login.status() === 200 ? { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string } : null;
}
const ids = async (request: Req, path: string) =>
  new Set((((await (await request.get(path)).json()).items ?? []) as Item[]).map((i) => i.id));

export function registerIsolationGuard() {
  test.afterEach(async ({ request, baseURL }, info) => {
    const h = await session(request, new URL(baseURL!).origin);
    if (!h) return;
    if (!baseline) { // first moment an owner exists: everything present now belongs to the suite's starting state
      baseline = { integrations: await ids(request, '/api/v1/integrations'), crew: await ids(request, '/api/v1/crew') };
      return;
    }
    const leaked: string[] = [];
    // Crew first: members reference integrations, so deleting them lets the integration delete succeed.
    for (const [path, known, label] of [['/api/v1/crew', baseline.crew, 'crew'], ['/api/v1/integrations', baseline.integrations, 'integration']] as const) {
      for (const id of await ids(request, path)) {
        if (known.has(id)) continue;
        leaked.push(`${label}:${id}`);
        const del = await request.delete(`${path}/${id}`, { headers: h });
        expect([204, 404], `isolation guard could not remove leaked ${label} ${id}: ${del.status()}`).toContain(del.status());
      }
    }
    expect(leaked, `"${info.title}" left shared state behind (removed by the isolation guard)`).toEqual([]);
  });
}
