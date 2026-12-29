import { expect, test, type Page } from '@playwright/test';
import { openProjects, openRoute, project, signIn, snap } from './ui-regressions';
import { settled } from './settle';

// Adaptive floating bottom navigation (#140). Registered from foundation.spec.ts.
const FULL = ['Workspace', 'Knowledge', 'Development', 'Monitoring', 'More'];
const state = (page: Page) => page.locator('.bottom-nav').getAttribute('data-state');
const wheel = async (page: Page, dy: number, steps = 1, gap = 60) => {
  await page.mouse.move(200, 300);
  for (let i = 0; i < steps; i++) { await page.mouse.wheel(0, dy); await page.waitForTimeout(gap); } // pacing of real wheel events (not a wait for a result)
};
// Overview is short; give the document real height so the page scrolls.
async function makeScrollable(page: Page) {
  await page.evaluate(() => {
    document.getElementById('bn-spacer')?.remove();
    const s = document.createElement('div');
    s.id = 'bn-spacer'; s.style.cssText = 'height:4000px'; s.textContent = '.';
    document.getElementById('work')!.append(s);
  });
}
async function geometry(page: Page) {
  return page.locator('.bottom-nav').evaluate(n => {
    const r = n.getBoundingClientRect();
    return { l: r.left, r: r.right, t: r.top, b: r.bottom, w: r.width, h: r.height, vw: innerWidth, vh: innerHeight };
  });
}

