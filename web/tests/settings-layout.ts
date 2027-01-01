import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { project, signIn, snap } from './ui-regressions';
import { settled } from './settle';

// Settings layout, Appearance and dropdown refinement (#147). Registered from foundation.spec.ts so it
// shares the disposable server's owner state and runs before the password-change scenario.
const TABS = ['general', 'appearance', 'execution', 'development', 'knowledge', 'security', 'storage', 'about'];
const FORM_TABS = ['general', 'appearance', 'execution', 'development', 'knowledge'];
const tab = (page: Page, t: string) => page.locator(`[data-action=stTab][data-value=${t}]`).click();
async function open(page: Page, width: number, height = 900) {
  await page.setViewportSize({ width, height });
  await page.goto('/#/settings');
  await expect(page.locator('.sys-setting-card')).toBeVisible();
  await settled(page);
}
// Saving needs the in-memory CSRF token, which only an interactive sign-in provides (a restored cookie session has none).
async function freshLogin(page: Page) {
  await page.context().clearCookies();
  await page.goto('/');
  await page.locator('#auth-login-password').fill(process.env.CREWBIT_E2E_OWNER!);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
}
async function setLocale(page: Page, locale: 'en' | 'id') {
  await page.setViewportSize({ width: 390, height: 844 });
  await settled(page);
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect(async () => {
    if (!(await page.locator('.pop-prefs').isVisible())) await page.locator('#shell .user').click();
    await expect(page.locator('.pop-prefs')).toBeVisible({ timeout: 800 });
  }).toPass({ timeout: 8000 });
  await page.locator('.pop-prefs .segments').nth(1).locator('button', { hasText: locale === 'id' ? 'Bahasa Indonesia' : 'English' }).click();
  await expect(page.locator('html')).toHaveAttribute('lang', locale);
  await page.keyboard.press('Escape');
}
const live = (page: Page) => page.locator('html').getAttribute('data-theme');
const server = async (page: Page) => ((await (await page.request.get('/api/v1/settings/appearance')).json()) ?? { theme: '', locale: '', revision: 0 }) as { theme: string; locale: string; revision: number };

