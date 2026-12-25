import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { signIn, snap } from './ui-regressions';

// Integration catalog refinement (#145). Registered from foundation.spec.ts so it shares the
// disposable server's owner state and runs before the password-change scenario.
const RUNTIME = ['Hermes Agent', 'OpenCode', 'Codex', 'Claude Code', 'HTTP Agent Adapter'];
const MODELS = ['Anthropic-compatible API', 'OpenAI-compatible API', 'Custom Provider'];
const cards = (page: Page) => page.locator('#ig-results .sys-card');
const names = (page: Page, group: string) => page.locator(`section[aria-labelledby="ig-group-${group}"] .sys-card h3`).allInnerTexts();
const card = (page: Page, name: string) => cards(page).filter({ has: page.locator('h3', { hasText: new RegExp(`^${name}$`) }) });
async function open(page: Page, width = 1440, height = 900) {
  await page.setViewportSize({ width, height });
  await page.goto('/#/integrations');
  await expect(cards(page).first()).toBeVisible();
}

// The avatar menu can close under a click that lands while the header re-measures after a resize.
async function prefs(page: Page) {
  await expect(async () => {
    if (!(await page.locator('.pop-prefs').isVisible())) await page.locator('#shell .user').click();
    await expect(page.locator('.pop-prefs')).toBeVisible({ timeout: 800 });
  }).toPass({ timeout: 8000 });
}

