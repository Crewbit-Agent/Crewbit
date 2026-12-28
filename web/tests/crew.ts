import { expect, request as playwrightRequest, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { createServer } from 'node:http';
import { signIn, snap } from './ui-regressions';

// Functional Crew Management, slice 1 (#186). Registered from foundation.spec.ts so it shares the disposable Rust server.
const secret = process.env.CREWBIT_E2E_OWNER!;
type Json = Record<string, unknown>;

async function headersFor(page: Page, origin: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
}
/** Choose an option of a shared Combobox by its label (or exact option value). */
async function choose(page: Page, id: string, by: { label: string } | { value: string }) {
  await page.locator(`dialog[open] #${id}`).click();
  const list = page.locator('dialog[open] .cr-listbox');
  await (('label' in by) ? list.getByRole('option', { name: by.label }) : list.locator(`[data-option="${by.value}"]`)).click();
}
async function relogin(page: Page) {
  await page.context().clearCookies();
  await page.goto('/');
  await page.locator('#auth-login-password').fill(secret);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
}
const card = (page: Page, name: string) => page.locator(`[data-crew-name="${name}"]`);

export function registerCrewTests() {
  test.describe('crew management (#186)', () => {
    test('API: owner-only CRUD, organisation integrity, pinned Skill assignments and recorded activity', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      expect((await page.request.get('/api/v1/crew')).status()).toBe(401);
      await signIn(page, origin);
      expect((await page.request.post('/api/v1/crew', { headers: { origin }, data: { name: 'No Csrf', role: 'QA' } })).status()).toBe(403);
      const h = await headersFor(page, origin);
      const post = async (path: string, data: Json = {}) => page.request.post(path, { headers: h, data });
      const patch0 = (id: string, data: Json) => page.request.patch(`/api/v1/crew/${id}`, { headers: h, data });
      const mk = async (name: string, extra: Json = {}) => (await (await post('/api/v1/crew', { name, role: 'Engineer', responsibilities: 'Owns the work.', ...extra })).json()) as Json & { id: string; row_version: number };
      // identity validation and unknown fields
      expect((await post('/api/v1/crew', { name: '', role: 'x' })).status()).toBe(400);
      expect((await post('/api/v1/crew', { name: 'x', role: 'x', permissions: ['everything'] })).status()).toBe(422);
      // Role is optional internal metadata; Responsibilities and (when a provider Brain is chosen) its provider/model are required
      let r0 = await post('/api/v1/crew', { name: 'Needs Duties' });
      expect([r0.status(), (await r0.json()).field_errors?.[0]?.code]).toEqual([400, 'CREW_RESPONSIBILITIES_REQUIRED']);
      const norole = await (await post('/api/v1/crew', { name: 'Api NoRole', responsibilities: 'Reviews.' })).json();
      expect([norole.role, norole.report_channel_integration_id]).toEqual(['Crew Member', null]);
      // the avatar is derived from the name (never input) and follows renames, saves and reads
      expect(norole.avatar).toBe('AP');
      expect((await post('/api/v1/crew', { name: 'Typed Av', responsibilities: 'x', avatar: 'ZZ' })).status()).toBe(422);
      const rn = await (await post('/api/v1/crew', { name: 'élan Vital', responsibilities: 'Renames.' })).json();
      expect(rn.avatar).toBe('ÉL');
      const rn2 = await (await patch0(rn.id, { row_version: rn.row_version, name: 'qa Lead' })).json();
      expect([rn2.name, rn2.avatar, (await (await page.request.get(`/api/v1/crew/${rn.id}`)).json()).avatar]).toEqual(['qa Lead', 'QA', 'QA']);
      expect((await page.request.delete(`/api/v1/crew/${rn.id}`, { headers: h })).status()).toBe(204);
      // execution entry point: owner-only, CSRF-protected, strict body, and it fails closed without a configured Crew Member
      const startBody = { project_id: 'nope', task: 'Do the thing.' };
      expect((await page.request.post(`/api/v1/crew/${norole.id}/executions`, { headers: { origin }, data: startBody })).status()).toBe(403);
      expect((await page.request.post(`/api/v1/crew/${norole.id}/executions`, { headers: h, data: { ...startBody, engine: 'x' } })).status()).toBe(422);
      const refusal = async (id: string, data: Json) => { const r = await page.request.post(`/api/v1/crew/${id}/executions`, { headers: h, data }); return [r.status(), (await r.json()).field_errors?.[0]?.code]; };
      expect(await refusal(norole.id, { project_id: 'nope', task: '' })).toEqual([400, 'TASK_INVALID']);
      expect(await refusal(norole.id, startBody)).toEqual([404, 'PROJECT_NOT_FOUND']);
      expect(await refusal('missing', startBody)).toEqual([404, 'PROJECT_NOT_FOUND']);
      expect((await (await page.request.get('/api/v1/crew-executions')).json()).items).toEqual([]);
      expect((await page.request.post('/api/v1/crew-executions/missing/cancel', { headers: h, data: {} })).status()).toBe(404);
      // autonomy governance (#186 slice 3): owner-only, deny by default, never reachable with an execution token
      expect((await page.request.get('/api/v1/crew-policy', { headers: { origin } })).status()).toBe(200);
      const pol = await (await page.request.get('/api/v1/crew-policy')).json();
      expect([pol.autonomy_enabled, pol.allowed_engines, pol.allowed_brains, pol.allowed_models, pol.allowed_skills]).toEqual([false, [], [], [], []]);
      const polBody = { expected_version: pol.row_version, autonomy_enabled: false, max_crew_members: 10, max_recruits_per_day: 1, max_depth: 1 };
      expect((await page.request.put('/api/v1/crew-policy', { headers: { origin }, data: polBody })).status()).toBe(403);
      expect((await page.request.put('/api/v1/crew-policy', { headers: h, data: { ...polBody, role: 'ceo' } })).status()).toBe(422);
      expect((await page.request.put('/api/v1/crew-policy', { headers: h, data: { ...polBody, max_depth: 99 } })).status()).toBe(400);
      const saved = await (await page.request.put('/api/v1/crew-policy', { headers: h, data: polBody })).json();
      expect([saved.max_crew_members, saved.row_version]).toEqual([10, pol.row_version + 1]);
      expect((await page.request.put('/api/v1/crew-policy', { headers: h, data: polBody })).status()).toBe(409);
      expect(await (await page.request.get(`/api/v1/crew/${norole.id}/grants`)).json()).toEqual({ recruit: false, knowledge_write: false, skill_write: false, report: false });
      const grantBody = { recruit: true, knowledge_write: false, skill_write: false, report: false };
      expect((await page.request.put(`/api/v1/crew/${norole.id}/grants`, { headers: { origin }, data: grantBody })).status()).toBe(403);
      expect((await page.request.put(`/api/v1/crew/${norole.id}/grants`, { headers: h, data: grantBody })).status()).toBe(200);
      expect((await page.request.put('/api/v1/crew/missing/grants', { headers: h, data: grantBody })).status()).toBe(404);
      // an execution token is not an owner credential: it opens nothing under /api/v1 (including every deletion) and nothing without a live execution
      // (a cookie-less context: the owner session cookie must not be what is being tested)
      const bare = await playwrightRequest.newContext({ baseURL: 'http://127.0.0.1:18080' });
      const tokenHeaders = { Authorization: 'Bearer cbx_0123456789abcdef0123456789abcdef0123456789abcdef', origin };
      expect((await bare.get('/api/v1/crew', { headers: tokenHeaders })).status()).toBe(401);
      expect((await bare.delete('/api/v1/skills/builtin-security-review', { headers: tokenHeaders })).status()).toBe(401);
      expect((await bare.put('/api/v1/crew-policy', { headers: tokenHeaders, data: polBody })).status()).toBe(401);
      expect((await bare.post('/gateway/v1/mcp', { headers: tokenHeaders, data: { jsonrpc: '2.0', id: 1, method: 'tools/list' } })).status()).toBe(401);
      await bare.dispose();
      await page.request.put(`/api/v1/crew/${norole.id}/grants`, { headers: h, data: { recruit: false, knowledge_write: false, skill_write: false, report: false } });
      r0 = await patch0(norole.id, { row_version: norole.row_version, brain_integration_id: 'nope', brain_model: 'x' });
      expect([r0.status(), (await r0.json()).field_errors?.[0]?.code]).toEqual([400, 'CREW_BRAIN_INVALID']);
      r0 = await patch0(norole.id, { row_version: norole.row_version, brain_mode: 'engine_managed' });
      expect(r0.status()).toBe(400); // engine-managed intelligence is no longer assignable (unknown field)
      r0 = await patch0(norole.id, { row_version: norole.row_version, report_channel_integration_id: 'nope' });
      expect([r0.status(), (await r0.json()).field_errors?.[0]?.code]).toEqual([400, 'CREW_REPORT_CHANNEL_INVALID']);
      expect((await page.request.delete(`/api/v1/crew/${norole.id}`, { headers: h })).status()).toBe(204);
      const ada = await mk('Api Ada', { role: 'CEO' });
      expect(ada).toMatchObject({ creation_source: 'human', created_by_kind: 'owner', enabled: true });
      const bo = await mk('Api Bo', { role: 'CTO', manager_id: ada.id });
      const cy = await mk('Api Cy', { manager_id: bo.id });
      const patch = (id: string, data: Json) => page.request.patch(`/api/v1/crew/${id}`, { headers: h, data });
      const code = async (r: Awaited<ReturnType<typeof patch>>) => (await r.json()).field_errors?.[0]?.code;
      let r = await patch(ada.id, { row_version: ada.row_version, manager_id: ada.id });
      expect([r.status(), await code(r)]).toEqual([400, 'CREW_MANAGER_SELF']);
      r = await patch(ada.id, { row_version: ada.row_version, manager_id: cy.id });
      expect([r.status(), await code(r)]).toEqual([400, 'CREW_MANAGER_CYCLE']);
      r = await patch(ada.id, { row_version: ada.row_version, manager_id: 'nobody' });
      expect([r.status(), await code(r)]).toEqual([400, 'CREW_MANAGER_INVALID']);
      r = await patch(bo.id, { row_version: 99, role: 'x' });
      expect([r.status(), await code(r)]).toEqual([409, 'CREW_VERSION_CONFLICT']);
      r = await patch(bo.id, { row_version: bo.row_version, engine_integration_id: 'missing-engine' });
      expect([r.status(), await code(r)]).toEqual([400, 'CREW_ENGINE_INVALID']);
      // a manager with reports cannot be archived or removed; reassigning releases it
      r = await post(`/api/v1/crew/${bo.id}/archived`, { archived: true });
      expect([r.status(), await code(r)]).toEqual([409, 'CREW_IN_USE']);
      expect((await page.request.delete(`/api/v1/crew/${bo.id}`, { headers: h })).status()).toBe(409);
      expect((await patch(cy.id, { row_version: cy.row_version, manager_id: '' })).status()).toBe(200);
      expect((await (await page.request.get(`/api/v1/crew/${bo.id}`)).json()).direct_reports).toEqual([]);
      // Skills are referenced and pinned; assignment grants nothing and a used Skill cannot be deleted
      const created = await (await post('/api/v1/skills', { name: 'Crew Api Skill', description: 'Disposable crew test skill.', category: 'general', instructions: 'Step 1' })).json();
      const builtin = (await (await page.request.get('/api/v1/skills?origin=builtin')).json()).items[0];
      expect((await page.request.put(`/api/v1/crew/${ada.id}/skills/${created.id}`, { headers: h })).status()).toBe(200);
      expect((await page.request.put(`/api/v1/crew/${ada.id}/skills/${builtin.id}`, { headers: h })).status()).toBe(200);
      r = await page.request.put(`/api/v1/crew/${ada.id}/skills/${created.id}`, { headers: h });
      expect([r.status(), await code(r)]).toEqual([400, 'CREW_SKILL_DUPLICATE']);
      const detail = await (await page.request.get(`/api/v1/crew/${ada.id}`)).json();
      expect(detail.skills.map((s: Json) => [s.origin, s.pinned_revision, s.stale])).toEqual(expect.arrayContaining([['custom', 1, false], ['builtin', 1, false]]));
      expect(detail.readiness).toMatchObject({ state: 'draft' });
      expect(detail.readiness.reasons.map((x: Json) => x.code)).toEqual(['ENGINE_NOT_ASSIGNED', 'BRAIN_NOT_ASSIGNED']);
      r = await page.request.delete(`/api/v1/skills/${created.id}`, { headers: h });
      expect([r.status(), await code(r)]).toEqual([409, 'SKILL_IN_USE']);
      r = await page.request.delete(`/api/v1/skills/${builtin.id}`, { headers: h });
      expect([r.status(), await code(r)]).toEqual([409, 'SKILL_PROTECTED']);
      expect((await page.request.delete(`/api/v1/crew/${ada.id}/skills/${created.id}`, { headers: h })).status()).toBe(204);
      expect((await page.request.delete(`/api/v1/skills/${created.id}`, { headers: h })).status()).toBe(204);
      expect((await page.request.get(`/api/v1/skills/${builtin.id}`)).status()).toBe(200);
      // activity comes from the append-only audit trail with the real actor
      const activity = (await (await page.request.get(`/api/v1/crew/${ada.id}/activity`)).json()).items as Json[];
      expect(activity.map(a => a.action)).toEqual(expect.arrayContaining(['crew.created', 'crew.skill_assigned', 'crew.skill_unassigned']));
      expect(activity.every(a => a.actor_type === 'owner' && a.result === 'success')).toBe(true);
      // enable/disable, duplicate, archive/restore, filters and removal
      expect((await (await post(`/api/v1/crew/${cy.id}/enabled`, { enabled: false })).json()).enabled).toBe(false);
      expect((await (await page.request.get(`/api/v1/crew/${cy.id}`)).json()).readiness.state).toBe('disabled');
      const copy = await (await post(`/api/v1/crew/${ada.id}/duplicate`)).json();
      expect([copy.creation_source, copy.duplicated_from, copy.manager_id]).toEqual(['duplicated', ada.id, null]);
      expect((await (await page.request.get('/api/v1/crew?q=Api%20B')).json()).items.map((m: Json) => m.name)).toEqual(['Api Bo']);
      expect((await (await page.request.get('/api/v1/crew?role=ceo')).json()).items.length).toBe(2);
      expect((await post(`/api/v1/crew/${cy.id}/archived`, { archived: true })).status()).toBe(200);
      expect((await (await page.request.get('/api/v1/crew?archived=true')).json()).items.map((m: Json) => m.name)).toEqual(['Api Cy']);
      expect((await patch(cy.id, { row_version: 1, role: 'x' })).status()).toBe(400); // archived members are read-only
      for (const m of [copy.id, cy.id, bo.id, ada.id]) expect((await page.request.delete(`/api/v1/crew/${m}`, { headers: h })).status()).toBe(204);
      expect((await (await page.request.get('/api/v1/crew')).json()).items).toEqual([]);
    });

    test('Crew page: empty state, create with Skills, readiness, menu, edit, organisation, archive and delete', async ({ page, baseURL }) => {
      test.setTimeout(180_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      await relogin(page);
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/agents');
      await expect(page.locator('[data-crew-page]')).toBeVisible();
      await expect(page.locator('[data-cr-empty]')).toContainText('No Crew Members yet');
      await snap(page, 'crew-empty');
      // create: Skills come from the registry, nothing is created automatically
      await page.locator('[data-action=crNew]').first().click();
      const dlg = page.locator('dialog[open]');
      // with no enabled Engine / connected Brain the selectors say only "Not configured" and cannot be opened
      const live = (await (await page.request.get('/api/v1/integrations')).json()).items as Array<{ kind: string; enabled: boolean; status: string }>;
      if (!live.some(i => ['open_code', 'codex', 'claude_code', 'hermes', 'adapter'].includes(i.kind) && i.enabled)) {
        await expect(dlg.locator('#cr-engine')).toContainText('Not configured');
        await expect(dlg.locator('#cr-engine')).toHaveAttribute('aria-expanded', 'false');
      }
      if (!live.some(i => ['openai', 'anthropic', 'custom-model'].includes(i.kind) && i.enabled && i.status === 'connected')) {
        await expect(dlg.locator('#cr-brain')).toContainText('Not configured');
        await dlg.locator('#cr-brain').click();
        await expect(page.locator('.cr-listbox')).toHaveCount(0);
      }
      await expect(dlg.locator('#cr-model')).toBeDisabled();
      await dlg.locator('#cr-name').fill('Ui Ada');
      await dlg.locator('#cr-responsibilities').fill('Builds the API.');
      await dlg.locator('#cr-description').fill('Builds the API.');
      await dlg.locator('#cr-skill-query').fill('debugging');
      await dlg.locator('[data-crew-skill=debugging]').check();
      await dlg.locator('[data-action=crSave]').click();
      await expect(card(page, 'Ui Ada')).toBeVisible();
      await expect(card(page, 'Ui Ada')).toHaveAttribute('data-crew-readiness', 'draft');
      await expect(card(page, 'Ui Ada')).toContainText('1 Skills');
      // inspect shows actionable readiness reasons and the real recorded activity
      await card(page, 'Ui Ada').locator('[data-action=crOpen]').click();
      await expect(page.locator('[data-crew-reasons] [data-reason=ENGINE_NOT_ASSIGNED]')).toBeVisible();
      await expect(page.locator('[data-crew-activity]')).toContainText('created');
      await page.waitForTimeout(450);
      expect(await new AxeBuilder({ page }).include('dialog[open]').analyze().then(r => r.violations.map(v => [v.id, v.nodes[0]?.html.slice(0, 160)]))).toEqual([]);
      await snap(page, 'crew-inspect');
      await page.keyboard.press('Escape');
      // second member reports to the first; reporting loops are refused with a clear message
      await page.locator('[data-action=crNew]').first().click();
      await dlg.locator('#cr-name').fill('Ui Bo');
      await dlg.locator('#cr-responsibilities').fill('Tests the API.');
      await choose(page, 'cr-manager', { label: 'Ui Ada' });
      await dlg.locator('[data-action=crSave]').click();
      await expect(card(page, 'Ui Bo')).toContainText('Reports to Ui Ada');
      await card(page, 'Ui Ada').locator('[data-action=crMenu]').click();
      await page.locator('.fm-menu [data-action=crEdit]').click();
      await choose(page, 'cr-manager', { label: 'Ui Bo' });
      await dlg.locator('[data-action=crSave]').click();
      await expect(dlg.locator('[data-cr-error]')).toContainText('reporting loop');
      await page.keyboard.press('Escape');
      // enable / disable
      await card(page, 'Ui Bo').locator('[data-action=crToggle]').click();
      await expect(card(page, 'Ui Bo')).toHaveAttribute('data-crew-readiness', 'disabled');
      // filters
      await page.locator('#cr-query').fill('Ui Ada');
      await expect(page.locator('[data-crew-card]')).toHaveCount(1);
      await page.locator('[data-action=crReset]').click();
      await page.locator('#cr-state').selectOption('disabled');
      await expect(page.locator('[data-crew-card]')).toHaveCount(1);
      await page.locator('[data-action=crReset]').click();
      // persistence across a reload
      await relogin(page);
      await page.goto('/#/agents');
      await expect(card(page, 'Ui Ada')).toContainText('1 Skills');
      await expect(card(page, 'Ui Bo')).toHaveAttribute('data-crew-readiness', 'disabled');
      // menu: duplicate, archive/restore, delete (owner confirmation)
      await card(page, 'Ui Bo').locator('[data-action=crMenu]').click();
      await page.locator('.fm-menu [data-action=crDuplicate]').click();
      await expect(card(page, 'Ui Bo (copy)')).toBeVisible();
      await card(page, 'Ui Bo (copy)').locator('[data-action=crMenu]').click();
      await page.locator('.fm-menu [data-action=crArchive]').click();
      await expect(card(page, 'Ui Bo (copy)')).toHaveCount(0);
      await page.locator('#cr-archived').selectOption('true');
      await expect(card(page, 'Ui Bo (copy)')).toBeVisible();
      await card(page, 'Ui Bo (copy)').locator('[data-action=crMenu]').click();
      await page.locator('.fm-menu [data-action=crDelete]').click();
      await expect(page.locator('dialog.confirm-dialog[open]')).toContainText('cannot be undone');
      await page.locator('dialog.confirm-dialog[open] [data-action=confirmOk]').click();
      await expect(card(page, 'Ui Bo (copy)')).toHaveCount(0);
      await page.locator('#cr-archived').selectOption('false');
      // a manager with reports cannot be deleted from the UI either
      await card(page, 'Ui Ada').locator('[data-action=crMenu]').click();
      await page.locator('.fm-menu [data-action=crDelete]').click();
      await page.locator('dialog.confirm-dialog[open] [data-action=confirmOk]').click();
      await expect(page.locator('dialog.confirm-dialog[open]')).toContainText('depend on this one');
      await page.keyboard.press('Escape');
      expect(await new AxeBuilder({ page }).analyze().then(r => r.violations.map(v => v.id))).toEqual([]);
      await snap(page, 'crew-list');
      // Indonesian and mobile
      await page.locator('#shell .lang-direct').click();
      await page.locator('.popover .menu-item', { hasText: 'Bahasa Indonesia' }).click();
      await expect(page.locator('[data-crew-page] .btn.primary').first()).toContainText('Buat Crew Member');
      await page.locator('#shell .lang-direct').click();
      await page.locator('.popover .menu-item', { hasText: 'English' }).click();
      await page.setViewportSize({ width: 390, height: 844 });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      await snap(page, 'crew-list-390');
      // cleanup with the API: leaves the workspace without test members
      const h = await headersFor(page, origin);
      for (const name of ['Ui Bo', 'Ui Ada']) {
        const list = (await (await page.request.get('/api/v1/crew?q=' + encodeURIComponent(name))).json()).items as Array<{ id: string }>;
        for (const m of list) await page.request.delete(`/api/v1/crew/${m.id}`, { headers: h });
      }
    });

    test('Create/Edit form: required indicators, trimmed sections, report channels and the Skill selector (#186)', async ({ page, baseURL }) => {
      test.setTimeout(240_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      // a disposable loopback receiver (not an external service) lets one webhook channel become genuinely connected
      const receiver = createServer((_q, res) => { res.statusCode = 204; res.end(); });
      await new Promise<void>(r => receiver.listen(0, '127.0.0.1', r));
      const port = (receiver.address() as { port: number }).port;
      const mkInt = async (name: string, connect: boolean) => {
        const r = await page.request.post('/api/v1/integrations', { headers: h, data: { kind: 'webhooks', name, config: { url: `http://127.0.0.1:${port}/hook`, allow_local: true, notify_alerts: true }, secret: 'k'.repeat(24) } });
        const id = (await r.json()).id as string;
        if (connect) await page.request.post(`/api/v1/integrations/${id}/connect`, { headers: h, data: {} });
        return id;
      };
      const hot = await mkInt('Ops hook', true);
      const cold = await mkInt('Cold hook', false);
      const skill = async (name: string) => (await (await page.request.post('/api/v1/skills', { headers: h, data: { name, description: 'Disposable form test skill.', category: 'general', instructions: 'Step 1' } })).json()) as { id: string };
      const a = await skill('Form Skill A'), b = await skill('Form Skill B'), off = await skill('Form Skill Off');
      const ada = await (await page.request.post('/api/v1/crew', { headers: h, data: { name: 'Form Ada', responsibilities: 'Existing duties.', role: 'Legacy Title' } })).json();
      await page.request.put(`/api/v1/crew/${ada.id}/skills/${off.id}`, { headers: h });
      await page.request.post(`/api/v1/skills/${off.id}/enabled`, { headers: h, data: { enabled: false } });
      await relogin(page);
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/agents');
      await page.locator('[data-action=crNew]').first().click();
      const dlg = page.locator('dialog[open]');
      await page.waitForTimeout(450);
      // no Role, no helper text, no combined or Organization headings; Engine and Brain keep their own labels
      await expect(dlg.locator('#cr-role-input')).toHaveCount(0);
      const text = (await dlg.innerText());
      for (const gone of ['Role', 'descriptive only', 'Engine & Brain', 'Organization', 'no credentials are stored here', 'optional, a short symbol']) expect(text).not.toContain(gone);
      for (const l of ['Engine (Runtime)', 'Brain (AI Provider)', 'Model (Model Provider)', 'Send reports via', 'Reports to']) await expect(dlg.getByText(l, { exact: true })).toBeVisible();
      await expect(dlg.locator('#cr-avatar')).toHaveCount(0); // the avatar is never typed
      await expect(dlg.locator('[data-crew-preview] [data-crew-avatar]')).toHaveCount(0); // empty name: neutral placeholder
      await dlg.locator('#cr-name').fill('qa Engineer');
      await expect(dlg.locator('[data-crew-preview] [data-crew-avatar]')).toHaveText('QA');
      await dlg.locator('#cr-name').fill('');
      // red asterisk only on what the backend rejects when empty; conditional ones appear with the provider Brain
      await expect(dlg.locator('.required')).toHaveCount(2);
      await expect(dlg.locator('label:has(#cr-name) .required')).toHaveCount(1);
      await expect(dlg.locator('label:has(#cr-responsibilities) .required')).toHaveCount(1);
      await expect(dlg.locator('label:has(#cr-description) .required, label:has(#cr-objectives) .required, label:has(#cr-instructions) .required')).toHaveCount(0);
      const red = await dlg.locator('.required').first().evaluate(e => [getComputedStyle(e).color, getComputedStyle(e.parentElement!).color]);
      expect(red[0]).not.toBe(red[1]);
      await dlg.locator('#cr-fb-switch').click();
      await expect(dlg.locator('.required')).toHaveCount(4);
      await dlg.locator('#cr-fb-switch').click();
      await expect(dlg.locator('.required')).toHaveCount(2);
      // inline localized validation, first invalid field is focused
      await dlg.locator('[data-action=crSave]').click();
      await expect(dlg.locator('#cr-name-err')).toHaveText('Enter a name.');
      await expect(dlg.locator('#cr-resp-err')).toBeVisible();
      await expect(dlg.locator('#cr-name')).toBeFocused();
      await snap(page, 'crew-form-validation');
      await dlg.locator('#cr-name').fill('Backend Engineer');
      for (const theme of ['light', 'dark']) {
        await page.evaluate(t => document.documentElement.setAttribute('data-theme', t), theme);
        await snap(page, `crew-create-${theme}`);
      }
      // report channel: Notification In-app is selected by default; only a connected, alert-enabled channel is offered
      await expect(dlg.locator('#cr-channel')).toContainText('Notification In-app');
      await expect(dlg.locator('input[name=channel]')).toHaveCount(0); // no cards or radios
      await dlg.locator('#cr-channel').click();
      await expect(dlg.locator('.cr-listbox [role=option]')).toHaveCount(2);
      await expect(dlg.locator(`.cr-listbox [data-option="${hot}"]`)).toHaveCount(1);
      await expect(dlg.locator(`.cr-listbox [data-option="${cold}"]`)).toHaveCount(0);
      await page.keyboard.press('Escape');
      await page.waitForTimeout(100);
      // Skill selector: counts, search, origin filter, chips, persistence of the selection across filters
      await expect(dlg.locator('[data-crew-skill-count]')).toContainText('0 selected');
      await expect(dlg.locator('[data-crew-selected]')).toHaveCount(0);
      await expect(dlg.locator('[data-skill-row="form-skill-off"]')).toHaveCount(0); // disabled Skills are not offered
      const rows = dlg.locator('[data-crew-skill-list] [data-skill-row]');
      const total = await rows.count();
      expect(total).toBeGreaterThanOrEqual(28);
      await dlg.locator('[data-action=crSkillOrigin][data-value=builtin]').click();
      expect(await rows.count()).toBe(26);
      await dlg.locator('[data-action=crSkillOrigin][data-value=all]').click();
      await dlg.locator('#cr-skill-query').fill('Form Skill');
      await expect(rows).toHaveCount(2);
      await dlg.locator('[data-crew-skill=form-skill-a]').check();
      await dlg.locator('[data-crew-skill=form-skill-b]').check();
      await expect(dlg.locator('[data-crew-skill-count]')).toContainText('2 selected');
      await dlg.locator('#cr-skill-query').fill('zzzz-no-match');
      await expect(dlg.locator('.cr-skill-empty')).toBeVisible();
      await expect(dlg.locator('[data-crew-selected] .cr-chip')).toHaveCount(2); // selection survives the search
      await dlg.locator('.cr-clear').click();
      await expect(dlg.locator('#cr-skill-query')).toHaveValue('');
      await dlg.locator('[data-action=crSkillOrigin][data-value=imported]').click();
      await expect(dlg.locator('[data-crew-selected] .cr-chip')).toHaveCount(2); // and the origin filter
      await dlg.locator('[data-action=crSkillOrigin][data-value=all]').click();
      await dlg.locator('[data-action=crSkillRemove][data-skill=form-skill-b]').click();
      await expect(dlg.locator('[data-crew-skill-count]')).toContainText('1 selected');
      expect((await page.request.get(`/api/v1/skills/${b.id}`)).status()).toBe(200); // removing a chip never deletes the Skill
      await dlg.locator('#cr-name').fill('Form Bo');
      await dlg.locator('#cr-responsibilities').fill('Reviews every change.');
      await choose(page, 'cr-channel', { value: hot });
      await dlg.locator('[data-action=crSave]').click();
      await expect(card(page, 'Form Bo')).toBeVisible();
      const bo = (await (await page.request.get('/api/v1/crew?q=Form%20Bo')).json()).items[0];
      expect([bo.report_channel_integration_id, bo.manager_id, bo.role, bo.skills.map((s: Json) => s.skill_id)]).toEqual([hot, null, 'Crew Member', [a.id]]);
      // reopening shows the saved values; a legacy Role is preserved when editing
      await card(page, 'Form Ada').locator('[data-action=crMenu]').click();
      await page.locator('.fm-menu [data-action=crEdit]').click();
      await page.waitForTimeout(450);
      await expect(dlg.locator('#cr-responsibilities')).toHaveValue('Existing duties.');
      await expect(dlg.locator('#cr-channel')).toContainText('Notification In-app');
      // an assigned Skill that was disabled stays visible with its real state and can be removed
      await expect(dlg.locator('[data-crew-selected] .cr-chip.cr-off')).toContainText('Disabled');
      await expect(dlg.locator('[data-skill-row="form-skill-off"]')).toContainText('Disabled');
      await snap(page, 'crew-form-edit-disabled-skill');
      for (const theme of ['light', 'dark']) {
        await page.evaluate(t => document.documentElement.setAttribute('data-theme', t), theme);
        await snap(page, `crew-edit-${theme}`);
      }
      await dlg.locator('[data-action=crSkillRemove][data-skill=form-skill-off]').click();
      await expect(dlg.locator('[data-skill-row="form-skill-off"]')).toHaveCount(0);
      await dlg.locator('[data-action=crSave]').click();
      await expect(dlg).toHaveCount(0);
      expect((await (await page.request.get(`/api/v1/crew/${ada.id}`)).json()).skills).toEqual([]);
      expect((await (await page.request.get(`/api/v1/crew/${ada.id}`)).json()).role).toBe('Legacy Title');
      // the saved channel is kept (with an honest state) when it later becomes unavailable
      const h2 = await headersFor(page, origin);
      const dis = await page.request.post(`/api/v1/integrations/${hot}/disable`, { headers: h2, data: {} });
      expect(dis.status(), await dis.text()).toBe(200);
      await relogin(page);
      await page.goto('/#/agents');
      await card(page, 'Form Bo').locator('[data-action=crMenu]').click();
      await page.locator('.fm-menu [data-action=crEdit]').click();
      await page.waitForTimeout(450);
      await expect(dlg.locator('#cr-channel')).toContainText('unavailable');
      await expect(dlg.locator('[data-channel-problem]')).toContainText('Choose another channel');
      await dlg.locator('[data-action=crSave]').click(); // never silently redirected: saving needs an explicit correction
      await expect(dlg.locator('#cr-channel')).toHaveAttribute('data-invalid', 'true');
      await choose(page, 'cr-channel', { value: '' });
      await expect(dlg.locator('[data-channel-problem]')).toHaveCount(0);
      await page.waitForTimeout(100);
      expect(await new AxeBuilder({ page }).include('dialog[open]').analyze().then(r => r.violations.map(v => [v.id, v.nodes[0]?.html.slice(0, 160)]))).toEqual([]);
      // layout: header and footer stay in the viewport, the body scrolls, nothing overflows (desktop, tablet, mobile)
      for (const [w, hh] of [[1440, 900], [820, 1100], [390, 780]] as [number, number][]) {
        await page.setViewportSize({ width: w, height: hh });
        await page.waitForTimeout(150);
        const g = await dlg.evaluate(d => {
          const r = (q: string) => d.querySelector(q)!.getBoundingClientRect();
          const body = d.querySelector('.dialog-body') as HTMLElement;
          return { head: r('.dialog-head').top >= 0, foot: r('.dialog-foot').bottom <= innerHeight + 1, overflowX: d.scrollWidth > d.clientWidth + 1 || body.scrollWidth > body.clientWidth + 1, scrolls: body.scrollHeight > body.clientHeight };
        });
        expect(g, `${w}x${hh}`).toMatchObject({ head: true, foot: true, overflowX: false });
        expect(g.scrolls).toBe(true);
        await snap(page, `crew-form-${w}`);
      }
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'dark'));
      await snap(page, 'crew-form-dark');
      await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'light'));
      // Indonesian labels and validation
      await page.evaluate(() => { (document.querySelector('dialog[open]') as HTMLDialogElement).close(); });
      await page.locator('#shell .lang-direct').click();
      await page.locator('.popover .menu-item', { hasText: 'Bahasa Indonesia' }).click();
      await page.locator('[data-action=crNew]').first().click();
      await page.waitForTimeout(450);
      await dlg.locator('[data-action=crSave]').click();
      await expect(dlg.locator('#cr-name-err')).toHaveText('Isi nama.');
      await expect(dlg.locator('label:has(#cr-name)')).toContainText('(wajib)');
      await page.evaluate(() => { (document.querySelector('dialog[open]') as HTMLDialogElement).close(); });
      await page.locator('#shell .lang-direct').click();
      await page.locator('.popover .menu-item', { hasText: 'English' }).click();
      // two Skills sharing a display name stay independently selectable (identified by id; the registry itself keeps names unique)
      await page.route('**/api/v1/skills', async route => {
        const res = await route.fetch();
        const body = await res.json();
        if (!Array.isArray(body.items)) return route.fulfill({ response: res, json: body }); // a request racing the re-login is answered 401: pass it through untouched
        const first = body.items.find((s: Json) => s.origin === 'builtin');
        body.items.push({ ...first, id: 'twin-id', slug: 'twin-slug', origin: 'custom' });
        await route.fulfill({ response: res, json: body });
      });
      await page.reload();
      await relogin(page);
      await page.goto('/#/agents');
      await page.locator('[data-action=crNew]').first().click();
      await page.waitForTimeout(450);
      const twin = dlg.locator('[data-crew-skill=twin-slug]');
      await expect(twin).toHaveCount(1);
      await twin.check();
      await expect(dlg.locator('[data-crew-skill-count]')).toContainText('1 selected');
      await expect(dlg.locator('.cr-chip')).toContainText('Custom');
      expect(await dlg.locator('input[data-crew-skill]:checked').count()).toBe(1);
      await snap(page, 'crew-form-twin-names');
      await page.unroute('**/api/v1/skills');
      await page.evaluate(() => { (document.querySelector('dialog[open]') as HTMLDialogElement).close(); });
      // cleanup
      const h3 = await headersFor(page, origin);
      for (const m of [bo.id, ada.id]) await page.request.delete(`/api/v1/crew/${m}`, { headers: h3 });
      for (const sk of [a, b, off]) await page.request.delete(`/api/v1/skills/${sk.id}`, { headers: h3 });
      // asserted, retried removal: an unchecked delete here once left an Integration behind on a slow runner (found by the
      // isolation guard, #207 Slice 3a)
      for (const i of [hot, cold]) {
        await expect(async () => {
          const r = await page.request.delete(`/api/v1/integrations/${i}`, { headers: h3 });
          expect([204, 404], `delete ${i}: ${r.status()} ${await r.text()}`).toContain(r.status());
        }).toPass({ timeout: 10_000 });
      }
      await new Promise(r => receiver.close(r));
    });

    test('Engine → Brain → Model selectors, compatibility and explicit fallback (#186)', async ({ page, baseURL }) => {
      test.setTimeout(240_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      // disposable loopback model catalog (not an external service): lists two model identifiers
      const catalog = createServer((_q, res) => { res.setHeader('content-type', 'application/json'); res.end(JSON.stringify({ data: [{ id: 'demo-model' }, { id: 'demo-model-2' }, { id: 'other-model' }] })); });
      await new Promise<void>(r => catalog.listen(0, '127.0.0.1', r));
      const port = (catalog.address() as { port: number }).port;
      const ids: string[] = [];
      const mk = async (data: Json, connect = true) => {
        const r = await page.request.post('/api/v1/integrations', { headers: h, data });
        const id = (await r.json()).id as string;
        ids.push(id);
        if (connect) await page.request.post(`/api/v1/integrations/${id}/connect`, { headers: h, data: {} });
        return id;
      };
      const brainCfg = { base_url: `http://127.0.0.1:${port}/v1`, allow_local: true };
      const key = 'k'.repeat(24);
      const oc = await mk({ kind: 'open_code' });
      const cx = await mk({ kind: 'codex' });
      const cc = await mk({ kind: 'claude_code' }, false); // never enabled: must not be offered
      const gw = await mk({ kind: 'openai', name: 'Local gateway', config: brainCfg, secret: key });
      const gw2 = await mk({ kind: 'openai', name: 'Second gateway', config: brainCfg, secret: key });
      const an = await mk({ kind: 'anthropic', name: 'Claude gateway', config: brainCfg, secret: key });
      const cold = await mk({ kind: 'openai', name: 'Cold gateway', config: brainCfg, secret: key }, false); // not connected
      const detail = async (id: string) => (await (await page.request.get(`/api/v1/integrations/${id}`)).json()) as Json;
      const gwOk = (await detail(gw)).status === 'connected' && (await detail(gw2)).status === 'connected';
      test.skip(!gwOk, 'loopback Brain could not be connected in this environment');
      const anOk = (await detail(an)).status === 'connected';
      // backend gate: disabled/unconnected Brain and Engine are refused, incompatibility is enforced server side
      const ada = await (await page.request.post('/api/v1/crew', { headers: h, data: { name: 'Sel Ada', responsibilities: 'Duties.' } })).json();
      const patch = (data: Json) => page.request.patch(`/api/v1/crew/${ada.id}`, { headers: h, data: { row_version: ada.row_version, ...data } });
      const codeOf = async (r: Awaited<ReturnType<typeof patch>>) => (await r.json()).field_errors?.[0]?.code;
      expect(await codeOf(await patch({ brain_integration_id: cold, brain_model: 'demo-model' }))).toBe('CREW_BRAIN_UNAVAILABLE');
      expect(await codeOf(await patch({ engine_integration_id: cc }))).toBe('CREW_ENGINE_UNAVAILABLE');
      expect(await codeOf(await patch({ brain_integration_id: gw, brain_model: 'no-such-model' }))).toBe('CREW_MODEL_UNKNOWN');
      expect(await codeOf(await patch({ brain_integration_id: gw }))).toBe('CREW_MODEL_REQUIRED'); // a Model is never guessed
      expect(await codeOf(await patch({ engine_integration_id: cx, brain_integration_id: an, brain_model: 'demo-model' }))).toBe(anOk ? 'CREW_ENGINE_BRAIN_INCOMPATIBLE' : 'CREW_BRAIN_UNAVAILABLE');
      const compat = (await (await page.request.get('/api/v1/crew/compatibility')).json()).items as Array<{ engine_id: string; brain_id: string; state: string }>;
      expect(compat.find(c => c.engine_id === oc && c.brain_id === gw)?.state).toBe('unverified'); // documented, not yet proven by an execution
      expect(compat.find(c => c.engine_id === cx && c.brain_id === an)?.state ?? 'incompatible').toBe('incompatible');
      expect(compat.some(c => c.engine_id === cc)).toBe(false);
      await page.request.delete(`/api/v1/crew/${ada.id}`, { headers: h });

      await relogin(page);
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/agents');
      await page.locator('[data-action=crNew]').first().click();
      const dlg = page.locator('dialog[open]');
      await page.waitForTimeout(450);
      const opts = () => page.locator('.cr-listbox [role=option]');
      // Engine: canonical titles only, enabled instances only, no raw kinds
      await dlg.locator('#cr-engine').click();
      const engineText = (await page.locator('.cr-listbox').innerText());
      expect(engineText).toContain('OpenCode');
      expect(engineText).toContain('Codex');
      expect(engineText).not.toMatch(/open_code|claude_code|Claude Code/);
      await opts().filter({ hasText: 'OpenCode' }).first().click();
      // Model is disabled until a Brain is chosen
      await expect(dlg.locator('#cr-model')).toBeDisabled();
      await expect(dlg.locator('#cr-model')).toContainText('Select a Brain first');
      await dlg.locator('#cr-brain').click();
      const brainText = await page.locator('.cr-listbox').innerText();
      expect(brainText).toContain('Local gateway — OpenAI-compatible');
      expect(brainText).not.toContain('Cold gateway');
      await expect(opts().filter({ hasText: 'Local gateway' })).toContainText('Connected');
      await expect(opts().filter({ hasText: 'Local gateway' })).not.toContainText('verified inference');
      await snap(page, 'crew-form-brain-list');
      await opts().filter({ hasText: 'Local gateway' }).click();
      // searchable Model catalog of exactly this Brain; no manual entry
      await dlg.locator('#cr-model').click();
      await expect(opts()).toHaveCount(3);
      await page.locator('.cr-combo-search').fill('model-2');
      await expect(opts()).toHaveCount(1);
      await opts().first().click();
      await expect(dlg.locator('#cr-model')).toContainText('demo-model-2');
      await expect(dlg.locator('input#cr-model')).toHaveCount(0);
      // changing the Brain clears a Model that its catalog does not contain, and keeps one it does
      await dlg.locator('#cr-brain').click();
      await opts().filter({ hasText: 'Second gateway' }).click();
      await expect(dlg.locator('#cr-model')).toContainText('demo-model-2'); // same exact identifier exists in the second catalog
      // fallback: off by default, both selectors required once on, identical pair rejected, alternative Model accepted
      await expect(dlg.locator('#cr-fb-switch')).toHaveAttribute('aria-checked', 'false');
      await expect(dlg.locator('#cr-fb-brain')).toHaveCount(0);
      await dlg.locator('#cr-name').fill('Sel Bo');
      await dlg.locator('#cr-responsibilities').fill('Selects things.');
      await dlg.locator('#cr-fb-switch').click();
      await dlg.locator('[data-action=crSave]').click();
      await expect(dlg.locator('#cr-fb-brain')).toBeFocused();
      await dlg.locator('#cr-fb-brain').click();
      await opts().filter({ hasText: 'Second gateway' }).click();
      await dlg.locator('#cr-fb-model').click();
      await opts().filter({ hasText: /^\s*demo-model-2\s*$/ }).click();
      await dlg.locator('[data-action=crSave]').click();
      await expect(dlg.locator('.cr-err').filter({ hasText: 'must differ' })).toBeVisible();
      await dlg.locator('#cr-fb-model').click();
      await opts().filter({ hasText: /^\s*other-model\s*$/ }).click();
      await snap(page, 'crew-form-fallback');
      await dlg.locator('[data-action=crSave]').click();
      await expect(card(page, 'Sel Bo')).toBeVisible();
      const bo = (await (await page.request.get('/api/v1/crew?q=Sel%20Bo')).json()).items[0];
      expect([bo.engine_integration_id, bo.brain_integration_id, bo.brain_model, bo.fallback_enabled, bo.fallback_brain_integration_id, bo.fallback_model]).toEqual([oc, gw2, 'demo-model-2', true, gw2, 'other-model']);
      expect(bo.compatibility.state).toBe('unverified');
      expect(bo.fallback.state).toBe('ready');
      // saved values survive a reload; disabling fallback keeps the saved pair; a Brain that stops being connected is reported
      await relogin(page);
      await page.goto('/#/agents');
      await card(page, 'Sel Bo').locator('[data-action=crMenu]').click();
      await page.locator('.fm-menu [data-action=crEdit]').click();
      await page.waitForTimeout(450);
      await expect(dlg.locator('#cr-model')).toContainText('demo-model-2');
      await expect(dlg.locator('#cr-fb-model')).toContainText('other-model');
      await dlg.locator('#cr-fb-switch').click();
      await dlg.locator('[data-action=crSave]').click();
      await expect(dlg).toHaveCount(0);
      const off = (await (await page.request.get(`/api/v1/crew/${bo.id}`)).json());
      expect([off.fallback_enabled, off.fallback_model, off.fallback.state]).toEqual([false, 'other-model', 'off']);
      const h2 = await headersFor(page, origin);
      await page.request.post(`/api/v1/integrations/${gw}/disable`, { headers: h2, data: {} });
      const still = (await (await page.request.get(`/api/v1/crew/${bo.id}`)).json()).readiness.reasons.map((x: Json) => x.code as string);
      expect(still.filter((c: string) => c.startsWith('BRAIN_'))).toEqual([]); // gw2 is the primary; only the Engine (not execution-verified here) is reported
      await page.request.post(`/api/v1/integrations/${gw2}/disable`, { headers: h2, data: {} });
      const gone = await (await page.request.get(`/api/v1/crew/${bo.id}`)).json();
      expect(gone.readiness.reasons.map((x: Json) => x.code)).toContain('BRAIN_DISABLED');
      expect(gone.brain_model).toBe('demo-model-2'); // never replaced silently
      await page.request.delete(`/api/v1/crew/${bo.id}`, { headers: h2 });
      // remove every integration this test created and prove it: a silent failure here leaks state into later suites
      for (const i of ids) {
        await expect(async () => {
          const r = await page.request.delete(`/api/v1/integrations/${i}`, { headers: h2 });
          expect([204, 404], `delete ${i}: ${r.status()} ${await r.text()}`).toContain(r.status());
        }).toPass({ timeout: 10_000 });
      }
      await new Promise(r => catalog.close(r));
    });
    test('Set up links keep the unsaved form and open the matching Integrations category (#186)', async ({ page, baseURL }) => {
      test.setTimeout(120_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      await relogin(page);
      const live = (await (await page.request.get('/api/v1/integrations')).json()).items as Array<{ kind: string; enabled: boolean }>;
      test.skip(live.some(i => i.enabled), 'needs a workspace without enabled Engines or Brains');
      await page.setViewportSize({ width: 390, height: 800 });
      await page.goto('/#/agents');
      await page.locator('[data-action=crNew]').first().click();
      await page.waitForTimeout(450);
      const dlg = page.locator('dialog[open]');
      await dlg.locator('#cr-name').fill('Draft Dee');
      await dlg.locator('#cr-responsibilities').fill('Keeps the draft.');
      await dlg.locator('#cr-fb-switch').click();
      await expect(dlg.getByRole('link', { name: 'Set up an Engine' })).toBeVisible();
      await expect(dlg.getByRole('link', { name: 'Set up a Brain' })).toHaveCount(2);
      // keyboard-reachable and styled as a link
      await dlg.getByRole('link', { name: 'Set up an Engine' }).focus();
      await expect(dlg.getByRole('link', { name: 'Set up an Engine' })).toBeFocused();
      await expect(dlg.locator('#cr-engine')).toHaveAttribute('aria-describedby', 'cr-engine-note');
      for (const theme of ['light', 'dark']) {
        await page.evaluate(t => document.documentElement.setAttribute('data-theme', t), theme);
        expect((await new AxeBuilder({ page }).include('dialog[open]').analyze()).violations.filter(v => v.id === 'color-contrast')).toEqual([]);
        await snap(page, `crew-setup-links-${theme}`);
      }
      await dlg.getByRole('link', { name: 'Set up an Engine' }).click();
      await expect(page).toHaveURL(/#\/integrations$/);
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await expect(page.locator('#field-ig-category')).toHaveValue('runtime');
      await page.goBack();
      await expect(page.locator('dialog[open] #cr-name')).toHaveValue('Draft Dee');
      await expect(page.locator('dialog[open] #cr-responsibilities')).toHaveValue('Keeps the draft.');
      await expect(page.locator('dialog[open] #cr-fb-switch')).toHaveAttribute('aria-checked', 'true');
      await expect(page.locator('dialog[open] #cr-engine')).toContainText('Not configured'); // nothing auto-selected
      await page.locator('dialog[open]').getByRole('link', { name: 'Set up a Brain' }).first().click();
      await expect(page.locator('#field-ig-category')).toHaveValue('models');
      await page.goBack();
      await expect(page.locator('dialog[open] #cr-name')).toHaveValue('Draft Dee');
      // cancelling discards the draft: reopening later starts empty
      await page.locator('dialog[open] .dialog-foot .btn.quiet').click();
      await page.goto('/#/integrations');
      await page.goBack();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
    });

    test('Run Crew (#186 slice 4): honest entry point, saved configuration, no fake activity, bounded filtered history', async ({ page, baseURL }) => {
      test.setTimeout(120_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      const made = await (await page.request.post('/api/v1/crew', { headers: h, data: { name: 'Run Rae', responsibilities: 'Runs checks.' } })).json();
      // history API: filters and bounded pages; nothing is invented for a Crew Member that never ran
      for (const q of ['state=running', 'state=queued', 'project_id=nope', 'engine_kind=opencode', `crew_id=${made.id}&offset=5&limit=500`]) {
        const r = await page.request.get(`/api/v1/crew-executions?${q}`);
        expect([r.status(), (await r.json()).items]).toEqual([200, []]);
      }
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/agents');
      await expect(card(page, 'Run Rae')).toBeVisible();
      await expect(page.locator('[data-crew-working]')).toHaveCount(0); // nothing is Working without an active execution
      await page.locator('[data-crew-run-btn]').first().click();
      const dlg = page.locator('dialog[open][data-crew-run]');
      await expect(dlg).toBeVisible();
      await expect(dlg.locator('[data-run-readiness]')).toHaveText('Draft');
      await expect(dlg.locator('[data-run-reasons] li')).toHaveCount(2); // actionable reasons: no Engine, no Brain
      await expect(dlg.locator('[data-action=runStart]')).toBeDisabled(); // not ready: the backend would refuse, so the UI does not offer it
      await expect(dlg.locator('#run-project')).toHaveValue(''); // no project is chosen for the owner
      await page.waitForTimeout(500); // let the dialog's open transition finish so contrast is measured on final colours
      expect((await new AxeBuilder({ page }).include('dialog[open]').analyze()).violations).toEqual([]);
      await snap(page, 'crew-run-dialog');
      await page.keyboard.press('Escape');
      // inspect shows an honest empty history
      await page.locator('[data-crew-menu]').first().click();
      await page.locator('[data-action=crInspect]').click();
      await expect(page.locator('dialog[open] [data-exec-empty]')).toContainText('has not run yet');
      await page.keyboard.press('Escape');
      expect((await page.request.delete(`/api/v1/crew/${made.id}`, { headers: h })).status()).toBe(204);
    });
  });
}
