import { expect, test, type Page } from '@playwright/test';
import { project, signIn, snap } from './ui-regressions';
import { clear, db, INS } from './notifications';

// Global button alignment and official integration logos (#149). Registered from foundation.spec.ts.
const BRANDS = ['hermes', 'open_code', 'mcp', 'anthropic', 'openai', 'github', 'obsidian', 'telegram', 'discord'];
const GENERIC = ['codex', 'claude_code', 'adapter', 'custom-model', 'markdown', 'in-app', 'email', 'webhooks'];
const open = async (page: Page, route: string, width: number, height = 900) => {
  await page.setViewportSize({ width, height });
  await page.goto('/#/' + route);
  await page.waitForTimeout(450);
};

// Measures every visible .btn / .ib: text-only labels must sit at the button centre, icon + label share a vertical centre
// without overlapping, icon-only icons sit at the centre.
async function audit(page: Page) {
  return page.evaluate(() => {
    const bad: string[] = [];
    let text = 0, iconText = 0, iconOnly = 0;
    const shown = (e: Element) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).display !== 'none'; };
    for (const b of document.querySelectorAll('.btn, .ib')) {
      if (!shown(b) || b.closest('.bottom-nav, dialog:not([open])')) continue;
      const br = b.getBoundingClientRect(), name = (b.getAttribute('data-action') || b.className) + ' "' + (b.textContent || '').trim().slice(0, 24) + '"';
      const icons = [...b.querySelectorAll(':scope > .od-icon')].filter(shown);
      // Only the bell's unread counter is exempt: it is an indicator positioned over the icon, never a label (its position,
      // clipping, contrast and name are covered by the dedicated badge test in notifications.ts). Every other element,
      // aria-hidden or not, still takes part in the alignment rules.
      const own = [...b.childNodes].filter(n => !(n instanceof Element && n.hasAttribute('data-bell-badge'))).map(n => n.textContent || '').join('').trim();
      const label = !own ? null : (b.querySelector(':scope > span:not(.od-icon):not([data-bell-badge])') ?? b);
      const range = document.createRange(); range.selectNodeContents(label && label !== b ? label : b);
      const lines = [...range.getClientRects()].filter(r => r.width > 0);
      const lr = label && lines.length ? range.getBoundingClientRect() : null;
      const lineHeight = parseFloat(getComputedStyle(b).lineHeight) || 20;
      if (lr && lr.height > lineHeight * 1.6) continue; // wrapped labels are checked by the horizontal rule only when single-line
      if (!lr && icons.length === 1) { // icon-only
        iconOnly++;
        const ir = icons[0]!.getBoundingClientRect();
        if (Math.abs((ir.left + ir.right) / 2 - (br.left + br.right) / 2) > 1 || Math.abs((ir.top + ir.bottom) / 2 - (br.top + br.bottom) / 2) > 1) bad.push('icon-only off-centre: ' + name);
      } else if (lr && icons.length === 0) { // text-only
        text++;
        if (Math.abs((lr.left + lr.right) / 2 - (br.left + br.right) / 2) > 1) bad.push('label not horizontally centred: ' + name);
        if (Math.abs((lr.top + lr.bottom) / 2 - (br.top + br.bottom) / 2) > 1.5) bad.push('label not vertically centred: ' + name);
      } else if (lr) { // icon + label: intentional horizontal alignment kept, vertical centres and no overlap checked
        iconText++;
        for (const i of icons) {
          const ir = i.getBoundingClientRect();
          if (Math.abs((ir.top + ir.bottom) / 2 - (lr.top + lr.bottom) / 2) > 2) bad.push('icon/label vertical mismatch: ' + name);
          if (!(ir.right <= lr.left + 0.5 || ir.left >= lr.right - 0.5)) bad.push('icon overlaps label: ' + name);
        }
      }
    }
    return { bad, text, iconText, iconOnly };
  });
}

