import { expect, test } from '@playwright/test';
import {execFileSync} from 'node:child_process';
import AxeBuilder from '@axe-core/playwright';
import {registerUiRegressionTests} from './ui-regressions';
import {registerFixedNavTests} from './fixed-nav';
import {registerGlobalHeaderTests} from './global-header';
import {registerBreadcrumbTests} from './breadcrumb';
import {registerBottomNavTests} from './bottom-nav';
import {registerIntegrationTests} from './integrations';
import {registerSettingsLayoutTests} from './settings-layout';
import {registerButtonLogoTests} from './buttons-logos';
import {registerModalTests} from './modals';
import {registerBannerTests} from './banners';
import {registerIntegrationRuntimeTests} from './integration-runtime';

const matrix = process.env.CREWBIT_COMPARE_MATRIX === '1';
const shell = process.env.CREWBIT_COMPARE_SHELL === '1';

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

// One disposable owner per Rust test server, including replacement workers.
const ownerSecret=process.env.CREWBIT_E2E_OWNER!;
test('owner setup, session persistence and sign-in on mobile', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  const value = ownerSecret;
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
  await page.locator('#shell .cmd-btn').click(); // compact navigation now lives in the search palette (#140)
  await expect(page.locator('dialog .menu-item')).toHaveCount(27);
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
  await page.locator('#shell .user').click(); // Logout lives in the avatar menu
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
  if (matrix || shell) test.setTimeout(150000);
  if (shell && !matrix) {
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
  if (shell || matrix) {
    await (await import('./compare-shell')).compareShell(page,true,'projects');
    if (shell && !matrix) await (await import('./compare-shell')).compareShell(page,true,'wizard');
  }
  await page.locator('.logo-btn').click();
  await expect(page.locator('.metrics .stat-tile')).toHaveCount(4);
  await expect(page.locator('.attention .count')).toHaveText('0');
  await expect(page.locator('.overview .pill.success').first()).toContainText(/Active|Aktif/);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  if (shell || matrix) {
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
  if (shell || matrix) {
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
  const projectId = new URL(page.url()).hash.split('/')[2];
  const prdUrl = '/api/v1/projects/'+projectId+'/prd';
  await page.evaluate(id => {location.hash = '#/p/'+id+'/prd';},projectId);
  const createPrd = page.locator('[data-action=generatePRD]');
  await createPrd.click();
  await page.locator('#field-goal').fill('Local brief');
  await modal.locator('.dialog-foot .primary').click();
  await page.locator('#auth-login-password').fill(value);
  await page.locator('[data-auth-submit]').click();
  const source = page.locator('#md-source');
  await expect(source).toHaveValue('Local brief');
  await page.locator('[data-action=saveDraft]').click();
  const approve = page.locator('[data-action=approveVersion]');
  await approve.click();
  await modal.locator('.dialog-foot .primary').click();
  await expect(page.locator('#work .form-error:visible')).toBeVisible();
  const tree = page.locator('.doc-tree .menu-item');
  await expect(tree).toHaveCount(11);
  for (let i=0;i<11;i++) {
    await tree.nth(i).click();
    await source.fill('## Item '+i+'\n**Safe** <img src=x onerror=alert(1)>');
  }
  await page.evaluate(id => {location.hash = '#/p/'+id+'/kanban';},projectId);
  await expect(page.locator('.board-page')).toBeVisible();
  await page.evaluate(id => {location.hash = '#/p/'+id+'/prd';},projectId);
  await tree.last().click();
  await expect(source).toHaveValue(/Item 10/);
  await page.locator('[data-action=docMode][data-value=split]').click();
  await expect(page.locator('#md-output strong')).toHaveText('Safe');
  await expect(page.locator('#md-output img')).toHaveCount(0);
  await page.locator('[data-action=saveDraft]').click();
  await approve.click();
  await modal.locator('.dialog-foot .primary').click();
  await expect(source).toHaveCount(0);
  await expect(page.locator('#md-output h3')).toHaveText('Item 0');
  await page.locator('[data-action=studioTab][data-value=versions]').first().click();
  await expect(page.locator('.version-row')).toHaveCount(2);
  await page.locator('.version-row').last().locator('button').click();
  await expect(page.locator('#md-output')).toHaveText('Local brief');
  await page.evaluate(id=>{location.hash='#/p/'+id+'/prototype';},projectId);
  await page.locator('[data-action=createProto]').click();
  await modal.locator('#field-name').fill('Map home');
  await modal.locator('#field-path').fill('map-home');
  await modal.locator('.primary').click();
  await page.setViewportSize({width:1440,height:900});
  const viewport=page.locator('.ed-artboard');
  await expect(viewport).toHaveAttribute('data-width','1280');
  const splitter=page.locator('[data-ed-split=left]');
  const right=page.locator('[data-ed-split=right]');
  const box=await right.boundingBox();
  expect(box).toBeTruthy();
  await page.mouse.move(box!.x+3,box!.y+20);
  await page.mouse.down();
  await page.mouse.move(box!.x-13,box!.y+20);
  await page.mouse.up();
  await expect(right).toHaveAttribute('aria-valuenow','300');
  await splitter.press('ArrowRight');
  await expect(page.locator('.ed-left')).toHaveCSS('width','252px');
  await splitter.press('Home');
  await expect(splitter).toHaveAttribute('aria-valuenow','196');
  await page.setViewportSize({width:390,height:844});
  await expect(page.locator('.ed-left')).toBeHidden();
  await expect(page.locator('.ed-right')).toBeHidden();
  await expect(viewport).toHaveCSS('width','300px');
  await expect(viewport).toHaveCSS('height','150px');
  await page.locator('[data-action=edToggleLeft]').click();
  await expect(page.locator('.ed-left')).toBeVisible();
  await page.setViewportSize({width:1440,height:900});
  await expect(page.locator('.ed-right')).toBeVisible();
  await page.locator('#ed-zoom').selectOption({label:'150%'});
  const panTool=page.locator('[data-action=edPan]');
  const canvas=page.locator('#ed-viewport');
  const offset=()=>canvas.evaluate(node=>[node.scrollLeft,node.scrollTop]);
  async function dragCanvas(){
    await canvas.scrollIntoViewIfNeeded();
    const bounds=await canvas.boundingBox();
    await page.mouse.move(bounds!.x+180,bounds!.y+160);
    await page.mouse.down();
    await page.mouse.move(bounds!.x+120,bounds!.y+120);
    await page.mouse.up();
  }
  await panTool.click();
  await expect(panTool).toHaveAttribute('aria-pressed','true');
  await dragCanvas();
  expect(await offset()).toEqual([60,40]);
  await page.keyboard.press('Escape');
  await expect(panTool).toHaveAttribute('aria-pressed','false');
  await canvas.focus();
  await page.keyboard.down('Space');
  await dragCanvas();
  await page.keyboard.up('Space');
  expect(await offset()).toEqual([120,80]);
  await dragCanvas();
  expect(await offset()).toEqual([120,80]);
  await panTool.click();
  await page.locator('[data-action=edDevice][data-value=mobile]').click();
  await expect(panTool).toHaveAttribute('aria-pressed','false');
  await expect(page.locator('#ed-zoom-label')).toHaveText('100%');
  await expect(viewport).toHaveAttribute('data-width','390');
  await page.locator('[data-action=edLeftTab][data-value=components]').click();
  await page.locator('#layer-text').fill('Atlas offline');
  await page.locator('[data-action=addLayer]').click();
  await expect(page.locator('#ed-frame h2')).toHaveText('Atlas offline');
  await page.locator('[data-action=saveVersion]').click();
  await expect(page.locator('.version-row')).toHaveCount(1);
  await page.locator('.version-row button').click();
  await expect(page.locator('.version-chip')).toHaveText('v3');
  await expect(page.locator('.version-chip')).toHaveAccessibleName(/^v3 · (Draft revision history|Riwayat revisi draf)$/);
  await page.locator('[data-action=studioTab][data-value=preview]').click();
  await expect(viewport).toBeVisible();
  await page.locator('.version-chip').click();
  await expect(page.locator('.version-row')).toHaveCount(1);
  await page.evaluate(id=>{location.hash='#/p/'+id+'/kanban';},projectId);
  await expect(page.locator('.board-page')).toBeVisible();
  await page.evaluate(id=>{location.hash='#/p/'+id+'/prototype';},projectId);
  await expect(page.locator('#ed-frame h2')).toHaveText('Atlas offline');
  expect(await (await page.request.get('/api/v1/projects/'+path[2]+'/prototypes')).json()).toEqual([]);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await page.evaluate(id=>{location.hash='#/p/'+id+'/wiki';},projectId);
  await page.locator('[data-action=newWiki]').click();
  await modal.locator('#field-name').fill('Navigation');
  await modal.locator('#field-markdown').fill('## Atlas offline');
  await modal.locator('.primary').click();
  await expect(page.locator('#md-output h3')).toHaveText('Atlas offline');
  const editWiki=page.locator('[data-action=editWiki]');
  await editWiki.click();
  await page.locator('#md-source').fill('## Cartography');
  await page.locator('[data-action=docMode][data-value=split]').click();
  await expect(page.locator('#md-output h3')).toHaveText('Cartography');
  let staleStatus=0;
  await page.route('**/wiki/*/versions',async route=>{
    if(route.request().method()!=='POST')return route.continue();
    const written=await route.fetch();
    staleStatus=(await route.fetch()).status();
    await route.fulfill({response:written});
  },{times:1});
  await editWiki.click();
  await expect.poll(()=>staleStatus).toBe(409);
  await expect(page.locator('#save-label')).toHaveText(/Saved locally|Tersimpan lokal/);
  await expect(page.locator('.doc-toolbar .segments.icons-only button')).toHaveCount(3);
  await expect(page.locator('#wiki-status .pill.planned')).toContainText(/Draft|Draf/);
  await expect(page.locator('.doc-meta')).toContainText(/References|Referensi/);
  await expect(page.locator('.doc-meta')).toContainText(/Implementation evidence|Bukti implementasi/);
  await expect(page.locator('.doc-meta')).not.toContainText(/Versions|Riwayat versi/);
  await expect(page.locator('.doc-meta button[data-action=route]')).toBeVisible();
  await page.locator('#wiki-q').fill('Cartography');
  await page.locator('#wiki-q').press('Enter');
  await expect(page.locator('#wiki-tree')).toContainText('Navigation · v2');
  await page.locator('[data-action=wikiHistory]').click();
  await expect(page.locator('dialog[open] [data-action=wikiVersion]')).toHaveCount(2);
  await page.locator('dialog[open] [data-action=wikiVersion]').last().click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await expect(page.locator('#md-output h3')).toHaveText('Atlas offline');
  await expect(editWiki).toBeDisabled();
  expect(await (await page.request.get('/api/v1/projects/'+path[2]+'/wiki')).json()).toEqual([]);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await page.evaluate(id=>{location.hash='#/p/'+id+'/roadmap';},projectId);
  await page.setViewportSize({width:390,height:844});
  const mapUrl='/api/v1/projects/'+projectId+'/roadmap';
  await page.locator('[data-action=generateMap]').click();
  const savePhase=modal.locator('.dialog-foot .primary');
  await modal.locator('#field-name').fill('Plan Atlas');
  await modal.locator('#field-goal').fill('Local maps');
  await modal.locator('#field-req').fill('REQ-1');
  await modal.locator('#field-criteria').fill('Works offline');
  await modal.locator('#field-start').fill('2028-03-01');
  await savePhase.click();
  await expect(modal.locator('[role=alert]')).toBeVisible();
  await modal.locator('#field-end').fill('2028-03-15');
  await savePhase.click();
  await expect(page.locator('.phase-bar')).toHaveCount(1);
  await page.locator('[data-action=mapMode]').last().click();
  await expect(page.locator('.table-mode .phase-name')).toContainText('Plan Atlas');
  await page.locator('[data-action=publishMap]').click();
  await savePhase.click();
  await expect(page.locator('[data-action=taskPlan]')).toBeVisible();
  await page.reload();
  await expect(page.locator('.phase-name')).toContainText('Plan Atlas');
  const published=await (await page.request.get(mapUrl)).json();
  expect(published.draft).toBe(false);
  expect(published.history[0].prd_id).toBe((await (await page.request.get(prdUrl+'/versions')).json())[0].id);
  expect((await (await page.request.get('/api/v1/projects/'+path[2]+'/roadmap')).json()).phases).toEqual([]);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  if (matrix || process.env.CREWBIT_COMPARE_ROADMAP === '1'){
    test.setTimeout(300000);
    await (await import('./compare-shell')).compareShell(page,true,'roadmap');
  }
  await page.evaluate(id=>{location.hash='#/p/'+id+'/prd';},projectId);
  await expect(page.locator('#md-output h3')).toHaveText('Item 0');
  await page.reload();
  await expect(page.locator('#md-output h3')).toHaveText('Item 0');
  const snapshots = await (await page.request.get(prdUrl+'/versions')).json();
  expect(snapshots[0].schema_version).toBe(2);
  expect(snapshots[0].approved_at).toBeTruthy();
  expect(snapshots[1].approved_at).toBeNull();
  expect(snapshots[0].sections.testing_strategy).toContain('Item 10');
  expect((await (await page.request.get('/api/v1/projects/'+path[2]+'/prd/versions')).json())).toEqual([]);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  if (shell || matrix || process.env.CREWBIT_COMPARE_PRD === '1') {
    test.setTimeout(300000);
    await (await import('./compare-shell')).compareShell(page,true,'prd');
  }
  // Seed an approved pre-0008 snapshot only in the isolated Playwright database.
  const legacy = path[2]!;
  execFileSync('python3',['-c',`
import os,sys,sqlite3,hashlib,json
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
assert d.name.startswith('crewbit-e2e-')
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
with db:
    doc,=db.execute("SELECT id FROM prd_documents WHERE project_id=? AND current_version_id IS NULL",(sys.argv[1],)).fetchone()
    raw=json.dumps(dict(problem='Legacy map',users='Pilots',security='Offline'),sort_keys=True,separators=(',',':'))
    db.execute("INSERT INTO prd_versions(id,document_id,version_no,sections_json,digest,source,approved_at,created_at) VALUES('old-prd',?,1,?,?,'manual',4,3)",(doc,raw,hashlib.sha256(raw.encode()).hexdigest()))
    db.execute("UPDATE prd_documents SET current_version_id='old-prd',status='approved' WHERE id=?",(doc,))
`,legacy]);
  await page.evaluate(id => {location.hash = '#/p/'+id+'/prd';},legacy);
  const convert = page.locator('[data-action=convertPrd]');
  await convert.click();
  await page.keyboard.press('Escape');
  const legacyUrl = '/api/v1/projects/'+legacy+'/prd';
  const before = await (await page.request.get(legacyUrl+'/versions')).json();
  expect(before).toHaveLength(1);
  expect(before[0].schema_version).toBe(1);
  await convert.click();
  await modal.locator('.dialog-foot .primary').click();
  await page.locator('#auth-login-password').fill(value);
  await page.locator('[data-auth-submit]').click();
  await convert.click();
  await modal.locator('.dialog-foot .primary').click();
  await expect(source).toHaveValue('Legacy map');
  await expect(page.locator('#work details')).toContainText('Pilots');
  const after = await (await page.request.get(legacyUrl+'/versions')).json();
  expect(after).toHaveLength(2);
  expect(after[1]).toEqual(before[0]);
  expect(after[0].approved_at).toBeNull();
  expect(after[0].digest).not.toBe(before[0].digest);
  expect(after[0].sections.security_requirements).toBe('Offline');
  expect(after[0].preserved).toEqual({users:'Pilots'});
  if (matrix || process.env.CREWBIT_COMPARE_PROTO === '1'){
    test.setTimeout(300000);
    await page.evaluate(id=>{location.hash='#/p/'+id+'/prototype';},projectId);
    await expect(page.locator('#ed-frame h2')).toHaveText('Atlas offline');
    await (await import('./compare-shell')).compareShell(page,true,'prototype');
  }
  if (matrix || process.env.CREWBIT_COMPARE_WIKI === '1'){
    test.setTimeout(300000);
    await page.evaluate(id=>{location.hash='#/p/'+id+'/wiki';},projectId);
    await expect(page.locator('#md-output h3')).toHaveText('Cartography');
    await (await import('./compare-shell')).compareShell(page,true,'wiki');
  }
});

async function libraryFixture(page:import('@playwright/test').Page,baseURL:string,prefix:string){
  const origin=new URL(baseURL).origin;
  const status=await page.request.get('/api/v1/auth/status');
  expect(status.ok()).toBe(true);
  if(!(await status.json()).initialized){
    const setup=await page.request.post('/api/v1/auth/setup',{headers:{origin},data:{password:ownerSecret}});
    expect(setup.ok()).toBe(true);
  }
  const login=await page.request.post('/api/v1/auth/login',{headers:{origin},data:{password:ownerSecret}});
  expect(login.ok()).toBe(true);
  const headers={origin,'X-CSRF-Token':(await login.json()).csrf_token};
  async function create(slug:string):Promise<string>{
    const r=await page.request.post('/api/v1/projects',{headers,data:{name:slug,slug}});
    expect(r.status()).toBe(201);
    return (await r.json()).id;
  }
  const projectId=await create(prefix+'-atlas');
  const legacy=await create(prefix+'-other');
  return {projectId,legacy,origin,headers};
}

test('SCM: repository, pull requests, task links and delivery isolation',async({page,baseURL})=>{
  const {projectId,legacy,origin}=await libraryFixture(page,baseURL!,'scm');
  const value=ownerSecret;
  const modal=page.locator('dialog[open]');
  await page.goto('/#/p/'+projectId+'/repository');
  async function checkBreadcrumb(){
    await expect(page.locator('.sys-breadcrumb > span').first()).toHaveText('scm-atlas');
    await expect(page.locator('.sys-breadcrumb [aria-current=page]')).toHaveText(await page.locator('.git-work h1').innerText());
  }
  const scm='/api/v1/projects/'+projectId+'/scm';
  await expect(page.locator('.git-work .empty')).toBeVisible();
  await expect(page.locator('.git-work .empty h3')).toHaveText(/Connect the project repository before linking issues or branches\.|Siapkan repositori proyek sebelum menautkan issue atau branch\./);
  await expect(page.locator('.page-heading .btn')).toHaveText(/Connect project repository|Siapkan repositori proyek/);
  await expect(page.locator('.studio-alert .notice')).toContainText(/GitHub status is unverified until a repository is connected\.|Hubungkan repositori proyek sebelum menautkan issue atau branch\./);
  await checkBreadcrumb();
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  if (matrix || process.env.CREWBIT_COMPARE_SCM === '1'){
    test.setTimeout(300000);
    await (await import('./compare-shell')).compareShell(page,true,'repository');
    await page.evaluate(id=>{location.hash='#/p/'+id+'/pull-requests';},projectId);
    await expect(page.locator('#git-list .empty')).toBeVisible();
    await expect(page.locator('#git-list .empty p')).toHaveText(/Start a task, then submit the Crew’s changes for review\.|Mulai tugas, lalu ajukan perubahan Crew untuk ditinjau\./);
    await expect(page.locator('#git-list .empty .btn')).toHaveText(/Open Kanban|Buka Kanban/);
    await expect(page.locator('#git-filter-state option')).toHaveCount(10);
    await expect(page.locator('#git-filter-state option[value=requested]')).toHaveText(/Awaiting approval|Menunggu persetujuan/);
    await checkBreadcrumb();
    await (await import('./compare-shell')).compareShell(page,true,'pull-requests');
  }
  const login=await page.request.post('/api/v1/auth/login',{headers:{origin},data:{password:value}});
  const owner={origin,'X-CSRF-Token':(await login.json()).csrf_token};
  const data={issue_key:'#19',branch_name:'issue/19-atlas',base_branch:'development',head_sha:'a'.repeat(40)};
  const url=scm+'/pull-requests';
  expect((await page.request.post(url,{headers:{origin},data})).status()).toBe(403);
  expect((await page.request.post(url,{headers:owner,data})).status()).toBe(202);
  expect((await page.request.post(url,{headers:owner,data})).status()).toBe(409);
  expect(await (await page.request.get('/api/v1/projects/'+legacy+'/scm/pull-requests')).json()).toEqual([]);
  expect((await page.request.post(scm+'/connect',{headers:owner,data:{
    repository_owner:'fixture',repository_name:'atlas',actor_login:'offline',policy_verified:true
  }})).status()).toBe(200);
  await page.evaluate(id=>{location.hash='#/p/'+id+'/repository';},projectId);
  await page.reload();
  await expect(page.locator('.git-panel h2').first()).toHaveText('fixture/atlas');
  await expect(page.locator('.git-line').last()).toContainText('development');
  await expect(page.locator('.git-line')).toHaveCount(2);
  await page.locator('.git-stats [data-value="pull-requests"]').click();
  const pr=page.locator('[data-action=prInfo]');
  await expect(pr).toContainText('issue/19-atlas');
  await checkBreadcrumb();
  await page.locator('#git-query').fill('missing');
  await page.locator('[data-action=gitClear]').click();
  await page.locator('#git-filter-state').selectOption('merged');
  await expect(pr).toHaveCount(0);
  await page.locator('#git-filter-state').selectOption('requested');
  await pr.click();
  await expect(modal).toContainText(data.head_sha);
  await page.keyboard.press('Escape');
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  for(const route of ['issues','branches']){
    await page.evaluate(({id,route})=>{location.hash='#/p/'+id+'/'+route;},{id:projectId,route});
    await expect(page.locator('#git-list .empty')).toBeVisible();
    await checkBreadcrumb();
    if (matrix || process.env.CREWBIT_COMPARE_TRACKING === '1'){
      test.setTimeout(300000);
      await (await import('./compare-shell')).compareShell(page,true,route);
    }
  }
  // The isolated store has no provider; seed recorded task links only.
  execFileSync('python3',['-c',`
import os,sys,sqlite3
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
assert d.name.startswith('crewbit-e2e-')
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
with db:
    for n in range(1,15):
        db.execute("INSERT INTO roadmap_tasks(id,project_id,title,lane,priority,status,external_issue_key,external_branch_key,created_at,updated_at) VALUES(?,?,?,'planned',?,'draft',?,?,?,?)",('link-'+str(n),sys.argv[1] if n<14 else sys.argv[2],'Local link '+str(n),'critical' if n==1 else 'low','#'+str(n),'issue/'+str(n)+'-map',n,n))
`,projectId!,legacy]);
  await page.reload();
  const branches=page.locator('#git-list [data-action=gitBranch]');
  await expect(branches).toHaveCount(12);
  await expect(branches.first()).toContainText('issue/13-map');
  await page.locator('[data-action=gitRules]').click();
  await expect(modal).toContainText('development');
  await page.keyboard.press('Escape');
  await page.locator('[data-action=gitPage]').last().click();
  await expect(branches).toHaveCount(1);
  await page.locator('#git-query').fill('issue/14-map');
  await expect(branches).toHaveCount(0);
  await page.locator('[data-action=gitClear]').click();
  await branches.first().click();
  await expect(modal).toContainText('Local link 13');
  await modal.locator('[data-action=task]').click();
  await expect(page.locator('dialog.task-detail[open]')).toContainText('Local link 13');
  await page.keyboard.press('Escape');
  await page.evaluate(id=>{location.hash='#/p/'+id+'/issues';},projectId);
  await page.locator('#git-filter-order').selectOption('asc');
  const issues=page.locator('#git-list [data-action=gitIssue]');
  await expect(issues.first()).toContainText('Local link 1');
  await page.locator('#git-filter-kind').selectOption('critical');
  await expect(issues).toHaveCount(1);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await issues.click();
  await expect(modal).toContainText('issue/1-map');
  await page.keyboard.press('Escape');
  await page.locator('.git-work [data-action=newTask]').click();
  await expect(modal.locator('#field-title')).toBeVisible();
  await page.keyboard.press('Escape');
  const deliveryBase='/api/v1/projects/'+projectId;
  for(const route of ['ci','releases']){
    await page.evaluate(({id,route})=>{location.hash='#/p/'+id+'/'+route;},{id:projectId,route});
    await expect(page.locator('#git-list .empty')).toBeVisible();
    if(route==='ci'){
      await expect(page.locator('.git-strip')).toHaveText(/GitHub Actions · (Not verified · repository unknown|Belum diverifikasi · hanya data lokal)/);
      await expect(page.locator('#git-list .empty p')).toHaveText(/Open a pull request to queue checks for its latest commit\.|Buka pull request untuk menjadwalkan pemeriksaan commit terbaru\./);
    }else{
      await expect(page.locator('.git-release-summary small').first()).toHaveText(/Production version|Versi produksi/);
      await expect(page.locator('.git-release-summary h2').first()).toHaveText(/None|Tidak ada/);
      await expect(page.locator('.git-release-summary .pill')).toHaveText(/Local only|Lokal saja/);
      await expect(page.locator('.notice.neutral')).toContainText(/Merge a pull request into development before creating a release\.|Gabungkan pull request ke development sebelum membuat rilis\./);
    }
    await checkBreadcrumb();
    if (matrix || process.env.CREWBIT_COMPARE_DELIVERY === '1'){
      test.setTimeout(300000);
      await (await import('./compare-shell')).compareShell(page,true,route);
    }
  }
  // Only the isolated E2E store receives synthetic provider observations.
  execFileSync('python3',['-c',`
import os,sys,sqlite3
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
assert d.name.startswith('crewbit-e2e-')
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
with db:
    db.execute('UPDATE scm_connections SET repository_id=29 WHERE project_id=?',(sys.argv[1],))
    cid,rev=db.execute('SELECT id,row_version FROM scm_connections WHERE project_id=?',(sys.argv[1],)).fetchone()
    for rid,version in [(29,rev),(30,rev),(29,rev+2)]:
        for kind,label,status in [('ci','Atlas workflow','failed'),('release','v1.2.3','published')]:
            db.execute('INSERT INTO scm_delivery_observations VALUES(?,?,?,?,?,?,?,?,?,?)',(cid,version,rid,kind,'42',label,'development','b'*40,status,1))
`,projectId!]);
  await page.reload();
  const release=page.locator('[data-action=gitRelease]');
  await expect(release).toHaveText(/v1[.]2[.]3/);
  await expect(page.locator('.git-release-summary')).toContainText('v1.2.3');
  await expect(page.locator('[data-action=gitDraft]')).toBeDisabled();
  await page.locator('#git-filter-state').selectOption('draft');
  await expect(release).toHaveCount(0);
  await page.locator('[data-action=gitClear]').click();
  await page.locator('#git-query').fill('bbbbbbbbbb');
  await release.click();
  await modal.evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)).then(() => true));
  await expect(modal.locator('.gate .pill')).toHaveText(Array(4).fill(/Not verified|Belum diverifikasi/));
  await expect(modal.locator('.git-branches')).toContainText('development');
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await expect(modal).toContainText('b'.repeat(40));
  await page.keyboard.press('Escape');
  await page.evaluate(id=>{location.hash='#/p/'+id+'/ci';},projectId);
  const run=page.locator('[data-action=gitRun]');
  await expect(run).toContainText('Atlas workflow');
  await page.locator('#git-filter-period').selectOption('7');
  await expect(run).toHaveCount(0);
  await page.locator('[data-action=gitClear]').click();
  await page.locator('#git-filter-state').selectOption('failed');
  await expect(run).toHaveCount(1);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  for(const suffix of ['/ci/runs','/releases']){
    expect(await (await page.request.get(deliveryBase+suffix)).json()).toHaveLength(1);
    expect(await (await page.request.get('/api/v1/projects/'+legacy+suffix)).json()).toEqual([]);
  }
  const renewed=await page.request.post('/api/v1/auth/login',{headers:{origin},data:{password:value}});
  expect((await page.request.post(scm+'/connect',{headers:{origin,'X-CSRF-Token':(await renewed.json()).csrf_token},
    data:{repository_owner:'fixture',repository_name:'other',actor_login:'offline',policy_verified:true}})).status()).toBe(200);
  for(const suffix of ['/ci/runs','/releases']){
    expect(await (await page.request.get(deliveryBase+suffix)).json()).toEqual([]);
  }
  await page.setViewportSize({width:390,height:844}); // breadcrumbs only render in the compact layout (#140)
  await page.locator('.sys-breadcrumb [data-value=projects]').click();
  await expect(page).toHaveURL(/#\/projects$/);
});

