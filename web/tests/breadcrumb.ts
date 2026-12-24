import { expect, test, type Page } from '@playwright/test';
import { openRoute, project, signIn, snap } from './ui-regressions';

// Responsive breadcrumb visibility (#140): hidden while the primary navigation is visible (>840px),
// shown in the compact navigation layout (<=840px). Registered from foundation.spec.ts.
const trail = '.sys-breadcrumb, .sys-eyebrow';
const routes: [string, RegExp][] = [
  ['kanban', /Projects.*Kanban/s], ['prd', /Projects/s], ['prototype', /Projects/s], ['roadmap', /Projects/s],
  ['wiki', /Projects/s], ['repository', /Projects/s],
  ['integrations', /Workspace administration.*Integrations/s], ['notifications', /Workspace administration.*Notifications/s],
  ['settings', /Workspace administration.*Settings/s],
];

async function visibleTrails(page: Page) {
  return page.evaluate(sel => [...document.querySelectorAll<HTMLElement>(sel)].filter(e => e.getBoundingClientRect().height > 0).map(e => e.innerText.replace(/\s+/g, ' ').trim()), trail);
}

export function registerBreadcrumbTests() {
  test('breadcrumb: hidden with full navigation, shown in the compact layout, live on resize', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'crumb-main');
    const widths = [1920, 1440, 1280, 1024, 841, 840, 768, 430, 390, 360];
    for (const [route, expected] of routes) {
      await page.setViewportSize({ width: 1440, height: 900 });
      await openRoute(page, id, route);
      await page.waitForTimeout(150);
      for (const width of widths) {
        await page.setViewportSize({ width, height: 900 }); // resize only, no reload
        const shown = await visibleTrails(page);
        if (width > 840) {
          expect(shown, `${route} @${width}`).toEqual([]);
          await expect(page.locator('.primary-nav')).toBeVisible();
        } else {
          expect(shown.length, `${route} @${width}`).toBe(1);
          expect(shown[0], `${route} @${width}`).toMatch(expected);
          await expect(page.locator('.primary-nav')).toBeHidden();
        }
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${route} @${width} overflow`).toBe(true);
      }
    }
  });

  test('breadcrumb: wide layout leaves no gap and headings share one position', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'crumb-gap');
    await page.setViewportSize({ width: 1440, height: 900 });
    const tops: Record<string, number> = {};
    for (const route of ['overview', 'kanban', 'prd', 'roadmap', 'wiki', 'repository', 'integrations', 'settings']) {
      await openRoute(page, id, route);
      await expect(page.locator('main h1').first()).toBeVisible();
      await page.waitForTimeout(150);
      tops[route] = await page.locator('main h1').first().evaluate(e => Math.round(e.getBoundingClientRect().top));
      expect(await page.locator(trail).evaluateAll(n => n.filter(e => (e as HTMLElement).offsetParent !== null).length), route).toBe(0);
    }
    const values = Object.values(tops);
    expect(Math.max(...values) - Math.min(...values), JSON.stringify(tops)).toBeLessThanOrEqual(24);
    await snap(page, 'crumb-wide-kanban');
  });

  test('breadcrumb: compact layout tracks the route, parent link works, EN/ID, long names', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const longName = 'extraordinarily-long-project-name-without-any-spaces-1234567890';
    const id = await project(page, origin, longName);
    for (const theme of ['dark', 'light'] as const) {
      await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
      for (const width of [768, 430, 390, 360]) {
        await page.setViewportSize({ width, height: 844 });
        await openRoute(page, id, 'repository');
        const crumb = page.locator('.sys-breadcrumb');
        await expect(crumb).toBeVisible();
        await expect(crumb).toContainText(longName);
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${width}px overflow`).toBe(true);
        const box = await crumb.boundingBox();
        expect(box!.x).toBeGreaterThanOrEqual(0);
        expect(box!.x + box!.width).toBeLessThanOrEqual(width);
        await openRoute(page, id, 'kanban');
        await expect(crumb).toContainText('Kanban');
        await openRoute(page, id, 'wiki');
        await expect(crumb).toContainText(/Wiki/);
        if (theme === 'dark' && [390, 768].includes(width)) await snap(page, `crumb-compact-${width}`);
      }
    }
    // parent link navigates, and Indonesian labels render
    await page.setViewportSize({ width: 390, height: 844 });
    await openRoute(page, id, 'kanban');
    await page.locator('#shell .user').click();
    await page.locator('.pop-prefs .segments').nth(1).locator('button', { hasText: 'Bahasa Indonesia' }).click();
    await expect(page.locator('.sys-breadcrumb')).toContainText('Proyek');
    await openRoute(page, id, 'integrations');
    await expect(page.locator('.sys-eyebrow')).toContainText('Administrasi ruang kerja');
    await openRoute(page, id, 'kanban');
    await page.locator('.sys-breadcrumb .text-link').click();
    await expect(page).toHaveURL(/#\/projects/);
  });
}
