import { expect, test } from '@playwright/test';
import { signIn } from './ui-regressions';
import { cleanup, headersFor, relogin, shot } from './crew-schedule';
import { settled } from './settle';

// Crew layout regressions (#245): the identity row of the create form and the names on Organization.
export function registerCrewLayoutTests() {
  test('crew layout: the Name field fills a phone width and Organization names are left aligned (#245)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const headers = await headersFor(page, origin);
    const made = await page.request.post('/api/v1/crew', { headers, data: { name: 'Layout', description: 'Profile.', responsibilities: 'Plans the project, assigns the work and writes the reports.' } });
    expect(made.status(), await made.text()).toBe(201);
    const id = (await made.json()).id as string;
    await relogin(page);

    for (const width of [1440, 390, 320]) {
      await page.setViewportSize({ width, height: 844 });
      await page.goto('/#/agents');
      await page.locator('[data-action=crNew]').first().click();
      await page.locator('#cr-name').waitFor();
      await settled(page);
      const row = await page.locator('dialog[open] .cr-row').evaluate((r) => {
        const box = (s: string) => r.querySelector(s)!.getBoundingClientRect();
        return { preview: box('[data-crew-preview]').width, name: box('#cr-name').width, gapRight: r.getBoundingClientRect().right - box('#cr-name').right, overflow: r.scrollWidth - r.clientWidth };
      });
      expect(row.preview, `avatar column at ${width}`).toBeLessThanOrEqual(49);
      expect(row.name, `name field at ${width}`).toBeGreaterThan(180);
      expect(Math.abs(row.gapRight)).toBeLessThanOrEqual(1);
      expect(row.overflow).toBeLessThanOrEqual(0);
      await shot(page, `crew-form-${width}`);
      await page.keyboard.press('Escape');

      await page.goto('/#/agents');
      await page.locator('[data-crew-tab=organization]').click();
      const node = page.locator(`[data-org-node="${id}"]`);
      await node.waitFor();
      await settled(page);
      // the text itself, not the button box, must start where the role line starts
      const left = await node.evaluate((n) => {
        const textLeft = (s: string) => { const range = document.createRange(); range.selectNodeContents(n.querySelector(s)!); return range.getBoundingClientRect().left; };
        return { name: textLeft('.co-name'), role: textLeft('.co-main small') };
      });
      expect(Math.abs(left.name - left.role), `name alignment at ${width}`).toBeLessThanOrEqual(1);
      await shot(page, `crew-org-${width}`);
    }
    await cleanup(page, origin, [id]);
  });
}
