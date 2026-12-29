import { expect, test, type Page } from '@playwright/test';
import { openRoute, project, signIn, snap } from './ui-regressions';
import { settled } from './settle';

// Responsive workspace selector (#182). Registered from foundation.spec.ts.
const widths = [768, 840, 841, 1024, 1280, 1440, 1920] as const;
const NAME = 'atlas-platform-team';

type Geo = { mode: string; hidden: boolean; nameShown: boolean; logo: DOMRect; picker: DOMRect; nav: DOMRect; tools: DOMRect; overflow: boolean };
async function geo(page: Page): Promise<Geo> {
  await settled(page);
  return page.evaluate(() => {
    const el = document.querySelector('#shell .project-picker') as HTMLElement;
    const name = el.querySelector('.pp-name') as HTMLElement;
    const rect = (s: string) => document.querySelector(s)!.getBoundingClientRect().toJSON();
    return {
      mode: el.dataset.mode!, hidden: el.hidden || el.getBoundingClientRect().width === 0,
      nameShown: getComputedStyle(name).display !== 'none',
      logo: rect('#shell .logo-btn'), picker: rect('#shell .project-picker'), nav: rect('#shell .primary-nav'), tools: rect('#shell .tools'),
      overflow: document.documentElement.scrollWidth > innerWidth,
    } as unknown as Geo;
  });
}

export function registerWorkspaceSelectorTests() {
  test.describe('workspace selector modes (#182)', () => {
    test('full / compact / menu modes never clip or overlap the logo across widths, locales and themes', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const id = await project(page, origin, NAME);
      for (const locale of ['en', 'id'] as const) {
        if (locale === 'id') {
          await page.setViewportSize({ width: 1440, height: 900 });
          await page.locator('#shell .lang-direct').click();
          await page.locator('.popover .menu-item', { hasText: 'Bahasa Indonesia' }).click();
        }
        for (const theme of ['dark', 'light'] as const) {
          await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
          for (const width of widths) {
            await page.setViewportSize({ width, height: 900 });
            await openRoute(page, id, 'overview');
            const g = await geo(page);
            const tag = `${locale}/${theme}/${width}px`;
            expect(['full', 'compact', 'menu'], tag).toContain(g.mode);
            expect(g.overflow, `${tag} overflow`).toBe(false);
            expect(g.hidden, `${tag} hidden iff menu`).toBe(g.mode === 'menu');
            if (width <= 840) expect(g.mode, `${tag} mobile uses menu`).toBe('menu');
            if (width >= 1920 || (locale === 'en' && width >= 1440)) expect(g.mode, `${tag} wide`).toBe('full');
            if (g.mode !== 'menu') {
              expect(g.picker.left, `${tag} logo not overlapped`).toBeGreaterThanOrEqual(g.logo.right - 0.5);
              expect(g.picker.right, `${tag} picker/nav`).toBeLessThanOrEqual(g.nav.left + 0.5);
              expect(g.nameShown, `${tag} name only in full`).toBe(g.mode === 'full');
              // vertical centres of logo and picker agree
              expect(Math.abs((g.logo.top + g.logo.bottom) / 2 - (g.picker.top + g.picker.bottom) / 2), `${tag} vertical alignment`).toBeLessThanOrEqual(2);
            }
            // logo is never squeezed below its source size steps
            expect(g.logo.width, `${tag} logo width`).toBeGreaterThanOrEqual(94);
            if (locale === 'en' && theme === 'dark') await snap(page, `ws-${width}`);
          }
        }
      }
    });

    test('mobile: selector lives in the avatar menu and switching projects works with keyboard focus restore', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const a = await project(page, origin, 'ws-menu-alpha');
      await project(page, origin, 'ws-menu-beta');
      await page.setViewportSize({ width: 390, height: 844 });
      await openRoute(page, a, 'overview');
      await expect(page.locator('#shell .project-picker')).toBeHidden();
      await page.locator('#shell .user').click();
      const row = page.locator('.pop-prefs .ws-row');
      await expect(row).toBeVisible();
      await expect(row).toContainText('ws-menu-alpha');
      await row.click();
      await expect(page.locator('#switch-search')).toBeFocused();
      await page.locator('.popover .menu-item', { hasText: 'ws-menu-beta' }).first().click();
      await page.locator('#shell .user').click();
      await expect(page.locator('.pop-prefs .ws-row')).toContainText('ws-menu-beta');
      await page.keyboard.press('Escape');
      await expect(page.locator('.pop-prefs')).toBeHidden();
    });

    test('desktop: picker keeps accessible name, aria state and Escape focus restore in every visible mode', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const id = await project(page, origin, NAME + '-a11y');
      for (const width of [1024, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        await openRoute(page, id, 'overview');
        const picker = page.locator('#shell .project-picker');
        await expect(picker).toBeVisible();
        expect(await picker.getAttribute('aria-label')).toBeTruthy();
        await expect(picker).toHaveAttribute('aria-haspopup', /.+/);
        await picker.click();
        await expect(picker).toHaveAttribute('aria-expanded', 'true');
        await expect(page.locator('#switch-search')).toBeFocused();
        await page.keyboard.press('Escape');
        await expect(picker).toBeFocused();
        await expect(picker).toHaveAttribute('aria-expanded', 'false');
      }
    });
  });
}