test('native Knowledge: mobile revision, scoped search, restore and Wiki isolation',async({page,baseURL})=>{
  await page.setViewportSize({width:390,height:844});
  const {projectId,legacy,headers}=await libraryFixture(page,baseURL!,'knowledge');
  expect((await page.request.post('/api/v1/projects/'+projectId+'/wiki',{headers,data:{title:'Separate',markdown:'Wiki only'}})).status()).toBe(201);
  await page.goto('/#/knowledge');
  const modal=page.locator('dialog[open]');
  const newNote=page.locator('[data-action=kNewNote]');
  await expect(newNote).toBeEnabled();
  await newNote.click();
  await page.locator('#auth-login-password').fill(ownerSecret);
  await page.locator('[data-auth-submit]').click();
  await newNote.click();
  await modal.locator('#field-title').fill('Atlas native');
  await modal.locator('#field-body').fill('## Archipelago');
  await modal.locator('.primary').click();
  const reader=page.locator('.k-note-body');
  await expect(reader).toContainText('Archipelago');
  await expect(page.locator('#k-scope option').first()).toHaveText(/Global · /);
  await page.locator('.k-note-entry').click();
  await expect(modal).toContainText('Archipelago');
  await expect(modal.locator('.notice')).toContainText(/Validate this draft|Validasi draf ini/);
  await expect(modal.locator('dl .pair')).toHaveCount(3);
  await expect(modal.locator('dl .pair').nth(1)).toContainText(/Unavailable|Belum tersedia/);
  await expect(modal.locator('details summary')).toContainText('—');
  await expect(modal.locator('[aria-label="Archive"], [aria-label="Arsipkan"]')).toBeDisabled();
  await modal.locator('details > summary').click();
  await expect(modal.locator('details p')).toBeVisible();
  await modal.locator('[data-action=kNoteEdit]').click();
  await modal.locator('#field-body').fill('## Meridian');
  let replay=0;
  await page.route('**/knowledge/notes/*/draft',async route=>{
    const saved=await route.fetch();
    replay=(await route.fetch()).status();
    await route.fulfill({response:saved});
  },{times:1});
  await modal.locator('.primary').click();
  await expect(reader).toContainText('Meridian');
  expect(replay).toBe(409);
  await page.locator('#library-query').fill('Archipelago');
  await expect(page.locator('#k-results .empty')).toBeVisible();
  await page.locator('#k-results [data-action=kReset]').click();
  await expect(page.locator('#library-query')).toBeFocused();
  await expect(page.locator('.k-note-entry .small')).toHaveText('Meridian');
  await page.locator('#library-query').fill('Meridian');
  await expect(reader).toContainText('Meridian');
  await page.locator('.k-note-entry').click();
  await modal.locator('[data-action=kNoteHistory]').click();
  await modal.locator('summary').last().click();
  await modal.locator('[data-action=kRestoreNote]').click();
  await modal.locator('.primary').click();
  await expect(reader).toContainText('v3');
  await expect(reader).toContainText('Archipelago');
  await page.locator('#k-scope').selectOption(projectId!);
  await expect(page.locator('#k-results .empty')).toBeVisible();
  await newNote.click();
  await modal.locator('#field-title').fill('Private atlas');
  await modal.locator('#field-body').fill('## Equatorial');
  await modal.locator('.primary').click();
  await expect(reader).toContainText('Equatorial');
  await expect(page.locator('.k-note-entry .small')).toHaveText('Equatorial');
  await page.locator('#library-query').fill('Archipelago');
  await page.locator('#k-results [data-action=kReset]').click();
  await expect(page.locator('#k-scope')).toHaveValue(projectId);
  await expect(page.locator('.k-note-entry .small')).toHaveText('Equatorial');
  const library='/api/v1/knowledge/notes';
  const noteId=(await (await page.request.get(library+'?project_id='+projectId)).json())[0].id;
  expect((await page.request.get(library+'/'+noteId+'/versions')).status()).toBe(404);
  expect((await page.request.get(library+'/'+noteId+'/versions?project_id='+legacy)).status()).toBe(404);
  const wikiBase='/api/v1/projects/'+projectId+'/wiki';
  expect((await page.request.get(wikiBase+'/'+noteId+'/versions')).status()).toBe(404);
  expect(await (await page.request.get(wikiBase+'/search?q=Equatorial')).json()).toEqual([]);
  expect(await (await page.request.get(wikiBase)).json()).toHaveLength(1);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  if (matrix || process.env.CREWBIT_COMPARE_KNOWLEDGE === '1'){
    test.setTimeout(300000);
    await page.locator('#k-scope').selectOption('');
    await expect(page.locator('.k-note-body')).toContainText('Archipelago');
    await (await import('./compare-shell')).compareShell(page,true,'knowledge');
  }
});

