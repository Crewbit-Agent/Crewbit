import { expect, test, type Page } from '@playwright/test';
import { execFileSync } from 'node:child_process';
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

export function registerIntegrationRuntimeTests() {
  test('integrations: connect, test and disable a runtime; missing runtime and unsupported kinds are honest (T20)', async ({ page, baseURL }) => {
    test.setTimeout(90_000);
    const origin = new URL(baseURL!).origin;
    await signIn(page, origin);
    await project(page, origin, 'ig-runtime');
    await freshLogin(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/#/integrations');
    await expect(pill(page, 'Codex')).toHaveText(/Not configured/);

    let c = await inspect(page, 'Codex');
    await c.locator('[data-action=igConnect]').click();
    await expect(pill(page, 'Codex')).toHaveText(/Healthy/);
    await expect(c.locator('[data-integration-state=connected]')).toContainText('codex-cli 9.9.9');
    await expect(page.locator('.sys-band .num').first()).toHaveText('1');
    await c.locator('[data-action=igTest]').click();
    await expect(pill(page, 'Codex')).toHaveText(/Healthy/);

    c = await inspect(page, 'OpenCode');
    await c.locator('[data-action=igConnect]').click();
    await expect(pill(page, 'OpenCode')).toHaveText(/Needs attention/);
    await expect(c.locator('[data-integration-state=unavailable]')).toContainText('not found');
    await snap(page, 'integrations-runtime-states');

    // unsupported: reason shown, no way to connect
    c = await inspect(page, 'GitHub App');
    await expect(c.locator('[data-integration-unsupported=SECRET_STORE_REQUIRED]')).toContainText('credential store');
    await expect(c.locator('[data-action=igConnect]')).toHaveCount(0);

    // disable survives a reload and is never probed again by the UI
    c = await inspect(page, 'Codex');
    await c.locator('[data-action=igDisable]').click();
    await expect(pill(page, 'Codex')).toHaveText(/Disabled/);
    await page.reload();
    await expect(pill(page, 'Codex')).toHaveText(/Disabled/);
    await expect(pill(page, 'OpenCode')).toHaveText(/Needs attention/);
    await expect(pill(page, 'Claude Code')).toHaveText(/Not configured/);

    // leave the shared server as found for later scenarios
    execFileSync('python3', ['-c', `
import os,sqlite3
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
db.execute('delete from integrations');db.commit()`]);
  });
}
