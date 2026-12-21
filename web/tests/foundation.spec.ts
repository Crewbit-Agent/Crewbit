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
    test.setTimeout(150000);
    await (await import('./compare-shell')).compareShell(page);
  }
  await page.setViewportSize({width:390,height:900});
  await page.evaluate(() => localStorage.setItem('crewbit.locale','en'));
  await page.reload();
  await page.locator('.empty [data-action="createProject"]').click();
  const wizard = page.locator('dialog.wide');
  const next = wizard.locator('.dialog-foot .primary');
  await expect(wizard).toBeVisible();
  await next.click();
  await expect(page.locator('#field-name')).toBeFocused();
  await page.locator('#field-name').fill('Atlas');
  await page.locator('#field-goal').fill('Plan a local map');
  await page.locator('#field-output').selectOption('id');
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await next.click();
  await expect(wizard.locator('[value=blank]')).toBeChecked();
  await next.click();
  await expect(wizard.locator('[value=defer]')).toBeChecked();
  await expect(page.locator('#field-repo')).toHaveValue('atlas');
  await page.locator('#field-repo').fill('BAD SLUG');
  await next.click();
  await expect(page.locator('#field-repo')).toBeVisible();
  await page.locator('#field-repo').fill('atlas');
  await next.click();
  await wizard.locator('.quiet').click();
  await next.click();
  await expect(wizard.locator('dl')).toContainText('Bahasa Indonesia');
  await next.click();
  await expect(page.locator('#auth-login-password')).toBeVisible();
  await page.locator('#auth-login-password').fill(value);
  await page.locator('[data-auth-submit]').click();
  await expect(wizard.locator('dl')).toContainText('Atlas');
  await expect(wizard.locator('dl')).toContainText('Plan a local map');
  const creation = page.waitForResponse(r => r.url().endsWith('/api/v1/projects') && r.request().method() === 'POST');
  await next.click();
  expect(await (await creation).json()).toMatchObject({name:'Atlas',slug:'atlas',output_locale:'id',local_storage_state:'ready',status:'active'});
  await expect(page.locator('.project-card')).toContainText('Plan a local map');
  await page.reload();
  await expect(page.locator('.project-title')).toHaveText('Atlas');
  await page.locator('#projects-q').fill('missing');
  await page.locator('#project-results .empty button').click();
  await page.locator('#projects-stage').selectOption('planned');
  await expect(page.locator('#project-results .empty')).toBeVisible();
  await page.locator('#projects-stage').selectOption('active');
  await page.locator('.segments button').filter({hasText:'List'}).click();
  await expect(page.locator('.project-card.as-list')).toHaveCount(1);
  await page.locator('.project-card .ib').click();
  await expect(page.locator('.pop-project')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.project-card .ib')).toBeFocused();
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  if (process.env.CREWBIT_COMPARE_SHELL === '1') {
    await (await import('./compare-shell')).compareShell(page,true,'projects');
    await (await import('./compare-shell')).compareShell(page,true,'wizard');
  }
  await page.locator('.logo-btn').click();
  await expect(page.locator('.metrics .stat-tile')).toHaveCount(4);
  await expect(page.locator('.attention .count')).toHaveText('0');
  await expect(page.locator('.overview .pill.success').first()).toContainText(/Active|Aktif/);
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
  await page.locator('[data-action=browseStage][data-value=planned]').click();
  await expect(page.locator('#projects-stage')).toHaveValue('planned');
  await expect(page.locator('#project-results .empty')).toBeVisible();
  await page.locator('.logo-btn').click();
  await page.locator('[data-action=browseStage][data-value=active]').click();
  await expect(page.locator('#projects-stage')).toHaveValue('active');
  await expect(page.locator('.project-title')).toHaveText('Atlas');

  // Populate the isolated Rust store through the authenticated project API.
  const origin = new URL(page.url()).origin;
  const session = await page.request.post('/api/v1/auth/login',{headers:{origin},data:{password:value}});
  expect(session.ok()).toBe(true);
  const headers = {origin,'X-CSRF-Token':(await session.json()).csrf_token};
  for (let i=10;i<22;i++) {
    const result = await page.request.post('/api/v1/projects',{headers,data:{name:'Map '+i,slug:'map-'+i}});
    expect(result.status()).toBe(201);
  }
  await page.reload();
  await page.locator('#projects-sort').selectOption('name');
  await expect(page.locator('.project-card')).toHaveCount(12);
  await page.locator('#project-results .center button').last().click();
  await expect(page.locator('.project-title')).toHaveText('Map 21');
  await page.locator('#projects-q').fill('Map 1');
  await expect(page.locator('.project-card')).toHaveCount(10);
  await page.locator('#projects-q').clear();
  await expect(page.locator('.project-title').first()).toHaveText('Atlas');

  await page.locator('.project-title').first().click();
  await page.locator('.overview .page-heading .primary').click();
  await expect(page.locator('#board-results .empty')).toBeVisible();
  const path = new URL(page.url()).hash.split('/');
  expect(path.at(-1)).toBe('kanban');
  const taskUrl = '/api/v1/projects/'+path[2]+'/tasks';
  const rejected = await page.request.post(taskUrl,{headers,data:{title:'Must roll back',dependencies:['missing']}});
  expect(rejected.status()).toBe(404);
  expect(await (await page.request.get(taskUrl)).json()).toEqual([]);
  for (const lane of ['planned','review','done','blocked']) {
    const result = await page.request.post('/api/v1/projects/'+path[2]+'/tasks',{
      headers,data:{title:'Map '+lane,lane,priority:lane === 'review' ? 'critical' : 'high',description:'Route <b>draft</b>',acceptance:['Local check']}
    });
    expect(result.ok()).toBe(true);
  }
  const [first,second] = await (await page.request.get(taskUrl)).json();
  const wrong = '/api/v1/projects/other/tasks/'+first.id+'/dependencies';
  expect((await page.request.get(wrong)).status()).toBe(404);
  expect((await page.request.post(wrong,{headers,data:{depends_on_id:second.id}})).status()).toBe(404);
  expect((await page.request.put(taskUrl+'/'+first.id,{headers,data:{
    title:'Stale',priority:'low',acceptance:[],row_version:first.row_version+1
  }})).status()).toBe(409);
  await page.reload();
  await expect(page.locator('.lane-head .count')).toHaveText(['2','1','1','0']);
  await expect(page.locator('.task-card .pill.warning')).toHaveCount(1);
  await page.locator('#board-q').fill('missing');
  await page.locator('#board-results .empty button').click();
  await page.locator('#board-lane').selectOption('info');
  await expect(page.locator('.board-grid.single .task-title')).toHaveText('Map review');
  await page.locator('.board-page .segments button').last().click();
  await expect(page.locator('button.line-task')).toHaveCount(1);
  await page.locator('#board-lane').selectOption('');
  await expect(page.locator('button.line-task')).toHaveCount(4);
  const filters = page.locator('[data-action=filterTasks]');
  const modal = page.locator('dialog[open]');
  await filters.click();
  await page.locator('#field-level').selectOption('critical');
  await page.keyboard.press('Escape');
  await expect(filters).toBeFocused();
  await filters.click();
  await expect(page.locator('#field-level')).toHaveValue('');
  await page.locator('#field-sort').selectOption('byPriority');
  await modal.locator('.primary').click();
  await expect(page.locator('button.line-task').first()).toContainText('Map review');
  await filters.click();
  await page.locator('#field-level').selectOption('critical');
  await modal.evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)).then(() => true));
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await modal.locator('.primary').click();
  await expect(page.locator('button.line-task')).toHaveCount(1);
  await page.locator('button.line-task').click();
  await expect(modal.locator('.task-summary h2')).toHaveText('Map review');
  await expect(modal.locator('.multiline')).toHaveText('Route <b>draft</b>');
  await expect(modal.locator('.criteria')).toContainText('Local check');
  for (const [tab,selector] of [['activity','.timeline'],['evidence','.gate'],['revisions','.empty'],['logs','.empty'],['overview','.criteria']]) {
    await modal.locator('[data-value='+tab+']').click();
    await expect(modal.locator('.detail-panel '+selector).first()).toBeVisible();
  }
  await modal.locator('.dialog-head .ib').first().click();
  await expect(modal).toHaveClass(/expanded/);
  await modal.evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)).then(() => true));
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await page.keyboard.press('Escape');
  await page.locator('.active-chips .compact').click();
  await expect(page.locator('button.line-task')).toHaveCount(4);
  await page.locator('.board-page .segments button').first().click();
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  if (process.env.CREWBIT_COMPARE_SHELL === '1') {
    await (await import('./compare-shell')).compareShell(page,true,'kanban');
  }
  await page.locator('.task-title').filter({hasText:'Map blocked'}).click();
  await expect(modal.locator('.task-summary .pill.warning')).toBeVisible();
  await modal.locator('.dialog-foot button').click();
  await page.reload();
  const newTask = page.locator('.page-heading [data-action=newTask]');
  await newTask.click();
  await expect(page.locator('#field-title')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(newTask).toBeFocused();
  await newTask.click();
  const create = modal.locator('.dialog-foot .primary');
  await create.click();
  await expect(modal.locator('.form-error')).toBeVisible();
  await page.locator('#field-title').fill('Local route');
  await page.locator('#dep-list summary').click();
  await page.locator('#dep-list label').filter({hasText:'Map planned'}).locator('input').check();
  await page.locator('#field-description').fill('Plan <b>only</b>');
  await page.locator('#field-criteria').fill('First check\n  \nSecond check');
  await page.locator('#field-level').selectOption('high');
  await modal.evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)).then(() => true));
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await create.click();
  await page.locator('#auth-login-password').fill(value);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#field-title')).toHaveValue('Local route');
  await expect(page.locator('#dep-list input:checked')).toHaveCount(1);
  await expect(page.locator('#field-level')).toHaveValue('high');
  await create.click();
  const local = page.locator('.task-title').filter({hasText:'Local route'});
  await expect(local).toHaveCount(1);
  await page.reload();
  await local.click();
  await expect(modal.locator('.multiline')).toHaveText('Plan <b>only</b>');
  await expect(modal.locator('.criteria')).toContainText('First check');
  await expect(modal.locator('.criteria')).toContainText('Second check');
  await expect(modal.locator('dl').last()).toContainText('Map planned');
  await modal.locator('[data-action=editTask]').click();
  await page.locator('#field-title').fill('Edited route');
  await create.click();
  await page.locator('#auth-login-password').fill(value);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#field-title')).toHaveValue('Edited route');
  await create.click();
  await expect(page.locator('.task-title').filter({hasText:'Edited route'})).toHaveCount(1);
  await page.reload();
  await page.locator('.task-title').filter({hasText:'Edited route'}).click();
  await expect(modal.locator('dl').last()).toContainText('Map planned');
  await modal.locator('[data-value=revisions]').click();
  await expect(modal.locator('.revision-record')).toHaveCount(1);
  await modal.locator('[data-value=logs]').click();
  await expect(modal.locator('.console')).toContainText('revision v1');
  await page.keyboard.press('Escape');
  await page.locator('.project-link').click();
  await page.locator('#switch-search').fill('Map 10');
  await page.locator('.menu-item').filter({hasText:'Map 10'}).click();
  await expect(page.locator('.project-link')).toHaveText('Map 10');
  await expect(page.locator('#board-results .empty')).toBeVisible();
});
