import { expect, test, type Page } from '@playwright/test';
import { archiveProject } from './task-continuity';
import { cleanup, relogin } from './crew-schedule';
import { signIn, snap } from './ui-regressions';
import AxeBuilder from '@axe-core/playwright';
import { settled } from './settle';

// Task Continuity UI (#207 Slice 3c). Real owner session, real database, real Rust-hosted SPA. The Crew Member here has no
// Engine or Brain, so nothing can be dispatched and no provider is contacted: the scheduler is OFF on this server, and the
// Continue Task dialog is exercised up to (and including) the backend's refusal. Fixture-style verification, not live acceptance.
const secret = process.env.CREWBIT_E2E_OWNER!;
async function headersFor(page: Page, origin: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
}

export function registerTaskContinuityUiTests() {
  test.describe('Task continuity UI (#207 slice 3c)', () => {
    test('progress, verification, checkpoint, budget and Continue Task are shown from persisted backend data', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      let project = '';
      let crew = '';
      try {
        await signIn(page, origin);
        const h = await headersFor(page, origin);
        const pr = await page.request.post('/api/v1/projects', { headers: h, data: { name: 'Continuity UI', slug: `continuity-ui-${crypto.randomUUID().slice(0, 8)}` } });
        expect(pr.status()).toBe(201);
        project = (await pr.json()).id as string;
        const cr = await page.request.post('/api/v1/crew', { headers: h, data: { name: 'Continuity Cy', responsibilities: 'Finishes the report.' } });
        expect(cr.status()).toBe(201);
        crew = (await cr.json()).id as string;
        const tr = await page.request.post(`/api/v1/projects/${project}/tasks`, { headers: h, data: { title: 'Write the report', lane: 'backlog', priority: 'high', acceptance: ['Write the outline', 'Write the draft'], dependencies: [] } });
        expect(tr.status()).toBe(201);
        const created = await tr.json();
        const task = created.id as string;
        const base = `/api/v1/crew-scheduler/tasks/${task}`;

        // Opening a Task creates nothing: no progress row exists until the first review, report or dispatch.
        expect((await (await page.request.get(`${base}/progress`)).json()).progress).toBeNull();
        const asg = await page.request.put(`${base}/assignee`, { headers: h, data: { crew_id: crew, ready: true, row_version: created.row_version } });
        expect(asg.status()).toBe(200);
        expect((await page.request.post(`${base}/progress/review`, { headers: h, data: { continuation: 'continuable', expected_revision: 1 } })).status()).toBe(200);
        const seeded = (await (await page.request.get(`${base}/progress`)).json()).progress;
        const first = seeded.steps[0].id as string;
        expect((await page.request.post(`${base}/progress/verify`, { headers: h, data: { step_ids: [first], expected_revision: seeded.revision } })).status()).toBe(200);

        // ---- Kanban Task detail
        // A UI sign-in gives the SPA its write-capable session (and lists the new project); API logins would rotate it away.
        await relogin(page);
        await page.goto(`/#/p/${project}/kanban`);
        await expect(page.locator('#shell')).toBeVisible();
        await page.getByRole('button', { name: 'Write the report' }).first().click();
        const panel = page.locator('[data-kanban-continuity] [data-task-continuity]');
        await expect(panel).toBeVisible();
        await expect(panel.locator('[data-tc-continuation="continuable"]')).toBeVisible();
        // verified is owner-verified (the owner did it), the other step is pending; nothing is "Crew-reported" or backend-verified
        await expect(panel.locator('[data-verification="owner_verified"]')).toHaveCount(1);
        await expect(panel.locator('[data-verification="pending"]')).toHaveCount(1);
        await expect(panel.locator('[data-tc-percent]')).toContainText('1/2 verified · 50%');
        await expect(panel.locator('progress.tc-meter')).toHaveAttribute('value', '1');
        await expect(panel.locator('[data-tc-budget]')).toContainText('Default (no owner decision yet)');
        await expect(panel.locator('[data-tc-budget]')).toContainText('Not tracked; never assumed zero');

        // checkpoint and immutable revisions are lazy: nothing is requested until opened
        await panel.locator('[data-tc-checkpoint] summary').click();
        await expect(panel.locator('[data-tc-checkpoint] dl')).toContainText('None (Crewbit progress checkpoint only)');
        await panel.locator('[data-tc-revisions] summary').click();
        const revision = panel.locator('[data-revision]').first();
        await expect(revision).toBeVisible();
        await revision.click();
        await expect(panel.locator('[data-revision-detail]')).toContainText('Owner');

        // Continue Task: opening the page started nothing; the dialog shows the persisted facts and the semantics
        const execs = async () => ((await (await page.request.get('/api/v1/crew-executions')).json()).items ?? []).filter((e: { task_ref?: string }) => e.task_ref === task);
        expect(await execs()).toEqual([]);
        await panel.locator('[data-action="continueTask"]').click();
        const dialog = page.locator('.confirm-dialog[open]');
        await expect(dialog).toContainText('NEW Execution');
        await expect(dialog).toContainText('not Resume');
        await expect(dialog.locator('[data-confirm-row="Task"]')).toHaveText('Write the report');
        await expect(dialog.locator('[data-confirm-row="Project"]')).toHaveText('Continuity UI');
        await expect(dialog.locator('[data-confirm-row="Assigned Crew Member"]')).toHaveText('Continuity Cy');
        await expect(dialog.locator('[data-confirm-row="Remaining work"]')).toContainText('Write the draft');
        await expect(dialog.locator('[data-confirm-row="Cost"]')).toContainText('never assumed zero');
        await dialog.locator('[data-action="confirmCancel"]').click();
        expect(await execs()).toEqual([]);
        // confirming asks the backend, which refuses (no Engine/Brain): the reason is shown and nothing starts
        await panel.locator('[data-action="continueTask"]').click();
        await dialog.locator('[data-action="confirmOk"]').click();
        await expect(panel.locator('[data-tc-note]')).toBeVisible();
        expect(await execs()).toEqual([]);

        // owner budget decision is an explicit, confirmed, audited act
        await panel.locator('[data-tc-budget] details > summary').click();
        await panel.locator('#tc-b-max_executions').fill('1');
        await panel.getByRole('button', { name: 'Save budget' }).click();
        await page.locator('.confirm-dialog[open] [data-action="confirmOk"]').click();
        await expect(panel.locator('[data-tc-budget]')).toContainText('You');
        expect((await (await page.request.get(`${base}/budget`)).json()).budget).toMatchObject({ explicit: true, limits: { executions: 1 } });
        await page.keyboard.press('Escape');

        // ---- Crew Members: unfinished work, but NOT "working" (no execution exists)
        await page.goto('/#/agents');
        const badge = page.locator(`[data-crew-work]`).first();
        await expect(badge).toBeVisible();
        await expect(badge).toContainText('1 unfinished');
        await expect(page.locator('[data-crew-working]')).toHaveCount(0);
        await badge.click();
        const detail = page.locator('[data-crew-work-detail]');
        await expect(detail).toContainText('Write the report');
        await detail.locator('[data-crew-task] summary').click();
        await expect(detail.locator('[data-task-continuity]')).toBeVisible();

        // ---- Crew Health: a separate Task-state dimension; an enabled idle member is not unhealthy because of it
        await page.keyboard.press('Escape');
        await page.goto('/#/agents/health');
        await expect(page.locator('[data-h-work]').first()).toBeVisible();
      } finally {
        if (crew) await cleanup(page, origin, [crew]);
        if (project) await archiveProject(page, origin, project);
      }
    });
  });
}

