import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { execFileSync } from 'node:child_process';
import { project, signIn, snap } from './ui-regressions';

// Crew Health & Recovery consolidation (#205). Registered from foundation.spec.ts (shared disposable server).
// Rows that the product only creates from real engines/providers (integrations, executions, events) are written straight
// into the disposable test database; everything the UI and API do with them is real. NOT live acceptance: no engine,
// provider or billable request is involved, and the happy-path Retry is covered by the Rust fixture tests.
const secret = process.env.CREWBIT_E2E_OWNER!;
type Json = Record<string, unknown>;

function py(script: string, arg: unknown = {}) {
  execFileSync('python3', ['-c', `
import os,sqlite3,sys,json
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
c=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
spec=json.loads(sys.argv[1])
c.execute('pragma foreign_keys=on')
${script}
c.commit()`, JSON.stringify(arg)]);
}
const SEED = `
now=spec['now']
for i in spec.get('integrations',[]):
    c.execute("insert into integrations(id,kind,name,config_json,enabled,status,details_json,last_probe_at,observed_version,created_at,updated_at) values(?,?,?,?,1,?,?,?,?,1,1)",
      (i['id'],i['kind'],i['id'],'{}',i['status'],json.dumps(i.get('details',{})),i.get('probe'),i.get('version')))
    for n,m in enumerate(i.get('models',[])): c.execute("insert into integration_models(integration_id,position,model_id) values(?,?,?)",(i['id'],n,m))
for m in spec.get('crew',[]):
    c.execute("insert into crew_members(id,name,role,description,responsibilities,enabled,engine_integration_id,brain_mode,brain_integration_id,brain_model,manager_id,creation_source,created_by_kind,created_by_id,created_at,updated_at) values(?,?,?,?,?,?,?,?,?,?,?,'human','owner','owner',1,1)",
      (m['id'],m['name'],m.get('role','Engineer'),m.get('desc',''),m.get('resp','Does the work.'),int(m.get('enabled',True)),m.get('engine'),'integration' if m.get('brain') else 'none',m.get('brain'),m.get('model'),m.get('manager')))
for e in spec.get('execs',[]):
    st=e['state']; js={'running':'running','completed':'succeeded','failed':'failed','interrupted':'failed','cancelled':'failed','queued':'queued'}[st]
    c.execute("insert into execution_jobs(id,idempotency_key,kind,payload_json,status,max_attempts,lease_expires_at,last_error,created_at,updated_at) values(?,?,'crew_execution','{}',?,1,?,?,?,?)",
      (e['id'],'seed-'+e['id'],js,now+600000 if st=='running' else None,e.get('code'),e['at'],e['at']))
    c.execute("insert into crew_executions(id,job_id,crew_id,crew_name,project_id,task_ref,engine_integration_id,engine_kind,brain_integration_id,model,compat_state,state,outcome_code,max_duration_s,max_requests,max_tokens,max_fallbacks,provider_requests,input_tokens,output_tokens,usage_basis,side_effects,requested_by,created_at,started_at,finished_at) values(?,?,?,?,?,?,?,?,?,?,'unverified',?,?,600,60,200000,1,?,?,?,?,?,'owner',?,?,?)",
      (e['id'],e['id'],e['crew'],e.get('crew_name','Crew'),e['project'],e.get('task'),e.get('engine','eng'),e.get('engine_kind','open_code'),e.get('brain','brain'),e.get('model','m1'),st,e.get('code'),e.get('req',0),e.get('inTok',0),e.get('outTok',0),e.get('basis','unavailable'),e.get('side','none'),e['at'],e['at'],None if st in('running','queued') else e['at']+1000))
    for k,det in e.get('events',[]):
        c.execute("insert into crew_execution_events(execution_id,crew_id,project_id,kind,detail_json,occurred_at) values(?,?,?,?,?,?)",(e['id'],e['crew'],e['project'],k,json.dumps(det),e['at']))
for n in spec.get('notes',[]):
    c.execute("insert into notifications(id,kind,severity,entity_id,summary,created_at,last_at,read_at,occurrences) values(?,?,?,?,?,?,?,NULL,1)",(n['id'],n['kind'],n.get('sev','warning'),n['entity'],n['summary'],now,now))
`;
const CLEAN = `
c.execute("update crew_members set manager_id=NULL, recruited_by=NULL")
c.execute("delete from crew_members")
c.execute("delete from integrations where id in (select value from json_each(?))",(json.dumps(spec['integrations']),))
c.execute("delete from notifications")`;
const wipeCrew = () => py(`
c.execute("update crew_members set manager_id=NULL, recruited_by=NULL")
c.execute("delete from crew_members")`);
const seed = (spec: Json) => py(SEED, { now: Date.now(), ...spec });
const clean = (ids: string[]) => py(CLEAN, { integrations: ids });