export function registerSettingsLayoutTests() {
  test('settings: General has no theme controls, Local workspace is gone everywhere (#147)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    const id = await project(page, origin, 'st-general');
    for (const width of [1440, 390]) {
      await open(page, width);
      await expect(page.locator('#field-st-theme, #st-preview, .sys-swatch, [data-action=stTheme]')).toHaveCount(0);
      await expect(page.locator('.sys-setting-card label').filter({ hasText: /^(Theme|Tema)\b/ })).toHaveCount(0);
      await expect(page.locator('.sys-setting-card .field')).toHaveCount(8);
      await expect(page.locator('.sys-heading .page-heading .pill')).toHaveCount(0);
      for (const t of TABS) { await tab(page, t); await expect(page.locator('body')).not.toContainText(/Local workspace|Ruang kerja lokal/); }
      for (const route of ['overview', 'kanban', 'projects', 'integrations', 'settings', 'logs']) {
        await page.goto(`/#/p/${id}/kanban`);
        await page.evaluate(r => { location.hash = '#/' + r; }, route);
        await settled(page);
        await expect(page.locator('body')).not.toContainText(/Local workspace|Ruang kerja lokal/);
      }
    }
    // 8 fields in two columns: the last row is full, so no empty grid cell remains where the theme field was
    await open(page, 1440);
    const lefts = await page.locator('.sys-setting-card .field').evaluateAll(n => n.map(e => Math.round(e.getBoundingClientRect().left)));
    expect(lefts.filter(l => l === lefts[0]).length).toBe(4);
    expect(lefts.filter(l => l !== lefts[0]).length).toBe(4);
  });

  test('settings: theme lives in Appearance and stays in sync; saves are isolated (#147)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'st-theme');
    await freshLogin(page);
    await open(page, 1440);
    await tab(page, 'appearance');
    const swatch = (m: string) => page.locator(`[data-action=stTheme][data-value=${m}]`);
    const start = (await live(page))!;
    const other = start === 'dark' ? 'light' : 'dark';
    await expect(swatch(start)).toHaveAttribute('aria-pressed', 'true');
    await expect(swatch(other)).toHaveAttribute('aria-pressed', 'false');
    await expect(page.locator('[data-action=stSave]')).toBeEnabled();

    // header toggle -> Appearance follows
    await page.locator('#shell [data-action=theme]').click();
    await expect.poll(() => live(page)).toBe(other);
    await expect(swatch(other)).toHaveAttribute('aria-pressed', 'true');
    await expect(page.locator('#st-draft-status')).not.toHaveText(/Unsaved|belum disimpan/);

    // picking a card is a draft: nothing is applied until Save, Discard restores the live theme
    await swatch(start).click();
    await expect(page.locator('#st-draft-status')).toHaveText('Unsaved changes');
    expect(await live(page)).toBe(other);
    await page.locator('[data-action=stCancel]').click();
    await expect(swatch(other)).toHaveAttribute('aria-pressed', 'true');

    // a stale draft is dropped when the theme changes elsewhere (header toggle) and cannot overwrite it
    await swatch(start).click();
    await page.locator('#shell [data-action=theme]').click();
    await expect.poll(() => live(page)).toBe(start);
    await expect(swatch(start)).toHaveAttribute('aria-pressed', 'true');
    await expect(page.locator('[data-action=stCancel]')).toBeDisabled();

    // compact avatar menu is the same source of truth
    await page.setViewportSize({ width: 390, height: 844 });
    await settled(page);
    await expect(async () => {
      if (!(await page.locator('.pop-prefs').isVisible())) await page.locator('#shell .user').click();
      await expect(page.locator('.pop-prefs')).toBeVisible({ timeout: 800 });
    }).toPass({ timeout: 8000 });
    await page.locator('.pop-prefs .segments').first().locator('button', { hasText: other === 'dark' ? /Dark/ : /Light/ }).click();
    await expect.poll(() => live(page)).toBe(other);
    await page.keyboard.press('Escape');
    await swatch(other).scrollIntoViewIfNeeded();
    await expect(swatch(other)).toHaveAttribute('aria-pressed', 'true');

    // persistence: saving Appearance stores the picked theme; reload keeps it
    await page.setViewportSize({ width: 1440, height: 900 });
    await swatch(start).click();
    await page.locator('[data-action=stSave]').click();
    await expect.poll(async () => (await server(page)).theme).toBe(start);
    await expect.poll(() => live(page)).toBe(start);
    await freshLogin(page); // a reload drops the in-memory token; sign in again
    await expect.poll(() => live(page)).toBe(start);
    await page.goto('/#/settings'); await tab(page, 'appearance');
    await expect(swatch(start)).toHaveAttribute('aria-pressed', 'true');

    // General save isolation: the live theme differs from the stored one, saving language must not touch it
    await page.locator('#shell [data-action=theme]').click();
    await expect.poll(() => live(page)).toBe(other);
    const before = await server(page);
    await tab(page, 'general');
    await page.locator('#field-st-language').selectOption(before.locale === 'en' ? 'id' : 'en');
    await page.locator('[data-action=stSave]').click();
    await expect.poll(async () => (await server(page)).revision).toBe(before.revision + 1);
    const after = await server(page);
    expect(after.theme).toBe(other);          // the live theme, never a stale Settings draft
    expect(after.locale).not.toBe(before.locale);
    expect(await live(page)).toBe(other);
    // restore English for the remaining scenarios
    await page.locator('#field-st-language').selectOption('en');
    await page.locator('[data-action=stSave]').click();
    await expect.poll(async () => (await server(page)).locale).toBe('en');
    // The scoped-revision scenario in foundation.spec.ts starts from "no saved appearance" (revision 0): clear what this test stored.
    execFileSync('python3', ['-c', `
import os,sqlite3
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
assert d.name.startswith('crewbit-e2e-')
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
with db:
    db.execute("DELETE FROM settings WHERE key='ui.appearance'")
`]);
    expect(await (await page.request.get('/api/v1/settings/appearance')).json()).toBeNull();
  });

  test('settings: wide layout fills the content width and form rows align (#147)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    for (const width of [1920, 1440, 1280, 1024]) {
      await open(page, width, 1000);
      for (const t of TABS) {
        await tab(page, t);
        const g = await page.evaluate(() => {
          const r = (s: string) => document.querySelector(s)!.getBoundingClientRect();
          const card = r('.sys-setting-card'), page_ = r('.sys-page'), h1 = r('.sys-heading h1'), tabs = r('.context-tabs');
          const cs = getComputedStyle(document.querySelector('.sys-setting-card')!);
          return { cl: card.left, cr: card.right, pl: page_.left, pr: page_.right, hl: h1.left, tl: tabs.left, vw: innerWidth, sw: document.documentElement.scrollWidth, max: cs.maxWidth };
        });
        expect(Math.abs(g.cl - g.pl), `${t} ${width} left`).toBeLessThan(1);
        expect(Math.abs(g.cr - g.pr), `${t} ${width} right`).toBeLessThan(1);
        expect(Math.abs(g.cl - g.hl), `${t} ${width} heading`).toBeLessThan(3);
        expect(g.max).toBe('none');
        expect(g.sw).toBeLessThanOrEqual(g.vw);
        if (width >= 1280) expect(g.cr - g.cl).toBeGreaterThan(1000);
        if (FORM_TABS.includes(t) || t === 'security') {
          // every pair of fields in one row: same label top, control top and control height; helper text below the control
          const rows = await page.evaluate(() => [...document.querySelectorAll('.sys-fields')].flatMap(grid => {
            const f = [...grid.querySelectorAll(':scope>.field')];
            const geo = (e: Element) => {
              const l = e.querySelector('label')!.getBoundingClientRect(), c = e.querySelector('input,select')!.getBoundingClientRect();
              const hint = e.querySelector('small')?.getBoundingClientRect();
              return { lt: l.top, ct: c.top, ch: c.height, cb: c.bottom, cw: c.width, ht: hint?.top ?? null };
            };
            return f.flatMap((e, i) => (i % 2 === 0 && f[i + 1] ? [{ a: geo(e), b: geo(f[i + 1] as Element) }] : []));
          }));
          for (const { a, b } of rows) {
            expect(Math.abs(a.lt - b.lt), `${t} ${width} label top`).toBeLessThan(1);
            expect(Math.abs(a.ct - b.ct), `${t} ${width} control top`).toBeLessThan(1);
            expect(Math.abs(a.ch - b.ch), `${t} ${width} control height`).toBeLessThan(1);
            expect(Math.abs(a.cw - b.cw), `${t} ${width} column width`).toBeLessThan(1);
            for (const x of [a, b]) if (x.ht !== null) expect(x.ht).toBeGreaterThanOrEqual(x.cb);
          }
        }
        if (['general', 'appearance'].includes(t)) {
          const bar = await page.evaluate(() => {
            const card = document.querySelector('.sys-setting-card .sys-section')!.getBoundingClientRect();
            const save = document.querySelector('[data-action=stSave]')!.getBoundingClientRect();
            const style = getComputedStyle(document.querySelector('.sys-setting-card .sys-section')!);
            return { gap: card.right - parseFloat(style.paddingRight) - save.right, below: card.bottom - save.bottom };
          });
          expect(Math.abs(bar.gap), `${t} ${width} Save is at the card's right padding edge`).toBeLessThan(2);
          expect(bar.below).toBeGreaterThan(0);
        }
      }
    }
    await open(page, 1440);
    await snap(page, 'st-wide-general-1440');
    expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  });

  test('settings: Indonesian rows align and compact layouts keep their geometry (#147)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await open(page, 1440);
    await setLocale(page, 'id');
    await open(page, 1440);
    await expect(page.locator('.sys-heading h1')).toHaveText('Pengaturan');
    for (const t of FORM_TABS) {
      await tab(page, t);
      const misaligned = await page.evaluate(() => [...document.querySelectorAll('.sys-fields')].flatMap(grid => {
        const f = [...grid.querySelectorAll(':scope>.field')];
        return f.flatMap((e, i) => i % 2 === 0 && f[i + 1]
          ? [Math.abs(e.querySelector('input,select')!.getBoundingClientRect().top - (f[i + 1] as Element).querySelector('input,select')!.getBoundingClientRect().top)] : []);
      }));
      expect(misaligned.every(d => d < 1), `ID ${t}`).toBe(true);
    }
    // compact layouts: the wide-only rules do not apply, single column, original card cap and gaps
    for (const width of [767, 430, 390, 360, 320]) {
      await open(page, width, 844);
      for (const t of ['general', 'appearance', 'execution']) {
        await tab(page, t);
        const c = await page.evaluate(() => {
          const grid = document.querySelector('.sys-fields')!;
          const f = [...grid.querySelectorAll(':scope>.field')];
          const gs = getComputedStyle(grid), fs = getComputedStyle(f[1] as Element), cs = getComputedStyle(document.querySelector('.sys-setting-card')!);
          const card = document.querySelector('.sys-setting-card')!.getBoundingClientRect(), pg = document.querySelector('.sys-page')!.getBoundingClientRect();
          return {
            cols: gs.gridTemplateColumns.split(' ').length, rowGap: gs.rowGap, gridRow: fs.gridRow, marginTop: fs.marginTop, rows: fs.gridTemplateRows,
            max: cs.maxWidth, lefts: new Set(f.map(e => Math.round(e.getBoundingClientRect().left))).size,
            cardW: Math.round(card.width), pageW: Math.round(pg.width), sw: document.documentElement.scrollWidth, vw: innerWidth,
          };
        });
        expect(c, `${t} ${width}`).toMatchObject({ cols: 1, rowGap: '12px', gridRow: 'auto', marginTop: '0px', max: '992px', lefts: 1 });
        expect(c.rows).not.toContain('subgrid');
        expect(c.cardW).toBe(c.pageW);
        expect(c.sw).toBeLessThanOrEqual(c.vw);
      }
    }
    await setLocale(page, 'en');
    // geometry measured (English) on origin/development before this change (card box and field offsets inside it)
    const baseline = {
      767: { appearance: [16, 296, 735, 763, [94, 201, 283, 364, 446]], execution: [16, 296, 735, 1207, [94, 176, 257, 339, 420, 527]] },
      390: { appearance: [16, 317, 358, 815, [115, 222, 304, 385, 467]], execution: [16, 317, 358, 1247, [115, 197, 278, 360, 441, 567]] },
      320: { appearance: [16, 317, 288, 815, [115, 222, 304, 385, 467]], execution: [16, 317, 288, 1247, [115, 197, 278, 360, 441, 567]] }, // 1278 before #149: the text-only Save no longer reserves a blank icon box, so Discard + Save fit one row at 320px
    } as const;
    for (const [w, tabs] of Object.entries(baseline)) {
      await open(page, Number(w), 844);
      for (const [t, [l, top, width, height, offsets]] of Object.entries(tabs)) {
        await tab(page, t);
        await settled(page);
        const m = await page.evaluate(count => {
          const el = document.querySelector('.sys-setting-card')!, card = el.getBoundingClientRect();
          // The Crew autonomy panel (#186) was added below the existing Execution fields. Its height depends on the platform's
          // fonts, so it is taken out (with its gap) and the baseline keeps describing the pre-existing content.
          const added = el.querySelector('[data-autonomy-policy]');
          const extra = added ? added.getBoundingClientRect().height + parseFloat(getComputedStyle(el).rowGap) : 0;
          return { box: [card.left, card.top, card.width, card.height - extra].map(Math.round), fields: [...document.querySelectorAll('.sys-setting-card .field')].map(e => Math.round(e.getBoundingClientRect().top - card.top)).slice(0, count) };
        }, offsets.length);
        expect(m, `${t} ${w} compact geometry`).toEqual({ box: [l, top, width, height], fields: [...offsets] });
      }
    }
    await open(page, 390, 844);
    await snap(page, 'st-compact-general-390');
    expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
    await setLocale(page, 'en');
  });

  test('settings: shared select chevron position, states and keyboard (#147)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    // pixel scan: the horizontal/vertical extent of the glyph painted inside the select
    const glyph = async (sel: string) => {
      const png = (await page.locator(sel).screenshot()).toString('base64');
      return page.evaluate(async b64 => {
        const bytes = Uint8Array.from(atob(b64), c => c.charCodeAt(0));
        const bmp = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
        const cv = document.createElement('canvas'); cv.width = bmp.width; cv.height = bmp.height;
        const ctx = cv.getContext('2d')!; ctx.drawImage(bmp, 0, 0);
        const d = ctx.getImageData(0, 0, bmp.width, bmp.height).data;
        const px = (i: number) => d[i] ?? 0, px0 = (a: (number | undefined)[], i: number) => a[i] ?? 0;
        const bg = [d[4 * (6 * bmp.width + bmp.width - 30)], d[4 * (6 * bmp.width + bmp.width - 30) + 1], d[4 * (6 * bmp.width + bmp.width - 30) + 2]];
        let minX = 1e9, maxX = -1, minY = 1e9, maxY = -1;
        const x0 = bmp.width - 44; // the reserved strip only; value text never enters it
        for (let y = 8; y < bmp.height - 8; y++) for (let x = x0; x < bmp.width - 6; x++) {
          const i = 4 * (y * bmp.width + x);
          if (Math.abs(px(i) - px0(bg, 0)) + Math.abs(px(i + 1) - px0(bg, 1)) + Math.abs(px(i + 2) - px0(bg, 2)) > 60) { minX = Math.min(minX, x); maxX = Math.max(maxX, x); minY = Math.min(minY, y); maxY = Math.max(maxY, y); }
        }
        return { w: bmp.width, h: bmp.height, minX, maxX, minY, maxY };
      }, png);
    };
    await open(page, 1440);
    for (const theme of ['dark', 'light'] as const) {
      await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
      await settled(page);
      const g = await glyph('#field-st-language');
      expect(g.maxX, `${theme} glyph found`).toBeGreaterThan(0);
      const right = g.w - 1 - g.maxX;
      expect(right, `${theme} right gap`).toBeGreaterThanOrEqual(16);
      expect(right).toBeLessThanOrEqual(24);
      expect(Math.abs((g.minY + g.maxY) / 2 - (g.h - 1) / 2), `${theme} vertical centre`).toBeLessThanOrEqual(1.5);
      expect(g.maxX - g.minX + 1, 'glyph width').toBeGreaterThanOrEqual(8);
      const css = await page.locator('#field-st-language').evaluate(e => { const c = getComputedStyle(e); return { img: c.backgroundImage, pos: c.backgroundPosition, size: c.backgroundSize, pad: c.paddingRight, ap: c.appearance, h: c.height }; });
      expect(css).toMatchObject({ pos: 'calc(100% - 16px) 50%', size: '16px 16px', pad: '44px', ap: 'none' });
      expect(css.img).toContain(`select-chevron-${theme}.svg`);
    }
    await snap(page, 'st-chevron-light');

    // long selected value never reaches the chevron strip and the glyph does not move
    const short = await glyph('#field-st-language');
    await page.locator('#field-st-language').evaluate(e => { const o = new Option('Bahasa Indonesia dengan nama yang sangat panjang '.repeat(6), 'en'); (e as HTMLSelectElement).add(o); (e as HTMLSelectElement).value = 'en'; (e as HTMLSelectElement).selectedIndex = (e as HTMLSelectElement).options.length - 1; });
    expect(await glyph('#field-st-language')).toEqual(short);
    expect(await page.locator('#field-st-language').evaluate(e => (e as HTMLSelectElement).scrollWidth <= e.clientWidth + 1)).toBe(true);
    await page.reload(); await expect(page.locator('.sys-setting-card')).toBeVisible();

    // keyboard: arrows change the native value, aria-disabled "Unavailable" selects stay inert and use the muted glyph
    // the select is disabled until the saved settings have loaded; focusing it earlier does nothing (#219)
    await expect(page.locator('#field-st-language')).toBeEnabled();
    await page.locator('#field-st-language').focus();
    const first = await page.locator('#field-st-language').inputValue();
    await page.keyboard.type(first === 'en' ? 'B' : 'E');
    expect(await page.locator('#field-st-language').inputValue()).not.toBe(first);
    await expect(page.locator('#st-draft-status')).toHaveText('Unsaved changes');
    await page.locator('[data-action=stCancel]').click();
    expect(await page.locator('#field-st-language').inputValue()).toBe(first);
    const off = page.locator('#field-st-branding');
    await expect(off).toHaveAttribute('aria-disabled', 'true');
    expect(await off.evaluate(e => getComputedStyle(e).backgroundImage)).toContain('-off.svg');
    await off.click({ force: true });
    await expect(page.locator('#st-draft-status')).not.toHaveText('Unsaved changes');

    // other shared form selects and the specialised ones
    await page.goto('/#/integrations');
    await expect(page.locator('#field-ig-category')).toBeVisible();
    expect(await page.locator('#field-ig-category').evaluate(e => getComputedStyle(e).backgroundPosition)).toBe('calc(100% - 16px) 50%');
    const g2 = await glyph('#field-ig-category');
    expect(g2.w - 1 - g2.maxX).toBeGreaterThanOrEqual(16);
    expect(Math.abs((g2.minY + g2.maxY) / 2 - (g2.h - 1) / 2)).toBeLessThanOrEqual(1.5);
    await snap(page, 'st-chevron-integrations');
    await page.goto('/#/projects');
    await expect(page.locator('.drop select').first()).toBeVisible();
    expect(await page.locator('.drop select').first().evaluate(e => { const c = getComputedStyle(e); return [c.backgroundImage, c.paddingRight]; })).toEqual(['none', '34px']);
    await expect(page.locator('#shell .tools select, #shell .primary-nav select')).toHaveCount(0);
  });
}