export function registerIntegrationTests() {
  test('integrations: catalog order, counts, no 9Router card, registry-derived tabs (#145)', async ({ page, baseURL }) => {
    await signIn(page, new URL(baseURL!).origin);
    await open(page);
    expect(await names(page, 'runtime')).toEqual(RUNTIME);
    expect(await names(page, 'models')).toEqual(MODELS);
    expect(await names(page, 'tools')).toEqual(['MCP Server']);
    const all = await cards(page).locator('h3').allInnerTexts();
    expect(new Set(all).size).toBe(all.length);
    expect(all.join('|')).not.toMatch(/9router|openrouter|litellm/i);
    // counters are derived from what is rendered, never from a literal total
    const heads = await page.locator('#ig-results .sys-group-head .count').allInnerTexts();
    expect(heads.map(Number).reduce((a, b) => a + b, 0)).toBe(all.length);
    expect(await page.locator('#ig-group-runtime + .count').innerText()).toBe('5');
    expect(await page.locator('#ig-group-models + .count').innerText()).toBe('3');
    await expect(page.locator('.sys-band .num')).toHaveText(['0', '0', String(all.length)]);

    const registry = await (await page.request.get('/api/v1/agent-adapters')).json();
    const claude = registry.supported.find((a: { kind: string }) => a.kind === 'claude_code');
    expect(claude).toMatchObject({ kind: 'claude_code', transport: 'cli', enabled: false, health: 'unconfigured' });
    expect(registry.configured).toEqual([]);
    // credential protection: the registry never carries secret material
    expect(JSON.stringify(registry)).not.toMatch(/secret|token|api[_-]?key|password|credential|authorization/i);

    // statuses come from the registry: runtimes it reports are "Not configured", providers have no adapter
    await expect(card(page, 'Claude Code')).toContainText('Not configured');
    for (const m of MODELS) await expect(card(page, m)).toContainText('Not configured');
    await expect(card(page, 'Claude Code')).toContainText('Run Crew Member tasks with the Claude Code command-line Engine.');
    await expect(card(page, 'Anthropic-compatible API')).toContainText('configure an endpoint that implements the Anthropic Messages API format.');
    await expect(card(page, 'OpenAI-compatible API')).toContainText('OpenAI API format');

    // search and category filters
    for (const q of ['9router', 'router', 'litellm']) { await page.locator('#ig-search').fill(q); await expect(cards(page)).toHaveCount(0); }
    await page.locator('#ig-search').fill('claude');
    await expect(cards(page)).toHaveCount(1);
    await page.locator('#ig-search').fill('anthropic');
    await expect(cards(page)).toHaveCount(1);
    await page.locator('#ig-search').fill('');
    await page.locator('#field-ig-category').selectOption('runtime');
    await expect(cards(page)).toHaveCount(5);
    await page.locator('#field-ig-category').selectOption('models');
    await expect(cards(page)).toHaveCount(3);
    await page.locator('#field-ig-category').selectOption('');
    // tabs: Available = everything that can be set up now (single-instance kinds only until configured)
    await page.locator('[data-action=igView][data-value=active]').click();
    await expect(cards(page)).toHaveCount(0);
    await page.locator('[data-action=igView][data-value=available]').click();
    await expect(cards(page).locator('h3')).toHaveText(['Hermes Agent', 'OpenCode', 'Codex', 'Claude Code', 'HTTP Agent Adapter', 'Anthropic-compatible API', 'OpenAI-compatible API', 'Custom Provider', 'MCP Server', 'Obsidian Vault', 'GitHub App', 'Telegram', 'Discord', 'Email', 'Webhooks']);
    await page.locator('[data-action=igView]').first().click();
    await expect(cards(page)).toHaveCount(all.length);
  });

  test('integrations: Inspect views for Claude Code and protocol-based providers (#145)', async ({ page, baseURL }) => {
    await signIn(page, new URL(baseURL!).origin);
    await open(page);
    const inspect = (id: string) => page.locator(`[data-action=igInspect][data-value=${id}]`);
    await inspect('claude_code').click();
    await expect(card(page, 'Claude Code')).toContainText(/CLI · coding · review · progress · heartbeat · cancel · checkpoint · resume/);
    await expect(inspect('claude_code')).toHaveAttribute('aria-expanded', 'true');
    await expect(card(page, 'Codex')).not.toContainText('CLI ·');
    await snap(page, 'ig-claude-inspect-1440');
    await inspect('claude_code').click();
    await inspect('anthropic').click();
    const anthropic = card(page, 'Anthropic-compatible API');
    await expect(anthropic).toContainText('Protocol: Anthropic Messages API');
    await expect(anthropic).toContainText('Discovery lists models');
    await expect(anthropic).not.toContainText('OpenAI');
    await snap(page, 'ig-anthropic-inspect-1440');
    await inspect('openai').click();
    await expect(card(page, 'OpenAI-compatible API')).toContainText('Protocol: OpenAI API');
    await expect(card(page, 'Anthropic-compatible API')).not.toContainText('Protocol:');
    await inspect('custom-model').click();
    const custom = card(page, 'Custom Provider');
    await expect(custom).toContainText('Protocol: Manual model configuration');
    await expect(custom).toContainText('Discovery lists models');
    // inspect never exposes configuration forms or inputs that could take credentials
    await expect(page.locator('#ig-results input, #ig-results textarea')).toHaveCount(0);
  });

  test('integrations: responsive layout, themes and Indonesian (#145)', async ({ page, baseURL }) => {
    await signIn(page, new URL(baseURL!).origin);
    for (const [w, h] of [[1440, 900], [1024, 800], [768, 1024], [390, 844], [320, 700]] as const) {
      await open(page, w, h);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${w}px overflow`).toBe(true);
      const boxes = await page.evaluate(() => {
        const rect = (n: string) => { const r = [...document.querySelectorAll('#ig-results .sys-card')].find(c => c.querySelector('h3')?.textContent === n)!.getBoundingClientRect(); return { w: r.width, h: r.height, t: r.top, l: r.left, r: r.right }; };
        return { codex: rect('Codex'), claude: rect('Claude Code'), openai: rect('OpenAI-compatible API'), anthropic: rect('Anthropic-compatible API'), vw: innerWidth };
      });
      expect(Math.abs(boxes.codex.w - boxes.claude.w), `${w}px card width`).toBeLessThan(1);
      expect(Math.abs(boxes.openai.w - boxes.anthropic.w)).toBeLessThan(1);
      if (Math.abs(boxes.codex.t - boxes.claude.t) < 1) expect(Math.abs(boxes.codex.h - boxes.claude.h)).toBeLessThan(1);
      if (Math.abs(boxes.openai.t - boxes.anthropic.t) < 1) expect(Math.abs(boxes.openai.h - boxes.anthropic.h)).toBeLessThan(1);
      expect(boxes.claude.l).toBeGreaterThanOrEqual(0);
      expect(boxes.claude.r).toBeLessThanOrEqual(boxes.vw);
      if (w === 390 || w === 1440) {
        await page.locator('#ig-group-runtime').scrollIntoViewIfNeeded();
        await snap(page, `ig-runtime-${w}`);
        await page.locator('#ig-group-models').scrollIntoViewIfNeeded();
        await snap(page, `ig-providers-${w}`);
      }
    }
    await open(page, 1440, 900);
    for (const theme of ['dark', 'light'] as const) {
      await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
      await page.waitForTimeout(450);
      await page.locator('#ig-group-runtime').scrollIntoViewIfNeeded();
      await snap(page, `ig-runtime-${theme}`);
      expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
    }
    // Indonesian (preferences live in the avatar menu in the compact header)
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(400);
    await page.evaluate(() => window.scrollTo(0, 0));
    await prefs(page);
    await page.locator('.pop-prefs .segments').nth(1).locator('button', { hasText: 'Bahasa Indonesia' }).click();
    await expect(page.locator('#ig-group-runtime')).toHaveText('Engine — Harness Agen');
    await expect(page.locator('#ig-group-models')).toHaveText('Brain — Provider & Model AI');
    await expect(card(page, 'Claude Code')).toContainText('Jalankan tugas Crew Member dengan Engine baris perintah Claude Code.');
    await expect(card(page, 'Anthropic-compatible API')).toContainText('konfigurasikan endpoint dengan format Anthropic Messages API.');
    await page.locator('[data-action=igInspect][data-value=anthropic]').click();
    await expect(card(page, 'Anthropic-compatible API')).toContainText('Protokol: Anthropic Messages API');
    await expect(card(page, 'Anthropic-compatible API')).toContainText('Penemuan hanya menampilkan model');
    await page.keyboard.press('Escape');
    await expect(page.locator('.pop-prefs')).toBeHidden();
    await page.waitForTimeout(450); // colour transitions
    expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
    await page.evaluate(() => window.scrollTo(0, 0));
    await prefs(page);
    await page.locator('.pop-prefs .segments').nth(1).locator('button', { hasText: 'English' }).click();
    await expect(page.locator('#ig-group-runtime')).toHaveText('Engines — Agent Harness');
  });
}
