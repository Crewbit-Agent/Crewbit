import { expect, test, type Page } from '@playwright/test';
import { openRoute, project, signIn, snap } from './ui-regressions';
import { settled } from './settle';

// Banner / alert alignment (#153). Registered from foundation.spec.ts.
const TONES = ['warning', 'info', 'success', 'danger', 'neutral', 'mint'];

// Same markup the app renders (icon + .od-fill text, optional inline text-link with icon), one fixture per tone.
async function fixtures(page: Page, long: boolean) {
  await page.evaluate(({ tones, long }) => {
    document.querySelector('#bn-fixtures')?.remove();
    const host = document.createElement('div');
    host.id = 'bn-fixtures';
    host.style.cssText = 'position:fixed;inset:0;overflow:auto;z-index:99999;background:var(--bg);padding:12px';
    const msg = long
      ? 'GitHub status is unverified until a repository is connected. Review the project settings, confirm the remote and the default branch, then verify the connection once more before linking any issue or branch.'
      : 'GitHub status is unverified until a repository is connected.';
    const icon = (p: string) => `<svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="${p}"/></svg>`;
    const act = `<button class="btn text-link git-inline" type="button"><svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="12" cy="12" r="3"/></svg><span>Configure</span></button>`;
    for (const tone of tones) for (const withAction of [true, false]) {
      const n = document.createElement('div');
      n.className = `notice ${tone} od-row-top`;
      n.dataset.fx = `${tone}-${withAction ? 'action' : 'plain'}`;
      n.style.marginBottom = '10px';
      n.innerHTML = `${icon('M12 3 2 21h20z')}<div class="od-fill">${msg} ${withAction ? act : ''}</div>`;
      (n.querySelector(':scope>.od-icon') as SVGElement).style.setProperty('--od-icon-size', '18px'); // CSSOM: inline style attributes are blocked by CSP
      host.append(n);
    }
    document.body.append(host);
  }, { tones: TONES, long });
}

