import { expect, test, type Page } from '@playwright/test';

// Registered from foundation.spec.ts so it shares the disposable server's owner state and runs
// before the password-change scenario. Not collected on its own (no .spec suffix).
const secret = process.env.CREWBIT_E2E_OWNER!;
const shots = process.env.CREWBIT_SHOTS_DIR;

async function signIn(page: Page, origin: string) {
  const status = await page.request.get('/api/v1/auth/status');
  if (!(await status.json()).initialized) {
    expect((await page.request.post('/api/v1/auth/setup', { headers: { origin }, data: { password: secret } })).ok()).toBe(true);
  }
  await page.goto('/');
  const field = page.locator('#auth-login-password');
  if (await field.isVisible({ timeout: 3000 }).catch(() => false)) {
    await field.fill(secret);
    await page.locator('[data-auth-submit]').click();
  }
  await expect(page.locator('#shell')).toBeVisible();
}

async function openRoute(page: Page, id: string, route: string) {
  await page.goto(`/#/p/${id}/kanban`);
  await expect(page.locator('#shell')).toBeVisible();
  await page.evaluate(r => { location.hash = '#/' + r; }, route);
}

async function project(page: Page, origin: string, slug: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  const headers = { origin, 'X-CSRF-Token': (await login.json()).csrf_token };
  const r = await page.request.post('/api/v1/projects', { headers, data: { name: slug, slug } });
  expect(r.status()).toBe(201);
  await page.reload(); // let the SPA list the new project
  await expect(page.locator('#shell')).toBeVisible();
  return (await r.json()).id as string;
}

// Every rendered icon must have geometry, and dropdown icons must stay inside their own control.
async function expectIconsIntact(page: Page) {
  const bad = await page.evaluate(() => {
    const out: string[] = [];
    for (const svg of document.querySelectorAll<SVGElement>('svg.od-icon')) {
      if (!svg.firstElementChild) out.push('empty icon in ' + (svg.parentElement?.outerHTML.slice(0, 80) ?? ''));
    }
    for (const label of document.querySelectorAll<HTMLElement>('label.drop')) {
      const box = label.getBoundingClientRect();
      for (const svg of label.querySelectorAll('svg.od-icon')) {
        const r = svg.getBoundingClientRect();
        if (!r.width && !r.height) continue; // intentionally hidden at narrow widths
        if (r.left < box.left - 1 || r.right > box.right + 1 || r.top < box.top - 1 || r.bottom > box.bottom + 1) {
          out.push('icon outside dropdown ' + (label.querySelector('select')?.id ?? ''));
        }
      }
    }
    return out;
  });
  expect(bad).toEqual([]);
}

async function snap(page: Page, name: string) {
  if (shots) await page.screenshot({ path: `${shots}/${name}.png`, fullPage: false });
}

export function registerUiRegressionTests() {
test('login shows no success banner and routes keep icons intact', async ({ page, baseURL }) => {
  const origin = new URL(baseURL!).origin;
  await signIn(page, origin);
  await expect(page.locator('p.notice')).toHaveCount(0);
  await expect(page.locator('#work, main').first()).not.toContainText(/Login berhasil|Login successful/);
  const id = await project(page, origin, 'ui-reg');
  await expect(page.locator('p.notice')).toHaveCount(0);

  for (const theme of ['dark', 'light'] as const) {
    for (const width of [1440, 390]) {
      await page.setViewportSize({ width, height: 900 });
      await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
      for (const route of ['templates', 'logs', 'usage', 'resources']) {
        await openRoute(page, id, route);
        await expect(page.locator('#shell')).toBeVisible();
        await expect(page.locator('p.notice')).toHaveCount(0);
        await page.waitForTimeout(400);
        await expectIconsIntact(page);
        await snap(page, `${route}-${theme}-${width}`);
      }
    }
  }
});

test('stream and monitor toggles swap pause/play icons', async ({ page, baseURL }) => {
  const origin = new URL(baseURL!).origin;
  await signIn(page, origin);
  const id = await project(page, origin, 'ui-toggle');
  const icon = (b: import('@playwright/test').Locator) => b.locator('svg.od-icon');
  await openRoute(page, id, 'logs');
  await page.locator('#lg-project').selectOption({ index: 1 }, { timeout: 5000 });
  const log = page.locator('[data-action=lgToggle]');
  await expect(log).toBeEnabled();
  await expect(log).toContainText(/Resume log stream|Lanjutkan stream log/);
  await expect(icon(log).locator('> *')).not.toHaveCount(0);
  const play = await icon(log).innerHTML();
  await log.click();
  await expect(log).toContainText(/Pause log stream|Jeda stream log/);
  await expect(icon(log).locator('> rect')).toHaveCount(2); // pause bars
  expect(await icon(log).innerHTML()).not.toBe(play);

  await openRoute(page, id, 'resources');
  const rs = page.locator('[data-action=rsConnect]');
  await expect(rs).toBeEnabled();
  await expect(rs).toContainText(/Resume|Lanjutkan/);
  await expect(icon(rs).locator('> *')).not.toHaveCount(0);
  const resume = await icon(rs).innerHTML();
  await rs.click();
  await expect(rs).toContainText(/Pause|Jeda/);
  await expect(icon(rs).locator('> rect')).toHaveCount(2);
  expect(await icon(rs).innerHTML()).not.toBe(resume);
});

test('template Pinned toggle renders its star icon and works', async ({ page, baseURL }) => {
  const origin = new URL(baseURL!).origin;
  await signIn(page, origin);
  const id = await project(page, origin, 'ui-tpl');
  await openRoute(page, id, 'templates');
  const pins = page.locator('[data-action=kPins]');
  await expect(pins.locator('svg.od-icon > *')).not.toHaveCount(0);
  await expect(pins).toHaveAttribute('aria-pressed', 'false');
  await pins.click();
  await expect(pins).toHaveAttribute('aria-pressed', 'true');
});

test('More navigation is hidden on every System route and restored elsewhere', async ({ page, baseURL }) => {
  const origin = new URL(baseURL!).origin;
  await signIn(page, origin);
  const id = await project(page, origin, 'ui-nav');
  await page.setViewportSize({ width: 900, height: 800 });
  const more = page.locator('.primary-nav .more');
  await openRoute(page, id, 'overview');
  await expect(more).toBeVisible();
  const systemRoutes = ['integrations', 'settings', 'health'];
  for (const route of systemRoutes) {
    await openRoute(page, id, route);
    const active = await page.locator('.primary-nav [aria-current]').getAttribute('data-value');
    if (active === 'system') {
      await expect(more).toHaveCount(0);
      await page.reload();
      await expect(page.locator('#shell')).toBeVisible();
      await expect(more).toHaveCount(0);
    }
  }
  await openRoute(page, id, 'integrations');
  await expect(page.locator('.primary-nav [aria-current]')).toHaveAttribute('data-value', 'system');
  await expect(more).toHaveCount(0);
  await snap(page, 'nav-system-900');
  await page.goBack();
  await expect(page.locator('.primary-nav [aria-current]')).not.toHaveAttribute('data-value', 'system');
  await expect(more).toBeVisible();
  await page.goForward();
  await expect(more).toHaveCount(0);
});
}
