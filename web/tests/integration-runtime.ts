import { expect, test, type Page } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { project, signIn, snap } from './ui-regressions';
import { settled } from './settle';

// T20 integration lifecycle in the real UI against the real server. The e2e server's private PATH holds one fake
// `codex` CLI; `opencode` and `claude` do not exist there. Registered from foundation.spec.ts.
const card = (page: Page, name: string) => page.locator('#ig-results .sys-card').filter({ has: page.locator('h3', { hasText: new RegExp(`^${name}$`) }) });
const pill = (page: Page, name: string) => card(page, name).locator('.pill');
// Cards are compact: Set up, Inspect, Test, Remove and the switch are always visible.
async function inspect(page: Page, name: string) { return card(page, name); }
// Details and errors live in the Inspect dialog.
async function openInspect(page: Page, name: string) {
  await card(page, name).locator('[data-action=igInspect]').click();
  const d = page.locator('dialog.ig-inspect[open]');
  await expect(d).toBeVisible();
  return d;
}
async function closeInspect(page: Page) { await page.keyboard.press('Escape'); await expect(page.locator('dialog.ig-inspect[open]')).toHaveCount(0); }
// Lifecycle actions need the in-memory CSRF token, which only an interactive sign-in provides.
async function freshLogin(page: Page) {
  await page.context().clearCookies();
  await page.goto('/');
  await page.locator('#auth-login-password').fill(process.env.CREWBIT_E2E_OWNER!);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
}