export function registerButtonLogoTests() {
  test('buttons: Save is a centred text-only button; labels and icons align across shared buttons (#149)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    test.setTimeout(150_000);
    const id = await project(page, origin, `btn-audit-${Date.now().toString(36)}`); // unique: projects persist for the whole run, so a repeat must not collide (409)
    // The bell shows an unread counter whenever notifications exist; audit with a visible badge so the result never depends on
    // which earlier test left notifications behind (this was the original #149/#207 flake).
    const now = Date.now();
    clear();
    db(INS, [1, 2, 3].map(n => [`ba${n}`, 'crew.report', 'info', `report:ba${n}`, `Audit fixture ${n}.`, now - n, now - n, null]));
    await page.reload();
    await expect(page.locator('#shell .bell [data-bell-badge]')).toHaveText('3');
    let seen = { text: 0, iconText: 0, iconOnly: 0 };
    for (const width of [1920, 1440, 1024, 768, 430, 390, 320]) {
      await open(page, 'settings', width);
      for (const t of ['general', 'appearance', 'execution', 'development', 'knowledge', 'security', 'storage', 'about']) {
        await page.locator(`[data-action=stTab][data-value=${t}]`).click();
        await page.waitForTimeout(120);
        if (['general', 'appearance', 'execution'].includes(t)) {
          const save = page.locator('[data-action=stSave]');
          expect(await save.locator('.od-icon').evaluateAll(n => n.filter(e => getComputedStyle(e).display !== 'none').length), 'no blank icon box beside the label').toBe(0);
          const m = await save.evaluate(b => {
            const r = document.createRange(); r.selectNodeContents(b.querySelector('span') ?? b);
            const t = r.getBoundingClientRect(), br = b.getBoundingClientRect();
            const cs = getComputedStyle(b);
            return { dx: (t.left + t.right) / 2 - (br.left + br.right) / 2, dy: (t.top + t.bottom) / 2 - (br.top + br.bottom) / 2, pl: cs.paddingLeft, pr: cs.paddingRight, pt: cs.paddingTop, pb: cs.paddingBottom, h: br.height };
          });
          expect(Math.abs(m.dx), `Save ${t} ${width} horizontal`).toBeLessThanOrEqual(1);
          expect(Math.abs(m.dy), `Save ${t} ${width} vertical`).toBeLessThanOrEqual(1.5);
          expect(m.pl, 'symmetrical horizontal padding').toBe(m.pr);
          expect(m.pt, 'symmetrical vertical padding').toBe(m.pb);
        }
        const a = await audit(page);
        expect(a.bad, `settings ${t} ${width}`).toEqual([]);
        seen = { text: seen.text + a.text, iconText: seen.iconText + a.iconText, iconOnly: seen.iconOnly + a.iconOnly };
      }
      for (const route of ['integrations', 'projects', `p/${id}/kanban`, 'overview']) {
        await page.goto('/#/' + route);
        await page.waitForTimeout(350);
        const a = await audit(page);
        expect(a.bad, `${route} ${width}`).toEqual([]);
        seen = { text: seen.text + a.text, iconText: seen.iconText + a.iconText, iconOnly: seen.iconOnly + a.iconOnly };
      }
    }
    expect(seen.text).toBeGreaterThan(20);
    expect(seen.iconText).toBeGreaterThan(20);
    expect(seen.iconOnly).toBeGreaterThan(5);
    // disabled state keeps the same geometry and Indonesian (longer) labels stay centred
    await open(page, 'settings', 390);
    await expect(page.locator('[data-action=stCancel]')).toBeDisabled();
    expect((await audit(page)).bad).toEqual([]);
    await snap(page, 'btn-save-390');
    clear();
  });

  test('integrations: official logos are local, centred in the existing tile and themed; generic icons stay (#149)', async ({ page, baseURL }) => {
    const origin = new URL(baseURL!).origin;
    const external: string[] = [];
    page.on('request', r => { const u = new URL(r.url()); if (!['127.0.0.1', 'localhost'].includes(u.hostname) && !u.protocol.startsWith('data') && !u.protocol.startsWith('blob')) external.push(r.url()); });
    await signIn(page, origin);
    for (const width of [1920, 1440, 1280, 1024, 768, 430, 390, 360, 320]) {
      await open(page, 'integrations', width);
      for (const theme of ['dark', 'light'] as const) {
        await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
        await page.waitForTimeout(width === 1440 ? 450 : 60);
        const g = await page.evaluate(({ brands, generic }) => {
          const cards = [...document.querySelectorAll('#ig-results .sys-card')];
          const byId = (id: string) => cards.find(c => c.querySelector(`[data-value="${id}"]`))!;
          const probe = (id: string) => {
            const c = byId(id), tile = c.querySelector('.sys-card-glyph')!.getBoundingClientRect(), logo = c.querySelector('.brand-logo'), icon = c.querySelector('.sys-card-glyph svg.od-icon');
            const el = logo ?? icon!, r = el.getBoundingClientRect(), cs = getComputedStyle(el);
            return { kind: logo ? 'brand' : 'icon', dx: (r.left + r.right) / 2 - (tile.left + tile.right) / 2, dy: (r.top + r.bottom) / 2 - (tile.top + tile.bottom) / 2, w: r.width, h: r.height, tw: tile.width, th: tile.height, inside: r.left >= tile.left && r.right <= tile.right && r.top >= tile.top && r.bottom <= tile.bottom, img: cs.backgroundImage + ' ' + (cs.maskImage || cs.webkitMaskImage || ''), bg: cs.backgroundColor, tileBg: getComputedStyle(c.querySelector('.sys-card-glyph')!).backgroundColor, cardH: c.getBoundingClientRect().height, cardW: c.getBoundingClientRect().width, ariaHidden: el.getAttribute('aria-hidden') };
          };
          return { brands: Object.fromEntries(brands.map((b: string) => [b, probe(b)])), generic: Object.fromEntries(generic.map((b: string) => [b, probe(b)])), sw: document.documentElement.scrollWidth, vw: innerWidth };
        }, { brands: BRANDS.map(b => (b === 'open_code' ? 'open_code' : b)), generic: GENERIC });
        expect(g.sw).toBeLessThanOrEqual(g.vw);
        for (const [id, p] of Object.entries(g.brands)) {
          expect(p.kind, `${id} uses its logo`).toBe('brand');
          expect(Math.abs(p.dx), `${id} ${width} ${theme} h-centre`).toBeLessThanOrEqual(0.6);
          expect(Math.abs(p.dy), `${id} ${width} ${theme} v-centre`).toBeLessThanOrEqual(0.6);
          expect(p.inside).toBe(true);
          // card-icon standard (#190): 36px background-free box, official artwork at 0.86 of it, aspect ratio kept
          expect(p.w).toBeCloseTo(30.96, 1);
          expect(p.h).toBeCloseTo(30.96, 1);
          expect([p.tw, p.th]).toEqual([36, 36]);
          expect(p.tileBg, `${id} tile is transparent`).toBe('rgba(0, 0, 0, 0)');
          if (id === 'hermes') expect(p.img).toContain(`/assets/integrations/hermes-${theme}.png`);
          else expect(p.img).toContain(`/assets/integrations/${id === 'open_code' ? 'opencode' : id}.svg`);
          expect(p.ariaHidden).toBe('true');
        }
        for (const id of ['anthropic', 'openai', 'github']) expect(g.brands[id]!.bg, `${id} ${theme}`).toBe(theme === 'dark' ? 'rgb(255, 255, 255)' : 'rgb(0, 0, 0)');
        expect(g.brands.discord!.bg).toBe('rgb(88, 101, 242)');
        for (const [id, p] of Object.entries(g.generic)) {
          expect(p.kind, `${id} keeps its generic icon`).toBe('icon');
          expect([p.tw, p.th], `${id} generic icon box`).toEqual([36, 36]);
          expect(p.tileBg, `${id} tile is transparent`).toBe('rgba(0, 0, 0, 0)');
          expect(Math.abs(p.dx)).toBeLessThanOrEqual(0.6);
          expect(Math.abs(p.dy)).toBeLessThanOrEqual(0.6);
        }
        // card geometry is not affected by logos: a logo card and a generic card in the same grid share width and (same row) height
        expect(Math.abs(g.brands.open_code!.cardW - g.generic.codex!.cardW)).toBeLessThan(1);
      }
    }
    // every logo file is served locally, is an SVG, and actually paints pixels in the tile
    for (const f of ['opencode', 'mcp', 'anthropic', 'openai', 'github', 'obsidian', 'telegram', 'discord']) {
      const r = await page.request.get(`/assets/integrations/${f}.svg`);
      expect(r.status(), f).toBe(200);
      expect(r.headers()['content-type']).toContain('image/svg');
      expect(await r.text()).not.toMatch(/https?:\/\/(?!www\.w3\.org)|<script|href=/i);
    }
    for (const v of ['dark', 'light']) {
      const r = await page.request.get(`/assets/integrations/hermes-${v}.png`);
      expect(r.status(), v).toBe(200);
      expect(r.headers()['content-type']).toContain('image/png');
    }
    expect((await page.request.get('/assets/integrations/ATTRIBUTION.md')).status()).toBe(200);
    await open(page, 'integrations', 1440);
    for (const id of BRANDS) {
      const painted = await glyphPixels(page, `[data-action=igInspect][data-value=${id}]`);
      expect(painted, `${id} paints visible pixels`).toBeGreaterThan(40);
    }
    await snap(page, 'logos-1440');
    expect(external, 'no external requests at runtime').toEqual([]);
  });
}

