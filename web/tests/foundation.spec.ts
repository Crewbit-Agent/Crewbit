import { expect, test } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';

test('real Rust process exposes minimal health and typed negative responses', async ({ request }) => {
  const health = await request.get('/healthz');
  expect(health.status()).toBe(200);
  expect(await health.json()).toEqual({ status: 'ok' });
  expect(health.headers()['x-request-id']).toBeTruthy();
  for (const path of ['/api', '/api/', '/api/v1/missing', '/readyz']) {
    const missing = await request.get(path, { headers: { 'x-request-id': 'e2e-1' } });
    expect(missing.status()).toBe(404);
    expect(missing.headers()['content-type']).toBe('application/problem+json');
    expect(await missing.json()).toMatchObject({ code: 'NOT_FOUND', request_id: 'e2e-1', retryable: false });
  }
  const method = await request.post('/healthz');
  expect(method.status()).toBe(405);
  expect((await method.json()).code).toBe('METHOD_NOT_ALLOWED');
});

for (const viewport of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
  test(`built SPA works without optional integrations at ${viewport.width}px`, async ({ page, baseURL }) => {
    await page.setViewportSize(viewport);
    const failures: string[] = [];
    const external: string[] = [];
    page.on('pageerror', (error) => failures.push(error.message));
    page.on('console', (message) => { if (message.type() === 'error') failures.push(message.text()); });
    await page.route('**/*', async (route) => {
      if (new URL(route.request().url()).origin !== baseURL) {
        external.push(route.request().url());
        await route.abort();
      } else {
        await route.continue();
      }
    });
    await page.goto('/');
    await expect(page.getByRole('heading', { name: 'Set a new password' })).toBeVisible();
    await expect(page.getByLabel('New password', { exact: true })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Save password' })).toBeVisible();
    await expect(page.locator('main')).toHaveCount(1);
    expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.goto('/projects/client-route');
    await expect(page.getByRole('heading', { name: 'Set a new password' })).toBeVisible();
    expect(external).toEqual([]);
    expect(failures).toEqual([]);
  });
}

test('owner setup, session persistence and sign-in on mobile', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  const value = crypto.randomUUID();
  await page.getByRole('button', { name: 'Light', exact: true }).click();
  await page.getByRole('button', { name: 'ID', exact: true }).click();
  await expect(page.locator('#auth-heading')).toHaveText('Atur password baru');
  await page.getByRole('button', { name: 'EN', exact: true }).click();
  await page.locator('#auth-setup-next').fill(value);
  const confirm = page.locator('#auth-setup-confirm');
  await confirm.fill(crypto.randomUUID());
  await page.locator('[data-auth-submit]').click();
  await expect(confirm).toHaveAttribute('aria-invalid', 'true');
  await confirm.fill(value);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
  await page.reload();
  await expect(page.locator('#shell')).toBeVisible();
  await expect(page.locator('#work .empty h3')).toHaveText('Create your first project');
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  await page.locator('#shell .hamburger').click();
  await expect(page.locator('dialog .menu-item')).toHaveCount(29);
  await page.getByRole('button', { name: 'Resource Monitor', exact: true }).click();
  await expect(page.locator('.context-tabs [aria-current]')).toHaveText('Resource Monitor');
  await page.keyboard.press('Control+k');
  await page.locator('#cmd-input').fill('Overview');
  await page.keyboard.press('Enter');
  await expect(page.locator('dialog')).not.toBeVisible();
  await expect(page.locator('#work .empty')).toBeVisible();
  await page.locator('.project-picker').click();
  await expect(page.locator('#switch-search')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(page.locator('.project-picker')).toBeFocused();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.locator('#shell .hamburger').click();
  await page.getByRole('button', { name: 'Preferences' }).click();
  await page.getByRole('button', { name: 'Logout' }).click();
  await expect(page.locator('#auth-heading')).toHaveText('Sign in to Crewbit');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.evaluate(() => document.fonts.ready.then(() => true));
  await expect(page.locator('#auth-view .cb-auth-card')).toHaveCSS('width', '358px');
  await expect(page.locator('#auth-view .brand')).toHaveCSS('width', '152px');
  if (process.platform === 'darwin') {
    await expect(page).toHaveScreenshot('accepted-login.png', { animations: 'disabled' });
  }
  await page.locator('#auth-login-password').fill(value);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
  if (process.env.CREWBIT_COMPARE_SHELL === '1') {
    test.setTimeout(90000);
    await (await import('./compare-shell')).compareShell(page);
  }
  await page.setViewportSize({width:390,height:900});
  await page.evaluate(() => localStorage.setItem('crewbit.locale','en'));
  await page.reload();
  await page.locator('.empty [data-action="createProject"]').click();
  await page.locator('#project-name').fill('Atlas');
  await page.locator('#project-name').press('Enter');
  await expect(page.locator('#auth-login-password')).toBeVisible();
  await page.locator('#auth-login-password').fill(value);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#project-name')).toHaveValue('Atlas');
  await page.locator('#project-name').press('Enter');
  await expect(page.locator('.project-card')).toContainText('Atlas');
  await page.locator('.logo-btn').click();
  await expect(page.locator('.metrics .stat-tile')).toHaveCount(4);
  await expect(page.locator('.attention .count')).toHaveText('0');
  await expect(page.locator('.overview .pill.planned').last()).toContainText('Draft');
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  if (process.env.CREWBIT_COMPARE_SHELL === '1') {
    await (await import('./compare-shell')).compareShell(page,true);
  }
  await page.locator('.overview .left').click();
  await expect(page.locator('.health .repo-text')).toHaveText('not_configured');
  await page.reload();
  await expect(page.locator('.project-picker')).toContainText('Atlas');
  await expect(page.locator('.health-row')).toHaveCount(3);
  await page.locator('.project-picker').click();
  await page.locator('.menu-item').filter({hasText:/All projects|Semua proyek/}).click();
  await expect(page.locator('.overview .left')).toContainText('Atlas');
});