test('catalog: immutable drafts, pin CAS and archived project coverage',async({page,baseURL,request})=>{
  const url='/api/v1/templates';
  for(const path of [url,'/api/v1/history'])expect((await request.get(path)).status()).toBe(401);
  const {projectId,legacy,origin,headers}=await libraryFixture(page,baseURL!,'catalog');
  const data={title:'Atlas architecture',category:'architecture',markdown:'Private map'};
  expect((await page.request.post(url,{headers:{origin},data})).status()).toBe(403);
  expect((await page.request.post(url,{headers,data:{...data,markdown:' '}})).ok()).toBe(false);
  expect(await (await page.request.get(url)).json()).toEqual([]);
  if (matrix || process.env.CREWBIT_COMPARE_CATALOG === '1'){
    test.setTimeout(300000);
    for(const route of ['history','templates']){
      await page.goto('/#/'+route);
      await expect(page.locator('#k-results .empty')).toBeVisible();
      await (await import('./compare-shell')).compareShell(page,false,route);
    }
  }
  await page.goto('/#/templates');
  await expect(page.locator('#kl-status')).toBeDisabled();
  await expect(page.locator('#kl-status option')).toHaveText(['All statuses','Validated','Draft','Deprecated']);
  await expect(page.locator('#kl-sort option')).toHaveText(['Recently updated','Name A–Z']);
  await expect(page.locator('[data-action=kFilters]')).toHaveText('Filters');
  const create=page.locator('[data-action=kCreate]');
  await create.click();
  await page.locator('#auth-login-password').fill(ownerSecret);
  await page.locator('[data-auth-submit]').click();
  await create.click();
  const modal=page.locator('dialog[open]');
  await modal.locator('#field-title').fill(data.title);
  await modal.locator('#field-body').fill(data.markdown);
  await modal.locator('.btn.primary').click();
  const card=page.locator('.k-card-main');
  await expect(card).toContainText(data.title);
  await page.locator('[data-action=kView][data-value=list]').click();
  await expect(page.locator('.k-mode-list .k-card-main')).toContainText(data.title);
  await page.locator('[data-action=kPins]').click();
  await page.locator('#k-results > .empty [data-action=kReset]').click();
  await expect(page.locator('#library-query')).toBeFocused();
  const [first]=await (await page.request.get(url)).json();
  await page.locator('.k-star').click();
  await expect(page.locator('.k-star')).toHaveAttribute('aria-pressed','true');
  await card.click();
  await modal.locator('[data-action=kEdit]').click();
  await modal.locator('#field-body').fill('Updated map');
  await modal.locator('.btn.primary').click();
  await expect(card).toContainText('v2');
  const endpoint=url+'/'+first.id;
  const versions=await (await page.request.get(endpoint+'/versions')).json();
  expect(versions.map((v:{markdown:string})=>v.markdown)).toEqual(['Updated map',data.markdown]);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  const session=await page.request.post('/api/v1/auth/login',{headers:{origin},data:{password:ownerSecret}});
  const owner={origin,'X-CSRF-Token':(await session.json()).csrf_token};
  expect((await page.request.patch(endpoint,{headers:owner,data:{row_version:first.row_version,title:'Replay',markdown:'stale'}})).status()).toBe(409);
  expect(await (await page.request.get(endpoint+'/versions')).json()).toEqual(versions);
  const project='/api/v1/projects/'+projectId;
  const row=await (await page.request.get(project)).json();
  expect((await page.request.post(project+'/archive',{headers:owner,data:{row_version:row.row_version}})).status()).toBe(200);
  await page.setViewportSize({width:390,height:844});
  await page.goto('/#/history');
  await expect(page.locator('.k-hname').filter({hasText:'catalog-atlas'})).toBeVisible();
  await page.locator('#library-query').fill('missing-project-xyz');
  await page.locator('#k-results > .empty [data-action=kReset]').click();
  await expect(page.locator('#library-query')).toBeFocused();
  const history=await (await page.request.get('/api/v1/history')).json();
  expect(history.some((h:{id:string})=>h.id===legacy)).toBe(false);
  await page.locator('.k-hname').filter({hasText:'catalog-atlas'}).click();
  await expect(modal.locator('dd')).toHaveCount(6);
  await page.keyboard.press('Escape');
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
});

