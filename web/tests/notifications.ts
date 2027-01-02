import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { execFileSync } from 'node:child_process';
import { project, signIn, snap } from './ui-regressions';
import { settled } from './settle';

// Simplified navigation and the global Notification modal (#203). Registered from foundation.spec.ts (shared disposable server).
// Notification rows are written straight into the disposable test database (the product only raises them from real events);
// everything the modal does with them goes through the real backend.
const secret = process.env.CREWBIT_E2E_OWNER!;
type Json = Record<string, unknown>;

export function db(sql: string, rows: Array<Array<string | number | null>> = []) {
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
export const INS = 'insert into notifications(id,kind,severity,entity_id,summary,created_at,last_at,read_at,occurrences) values (?,?,?,?,?,?,?,?,1)';
export const clear = () => db('delete from notifications');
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
        await settled(page);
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
        // the read row stays listed. Wait for it first: asserting an absent flag before the Read list has rendered passes
        // vacuously on a fast machine and fails on a slow one (CI); the modal remembers, for this session, that the target is gone.
        await expect(modal(page).locator('[data-nt-id=n2]')).toHaveCount(1);
        await expect(modal(page).locator('[data-nt-id=n2] [data-nt-gone]')).toHaveCount(1);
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
          await settled(page);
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

    test('Notification preferences (#23): defaults, save, reload, validation, accessibility and fit', async ({ page, baseURL }) => {
      test.setTimeout(120_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const prefs = () => page.locator('dialog[open][data-notification-prefs]');
      const openPrefs = async () => {
        await bell(page).click();
        await modal(page).locator('[data-action=nfPrefs]').click();
        await expect(prefs().locator('#nf-frequency')).toBeVisible();
      };
      try {
        await page.setViewportSize({ width: 1440, height: 900 });
        await relogin(page);
        await openPrefs();
        // defaults equal the behaviour before this feature: everything immediately, nothing muted
        await expect(prefs().locator('#nf-frequency')).toHaveValue('instant');
        await expect(prefs().locator('#nf-quiet')).toHaveValue('off');
        await expect(prefs().locator('#nf-from')).toBeDisabled();
        await prefs().locator('.nf-rules summary').click();
        await expect(prefs().locator('[data-nf-rule]:not(:checked)')).toHaveCount(0);
        await prefs().locator('#nf-frequency').selectOption('daily');
        await prefs().locator('#nf-quiet').selectOption('on');
        await prefs().locator('#nf-to').fill('22:00'); // same as the start: refused before it reaches the server
        await expect(prefs().locator('[data-action=nfSave]')).toBeDisabled();
        await prefs().locator('#nf-to').fill('06:30');
        await prefs().locator('#nf-zone').selectOption('Asia/Jakarta');
        await prefs().locator('[data-nf-rule=project-telegram]').uncheck();
        await settled(page);
        expect((await new AxeBuilder({ page }).include('dialog[open][data-notification-prefs]').analyze()).violations).toEqual([]);
        await snap(page, 'nf-prefs-en-dark-1440');
        await prefs().locator('[data-action=nfSave]').click();
        await expect(prefs().getByRole('status')).toHaveText('Preferences saved.');
        const saved = await (await page.request.get('/api/v1/settings/notifications')).json();
        expect(saved.preferences).toEqual({ frequency: 'daily', severity: 'all', quiet: true, quiet_start: '22:00', quiet_end: '06:30', time_zone: 'Asia/Jakarta', muted: { project: ['telegram'] } });
        // Escape closes only the preferences; the inbox underneath stays
        await page.keyboard.press('Escape');
        await expect(prefs()).toHaveCount(0);
        await expect(modal(page)).toBeVisible();
        await page.keyboard.press('Escape');
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'id'); localStorage.setItem('crewbit.theme', 'light'); });
        for (const [w, hgt] of [[390, 844], [320, 640]] as const) {
          await page.setViewportSize({ width: w, height: hgt });
          await page.reload();
          await openPrefs();
          await expect(prefs().locator('#nf-frequency')).toHaveValue('daily');
          await prefs().locator('.nf-rules summary').click();
          await expect(prefs().locator('[data-nf-rule=project-telegram]')).not.toBeChecked();
          await settled(page);
          const box = (await prefs().boundingBox())!;
          expect(box.x >= 0 && box.x + box.width <= w && box.y + box.height <= hgt + 1, `${w} fit`).toBe(true);
          expect(await prefs().locator('.dialog-body').evaluate(d => d.scrollWidth <= d.clientWidth), `${w} overflow`).toBe(true);
          await snap(page, `nf-prefs-id-light-${w}`);
          await page.keyboard.press('Escape');
          await page.keyboard.press('Escape');
        }
      } finally {
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'en'); localStorage.setItem('crewbit.theme', 'dark'); });
        const h = await headersFor(page, origin);
        const now = await (await page.request.get('/api/v1/settings/notifications')).json();
        const back = await page.request.put('/api/v1/settings/notifications', { headers: h, data: { revision: now.revision, preferences: { frequency: 'instant', severity: 'all', quiet: false, quiet_start: '22:00', quiet_end: '07:00', time_zone: 'UTC', muted: {} } } });
        expect(back.ok()).toBe(true);
      }
    });

    // Dedicated bell-badge coverage (#207 Slice 3a). The unread counter is an aria-hidden *indicator* positioned over the bell's
    // top-right corner, never a button label: the generic #149 alignment audit ignores exactly that element, and this test
    // owns its positioning, clipping, readability, accessible name, overflow presentation, live update and responsive fit.
    test('Notification bell badge: counts 0/1/3/9/10/99/100+, geometry, accessible name, update and responsive fit', async ({ page, baseURL }) => {
      test.setTimeout(180_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const seed = (n: number) => {
        const now = Date.now();
        clear();
        if (n) db(INS, Array.from({ length: n }, (_, i) => [`bd${i}`, 'crew.report', 'info', `report:bd${i}`, `Badge fixture ${i}.`, now - i * 1000, now - i * 1000, null]));
      };
      const geometry = (pg: Page) => pg.evaluate(() => {
        const b = document.querySelector('#shell .bell') as HTMLElement, badge = b.querySelector('[data-bell-badge]') as HTMLElement | null;
        const icon = b.querySelector('.od-icon') as HTMLElement;
        const br = b.getBoundingClientRect(), ir = icon.getBoundingClientRect();
        if (!badge) return { badge: false as const, name: b.getAttribute('aria-label'), buttonH: br.height };
        const r = badge.getBoundingClientRect(), cs = getComputedStyle(badge);
        const rgb = (c: string) => (c.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number);
        const lum = (c: number[]) => { const [R = 0, G = 0, B = 0] = c.map(v => { const x = v / 255; return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; }); return 0.2126 * R + 0.7152 * G + 0.0722 * B; };
        const l1 = lum(rgb(cs.color)), l2 = lum(rgb(cs.backgroundColor));
        const cx = (r.left + r.right) / 2, cy = (r.top + r.bottom) / 2, hit = document.elementFromPoint(cx, cy);
        return {
          badge: true as const, text: badge.textContent!.trim(), name: b.getAttribute('aria-label'), hidden: badge.getAttribute('aria-hidden'),
          w: r.width, h: r.height, fontSize: parseFloat(cs.fontSize), contrast: (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05),
          insideViewport: r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight,
          // top-right of the bell, hugging the icon's corner without covering the icon's centre
          topRight: r.top <= br.top + br.height / 2 && r.left + r.width / 2 >= br.left + br.width / 2 && r.right <= br.right + 1,
          coversIconCentre: (ir.left + ir.right) / 2 >= r.left && (ir.left + ir.right) / 2 <= r.right && (ir.top + ir.bottom) / 2 >= r.top && (ir.top + ir.bottom) / 2 <= r.bottom,
          visibleOnTop: !!hit && (badge === hit || badge.contains(hit)), buttonH: br.height, noOverflow: document.documentElement.scrollWidth <= innerWidth,
        };
      });
      try {
        for (const [n, shown] of [[0, ''], [1, '1'], [3, '3'], [9, '9'], [10, '10'], [99, '99'], [100, '99+'], [137, '99+']] as const) {
          seed(n);
          await page.setViewportSize({ width: 1440, height: 900 });
          await relogin(page);
          await page.goto('/#/overview');
          if (!n) {
            await expect(bell(page)).toBeVisible();
            await expect(bell(page).locator('[data-bell-badge]')).toHaveCount(0);
            expect((await geometry(page)).name, 'no count in the name when nothing is unread').toBe('Notifications');
            continue;
          }
          await expect(bell(page).locator('[data-bell-badge]')).toHaveText(shown);
          const g = await geometry(page);
          if (!g.badge) throw new Error('badge expected');
          expect(g.hidden, 'decorative: the count lives in the accessible name').toBe('true');
          expect(g.name).toBe(`Notifications, ${shown} unread`);
          expect(g.topRight, `${shown} sits at the bell's top-right`).toBe(true);
          expect(g.coversIconCentre, `${shown} must not cover the bell icon`).toBe(false);
          expect(g.insideViewport && g.visibleOnTop, `${shown} is not clipped or covered`).toBe(true);
          expect(g.h).toBe(16);
          expect(g.w, `${shown} width`).toBeLessThanOrEqual(shown.length > 2 ? 34 : 26);
          expect(g.fontSize).toBeGreaterThanOrEqual(10);
          expect(g.contrast, `${shown} contrast`).toBeGreaterThanOrEqual(4.5);
          expect(g.buttonH, 'the badge never changes the 36px+ touch target').toBeGreaterThanOrEqual(32);
        }
        // responsive fit with the widest presentation, Indonesian included
        seed(120);
        for (const [w, hgt, locale] of [[1440, 900, 'en'], [1024, 768, 'en'], [768, 1024, 'en'], [390, 844, 'id'], [320, 640, 'id']] as const) {
          await page.evaluate((l) => { localStorage.setItem('crewbit.locale', l); }, locale);
          await page.setViewportSize({ width: w, height: hgt });
          await page.reload();
          await expect(bell(page).locator('[data-bell-badge]')).toHaveText('99+');
          const g = await geometry(page);
          if (!g.badge) throw new Error('badge expected');
          expect(g.name).toBe(locale === 'id' ? 'Notifikasi, 99+ belum dibaca' : 'Notifications, 99+ unread');
          expect(g.insideViewport && g.visibleOnTop && g.noOverflow && !g.coversIconCentre, `${w}px`).toBe(true);
          await snap(page, `bell-badge-${w}-${locale}`);
        }
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'en'); });
        // live update + modal interaction: opening keeps the count, marking everything read removes the badge
        seed(3);
        await page.setViewportSize({ width: 1440, height: 900 });
        await relogin(page);
        await expect(bell(page).locator('[data-bell-badge]')).toHaveText('3');
        await bell(page).click();
        await expect(modal(page)).toBeVisible();
        await expect(bell(page).locator('[data-bell-badge]')).toHaveText('3');
        await modal(page).locator('[data-action=ntReadAll]').click();
        await expect(bell(page).locator('[data-bell-badge]')).toHaveCount(0);
        await page.keyboard.press('Escape');
        await expect(modal(page)).toHaveCount(0);
        await expect(bell(page)).toBeFocused();
        await expect(bell(page)).toHaveAttribute('aria-label', 'Notifications');
      } finally {
        clear();
      }
    });
  });
}
