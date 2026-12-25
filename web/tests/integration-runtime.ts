import { expect, test, type Page } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { createServer, type Server } from 'node:http';
import { project, signIn, snap } from './ui-regressions';

// T20 integration lifecycle in the real UI against the real server. The e2e server's private PATH holds one fake
// `codex` CLI; `opencode` and `claude` do not exist there. Registered from foundation.spec.ts.
const card = (page: Page, name: string) => page.locator('#ig-results .sys-card').filter({ has: page.locator('h3', { hasText: new RegExp(`^${name}$`) }) });
const pill = (page: Page, name: string) => card(page, name).locator('.pill');
async function inspect(page: Page, name: string) {
  const c = card(page, name);
  if ((await c.locator('[data-action=igInspect]').getAttribute('aria-expanded')) !== 'true') await c.locator('[data-action=igInspect]').click();
  return c;
}
// Lifecycle actions need the in-memory CSRF token, which only an interactive sign-in provides.
async function freshLogin(page: Page) {
  await page.context().clearCookies();
  await page.goto('/');
  await page.locator('#auth-login-password').fill(process.env.CREWBIT_E2E_OWNER!);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
}

const KEY = 'sk-e2e-never-render-0001';
const KEY2 = 'sk-e2e-never-render-0002';
function cleanStore() {
  // leave the shared server as found for later scenarios
  execFileSync('python3', ['-c', `
import os,sqlite3
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
db.execute('delete from integrations');db.execute('delete from secret_refs');db.commit()`]);
}
// One mock server for the LLM provider (OpenAI format) and the Hermes API server surface.
async function mockProvider(accept: string[]) {
  const seen: { method: string; url: string }[] = [];
  const server: Server = createServer((req, res) => {
    seen.push({ method: req.method ?? '', url: req.url ?? '' });
    const authed = accept.includes(String(req.headers.authorization));
    const json = (status: number, body: unknown) => {
      res.writeHead(status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(body));
    };
    if (req.url === '/health') return json(200, { status: 'ok' });
    if (!authed) return json(401, { error: 'no' });
    if (req.url === '/v1/models') return json(200, { data: [{ id: 'e2e-model-a' }, { id: 'e2e-model-b' }] });
    if (req.url === '/v1/capabilities') return json(200, { features: ['runs'] });
    if (req.url === '/v1/runs' && req.method === 'POST') return json(202, { run_id: 'run_e2e', status: 'started' });
    if (req.url === '/v1/runs/run_e2e') return json(200, { status: 'completed', output: 'CREWBIT_SMOKE_OK' });
    return json(404, {});
  });
  await new Promise<void>((resolve) => server.listen(18091, '127.0.0.1', resolve));
  return { seen, close: () => new Promise<void>((resolve) => server.close(() => resolve())) };
}
const title = (page: Page) => page.locator('dialog[open] #ig-form-title');