test('automation: manual drafts, isolated revisions and no activation',async({page,request,baseURL})=>{
  const {origin,headers}=await libraryFixture(page,baseURL!,'automation');
  const kinds=['agents','skills','workflows'];
  const input={name:'Map',content:'Plan',category:'custom'};
  for(const kind of kinds){
    const url='/api/v1/'+kind;
    expect((await request.get(url)).status()).toBe(401);
    expect((await page.request.post(url,{headers:{origin},data:input})).status()).toBe(403);
  }
  for(const content of ['a\n\nb','x'.repeat(201),Array(33).fill('x').join('\n')]){
    const r=await page.request.post('/api/v1/workflows',{headers,data:{...input,category:'delivery',content}});
    expect([400,422]).toContain(r.status());
  }
  if (matrix || process.env.CREWBIT_COMPARE_AUTOMATION === '1'){
    test.setTimeout(300000);
    for(const kind of kinds){
      await page.goto('/#/'+kind);
      await expect(page.locator('.aw-page .empty')).toBeVisible();
      await (await import('./compare-shell')).compareShell(page,false,kind);
    }
  }
  await page.goto('/#/skills');
  await expect(page.locator('.aw-page .empty h3')).toHaveText(/No skills yet|Belum ada skill/);
  await expect(page.locator('.aw-page .empty')).toContainText(/import SKILL.md|impor SKILL.md/);
  await expect(page.locator('.aw-page .empty [data-action=skImport]')).toBeDisabled();
  await expect(page.locator('#sk-scope')).toBeEnabled();
  await expect(page.locator('#sk-sort option:checked')).toHaveText(/Last activity|Aktivitas terakhir/);
  await page.goto('/#/workflows');
  await expect(page.locator('.aw-page .empty h3')).toHaveText(/No results|Tidak ada hasil/);
  await expect(page.locator('#wf-trigger')).toBeEnabled();
  await page.locator('#wf-trigger').selectOption('schedule');
  await expect(page.locator('.aw-page .empty')).toBeVisible();
  await expect(page.locator('.aw-page [data-action=wfReset]')).toBeVisible();
  await page.goto('/#/agents');
  await page.locator('[data-action=agNew]').click();
  await page.locator('#auth-login-password').fill(ownerSecret);
  await page.locator('[data-auth-submit]').click();
  const modal=page.locator('dialog[open]');
  for(const [i,kind] of kinds.entries()){
    await page.setViewportSize({width:i===1?390:1440,height:900});
    await page.evaluate(k=>{location.hash='#/'+k;},kind);
    const prefix=['ag','sk','wf'][i]!;
    await page.locator('[data-action='+prefix+'New]').click();
    await modal.locator('#field-name').fill(kind+' atlas');
    await modal.locator('#field-content').fill('Review\nPlan');
    await modal.locator('.btn.primary').click();
    if(kind==='agents'){
      const card=page.locator('.aw-card-main');
      await expect(card).toContainText('agents atlas');
      await expect(page.locator('[data-action=agQuick]')).toBeDisabled();
      await expect(page.locator('.aw-team-row')).not.toHaveCount(0);
      await page.locator('[data-action=agView][data-value=list]').click();
      await expect(card).toHaveCount(0);
    }else{
      const card=page.locator('.aw-card-main');
      await expect(card).toContainText(kind+' atlas');
      await expect(page.locator('[data-action='+prefix+'View][data-value=cards]')).toHaveAttribute('aria-pressed','true');
      if(kind==='workflows') await expect(page.locator('[data-action=wfRunNow]').first()).toBeDisabled();
      await page.locator('[data-action='+prefix+'View][data-value=list]').click();
      await expect(card).toHaveCount(0);
    }
    const link=page.locator('.aw-agent-link');
    await expect(link).toContainText('v1');
    await link.click();
    await modal.locator('[data-action='+prefix+'Edit]').click();
    await modal.locator('#field-content').fill('Review\nVerify');
    await modal.locator('.btn.primary').click();
    await expect(link).toContainText('v2');
    await page.locator('#'+prefix+'-query').fill('absent');
    await expect(link).toHaveCount(0);
    await page.locator('[data-action='+prefix+'Reset]').click();
    await expect(link).toBeVisible();
    if(kind==='agents'){
      expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
      await page.setViewportSize({width:390,height:844});
      await page.locator('[data-action=agView][data-value=cards]').click();
      const card=page.locator('.aw-card-main');
      await expect(card).toContainText('v2');
      await card.click();
      await expect(modal).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(modal).toBeHidden();
      expect(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth)).toBe(true);
    }
    expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  }
  const login=await page.request.post('/api/v1/auth/login',{headers:{origin},data:{password:ownerSecret}});
  const fresh={origin,'X-CSRF-Token':(await login.json()).csrf_token};
  for(const kind of kinds){
    const url='/api/v1/'+kind;
    const [item]=await (await page.request.get(url)).json();
    expect(item.steps).toBe(kind==='workflows'?2:0);
    const data={...input,category:item.category,row_version:1};
    expect((await page.request.patch(url+'/'+item.id,{headers:fresh,data})).status()).toBe(409);
    const versions=await (await page.request.get(url+'/'+item.id+'/versions')).json();
    expect(versions.map((v:{content:string})=>v.content)).toEqual(['Review\nVerify','Review\nPlan']);
    const other=kind==='skills'?'agents':'skills';
    expect((await page.request.get('/api/v1/'+other+'/'+item.id+'/versions')).status()).toBe(404);
  }
  expect(await (await page.request.get('/api/v1/agent-adapters')).json()).toMatchObject({manual_mode:true,configured:[]});
});

