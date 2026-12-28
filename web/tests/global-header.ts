import { expect, test, type Page } from '@playwright/test';
import { openRoute, project, signIn, snap } from './ui-regressions';

// Owner-approved global header refinement (#140). Registered from foundation.spec.ts.
const matrix = [
  [1920, 900], [1440, 900], [1280, 800], [1261, 800], [1260, 800], [1121, 800], [1120, 800], [1024, 768], [1021, 800], [1020, 800],
  [841, 800], [840, 800], [768, 1024], [767, 800], [430, 932], [390, 844], [360, 740], [844, 390],
] as const;

type Tool = { cls: string; l: number; r: number; w: number; h: number };
async function tools(page: Page): Promise<Tool[]> {
  return page.evaluate(() => [...document.querySelectorAll('#shell .tools > *')].flatMap(e => {
    const b = e.getBoundingClientRect();
    if (!b.width || !b.height) return [];
    const cls = e.matches('.cmd-btn') ? 'search' : e.matches('.bell') ? 'bell' : e.matches('.divider') ? 'divider'
      : e.matches('.quick') ? 'quick' : e.matches('.user') ? 'user' : e.className + '?';
    return [{ cls, l: b.left, r: b.right, w: b.width, h: b.height }];
  }));
}
const quickVisible = (page: Page) => page.locator('#shell .quick').evaluate(e => e.getBoundingClientRect().width > 0);

async function openAvatar(page: Page) {
  await page.locator('#shell .user').click();
  const pop = page.locator('.pop-prefs');
  await expect(pop).toBeVisible();
  await page.waitForTimeout(250);
  return pop;
}