// Credential-store test values only: they are stored and must never render; they are never sent to any service.
const KEY = 'credential-store-test-0001';
const KEY2 = 'credential-store-test-0002';
function cleanStore() {
  // leave the shared server as found for later scenarios
  execFileSync('python3', ['-c', `
import os,sqlite3
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
db.execute('delete from integrations');db.execute('delete from secret_refs');db.commit()`]);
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
const title = (page: Page) => page.locator('dialog[open] #ig-form-title');

export function registerIntegrationRuntimeTests() {
  test('integrations: GitHub fields follow the mode, unauthenticated stays private-only, and status changes arrive over SSE (T20)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-github-sse');
    await freshLogin(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/#/integrations');
    const c = await inspect(page, 'GitHub App');
    await c.locator('[data-action=igSetup]').click();
    const dlg = page.locator('dialog[open]');
    await expect(dlg.locator('#ig-form-mode')).toHaveValue('supervised');
    await expect(dlg.locator('input[type=password], #ig-form-private-key, #ig-form-app-id')).toHaveCount(0);
    await dlg.locator('#ig-form-mode').selectOption('scoped_token');
    await expect(dlg.locator('#ig-form-token')).toBeVisible();
    await expect(dlg.locator('#ig-form-private-key')).toHaveCount(0);
    await dlg.locator('#ig-form-mode').selectOption('own_app');
    await expect(dlg.locator('#ig-form-app-id, #ig-form-installation-id, #ig-form-private-key')).toHaveCount(3);
    await expect(dlg.locator('#ig-form-token')).toHaveCount(0);
    await expect(dlg.locator('#ig-form-coauthor-opt-in')).not.toBeChecked(); // default off
    await dlg.locator('[data-action=igSave]').click();
    await expect(page.locator('[data-ig-field-error=private_key]')).toBeVisible();
    await page.keyboard.press('Escape');

    // unauthenticated access is only offered for protocols that can run without credentials, and only with the private option
    const o = await inspect(page, 'OpenAI-compatible API');
    await o.locator('[data-action=igSetup]').click();
    await expect(page.locator('#ig-form-allow-unauthenticated')).toBeDisabled();
    await page.locator('#ig-form-allow-local').check();
    await expect(page.locator('#ig-form-allow-unauthenticated')).toBeEnabled();
    await page.keyboard.press('Escape');

    // Anthropic-compatible: a rejected checkbox is explained under that checkbox, focused, values preserved
    const a = await inspect(page, 'Anthropic-compatible API');
    await a.locator('[data-action=igSetup]').click();
    await page.locator('#ig-form-name').fill('Anthropic');
    await page.locator('#ig-form-base-url').fill('https://router.example.com/v1');
    await page.locator('#ig-form-allow-local').check();
    await page.locator('#ig-form-allow-unauthenticated').check();
    await page.locator('#ig-form-secret').fill('not-a-real-key');
    await page.locator('[data-action=igSave]').click();
    await expect(page.locator('[data-ig-form-error]')).toHaveAttribute('data-ig-error-source', 'client');
    await expect(page.locator('[data-ig-field-error=allow_unauthenticated]')).toBeVisible();
    await expect(page.locator('#ig-form-allow-unauthenticated')).toBeFocused();
    await expect(page.locator('#ig-form-base-url')).toHaveValue('https://router.example.com/v1');
    await page.keyboard.press('Escape');
    for (const name of ['Telegram', 'Discord', 'Email', 'Webhooks', 'GitHub App']) {
      const k = await inspect(page, name);
      await k.locator('[data-action=igSetup]').click();
      await expect(page.locator('dialog[open] #ig-form-allow-unauthenticated')).toHaveCount(0);
      await page.keyboard.press('Escape');
    }

    // a change made elsewhere (another session) appears here without reloading or polling
    const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: process.env.CREWBIT_E2E_OWNER! } });
    const headers = { origin, 'X-CSRF-Token': (await login.json()).csrf_token };
    await expect(pill(page, 'OpenCode')).toHaveText(/Not configured/);
    expect((await page.request.post('/api/v1/integrations', { headers, data: { kind: 'open_code' } })).status()).toBe(201);
    await expect(pill(page, 'OpenCode')).toHaveText(/Disabled/, { timeout: 5000 });
    cleanStore();
  });

  test('integrations: setup dialog stays inside the viewport at desktop, tablet and phone widths in both themes and languages (T20)', async ({ page, baseURL }) => {
    test.setTimeout(240_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-dialog-layout');
    await freshLogin(page);
    try {
      for (const locale of ['en', 'id'] as const) {
        await page.goto('/#/integrations');
        await setLocale(page, locale);
        for (const [width, height] of [[1440, 900], [768, 1024], [390, 780]] as [number, number][]) {
          await page.setViewportSize({ width, height });
          for (const theme of ['dark', 'light']) {
            await page.evaluate((t) => document.documentElement.setAttribute('data-theme', t), theme);
            await page.goto('/#/integrations');
            const c = await inspect(page, 'Email'); // the longest form: selects, many fields, hints
            await c.locator('[data-action=igSetup]').click();
            const dlg = page.locator('dialog[open]');
            await expect(dlg.locator('#ig-form-title')).toHaveText(locale === 'en' ? 'Set up Email' : 'Siapkan Email');
            // every visible text block follows the locale (the intro used to keep the previous language)
            await expect(dlg.locator('.dialog-body > div > p.muted').first()).toContainText(locale === 'en' ? 'Outgoing mail' : 'Surel keluar');
            await expect(dlg.locator('label[for=ig-form-host]')).toContainText(locale === 'en' ? 'SMTP host' : 'Host SMTP');
            await settled(page);
            const g = await dlg.evaluate((d) => {
              const r = (e: Element) => e.getBoundingClientRect();
              const box = r(d), head = r(d.querySelector('.dialog-head')!), x = r(d.querySelector('.dialog-close')!);
              const fields = [...d.querySelectorAll('.od-field input, .od-field select, .od-field textarea')].map((e) => r(e));
              const body = d.querySelector('.dialog-body') as HTMLElement;
              return {
                box, head, x, vw: window.innerWidth, vh: window.innerHeight,
                pageOverflow: document.documentElement.scrollWidth > window.innerWidth + 1,
                bodyOverflow: body.scrollWidth > body.clientWidth + 1,
                fieldsOutside: fields.filter((f) => f.left < box.left - 1 || f.right > box.right + 1).length,
                fieldCount: fields.length,
              };
            });
            const tag = `${locale}/${width}/${theme}`;
            expect(g.fieldCount, tag).toBeGreaterThanOrEqual(8);
            expect(g.box.left, tag).toBeGreaterThanOrEqual(-1);
            expect(g.box.right, tag).toBeLessThanOrEqual(g.vw + 1);
            expect(g.box.bottom, tag).toBeLessThanOrEqual(g.vh + 1);
            expect(g.pageOverflow, tag).toBe(false);
            expect(g.bodyOverflow, tag).toBe(false);
            expect(g.fieldsOutside, tag).toBe(0);
            expect(g.x.right, tag).toBeLessThanOrEqual(g.head.right - 4); // close button stays top-right inside the header
            expect(g.x.right, tag).toBeGreaterThan(g.head.right - 40);
            await snap(page, `integration-dialog-${locale}-${width}-${theme}`);
            await page.keyboard.press('Escape');
            await expect(page.locator('dialog[open]')).toHaveCount(0);
          }
        }
      }
    } finally {
      await setLocale(page, 'en');
      await page.evaluate(() => document.documentElement.removeAttribute('data-theme'));
      cleanStore();
    }
  });

  test('integrations: runtimes that are not installed are reported honestly, never connected (T20)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-runtime');
    await freshLogin(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/#/integrations');
    await expect(page.locator('[data-action=igCatalog]')).toBeEnabled();
    await expect(pill(page, 'Codex')).toHaveText(/Not configured/);
    await expect(pill(page, 'Local Markdown')).toHaveText(/Built in/);

    // the e2e host has no runtime CLI: configuring one works, connecting reports the real absence
    for (const name of ['Codex', 'OpenCode', 'Claude Code']) {
      const c = await inspect(page, name);
      await c.locator('[data-action=igSetup]').click();
      await expect(title(page)).toHaveText(`Set up ${name}`);
      await expect(page.locator('dialog[open] input[type=password]')).toHaveCount(0); // a CLI uses its own login, no key
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await expect(pill(page, name)).toHaveText(/Disabled/); // saved, not yet switched on
      await c.locator('[data-action=igToggle]').click();
      await expect(pill(page, name)).toHaveText(/Needs attention/);
      await expect(c.locator('[data-integration-status]')).toHaveText(/Connection failed|Authentication failed/);
      const d = await openInspect(page, name);
      await expect(d.locator('[data-integration-error=BINARY_NOT_FOUND]')).toContainText('not found');
      await expect(d.locator('[data-action=igVerify]')).toHaveCount(0); // execution can only be checked on a verified runtime
      await closeInspect(page);
    }
    await snap(page, 'integrations-runtime-states');
    const c = await inspect(page, 'Codex');
    await expect(c.locator('[data-action=igToggle]')).toHaveAttribute('aria-checked', 'true');
    await c.locator('[data-action=igToggle]').click();
    await expect(c.locator('[data-action=igToggle]')).toHaveAttribute('aria-checked', 'false');
    await expect(pill(page, 'Codex')).toHaveText(/Disabled/);
    await page.reload();
    await expect(pill(page, 'Codex')).toHaveText(/Disabled/);
    await expect(pill(page, 'OpenCode')).toHaveText(/Needs attention/);
    cleanStore();
  });

  test('integrations: a real Obsidian vault is connected, synced and searched from the UI; unavailable vaults raise an alert (T20)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-vault');
    // A real directory with real Markdown files on the machine that runs the server (this one).
    const vault = mkdtempSync(join(tmpdir(), 'crewbit-e2e-vault-'));
    mkdirSync(join(vault, '.obsidian'));
    writeFileSync(join(vault, 'plan.md'), '# Launch plan\nZebrafish rollout checklist');
    writeFileSync(join(vault, 'other.md'), '# Other\nnothing relevant');
    await freshLogin(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/#/integrations');
    const c = await inspect(page, 'Obsidian Vault');
    await c.locator('[data-action=igSetup]').click();
    await page.locator('#ig-form-path').fill(vault);
    await page.locator('[data-action=igSave]').click();
    await expect(page.locator('dialog[open]')).toHaveCount(0);
    await c.locator('[data-action=igToggle]').click();
    await expect(pill(page, 'Obsidian Vault')).toHaveText(/Connected/);
    const d = await openInspect(page, 'Obsidian Vault');
    await d.locator('[data-action=igVaultSync]').click();
    await expect(d.locator('[data-integration-result]')).toContainText('Synced 2 notes: 2 new');
    await d.locator('[data-field=igVaultQuery]').fill('zebrafish');
    await d.locator('[data-action=igVaultSearch]').click();
    await expect(d.locator('[data-integration-result]')).toContainText('Launch plan (plan.md)');
    await expect(d.locator('[data-integration-result]')).not.toContainText('Other');
    await snap(page, 'integrations-vault');
    await closeInspect(page);
    // The vault disappears: the real probe fails, and an alert is raised (no credential, no external send).
    rmSync(vault, { recursive: true, force: true });
    await c.locator('[data-action=igTest]').click();
    await expect(pill(page, 'Obsidian Vault')).toHaveText(/Needs attention|Connection failed/);
    await page.reload();
    await expect(page.locator('[data-alerts] [data-alert="integration.unavailable"]')).toContainText('unavailable');
    await snap(page, 'ig-alert-banner');
    await expect(page.locator('[data-alerts] [data-alert-meta]').first()).toContainText(/last/);
    await page.locator('[data-action=igAlertsRead]').click();
    await expect(page.locator('[data-alerts]')).toHaveCount(0);
    cleanStore();
  });

  test('integrations: global setup chooses first, then opens the dedicated form; stale values never carry over (T20)', async ({ page, baseURL }) => {
    test.setTimeout(90_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-chooser');
    await freshLogin(page);
    await page.goto('/#/integrations');
    await page.locator('[data-action=igCatalog]').click();
    await expect(page.locator('dialog[open] #ig-choose-title')).toHaveText('Set up integration');
    await expect(page.locator('dialog[open] [data-action=igChoose]')).toHaveCount(15);
    await page.locator('dialog[open] [data-action=igChoose][data-value=webhooks]').click();
    await expect(title(page)).toHaveText('Set up Webhooks');
    await expect(page.locator('dialog[open] select')).toHaveCount(0);
    await settled(page);
    await snap(page, 'integrations-form-webhooks');
    await page.locator('#ig-form-name').fill('Leaky name');
    await page.locator('#ig-form-url').fill('http://127.0.0.1:1/hook');
    await page.keyboard.press('Escape');
    // another integration starts clean; Obsidian has a path and access, no endpoint and no key
    await page.locator('[data-action=igCatalog]').click();
    await page.locator('dialog[open] [data-action=igChoose][data-value=obsidian]').click();
    await expect(title(page)).toHaveText('Set up Obsidian Vault');
    await expect(page.locator('#ig-form-name, #ig-form-url, #ig-form-secret')).toHaveCount(0);
    await expect(page.locator('#ig-form-path')).toHaveValue('');
    await page.keyboard.press('Escape');
    await page.locator('[data-action=igCatalog]').click();
    await page.locator('dialog[open] [data-action=igChoose][data-value=webhooks]').click();
    await expect(page.locator('#ig-form-name')).toHaveValue('');
    await expect(page.locator('#ig-form-url')).toHaveValue('');
  });

  test('integrations: required credentials, client-side validation and write-only provider keys (T20)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    try {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      await project(page, origin, `ig-provider-${crypto.randomUUID().slice(0, 8)}`); // unique, so the test can repeat on one server (#219)
      await freshLogin(page);
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/integrations');
      const posts: string[] = [];
      page.on('request', (r) => { if (r.method() === 'POST' && r.url().includes('/api/v1/integrations')) posts.push(r.url()); });

      const c = await inspect(page, 'OpenAI-compatible API');
      await c.locator('[data-action=igSetup]').click();
      await expect(title(page)).toHaveText('Set up OpenAI-compatible API');
      // the URL is empty (the example is helper text, not a value) and the credential is marked required
      await expect(page.locator('#ig-form-base-url')).toHaveValue('');
      await expect(page.locator('label[for=ig-form-secret] .req')).toBeVisible();
      await page.locator('#ig-form-name').fill('Local gateway');
      await page.locator('#ig-form-secret').fill('   ');
      await settled(page);
      await snap(page, 'integrations-form-openai');
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('[data-ig-field-error=base_url]')).toHaveText('This field is required.');
      await expect(page.locator('[data-ig-field-error=secret]')).toBeVisible();
      expect(posts).toEqual([]);
      await expect(page.locator('#ig-form-secret')).toHaveAttribute('type', 'password');
      await page.locator('[data-action=igReveal]').click();
      await expect(page.locator('#ig-form-secret')).toHaveAttribute('type', 'text');
      await page.locator('[data-action=igReveal]').click();
      await page.locator('#ig-form-base-url').fill('http://127.0.0.1:1/v1');
      await page.locator('#ig-form-secret').fill(KEY);
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await expect(c.locator('[data-integration-instance]')).toHaveCount(1);
      await expect(c).not.toContainText('credential stored'); // credential metadata lives only in Inspect → Configuration
      await expect(page.locator('body')).not.toContainText(KEY);
      await expect(pill(page, 'OpenAI-compatible API')).toHaveText(/Disabled/);
      // a local endpoint is refused until explicitly allowed
      await c.locator('[data-action=igToggle]').click();
      await expect(pill(page, 'OpenAI-compatible API')).toHaveText(/Needs attention/);
      let d = await openInspect(page, 'OpenAI-compatible API');
      await expect(d.locator('[data-integration-error=LOCAL_ENDPOINT_NOT_ALLOWED]')).toBeVisible();

      // configuration and credential replacement live in Inspect, never on the card
      await d.locator('[data-action=igEdit]').click();
      await expect(title(page)).toHaveText('Edit OpenAI-compatible API');
      await expect(page.locator('#ig-form-secret')).toHaveValue('');
      await page.locator('#ig-form-allow-local').check();
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog#ig-form[open], dialog[open]:has(#ig-form-title)')).toHaveCount(0);
      // The saved configuration has no backend cooldown, so the card must show none at once (#219). Deliberately a one-shot
      // read, not a retrying assertion: the defect was a phantom "Test (1)" that disabled the button for up to a second.
      expect(await c.locator('[data-integration-cooldown]').count()).toBe(0);
      await closeInspect(page);
      await c.locator('[data-action=igTest]').click();
      // a real refused connection: never "Connected", never authenticated
      await expect(c.locator('[data-integration-test=fail]')).toBeVisible();
      await expect(pill(page, 'OpenAI-compatible API')).not.toHaveText(/Connected/);
      d = await openInspect(page, 'OpenAI-compatible API');
      await expect(d.locator('[data-integration-error=ENDPOINT_UNREACHABLE]')).toBeVisible();

      // rotate through the form: the credential is replaced, still write-only
      await d.locator('[data-action=igEdit]').click();
      await page.locator('#ig-form-secret').fill(KEY2);
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog[open]:has(#ig-form-title)')).toHaveCount(0);
      await closeInspect(page);
      await expect(c).not.toContainText(KEY2);
      // the failed Test mark is invalidated by the configuration change
      await expect(c.locator('[data-integration-test]')).toHaveCount(0);
      const raw = await page.evaluate(async () => (await fetch('/api/v1/integrations')).text());
      expect(raw).not.toContain(KEY);
      expect(raw).not.toContain(KEY2);

      // card controls are limited to switch, Test, Remove, Set up and Inspect
      for (const gone of ['igConnect', 'igDisable', 'igReconnect', 'igDropSecret', 'igDelete', 'igEdit']) await expect(c.locator(`[data-action=${gone}]`)).toHaveCount(0);
      await c.locator('[data-action=igRemove]').click();
      await page.locator('dialog.confirm-dialog[open] [data-action=confirmCancel]').click();
      await expect(c.locator('[data-integration-instance]')).toHaveCount(1); // cancelled: nothing removed
      await c.locator('[data-action=igRemove]').click();
      await page.locator('dialog.confirm-dialog[open] [data-action=confirmOk]').click();
      await expect(c.locator('[data-integration-instance]')).toHaveCount(0);
      await expect(pill(page, 'OpenAI-compatible API')).toHaveText(/Not configured/);
    } finally {
      cleanStore();
    }
  });

  test('integrations: card footers stay anchored, Set up left / Inspect right, equal heights per row in every state (UAT-01)', async ({ page, baseURL }) => {
    test.setTimeout(180_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-card-footer');
    const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: process.env.CREWBIT_E2E_OWNER! } });
    const headers = { origin, 'X-CSRF-Token': (await login.json()).csrf_token };
    try {
      // a failed (binary missing), a configured-but-disabled and many unconfigured cards in one grid
      for (const kind of ['open_code', 'codex']) expect((await page.request.post('/api/v1/integrations', { headers, data: { kind } })).status()).toBe(201);
      await freshLogin(page);
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/integrations');
      await expect(page.locator('[data-action=igToggle]').first()).toBeVisible();
      await page.locator('[data-action=igToggle]').first().click();
      await expect(page.locator('[data-integration-aggregate]', { hasText: 'Disabled' })).toHaveCount(1);
      for (const [w, h] of [[1440, 900], [768, 1024], [390, 844]] as const) {
        for (const theme of ['dark', 'light']) {
          await page.setViewportSize({ width: w, height: h });
          await page.evaluate((t) => document.documentElement.setAttribute('data-theme', t), theme);
          await page.goto('/#/integrations');
          await expect(page.locator('#ig-results .ig-card').first()).toBeVisible();
          await page.locator('#ig-group-runtime').scrollIntoViewIfNeeded();
          await snap(page, `ig-footer-${w}-${theme}`);
          const g = await page.evaluate(() => [...document.querySelectorAll('#ig-results .ig-card')].map((c) => {
            const r = c.getBoundingClientRect(), f = c.querySelector('footer')!.getBoundingClientRect();
            const set = c.querySelector('[data-action=igSetup]')?.getBoundingClientRect(), ins = c.querySelector('[data-action=igInspect]')!.getBoundingClientRect();
            return { top: Math.round(r.top), height: r.height, bottom: r.bottom, footBottom: f.bottom, setLeft: set?.left ?? null, setRight: set?.right ?? null, insLeft: ins.left, insRight: ins.right, left: r.left, right: r.right };
          }));
          const tag = `${w}/${theme}`;
          const rows = new Map<number, typeof g>();
          for (const c of g) rows.set(c.top, [...(rows.get(c.top) ?? []), c]);
          for (const row of rows.values()) for (const c of row) {
            expect(Math.abs(row[0]!.height - c.height), `${tag} equal row height`).toBeLessThan(1);
            expect(Math.abs(row[0]!.footBottom - c.footBottom), `${tag} footer bottoms equal`).toBeLessThan(1);
          }
          for (const c of g) {
            expect(c.bottom - c.footBottom, `${tag} footer anchored to bottom`).toBeLessThan(24);
            expect(c.insRight, `${tag} Inspect right`).toBeGreaterThan(c.right - 24);
            if (c.setLeft !== null) { expect(c.setLeft, `${tag} Set up left`).toBeLessThan(c.left + 24); expect(c.setRight!).toBeLessThan(c.insLeft); }
          }
        }
      }
    } finally {
      await page.evaluate(() => document.documentElement.removeAttribute('data-theme'));
      cleanStore();
    }
  });

  test('integrations: the retry cooldown is a live per-instance countdown that survives Inspect and reload, and never retries by itself', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-cooldown');
    const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: process.env.CREWBIT_E2E_OWNER! } });
    const headers = { origin, 'X-CSRF-Token': (await login.json()).csrf_token };
    try {
      const ids: string[] = [];
      for (const name of ['Alpha', 'Beta']) {
        const r = await page.request.post('/api/v1/integrations', { headers, data: { kind: 'openai', name, config: { base_url: 'http://127.0.0.1:1/v1', allow_local: true }, secret: KEY } });
        expect(r.status()).toBe(201);
        ids.push((await r.json()).id);
      }
      await freshLogin(page);
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/integrations');
      const posts: string[] = [];
      page.on('request', (r) => { if (r.method() === 'POST' && /\/integrations\/[^/]+\/(test|connect|reconnect)/.test(r.url())) posts.push(r.url()); });
      const test = (id: string) => page.locator(`[data-action=igTest][data-value="${id}"]`);
      const left = async (id: string) => Number(/\((\d+)\)/.exec(await test(id).innerText())?.[1] ?? '0');

      await page.locator(`[data-action=igToggle][data-value="${ids[0]}"]`).click();
      // the second consecutive failure doubles the backoff (5 s -> 10 s), a window long enough to observe
      await expect(test(ids[0]!)).toBeDisabled();
      await expect(test(ids[0]!)).toBeEnabled({ timeout: 15_000 });
      await test(ids[0]!).click();
      await expect(test(ids[0]!)).toBeDisabled();
      await expect(test(ids[0]!)).toContainText(/Test \(\d+\)/);
      posts.length = 0;
      const first = await left(ids[0]!);
      expect(first).toBeGreaterThan(0);
      // it ticks once a second without any request or refresh
      await expect.poll(() => left(ids[0]!), { timeout: 4000 }).toBeLessThan(first);
      // Inspect shows the same live deadline; closing and reopening does not restart it
      await page.locator('[data-action=igInspect][data-value=openai]').click();
      const retry = page.locator('dialog.ig-inspect[open] [data-integration-retry]');
      await expect(retry).toContainText(/Retry available in \d+s/);
      const shown = Number(/(\d+)s/.exec(await retry.innerText())?.[1]);
      expect(shown).toBeLessThanOrEqual(first);
      await closeInspect(page);
      const afterClose = await left(ids[0]!);
      expect(afterClose).toBeLessThanOrEqual(first);
      // a reload re-reads the persisted deadline instead of restarting it
      await page.reload();
      await expect(test(ids[0]!)).toBeDisabled();
      expect(await left(ids[0]!)).toBeLessThanOrEqual(afterClose);
      // a second instance has its own deadline
      await expect(test(ids[1]!)).not.toContainText(/\(\d+\)/);
      // expiry enables Test again and says ready; nothing retried on its own
      await expect(test(ids[0]!)).toBeEnabled({ timeout: 20_000 });
      await expect(test(ids[0]!)).not.toContainText(/\(\d+\)/);
      await page.locator('[data-action=igInspect][data-value=openai]').click();
      await expect(page.locator('dialog.ig-inspect[open] [data-integration-retry]')).toContainText('Ready to retry');
      await closeInspect(page);
      expect(posts).toEqual([]);
    } finally {
      cleanStore();
    }
  });

  test('integrations: Test on one instance locks, contacts and updates only that instance (isolation)', async ({ page, baseURL }) => {
    test.setTimeout(90_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, `ig-isolation-${crypto.randomUUID().slice(0, 8)}`);
    const hits: Record<string, string[]> = { A: [], B: [], C: [] };
    const provider = (tag: string, delay: number) => createServer((req, res) => {
      hits[tag]!.push(`${req.method} ${req.url}`);
      setTimeout(() => { res.setHeader('content-type', 'application/json'); res.end(JSON.stringify({ data: [{ id: `${tag}-model` }] })); }, delay);
    });
    const servers = [provider('A', 1200), provider('B', 0), provider('C', 0)];
    const ports = await Promise.all(servers.map((s) => new Promise<number>((ok) => s.listen(0, '127.0.0.1', () => ok((s.address() as { port: number }).port)))));
    const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: process.env.CREWBIT_E2E_OWNER! } });
    const headers = { origin, 'X-CSRF-Token': (await login.json()).csrf_token };
    try {
      const ids: string[] = [];
      for (const [i, [name, kind]] of ([['Alpha', 'openai'], ['Beta', 'openai'], ['Gamma', 'anthropic']] as const).entries()) {
        const r = await page.request.post('/api/v1/integrations', { headers, data: { kind, name, config: { base_url: `http://127.0.0.1:${ports[i]}/v1`, allow_local: true }, secret: KEY } });
        expect(r.status()).toBe(201);
        ids.push((await r.json()).id);
      }
      await freshLogin(page);
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/integrations');
      const sw = (id: string) => page.locator(`[data-action=igToggle][data-value="${id}"]`);
      const test = (id: string) => page.locator(`[data-action=igTest][data-value="${id}"]`);
      // Each switch also causes an event-driven re-read of that instance (debounced). Wait for it here, so that setup
      // traffic cannot land inside the request window asserted below (#219).
      for (const id of ids) {
        const reread = page.waitForResponse((r) => r.request().method() === 'GET' && new URL(r.url()).pathname === `/api/v1/integrations/${id}`);
        await sw(id).click();
        await reread;
        await expect(test(id)).toBeEnabled();
      }
      const reqs: string[] = [];
      page.on('request', (r) => { if (r.url().includes('/api/v1/integrations')) reqs.push(`${r.method()} ${new URL(r.url()).pathname}`); });
      for (const t of Object.values(hits)) t.length = 0;
      const before = await Promise.all(ids.map((id) => page.request.get(`/api/v1/integrations/${id}`, { headers }).then((r) => r.json())));
      reqs.length = 0;

      await test(ids[0]!).click();
      await expect(test(ids[0]!)).toContainText('Testing...');
      await expect(test(ids[0]!)).toBeDisabled();
      const row = (id: string) => page.locator(`[data-integration-instance="${id}"] .ig-line`);
      await expect(row(ids[0]!)).toHaveText(/^Alpha · Connecting\.\.\.$/); // no credential metadata in the status row
      for (const [k, name] of [[1, 'Beta'], [2, 'Gamma']] as const) await expect(row(ids[k]!)).toHaveText(`${name} · Connected`);
      // unrelated instances and global controls stay fully usable while A runs
      for (const id of ids.slice(1)) { await expect(test(id)).toBeEnabled(); await expect(test(id)).not.toContainText('Testing'); await expect(sw(id)).toBeEnabled(); }
      await expect(page.locator('[data-action=igSetup]').first()).toBeEnabled();
      await expect(test(ids[0]!)).toBeEnabled({ timeout: 15_000 });
      await expect(test(ids[0]!)).not.toContainText('Testing');
      await page.waitForTimeout(600); // negative observation: dwell so a stray request would show up before the exactly-one-request assertions

      // exactly one test request; reads are limited to that one instance; nothing else was probed
      expect(reqs.filter((r) => r.startsWith('POST'))).toEqual([`POST /api/v1/integrations/${ids[0]}/test`]);
      expect(reqs.filter((r) => r.startsWith('GET') && r !== `GET /api/v1/integrations/${ids[0]}`)).toEqual([]);
      expect(hits.A!.length).toBeGreaterThan(0);
      expect(hits.B).toEqual([]);
      expect(hits.C).toEqual([]);
      const after = await Promise.all(ids.map((id) => page.request.get(`/api/v1/integrations/${id}`, { headers }).then((r) => r.json())));
      expect(after[1]).toEqual(before[1]);
      expect(after[2]).toEqual(before[2]);
      expect(after[0].last_probe_at).toBeGreaterThan(before[0].last_probe_at);
      expect(JSON.stringify([reqs, hits])).not.toContain(KEY);
    } finally {
      servers.forEach((s) => s.close());
      cleanStore();
    }
  });

  test('integrations: Verify inference uses the Crewbit confirmation modal, reports real outcomes and keeps connection state (no native dialogs)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-infer-ui');
    // A real loopback HTTP provider (not an external service): models, then scripted completions. The first
    // completion exhausts a reasoning model's budget; the later one answers.
    const sent: string[] = [];
    let n = 0;
    const server = createServer((req, res) => {
      let body = '';
      req.on('data', (c) => { body += c; });
      req.on('end', () => {
        res.setHeader('Content-Type', 'application/json');
        if (req.method === 'GET') { res.end(JSON.stringify({ data: [{ id: 'reasoner-1' }, { id: 'plain-1' }] })); return; }
        sent.push(body);
        n += 1;
        setTimeout(() => res.end(JSON.stringify(n === 1
          ? { model: 'reasoner-1', choices: [{ message: { content: null, reasoning_content: 'private' }, finish_reason: 'length' }], usage: { prompt_tokens: 9, completion_tokens: 512, completion_tokens_details: { reasoning_tokens: 512 } } }
          : { model: 'plain-1', choices: [{ message: { content: 'OK' }, finish_reason: 'stop' }], usage: { prompt_tokens: 9, completion_tokens: 2 } })), 700);
      });
    });
    await new Promise<void>((r) => server.listen(0, '127.0.0.1', r));
    const port = (server.address() as { port: number }).port;
    const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: process.env.CREWBIT_E2E_OWNER! } });
    const headers = { origin, 'X-CSRF-Token': (await login.json()).csrf_token };
    const created = await page.request.post('/api/v1/integrations', { headers, data: { kind: 'openai', name: 'Local provider', config: { base_url: `http://127.0.0.1:${port}/v1`, allow_local: true }, secret: KEY } });
    expect(created.status()).toBe(201);
    const id = (await created.json()).id as string;
    try {
      const native: string[] = [];
      await freshLogin(page);
      page.on('dialog', (d) => { native.push(d.message()); void d.dismiss(); });
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/integrations');
      await page.locator(`[data-action=igToggle][data-value="${id}"]`).click();
      await expect(pill(page, 'OpenAI-compatible API')).toHaveText(/Connected/);
      const d = await openInspect(page, 'OpenAI-compatible API');
      // Inspect: grouped, counts instead of lists, diagnostics collapsed
      await expect(d.locator('h3.ig-sec')).toHaveText(['Configuration', 'Verification', 'Models']);
      await expect(d.locator('[data-integration-models]')).toHaveText('2 models discovered');
      await expect(d.locator('details[data-integration-diagnostics]')).not.toHaveAttribute('open', '');
      // No default model is configured: nothing may be verified until a model is chosen explicitly
      await expect(d.locator('[data-action=igInfer]')).toBeDisabled();
      await expect(d.locator('[data-integration-pick-model]')).toBeVisible();
      await expect(d.locator('[data-field=igModel] option').first()).toHaveText('Select a model');
      await d.locator('[data-field=igModel]').selectOption('reasoner-1');
      await expect(d.locator('[data-action=igInfer]')).toBeEnabled();

      // Cancel sends nothing
      await d.locator('[data-action=igInfer]').click();
      const modal = page.locator('dialog.confirm-dialog[open]');
      await expect(modal).toContainText('may consume API credits');
      await expect(modal.locator('[data-confirm-row=Provider]')).toHaveText('Local provider');
      await expect(modal.locator('[data-confirm-row=Model]')).toHaveText('reasoner-1');
      await expect(modal.locator('[data-confirm-row=Protocol]')).toContainText('OpenAI');
      await snap(page, 'ig-confirm-infer');
      await modal.locator('[data-action=confirmCancel]').click();
      await expect(modal).toHaveCount(0);
      expect(sent).toEqual([]);

      // Confirm: loading state, no duplicate submission, then a specific failure that keeps the connection
      await d.locator('[data-action=igInfer]').click();
      await modal.locator('[data-action=confirmOk]').click();
      await expect(d.locator('[data-action=igInfer]')).toContainText('Verifying...');
      await expect(d.locator('[data-action=igInfer]')).toBeDisabled();
      await expect(d.locator('[data-integration-error=INFERENCE_OUTPUT_LIMIT_REACHED]')).toBeVisible();
      expect(sent).toHaveLength(1);
      const body = JSON.parse(sent[0]!);
      expect(body).toMatchObject({ model: 'reasoner-1', max_tokens: 512 });
      expect(body.messages[0].content).toBe('Reply with exactly OK.');
      await expect(d.locator('[data-integration-status=connected]')).toBeVisible();
      await expect(d.locator('[data-integration-inference-state=unverified]')).toBeVisible();
      await expect(d.locator('[data-action=igInfer]')).toBeDisabled(); // backend cooldown applies
      await expect(d.locator('[data-action=igInfer]')).toContainText(/\(\d+\)/);
      await d.locator('details[data-integration-diagnostics] summary').click();
      await expect(d.locator('details[data-integration-diagnostics]')).toContainText('length');
      await expect(d.locator('details[data-integration-diagnostics]')).not.toContainText('private');
      await snap(page, 'ig-infer-failed');

      // After the cooldown, another model verifies for real and only that model is marked verified
      await expect(d.locator('[data-action=igInfer]')).toBeEnabled({ timeout: 20_000 });
      await d.locator('[data-field=igModel]').selectOption('plain-1');
      await d.locator('[data-action=igInfer]').click();
      await modal.locator('[data-action=confirmOk]').click();
      await expect(d.locator('[data-integration-inference]')).toContainText('Inference verified');
      await expect(d.locator('[data-integration-inference]')).toContainText('plain-1');
      await expect(d.locator('[data-integration-inference]')).toContainText('OK');
      await expect(d.locator('[data-integration-inference-state=verified]')).toContainText('plain-1');
      await snap(page, 'ig-infer-verified');
      expect(native).toEqual([]);
      expect(sent).toHaveLength(2);
      await closeInspect(page);

      // Remove also uses the modal
      await card(page, 'OpenAI-compatible API').locator('[data-action=igRemove]').click();
      await expect(modal).toContainText('Nothing external is deleted');
      await modal.locator('[data-action=confirmOk]').click();
      await expect(card(page, 'OpenAI-compatible API').locator('[data-integration-instance]')).toHaveCount(0);
      expect(native).toEqual([]);
    } finally {
      server.close();
      cleanStore();
    }
  });
}