test('monitoring: manual registry and privacy-bounded recovery signals',async({page,request,baseURL})=>{
  const url='/api/v1/recovery/incidents';
  expect((await request.get(url)).status()).toBe(401);
  await libraryFixture(page,baseURL!,'monitor');
  await page.goto('/#/health');
  await expect(page.locator('#mh-agents .empty')).toBeVisible();
  await expect(page.locator('.mon-page .page-heading h1')).toHaveText('Crew Health');
  await expect(page.locator('#mh-agents .empty p')).toContainText(/Configure an optional Engine|Konfigurasikan Engine opsional/);
  await expect(page.locator('.mon-chips .mon-chip')).toHaveCount(8);
  await expect(page.locator('.mon-chips .mon-chip:disabled')).toHaveCount(8);
  await expect(page.locator('.mon-chips .mon-chip')).toContainText([/Active/,/Idle/,/Running/,/Waiting/,/Stalled/,/Recovering/,/Offline/,/Failed/]);
  await expect(page.locator('#mh-provider-title')).toHaveText(/Provider & model availability|Ketersediaan provider & model/);
  await expect(page.locator('.mon-provider-grid .mon-provider')).toHaveCount(0);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  if (matrix || process.env.CREWBIT_COMPARE_MONITOR === '1'){
    test.setTimeout(300000);
    await (await import('./compare-shell')).compareShell(page,false,'health');
  }
  await page.locator('[data-action=mhIncidents]').click();
  await expect(page.locator('#rc-body .empty')).toBeVisible();
  const metrics=page.locator('#rc-body .mon-kpi .num');
  await expect(metrics).toHaveText(['0','—','—','—']);
  await expect(page.locator('#rc-body .mon-kpi small')).toHaveText([/^(Active|Aktif)$/,/^Recovering$|^Dalam pemulihan$/,/^Resolved$|^Terselesaikan$/,/^Recovery success rate$|^Tingkat keberhasilan pemulihan$/]);
  await expect(page.locator('#rc-body .mon-kpi span:not(.tile-icon)')).toHaveText([
    /^Failed, paused or lease-expired signals$|^Gagal, dijeda, atau masa sewa habis$/,
    /^Recovery status unavailable$|^Status pemulihan tidak tersedia dari server$/,
    /^No verified resolution history available$|^Riwayat penyelesaian tidak tersedia$/,
    /^30-day outcomes unavailable$|^Hasil 30 hari tidak ada$/
  ]);
  await expect(page.locator('#rc-q')).toHaveAttribute('placeholder',/^Search incidents, Crew or tasks$|^Cari insiden, Crew, atau tugas$/);
  await expect(page.locator('#rc-status option:disabled')).toHaveText(/^Incident state: n\/a$|^Status insiden – n\/a$/);
  await expect(page.locator('.mon-flow-card .meta')).toHaveText(/^Reference only: recovery policy, watchdog timing and retry limits are unavailable$|^Hanya referensi: kebijakan pemulihan, jeda watchdog, dan batas percobaan tidak tersedia$/);
  await expect(page.locator('.mon-section .od-row small')).toHaveText(/^Provider health, circuit status and rate windows are unavailable\. Quota and billing data are not exposed; job signals do not indicate provider availability\.$|^Kesehatan provider, status circuit, dan jendela rate limit tidak tersedia\. Kuota dan tagihan hanya ditampilkan bila ada; selain itu ditandai belum tersedia\.$/);
  await expect(page.locator('#rc-body .mon-flow li.todo')).toHaveCount(9);
  await expect(page.locator('.rc-provider-table thead th')).toHaveCount(7);
  await expect(page.locator('.rc-provider-table tbody tr')).toHaveCount(0);
  if (matrix || process.env.CREWBIT_COMPARE_MONITOR === '1'){
    await (await import('./compare-shell')).compareShell(page,false,'recovery');
  }
  execFileSync('python3',['-c',`
import os,sqlite3
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
assert d.name.startswith('crewbit-e2e-')
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
with db:
    for n,(status,lease) in enumerate([('running',1),('paused',None),('failed',None),('running',9999999999999),('queued',None),('succeeded',None)]):
        db.execute("""INSERT INTO execution_jobs(id,idempotency_key,kind,payload_json,status,max_attempts,lease_expires_at,last_error,created_at,updated_at)
        VALUES(?,?, 'private-kind','{"private":true}',?,3,?,'private-error',1,?)""",('signal-'+str(n),'private-'+str(n),status,lease,n))
`]);
  const jobs=await (await page.request.get(url)).json();
  expect(jobs.map((j:{status:string})=>j.status)).toEqual(['failed','paused','lease_expired']);
  expect(JSON.stringify(jobs)).not.toContain('private');
  await page.setViewportSize({width:390,height:844});
  await page.locator('[data-value=live][data-action=monStream]').click();
  await expect(page.locator('.rc-inc-link')).toHaveCount(3);
  await page.locator('[data-value=paused][data-action=monStream]').click();
  await page.locator('#rc-status').selectOption('lease_expired');
  await expect(page.locator('.rc-inc-link')).toHaveText('signal-0');
  await expect(metrics).toHaveText(['3','—','—','—']);
  await expect(page.locator('#rc-incident-title .count')).toHaveText('1');
  await page.locator('.rc-inc-link').click();
  await expect(page.locator('dialog[open]')).toContainText('0/3');
  await page.keyboard.press('Escape');
  await page.locator('#rc-q').fill('signal-2');
  await page.locator('[data-action=rcReset]').click();
  await expect(page.locator('.rc-inc-link')).toHaveCount(3);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  expect(await (await page.request.get(url)).json()).toEqual(jobs);
});

