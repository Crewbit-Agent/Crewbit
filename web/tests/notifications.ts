import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { execFileSync } from 'node:child_process';
import { project, signIn, snap } from './ui-regressions';

// Simplified navigation and the global Notification modal (#203). Registered from foundation.spec.ts (shared disposable server).
// Notification rows are written straight into the disposable test database (the product only raises them from real events);
// everything the modal does with them goes through the real backend.
const secret = process.env.CREWBIT_E2E_OWNER!;
type Json = Record<string, unknown>;

function db(sql: string, rows: Array<Array<string | number | null>> = []) {
  execFileSync('python3', ['-c', `
import os,sqlite3,sys,json
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
c=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
sql=sys.argv[1]
rows=json.loads(sys.argv[2])
if rows:
    for r in rows: c.execute(sql,r)
else: c.execute(sql)
c.commit()`, sql, JSON.stringify(rows)]);
}
const INS = 'insert into notifications(id,kind,severity,entity_id,summary,created_at,last_at,read_at,occurrences) values (?,?,?,?,?,?,?,?,1)';
const clear = () => db('delete from notifications');
const bell = (page: Page) => page.locator('#shell .bell');
const modal = (page: Page) => page.locator('dialog[open][data-notifications]');
/** The UI only has write rights (CSRF) after a login in this page load; a reload restores a read-only session. */
async function relogin(page: Page) {
  await page.context().clearCookies();
  await page.goto('/');
  await page.locator('#auth-login-password').fill(secret);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
}
async function headersFor(page: Page, origin: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
}

