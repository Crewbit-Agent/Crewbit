import { expect, test, type Page } from '@playwright/test';
import { signIn, snap } from './ui-regressions';

// Crew working schedule foundation (#207, Slice 1). Registered from foundation.spec.ts (shared disposable server).
// Everything goes through the real UI and API against the real database: Crew Members are created and removed through
// the product API. Nothing here starts an execution; there is no Engine, provider or billable request involved, and
// the scheduler runs in the server but no Engine/provider is configured here, so no work can start. Fixture-style
// verification, not live acceptance.
const secret = process.env.CREWBIT_E2E_OWNER!;
type Json = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

export async function headersFor(page: Page, origin: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
}
// A UI sign-in gives the SPA a write-capable session (CSRF token); API logins done for setup rotate the token under it.
export async function relogin(page: Page) {
  await page.context().clearCookies();
  await page.goto('/');
  await page.locator('#auth-login-password').fill(secret);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
}
// Removes what a test created. Fresh headers every time (a UI sign-in invalidates earlier ones) and the result is asserted,
// so a leaked Crew Member fails here instead of corrupting a later suite.
export async function cleanup(page: Page, origin: string, ids: string[]) {
  const hh = await headersFor(page, origin);
  for (const id of ids) {
    const r = await page.request.delete(`/api/v1/crew/${id}`, { headers: hh });
    expect([204, 404], `delete ${id}`).toContain(r.status());
  }
}
// Screenshots are taken once animations (dialog fade-in) have settled, so they show the real resting state.
export async function shot(page: Page, name: string) {
  await page.evaluate(() => Promise.all(document.getAnimations().map(a => a.finished.catch(() => undefined))));
  await snap(page, name);
}
export const DAYS = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'];
export const todayUtc = () => DAYS[(new Date().getUTCDay() + 6) % 7]!;
export const card = (page: Page, id: string) => page.locator(`[data-schedule-card="${id}"]`);

