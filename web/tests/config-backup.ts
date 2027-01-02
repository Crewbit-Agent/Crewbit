import { expect, test } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { readFileSync } from 'node:fs';
import { signIn, snap } from './ui-regressions';
import { settled } from './settle';
import { db } from './notifications';

// Settings › Data & Storage backup, export and import (#23). Registered from foundation.spec.ts (shared disposable server).
const secret = process.env.CREWBIT_E2E_OWNER!;
// A stored appearance overrides the browser's theme and language, so this test removes everything it stored.
const forget = () => db("delete from settings where key in ('ui.appearance','notifications.preferences','configuration.backup')");

export function registerConfigBackupTests() {
  test.describe('configuration backup (#23)', () => {
  test.afterEach(forget);
    test('configuration backup, restore, export and import change preferences only (#23)', async ({ page, baseURL }) => {
      test.setTimeout(120_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      // the UI only has write rights after a login in this page load
      await page.context().clearCookies();
      await page.goto('/');
      await page.locator('#auth-login-password').fill(secret);
      await page.locator('[data-auth-submit]').click();
      await expect(page.locator('#shell')).toBeVisible();
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/settings');
      await page.locator('[data-action=stTab][data-value=storage]').click();
      const panel = page.locator('[data-config-backup]');
      const theme = () => page.evaluate(() => document.documentElement.getAttribute('data-theme'));
      const saved = async () => (await (await page.request.get('/api/v1/settings/configuration')).json()).settings;
      await expect(page.locator('[data-database-size]')).toContainText('MB');
      await expect(panel.locator('[data-action=stMigrate]')).toBeDisabled();

      await panel.locator('[data-action=stMakeBackup]').click();
      await expect(panel.getByRole('status')).toHaveText('Configuration backup saved on this server.');
      await expect(panel.locator('[data-config-latest]')).not.toHaveText('No local backup yet');
      const before = await saved();

      const [download] = await Promise.all([page.waitForEvent('download'), panel.locator('[data-action=stExport]').click()]);
      expect(download.suggestedFilename()).toBe('crewbit-configuration.json');
      const exported = JSON.parse(readFileSync(await download.path(), 'utf8'));
      expect(exported.format).toBe('crewbit.configuration');
      expect(Object.keys(exported.settings).every(k => ['appearance', 'notifications'].includes(k))).toBe(true);

      // import: review first, then apply
      const importDialog = page.locator('dialog[open][data-config-import]');
      const choose = async (body: unknown) => {
        await panel.locator('[data-action=stImport]').click();
        await importDialog.locator('#cfg-file').setInputFiles({ name: 'c.json', mimeType: 'application/json', buffer: Buffer.from(typeof body === 'string' ? body : JSON.stringify(body)) });
      };
      await choose('not json');
      await expect(importDialog.getByRole('alert')).toBeVisible();
      await expect(importDialog.locator('[data-action=stReviewImport]')).toBeDisabled();
      await page.keyboard.press('Escape');
      const other = { ...exported, settings: { appearance: { theme: 'light', locale: 'en' }, notifications: { ...exported.settings.notifications, severity: 'urgent' } } };
      await choose(other);
      await expect(importDialog.locator('[data-config-sections] .pill')).toHaveText(['Appearance', 'Notifications']);
      await settled(page);
      expect((await new AxeBuilder({ page }).include('dialog[open]').analyze()).violations).toEqual([]);
      await snap(page, 'cfg-import-en-dark-1440');
      expect((await saved()).notifications.severity, 'choosing a file changes nothing').toBe(before.notifications.severity);
      await importDialog.locator('[data-action=stReviewImport]').click();
      await expect(panel.getByRole('status')).toHaveText('Configuration applied.');
      expect((await saved()).notifications.severity).toBe('urgent');
      await expect.poll(theme).toBe('light');

      // a document that tries to carry anything else is refused as a whole
      await choose({ ...other, settings: { ...other.settings, autonomy: { enabled: true } } });
      await importDialog.locator('[data-action=stReviewImport]').click();
      await expect(panel.getByRole('alert')).toHaveText('That is not a supported Crewbit configuration. Nothing was changed.');

      // restore the backup after an explicit confirmation
      await panel.locator('[data-action=stRestore]').click();
      await page.locator('dialog[open] [data-action=confirmOk]').click();
      await expect(panel.getByRole('status')).toHaveText('Configuration applied.');
      expect((await saved()).notifications).toEqual(before.notifications);

      await page.setViewportSize({ width: 320, height: 640 });
      await settled(page);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), '320 overflow').toBe(true);
      await panel.scrollIntoViewIfNeeded();
      await snap(page, 'cfg-panel-en-320');
    });
  });
}