test('usage: precise project receipts, privacy, scope and replay',async({page,request,baseURL})=>{
  const {projectId,legacy,headers,origin}=await libraryFixture(page,baseURL!,'usage');
  const path=(id:string)=>'/api/v1/projects/'+id+'/usage/';
  const summary=async(id=projectId)=>(await page.request.get(path(id)+'summary')).json();
  expect((await request.get(path(projectId)+'summary')).status()).toBe(401);
  expect(await summary()).toEqual([]);
  await page.goto('/#/usage');
  await expect(page.locator('.page-heading h1')).toHaveText('Token & Cost');
  await expect(page.locator('.mon-page-desc')).toContainText('local usage ledger');
  await page.locator('#us-project').selectOption(projectId);
  await expect(page.locator('#us-body .empty')).toBeVisible();
  await expect(page.locator('#us-body .empty h3')).toHaveText('No usage records in this range');
  await expect(page.locator('[data-action=usRange]:disabled')).toHaveCount(4);
  await expect(page.locator('.us-filterbar select:disabled')).toHaveCount(3);
  await expect(page.locator('.mon-kpi')).toHaveCount(4);
  await expect(page.locator('.mon-kpi small')).toHaveText(['Total tokens · All dates with recorded usage','Estimated cost','Cached tokens','Avg. per completed task']);
  await expect(page.locator('.mon-kpi').nth(1)).toContainText('Estimate · not an invoice · 0 requests');
  await expect(page.locator('[data-action=usReset]')).toHaveText('Reload usage data');
  await expect(page.locator('[data-action=usBudgetModal]')).toBeDisabled();
  await expect(page.locator('.us-budget')).toContainText('usage-atlas');
  await expect(page.locator('.us-budget h2')).toHaveText('Budget protection');
  await expect(page.locator('.us-budget > .od-row:first-child small')).toContainText('Budget period and enforcement unavailable. Costs are estimates, not provider invoices.');
  await expect(page.locator('.us-percent strong')).toHaveText('n/a');
  await expect(page.locator('.us-life-step')).toHaveCount(5);
  await expect(page.locator('.us-life-step small')).toHaveText(['—','Warning and critical thresholds have no setting','Notification state unavailable','Policy evaluation unavailable','—']);
  if (matrix || process.env.CREWBIT_COMPARE_USAGE === '1'){
    test.setTimeout(300000);
    await (await import('./compare-shell')).compareShell(page,false,'usage');
    await page.locator('#us-project').selectOption(projectId);
  }
  const data={confirmed:true,provider:'fixture',model:'test',request_id:'req-one',input_tokens:100,output_tokens:12,cost_micros:1234567,currency:'USD',occurred_at:1000};
  const post=async(change:Record<string,unknown>={},id=projectId)=>(await page.request.post(path(id)+'events',{headers,data:{...data,...change}})).status();
  expect((await page.request.post(path(projectId)+'events',{headers:{origin},data})).status()).toBe(403);
  expect(await post({confirmed:false})).toBe(400);
  expect(await post({cost_micros:-1})).toBe(400);
  expect(await post({currency:null})).toBe(400);
  expect(await post({job_id:'missing'})).toBe(404);
  expect((await Promise.all([post(),post()])).sort()).toEqual([201,204]);
  expect(await post({cost_micros:0})).toBe(409);
  expect(await post({},legacy)).toBe(409);
  expect(await post({request_id:'req-two',cost_micros:1})).toBe(201);
  expect(await summary()).toEqual([{pricing_source:'owner_import',currency:'USD',consumed_units:'1234568',requests:2,input_tokens:'200',output_tokens:'24'}]);
  await page.locator('[data-action=usReset]').click();
  await expect(page.locator('#us-project')).toHaveValue(projectId);
  await expect(page.locator('.mon-kpi').first()).toContainText('200 input · 24 output');
  await expect(page.locator('.mon-kpi').nth(1)).toContainText(/· 2 requests?/);
  await expect(page.locator('.mon-kpi .num').first()).toHaveText('224');
  await expect(page.locator('.mon-kpi .num').nth(1)).toHaveText(/USD 1[.,]234568/);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  expect(await post({request_id:'req-free',cost_micros:0,currency:'EUR'})).toBe(201);
  expect(await post({request_id:'req-unknown',cost_micros:null,currency:null})).toBe(201);
  expect((await summary()).map((r:{consumed_units:string|null})=>r.consumed_units)).toEqual([null,'0','1234568']);
  await page.reload();
  await page.locator('#us-project').selectOption(projectId);
  await expect(page.locator('#us-body tbody tr')).toHaveCount(3);
  await expect(page.locator('.mon-kpi .num').nth(1)).toHaveText('—');
  await page.locator('#us-project').selectOption(legacy);
  await expect(page.locator('#us-body .empty')).toBeVisible();
  expect(await summary(legacy)).toEqual([]);
});