async function relogin(page: Page) {
  await page.context().clearCookies();
  await page.goto('/');
  await page.locator('#auth-login-password').fill(secret);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
}
async function headersFor(page: Page, origin: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
}
const tabs = (page: Page) => page.locator('[data-crew-tab]');
const INTEGRATIONS = [
  { id: 'eng-ok', kind: 'open_code', status: 'connected', details: { execution_ready: true }, probe: Date.now() - 60_000, version: '1.2.3' },
  { id: 'eng-down', kind: 'codex', status: 'unavailable', details: {}, probe: Date.now() - 3 * 86_400_000 },
  { id: 'brain-ok', kind: 'openai', status: 'connected', details: {}, probe: Date.now() - 60_000, models: ['m1'] },
];

export function registerCrewHealthTests() {
  test.describe('crew health & recovery (#205)', () => {
    test('Crew has exactly five tabs (Schedule added in #207), Members is the default, URLs and legacy routes work, Monitoring is reduced', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const id = await project(page, origin, 'ch-nav');
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/#/agents');
      await expect(tabs(page)).toHaveText(['Members', 'Organization', 'Health', 'Recovery', 'Schedule']);
      await expect(page.locator('[data-crew-tab=members]')).toHaveAttribute('aria-selected', 'true');
      await expect(page.locator('[data-action=crNew]')).toBeVisible();
      for (const t of ['organization', 'health', 'recovery', 'schedule']) {
        await page.locator(`[data-crew-tab=${t}]`).click();
        await expect(page).toHaveURL(new RegExp(`#/agents/${t}$`));
        await expect(page.locator('[data-crew-tab=' + t + ']')).toHaveAttribute('aria-selected', 'true');
        await expect(page.locator('[data-crew-tab-page=' + t + ']')).toBeVisible();
        await page.reload();
        await expect(page.locator('[data-crew-tab=' + t + ']')).toHaveAttribute('aria-selected', 'true');
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
      }
      await page.goBack(); // the last tab visited above was Schedule, so Back lands on Recovery
      await expect(page.locator('[data-crew-tab=recovery]')).toHaveAttribute('aria-selected', 'true');
      // keyboard: arrows move between tabs
      await page.locator('[data-crew-tab=recovery]').focus();
      await page.keyboard.press('ArrowRight');
      await expect(page.locator('[data-crew-tab=schedule]')).toBeFocused();
      await page.keyboard.press('Home');
      await expect(page.locator('[data-crew-tab=members]')).toHaveAttribute('aria-selected', 'true');
      // legacy Monitoring routes (also project scoped) resolve to the Crew tabs
      for (const [from, to] of [['#/health', 'health'], ['#/recovery', 'recovery'], [`#/p/${id}/health`, 'health'], [`#/p/${id}/recovery`, 'recovery']]) {
        await page.goto('/' + from);
        await expect(page).toHaveURL(new RegExp(`#/agents/${to}$`));
        await expect(page.locator('[data-crew-tab=' + to + ']')).toHaveAttribute('aria-selected', 'true');
      }
      // the primary bar and Monitoring: Crew stays under Workspace, Monitoring has three pages
      await expect(page.locator('.primary-nav > button')).toHaveText(['Workspace', 'Knowledge', 'Development', 'Monitoring', 'More']);
      await page.locator('.primary-nav [data-value=monitoring]').click();
      await expect(page.locator('.under-line .context-tabs button')).toHaveText(['Execution Logs', 'Token & Cost', 'Resource Monitor']);
      await page.goto('/#/agents/health');
      await expect(page.locator('.under-line .context-tabs [aria-current=page]')).toHaveText('Crew');
      // Schedule is an internal Crew tab only: never a primary or secondary navigation entry
      await expect(page.locator('.primary-nav').getByText(/Schedule|Jadwal/)).toHaveCount(0);
      await expect(page.locator('.under-line .context-tabs').getByText(/Schedule|Jadwal/)).toHaveCount(0);
      // Indonesian + light, every viewport: no horizontal overflow
      await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'id'); localStorage.setItem('crewbit.theme', 'light'); });
      for (const w of [1440, 1024, 768, 390, 320]) {
        await page.setViewportSize({ width: w, height: 900 });
        for (const t of ['', 'organization', 'health', 'recovery', 'schedule']) {
          await page.goto('/#/agents' + (t ? '/' + t : ''));
          await page.reload();
          await expect(tabs(page)).toHaveText(['Anggota', 'Organisasi', 'Kesehatan', 'Pemulihan', 'Jadwal']);
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${w} ${t}`).toBe(true);
        }
      }
      await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'en'); localStorage.setItem('crewbit.theme', 'dark'); });
    });

    test('Organization reflects persisted reporting lines, rejects cycles and links to the member', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      wipeCrew();
      try {
        await page.setViewportSize({ width: 1440, height: 900 });
        await page.goto('/#/agents/organization');
        await expect(page.locator('[data-org-owner]')).toBeVisible();
        await expect(page.locator('[data-org-empty]')).toBeVisible();
        seed({ crew: [
          { id: 'ceo', name: 'Ada CEO', role: 'CEO', resp: 'Sets direction.' }, { id: 'cto', name: 'Bo CTO', role: 'CTO', manager: 'ceo' },
          { id: 'be', name: 'Cy Backend', role: 'Engineer', manager: 'cto' }, { id: 'fe', name: 'Di Frontend', role: 'Engineer', manager: 'cto' },
          { id: 'qa', name: 'Ed QA', role: 'QA', manager: 'cto', enabled: false }, { id: 'solo', name: 'Fay Solo', role: 'Writer' } ] });
        await page.reload();
        const node = (id: string) => page.locator(`[data-org-node=${id}]`);
        await expect(page.locator('[data-org-node]')).toHaveCount(6);
        await expect(node('ceo').locator('> ul > [data-org-node=cto]')).toHaveCount(1);
        await expect(node('cto').locator('> ul > [data-org-node]')).toHaveCount(3);
        await expect(node('be').locator('> ul')).toHaveCount(0);
        await expect(node('cto').locator('> .co-card .pill', { hasText: '3 direct reports' })).toBeVisible();
        await expect(node('qa').locator('> .co-card .pill', { hasText: 'Disabled' })).toBeVisible();
        await expect(node('solo').locator('[data-crew-avatar]')).toHaveText('FA');
        // no invented members: exactly the persisted names
        expect((await page.locator('[data-org-node] .co-name').allInnerTexts()).sort()).toEqual(['Ada CEO', 'Bo CTO', 'Cy Backend', 'Di Frontend', 'Ed QA', 'Fay Solo']);
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
        // cycles cannot be stored, through the API or by a direct write
        const h = await headersFor(page, origin);
        const cto = await (await page.request.get('/api/v1/crew/cto')).json();
        const r = await page.request.patch('/api/v1/crew/ceo', { headers: h, data: { manager_id: 'cto', row_version: (await (await page.request.get('/api/v1/crew/ceo')).json()).row_version } });
        expect(r.status()).toBe(400);
        expect(JSON.stringify(await r.json())).toContain('CREW_MANAGER_CYCLE');
        expect(cto.manager_id).toBe('ceo');
        // the database trigger refuses the cycle even for a direct write: asserted explicitly (no unhandled traceback) and the
        // valid hierarchy must be unchanged afterwards
        py(`
before=c.execute("select id,manager_id from crew_members order by id").fetchall()
try:
    c.execute("update crew_members set manager_id='cto' where id='ceo'")
except sqlite3.IntegrityError as e:
    assert 'crew reporting cycle' in str(e), str(e)
else:
    raise SystemExit('the reporting-cycle trigger did not reject the write')
c.rollback()
assert c.execute("select id,manager_id from crew_members order by id").fetchall()==before, 'hierarchy changed'
assert c.execute("select manager_id from crew_members where id='cto'").fetchone()[0]=='ceo'`);
        // a click opens that member in the Members tab
        await node('be').locator('.co-name').click();
        await expect(page).toHaveURL(/#\/agents$/);
        await expect(page.locator('dialog[open] #cr-inspect-title')).toContainText('Cy Backend');
        await page.keyboard.press('Escape');
        // partial failure: the structure stays when only the status request fails
        await page.route('**/api/v1/crew-health*', r => r.fulfill({ status: 500, contentType: 'application/json', body: '{}' }));
        await page.goto('/#/agents/organization');
        await page.reload();
        await expect(page.locator('[data-org-status-error]')).toBeVisible();
        await expect(page.locator('[data-org-node]')).toHaveCount(6);
        await page.unroute('**/api/v1/crew-health*');
        for (const w of [1024, 768, 390, 320]) {
          await page.setViewportSize({ width: w, height: 900 });
          await page.goto('/#/agents/organization'); await page.reload();
          await expect(page.locator('[data-org-node]')).toHaveCount(6);
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${w}`).toBe(true);
        }
        await page.setViewportSize({ width: 1440, height: 900 });
        await snap(page, 'org-en-dark-1440');
      } finally { wipeCrew(); }
    });

    test('Health is Crew-centric: three independent dimensions, honest telemetry and independent failures', async ({ page, baseURL }) => {
      test.setTimeout(150_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const proj = await project(page, origin, 'ch-health');
      wipeCrew();
      const now = Date.now();
      const external: string[] = [];
      page.on('request', r => { if (!r.url().startsWith(origin)) external.push(r.url()); });
      try {
        seed({ integrations: INTEGRATIONS, crew: [
          { id: 'ready', name: 'Rhea Ready', engine: 'eng-ok', brain: 'brain-ok', model: 'm1', desc: 'Ships features.' },
          { id: 'down', name: 'Dax Down', engine: 'eng-down', brain: 'brain-ok', model: 'm1' },
          { id: 'draft', name: 'Dee Draft' },
          { id: 'off', name: 'Oz Off', enabled: false, engine: 'eng-ok', brain: 'brain-ok', model: 'm1' },
          { id: 'busy', name: 'Bea Busy', engine: 'eng-ok', brain: 'brain-ok', model: 'm1' } ],
          execs: [
            { id: 'x-run', crew: 'busy', crew_name: 'Bea Busy', project: proj, state: 'running', at: now - 90_000, task: 'T-7' },
            { id: 'x-fail', crew: 'ready', crew_name: 'Rhea Ready', project: proj, state: 'failed', code: 'ENGINE_EXIT_NONZERO', at: now - 3_600_000, req: 2, inTok: 100, outTok: 40, basis: 'measured' },
            { id: 'x-ok', crew: 'ready', crew_name: 'Rhea Ready', project: proj, state: 'completed', at: now - 7_200_000, req: 1, inTok: 10, outTok: 5, basis: 'measured' } ] });
        await page.setViewportSize({ width: 1440, height: 900 });
        await page.goto('/#/agents/health'); await page.reload();
        const card = (id: string) => page.locator(`[data-health-card=${id}]`);
        await expect(page.locator('[data-health-card]')).toHaveCount(5);
        const ov = async (k: string) => Number(await page.locator(`[data-ov=${k}]`).innerText());
        // aggregation equals the underlying records
        const api = await (await page.request.get('/api/v1/crew-health?limit=100')).json();
        expect(await ov('total')).toBe(5); expect(api.overview.total).toBe(5);
        expect(await ov('ready')).toBe(api.items.filter((i: Json) => (i.configuration as Json).state === 'ready').length);
        expect(await ov('working')).toBe(1);
        expect(await ov('idle')).toBe(3); // enabled and not working: ready, down, draft
        expect(await ov('incidents')).toBe(1);
        // three dimensions
        await expect(card('ready').locator('[data-h-config=ready]')).toBeVisible();
        await expect(card('ready').locator('[data-h-avail=available]')).toBeVisible();
        await expect(card('ready').locator('[data-h-activity=idle]')).toBeVisible();
        await expect(card('down').locator('[data-h-config=ready]')).toBeVisible();
        await expect(card('down').locator('[data-h-avail=unavailable]')).toBeVisible();
        await expect(card('draft').locator('[data-h-config=incomplete]')).toBeVisible();
        await expect(card('draft').locator('[data-h-avail=unknown]')).toBeVisible();
        await expect(card('off').locator('[data-h-config=disabled]')).toBeVisible();
        await expect(card('busy').locator('[data-h-activity=working]')).toBeVisible();
        // a failed historical execution is not permanent unavailability, and is reported as the latest outcome only
        await expect(card('ready').locator('[data-h-avail=available]')).toBeVisible();
        await expect(card('ready')).toContainText('Failed');
        await expect(card('ready').locator('[data-h-incidents="1"]')).toBeVisible();
        // complete configuration alone is not "working"
        await expect(card('down').locator('[data-h-activity=working]')).toHaveCount(0);
        // search and filters
        await expect(page.locator('#ch-query')).toHaveAttribute('placeholder', 'Search Crew Members');
        await page.locator('#ch-query').fill('dax');
        await expect(page.locator('[data-health-card]')).toHaveCount(1);
        await page.locator('[data-action=chReset]').first().click();
        await page.locator('#ch-avail').selectOption('unavailable');
        await expect(page.locator('[data-health-card]')).toHaveCount(1);
        await page.locator('#ch-avail').selectOption('');
        await page.locator('#ch-attention').selectOption('1');
        await expect(page.locator('[data-health-card]')).toHaveCount(api.items.filter((i: Json) => i.attention).length);
        await page.locator('#ch-attention').selectOption('');
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
        await snap(page, 'health-en-dark-1440');
        // detail: configuration, stored verification (not live), history and usage with honest unavailability
        await card('ready').locator('[data-action=chInspect]').click();
        const dlg = page.locator('dialog[open] [data-health-detail=ready]');
        await expect(dlg).toBeVisible();
        await expect(dlg.locator('[data-health-integrations]')).toContainText('Last verification passed');
        await expect(dlg.locator('[data-health-integrations]')).toContainText('1.2.3');
        await expect(dlg.locator('[data-health-history]')).toContainText('50%');
        await expect(dlg.locator('[data-health-usage]')).toContainText('Measured');
        await expect(dlg.locator('[data-health-usage]')).toContainText('Unavailable (no pricing recorded)');
        await expect(dlg.locator('[data-health-tools]')).not.toHaveText('…');
        await dlg.locator('[data-action=chOpenIntegration]').first().click();
        await expect(page).toHaveURL(/#\/integrations$/);
        // a Crew Member with no executions: tokens are unavailable, never zero; success rate is not invented
        await page.goto('/#/agents/health'); await page.reload();
        await card('draft').locator('[data-action=chInspect]').click();
        const d2 = page.locator('dialog[open] [data-health-detail=draft]');
        await expect(d2.locator('[data-health-usage]')).toContainText('No executions in this period');
        await expect(d2.locator('[data-health-usage]')).not.toContainText(/\b0\b/);
        await expect(d2.locator('[data-health-history]')).toContainText('Not enough data');
        await expect(d2.locator('[data-health-attention]')).toContainText(/Engine/);
        await snap(page, 'health-detail-en-dark-1440');
        await page.keyboard.press('Escape');
        // the stale (3 day old) failed verification of an unavailable engine is never shown as current health
        await card('down').locator('[data-action=chInspect]').click();
        await expect(page.locator('dialog[open] [data-health-integrations]')).toContainText('Last verification failed');
        await expect(page.locator('dialog[open] [data-health-integrations]')).toContainText('older than 24 h');
        await page.keyboard.press('Escape');
        // independent failures: detail request fails -> the list summary stays; incidents failing never hides health
        await page.route('**/api/v1/crew-health/ready', r => r.fulfill({ status: 500, contentType: 'application/json', body: '{}' }));
        await card('ready').locator('[data-action=chInspect]').click();
        await expect(page.locator('dialog[open] [data-health-detail-error]')).toBeVisible();
        await expect(page.locator('dialog[open] [data-health-detail=ready]')).toContainText('Configuration');
        await page.keyboard.press('Escape');
        await page.unroute('**/api/v1/crew-health/ready');
        await page.route('**/api/v1/crew-recovery/**', r => r.fulfill({ status: 500, contentType: 'application/json', body: '{}' }));
        await page.goto('/#/agents/health'); await page.reload();
        await expect(page.locator('[data-health-card]')).toHaveCount(5);
        await page.locator('[data-crew-tab=recovery]').click();
        await expect(page.locator('[data-recovery-error]')).toBeVisible();
        await page.locator('[data-crew-tab=health]').click();
        await expect(page.locator('[data-health-card]')).toHaveCount(5);
        await page.unroute('**/api/v1/crew-recovery/**');
        // health never contacts an external host (no provider probe)
        expect(external).toEqual([]);
        // layout, Indonesian and light theme
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'id'); localStorage.setItem('crewbit.theme', 'light'); });
        for (const w of [1024, 768, 390, 320]) {
          await page.setViewportSize({ width: w, height: 900 });
          await page.goto('/#/agents/health'); await page.reload();
          await expect(page.locator('[data-health-card]')).toHaveCount(5);
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${w}`).toBe(true);
          await snap(page, `health-id-light-${w}`);
        }
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
      } finally {
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'en'); localStorage.setItem('crewbit.theme', 'dark'); });
        clean(['eng-ok', 'eng-down', 'brain-ok']);
      }
    });

    test('Recovery shows real incidents, classifies eligibility, keeps history on review and refuses unsafe actions', async ({ page, baseURL }) => {
      test.setTimeout(180_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const proj = await project(page, origin, 'ch-rec');
      wipeCrew();
      const now = Date.now();
      const base = { crew: 'c1', crew_name: 'Ada', project: proj, engine: 'eng-ok', brain: 'brain-ok' };
      const execs: Json[] = [
        { ...base, id: 'i-rate', state: 'failed', code: 'BRAIN_REQUEST_FAILED', at: now - 1000, events: [['provider_request_failed', { class: 'rate_limited' }]] },
        { ...base, id: 'i-tool', state: 'failed', code: 'TOOL_NOT_AUTHORISED', at: now - 2000 },
        { ...base, id: 'i-safe', state: 'failed', code: 'SAFE_CONTINUATION_UNAVAILABLE', at: now - 3000 },
        { ...base, id: 'i-int', state: 'interrupted', code: 'RUNNER_LOST', at: now - 4000 },
        { ...base, id: 'i-bud', state: 'failed', code: 'BUDGET_EXCEEDED', at: now - 5000, req: 60, inTok: 900, outTok: 100, basis: 'measured' },
        { ...base, id: 'i-fx', state: 'failed', code: 'ENGINE_EXIT_NONZERO', side: 'possible', at: now - 6000 },
        { ...base, id: 'i-auth', state: 'failed', code: 'BRAIN_REQUEST_FAILED', at: now - 5500, events: [['provider_request_failed', { class: 'authentication_failed' }]] },
        { ...base, id: 'i-ok', state: 'completed', at: now - 7000 },
        { ...base, id: 'i-can', state: 'cancelled', code: 'CANCELLED', at: now - 8000 },
        { ...base, id: 'i-old', crew: 'c2', crew_name: 'Bo', state: 'failed', code: 'TIMEOUT', at: now - 40 * 86_400_000 },
      ];
      for (let n = 0; n < 24; n++) execs.push({ ...base, id: `i-bulk-${n}`, crew: 'c2', crew_name: 'Bo', state: 'failed', code: 'ENGINE_START_FAILED', at: now - 100_000 - n * 1000 });
      try {
        seed({ integrations: INTEGRATIONS, crew: [{ id: 'c1', name: 'Ada', engine: 'eng-ok', brain: 'brain-ok', model: 'm1' }, { id: 'c2', name: 'Bo', engine: 'eng-ok', brain: 'brain-ok', model: 'm1' }], execs,
          notes: [{ id: 'rn1', kind: 'crew.recovery_required', entity: 'crew-exec:i-safe:recovery', summary: 'Ada needs owner review (safe_continuation_unavailable). Execution i-safe.' }] });
        await page.setViewportSize({ width: 1440, height: 900 });
        await page.goto('/#/agents/recovery'); await page.reload();
        const inc = (id: string) => page.locator(`[data-incident=${id}]`);
        // only failed/interrupted executions are incidents; classification comes from evidence
        const api = await (await page.request.get('/api/v1/crew-recovery/incidents?limit=100&review=&project_id=' + proj)).json();
        expect(api.total).toBe(32); // 7 + 1 old + 24 bulk; completed and cancelled are not incidents
        const by = Object.fromEntries(api.items.map((i: Json) => [i.id, i]));
        expect([by['i-rate'].category, by['i-rate'].eligibility]).toEqual(['provider_rate_limit', 'recoverable']);
        expect([by['i-tool'].category, by['i-tool'].eligibility]).toEqual(['tool_authorization', 'not_recoverable']);
        expect([by['i-safe'].category, by['i-safe'].eligibility]).toEqual(['safe_continuation_unavailable', 'unavailable']);
        expect([by['i-int'].category, by['i-int'].eligibility]).toEqual(['execution_interrupted', 'recoverable']);
        expect([by['i-bud'].category, by['i-bud'].eligibility]).toEqual(['budget_exceeded', 'owner_action']);
        expect([by['i-fx'].eligibility, by['i-fx'].retry_blocked]).toEqual(['owner_action', 'RETRY_SIDE_EFFECTS']);
        expect(by['i-ok']).toBeUndefined(); expect(by['i-can']).toBeUndefined();
        expect(JSON.stringify(api)).not.toMatch(/sk-|cbx_|secret|password/i);
        // list: bounded pagination, filters
        await page.locator('#cv-project').selectOption(proj);
        await expect(page.locator('[data-recovery-count]')).toContainText('/ 32');
        await expect(page.locator('[data-incident]')).toHaveCount(20);
        await expect(page.locator('[data-recovery-count]')).toContainText('20 / 32');
        await page.locator('[data-action=cvMore]').click();
        await expect(page.locator('[data-incident]')).toHaveCount(32);
        await expect(page.locator('[data-action=cvMore]')).toHaveCount(0);
        await page.locator('#cv-crew').selectOption('c1');
        await expect(page.locator('[data-incident]')).toHaveCount(7);
        await page.locator('#cv-category').selectOption('budget_exceeded');
        await expect(page.locator('[data-incident]')).toHaveCount(1);
        await page.locator('[data-action=cvReset]').first().click();
        await page.locator('#cv-elig').selectOption('not_recoverable');
        await expect(page.locator('[data-incident]')).toHaveCount(1);
        await page.locator('[data-action=cvReset]').first().click();
        await page.locator('#cv-project').selectOption(proj);
        await page.locator('#cv-range').selectOption('30d');
        await expect(page.locator('[data-recovery-count]')).toContainText('/ 31');
        await page.locator('[data-action=cvReset]').first().click();
        await page.locator('#cv-query').fill('i-safe');
        await expect(page.locator('[data-incident]')).toHaveCount(1);
        await expect(inc('i-safe').locator('[data-elig=unavailable]')).toBeVisible();
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
        await snap(page, 'recovery-en-dark-1440');
        // unsupported recovery: no functional-looking Retry or Resume, with the reason
        await inc('i-safe').locator('[data-action=cvInspect]').click();
        const d = page.locator('dialog[open] [data-recovery-detail=i-safe]');
        await expect(d).toBeVisible();
        await expect(d.locator('[data-action=cvRetryOpen]')).toHaveCount(0);
        await expect(d.locator('[data-recovery-retry-unavailable]')).toContainText(/Safe continuation/);
        await expect(d.locator('[data-recovery-resume-unavailable]')).toContainText('does not persist checkpoints');
        await expect(d.getByRole('button', { name: /resume/i })).toHaveCount(0);
        await expect(d.locator('[data-recovery-events]')).toContainText('incident');
        await snap(page, 'recovery-detail-unsupported-en-dark-1440');
        await page.keyboard.press('Escape');
        // read-only session: reviewing asks to sign in again instead of failing silently
        await inc('i-safe').locator('[data-action=cvInspect]').click();
        await page.locator('dialog[open] [data-action=cvAck]').click();
        await expect(page.locator('dialog[open] [data-recovery-login]')).toBeVisible();
        await page.keyboard.press('Escape');
        // acknowledge and resolve through the UI; the execution outcome is untouched
        await relogin(page);
        await page.goto('/#/agents/recovery');
        await page.locator('#cv-query').fill('i-bud');
        await inc('i-bud').locator('[data-action=cvInspect]').click();
        const before = await (await page.request.get('/api/v1/crew-executions/i-bud')).json();
        await expect(page.locator('dialog[open] [data-recovery-budget]')).toContainText('60 / 60');
        await page.locator('dialog[open] [data-action=cvAck]').click();
        await expect(page.locator('dialog[open] [data-recovery-notice]')).toBeVisible();
        await page.locator('dialog[open] [data-action=cvResolve]').click();
        await page.locator('#cv-reason').fill('Limit raised for next run');
        await page.locator('dialog[open] [data-action=cvResolveConfirm]').click();
        await expect(page.locator('dialog[open] [data-recovery-resolved]')).toContainText('Limit raised for next run');
        await expect(page.locator('dialog[open] [data-action=cvRetryOpen]')).toHaveCount(0);
        expect(await (await page.request.get('/api/v1/crew-executions/i-bud')).json()).toEqual(before);
        expect(before).toMatchObject({ state: 'failed', outcome_code: 'BUDGET_EXCEEDED' });
        const ev = (await (await page.request.get('/api/v1/crew-executions/i-bud/events')).json()).items.map((e: Json) => e.kind);
        expect(ev).toEqual(expect.arrayContaining(['incident_acknowledged', 'incident_resolved']));
        await page.keyboard.press('Escape');
        // unresolved is the default view: the resolved incident left it but is kept in history
        await page.locator('#cv-query').fill('');
        await page.locator('#cv-review').selectOption('resolved');
        await expect(page.locator('[data-incident]')).toHaveCount(1);
        await page.locator('[data-action=cvReset]').first().click();
        // API safety: unauthenticated, missing CSRF, cost confirmation, acknowledgement, side effects, security failures, resume
        const h = await headersFor(page, origin);
        const post = (id: string, tail: string, data: Json = {}, headers: Json = h) => page.request.post(`/api/v1/crew-recovery/incidents/${id}/${tail}`, { headers: headers as Record<string, string>, data });
        const code = async (r: Awaited<ReturnType<typeof post>>) => JSON.stringify(await r.json());
        expect((await post('i-rate', 'retry', { task: 't', confirm_cost: true }, { origin })).status()).toBe(403);
        const anon = await (await page.context().browser()!.newContext()).request.get(origin + '/api/v1/crew-recovery/incidents');
        expect(anon.status()).toBe(401);
        let r = await post('i-rate', 'retry', { task: 't', confirm_cost: false });
        expect(r.status()).toBe(400); expect(await code(r)).toContain('COST_CONFIRMATION_REQUIRED');
        r = await post('i-fx', 'retry', { task: 't', confirm_cost: true });
        expect(r.status()).toBe(409); expect(await code(r)).toContain('RETRY_SIDE_EFFECTS');
        r = await post('i-tool', 'retry', { task: 't', confirm_cost: true });
        expect(r.status()).toBe(409); expect(await code(r)).toContain('RETRY_NOT_RECOVERABLE');
        r = await post('i-safe', 'retry', { task: 't', confirm_cost: true });
        expect(r.status()).toBe(409); expect(await code(r)).toContain('SAFE_CONTINUATION_UNAVAILABLE');
        r = await post('i-bud', 'retry', { task: 't', confirm_cost: true });
        expect(r.status()).toBe(409); expect(await code(r)).toContain('INCIDENT_RESOLVED');
        r = await post('i-old', 'resume');
        expect(r.status()).toBe(409); expect(await code(r)).toContain('RESUME_UNSUPPORTED');
        expect((await post('missing', 'retry', { task: 't', confirm_cost: true })).status()).toBe(404);
        expect((await post('i-ok', 'acknowledge')).status()).toBe(404); // a completed execution is not an incident
        // nothing was started by any refused attempt, and nothing needed the network
        const runs = await (await page.request.get('/api/v1/crew-executions?limit=200')).json();
        expect(runs.items.filter((e: Json) => e.retry_of).length).toBe(0);
        const rec = await (await page.request.get('/api/v1/crew-recovery/incidents/i-rate')).json();
        expect(rec.resume).toMatchObject({ available: false }); expect(rec.checkpoint_present).toBe(false);
        // an owner-action incident needs an acknowledgement before a retry is even attempted
        r = await post('i-auth', 'retry', { task: 't', confirm_cost: true });
        expect(r.status()).toBe(409); expect(await code(r)).toContain('ACKNOWLEDGEMENT_REQUIRED');
        // notification link opens the matching incident in the Recovery tab
        await page.goto('/#/overview'); await relogin(page);
        await page.locator('#shell .bell').click();
        await page.locator('dialog[open][data-notifications] [data-nt-id=rn1] .nt-item').click();
        await expect(page).toHaveURL(/#\/agents\/recovery$/);
        await expect(page.locator('dialog[open] [data-recovery-detail=i-safe]')).toBeVisible();
        await page.keyboard.press('Escape');
        // layouts: Indonesian + light
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'id'); localStorage.setItem('crewbit.theme', 'light'); });
        for (const w of [1024, 768, 390, 320]) {
          await page.setViewportSize({ width: w, height: 900 });
          await page.goto('/#/agents/recovery'); await page.reload();
          await expect(page.locator('[data-incident]').first()).toBeVisible();
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${w}`).toBe(true);
          await snap(page, `recovery-id-light-${w}`);
        }
        await page.locator('[data-incident] [data-action=cvInspect]').first().click();
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
        await snap(page, 'recovery-detail-id-light-320');
        await page.keyboard.press('Escape');
        // empty state
        await page.locator('#cv-query').fill('no-such-incident');
        await expect(page.locator('[data-recovery-empty]')).toBeVisible();
        await snap(page, 'recovery-empty-id-light-320');
      } finally {
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'en'); localStorage.setItem('crewbit.theme', 'dark'); });
        clean(['eng-ok', 'eng-down', 'brain-ok']);
      }
    });
  });
}