export function registerNotificationTests() {
  test.describe('navigation & notification modal (#203)', () => {
    test('primary bar, Workspace order, More contents and the legacy route', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const id = await project(page, origin, 'nav-203');
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto(`/#/p/${id}/kanban`);
      await page.goto('/#/overview');
      await expect(page.locator('.primary-nav > button')).toHaveText(['Workspace', 'Knowledge', 'Development', 'Monitoring', 'More']);
      await expect(page.locator('.under-line .context-tabs button')).toHaveText(['Overview', 'Projects', 'Integration', 'Skill', 'Crew', 'Workflows']);
      await snap(page, 'nav203-desktop-en');
      await page.locator('.context-tabs [data-value=integrations]').click();
      await expect(page).toHaveURL(/#\/integrations/);
      await expect(page.locator('h1')).toHaveText('Integrations');
      await expect(page.locator('.primary-nav [aria-current]')).toHaveAttribute('data-value', 'workspace');
      await page.locator('.primary-nav .more').click();
      await expect(page.locator('.popover .menu-item')).toHaveText(['Source Control', 'Settings']);
      await snap(page, 'nav203-more');
      await page.keyboard.press('Escape');
      // legacy deep link: a valid page, and the modal opens instead of a broken route
      await page.goto('/#/notifications');
      await expect(modal(page)).toBeVisible();
      await expect(page).toHaveURL(/#\/overview/);
      await page.keyboard.press('Escape');
      await expect(modal(page)).toHaveCount(0);
      // compact layouts: exactly five bottom items, Notifications stays in the header
      for (const [w, hgt] of [[1024, 768], [768, 1024], [390, 844], [320, 640]] as const) {
        await page.setViewportSize({ width: w, height: hgt });
        await page.goto('/#/overview');
        if (w <= 840) {
          await expect(page.locator('.bottom-nav .bn-item')).toHaveCount(5);
          expect(await page.locator('.bottom-nav .bn-item').evaluateAll(n => n.map(e => e.getAttribute('aria-label')))).toEqual(['Workspace', 'Knowledge', 'Development', 'Monitoring', 'More']);
        }
        await expect(bell(page)).toBeVisible();
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${w} overflow`).toBe(true);
        await snap(page, `nav203-${w}-en-dark`);
      }
      await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'id'); localStorage.setItem('crewbit.theme', 'light'); });
      for (const w of [1440, 390]) {
        await page.setViewportSize({ width: w, height: 900 });
        await page.reload();
        await snap(page, `nav203-${w}-id-light`);
      }
      await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'en'); localStorage.setItem('crewbit.theme', 'dark'); });
    });

    test('Notification modal: tabs, read state, badge, persistence, links, states and responsive fit', async ({ page, baseURL }) => {
      test.setTimeout(150_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      const made = await (await page.request.post('/api/v1/integrations', { headers: h, data: { kind: 'webhooks', name: 'Nav hook', config: { url: 'http://127.0.0.1:9/hook', allow_local: true }, secret: 'k'.repeat(24) } })).json() as Json;
      try {
        const now = Date.now();
        clear();
        db(INS, [
          ['n1', 'integration.unavailable', 'error', String(made.id), 'Nav hook is unavailable (TEST).', now - 120_000, now - 120_000, null],
          ['n2', 'crew.execution_completed', 'info', 'crew-exec:does-not-exist', 'Crew Ada completed. Execution does-not-exist.', now - 3_600_000, now - 3_600_000, null],
          ['n3', 'crew.report', 'info', 'report:x', 'Crew Ada: weekly summary — nothing to act on.', now - 86_400_000, now - 86_400_000, null],
          ['n4', 'crew.execution_started', 'info', 'crew-exec:old:started', 'Crew Bo started execution old.', now - 172_800_000, now - 172_800_000, now - 100_000],
        ]);
        await page.setViewportSize({ width: 1440, height: 900 });
        await relogin(page);
        await page.goto('/#/skills');
        await expect(bell(page).locator('[data-bell-badge]')).toHaveText('3');
        // opening does not navigate, mark anything read, or change the badge
        await bell(page).click();
        await expect(modal(page)).toBeVisible();
        await expect(page).toHaveURL(/#\/skills/);
        await expect(modal(page).locator('[data-nt-tab=unread]')).toHaveAttribute('aria-selected', 'true');
        await expect(modal(page).locator('[data-nt-tab]')).toHaveCount(2);
        await expect(modal(page).locator('[data-nt-list=unread] .nt-row')).toHaveCount(3);
        await expect(modal(page).locator('[data-nt-dot]')).toHaveCount(3);
        await expect(bell(page).locator('[data-bell-badge]')).toHaveText('3');
        await page.waitForTimeout(400);
        expect((await new AxeBuilder({ page }).include('dialog[open]').analyze()).violations).toEqual([]);
        await snap(page, 'nt-unread-en-dark-1440');
        // Read tab shows only read records, without an unread indicator
        await modal(page).locator('[data-nt-tab=read]').click();
        await expect(modal(page).locator('.nt-row')).toHaveCount(1);
        await expect(modal(page).locator('[data-nt-dot]')).toHaveCount(0);
        await snap(page, 'nt-read-en-dark-1440');
        await modal(page).locator('[data-nt-tab=unread]').click();
        // a notification without a destination is only marked read, and moves to Read
        await modal(page).locator('[data-nt-id=n3] .nt-item').click();
        await expect(modal(page).locator('[data-nt-id=n3]')).toHaveCount(0);
        await expect(page).toHaveURL(/#\/skills/);
        expect((await (await page.request.get('/api/v1/alerts?unread=true')).json()).unread).toBe(2);
        // a destination that no longer exists is reported, never navigated to; the record is still marked read
        await modal(page).locator('[data-nt-id=n2] .nt-item').click();
        await expect(modal(page).locator('[data-nt-id=n2]')).toHaveCount(0);
        await expect(page).toHaveURL(/#\/skills/);
        await expect(modal(page)).toBeVisible();
        await modal(page).locator('[data-nt-tab=read]').click();
        await expect(modal(page).locator('[data-nt-id=n2] [data-nt-gone]')).toHaveCount(0); // gone flag is per session view; the read row stays listed
        await expect(modal(page).locator('.nt-row')).toHaveCount(3);
        // persistence: reload keeps the count (backend state), and the badge reflects the one remaining
        await page.reload();
        await expect(bell(page).locator('[data-bell-badge]')).toHaveText('1');
        // a restored (read-only) session cannot write: the modal says so instead of failing silently
        await bell(page).click();
        await modal(page).locator('[data-nt-id=n1] .nt-item').click();
        await expect(modal(page).locator('[data-nt-login]')).toBeVisible();
        await expect(modal(page).locator('[data-nt-id=n1]')).toHaveCount(1);
        await page.keyboard.press('Escape');
        await relogin(page);
        // a valid destination: marks read, closes the modal, navigates to the real integration page
        await bell(page).click();
        await modal(page).locator('[data-nt-id=n1] .nt-item').click();
        await expect(modal(page)).toHaveCount(0);
        await expect(page).toHaveURL(/#\/integrations/);
        await expect(bell(page).locator('[data-bell-badge]')).toHaveCount(0);
        // empty states + mark all
        await bell(page).click();
        await expect(modal(page).locator('[data-nt-empty=unread]')).toHaveText('You’re all caught up.');
        await expect(modal(page).locator('[data-action=ntReadAll]')).toHaveCount(0);
        await snap(page, 'nt-empty-en-dark-1440');
        await page.keyboard.press('Escape');
        await expect(bell(page)).toBeFocused(); // focus returns to the opener
        db('update notifications set read_at=null where id in (?)', [['n3'], ['n4']]);
        await relogin(page);
        await expect(bell(page).locator('[data-bell-badge]')).toHaveText('2');
        await bell(page).click();
        await modal(page).locator('[data-action=ntReadAll]').click();
        await expect(modal(page).locator('[data-nt-empty=unread]')).toBeVisible();
        expect((await (await page.request.get('/api/v1/alerts?unread=true')).json()).unread).toBe(0);
        expect((await (await page.request.get('/api/v1/alerts?read=true&limit=100')).json()).notifications.length).toBe(4); // nothing was deleted
        await modal(page).locator('[data-nt-tab=read]').click();
        await expect(modal(page).locator('.nt-row')).toHaveCount(4);
        // large counts show 99+ while the backend keeps the real number
        db('delete from notifications');
        db(INS, Array.from({ length: 105 }, (_, i) => [`b${i}`, 'crew.report', 'info', `r:${i}`, `Report ${i}`, now - i * 1000, now - i * 1000, null]));
        await page.reload();
        await expect(bell(page).locator('[data-bell-badge]')).toHaveText('99+');
        await bell(page).click();
        await expect(modal(page).locator('[data-nt-count]')).toHaveText('99+');
        await expect(modal(page).locator('.nt-row')).toHaveCount(20); // bounded page
        await modal(page).locator('[data-action=ntMore]').click();
        await expect(modal(page).locator('.nt-row')).toHaveCount(40);
        await page.keyboard.press('Escape');
        // failure is shown as a failure, not as an empty list, and can be retried
        await page.route('**/api/v1/alerts?*', r => r.fulfill({ status: 500, json: { code: 'INTERNAL_ERROR' } }));
        await bell(page).click();
        await expect(modal(page).locator('[data-nt-error]')).toBeVisible();
        await expect(modal(page).locator('[data-nt-empty]')).toHaveCount(0);
        await page.unroute('**/api/v1/alerts?*');
        await modal(page).locator('[data-action=ntRetry]').click();
        await expect(modal(page).locator('.nt-row').first()).toBeVisible();
        await page.keyboard.press('Escape');
        // responsive, theme and locale: no overflow, header + tabs reachable, Indonesian labels
        clear();
        db(INS, [['m1', 'crew.execution_failed', 'error', 'crew-exec:x', 'Crew Ada failed (TIMEOUT). Execution x with a deliberately long description that must wrap instead of overflowing the narrow dialog.', now - 60_000, now - 60_000, null]]);
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'id'); localStorage.setItem('crewbit.theme', 'light'); });
        for (const [w, hgt] of [[1440, 900], [1024, 768], [768, 1024], [390, 844], [320, 640]] as const) {
          await page.setViewportSize({ width: w, height: hgt });
          await page.reload();
          await bell(page).click();
          await expect(modal(page).locator('[data-nt-tab=unread]')).toHaveText('Belum Dibaca');
          await expect(modal(page).locator('[data-nt-tab=read]')).toHaveText('Sudah Dibaca');
          await page.waitForTimeout(350);
          const box = (await modal(page).boundingBox())!;
          expect(box.x, `${w}`).toBeGreaterThanOrEqual(0);
          expect(box.x + box.width, `${w}`).toBeLessThanOrEqual(w);
          expect(box.y + box.height, `${w}`).toBeLessThanOrEqual(hgt + 1);
          expect(await modal(page).evaluate(d => d.scrollWidth <= d.clientWidth), `${w} overflow`).toBe(true);
          await snap(page, `nt-unread-id-light-${w}`);
          await page.keyboard.press('Escape');
        }
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'en'); localStorage.setItem('crewbit.theme', 'dark'); });
      } finally {
        // always remove the integration, even when an assertion above failed, so later suites start clean
        clear();
        const del = await page.request.delete(`/api/v1/integrations/${made.id}`, { headers: await headersFor(page, origin) });
        expect(del.status()).toBe(204);
      }
    });
  });
}