// ---- accessibility, keyboard and the rendered matrix (widths x themes x locales) ----
const WIDTHS = [1440, 1024, 768, 390, 320];
async function look(page: Page, width: number, theme: 'dark' | 'light', locale: 'en' | 'id') {
  await page.setViewportSize({ width, height: width < 800 ? 900 : 1000 });
  await page.evaluate(([t, l]) => { localStorage.setItem('crewbit.theme', t!); localStorage.setItem('crewbit.locale', l!); }, [theme, locale]);
}
const fixtureProgress = (over: Record<string, unknown> = {}) => ({
  task_id: 'x', project_id: 'p', crew_id: 'c', revision: 7, checkpoint_revision: 6, continuation: 'blocked', end_reason: 'TASK_BUDGET_EXHAUSTED',
  steps: [
    { id: 'a', title: 'Write the outline', kind: 'criterion', state: 'verified', evidence: [{ kind: 'artifact', reference: 'out.md', digest: 'd', verified: true }], execution_id: 'e1', at: 1 },
    { id: 'b', title: 'Write the draft', kind: 'criterion', state: 'claimed', evidence: [{ kind: 'commit', reference: 'abc123', digest: null, verified: false }], execution_id: 'e1', at: 1 },
    { id: 'c', title: 'Proofread the final text', kind: 'step', state: 'stale', evidence: [], execution_id: null, at: 1 },
    { id: 'd', title: 'Publish', kind: 'step', state: 'pending', evidence: [], execution_id: null, at: 1 },
  ],
  counts: { total: 4, verified: 1, claimed: 1, pending: 1 }, percent: 25, percent_basis: 'verified steps / defined steps', current_step: 'b', last_completed_step: 'a',
  next_action: 'Finish the draft, then proofread it.', blockers: ['Waiting for the brand guide'], decisions: ['Use British spelling'],
  artifacts: [{ path: 'out.md', digest: 'd', size: 10, step_id: 'a', recorded_at: 1 }],
  repo: { branch: 'feature/report', last_commit: 'abcdef0123456789', worktree: { identity: 'i', root_commit: 'r', branch: 'feature/report', commit: 'abcdef0123456789', detached: false, staged: 1, unstaged: 2, untracked: 3, conflicts: 1, fingerprint: 'f', truncated: false } },
  executions: ['e1'], last_execution_id: 'e1', created_at: 1, updated_at: 1798434000000, native_engine_checkpoint: false, ...over,
});
async function mockState(page: Page, task: string, kind: 'exhausted' | 'error' | 'loading') {
  const base = `**/api/v1/crew-scheduler/tasks/${task}`;
  if (kind === 'error') { await page.route(`${base}/**`, (r) => r.fulfill({ status: 500, contentType: 'application/json', body: '{}' })); return; }
  const slow = async () => { if (kind === 'loading') await new Promise((r) => setTimeout(r, 4000)); };
  await page.route(`${base}/progress`, async (r) => { await slow(); await r.fulfill({ json: { progress: fixtureProgress(), evidence: { checked: true, artifacts: [{ path: 'out.md', state: 'modified', step_id: 'a' }], repository: { branch: 'feature/report', commit: 'abcdef0123456789', recorded_branch: 'feature/report', recorded_commit: 'abcdef0123456789', uncommitted_changes: 'unknown' } } } }); });
  await page.route(`${base}/continuation`, async (r) => r.fulfill({ json: { manual: { eligible: false, code: 'REPO_CHANGED', assignee: 'c', revision: 7 }, automatic: { eligible: false, code: 'REPO_CHANGED', assignee: 'c', revision: 7 }, evidence: null, note: '' } }));
  await page.route(`${base}/budget`, async (r) => r.fulfill({ json: { budget: { limits: { executions: 3, requests: 90, tokens: 300000, duration_s: 1800, fallbacks: 0 }, explicit: true, row_version: 1, set_by: 'owner', updated_at: 1798434000000, default_rule: '' },
    usage: { charged: { executions: 3, requests: 90, tokens: 300000, duration_s: 1800, fallbacks: 0 }, unmeasured_executions: 1, in_flight: 0, measured_input_tokens: 120000, measured_output_tokens: 30000 }, next_execution_would_exceed: 'TASK_BUDGET_EXECUTIONS', cost: { tracked: false, reason: '' }, unknown_usage_rule: '' } }));
}

