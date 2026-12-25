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
async function mockProvider(accept: string[]) {
  const seen: { method: string; url: string }[] = [];
  const server: Server = createServer((req, res) => {
    seen.push({ method: req.method ?? '', url: req.url ?? '' });
    const ok = req.url === '/v1/models' && accept.includes(String(req.headers.authorization));
    res.writeHead(ok ? 200 : 401, { 'content-type': 'application/json' });
    res.end(JSON.stringify(ok ? { data: [{ id: 'e2e-model-a' }, { id: 'e2e-model-b' }] } : { error: 'no' }));
  });
  await new Promise<void>((resolve) => server.listen(18091, '127.0.0.1', resolve));
  return { seen, close: () => new Promise<void>((resolve) => server.close(() => resolve())) };
}

export function registerIntegrationRuntimeTests() {
  test('integrations: runtime detection is honest, setup is available and unsupported kinds say why (T20)', async ({ page, baseURL }) => {
    test.setTimeout(90_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-runtime');
    await freshLogin(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/#/integrations');
    await expect(page.locator('.sys-deck')).not.toContainText(/unavailable/i);
    await expect(page.locator('[data-action=igCatalog]')).toBeEnabled();
    await expect(pill(page, 'Codex')).toHaveText(/Not configured/);

    let c = await inspect(page, 'Codex');
    await c.locator('[data-action=igSetup]').click();
    await page.locator('#ig-form-kind').selectOption('codex');
    await page.locator('[data-action=igSave]').click();
    await expect(page.locator('dialog[open]')).toHaveCount(0);
    await expect(pill(page, 'Codex')).toHaveText(/Disabled/);
    await c.locator('[data-action=igConnect]').click();
    // a CLI that answers --version is only "Detected": never Healthy, never execution-ready
    await expect(pill(page, 'Codex')).toHaveText(/Detected/);
    await expect(c.locator('[data-integration-state=detected]')).toContainText('codex-cli 9.9.9');
    await expect(c.locator('[data-integration-tiers]')).toContainText('execution ready: false');
    await expect(page.locator('.sys-band .num').first()).toHaveText('0');

    c = await inspect(page, 'OpenCode');
    await c.locator('[data-action=igSetup]').click();
    await page.locator('[data-action=igSave]').click();
    await c.locator('[data-action=igConnect]').click();
    await expect(pill(page, 'OpenCode')).toHaveText(/Needs attention/);
    await expect(c.locator('[data-integration-error=BINARY_NOT_FOUND]')).toContainText('not found');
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
    await expect(pill(page, 'OpenCode')).toHaveText(/Needs attention/);
    await expect(pill(page, 'Claude Code')).toHaveText(/Not configured/);
    cleanStore();
  });

  test('integrations: provider credentials are write-only; discovery, bad key, rotation and delete (T20)', async ({ page, baseURL }) => {
    test.setTimeout(120_000);
    const provider = await mockProvider([`Bearer ${KEY2}`]);
    try {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      await project(page, origin, 'ig-provider');
      await freshLogin(page);
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/integrations');

      const c = await inspect(page, 'OpenAI-compatible API');
      await c.locator('[data-action=igSetup]').click();
      await page.locator('#ig-form-name').fill('Local gateway');
      await page.locator('#ig-form-url').fill('http://127.0.0.1:18091/v1');
      await page.locator('#ig-form-secret').fill(KEY);
      // a local endpoint is refused until explicitly allowed
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await expect(c.locator('[data-integration-instance]')).toHaveCount(1);
      await expect(c).toContainText('credential stored');
      await expect(page.locator('body')).not.toContainText(KEY);
      await c.locator('[data-action=igConnect]').click();
      await expect(c.locator('[data-integration-error=LOCAL_ENDPOINT_NOT_ALLOWED]')).toBeVisible();

      await c.locator('[data-action=igEdit]').click();
      await expect(page.locator('#ig-form-secret')).toHaveValue('');
      await page.locator('#ig-form-local').check();
      await page.locator('[data-action=igSave]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await c.locator('[data-action=igTest]').click();
      // wrong key: authentication failure, never "Healthy"
      await expect(c.locator('[data-integration-error=AUTH_FAILED]')).toBeVisible();
      await expect(pill(page, 'OpenAI-compatible API')).toHaveText(/Needs attention/);

      // rotate through the form; the old key is replaced, then discovery works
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

      // the page and its API payload never carry the key
      const raw = await page.evaluate(async () => (await fetch('/api/v1/integrations')).text());
      expect(raw).not.toContain(KEY);
      expect(raw).not.toContain(KEY2);

      await c.locator('[data-action=igDropSecret]').click();
      await expect(c).not.toContainText('credential stored');
      await c.locator('[data-action=igDelete]').click();
      await expect(c.locator('[data-integration-instance]')).toHaveCount(0);
      await expect(pill(page, 'OpenAI-compatible API')).toHaveText(/Not configured|Status unavailable/);
    } finally {
      await provider.close();
      cleanStore();
    }
  });
}
