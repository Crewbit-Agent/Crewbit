import { expect, test, type Page } from '@playwright/test';
import { openRoute, project, signIn, snap } from './ui-regressions';
import { settled } from './settle';

// Global modal Close button + backdrop blur (#151). Registered from foundation.spec.ts.
const ROUTES: [string, string][] = [
  ['skills', '[data-action=skAdd]'],
  ['agents', '[data-action=crNew]'],
  ['workflows', '[data-action=wfNew]'],
  ['knowledge', '[data-action=kNewNote]'],
];

// Opening editors needs the in-memory CSRF token, which only an interactive sign-in provides.
async function freshLogin(page: Page) {
  await page.context().clearCookies();
  await page.goto('/');
  await page.locator('#auth-login-password').fill(process.env.CREWBIT_E2E_OWNER!);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
}

export function registerModalTests() {
  test('modals: shared X close button, safe dismissal, sharp content and blurred backdrop (#151)', async ({ page, baseURL }) => {
    test.setTimeout(150_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'modal-audit');
    await freshLogin(page);
    for (const [width, height] of [[1440, 900], [390, 780]] as [number, number][]) {
      await page.setViewportSize({ width, height });
      for (const theme of ['dark', 'light']) {
        for (const [route, trigger] of ROUTES) {
          await openRoute(page, id, route);
          await page.evaluate(t => document.documentElement.setAttribute('data-theme', t), theme);
          const opener = page.locator(trigger).first();
          await expect(opener).toBeVisible();
          await opener.click();
          const dialog = page.locator('dialog[open]');
          await expect(dialog).toHaveCount(1);
          const close = dialog.locator('.dialog-head .dialog-close');
          await expect(close).toHaveCount(1);
          await expect(close).toHaveAttribute('aria-label', 'Close');
          // top-right of the header, vertically centred on the title, no overlap with it
          const g = await dialog.evaluate(d => {
            const r = (e: Element) => e.getBoundingClientRect();
            const head = d.querySelector('.dialog-head')!, h2 = head.querySelector('h2')!, x = head.querySelector('.dialog-close')!;
            return { head: r(head), h2: r(h2), x: r(x), dialog: r(d) };
          });
          expect(g.x.right).toBeLessThanOrEqual(g.head.right - 4);
          expect(g.x.right).toBeGreaterThan(g.head.right - 40);
          expect(Math.abs((g.x.top + g.x.height / 2) - (g.h2.top + g.h2.height / 2))).toBeLessThanOrEqual(g.h2.height / 2 + 1);
          expect(g.h2.right).toBeLessThanOrEqual(g.x.left + 0.5);
          expect(g.x.width).toBeGreaterThanOrEqual(34);
          // single effective backdrop with dim + blur only on ::backdrop; dialog itself is never blurred
          const bd = await dialog.evaluate(d => {
            const b = getComputedStyle(d, '::backdrop'), s = getComputedStyle(d);
            return { filter: b.backdropFilter || (b as unknown as Record<string, string>).webkitBackdropFilter, bg: b.backgroundColor, dialogFilter: s.filter, dialogBackdrop: s.backdropFilter, root: getComputedStyle(document.documentElement).filter };
          });
          expect(bd.filter).toBe(`blur(${width <= 720 ? 2 : 4}px)`);
          expect(bd.dialogFilter).toBe('none');
          expect(bd.dialogBackdrop).toBe('none');
          expect(bd.root).toBe('none');
          expect(bd.bg).not.toBe('rgba(0, 0, 0, 0)');
          // scroll lock + background inert
          expect(await page.evaluate(() => getComputedStyle(document.body).overflow)).toBe('hidden');
          if (route === 'skills') { await settled(page); await snap(page, `modal-${width}-${theme}-${route}`); }
          // X uses the same safe path as Escape; focus returns to the opener
          await close.click();
          await expect(dialog).toHaveCount(0);
          await expect(opener).toBeFocused();
          await opener.click();
          await expect(dialog).toHaveCount(1);
          await page.keyboard.press('Escape');
          await expect(dialog).toHaveCount(0);
          await expect(opener).toBeFocused();
        }
      }
    }
  });

  test('modals: header stays visible while the body scrolls; Indonesian label; performance mode, reduced motion and fallback (#151)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'modal-scroll');
    await freshLogin(page);
    await page.setViewportSize({ width: 1280, height: 520 });
    await openRoute(page, id, "skills");
    await page.locator('[data-action=skAdd]').first().click();
    const dialog = page.locator('dialog[open]');
    await expect(dialog).toHaveCount(1);
    // force a long body so it must scroll inside the dialog, not the page
    await dialog.locator('.dialog-body').evaluate(b => { const f = document.createElement('div'); f.style.height = '1600px'; b.append(f); });
    await settled(page);
    const before = await dialog.locator('.dialog-close').boundingBox();
    await dialog.locator('.dialog-body').evaluate(b => { b.scrollTop = 900; });
    const after = await dialog.locator('.dialog-close').boundingBox();
    expect(after!.y).toBe(before!.y);
    expect(await dialog.locator('.dialog-body').evaluate(b => b.scrollTop)).toBeGreaterThan(0);
    await dialog.locator('.dialog-close').click();
    await expect(dialog).toHaveCount(0);

    // Performance mode hooks: dim only, no blur, no animation
    const probe = async (attr: string | null) => {
      await page.evaluate(a => { document.documentElement.removeAttribute('data-fast'); if (a) document.documentElement.setAttribute('data-fast', a); }, attr);
      await page.locator('[data-action=skAdd]').first().click();
      const s = await page.locator('dialog[open]').evaluate(d => { const b = getComputedStyle(d, '::backdrop'); return { f: b.backdropFilter, a: b.animationName }; });
      await page.keyboard.press('Escape');
      return s;
    };
    expect((await probe(null)).f).toBe('blur(4px)');
    expect((await probe('true'))).toEqual({ f: 'none', a: 'none' });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    const rm = await probe(null);
    expect(rm.a).toBe('none');
    expect(rm.f).toBe('blur(4px)'); // static blur is kept; only motion is removed
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    expect((await probe(null)).a).toBe('modal-backdrop');

    // Indonesian label
    // The page may still be scrolled here. Clicking the header would scroll it back, and that late scroll event closes the
    // menu (by design), so finish the scroll before opening it.
    await page.evaluate(() => scrollTo(0, 0));
    await settled(page);
    await page.locator('[data-action=menu][data-value=language]').click();
    await page.getByRole('button', { name: 'Bahasa Indonesia' }).click();
    await page.keyboard.press('Escape');
    await page.locator('[data-action=skAdd]').first().click();
    await expect(page.locator('dialog[open] .dialog-close')).toHaveAttribute('aria-label', 'Tutup');
    await expect(page.locator('dialog[open] .dialog-close')).toHaveAttribute('title', 'Tutup');
    await page.keyboard.press('Escape');
  });
}