// Counts pixels in the logo box that differ from the tile background.
async function glyphPixels(page: Page, inspect: string) {
  const card = page.locator('#ig-results .sys-card').filter({ has: page.locator(inspect) });
  const png = (await card.locator('.sys-card-glyph').screenshot()).toString('base64');
  return page.evaluate(async b64 => {
    const bmp = await createImageBitmap(new Blob([Uint8Array.from(atob(b64), c => c.charCodeAt(0))], { type: 'image/png' }));
    const cv = document.createElement('canvas'); cv.width = bmp.width; cv.height = bmp.height;
    const ctx = cv.getContext('2d')!; ctx.drawImage(bmp, 0, 0);
    const d = ctx.getImageData(0, 0, bmp.width, bmp.height).data;
    const g = (i: number) => d[i] ?? 0;
    const bg = [g(4 * (2 * bmp.width + 2)), g(4 * (2 * bmp.width + 2) + 1), g(4 * (2 * bmp.width + 2) + 2)];
    let n = 0;
    for (let y = 6; y < bmp.height - 6; y++) for (let x = 6; x < bmp.width - 6; x++) { const i = 4 * (y * bmp.width + x); if (Math.abs(g(i) - (bg[0] ?? 0)) + Math.abs(g(i + 1) - (bg[1] ?? 0)) + Math.abs(g(i + 2) - (bg[2] ?? 0)) > 60) n++; }
    return n;
  }, png);
}
