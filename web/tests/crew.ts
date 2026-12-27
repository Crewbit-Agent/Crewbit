import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { signIn, snap } from './ui-regressions';

// Functional Crew Management, slice 1 (#186). Registered from foundation.spec.ts so it shares the disposable Rust server.
const secret = process.env.CREWBIT_E2E_OWNER!;
type Json = Record<string, unknown>;

async function headersFor(page: Page, origin: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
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
      const mk = async (name: string, extra: Json = {}) => (await (await post('/api/v1/crew', { name, role: 'Engineer', ...extra })).json()) as Json & { id: string; row_version: number };
      // identity validation and unknown fields
      expect((await post('/api/v1/crew', { name: '', role: 'x' })).status()).toBe(400);
      expect((await post('/api/v1/crew', { name: 'x', role: 'x', permissions: ['everything'] })).status()).toBe(422);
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
      await dlg.locator('#cr-name').fill('Ui Ada');
      await dlg.locator('#cr-role-input').fill('Backend Developer');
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
      await dlg.locator('#cr-role-input').fill('QA Engineer');
      await dlg.locator('#cr-manager').selectOption({ label: 'Ui Ada · Backend Developer' });
      await dlg.locator('[data-action=crSave]').click();
      await expect(card(page, 'Ui Bo')).toContainText('Reports to Ui Ada');
      await card(page, 'Ui Ada').locator('[data-action=crMenu]').click();
      await page.locator('.fm-menu [data-action=crEdit]').click();
      await dlg.locator('#cr-manager').selectOption({ label: 'Ui Bo · QA Engineer' });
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
  });
}