export function registerIntegrationRuntimeTests() {
  test('integrations: runtime states are honest, forms are integration-specific and unsupported kinds say why (T20)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-runtime');
    await freshLogin(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/#/integrations');
    await expect(page.locator('.sys-deck')).not.toContainText(/unavailable/i);
    await expect(page.locator('[data-action=igCatalog]')).toBeEnabled();
    await expect(pill(page, 'Codex')).toHaveText(/Not configured/);
    await expect(pill(page, 'Local Markdown')).toHaveText(/Built in/);

    // a card opens its own dialog: named header, no integration dropdown, no API key for a local CLI
    let c = await inspect(page, 'Codex');
    await c.locator('[data-action=igSetup]').click();
    await expect(title(page)).toHaveText('Set up Codex');
    await expect(page.locator('dialog[open] [data-ig-form-logo]')).toBeVisible();
    await expect(page.locator('dialog[open] #ig-form-kind, dialog[open] select')).toHaveCount(0);
    await expect(page.locator('dialog[open] input[type=password]')).toHaveCount(0);
    await page.locator('[data-action=igSave]').click();
    await expect(page.locator('dialog[open]')).toHaveCount(0);
    await expect(pill(page, 'Codex')).toHaveText(/Configured/);
    await c.locator('[data-action=igConnect]').click();
    // installed and signed in with the CLI's own session, but never execution-ready from a probe
    await expect(pill(page, 'Codex')).toHaveText(/Healthy/);
    await expect(c.locator('[data-integration-state=connected]')).toContainText('codex-cli 9.9.9');
    await expect(c.locator('[data-integration-tiers]')).toContainText('authentication: verified');
    await expect(c.locator('[data-integration-tiers]')).toContainText('execution ready: false');
    // an owner-confirmed smoke task is the only way to "Execution ready"
    page.once('dialog', (d) => void d.accept());
    await c.locator('[data-action=igVerify]').click();
    await expect(pill(page, 'Codex')).toHaveText(/Execution ready/);

    c = await inspect(page, 'OpenCode');
    await c.locator('[data-action=igSetup]').click();
    await page.locator('[data-action=igSave]').click();
    await c.locator('[data-action=igConnect]').click();
    await expect(pill(page, 'OpenCode')).toHaveText(/Detected/);
    await expect(c.locator('[data-integration-state=detected]')).toContainText('Authentication');

    c = await inspect(page, 'Claude Code');
    await c.locator('[data-action=igSetup]').click();
    await page.locator('[data-action=igSave]').click();
    await c.locator('[data-action=igConnect]').click();
    await expect(pill(page, 'Claude Code')).toHaveText(/Needs attention/);
    await expect(c.locator('[data-integration-error=AUTH_REQUIRED]')).toContainText('signed in');
    await snap(page, 'integrations-runtime-states');

    // unsupported kinds: reason shown, no way to set up
    const tg = await inspect(page, 'Telegram');
    await expect(tg.locator('[data-integration-unsupported=TLS_CLIENT_REQUIRED]')).toContainText('TLS client');
    await expect(tg.locator('[data-action=igSetup]')).toHaveCount(0);

    c = await inspect(page, 'Codex');
    await c.locator('[data-action=igDisable]').click();
    await expect(pill(page, 'Codex')).toHaveText(/Disabled/);
    await page.reload();
    await expect(pill(page, 'Codex')).toHaveText(/Disabled/);
    await expect(pill(page, 'OpenCode')).toHaveText(/Detected/);
    await expect(pill(page, 'Claude Code')).toHaveText(/Needs attention/);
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
    await expect(page.locator('dialog[open] [data-action=igChoose]')).toHaveCount(12);
    await page.locator('dialog[open] [data-action=igChoose][data-value=webhooks]').click();
    await expect(title(page)).toHaveText('Set up Webhooks');
    await expect(page.locator('dialog[open] select')).toHaveCount(0);
    await page.waitForTimeout(450);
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
    const provider = await mockProvider([`Bearer ${KEY2}`]);
    try {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      await project(page, origin, 'ig-provider');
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
      await page.waitForTimeout(450);
      await snap(page, 'integrations-form-openai');
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('[data-ig-field-error=base_url]')).toHaveText('This field is required.');
      await expect(page.locator('[data-ig-field-error=secret]')).toBeVisible();
      expect(posts).toEqual([]);
      await expect(page.locator('#ig-form-secret')).toHaveAttribute('type', 'password');
      await page.locator('[data-action=igReveal]').click();
      await expect(page.locator('#ig-form-secret')).toHaveAttribute('type', 'text');
      await page.locator('[data-action=igReveal]').click();
      await page.locator('#ig-form-base-url').fill('http://127.0.0.1:18091/v1');
      await page.locator('#ig-form-secret').fill(KEY);
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await expect(c.locator('[data-integration-instance]')).toHaveCount(1);
      await expect(c).toContainText('credential stored');
      await expect(page.locator('body')).not.toContainText(KEY);
      // a local endpoint is refused until explicitly allowed
      await c.locator('[data-action=igConnect]').click();
      await expect(c.locator('[data-integration-error=LOCAL_ENDPOINT_NOT_ALLOWED]')).toBeVisible();

      await c.locator('[data-action=igEdit]').click();
      await expect(title(page)).toHaveText('Edit OpenAI-compatible API');
      await expect(page.locator('#ig-form-secret')).toHaveValue('');
      await page.locator('#ig-form-allow-local').check();
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await c.locator('[data-action=igTest]').click();
      // wrong key: authentication failure, never "Healthy"
      await expect(c.locator('[data-integration-error=AUTH_FAILED]')).toBeVisible();
      await expect(c.locator('[data-integration-instance]')).toContainText('Authentication failed');

      // rotate through the form, then discovery works
      await c.locator('[data-action=igEdit]').click();
      await page.locator('#ig-form-secret').fill(KEY2);
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await c.locator('[data-action=igTest]').click();
      await expect(pill(page, 'OpenAI-compatible API')).toHaveText(/Healthy/, { timeout: 15_000 });
      await expect(c.locator('[data-integration-capabilities]')).toContainText('model_discovery');
      await expect(c).not.toContainText(KEY2);
      expect(provider.seen.every((r) => r.method === 'GET')).toBe(true);
      await snap(page, 'integrations-provider-connected');
      const raw = await page.evaluate(async () => (await fetch('/api/v1/integrations')).text());
      expect(raw).not.toContain(KEY);
      expect(raw).not.toContain(KEY2);

      await c.locator('[data-action=igDropSecret]').click();
      await expect(c).not.toContainText('credential stored');
      // credential removed: the instance cannot connect any more
      await c.locator('[data-action=igTest]').click().catch(() => undefined);
      await c.locator('[data-action=igDelete]').click();
      await expect(c.locator('[data-integration-instance]')).toHaveCount(0);
      await expect(pill(page, 'OpenAI-compatible API')).toHaveText(/Not configured/);
    } finally {
      await provider.close();
      cleanStore();
    }
  });

  test('integrations: Hermes uses its API server, stays optional and independent of other runtimes (T20)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const hermes = await mockProvider([`Bearer ${KEY}`]);
    try {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      await project(page, origin, 'ig-hermes');
      await freshLogin(page);
      await page.goto('/#/integrations');
      // codex works with Hermes absent
      let c = await inspect(page, 'Codex');
      await c.locator('[data-action=igSetup]').click();
      await page.locator('[data-action=igSave]').click();
      await c.locator('[data-action=igConnect]').click();
      await expect(pill(page, 'Codex')).toHaveText(/Healthy/);

      c = await inspect(page, 'Hermes Agent');
      await c.locator('[data-action=igSetup]').click();
      await expect(title(page)).toHaveText('Set up Hermes Agent');
      await page.locator('#ig-form-url').fill('http://127.0.0.1:18091/v1');
      await page.locator('#ig-form-allow-local').check();
      await page.locator('#ig-form-secret').fill(KEY);
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('[data-ig-field-error=url]')).toContainText('without /v1');
      await page.locator('#ig-form-url').fill('http://127.0.0.1:18091');
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await c.locator('[data-action=igConnect]').click();
      await expect(pill(page, 'Hermes Agent')).toHaveText(/Healthy/);
      await expect(c.locator('[data-integration-tiers]')).toContainText('authentication: verified');
      expect(hermes.seen.some((r) => r.method === 'POST')).toBe(false);
      page.once('dialog', (d) => void d.accept());
      await c.locator('[data-action=igVerify]').click();
      await expect(pill(page, 'Hermes Agent')).toHaveText(/Execution ready/);
      expect(hermes.seen.filter((r) => r.method === 'POST').map((r) => r.url)).toEqual(['/v1/runs']);

      // disabling Hermes leaves Codex untouched
      await c.locator('[data-action=igDisable]').click();
      await expect(pill(page, 'Hermes Agent')).toHaveText(/Disabled/);
      await expect(pill(page, 'Codex')).toHaveText(/Healthy/);
    } finally {
      await hermes.close();
      cleanStore();
    }
  });
}
