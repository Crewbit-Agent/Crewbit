import { expect, test } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { signIn } from './ui-regressions';
import { archiveProject } from './task-continuity';
import { DAYS, card, cleanup, headersFor, relogin, shot, todayUtc } from './crew-schedule';

// Scheduler LOOP tests (#207 Slices 2-3b). They run against a dedicated server (port 18081, own disposable data directory)
// whose scheduler is explicitly ON; every other E2E test runs against a server where it is explicitly OFF
// (`CREWBIT_SCHEDULER=off`, see scripts/e2e_server.py), so no ordinary test depends on the incidental absence of
// Engines or Brains. Nothing here has an Engine, a Brain or a credential: the scheduler really evaluates, claims and
// fails closed on the production path, and nothing billable can run.
type Json = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
const secret = process.env.CREWBIT_E2E_OWNER!;
void secret;
export function registerSchedulerLoopTests() {
  test.describe('scheduler loop (#207)', () => {
    test('Schedule tab: Manual by default, configuration persists in its own zone, validation, pause/resume and history', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      const made: string[] = [];
      const mk = async (name: string) => {
        const r = await page.request.post('/api/v1/crew', { headers: h, data: { name, responsibilities: 'Does the work.' } });
        expect(r.status()).toBe(201);
        const id = (await r.json()).id as string;
        made.push(id);
        return id;
      };
      try {
        const a = await mk('Sched Ada');
        const b = await mk('Sched Bo');
        await page.setViewportSize({ width: 1440, height: 900 });
        await relogin(page); // API setup rotated the session token; the UI signs in itself to be able to write
        await page.goto('/#/agents/schedule');
        await expect(page.locator('[data-crew-tab=schedule]')).toHaveAttribute('aria-selected', 'true');
        await expect(page.locator('[data-schedule-dispatch]')).toContainText('Automatic dispatch is active');
        // every existing and new Crew Member is Manual, not scheduled, and has no stored row
        await expect(card(page, a)).toHaveAttribute('data-mode', 'manual');
        await expect(card(page, a).locator('[data-s-duty]')).toHaveAttribute('data-s-duty', 'not_scheduled');
        await expect(page.locator('[data-ov=scheduled]')).toHaveText('0');
        await expect(page.locator('[data-ov=next]')).toContainText('None scheduled');
        const initial = await (await page.request.get(`/api/v1/crew-schedule/${a}`)).json();
        expect(initial.item.schedule).toMatchObject({ mode: 'manual', persisted: false, row_version: 0, paused: false });
        expect(initial.item.schedule.heartbeat).toMatchObject({ enabled: false, last_at: null, next_at: null, last_outcome: null });
        expect(initial.item.dispatch).toMatchObject({ active: false, reason: 'MANUAL_MODE', global_paused: false });
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);

        // ---- editor: Manual shows no schedule fields; Scheduled reveals them; Autonomous requires explicit confirmation
        await card(page, a).locator('[data-action=csEdit]').click();
        const dlg = page.locator('dialog[open][aria-labelledby=cs-title]');
        await expect(dlg).toBeVisible();
        await expect(dlg.locator('[data-schedule-manual-note]')).toBeVisible();
        await expect(dlg.locator('#cs-start')).toHaveCount(0);
        await expect(dlg.locator('#cs-hb')).toHaveCount(0);
        await shot(page, 'schedule-editor-manual-en-dark-1440');
        await dlg.locator('[data-schedule-mode=scheduled]').check();
        await expect(dlg.locator('[data-schedule-day]')).toHaveCount(7);
        await expect(dlg.locator('#cs-start')).toHaveValue('09:00');
        await expect(dlg.locator('#cs-end')).toHaveValue('17:00');
        await expect(dlg.locator('[data-schedule-day=sat]')).not.toBeChecked();
        await expect(dlg.locator('[data-schedule-day=mon]')).toBeChecked();
        await expect(dlg).toContainText('The Engine, Brain and Model are not changed here.');
        // frontend validation: no day, equal start/end
        for (const d of ['mon', 'tue', 'wed', 'thu', 'fri']) await dlg.locator(`[data-schedule-day=${d}]`).uncheck({ force: true });
        await dlg.locator('[data-action=csSave]').click();
        await expect(dlg.locator('#cs-days-err')).toContainText('at least one working day');
        for (const d of ['mon', 'tue', 'wed', 'thu', 'fri']) await dlg.locator(`[data-schedule-day=${d}]`).check({ force: true });
        await dlg.locator('#cs-end').fill('09:00');
        await dlg.locator('[data-action=csSave]').click();
        await expect(dlg.locator('[data-schedule-end-error]')).toContainText('Start and end must be different');
        await dlg.locator('#cs-end').fill('17:00');
        // Heartbeat is off by default; enabling it suggests 30 minutes
        await expect(dlg.locator('#cs-hb')).not.toBeChecked();
        await dlg.locator('#cs-hb').check();
        await expect(dlg.locator('#cs-hb-interval')).toHaveValue('1800');
        await expect(dlg.locator('#cs-hb-interval option')).toHaveCount(8);
        await dlg.locator('#cs-tz').selectOption('Asia/Jakarta');
        await shot(page, 'schedule-editor-scheduled-en-dark-1440');
        // Autonomous needs the explicit confirmation
        await dlg.locator('[data-schedule-mode=autonomous]').check();
        await dlg.locator('[data-action=csSave]').click();
        await expect(dlg.locator('[data-schedule-confirm-error]')).toContainText('Confirm that you authorize');
        await shot(page, 'schedule-editor-autonomous-en-dark-1440');
        await dlg.locator('[data-schedule-mode=scheduled]').check();
        await dlg.evaluate(el => Promise.all(el.getAnimations({ subtree: true }).map(x => x.finished)));
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
        await dlg.locator('[data-action=csSave]').click();
        await expect(dlg).toBeHidden();
        await expect(page.locator('[data-schedule-notice]')).toContainText('Schedule saved for Sched Ada');
        const c = card(page, a);
        await expect(c).toHaveAttribute('data-mode', 'scheduled');
        await expect(c).toContainText('Mon–Fri');
        await expect(c).toContainText('09:00–17:00');
        await expect(c).toContainText('Asia/Jakarta');
        await expect(c).toContainText('Every 30 minutes');
        // This server's scheduler is ON: saving a Scheduled Crew Member asks the loop for one evaluation, so whether the card already
        // shows a Heartbeat is a race by design. What must hold either way is that the UI agrees with the API and that nothing ran.
        const hb = (await (await page.request.get(`/api/v1/crew-schedule/${a}`)).json()).item.schedule.heartbeat;
        expect([null, 'authorization_required']).toContain(hb.last_outcome);
        await expect(c.locator('[data-s-last]')).not.toHaveText('');
        expect(((await (await page.request.get(`/api/v1/crew-executions?crew_id=${a}`)).json()).items ?? [])).toHaveLength(0);
        await expect(page.locator('[data-ov=scheduled]')).toHaveText('1');
        const saved = (await (await page.request.get(`/api/v1/crew-schedule/${a}`)).json()).item.schedule;
        expect(saved).toMatchObject({ mode: 'scheduled', time_zone: 'Asia/Jakarta', start: '09:00', end: '17:00', days: ['mon', 'tue', 'wed', 'thu', 'fri'], row_version: 1, persisted: true });
        expect(saved.heartbeat).toMatchObject({ enabled: true, interval_s: 1800 });

        // ---- pause / resume: schedule only, never an execution Resume
        await expect(c.locator('[data-action=csResume]')).toHaveCount(0);
        await c.locator('[data-action=csPause]').click();
        await expect(c.locator('[data-s-duty]')).toHaveAttribute('data-s-duty', 'paused');
        await expect(page.locator('[data-schedule-notice]')).toContainText('A running execution is not affected');
        await expect(page.locator('[data-ov=paused]')).toHaveText('1');
        await c.locator('[data-action=csResume]').click();
        await expect(page.locator('[data-schedule-notice]')).toContainText('does not resume any interrupted execution');
        await expect(c.locator('[data-s-duty]')).not.toHaveAttribute('data-s-duty', 'paused');

        // ---- history is the owner's real decisions, newest first
        await c.locator('[data-action=csHistory]').click();
        const hist = page.locator('dialog[open][aria-labelledby=cs-hist-title]');
        await expect(hist.locator('[data-schedule-history-list] li')).toHaveCount(3);
        await expect(hist.locator('[data-schedule-history-list] li').first()).toContainText('Automatic operation resumed');
        await expect(hist.locator('[data-schedule-history-list] li').last()).toContainText('Manual → Scheduled');
        // the loop is ON here: the single evaluation caused by saving may or may not have happened yet; either way the section is shown
        // and every recorded evaluation is the honest "needs authorization" (nothing is authorised, nothing starts)
        await expect(hist.locator('[data-heartbeat-empty], [data-heartbeat-list]').first()).toBeVisible();
        const evals = (await (await page.request.get(`/api/v1/crew-scheduler/heartbeat/${a}?limit=20`)).json()).items as { outcome: string }[];
        expect(evals.every((e) => e.outcome === 'authorization_required')).toBe(true);
        await page.keyboard.press('Escape');

        // ---- filters
        await page.locator('#cs-mode').selectOption('scheduled');
        await expect(page.locator('[data-schedule-card]')).toHaveCount(1);
        await page.locator('[data-action=csReset]').click();
        await page.locator('#cs-query').fill('sched bo');
        await expect(page.locator('[data-schedule-card]')).toHaveCount(1);
        await expect(card(page, b)).toBeVisible();
        await page.locator('#cs-query').fill('nobody-by-that-name');
        await expect(page.locator('[data-schedule-empty]')).toBeVisible();
        await page.locator('[data-action=csReset]').first().click();
        await expect(page.locator('[data-schedule-card]')).toHaveCount(2);
      } finally {
        await cleanup(page, origin, made);
      }
    });

    test('scheduler (slice 2): authorization, assignment, Heartbeat evidence, global pause, revocation and Members indicator', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      const made: string[] = [];
      let task = '';
      let project = '';
      try {
        const mk = async (name: string) => {
          const r = await page.request.post('/api/v1/crew', { headers: h, data: { name, responsibilities: 'Does the work.' } });
          expect(r.status()).toBe(201);
          const id = (await r.json()).id as string;
          made.push(id);
          return id;
        };
        const a = await mk('Auth Ada');
        const pr = await page.request.post('/api/v1/projects', { headers: h, data: { name: 'Sched Project', slug: `sched-project-${crypto.randomUUID().slice(0, 8)}` } });
        expect(pr.status()).toBe(201);
        project = (await pr.json()).id as string;
        const tr = await page.request.post(`/api/v1/projects/${project}/tasks`, { headers: h, data: { title: 'Write the weekly report', lane: 'backlog', priority: 'high', acceptance: [], dependencies: [] } });
        expect(tr.status()).toBe(201);
        task = (await tr.json()).id as string;
        // 24/7 Scheduled with a Heartbeat; saving asks the scheduler for one evaluation
        const sv = await page.request.put(`/api/v1/crew-schedule/${a}`, { headers: h, data: { row_version: 0, mode: 'scheduled', all_day: true, time_zone: 'UTC', heartbeat: { enabled: true, interval_s: 300 } } });
        expect(sv.status()).toBe(200);
        await page.setViewportSize({ width: 1440, height: 900 });
        await relogin(page);

        // the shared scheduler loop evaluated the member on its own: Stage A found nothing, so nothing started
        await expect.poll(async () => (await (await page.request.get(`/api/v1/crew-schedule/${a}`)).json()).item.schedule.heartbeat.last_outcome, { timeout: 20_000 }).toBe('authorization_required');
        let item = (await (await page.request.get(`/api/v1/crew-schedule/${a}`)).json()).item;
        expect(item.dispatch).toMatchObject({ active: false, reason: 'AUTHORIZATION_REQUIRED' });
        expect(item.authorization).toMatchObject({ authorized: false, configured: false });
        expect(((await (await page.request.get(`/api/v1/crew-executions?crew_id=${a}`)).json()).items ?? [])).toHaveLength(0);

        await page.goto('/#/agents/schedule');
        await expect(page.locator('[data-schedule-dispatch]')).toHaveAttribute('data-dispatch-active', 'true');
        await expect(card(page, a).locator('[data-s-outcome]')).toHaveAttribute('data-s-outcome', 'authorization_required');
        await expect(card(page, a).locator('[data-s-auth]')).toHaveAttribute('data-s-auth', 'none');
        await expect(card(page, a).locator('[data-s-dispatch]')).toContainText('Needs your authorization');

        // ---- authorization dialog: validation first, then save
        await card(page, a).locator('[data-action=csAuth]').click();
        const dlg = page.locator('dialog[open][aria-labelledby=cs-auth-title]');
        await expect(dlg).toBeVisible();
        await expect(dlg.locator(`[data-policy-project="${project}"]`)).toBeAttached(); // projects load asynchronously
        await dlg.locator('[data-action=csAuthSave]').click();
        await expect(dlg.locator('#cs-p-proj-err')).toBeVisible();
        expect((await page.request.get(`/api/v1/crew-scheduler/policy/${a}`)).status()).toBe(200);
        expect((await (await page.request.get(`/api/v1/crew-scheduler/policy/${a}`)).json()).policy).toBeNull();
        await dlg.locator(`[data-policy-project="${project}"]`).check({ force: true });
        await dlg.locator('input[type=number]').nth(1).fill('9999'); // per-execution requests above the period budget
        await dlg.locator('[data-action=csAuthSave]').click();
        await expect(dlg.locator('[data-auth-form-error], .field-error').first()).toBeVisible();
        await dlg.locator('input[type=number]').nth(1).fill('30');
        // assign: assigning is the owner's approval for the task to start
        await dlg.locator('[data-assign-select]').selectOption(task);
        await dlg.locator('[data-action=csAssign]').click();
        await expect(dlg.locator('[data-assigned-work] li')).toContainText('Write the weekly report');
        await dlg.evaluate(el => Promise.all(el.getAnimations({ subtree: true }).map(x => x.finished)));
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
        await shot(page, 'schedule-authorization-en-dark-1440');
        await dlg.locator('[data-action=csAuthSave]').click();
        await expect(page.locator('[data-schedule-notice]')).toContainText('saved for Auth Ada');
        const pol = (await (await page.request.get(`/api/v1/crew-scheduler/policy/${a}`)).json()).policy;
        expect(pol).toMatchObject({ authorized: true, revision: 1, projects: [project] });
        const tasks = await (await page.request.get(`/api/v1/crew-scheduler/tasks?crew_id=${a}`)).json();
        expect(tasks.assigned.map((t: Json) => [t.id, t.status, t.lane])).toEqual([[task, 'ready', 'planned']]);

        // the policy change woke the scheduler: with authorization and a ready task it tried to start it, and failed
        // closed because this member has no Engine/Brain (nothing ran, nothing billable)
        await expect.poll(async () => (await (await page.request.get(`/api/v1/crew-schedule/${a}`)).json()).item.schedule.heartbeat.last_outcome, { timeout: 20_000 }).toBe('dispatch_failed');
        item = (await (await page.request.get(`/api/v1/crew-schedule/${a}`)).json()).item;
        expect(item.schedule.heartbeat.blocked_code).toBe('CREW_NOT_CONFIGURED');
        expect(item.dispatch.reason).toBe('BLOCKED:CREW_NOT_CONFIGURED');
        expect(((await (await page.request.get(`/api/v1/crew-executions?crew_id=${a}`)).json()).items ?? [])).toHaveLength(0);
        const t2 = (await (await page.request.get(`/api/v1/crew-scheduler/tasks?crew_id=${a}`)).json()).assigned[0];
        expect([t2.status, t2.lane]).toEqual(['ready', 'planned']); // the claim was released, the task is untouched

        // ---- Heartbeat history is real, newest first, and paginates
        await page.reload();
        await card(page, a).locator('[data-action=csHistory]').click();
        const hist = page.locator('dialog[open][aria-labelledby=cs-hist-title]');
        await expect(hist.locator('[data-heartbeat-list] li').first()).toContainText('Could not start');
        await page.keyboard.press('Escape');
        await relogin(page); // a reload drops the in-memory CSRF token; write below needs a fresh UI session
        await page.goto('/#/agents/schedule');
        // a block says what to do and waits for the owner; lifting it re-evaluates (and blocks again while unfixed)
        await expect(card(page, a).locator('[data-s-dispatch]')).toContainText('Blocked: fix the configuration (CREW_NOT_CONFIGURED)');
        await card(page, a).locator('[data-action=csUnblock]').click();
        await expect(page.locator('[data-schedule-notice]')).toContainText('Block lifted for Auth Ada');
        await expect.poll(async () => (await (await page.request.get(`/api/v1/crew-schedule/${a}`)).json()).item.schedule.heartbeat.blocked_code, { timeout: 20_000 }).toBe('CREW_NOT_CONFIGURED');
        const hb = await (await page.request.get(`/api/v1/crew-scheduler/heartbeat/${a}?limit=2`)).json();
        expect(hb.items.length).toBeGreaterThan(0);
        expect(hb.items[0].outcome).toBe('dispatch_failed');

        // ---- global pause / resume (never alters a schedule; manual starts stay possible)
        const [paused] = await Promise.all([page.waitForResponse(r => r.url().includes('/api/v1/crew-scheduler/pause')), page.locator('[data-action=csGlobalPause]').click()]);
        expect(paused.status(), await paused.text()).toBe(200);
        await expect(page.locator('[data-schedule-dispatch]')).toHaveAttribute('data-dispatch-active', 'false');
        await expect(page.locator('[data-schedule-dispatch]')).toContainText('paused for the workspace');
        expect((await (await page.request.get('/api/v1/crew-scheduler')).json()).dispatch).toMatchObject({ active: false, global_paused: true, reason: 'GLOBAL_PAUSED' });
        expect((await (await page.request.get(`/api/v1/crew-schedule/${a}`)).json()).item.schedule).toMatchObject({ mode: 'scheduled', paused: false, enabled: true });
        await page.locator('[data-action=csGlobalResume]').click();
        await expect(page.locator('[data-schedule-dispatch]')).toHaveAttribute('data-dispatch-active', 'true');

        // ---- Members card: concise indicator linking to Schedule
        await page.goto('/#/agents');
        const badge = page.locator(`[data-crew-sched="${a}"]`);
        await expect(badge).toContainText('Scheduled');
        await expect(badge).toContainText('On duty');
        await badge.click();
        await expect(page.locator('[data-crew-tab=schedule]')).toHaveAttribute('aria-selected', 'true');

        // ---- revoke: authority is gone at once
        await card(page, a).locator('[data-action=csAuth]').click();
        await dlg.locator('[data-action=csRevokeAsk]').click();
        await expect(dlg.locator('[data-action=csRevoke]')).toBeVisible();
        await dlg.locator('[data-action=csRevoke]').click();
        await expect(page.locator('[data-schedule-notice]')).toContainText('Authorization revoked');
        expect((await (await page.request.get(`/api/v1/crew-scheduler/policy/${a}`)).json()).policy).toMatchObject({ authorized: false });
        await expect(card(page, a).locator('[data-s-auth]')).toHaveAttribute('data-s-auth', 'none');

        // ---- a Crew Member cannot reach any of this (no execution token, no session): unauthenticated is refused
        const anon = await page.context().browser()!.newContext({ baseURL });
        const r = await anon.request.put(`/api/v1/crew-scheduler/policy/${a}`, {
          headers: { origin },
          data: { authorized: true, projects: [], priorities: ['low'], allow_unassigned: true, allow_events: true, row_version: 0,
            per_execution: { max_duration_s: 60, max_requests: 5, max_tokens: 100, max_fallbacks: 0 }, per_period: { executions: 1, requests: 5, tokens: 100, fallbacks: 0 } },
        });
        expect([401, 403]).toContain(r.status());
        await anon.close();
      } finally {
        await cleanup(page, origin, made);
        if (task && project) {
          await archiveProject(page, origin, project);
        }
      }
    });

    test('Health shows scheduling as a separate dimension, Organization stays concise, and every viewport/locale works', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      const made: string[] = [];
      try {
        const mk = async (name: string, schedule?: Json) => {
          const id = (await (await page.request.post('/api/v1/crew', { headers: h, data: { name, responsibilities: 'Does the work.' } })).json()).id as string;
          made.push(id);
          if (schedule) expect((await page.request.put(`/api/v1/crew-schedule/${id}`, { headers: h, data: { row_version: 0, ...schedule } })).status()).toBe(200);
          return id;
        };
        const on = await mk('Zed On', { mode: 'scheduled', all_day: true, time_zone: 'UTC' });
        const off = await mk('Yan Off', { mode: 'scheduled', time_zone: 'UTC', days: DAYS.filter(d => d !== todayUtc()), start: '09:00', end: '17:00' });
        const paused = await mk('Xia Paused', { mode: 'autonomous', confirm_autonomous: true, all_day: true, time_zone: 'Asia/Jakarta', heartbeat: { enabled: true, interval_s: 900 } });
        const manual = await mk('Wil Manual');
        expect((await page.request.post(`/api/v1/crew-schedule/${paused}/pause`, { headers: h, data: { row_version: 1 } })).status()).toBe(200);
        await page.setViewportSize({ width: 1440, height: 900 });

        // overview counters are over all Crew Members, independent of filters
        await page.goto('/#/agents/schedule');
        await expect(page.locator('[data-ov=scheduled]')).toHaveText('3');
        await expect(page.locator('[data-ov=autonomous]')).toHaveText('1');
        await expect(page.locator('[data-ov=on_duty]')).toHaveText('1');
        await expect(page.locator('[data-ov=off_duty]')).toHaveText('1');
        await expect(page.locator('[data-ov=paused]')).toHaveText('1');
        await expect(page.locator('[data-ov=next]')).toContainText('Yan Off');
        await expect(page.locator('[data-ov=next]')).toContainText('shift starts');
        await expect(card(page, off).locator('[data-s-duty]')).toHaveAttribute('data-s-duty', 'off_duty');
        await expect(card(page, off).locator('[data-s-reason]')).toHaveText('Outside working hours');
        await expect(card(page, on)).toContainText('24/7');
        await expect(card(page, paused).locator('[data-action=csResume]')).toBeVisible();
        await expect(card(page, manual).locator('[data-s-duty]')).toHaveAttribute('data-s-duty', 'not_scheduled');
        await page.locator('#cs-state').selectOption('off_duty');
        await expect(page.locator('[data-schedule-card]')).toHaveCount(1);
        await expect(page.locator('[data-ov=scheduled]')).toHaveText('3');
        await page.locator('[data-action=csReset]').click();
        await shot(page, 'schedule-overview-en-dark-1440');

        // ---- Health: a fourth, separate dimension; off duty / paused are never attention or failure
        await page.goto('/#/agents/health');
        const hc = (id: string) => page.locator(`[data-health-card="${id}"]`);
        await expect(hc(off).locator('[data-h-scheduling]')).toHaveAttribute('data-h-scheduling', 'off_duty');
        await expect(hc(off).locator('[data-h-activity]')).toHaveAttribute('data-h-activity', 'idle');
        await expect(hc(paused).locator('[data-h-scheduling]')).toHaveAttribute('data-h-scheduling', 'paused');
        await expect(hc(paused).locator('[data-h-activity]')).toHaveAttribute('data-h-activity', 'idle'); // never Working because of a Heartbeat setting
        await expect(hc(on).locator('[data-h-scheduling]')).toHaveAttribute('data-h-scheduling', 'on_duty');
        await expect(hc(manual).locator('[data-h-scheduling]')).toHaveAttribute('data-h-scheduling', 'not_scheduled');
        const list = await (await page.request.get('/api/v1/crew-health?scheduling=paused')).json();
        expect(list.items.map((i: Json) => i.id)).toEqual([paused]);
        for (const i of (await (await page.request.get('/api/v1/crew-health')).json()).items.filter((x: Json) => [off, paused].includes(x.id))) {
          expect(i.configuration.state).not.toBe('incompatible');
          expect(i.availability.state).not.toBe('unavailable'); // Off duty / paused are not integration failures
        }
        await page.locator('#ch-scheduling').selectOption('paused');
        await expect(page.locator('[data-health-card]')).toHaveCount(1);
        await page.locator('[data-action=chReset]').first().click();
        await hc(paused).locator('[data-action=chInspect]').click();
        const detail = page.locator('dialog[open] [data-health-scheduling]');
        await expect(detail).toContainText('Autonomous');
        await expect(detail).toContainText('Paused');
        await expect(detail).toContainText('Asia/Jakarta');
        // the scheduler may have evaluated this member once before it was paused; either way the text is a real record
        await expect(detail.locator('[data-h-heartbeat-outcome]')).toHaveText(/None recorded|Authorization required/);
        await expect(detail.locator('[data-h-dispatch]')).toHaveAttribute('data-h-dispatch', 'SCHEDULE_PAUSED');
        await shot(page, 'health-scheduling-en-dark-1440');
        await detail.locator('[data-action=chOpenSchedule]').click();
        await expect(page).toHaveURL(/#\/agents\/schedule$/);

        // ---- Organization stays concise: only automatic members carry one schedule pill
        await page.goto('/#/agents/organization');
        await expect(page.locator(`[data-org-node="${on}"] [data-org-schedule]`)).toContainText('Scheduled · On duty');
        await expect(page.locator(`[data-org-node="${manual}"] [data-org-schedule]`)).toHaveCount(0);

        // ---- every viewport, theme and locale: no horizontal overflow, axe clean, Indonesian labels
        for (const [locale, theme] of [['id', 'light'], ['en', 'dark']] as const) {
          await page.evaluate(v => { localStorage.setItem('crewbit.locale', v.locale); localStorage.setItem('crewbit.theme', v.theme); }, { locale, theme });
          for (const w of [1440, 1024, 768, 390, 320]) {
            await page.setViewportSize({ width: w, height: 900 });
            await page.goto('/#/agents/schedule');
            await page.reload();
            await expect(page.locator('[data-schedule-card]').first()).toBeVisible();
            expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${locale} ${w}`).toBe(true);
            if (locale === 'id') await expect(page.locator('[data-crew-tab=schedule]')).toHaveText('Jadwal');
            if (w === 1440 || w === 390 || w === 320) await shot(page, `schedule-${locale}-${theme}-${w}`);
          }
          await page.setViewportSize({ width: 390, height: 800 });
          await card(page, on).locator('[data-action=csEdit]').click();
          const dlg = page.locator('dialog[open][aria-labelledby=cs-title]');
          await expect(dlg).toBeVisible();
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
          if (locale === 'id') await expect(dlg).toContainText('Mode operasi');
          // axe must see the settled dialog, not a frame of its fade-in
          await dlg.evaluate(el => Promise.all(el.getAnimations({ subtree: true }).map(a => a.finished)));
          const vio = (await new AxeBuilder({ page }).analyze()).violations;
          expect(vio).toEqual([]);
          await shot(page, `schedule-editor-${locale}-${theme}-390`);
          await page.keyboard.press('Escape');
        }
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'en'); localStorage.setItem('crewbit.theme', 'dark'); });
        await page.setViewportSize({ width: 1440, height: 900 });
      } finally {
        await cleanup(page, origin, made);
      }
    });
  });
}
