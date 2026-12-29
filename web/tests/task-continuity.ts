import { expect, test, type Page } from '@playwright/test';

// Persistent Task continuity API (#207, Slice 3b). Registered from foundation.spec.ts (shared disposable server).
// Real owner session, real database, real contract: no Engine, provider or billable request is involved and nothing
// is dispatched (no Crew Member is scheduled or authorised here, so the scheduler has nothing to evaluate). The
// execution path itself (restart, verification, recovery) is covered by deterministic Rust tests; this is the HTTP
// boundary: authentication, CSRF, strict bodies, optimistic revisions and owner-only access. Fixture-style
// verification, not live acceptance.
const secret = process.env.CREWBIT_E2E_OWNER!;
async function headersFor(page: Page, origin: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
}

// Archives a fixture project through the product API and asserts it (the row version is read, never guessed).
export async function archiveProject(page: Page, origin: string, id: string) {
  const hh = await headersFor(page, origin);
  const list = ((await (await page.request.get('/api/v1/projects')).json()).items ?? []) as { id: string; row_version: number }[];
  const row = list.find((p) => p.id === id);
  if (!row) return;
  const r = await page.request.post(`/api/v1/projects/${id}/archive`, { headers: hh, data: { row_version: row.row_version } });
  expect([200, 204], `archive fixture project ${id}`).toContain(r.status());
}