test('telemetry: scoped transitions, bounded private logs and queue observations',async({page,request,baseURL})=>{
  const {projectId,legacy}=await libraryFixture(page,baseURL!,'telemetry');
  const logs=(id:string)=>'/api/v1/projects/'+id+'/logs';
  const resources='/api/v1/resources/current';
  for(const url of [logs(projectId),resources])expect((await request.get(url)).status()).toBe(401);
  const before=await (await page.request.get(resources)).json();
  expect(before.database_bytes).toBeGreaterThan(0);
  await page.goto('/#/logs');
  await page.locator('#lg-project').selectOption(projectId);
  await expect(page.locator('#lg-results .empty')).toBeVisible();
  if (matrix || process.env.CREWBIT_COMPARE_TELEMETRY === '1'){
    test.setTimeout(300000);
    const {compareShell}=await import('./compare-shell');
    await compareShell(page,false,'logs');
    await page.goto('/#/p/'+projectId+'/resources');
    await compareShell(page,false,'resources');
    await page.goto('/#/logs');
    await page.locator('#lg-project').selectOption(projectId);
    await expect(page.locator('#lg-results .empty')).toBeVisible();
  }
  execFileSync('python3',['-c',`
import os,sqlite3,sys
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
assert d.name.startswith('crewbit-e2e-')
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
with db:
    db.execute("""INSERT INTO execution_jobs(id,idempotency_key,kind,payload_json,status,max_attempts,created_at,updated_at,last_error)
        VALUES('job-test','private-key','private-kind','{"private":true}','queued',2,1,1,'private-error')""")
    db.execute("UPDATE execution_jobs SET project_id=? WHERE id='job-test'",(sys.argv[1],))
    db.execute("UPDATE execution_jobs SET status='running',attempts=1 WHERE id='job-test'")
    db.execute("UPDATE execution_jobs SET checkpoint_units=2 WHERE id='job-test'")
    db.execute("UPDATE execution_jobs SET status='failed' WHERE id='job-test'")
    db.executemany("""INSERT INTO execution_jobs(id,idempotency_key,kind,payload_json,status,max_attempts,created_at,updated_at,project_id)
        VALUES(?1,?1,'private','{}','queued',1,1,1,?2)""",[('fixture-'+str(n),sys.argv[2]) for n in range(205)])
`,projectId,legacy]);
  const rows=await (await page.request.get(logs(projectId))).json();
  expect(rows.map((r:{status:string})=>r.status)).toEqual(['failed','running','queued']);
  expect(JSON.stringify(rows)).not.toContain('private');
  const other=await (await page.request.get(logs(legacy))).json();
  expect(other).toHaveLength(200);
  expect(other[0].job_id).toBe('fixture-204');
  await page.locator('[data-action=lgToggle]').click();
  await expect(page.locator('.lg-main')).toHaveCount(3);
  await page.locator('#lg-level').selectOption('error');
  await page.locator('.lg-main').click();
  await expect(page.locator('.lg-detail')).toBeVisible();
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await page.locator('[data-action=lgAdv]').click();
  await page.locator('#lg-date').fill('2099-12-31');
  await expect(page.locator('[data-action=lgExport]')).toBeDisabled();
  await page.locator('#lg-results [data-action=lgReset]').click();
  await expect(page.locator('#lg-date')).toHaveValue('');
  await expect(page.locator('#lg-level')).toHaveValue('');
  await expect(page.locator('#lg-project')).toHaveValue(projectId);
  await expect(page.locator('.lg-main')).toHaveCount(3);
  await expect(page.locator('.lg-detail')).toHaveCount(0);
  await page.locator('#lg-project').selectOption(legacy);
  await expect(page.locator('.lg-main')).toHaveCount(20);
  await page.locator('.lg-pager button').last().click();
  await expect(page.locator('.lg-main').first()).toContainText('fixture-184');
  const snapshot=page.waitForResponse(r=>r.url().endsWith(resources)&&r.ok());
  await page.goto('/#/resources');
  const queueCounts=page.locator('.rs-kpis .mon-kpi').last().locator('b + span');
  await expect(queueCounts).toContainText(new RegExp('(Waiting|Menunggu) '+(before.queued+205)+' ·'));
  const observed=await (await snapshot).json();
  await expect(page.locator('.page-heading h1')).toHaveText(/^(Resource Monitor|Monitor Resource)$/);
  await expect(page.locator('.page-heading .pill')).toContainText('Offline');
  await expect(page.locator('[data-action="rsPerf"]')).toContainText(/Performance mode: Disabled|Mode performa: Nonaktif/);
  await expect(page.locator('[data-action="rsThresholds"]')).toHaveText(/Thresholds|Ambang/);
  await expect(page.locator('.rs-guard-stats')).toHaveCount(0);
  await expect(page.locator('.rs-guard .mon-flow li')).toHaveCount(6);
  await expect(page.locator('.rs-guard [aria-current],.rs-guard .done')).toHaveCount(0);
  await expect(page.locator('.rs-worker')).toHaveCount(1);
  await expect(page.locator('.rs-worker')).toContainText(/Unavailable|Tidak tersedia/);
  await expect(page.locator('.rs-worker')).not.toContainText('Hermes');
  await expect(page.locator('[data-action="rsCleanup"]')).toBeDisabled();
  await expect(page.locator('[data-action="rsSpike"]')).toBeDisabled();
  const size=await page.locator('.rs-break .rs-kv-row b').nth(2).innerText();
  expect(size.replace(/[^0-9]/g,'')).toBe(String(observed.database_bytes));
  await expect(page.locator('.rs-chart-panel svg')).toHaveCount(2);
  await expect(page.locator('.rs-chart-panel:last-child .rs-stale .rs-chart')).toHaveCount(1);
  await expect(page.locator('.rs-qbar title')).toContainText(String(before.queued+205));
  await page.locator('#rs-body summary').click();
  await page.keyboard.press("Tab");
  await expect(page.locator("#rs-body .mon-table-wrap")).toBeFocused();
  const sampleRows=page.locator('#rs-body tbody tr');
  await expect(sampleRows).toHaveCount(1);
  await page.locator('[data-action="rsConnect"]').click();
  await expect(sampleRows).toHaveCount(2);
  await page.locator('[data-action="rsConnect"]').click();
  await expect(sampleRows.last().locator('td').nth(3)).toHaveText(String(before.queued+205));
  await expect(page.locator('.rs-qbar')).toHaveCount(2);
  await expect(page.locator('.rs-toolbar .pill.neutral')).toBeVisible();
  await expect(page.locator('.rs-kpis b')).toHaveText(['—','—','—','— / —']);
  expect((await queueCounts.innerText()).match(/[0-9]+/g)?.map(Number)).toEqual([observed.running,observed.queued,observed.paused]);
  await page.locator('[data-action="rsRefresh"]').click();
  await expect(sampleRows).toHaveCount(3);
  await expect(page.locator('.rs-offline strong')).toBeVisible();
  await expect(page.locator('.rs-meter[aria-hidden="true"] > .progress:empty')).toHaveCount(3);
  await expect(page.locator('.rs-kpis [aria-valuenow]')).toHaveCount(0);
  const initialViewport=page.viewportSize();
  for(const width of [1280,1024,390,360]){
    await page.setViewportSize({width,height:800});
    const cards=await page.locator('.rs-kpis .mon-kpi').evaluateAll(nodes=>nodes.map(node=>node.getBoundingClientRect().bottom));
    expect(cards).toHaveLength(4);
    expect(cards[0]).toEqual(cards[1]);
    expect(cards[2]).toEqual(cards[3]);
    const chart=await page.locator('.rs-main-grid').boundingBox();
    expect(chart?.y).toBeGreaterThan(Math.max(...cards));
    for(const selector of ['.rs-toolbar','.rs-offline','.rs-kpis']){
      const overflow=await page.locator(selector).evaluate(el=>el.scrollWidth-el.clientWidth);
      expect(overflow,selector+' at '+width).toBeLessThanOrEqual(1);
    }
  }
  if(initialViewport)await page.setViewportSize(initialViewport);
  await expect(page.locator('[data-action="rsConnect"]')).toBeEnabled();
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
});

registerUiRegressionTests();
registerFixedNavTests();
registerGlobalHeaderTests();
registerBreadcrumbTests();
registerBottomNavTests();
registerIntegrationTests();
registerSettingsLayoutTests();
registerButtonLogoTests();
registerModalTests();
registerBannerTests();
registerIntegrationRuntimeTests();