// Visual centre (client Y) of: banner icon, message text (line boxes), action icon, action label; plus padding balance.
const measure = (page: Page, selector: string) => page.locator(selector).evaluateAll(list => list.map(n => {
  const r = (e: Element | Range) => e.getBoundingClientRect();
  const b = r(n), icon = n.querySelector(':scope>.od-icon')!, fill = n.querySelector(':scope>.od-fill') ?? n;
  const walker = document.createTreeWalker(fill, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  let first: DOMRect | undefined, last: DOMRect | undefined, t: Node | null;
  while ((t = walker.nextNode())) {
    if (!t.textContent!.trim() || (t.parentElement && t.parentElement.closest('.text-link'))) continue;
    range.selectNodeContents(t);
    const rects = [...range.getClientRects()];
    first ??= rects[0]; last = rects[rects.length - 1];
  }
  const link = fill.querySelector('.text-link');
  const li = link?.querySelector('.od-icon'), ls = link?.querySelector('span');
  const mid = (x: DOMRect) => x.top + x.height / 2;
  const cs = getComputedStyle(n);
  const lh = parseFloat(cs.lineHeight);
  const contentTop = Math.min(first?.top ?? Infinity, link ? r(link).top : Infinity);
  const contentBottom = Math.max(last?.bottom ?? 0, link ? r(link).bottom : 0);
  return {
    id: (n as HTMLElement).dataset.fx ?? n.className,
    lines: first && last ? Math.round((last.bottom - first.top) / lh) : 1,
    icon: icon ? mid(r(icon)) : undefined,
    firstLine: first ? mid(first) : undefined,
    text: first && last ? (first.top + last.bottom) / 2 : undefined,
    banner: mid(b),
    link: link ? mid(r(link)) : undefined,
    linkIcon: li ? mid(r(li)) : undefined,
    linkText: ls ? mid(r(ls)) : undefined,
    padTop: contentTop - b.top, padBottom: b.bottom - contentBottom,
    h: b.height, overflow: n.scrollWidth - n.clientWidth,
  };
}));

export function registerBannerTests() {
  test('banners: icon, message and inline action share one centerline across variants and widths (#153)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'banner-audit');
    for (const width of [1440, 1024, 768, 390, 320]) {
      await page.setViewportSize({ width, height: 900 });
      await page.goto('/#/overview');
      await settled(page);
      for (const theme of ['dark', 'light']) {
        await page.evaluate(t => document.documentElement.setAttribute('data-theme', t), theme);
        await fixtures(page, false);
        if (width === 1440 || width === 390) await snap(page, `banners-single-${width}-${theme}`);
        const rows = await measure(page, '#bn-fixtures .notice');
        for (const m of rows) {
          const single = m.lines <= 1;
          const tag = `${m.id} @${width} ${theme}`;
          expect(m.overflow, `${tag} overflow`).toBeLessThanOrEqual(0);
          if (single) {
            expect(Math.abs(m.icon! - m.text!), `${tag} icon vs text`).toBeLessThanOrEqual(1);
            expect(Math.abs(m.text! - m.banner), `${tag} text vs banner`).toBeLessThanOrEqual(1);
            expect(Math.abs(m.padTop - m.padBottom), `${tag} padding balance`).toBeLessThanOrEqual(1);
            if (m.link !== undefined) {
              expect(Math.abs(m.linkIcon! - m.linkText!), `${tag} action icon vs label`).toBeLessThanOrEqual(1);
              expect(Math.abs(m.linkText! - m.text!), `${tag} action vs message`).toBeLessThanOrEqual(1);
            }
          } else {
            // wrapped: leading icon sits on the first line, action icon and label stay together
            expect(Math.abs(m.icon! - m.firstLine!), `${tag} icon vs first line`).toBeLessThanOrEqual(1);
            if (m.link !== undefined) expect(Math.abs(m.linkIcon! - m.linkText!), `${tag} wrapped action`).toBeLessThanOrEqual(1);
          }
        }
        await fixtures(page, true);
        if (width === 390) await snap(page, `banners-multi-${width}-${theme}`);
        const long = await measure(page, '#bn-fixtures .notice');
        for (const m of long) {
          const tag = `${m.id} multiline @${width} ${theme}`;
          expect(m.overflow, `${tag} overflow`).toBeLessThanOrEqual(0);
          expect(Math.abs(m.icon! - m.firstLine!), `${tag} icon vs first line`).toBeLessThanOrEqual(1);
          if (m.link !== undefined) expect(Math.abs(m.linkIcon! - m.linkText!), `${tag} action icon vs label`).toBeLessThanOrEqual(1);
          expect(Math.abs(m.padTop - m.padBottom), `${tag} padding balance`).toBeLessThanOrEqual(2);
        }
        await page.evaluate(() => document.querySelector('#bn-fixtures')?.remove());
      }
    }
  });

  test('banners: Source Control → Repository warning is aligned (#153)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'banner-repo');
    for (const width of [1440, 768, 390]) {
      await page.setViewportSize({ width, height: 900 });
      await openRoute(page, id, 'repository');
      const notice = page.locator('.studio-alert .notice.warning');
      await expect(notice).toBeVisible();
      await snap(page, `banners-repository-${width}`);
      const m = (await measure(page, '.studio-alert .notice.warning'))[0]!;
      if (m.lines <= 1) {
        expect(Math.abs(m.icon! - m.text!), 'icon vs text').toBeLessThanOrEqual(1);
        expect(Math.abs(m.linkText! - m.text!), 'action vs message').toBeLessThanOrEqual(1);
        expect(Math.abs(m.padTop - m.padBottom), 'padding').toBeLessThanOrEqual(1);
      } else expect(Math.abs(m.icon! - m.firstLine!), 'icon vs first line').toBeLessThanOrEqual(1);
      expect(Math.abs(m.linkIcon! - m.linkText!), 'action icon vs label').toBeLessThanOrEqual(1);
    }
  });
}
