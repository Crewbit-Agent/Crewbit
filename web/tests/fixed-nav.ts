import { expect, test, type Page } from '@playwright/test';
import { openRoute, project, signIn, snap } from './ui-regressions';

// Owner-approved fixed primary navbar (#140). Registered from foundation.spec.ts.
const FIXED_EN = ['Workspace', 'Development', 'Source Control', 'Knowledge', 'More'];
const FIXED_ID = ['Ruang Kerja', 'Pengembangan', 'Kontrol Versi', 'Pengetahuan', 'Lainnya'];
const primary = [
  ['overview', 'workspace'], ['agents', 'workspace'], ['skills', 'workspace'], ['workflows', 'workspace'], ['kanban', 'development'], ['repository', 'source'], ['templates', 'knowledge'],
] as const;
const overflow = [
  ['health', 'monitoring', ['Crew Health', 'Recovery Center', 'Execution Logs', 'Token & Cost', 'Resource Monitor']],
  ['integrations', 'system', ['Integrations', 'Notifications', 'Settings']],
  ['notifications', 'system', ['Integrations', 'Notifications', 'Settings']],
  ['settings', 'system', ['Integrations', 'Notifications', 'Settings']],
] as const;

async function bar(page: Page) {
  const buttons = page.locator('.primary-nav > button');
  return {
    labels: (await buttons.allInnerTexts()).map(t => t.trim()),
    active: await page.locator('.primary-nav [aria-current]').evaluateAll(n => n.map(e => e.getAttribute('data-value'))),
  };
}

async function expectNoHeaderOverlap(page: Page) {
  const ok = await page.evaluate(() => {
    const nav = document.querySelector('.primary-nav')!.getBoundingClientRect();
    const brand = document.querySelector('.brand-group')!.getBoundingClientRect();
    const tools = document.querySelector('.tools')!.getBoundingClientRect();
    return document.documentElement.scrollWidth <= innerWidth && nav.left >= brand.right - 1 && nav.right <= tools.left - 4; // headroom for platform font metrics
  });
  expect(ok).toBe(true);
}