export function registerTaskContinuityVisualTests() {
  test.describe('Task continuity visual and accessibility matrix (#207 slice 3c)', () => {
    test('keyboard, focus return, axe and rendered states across widths, themes and locales', async ({ page, baseURL }) => {
      // 20 real-data renders plus mocked states across five widths: a single test by design (one fixture set), so it carries its own budget.
      test.setTimeout(240_000);
      const origin = new URL(baseURL!).origin;
      let project = '';
      let crew = '';
      try {
        await signIn(page, origin);
        const h = await headersFor(page, origin);
        const pr = await page.request.post('/api/v1/projects', { headers: h, data: { name: 'Continuity Visual', slug: `continuity-vis-${crypto.randomUUID().slice(0, 8)}` } });
        project = (await pr.json()).id as string;
        crew = (await (await page.request.post('/api/v1/crew', { headers: h, data: { name: 'Visual Vee', responsibilities: 'Finishes the report.' } })).json()).id as string;
        const mk = async (title: string) => (await (await page.request.post(`/api/v1/projects/${project}/tasks`, { headers: h, data: { title, lane: 'backlog', priority: 'high', acceptance: ['Write the outline', 'Write the draft'], dependencies: [] } })).json()) as { id: string; row_version: number };
        const t = await mk('Quarterly report');
        await mk('Brand new task');
        const mocked = await mk('Mocked states task');
        await page.request.put(`/api/v1/crew-scheduler/tasks/${t.id}/assignee`, { headers: h, data: { crew_id: crew, ready: true, row_version: t.row_version } });
        await page.request.post(`/api/v1/crew-scheduler/tasks/${t.id}/progress/review`, { headers: h, data: { continuation: 'continuable', expected_revision: 1 } });
        const seeded = (await (await page.request.get(`/api/v1/crew-scheduler/tasks/${t.id}/progress`)).json()).progress;
        await page.request.post(`/api/v1/crew-scheduler/tasks/${t.id}/progress/verify`, { headers: h, data: { step_ids: [seeded.steps[0].id], expected_revision: seeded.revision } });

        const openTask = async (title: string) => {
          await page.goto(`/#/p/${project}/kanban`);
          await expect(page.locator('#shell')).toBeVisible();
          await page.getByRole('button', { name: title }).first().click();
          await expect(page.locator('[data-kanban-continuity]')).toBeVisible();
        };
        const axe = async (label: string) => { await settled(page); expect((await new AxeBuilder({ page }).include('dialog[open]').analyze()).violations.map((v) => [label, v.id, v.nodes[0]?.html.slice(0, 120)]), label).toEqual([]); };

        // keyboard and focus: Enter on the focused action opens the dialog with the safe choice focused; Escape returns focus
        await relogin(page);
        await openTask('Quarterly report');
        const panel = page.locator('[data-task-continuity]');
        await expect(panel.locator('[data-tc-continuation]')).toBeVisible();
        const cont = panel.locator('[data-action="continueTask"]');
        await expect(cont).toBeEnabled();
        await cont.focus();
        await page.keyboard.press('Enter');
        await expect(page.locator('.confirm-dialog[open] [data-action="confirmCancel"]')).toBeFocused();
        await axe('continue dialog');
        await page.keyboard.press('Escape');
        await expect(page.locator('.confirm-dialog[open]')).toHaveCount(0);
        await expect(cont).toBeFocused();
        // a disabled Continue explains itself in text next to it (never colour or a disabled button alone)
        await expect(panel.locator('#tc-why')).toHaveText(/Eligible/);
        // progress meter and status are exposed to assistive technology
        await expect(panel.locator('progress.tc-meter')).toHaveAttribute('aria-label', 'Verified steps');
        await expect(panel.locator('[data-tc-note], [data-tc-summary]').first()).toBeVisible();

        // the matrix: real data at every width, both themes, both locales; axe on each dialog
        for (const locale of ['en', 'id'] as const) for (const theme of ['dark', 'light'] as const) for (const width of WIDTHS) {
          await look(page, width, theme, locale);
          await page.reload();
          await openTask('Quarterly report');
          await settled(page);
          await expect(page.locator('[data-tc-percent]')).toContainText(locale === 'en' ? '1/2 verified' : '1/2 terverifikasi');
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `no horizontal page overflow ${width} ${theme} ${locale}`).toBe(true);
          expect(await page.evaluate(() => { const d = document.querySelector('dialog[open] .dialog-body'); return !d || d.scrollWidth <= d.clientWidth + 1; }), `no clipped dialog ${width} ${theme} ${locale}`).toBe(true);
          await snap(page, `continuity-kanban-${width}-${theme}-${locale}`);
          if (width === 1440 || width === 390) await axe(`kanban ${width} ${theme} ${locale}`);
        }

        // empty state (no work recorded) and the honest states the backend can report, drawn from route-fulfilled responses
        for (const [width, theme, locale] of [[1440, 'dark', 'en'], [390, 'light', 'id'], [320, 'dark', 'en']] as const) {
          await look(page, width, theme, locale);
          await page.reload();
          await openTask('Brand new task');
          await expect(page.locator('[data-tc-fresh]')).toBeVisible();
          await settled(page);
          await snap(page, `continuity-empty-${width}-${theme}-${locale}`);
          for (const kind of ['exhausted', 'error', 'loading'] as const) {
            await page.reload();
            await mockState(page, mocked.id, kind);
            await openTask('Mocked states task');
            if (kind === 'exhausted') {
              await expect(page.locator('[data-tc-exhausted]')).toBeVisible();
              await expect(page.locator('[data-tc-repo-warning]')).toBeVisible();
              await expect(page.locator('[data-verification="crew_reported"]')).toHaveCount(1);
              await expect(page.locator('[data-verification="stale"]')).toHaveCount(1);
              await expect(page.locator('[data-verification="backend_verified"]')).toHaveCount(1);
              await expect(page.locator('[data-action="continueTask"]')).toBeDisabled();
              await expect(page.locator('#tc-why')).toContainText(locale === 'en' ? 'repository changed' : 'Repositori berubah');
            } else if (kind === 'error') await expect(page.locator('[data-task-continuity], [data-kanban-continuity] [role="alert"]').first()).toBeVisible();
            else await expect(page.locator('[data-task-continuity][aria-busy="true"]')).toBeVisible();
            await settled(page);
            await snap(page, `continuity-${kind}-${width}-${theme}-${locale}`);
            if (kind !== 'loading') await axe(`${kind} ${width}`);
            await page.unrouteAll({ behavior: 'ignoreErrors' });
          }
        }

        // Crew Members, Crew detail, Schedule and Health with real data; Notification Modal with task notifications (route-fulfilled)
        for (const [width, theme, locale] of [[1440, 'dark', 'en'], [768, 'light', 'id'], [390, 'dark', 'en'], [320, 'light', 'id']] as const) {
          await look(page, width, theme, locale);
          await page.goto('/#/agents');
          await page.reload();
          await expect(page.locator('[data-crew-work]').first()).toBeVisible();
          await settled(page);
          await snap(page, `continuity-crew-${width}-${theme}-${locale}`);
          await page.locator('[data-crew-work]').first().click();
          await page.locator('[data-crew-task] summary').first().click();
          await expect(page.locator('[data-crew-work-detail] [data-task-continuity]')).toBeVisible();
          await settled(page);
          await snap(page, `continuity-crew-detail-${width}-${theme}-${locale}`);
          await axe(`crew detail ${width}`);
          await page.keyboard.press('Escape');
          await page.goto('/#/agents/health');
          await expect(page.locator('[data-h-work]').first()).toBeVisible();
          await settled(page);
          await snap(page, `continuity-health-${width}-${theme}-${locale}`);
          await page.goto('/#/agents/schedule');
          await settled(page);
          await snap(page, `continuity-schedule-${width}-${theme}-${locale}`);
        }
        await look(page, 1440, 'dark', 'en');
        await page.reload();
        await page.route('**/api/v1/alerts**', (r) => r.fulfill({ json: { unread: 3, notifications: [
          { id: 'n1', kind: 'crew.task_budget_exhausted', severity: 'warning', summary: 'A Task used its whole budget. Its progress is preserved.', entity_id: `task:${t.id}:budget`, read: false, occurrences: 1, created_at: 1798434000000, last_at: 1798434000000, resolved: false },
          { id: 'n2', kind: 'crew.task_review', severity: 'warning', summary: 'A Task needs your review before it continues or completes.', entity_id: `task:${t.id}:review_required:5`, read: false, occurrences: 1, created_at: 1798434000000, last_at: 1798434000000, resolved: false },
          { id: 'n3', kind: 'crew.task_continuation_refused', severity: 'warning', summary: 'Continuing a Task was refused (REPO_CHANGED). Its progress is preserved.', entity_id: `task:${t.id}:refused:REPO_CHANGED`, read: false, occurrences: 2, created_at: 1798434000000, last_at: 1798434000000, resolved: false }] } }));
        await page.getByRole('button', { name: 'Notifications' }).click();
        await expect(page.locator('dialog[open][data-notifications] [data-nt-kind="crew.task_review"]')).toBeVisible();
        await expect(page.locator('dialog[open][data-notifications] [data-nt-kind="crew.task_review"] b')).toHaveText('Task needs your review');
        await settled(page);
        await snap(page, 'continuity-notifications-1440-dark-en');
        await axe('notifications');
      } finally {
        await page.unrouteAll({ behavior: 'ignoreErrors' });
        if (crew) await cleanup(page, origin, [crew]);
        if (project) await archiveProject(page, origin, project);
      }
    });
  });
}