export function registerGlobalHeaderTests() {
  test('header: no Local workspace, shortcut badge or hamburger anywhere', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'hdr-removed');
    for (const width of [1440, 390]) {
      await page.setViewportSize({ width, height: 900 });
      for (const route of ['overview', 'kanban', 'repository', 'templates', 'agents', 'health', 'logs', 'integrations', 'settings']) {
        await openRoute(page, id, route);
        await expect(page.locator('#shell .demo-label')).toHaveCount(0);
        await expect(page.locator('#shell')).not.toContainText(/Local workspace|Ruang kerja lokal/);
        await expect(page.locator('#shell kbd')).toHaveCount(0);
        await expect(page.locator('#shell .hamburger, #shell [data-action=mobileNav]')).toHaveCount(0);
        await expect(page.locator('#shell .cmd-btn')).not.toContainText('K');
        // The search trigger keeps its accessible name and advertises (not displays) the shortcut.
        await expect(page.locator('#shell .cmd-btn')).toHaveAttribute('aria-keyshortcuts', 'Control+K Meta+K');
        await expect(page.locator('#shell .cmd-btn svg.od-icon > *')).not.toHaveCount(0);
      }
    }
    // No header control may carry a stray "Unavailable" tooltip.
    const titles = await page.locator('#shell [title]').evaluateAll(n => n.map(e => e.getAttribute('title')));
    expect(titles.filter(t => /unavailable|tidak tersedia/i.test(t ?? ''))).toEqual([]);
  });

  test('header: action order, avatar position, no overlap or overflow across the viewport matrix', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'hdr-matrix');
    for (const locale of ['en', 'id'] as const) {
      if (locale === 'id') {
        await page.setViewportSize({ width: 1440, height: 900 });
        await page.locator('#shell .lang-direct').click();
        await page.locator('.popover .menu-item', { hasText: 'Bahasa Indonesia' }).click();
      }
      for (const theme of locale === 'en' ? ['dark', 'light'] as const : ['dark'] as const) {
        await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
        for (const [width, height] of matrix) {
          await page.setViewportSize({ width, height });
          await openRoute(page, id, 'integrations');
          const items = await tools(page);
          const order = items.map(i => i.cls);
          const wide = width > 1260;
          expect(order, `${width}px`).toEqual(wide ? ['search', 'bell', 'divider', 'quick', 'user'] : ['search', 'bell', 'user']);
          expect(await quickVisible(page)).toBe(wide);
          // avatar is the rightmost action and everything stays in the viewport without overlap
          const user = items[items.length - 1]!;
          expect(user.r, `${width}px avatar inside viewport`).toBeLessThanOrEqual(width);
          for (let i = 1; i < items.length; i++) expect(items[i]!.l, `${width}px overlap`).toBeGreaterThanOrEqual(items[i - 1]!.r - 0.5);
          for (const t of items.filter(i => ['search', 'bell', 'user'].includes(i.cls))) {
            expect(Math.min(t.w, t.h), `${width}px touch target ${t.cls}`).toBeGreaterThanOrEqual(width > 1020 ? 32 : 40);
          }
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${width}px overflow`).toBe(true);
          const rects = await page.evaluate(() => {
            const r = (s: string) => document.querySelector(s)!.getBoundingClientRect();
            const logo = r('.logo-btn'), picker = r('.project-picker'), tl = r('.tools');
            const pickerShown = picker.width > 0;
            const nav = document.querySelector('.primary-nav')!.getBoundingClientRect();
            return { logo: [logo.left, logo.right] as [number, number], picker: [picker.left, picker.right] as [number, number], tools: [tl.left] as [number], pickerShown, navShown: nav.width > 0, nav: [nav.left, nav.right] as [number, number] };
          });
          if (rects.pickerShown) {
            expect(rects.picker[0], `${width}px logo/picker`).toBeGreaterThanOrEqual(rects.logo[1] - 0.5);
            expect(rects.picker[1], `${width}px picker/tools`).toBeLessThanOrEqual(rects.tools[0] + 0.5);
          }
          if (rects.navShown) {
            expect(rects.nav[0], `${width}px nav/brand`).toBeGreaterThanOrEqual((rects.pickerShown ? rects.picker[1] : rects.logo[1]) - 0.5);
            expect(rects.nav[1], `${width}px nav/tools`).toBeLessThanOrEqual(rects.tools[0] - 4);
          }
          if (locale === 'en' && theme === 'dark' && [1440, 1024, 768, 390, 360].includes(width)) await snap(page, `hdr-${width}`);
        }
      }
    }
  });

  test('avatar menu mirrors the header: Settings/Logout on wide, Theme/Language/Settings/Logout on compact', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'hdr-avatar');
    for (const width of [1920, 1440, 1280, 1261, 1260, 1024, 1021, 1020, 768, 430, 390, 360]) {
      await page.setViewportSize({ width, height: 900 });
      await openRoute(page, id, 'overview');
      const wide = await quickVisible(page);
      const pop = await openAvatar(page);
      if (wide) {
        await expect(pop.locator('.menu-item:not(.ws-row)')).toHaveText([/Settings/, /Logout/]);
        await expect(pop.locator('.segments, h3')).toHaveCount(0);
        await expect(pop.locator('hr')).toHaveCount((await pop.locator('.ws-row').count()) ? 2 : 1);
        await expect(page.locator('#shell [data-action=theme]')).toBeVisible();
        await expect(page.locator('#shell .lang-direct')).toBeVisible();
      } else {
        const order = await pop.locator('h3, .menu-item:not(.ws-row)').allInnerTexts();
        order.splice(0, order[0]?.trim().startsWith('Workspace') || order[0]?.trim().startsWith('Ruang') ? 1 : 0);
        expect(order.map(t => t.trim().split('\n')[0])).toEqual(['Theme', 'Language', 'Settings', 'Logout']);
        await expect(pop.locator('.segments')).toHaveCount(2);
        await expect(page.locator('#shell [data-action=theme]')).toBeHidden();
      }
      const box = await pop.boundingBox();
      expect(box!.x).toBeGreaterThanOrEqual(0);
      expect(box!.x + box!.width).toBeLessThanOrEqual(width);
      expect(box!.y + box!.height).toBeLessThanOrEqual(900);
      if ([1440, 1024, 768, 390].includes(width)) await snap(page, `avatar-${width}`);
      await page.keyboard.press('Escape');
      await expect(pop).toBeHidden();
    }
  });

  test('compact avatar menu drives theme and language, and the duplicate flips on resize', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'hdr-prefs');
    await page.setViewportSize({ width: 1440, height: 900 });
    await openRoute(page, id, 'overview');
    let pop = await openAvatar(page);
    await expect(pop.locator('.segments')).toHaveCount(0);
    await page.setViewportSize({ width: 390, height: 844 }); // resize without reload
    await expect(pop).toBeHidden();
    pop = await openAvatar(page);
    await expect(pop.locator('.segments')).toHaveCount(2);
    const before = await page.evaluate(() => document.documentElement.dataset.theme);
    await pop.locator('.segments').first().locator('button[aria-pressed=false]').click();
    await expect.poll(() => page.evaluate(() => document.documentElement.dataset.theme)).not.toBe(before);
    await page.reload();
    await expect(page.locator('#shell')).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.dataset.theme)).not.toBe(before); // persisted
    pop = await openAvatar(page);
    await pop.locator('.segments').nth(1).locator('button', { hasText: 'Bahasa Indonesia' }).click();
    await expect(page.locator('.pop-prefs h3').filter({ hasNotText: /Workspace|Ruang kerja/ }).first()).toHaveText('Tema');
    await expect(pop.locator('.menu-item:not(.ws-row)').first()).toHaveText(/Pengaturan/);
    await pop.locator('.menu-item', { hasText: 'Pengaturan' }).click();
    await expect(page).toHaveURL(/#\/settings/);
    await page.setViewportSize({ width: 1440, height: 900 });
    pop = await openAvatar(page);
    await expect(pop.locator('.segments')).toHaveCount(0);
    await expect(page.locator('#shell .lang-direct')).toContainText('ID');
  });

  test('compact header: search, notifications and navigation stay reachable', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'hdr-compact');
    for (const [width, height] of [[768, 1024], [430, 932], [390, 844], [360, 740], [844, 390]] as const) {
      await page.setViewportSize({ width, height });
      await openRoute(page, id, 'overview');
      // Search
      await page.locator('#shell .cmd-btn').click();
      const dialog = page.locator('dialog[open]');
      await expect(dialog).toBeVisible();
      await expect(dialog.locator('#cmd-input')).toBeFocused();
      await page.waitForTimeout(300); // let the reveal animation settle
      const box = await dialog.boundingBox();
      expect(box!.x).toBeGreaterThanOrEqual(0);
      expect(box!.x + box!.width).toBeLessThanOrEqual(width);
      expect(box!.y + box!.height).toBeLessThanOrEqual(height + 1);
      // every section is reachable from the palette when the primary nav is hidden
      expect(await dialog.locator('.cmd-results .menu-label').allInnerTexts())
        .toEqual(['Workspace', 'Knowledge', 'Development', 'Monitoring', 'Source Control', 'Settings']);
      if (width === 390) await snap(page, 'compact-search-390');
      await dialog.locator('#cmd-input').fill('resource');
      await dialog.locator('.cmd-results .menu-item', { hasText: 'Resource Monitor' }).click();
      await expect(page).toHaveURL(/#\/resources/);
      await expect(page.locator('.under-line .context-tabs [aria-current=page]')).toHaveText(/Resource Monitor/);
      // Notifications: the bell opens the global modal without leaving the page
      await page.locator('#shell .bell').click();
      const bell = page.locator('dialog[open][data-notifications]');
      await expect(bell).toBeVisible();
      await page.waitForTimeout(250);
      const b = await bell.boundingBox();
      expect(b!.x).toBeGreaterThanOrEqual(0);
      expect(b!.x + b!.width).toBeLessThanOrEqual(width);
      expect(b!.y + b!.height).toBeLessThanOrEqual(height + 1);
      await expect(page).toHaveURL(/#\/resources/);
      if (width === 390) await snap(page, 'compact-bell-390');
      await page.keyboard.press('Escape');
      await expect(bell).toHaveCount(0);
    }
  });

  test('Cmd+K and Ctrl+K still open search; wide primary nav is unchanged', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'hdr-keys');
    await page.setViewportSize({ width: 1440, height: 900 });
    await openRoute(page, id, 'integrations');
    for (const combo of ['Control+k', 'Meta+k']) {
      await page.keyboard.press(combo);
      await expect(page.locator('dialog[open] #cmd-input')).toBeFocused();
      await page.keyboard.press('Escape');
      await expect(page.locator('dialog[open]')).toHaveCount(0);
    }
    expect((await page.locator('.primary-nav > button').allInnerTexts()).map(t => t.trim())).toEqual(['Workspace', 'Knowledge', 'Development', 'Monitoring', 'More']);
    await expect(page.locator('.primary-nav [aria-current]')).toHaveAttribute('data-value', 'workspace');
    await expect(page.locator('.under-line .context-tabs button')).toHaveText([/Overview/, /Projects/, /Integration/, /Skill/, /Crew/, /Workflows/]);
  });
}