test('system: inbox persistence, manual registry and scoped appearance revision',async({page,request,baseURL})=>{
  const {projectId,headers,origin}=await libraryFixture(page,baseURL!,'system');
  const settings='/api/v1/settings/appearance', inbox='/api/v1/notifications';
  for(const url of [settings,inbox])expect((await request.get(url)).status()).toBe(401);
  await page.goto('/#/integrations');
  await expect(page.locator('#ig-results .sys-card')).not.toHaveCount(0);
  if (matrix || process.env.CREWBIT_COMPARE_SYSTEM === '1'){
    test.setTimeout(300000);
    const {compareShell}=await import('./compare-shell');
    for(const route of ['integrations','notifications','settings']){
      await page.goto('/#/'+route);
      await compareShell(page,false,route);
    }
    await page.goto('/#/integrations');
  }
  const cards=page.locator('#ig-results .sys-card');
  const registry=await (await page.request.get('/api/v1/agent-adapters')).json();
  expect(registry.configured).toEqual([]);
  await expect(page.locator('#ig-results .sys-group-head')).toHaveCount(6);
  await expect(page.locator('.sys-band .num')).toHaveText(['0','0',String(await cards.count())]);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await page.locator('#ig-search').fill('open_code');
  await expect(cards).toHaveCount(1);
  await expect(cards).toContainText('OpenCode');
  await page.locator('[data-action=igView][data-value=active]').click();
  await expect(cards).toHaveCount(0);
  await page.locator('[data-action=igReset]').click();
  await page.locator('#field-ig-category').selectOption('models');
  await expect(page.locator('#ig-group-runtime')).toHaveCount(0);
  await expect(page.locator('#ig-group-models')).toBeVisible();
  await page.locator('[data-action=igView][data-value=available]').click();
  // providers can now be set up (T20): the three protocol entries are available
  await expect(cards).toHaveCount(3);
  await page.locator('#field-ig-category').selectOption('');
  const setup=(await (await page.request.get('/api/v1/integrations')).json()).kinds.filter((k:{supported:boolean})=>k.supported).length;
  await expect(cards).toHaveCount(setup);
  await page.locator('#ig-search').fill('hermes');
  const inspect=page.locator('[data-action=igInspect][data-value=hermes]');
  await inspect.click();
  await expect(page.locator('dialog.ig-inspect[open]')).toContainText('MCP');
  await page.keyboard.press('Escape');
  await expect(page.locator('dialog.ig-inspect[open]')).toHaveCount(0);
  await expect(page.locator('#ig-results .sys-card')).toHaveCount(1);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  execFileSync('python3',['-c',`
import os,sqlite3,sys
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
assert d.name.startswith('crewbit-e2e-')
db=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
with db:
    db.execute("""INSERT INTO execution_jobs(id,idempotency_key,kind,payload_json,status,max_attempts,created_at,updated_at,project_id)
        VALUES('notice-job','notice-key','private','{"private":true}','failed',2,1,1,?)""",(sys.argv[1],))
`,projectId]);
  const notices=async()=>(await page.request.get(inbox)).json();
  const item=(await notices())[0];
  expect(item.job_id).toBe('notice-job');
  expect(JSON.stringify(item)).not.toContain('private');
  const change={sequence:item.sequence,action:'read'};
  expect((await page.request.patch(inbox,{headers:{origin},data:change})).status()).toBe(403);
  for(const action of ['read','read','archive','restore']){
    expect((await page.request.patch(inbox,{headers,data:{...change,action}})).status()).toBe(200);
    expect((await notices())[0]).toMatchObject({is_read:true,archived:action==='archive'});
  }
  await page.goto('/#/notifications');
  await page.locator('#nf-search').fill('notice-job');
  await expect(page.locator('.sys-item')).toHaveAttribute('data-read','true');
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  const data={theme:'light',locale:'id',revision:0};
  expect((await page.request.patch(settings,{headers:{origin},data})).status()).toBe(403);
  expect((await page.request.patch(settings,{headers,data:{...data,theme:'invalid'}})).status()).toBe(400);
  expect((await page.request.patch(settings,{headers,data})).status()).toBe(200);
  expect((await page.request.patch(settings,{headers,data})).status()).toBe(409);
  await page.goto('/#/settings');
  await page.reload();
  await expect(page.locator('.sys-setting-card')).toBeVisible();
  await expect(page.locator('.sys-heading h1')).toHaveText('Pengaturan');
  await expect(page.locator('.sys-heading .sys-eyebrow')).toContainText('Administrasi ruang kerja');
  await expect(page.locator('.sys-heading .page-heading .pill')).toHaveCount(0);
  await expect(page.locator('.sys-setting-card > .sys-section > p.muted')).toContainText('Hanya bahasa yang disimpan.');
  await expect(page.locator('label[for=field-st-name]')).toContainText(/Nama ruang kerja\s*\*/);
  await expect(page.locator('html')).toHaveAttribute('lang','id');
  await expect(page.locator('html')).toHaveAttribute('data-theme','light');
  const fields=page.locator('.sys-setting-card .field');
  await expect(fields).toHaveCount(8);
  await expect(fields.locator('input:disabled, select:disabled, select[aria-disabled=true]')).toHaveCount(7);
  await expect(page.locator('#field-st-branding')).toHaveAttribute('aria-disabled','true');
  await expect(page.locator('#field-st-branding')).toHaveAttribute('tabindex','-1');
  await page.locator('#field-st-language').selectOption('en');
  await expect(page.locator('#field-st-theme, #st-preview, .sys-swatch')).toHaveCount(0);
  await expect(page.locator('#st-draft-status')).toHaveText('Perubahan belum disimpan');
  await page.locator('[data-action=stCancel]').click();
  await expect(page.locator('#st-draft-status')).toHaveText('Nilai tersimpan di ruang kerja ini');
  await expect(page.locator('#field-st-language')).toHaveValue('id');
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  for(const [tab,count,stars] of [['execution',10,5],['development',9,0],['knowledge',7,3],['security',4,1],['storage',2,1]] as const){
    await page.locator('[data-action=stTab][data-value='+tab+']').click();
    await expect(fields.locator('input:disabled, select:disabled, select[aria-disabled=true]')).toHaveCount(count);
    await expect(fields.locator('.required')).toHaveCount(stars);
    await expect(page.locator('[data-action=stSave]')).toBeDisabled();
    expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  }
  await page.locator('[data-action=stTab][data-value=execution]').click();
  await expect(page.locator('#field-st-fallbackPolicy').locator('xpath=..')).toContainText('Model cadangan tidak dapat mengulangi permintaan yang ditolak karena kebijakan atau izin.');
  await expect(page.locator('#field-st-fallbackPolicy')).toHaveAttribute('aria-describedby','hint-field-st-fallbackPolicy');
  await page.locator('[data-action=stTab][data-value=storage]').click();
  await expect(page.locator('#field-st-retention').locator('xpath=..')).toContainText('Retensi menghapus entri lama dari penampil log.');
  await expect(page.locator('#field-st-retention')).toHaveAttribute('aria-describedby','hint-field-st-retention');
  await expect(page.locator('[data-action=stPurge]')).toBeDisabled();
  await expect(page.locator('[data-action=stMigrate]')).toContainText('Tinjau migrasi ruang kerja');
  await expect(page.locator('[data-action=stRestore]')).toBeDisabled();
  await page.locator('.sys-setting-card [data-value=resources]').click();
  await expect(page).toHaveURL(/#\/resources$/);
  await page.goto('/#/settings');
  await page.locator('[data-action=stTab][data-value=about]').click();
  await expect(page.locator('.sys-setting-card dl')).toContainText('MIT');
  for(const label of ['Versi desain Crewbit','Versi backend','Kompatibilitas Engine','Informasi sistem','Ketersediaan pembaruan','Informasi lisensi']){
    await expect(page.locator('.sys-setting-card dl')).toContainText(label);
  }
  for(const [name,file] of [['Lucide','Lucide-LICENSE.txt'],['Manrope','Manrope-LICENSE.txt'],['JetBrains Mono','JetBrainsMono-LICENSE.txt']] as const){
    const link=page.locator('.sys-setting-card dl a', {hasText:name});
    await expect(link).toHaveAttribute('href','/assets/'+file);
    await expect(link).toHaveAttribute('download',file);
  }
  await expect(page.locator('.sys-setting-card .btn.quiet')).toContainText('Sistem desain');
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await page.locator('[data-action=stTab][data-value=knowledge]').click();
  await expect(page.locator('#field-st-vault').locator('xpath=..')).toContainText('Gunakan folder relatif seperti workspace/vault.');
  await expect(page.locator('#field-st-vault')).toHaveAttribute('aria-describedby','hint-field-st-vault');
  await expect(page.locator('.sys-setting-card section h2', {hasText:'Obsidian Vault'})).toBeVisible();
  await expect(page.locator('[data-action=stVault]')).toBeDisabled();
  await expect(page.locator('[data-action=stVault]')).toContainText('Tinjau sinkronisasi vault');
  for(const target of ['knowledge','recovery','integrations']){
    const tab=target==='knowledge'?'knowledge':'execution';
    await page.locator('[data-action=stTab][data-value='+tab+']').click();
    await page.locator('.sys-setting-card [data-value='+target+']').click();
    await expect(page).toHaveURL(new RegExp('#/'+target+'$'));
    await page.goto('/#/settings');
  }
  await page.locator('[data-action=stTab][data-value=appearance]').click();
  await expect(fields.locator('select:disabled, select[aria-disabled=true]')).toHaveCount(5);
  await expect(page.locator('#field-st-performance').locator('xpath=..')).toContainText('Kurangi animasi, gradasi, dan efek blur.');
  await expect(page.locator('#field-st-performance')).toHaveAttribute('aria-describedby','hint-field-st-performance');
  await page.locator('[data-action=stTheme][data-value=dark]').click();
  await page.locator('[data-action=stSave]').click();
  await page.locator('#auth-login-password').fill(ownerSecret);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
  await page.goto('/#/settings');
  await page.locator('[data-action=stTab][data-value=appearance]').click();
  await page.locator('[data-action=stTheme][data-value=dark]').click();
  await page.locator('[data-action=stSave]').click();
  await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
  expect(await (await page.request.get(settings)).json()).toEqual({...data,theme:'dark',revision:2});
  await page.goto('/#/notifications');
  await page.locator('#nf-search').fill('notice-job');
  await page.locator('[data-action=nfRead]').click();
  await expect(page.locator('.sys-item')).toHaveAttribute('data-read','false');
  const allRead=page.locator('[data-action=nfAllRead]');
  await expect(allRead).toBeDisabled();
  await page.locator('#field-nf-category').selectOption('execution');
  await page.locator('#field-nf-project').selectOption(projectId);
  await page.locator('#field-nf-severity').selectOption('paused');
  await page.locator('[data-action=nfClear]').click();
  await expect(page.locator('#nf-search')).toBeFocused();
  await expect(page.locator('.sys-toolbar select option:checked[value=""]')).toHaveCount(3);
  await allRead.click();
  await expect(allRead).toBeDisabled();
  await expect.poll(async()=> (await notices()).filter((n:{archived:boolean,is_read:boolean})=>!n.archived&&!n.is_read).length).toBe(0);
  await page.locator('#nf-search').fill('notice-job');
  await expect(page.locator('.sys-item')).toHaveAttribute('data-read','true');
  await page.locator('[data-action=nfFile]').click();
  await expect(page.locator('.sys-item')).toHaveCount(0);
  await page.locator('[data-action=nfView][data-value=archived]').click();
  await expect(page.locator('.sys-item')).toHaveCount(1);
  await page.goto('/#/settings');
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await page.locator('[data-action=stTab][data-value=security]').click();
  const form=page.locator('#auth-settings-form');
  const second=await request.post('/api/v1/auth/login',{headers:{origin},data:{password:ownerSecret}});
  expect(second.ok()).toBe(true);
  expect((await request.get(settings)).status()).toBe(200);
  const next=crypto.randomUUID();
  await form.locator('#auth-change-current').fill(ownerSecret);
  await form.locator('#auth-change-next').fill(next);
  await form.locator('#auth-change-confirm').fill(crypto.randomUUID());
  await form.locator('[data-auth-submit]').click();
  await expect(form.locator('#auth-change-confirm')).toHaveAttribute('aria-invalid','true');
  await form.locator('#auth-change-confirm').fill(next);
  expect((await new AxeBuilder({page}).analyze()).violations).toEqual([]);
  await form.locator('[data-auth-submit]').click();
  await expect(page.locator('#auth-login-password')).toBeVisible();
  expect((await page.request.get(settings)).status()).toBe(401);
  expect((await request.get(settings)).status()).toBe(401);
  await page.locator('#auth-login-password').fill(next);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
  await page.goto('/#/settings');
  await page.locator('[data-action=stTab][data-value=security]').click();
  await page.locator('.sys-setting-card [data-action=authSignOut]').click();
  await expect(page.locator('#auth-login-password')).toBeVisible();
  expect((await page.request.get(settings)).status()).toBe(401);
});