export function registerCrewScheduleTests() {
  test.describe('crew schedule (#207 slice 1)', () => {
    test('duty state is derived in the schedule zone; invalid, stale, unauthorised and out-of-scope writes are rejected', async ({ page, baseURL, request }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      const made: string[] = [];
      try {
        const r = await page.request.post('/api/v1/crew', { headers: h, data: { name: 'Duty Dee', responsibilities: 'Does the work.' } });
        const id = (await r.json()).id as string;
        made.push(id);
        const put = (body: Json, hdrs: Record<string, string> = h) => page.request.put(`/api/v1/crew-schedule/${id}`, { headers: hdrs, data: body });
        const code = async (res: Awaited<ReturnType<typeof put>>) => (await res.json()).field_errors?.[0]?.code as string | undefined;

        // 24/7: on duty, no next change
        let res = await put({ mode: 'scheduled', all_day: true, time_zone: 'Asia/Jakarta', row_version: 0 });
        expect(res.status()).toBe(200);
        let av = (await res.json()).item.availability;
        expect(av).toMatchObject({ state: 'on_duty', next_change: null });
        // every day except today (UTC): off duty with a real, future next change
        const others = DAYS.filter(d => d !== todayUtc());
        res = await put({ mode: 'scheduled', all_day: false, time_zone: 'UTC', days: others, start: '09:00', end: '17:00', row_version: 1 });
        expect(res.status()).toBe(200);
        av = (await res.json()).item.availability;
        expect(av).toMatchObject({ state: 'off_duty', reason: 'OUTSIDE_WORKING_HOURS' });
        expect(av.next_change).toBeGreaterThan(Date.now());
        expect(av.next_change - Date.now()).toBeLessThan(2 * 86_400_000 + 3_600_000);
        // overnight is represented honestly
        res = await put({ mode: 'scheduled', time_zone: 'Europe/London', days: ['fri'], start: '22:00', end: '06:00', row_version: 2 });
        expect((await res.json()).item.schedule).toMatchObject({ overnight: true, start: '22:00', end: '06:00', time_zone: 'Europe/London' });
        // disabled schedule
        res = await put({ mode: 'scheduled', enabled: false, row_version: 3 });
        expect((await res.json()).item.availability).toMatchObject({ state: 'disabled', reason: 'SCHEDULE_DISABLED' });

        // ---- rejected writes, none of which changes the stored schedule
        const before = (await (await page.request.get(`/api/v1/crew-schedule/${id}`)).json()).item.schedule;
        const reject = async (body: Json, status: number, wanted: string) => {
          const x = await put(body);
          expect(x.status(), JSON.stringify(body)).toBe(status);
          expect(await code(x)).toBe(wanted);
        };
        await reject({ mode: 'scheduled', time_zone: 'Mars/Olympus', row_version: 4 }, 400, 'SCHEDULE_TIMEZONE_INVALID');
        await reject({ mode: 'scheduled', time_zone: '../../etc/passwd', row_version: 4 }, 400, 'SCHEDULE_TIMEZONE_INVALID');
        await reject({ mode: 'scheduled', all_day: false, days: [], row_version: 4 }, 400, 'SCHEDULE_DAYS_EMPTY');
        await reject({ mode: 'scheduled', days: ['funday'], row_version: 4 }, 400, 'SCHEDULE_DAYS_INVALID');
        await reject({ mode: 'scheduled', start: '10:00', end: '10:00', row_version: 4 }, 400, 'SCHEDULE_WINDOW_EMPTY');
        await reject({ mode: 'scheduled', start: '25:00', row_version: 4 }, 400, 'SCHEDULE_TIME_INVALID');
        await reject({ mode: 'scheduled', heartbeat: { enabled: true, interval_s: 5 }, row_version: 4 }, 400, 'SCHEDULE_HEARTBEAT_INVALID');
        await reject({ mode: 'root', row_version: 4 }, 400, 'SCHEDULE_MODE_INVALID');
        await reject({ mode: 'autonomous', row_version: 4 }, 400, 'AUTONOMOUS_CONFIRMATION_REQUIRED');
        await reject({ mode: 'scheduled', row_version: 1 }, 409, 'SCHEDULE_STALE'); // stale editor
        // the editor cannot carry an Engine, Brain, Model, grant or budget: unknown fields are refused outright
        for (const extra of [{ engine_integration_id: 'x' }, { brain_model: 'gpt' }, { max_tokens: 1 }, { grants: { recruit: true } }, { recruit: true }]) {
          const x = await put({ mode: 'scheduled', row_version: 4, ...extra });
          expect([400, 422], JSON.stringify(extra)).toContain(x.status());
        }
        expect((await (await page.request.get(`/api/v1/crew-schedule/${id}`)).json()).item.schedule).toEqual(before);
        // authority: no session, or a session without the CSRF token, can change nothing
        expect((await request.put(`/api/v1/crew-schedule/${id}`, { headers: { origin }, data: { mode: 'manual', row_version: 4 } })).status()).toBe(401);
        const noCsrf = await put({ mode: 'manual', row_version: 4 }, { origin });
        expect([401, 403]).toContain(noCsrf.status());
        expect((await request.get('/api/v1/crew-schedule')).status()).toBe(401);
        expect((await (await page.request.get(`/api/v1/crew-schedule/${id}`)).json()).item.schedule).toEqual(before);

        // pause only applies to automatic modes; Manual is never paused
        const unknownPause = await page.request.post('/api/v1/crew-schedule/nope/pause', { headers: h, data: { row_version: 1 } });
        expect(unknownPause.status()).toBe(404);
        res = await put({ mode: 'manual', row_version: 4 });
        expect(res.status()).toBe(200);
        expect((await res.json()).item.availability.state).toBe('not_scheduled');
        const p = await page.request.post(`/api/v1/crew-schedule/${id}/pause`, { headers: h, data: { row_version: 5 } });
        expect(p.status()).toBe(400);
        expect(await code(p)).toBe('SCHEDULE_NOT_AUTOMATIC');
        // switching to Manual keeps the saved schedule (no re-entry) but Heartbeat is off
        const kept = (await (await page.request.get(`/api/v1/crew-schedule/${id}`)).json()).item.schedule;
        expect(kept).toMatchObject({ mode: 'manual', time_zone: 'Europe/London', days: ['fri'], enabled: false });
        expect(kept.heartbeat.enabled).toBe(false);

        // nothing was dispatched by any of this: no execution exists for this Crew Member
        const execs = await (await page.request.get(`/api/v1/crew-executions?crew_id=${id}`)).json();
        expect(execs.items ?? execs.executions ?? []).toHaveLength(0);
        // history is bounded and records only the accepted writes
        const hist = (await (await page.request.get(`/api/v1/crew-schedule/${id}?limit=100`)).json()).history;
        expect(hist.total).toBe(5);
        expect(hist.items[0].kind).toBe('configured');
        // removing the Crew Member removes its schedule
        expect((await page.request.delete(`/api/v1/crew/${id}`, { headers: h })).status()).toBe(204);
        made.pop();
        expect((await page.request.get(`/api/v1/crew-schedule/${id}`)).status()).toBe(404);
      } finally {
        await cleanup(page, origin, made);
      }
    });

  });
}