export function registerFixedNavTests() {
  test('Workspace secondary navigation: Overview, Projects, Crew, Skills, Workflows at every width, no overflow, routes preserved (#173)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'nav-workspace');
    const tabs = ['Overview', 'Projects', 'Crew', 'Skills', 'Workflows'];
    const routes = ['overview', 'projects', 'agents', 'skills', 'workflows'];
    for (const [width, height] of [[1440, 900], [1024, 768], [768, 1024], [390, 844], [320, 640]] as const) {
      await page.setViewportSize({ width, height });
      for (const [i, route] of routes.entries()) {
        await openRoute(page, id, route);
        const names = (await page.locator('.under-line .context-tabs button').allInnerTexts()).map(t => t.trim());
        expect(names, `${width}`).toEqual(tabs);
        await expect(page.locator('.under-line .context-tabs [aria-current=page]')).toHaveText(tabs[i]!);
        const primaryActive = width > 840 ? await page.locator('.primary-nav [aria-current]').getAttribute('data-value') : await page.locator('.bottom-nav [aria-current]').getAttribute('data-value');
        expect(primaryActive, `${width} ${route}`).toBe('workspace');
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${width} ${route} overflow`).toBe(true);
      }
      // every tab is reachable by click (the rail scrolls inside itself on compact widths)
      await openRoute(page, id, 'overview');
      for (const [i, route] of routes.entries()) {
        const tab = page.locator('.under-line .context-tabs button').nth(i);
        await tab.scrollIntoViewIfNeeded();
        await tab.click();
        await expect(page).toHaveURL(new RegExp('#/' + route));
      }
      await snap(page, `workspace-tabs-${width}`);
    }
    // More is never an Automation entry and stays visible and functional inside System
    await page.setViewportSize({ width: 1440, height: 900 });
    await openRoute(page, id, 'integrations');
    await expect(page.locator('.primary-nav .more')).toBeVisible();
    await page.locator('.primary-nav .more').click();
    await expect(page.locator('.pop-more .menu-item')).toHaveText([/Monitoring/, /System/]);
    const before = page.url();
    await page.keyboard.press('Escape');
    expect(page.url()).toBe(before); // opening More never changes the route
  });

  test('primary navbar stays exactly five fixed items on every section', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'nav-fixed');
    await page.setViewportSize({ width: 1440, height: 900 });
    for (const [route, key] of primary) {
      await openRoute(page, id, route);
      await expect(page.locator('.primary-nav [aria-current]')).toHaveCount(1);
      const state = await bar(page);
      expect(state.labels).toEqual(FIXED_EN);
      expect(state.active).toEqual([key]);
      await expect(page.locator('.primary-nav .more')).toBeVisible();
      await expect(page.locator('.primary-nav .more svg.od-icon > *')).not.toHaveCount(0);
    }
    for (const [route, key, tabs] of overflow) {
      await openRoute(page, id, route);
      await expect(page.locator('.primary-nav [aria-current]')).toHaveCount(1);
      const state = await bar(page);
      expect(state.labels).toEqual(FIXED_EN); // nothing promoted into the primary bar
      expect(state.active).toEqual(['more']);
      await expect(page.locator('.primary-nav .more')).toBeVisible();
      await expect(page.locator('.primary-nav .more')).toHaveText('More');
      await expect(page.locator('.primary-nav .more svg.od-icon > *')).not.toHaveCount(0);
      expect((await page.locator('.under-line .context-tabs button').allInnerTexts()).map(t => t.trim())).toEqual(tabs);
      await page.locator('.primary-nav .more').click();
      const chosen = page.locator('.pop-more .menu-item.chosen');
      await expect(chosen).toHaveCount(1);
      await expect(chosen).toHaveText(new RegExp(key, 'i'));
      await page.keyboard.press('Escape');
    }
  });

  test('More lists every overflow section and selecting one keeps the bar fixed', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'nav-more');
    await page.setViewportSize({ width: 1440, height: 900 });
    await openRoute(page, id, 'overview');
    await snap(page, 'nav-workspace');
    await page.locator('.primary-nav .more').click();
    await expect(page.locator('.pop-more .menu-item')).toHaveText([/Monitoring/, /System/]);
    await expect(page.locator('.pop-more')).toBeVisible();
    await page.waitForTimeout(300);
    await snap(page, 'nav-workspace-more-open');
    for (const [label, hash, first] of [['Monitoring', 'health', 'Crew Health'], ['System', 'integrations', 'Integrations']] as const) {
      if (!(await page.locator('.pop-more').isVisible())) await page.locator('.primary-nav .more').click();
      await page.locator('.pop-more .menu-item', { hasText: label }).click();
      await expect(page.locator('.pop-more')).toHaveCount(0); // dropdown closed
      await expect(page).toHaveURL(new RegExp('#/' + hash));
      expect((await bar(page)).labels).toEqual(FIXED_EN);
      expect((await bar(page)).active).toEqual(['more']);
      await expect(page.locator('.under-line .context-tabs button').first()).toHaveText(first);
      await snap(page, 'nav-' + label.toLowerCase());
      await page.locator('.primary-nav .more').click();
      await expect(page.locator('.pop-more')).toBeVisible();
      await page.waitForTimeout(300);
      await snap(page, 'nav-' + label.toLowerCase() + '-more-open');
      await page.keyboard.press('Escape');
    }
  });

  test('navigation state survives direct URL, refresh, back/forward and project switching', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'nav-state');
    const other = await project(page, origin, 'nav-state-two');
    await page.setViewportSize({ width: 1440, height: 900 });
    await openRoute(page, id, 'overview');
    await page.evaluate(() => { location.hash = '#/settings'; });
    await expect(page.locator('.primary-nav [aria-current]')).toHaveAttribute('data-value', 'more');
    await page.reload();
    await expect(page.locator('#shell')).toBeVisible();
    expect(await bar(page)).toEqual({ labels: FIXED_EN, active: ['more'] });
    await page.goto('/#/p/' + other + '/kanban');
    await expect(page.locator('.primary-nav [aria-current]')).toHaveAttribute('data-value', 'development');
    expect((await bar(page)).labels).toEqual(FIXED_EN);
    await page.evaluate(() => { location.hash = '#/logs'; });
    await expect(page.locator('.primary-nav [aria-current]')).toHaveAttribute('data-value', 'more');
    await page.goBack();
    await expect(page.locator('.primary-nav [aria-current]')).toHaveAttribute('data-value', 'development');
    await page.goForward();
    expect(await bar(page)).toEqual({ labels: FIXED_EN, active: ['more'] });
    // switching the project must not change the bar structure
    await page.locator('.project-picker').click();
    await page.locator('.popover .menu-item', { hasText: 'nav-state' }).first().click();
    expect((await bar(page)).labels).toEqual(FIXED_EN);
  });

  test('fixed bar is stable across themes, locales and widths', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'nav-layout');
    const widths = [1920, 1440, 1340, 1120, 1024, 900, 841];
    for (const theme of ['dark', 'light'] as const) {
      await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
      for (const width of widths) {
        await page.setViewportSize({ width, height: 900 });
        for (const route of ['overview', 'templates', 'agents', 'resources', 'integrations']) {
          await openRoute(page, id, route);
          expect((await bar(page)).labels).toEqual(FIXED_EN);
          await expectNoHeaderOverlap(page);
        }
        await snap(page, `nav-system-${theme}-${width}`);
      }
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.locator('.tools .lang-direct').click();
    await page.locator('.popover .menu-item', { hasText: 'Bahasa Indonesia' }).click();
    for (const width of widths) {
      await page.setViewportSize({ width, height: 900 });
      for (const route of ['overview', 'integrations']) {
        await openRoute(page, id, route);
        expect((await bar(page)).labels).toEqual(FIXED_ID);
        await expectNoHeaderOverlap(page);
      }
    }
    await expect(page.locator('.primary-nav [aria-current]')).toHaveAttribute('data-value', 'more');
  });

  test('narrow screens keep every section reachable through the search palette', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'nav-narrow');
    await page.setViewportSize({ width: 390, height: 844 });
    await openRoute(page, id, 'integrations');
    await expect(page.locator('.primary-nav')).toBeHidden();
    await page.locator('#shell .cmd-btn').click(); // the hamburger was removed (#140); the palette lists every route
    const labels = await page.locator('dialog[open] .cmd-results .menu-label').allInnerTexts();
    expect(labels).toEqual(['Workspace', 'Development', 'Source Control', 'Knowledge', 'Monitoring', 'System']);
    expect(await page.locator('dialog[open] .cmd-results .menu-item').count()).toBeGreaterThanOrEqual(27); // 27 routes (+ projects)
    await expect(page.locator('dialog[open] .cmd-results .menu-item.chosen')).toHaveText(/Integrations/);
    await snap(page, 'nav-palette-390');
  });
}