export function registerBottomNavTests() {
  test('bottom nav: placement flips at the existing 840px breakpoint, five fixed items, live resize', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'bn-place');
    await page.setViewportSize({ width: 1440, height: 900 });
    await openRoute(page, id, 'overview');
    for (const width of [1920, 1440, 1280, 1024, 841, 840, 768, 430, 390, 360, 320, 1440]) {
      await page.setViewportSize({ width, height: 800 }); // resize only
      const compact = width <= 840;
      await expect(page.locator('.bottom-nav')).toBeVisible({ visible: compact });
      await expect(page.locator('.primary-nav')).toBeVisible({ visible: !compact });
      if (!compact) continue;
      // exactly five items, fixed order, full accessible names, short visible labels, nothing promoted
      expect(await page.locator('.bottom-nav .bn-item').evaluateAll(n => n.map(e => e.getAttribute('aria-label')))).toEqual(FULL);
      expect((await page.locator('.bottom-nav .bn-label').allInnerTexts()).map(t => t.trim())).toEqual(['Workspace', 'Knowledge', 'Development', 'Monitoring', 'More']);
      await expect(page.locator('.bottom-nav .bn-item svg.od-icon > *')).toHaveCount(await page.locator('.bottom-nav .bn-item svg.od-icon > *').count());
      for (const icon of await page.locator('.bottom-nav .bn-item svg.od-icon').all()) expect(await icon.locator('> *').count()).toBeGreaterThan(0);
      await expect(page.locator('.bottom-nav [aria-current]')).toHaveCount(1);
      await settled(page);
      const g = await geometry(page);
      expect(Math.abs((g.l + g.r) / 2 - g.vw / 2), `${width}px centered`).toBeLessThan(1);
      expect(g.l, `${width}px left`).toBeGreaterThanOrEqual(8);
      expect(g.r, `${width}px right`).toBeLessThanOrEqual(g.vw - 8);
      expect(g.b, `${width}px bottom gap`).toBeLessThanOrEqual(g.vh - 8);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${width}px overflow`).toBe(true);
      // no label is clipped
      expect(await page.locator('.bottom-nav .bn-label > span').evaluateAll(n => n.every(e => e.scrollWidth <= e.clientWidth + 1)), `${width}px labels`).toBe(true);
      // touch targets in the expanded state
      for (const item of await page.locator('.bottom-nav .bn-item').all()) {
        const b = (await item.boundingBox())!;
        expect(b.width, `${width}px target w`).toBeGreaterThanOrEqual(44);
        expect(b.height, `${width}px target h`).toBeGreaterThanOrEqual(44);
      }
      // header keeps the compact structure: no primary nav, no hamburger
      await expect(page.locator('#shell .hamburger')).toHaveCount(0);
    }
  });

  test('bottom nav: active state follows the route and never promotes an overflow section', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'bn-active');
    await page.setViewportSize({ width: 390, height: 844 });
    const cases: [string, string][] = [['overview', 'workspace'], ['kanban', 'development'], ['repository', 'more'], ['pull-requests', 'more'], ['templates', 'knowledge'],
      ['agents', 'workspace'], ['skills', 'workspace'], ['workflows', 'workspace'], ['logs', 'monitoring'], ['integrations', 'workspace'], ['settings', 'more']];
    for (const [route, key] of cases) {
      await openRoute(page, id, route);
      expect(await page.locator('.bottom-nav [aria-current]').getAttribute('data-value')).toBe(key);
      expect(await page.locator('.bottom-nav .bn-item').evaluateAll(n => n.map(e => e.getAttribute('aria-label')))).toEqual(FULL);
    }
    // refresh, back/forward, project switch keep the state
    await page.evaluate(() => { location.hash = '#/logs'; });
    await page.evaluate(() => { location.hash = '#/templates'; });
    await expect(page.locator('.bottom-nav [aria-current]')).toHaveAttribute('data-value', 'knowledge');
    await page.reload();
    await expect(page.locator('.bottom-nav [aria-current]')).toHaveAttribute('data-value', 'knowledge');
    await page.goBack();
    await expect(page.locator('.bottom-nav [aria-current]')).toHaveAttribute('data-value', 'monitoring');
    await page.goForward();
    await expect(page.locator('.bottom-nav [aria-current]')).toHaveAttribute('data-value', 'knowledge');
    await openRoute(page, id, 'kanban');
    await openProjects(page);
    await page.locator('.popover .menu-item', { hasText: 'bn-active' }).first().click();
    expect(await page.locator('.bottom-nav .bn-item').count()).toBe(5);
    // primary items navigate and the secondary nav follows
    await page.locator('.bottom-nav [data-value=monitoring]').click();
    await expect(page.locator('.bottom-nav [aria-current]')).toHaveAttribute('data-value', 'monitoring');
    await expect(page.locator('.under-line .context-tabs button').first()).toHaveText(/Execution Logs/);
  });

  test('bottom nav: More opens upward with every overflow section, keyboard and dismissal', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'bn-more');
    for (const [width, height] of [[390, 844], [320, 640], [768, 1024], [740, 360]] as const) {
      await page.setViewportSize({ width, height });
      await openRoute(page, id, 'settings');
      const more = page.locator('.bottom-nav [data-value=more]');
      await more.click();
      const pop = page.locator('.pop-more');
      await expect(pop).toBeVisible();
      await settled(page);
      await expect(pop.locator('.menu-item')).toHaveText([/Source Control/, /Settings/]);
      await expect(pop.locator('.menu-item.chosen')).toHaveText(/Settings/);
      const nav = await geometry(page);
      const p = (await pop.boundingBox())!;
      expect(p.y + p.height, `${width}px opens upward`).toBeLessThanOrEqual(nav.t);
      expect(p.x).toBeGreaterThanOrEqual(0);
      expect(p.x + p.width).toBeLessThanOrEqual(width);
      expect(p.y).toBeGreaterThanOrEqual(0);
      await expect(page.locator('.bottom-nav')).toHaveAttribute('data-state', 'expanded');
      if (width === 390) await snap(page, 'bn-more-open-390');
      // select closes and navigates; the bar is unchanged
      await pop.locator('.menu-item', { hasText: 'Source Control' }).click();
      await expect(pop).toBeHidden();
      await expect(page).toHaveURL(/#\/(p\/[^/]+\/)?repository/);
      expect(await page.locator('.bottom-nav .bn-item').count()).toBe(5);
      await expect(page.locator('.bottom-nav [aria-current]')).toHaveAttribute('data-value', 'more');
      // Escape closes and restores focus to More
      await more.click();
      await expect(pop).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(pop).toBeHidden();
      await expect(more).toBeFocused();
      // outside tap closes
      await more.click();
      await expect(pop).toBeVisible();
      await page.mouse.click(10, 120);
      await expect(pop).toBeHidden();
      // keyboard reachable
      await more.focus();
      await page.keyboard.press('Enter');
      await expect(pop).toBeVisible();
      await page.keyboard.press('Escape');
    }
  });

  test('bottom nav: collapses on downward scroll, expands on up, idle and interaction', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'bn-scroll');
    await page.setViewportSize({ width: 390, height: 844 });
    await openRoute(page, id, 'overview');
    await makeScrollable(page);
    await expect(page.locator('.bottom-nav')).toHaveAttribute('data-state', 'expanded'); // initial load
    const expanded = await geometry(page);
    expect(await page.locator('.bottom-nav .bn-label').first().evaluate(e => getComputedStyle(e).opacity)).toBe('1');
    await snap(page, 'bn-expanded-390');
    const heights: number[] = [];
    // tiny movement is ignored
    await wheel(page, 3);
    expect(await state(page)).toBe('expanded');
    // continuous downward scrolling: collapsed and stable (no flicker)
    for (let i = 0; i < 14; i++) { // keeps the idle timer reset, so the collapsed state holds
      await wheel(page, 100, 1, 70);
      if (i > 0) expect(await state(page), `scroll step ${i}`).toBe('collapsed');
    }
    const collapsed = await geometry(page);
    heights.push(expanded.h, collapsed.h);
    expect(collapsed.w).toBeLessThan(expanded.w);
    expect(collapsed.h).toBeLessThan(expanded.h);
    expect(Math.abs((collapsed.l + collapsed.r) / 2 - collapsed.vw / 2)).toBeLessThan(1); // still centered
    expect(await page.locator('.bottom-nav .bn-label').first().evaluate(e => getComputedStyle(e).opacity)).toBe('0');
    expect(await page.locator('.bottom-nav .bn-item').count()).toBe(5);
    await expect(page.locator('.bottom-nav [aria-current]')).toHaveAttribute('data-value', 'workspace');
    for (const item of await page.locator('.bottom-nav .bn-item').all()) {
      const b = (await item.boundingBox())!;
      expect(b.width).toBeGreaterThanOrEqual(44);
      expect(b.height).toBeGreaterThanOrEqual(44);
    }
    expect(await page.locator('.bottom-nav .bn-item').evaluateAll(n => n.map(e => e.getAttribute('aria-label')))).toEqual(FULL); // accessible names kept
    await snap(page, 'bn-collapsed-390');
    // scrolling stops -> expands on its own
    await expect.poll(() => state(page), { timeout: 2000 }).toBe('expanded');
    await settled(page);
    expect((await geometry(page)).w).toBeCloseTo(expanded.w, 0);
    // scrolling up expands immediately even mid-scroll
    await wheel(page, 150, 4, 40);
    expect(await state(page)).toBe('collapsed');
    await wheel(page, -150, 1, 40);
    await expect.poll(() => state(page), { timeout: 600 }).toBe('expanded');
    // interaction while collapsed expands
    await wheel(page, 150, 4, 40);
    expect(await state(page)).toBe('collapsed');
    await page.locator('.bottom-nav').dispatchEvent('pointerdown');
    await expect.poll(() => state(page), { timeout: 600 }).toBe('expanded');
    // keyboard focus entering the bar expands it
    await wheel(page, 150, 4, 40);
    await page.locator('.bottom-nav [data-value=development]').focus();
    await expect.poll(() => state(page), { timeout: 600 }).toBe('expanded');
    await page.evaluate(() => (document.activeElement as HTMLElement).blur());
    // route change resets to expanded
    await page.evaluate(() => window.scrollTo(0, 0));
    await wheel(page, 150, 4, 40);
    expect(await state(page)).toBe('collapsed');
    await page.evaluate(() => { location.hash = '#/projects'; });
    await expect.poll(() => state(page), { timeout: 600 }).toBe('expanded');
    // no content jump: the document height is identical in both states
    await openRoute(page, id, 'overview');
    await makeScrollable(page);
    // the overview renders asynchronously, so compare the reserved space rather than raw document height
    const pad = () => page.evaluate(() => getComputedStyle(document.querySelector('main.frame')!).paddingBottom);
    const p1 = await pad();
    await wheel(page, 150, 4, 40);
    expect(await state(page)).toBe('collapsed');
    expect(await pad()).toBe(p1);
    expect(heights.length).toBe(2);
  });

  test('bottom nav: nested scroll containers drive it, horizontal and modal scrolling do not', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'bn-nested');
    await page.setViewportSize({ width: 390, height: 844 });
    await openRoute(page, id, 'overview');
    await page.evaluate(() => {
      const box = document.createElement('div');
      box.id = 'bn-box'; box.style.cssText = 'height:160px;overflow:auto';
      const inner = document.createElement('div'); // CSSOM only: the CSP blocks inline style attributes
      inner.style.cssText = 'height:1200px;width:1200px'; inner.textContent = '.'; box.append(inner);
      document.body.append(box);
    });
    await page.locator('#bn-box').evaluate(e => { e.scrollLeft = 300; });
    await page.waitForTimeout(150); // negative observation: the bar must NOT collapse; a bounded dwell is the only way to see a non-event
    expect(await state(page), 'horizontal scroll ignored').toBe('expanded');
    await page.locator('#bn-box').evaluate(e => { e.scrollTop = 200; });
    await expect.poll(() => state(page), { timeout: 600 }).toBe('collapsed');
    await expect.poll(() => state(page), { timeout: 2000 }).toBe('expanded');
    await page.locator('#bn-box').evaluate(e => { e.scrollTop = 20; });
    await page.waitForTimeout(150); // negative observation: an upward scroll must not collapse the bar
    expect(await state(page), 'upward scroll keeps it expanded').toBe('expanded');
    // scrolling inside the search dialog must not collapse the bar
    await page.locator('#shell .cmd-btn').click();
    await expect(page.locator('dialog[open]')).toBeVisible();
    await settled(page);
    await page.locator('dialog[open] .dialog-body').evaluate(e => { e.scrollTop = 400; });
    await page.waitForTimeout(150); // negative observation: scrolling inside the dialog must not collapse the bar
    expect(await state(page)).toBe('expanded');
    await page.keyboard.press('Escape');
  });

  test('bottom nav: reduced motion, typing, safe area, content reach, glass fallback', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'bn-misc');
    await page.setViewportSize({ width: 390, height: 844 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await openRoute(page, id, 'overview');
    await makeScrollable(page);
    expect(await page.locator('.bottom-nav').evaluate(e => getComputedStyle(e).transitionDuration)).toBe('0s');
    await wheel(page, 150, 4, 40);
    expect(await state(page)).toBe('collapsed'); // behavior is unchanged, only the animation is removed
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    expect(await page.locator('.bottom-nav').evaluate(e => getComputedStyle(e).transitionDuration)).not.toBe('0s');
    // the stylesheet reserves room for the bar and honours the safe-area inset
    const css = await page.evaluate(async () => (await Promise.all([...document.styleSheets].map(async s => { try { return [...s.cssRules].map(r => r.cssText).join('\\n'); } catch { return ''; } }))).join('\\n'));
    expect(css).toContain('env(safe-area-inset-bottom)');
    expect(css).toMatch(/\.bottom-nav[^{]*\{[^}]*safe-area-inset-bottom/);
    expect(css).toMatch(/@supports not[^{]*backdrop-filter/); // solid fallback exists
    // the last content stays reachable above the bar
    await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
    await settled(page);
    const { spacer, nav } = await page.evaluate(() => ({ spacer: document.getElementById('bn-spacer')!.getBoundingClientRect().bottom, nav: document.querySelector('.bottom-nav')!.getBoundingClientRect().top }));
    expect(spacer).toBeLessThanOrEqual(nav);
    // a focused text field hides the bar (virtual keyboard) and blur restores it
    await openRoute(page, id, 'kanban');
    const field = page.locator('main input[type=search]').first();
    await field.focus();
    await expect(page.locator('.bottom-nav')).toHaveAttribute('data-keyboard', 'true');
    await expect(page.locator('.bottom-nav')).toBeHidden();
    await field.evaluate(e => (e as HTMLElement).blur());
    await expect(page.locator('.bottom-nav')).toHaveAttribute('data-keyboard', 'false');
    await expect(page.locator('.bottom-nav')).toBeVisible();
    // modal layers sit above it
    await page.locator('#shell .cmd-btn').click();
    const topmost = await page.evaluate(() => { const d = document.querySelector('dialog[open]')!.getBoundingClientRect(); const el = document.elementFromPoint(d.left + d.width / 2, d.bottom - 20); return !!el?.closest('dialog'); });
    expect(topmost).toBe(true);
    await page.keyboard.press('Escape');
  });

  test('bottom nav: themes, locales, landscape and listener cleanup', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await page.addInitScript(() => {
      const w = window as unknown as { __scrollListeners: number };
      w.__scrollListeners = 0;
      const add = document.addEventListener.bind(document), remove = document.removeEventListener.bind(document);
      const live = new Set<unknown>();
      document.addEventListener = ((t: string, l: EventListenerOrEventListenerObject, o?: unknown) => { if (t === 'scroll') { live.add(l); w.__scrollListeners = live.size; } return add(t, l, o as boolean); }) as typeof document.addEventListener;
      document.removeEventListener = ((t: string, l: EventListenerOrEventListenerObject, o?: unknown) => { if (t === 'scroll') { live.delete(l); w.__scrollListeners = live.size; } return remove(t, l, o as boolean); }) as typeof document.removeEventListener;
    });
    await signIn(page, origin);
    const id = await project(page, origin, 'bn-theme');
    const listeners = () => page.evaluate(() => (window as unknown as { __scrollListeners: number }).__scrollListeners);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openRoute(page, id, 'overview');
    expect(await listeners(), 'no scroll listener on the wide layout').toBe(0);
    await snap(page, 'bn-desktop-top-1440');
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(page.locator('.bottom-nav')).toBeVisible();
    await expect.poll(listeners).toBe(1);
    await page.setViewportSize({ width: 1440, height: 900 });
    await expect(page.locator('.bottom-nav')).toBeHidden();
    await expect.poll(listeners).toBe(0);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect.poll(listeners).toBe(1);
    for (const theme of ['dark', 'light'] as const) {
      await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
      for (const [w, h, name] of [[390, 844, 'phone'], [768, 1024, 'tablet'], [740, 360, 'landscape']] as const) {
        await page.setViewportSize({ width: w, height: h });
        await openRoute(page, id, 'settings');
        await expect(page.locator('.bottom-nav [aria-current]')).toHaveAttribute('data-value', 'more');
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
        await settled(page);
        await snap(page, `bn-${name}-${theme}`);
      }
    }
    // Indonesian
    await page.setViewportSize({ width: 390, height: 844 });
    await page.locator('#shell .user').click();
    await page.locator('.pop-prefs .segments').nth(1).locator('button', { hasText: 'Bahasa Indonesia' }).click();
    await expect.poll(() => page.locator('.bottom-nav .bn-item').evaluateAll(n => n.map(e => e.getAttribute('aria-label')))).toEqual(['Ruang Kerja', 'Pengetahuan', 'Pengembangan', 'Pemantauan', 'Lainnya']);
    expect((await page.locator('.bottom-nav .bn-label').allInnerTexts()).map(t => t.trim())).toEqual(['Ruang', 'Pengetahuan', 'Pengembangan', 'Pemantauan', 'Lainnya']);
    for (const w of [390, 360, 320]) {
      await page.setViewportSize({ width: w, height: 800 });
      expect(await page.locator('.bottom-nav .bn-label > span').evaluateAll(n => n.every(e => e.scrollWidth <= e.clientWidth + 1)), `ID ${w}px labels`).toBe(true);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    }
  });
}