export function registerTaskContinuityTests() {
  test.describe('Task continuity API (#207 slice 3b)', () => {
    test('progress, revisions, checkpoint and continuation are owner-only, strict and revision-checked', async ({ page, baseURL, playwright }) => {
      const origin = new URL(baseURL!).origin;
      const h = await headersFor(page, origin);
      let project = '';
      try {
        const pr = await page.request.post('/api/v1/projects', { headers: h, data: { name: 'Continuity Project', slug: `continuity-project-${crypto.randomUUID().slice(0, 8)}` } });
        expect(pr.status()).toBe(201);
        project = (await pr.json()).id as string;
        const tr = await page.request.post(`/api/v1/projects/${project}/tasks`, { headers: h, data: { title: 'Write the report', lane: 'backlog', priority: 'high', acceptance: ['Write the outline', 'Write the draft'], dependencies: [] } });
        expect(tr.status()).toBe(201);
        const task = (await tr.json()).id as string;
        const base = `/api/v1/crew-scheduler/tasks/${task}`;

        // progress is derived from the acceptance criteria: stable ids, nothing verified, no invented percentage
        // Opening a Task creates nothing: a Task nobody worked on reads as null until the first review/report/dispatch.
        const first = await page.request.get(`${base}/progress`);
        expect(first.status()).toBe(200);
        expect((await first.json()).progress).toBeNull();
        expect((await (await page.request.get(`${base}/progress/revisions`)).json()).items).toEqual([]);
        const seed = await page.request.post(`${base}/progress/review`, { headers: h, data: { continuation: 'continuable', expected_revision: 1 } });
        expect(seed.status()).toBe(200);
        const pg = await page.request.get(`${base}/progress`);
        expect(pg.status()).toBe(200);
        const { progress } = await pg.json();
        expect(progress.continuation).toBe('continuable');
        expect(progress.steps.map((s: { title: string; state: string }) => [s.title, s.state])).toEqual([['Write the outline', 'pending'], ['Write the draft', 'pending']]);
        expect(progress.steps[0].id).toMatch(/^ac-[0-9a-f]{10}$/);
        expect(progress.percent).toBe(0);
        expect(progress.native_engine_checkpoint).toBe(false);
        const rev = progress.revision as number;

        // history and checkpoint are readable, immutable snapshots
        const rv = await (await page.request.get(`${base}/progress/revisions?limit=5`)).json();
        expect(rv.items.length).toBeGreaterThan(0);
        expect((await page.request.get(`${base}/progress/checkpoint`)).status()).toBe(200);
        // one immutable revision with its snapshot (read-only), the per-execution filter, and unknown revisions
        const one = await page.request.get(`${base}/progress/revisions/${rv.items[0].revision}`);
        expect(one.status()).toBe(200);
        expect((await one.json()).revision).toMatchObject({ native_engine_checkpoint: false, snapshot: { steps: expect.any(Array) } });
        expect((await page.request.get(`${base}/progress/revisions/9999`)).status()).toBe(404);
        expect((await (await page.request.get(`${base}/progress/revisions?execution_id=no-such-execution`)).json()).items).toEqual([]);
        const el = await (await page.request.get(`${base}/continuation`)).json();
        expect(el.manual.eligible).toBe(false); // unassigned: Continue Task needs the assigned Crew Member
        expect(el.automatic.eligible).toBe(false);

        // unauthenticated, no CSRF, unknown fields, stale revision, unknown task
        const anon = await playwright.request.newContext({ baseURL });
        for (const [m, p] of [['get', `${base}/progress`], ['get', `${base}/progress/revisions/1`], ['get', `${base}/continuation`], ['get', '/api/v1/crew-scheduler/tasks'], ['post', `${base}/continue`]] as const) {
          const r = await anon[m](p, { headers: { origin }, data: m === 'post' ? { crew_id: 'x', expected_revision: 1 } : undefined });
          expect(r.status(), `${m} ${p}`).toBe(401);
        }
        await anon.dispose();
        const noCsrf = await page.request.post(`${base}/progress/verify`, { headers: { origin }, data: { step_ids: [], expected_revision: rev } });
        expect(noCsrf.status()).toBe(403);
        const unknown = await page.request.post(`${base}/continue`, { headers: h, data: { crew_id: 'x', expected_revision: rev, surprise: true } });
        expect(unknown.status()).toBe(422);
        const stale = await page.request.post(`${base}/progress/verify`, { headers: h, data: { step_ids: [progress.steps[0].id], expected_revision: rev + 7 } });
        expect(stale.status()).toBe(409);
        const nope = await page.request.get('/api/v1/crew-scheduler/tasks/does-not-exist/progress');
        expect(nope.status()).toBe(404);

        // owner verification is an explicit, revisioned act and leaves a new immutable revision
        const ok = await page.request.post(`${base}/progress/verify`, { headers: h, data: { step_ids: [progress.steps[0].id], expected_revision: rev } });
        expect(ok.status()).toBe(200);
        const after = (await ok.json()).progress;
        expect(after.revision).toBeGreaterThan(rev);
        expect(after.steps[0].state).toBe('verified');
        expect(after.steps[1].state).toBe('pending');
        expect(after.percent).toBe(50);

        // cumulative Task budget: finite implicit default, owner-only, validated, optimistic, never agent-writable
        const bg = await (await page.request.get(`${base}/budget`)).json();
        expect(bg.budget).toMatchObject({ explicit: false, row_version: 0 });
        expect(bg.budget.limits.executions).toBe(3);
        expect(bg.usage.charged.executions).toBe(0);
        expect(bg.cost.tracked).toBe(false);
        const body = { max_executions: 2, max_requests: 20, max_tokens: 2000, max_duration_s: 120, max_fallbacks: 0, row_version: 0 };
        expect((await page.request.put(`${base}/budget`, { headers: { origin }, data: body })).status()).toBe(403);
        const anonB = await playwright.request.newContext({ baseURL });
        expect((await anonB.put(`${base}/budget`, { headers: { origin }, data: body })).status()).toBe(401);
        await anonB.dispose();
        expect((await page.request.put(`${base}/budget`, { headers: h, data: { ...body, max_executions: 0 } })).status()).toBe(400);
        expect((await page.request.put(`${base}/budget`, { headers: h, data: { ...body, surprise: 1 } })).status()).toBe(422);
        const set = await page.request.put(`${base}/budget`, { headers: h, data: body });
        expect(set.status()).toBe(200);
        expect((await set.json()).budget).toMatchObject({ explicit: true, row_version: 1, limits: { executions: 2, tokens: 2000 } });
        expect((await page.request.put(`${base}/budget`, { headers: h, data: body })).status()).toBe(409); // stale row_version
        expect((await page.request.get('/api/v1/crew-scheduler/tasks/does-not-exist/budget')).status()).toBe(404);

        // Continue Task without an assigned Crew Member is refused and starts nothing
        const cont = await page.request.post(`${base}/continue`, { headers: h, data: { crew_id: 'no-such-crew', expected_revision: after.revision } });
        expect([404, 409]).toContain(cont.status());
        const ex = await (await page.request.get('/api/v1/crew-executions')).json().catch(() => ({ items: [] }));
        expect((ex.items ?? []).filter((e: { task_ref?: string }) => e.task_ref === task)).toEqual([]);
      } finally {
        if (project) await archiveProject(page, origin, project);
      }
    });
  });
}
