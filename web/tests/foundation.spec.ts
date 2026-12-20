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
    await expect(page.getByRole('heading', { name: 'Crewbit' })).toBeVisible();
    await expect(page.getByRole('textbox', { name: 'Passphrase' })).toBeVisible();
    await expect(page.getByRole('button', { name: /setup|login/i })).toBeVisible();
    await expect(page.locator('main')).toHaveCount(1);
    expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.goto('/projects/client-route');
    await expect(page.getByRole('heading', { name: 'Crewbit' })).toBeVisible();
    expect(external).toEqual([]);
    expect(failures).toEqual([]);
  });
}
