import { expect, test } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { signIn } from './ui-regressions';
import { cleanup, headersFor, relogin, shot } from './crew-schedule';
import { settled } from './settle';

// Crew autonomy controls (#186): the workspace policy in Settings and the per-Crew permissions. Real owner session, database and
// Rust-hosted SPA. Nothing here starts an Engine; enforcement is covered by the crewbit-server Crew tests.
export function registerAutonomyUiTests() {
  test('crew autonomy: the owner sets the workspace policy and per-Crew permissions from the UI (#186)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const headers = await headersFor(page, origin);
    const made = await page.request.post('/api/v1/crew', { headers, data: { name: 'Autonomy fixture', description: 'Profile.', responsibilities: 'Duties.' } });
    expect(made.status(), await made.text()).toBe(201);
    const id = (await made.json()).id as string;
    const policy = async () => await (await page.request.get('/api/v1/crew-policy')).json();
    // other suites share this server and may leave the policy switched on: start from off and restore what was there afterwards
    const put = async (h: Record<string, string>, change: Record<string, unknown>) => {
      const values = { ...await policy(), ...change };
      values.expected_version = values.row_version;
      delete values.row_version;
      delete values.updated_at;
      expect((await page.request.put('/api/v1/crew-policy', { headers: h, data: values })).status()).toBe(200);
    };
    const before = await policy();
    await put(headers, { autonomy_enabled: false });
    await relogin(page);

    await page.goto('/#/settings');
    await page.locator('[data-action=stTab][data-value=execution]').click();
    const panel = page.locator('[data-autonomy-policy]');
    await expect(panel.locator('[data-au-enabled]')).toHaveAttribute('aria-checked', 'false');
    await expect(panel.locator('[data-au-save]')).toBeDisabled();
    await panel.locator('#au-max_depth').fill('99');
    await expect(panel.locator('[data-au-save]')).toBeDisabled(); // out of range: never sent
    await panel.locator('#au-max_depth').fill('2');
    await panel.locator('[data-au-enabled]').click();
    await panel.locator('[data-au-save]').click();
    await expect(panel).toContainText('Autonomy settings saved.');
    expect(await policy()).toMatchObject({ autonomy_enabled: true, max_depth: 2, max_crew_members: before.max_crew_members });
    await settled(page);
    expect((await new AxeBuilder({ page }).include('[data-autonomy-policy]').analyze()).violations).toEqual([]);
    await shot(page, 'autonomy-policy');

    await page.goto('/#/agents');
    await page.locator('[data-crew-menu]').first().click();
    await page.locator('[data-action=crInspect]').click();
    const grants = page.locator('dialog[open] [data-crew-recruit-grant]');
    for (const key of ['knowledge_write', 'skill_write', 'report']) {
      const toggle = grants.locator(`[data-grant=${key}]`);
      await expect(toggle).toHaveAttribute('aria-checked', 'false');
      await toggle.click();
      await expect(toggle).toHaveAttribute('aria-checked', 'true');
    }
    expect(await (await page.request.get(`/api/v1/crew/${id}/grants`)).json()).toEqual({ recruit: false, knowledge_write: true, skill_write: true, report: true });
    await settled(page);
    expect((await new AxeBuilder({ page }).include('dialog[open]').analyze()).violations).toEqual([]);
    await grants.scrollIntoViewIfNeeded();
    // only the dialog body scrolls, so the header can never scroll out of view
    expect(await page.locator('dialog[open]').evaluate((d) => d.scrollHeight - d.clientHeight)).toBeLessThanOrEqual(1);
    await shot(page, 'autonomy-grants');
    await page.keyboard.press('Escape');

    await put(await headersFor(page, origin), { autonomy_enabled: before.autonomy_enabled, max_depth: before.max_depth });
    await cleanup(page, origin, [id]);
  });
}
