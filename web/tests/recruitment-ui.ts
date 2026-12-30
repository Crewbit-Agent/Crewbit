import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { execFileSync } from 'node:child_process';
import { signIn } from './ui-regressions';
import { cleanup, relogin, shot } from './crew-schedule';
import { settled } from './settle';
import { footerAtBottom } from './reports-ui';

// Crew recruitment approval UI (#216 Slice B). Registered from foundation.spec.ts (shared disposable server).
// Real owner session, real database, real Rust-hosted SPA. A *proposal* can only come from a running Engine execution, so the
// pending request rows (and the execution that "submitted" them) are written straight into the disposable test database; everything
// the owner does with them (review, edit, configure, approve, reject) goes through the real owner API and the real approval
// transaction. Proposal submission itself is covered by the Rust tests. No Engine, provider or billable request is involved and
// the scheduler is OFF. Fixture-style verification, NOT live acceptance.
const secret = process.env.CREWBIT_E2E_OWNER!;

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
const INTEGRATIONS = `
for i in ('rr-eng','rr-brain'):
    c.execute("delete from integration_models where integration_id=?",(i,)); c.execute("delete from integrations where id=?",(i,))
c.execute("insert into integrations(id,kind,name,config_json,enabled,status,details_json,created_at,updated_at) values('rr-eng','open_code','Recruit Engine','{}',1,'connected','{}',1,1)")
c.execute("insert into integrations(id,kind,name,config_json,enabled,status,details_json,created_at,updated_at) values('rr-brain','openai','Recruit Brain','{\\"base_url\\":\\"http://127.0.0.1:9/v1\\",\\"allow_local\\":true}',1,'connected','{}',1,1)")
for n,m in enumerate(['rr-model-alpha','rr-model-beta']): c.execute("insert into integration_models(integration_id,position,model_id) values('rr-brain',?,?)",(n,m))
`;
const REQUEST = `
now=spec['now']; r=spec['r']
xid='rrx-'+r['id']
c.execute("insert into execution_jobs(id,idempotency_key,kind,payload_json,status,max_attempts,created_at,updated_at) values(?,?,'crew_execution','{}','succeeded',1,?,?)",(xid,'seed-'+xid,now,now))
c.execute("insert into crew_executions(id,job_id,crew_id,crew_name,project_id,task_ref,engine_integration_id,engine_kind,brain_integration_id,model,compat_state,state,outcome_code,max_duration_s,max_requests,max_tokens,max_fallbacks,provider_requests,input_tokens,output_tokens,usage_basis,side_effects,requested_by,created_at,started_at,finished_at) values(?,?,?,?,?,?,'rr-eng','open_code','rr-brain','rr-model-alpha','unverified','completed',NULL,600,60,200000,1,0,0,0,'unavailable','none','owner',?,?,?)",
  (xid,xid,r['recruiter'],r['recruiter_name'],r['project'],r.get('task'),now,now,now+1000))
profile={'name':r['name'],'role':r.get('role','Engineer'),'description':r.get('description',''),'responsibilities':r['resp'],'objectives':r.get('objectives',''),'instructions':r.get('instructions',''),
  'expected_contribution':r.get('contribution',''),'expected_deliverables':r.get('deliverables',''),'consequences_if_declined':r.get('consequences',''),'task_dependencies':r.get('deps','')}
c.execute("insert into recruitment_requests(id,recruiter_crew_id,execution_id,project_id,status,revision,profile_json,justification,assessment,proposed_skills_json,proposed_tools_json,proposed_knowledge_json,proposed_manager_id,evidence_json,name_key,profile_digest,correlation_id,created_at,updated_at) values(?,?,?,?,'pending',1,?,?,?,?,?,?,?,?,?,?,?,?,?)",
  (r['id'],r['recruiter'],xid,r['project'],json.dumps(profile),r.get('why','Nobody covers this work and the Task is waiting.'),r.get('gap','Existing members have unrelated duties and a full workload.'),json.dumps(r.get('skills',[])),json.dumps(r.get('tools',[])),json.dumps(r.get('knowledge',[])),r.get('manager'),
   json.dumps({'basis':'persisted Crew and Task records at submission time','active_crew':1,'pending_requests':1,'similar_members':[],'related_task_count':1 if r.get('task') else 0}),r['name'].lower(),'dg-'+r['id'],'corr-'+r['id'],now-60000,now-60000))
if r.get('task'): c.execute("insert into recruitment_request_tasks(request_id,task_id,reason) values(?,?,?)",(r['id'],r['task'],'Waiting for this role'))
c.execute("insert into recruitment_request_events(request_id,revision,event,actor_kind,actor_id,detail_json,created_at) values(?,?,'proposed','crew',?,'{}',?)",(r['id'],1,r['recruiter'],now-60000))
c.execute("insert into notifications(id,kind,severity,entity_id,summary,created_at,last_at,read_at,occurrences) values(?,'crew.recruitment_requested','warning',?,?,?,?,NULL,1)",
  ('ntf_'+r['id'],'recruitment:'+r['id'],r['recruiter_name']+' proposes recruiting '+r['name']+'. Your approval is required.',now-60000,now-60000))
`;
const CLEAN = `
c.execute("delete from recruitment_requests where id like 'rr-%'")
c.execute("delete from notifications where kind like 'crew.recruitment_%'")
c.execute("delete from crew_executions where id like 'rrx-%'")
c.execute("delete from execution_jobs where id like 'rrx-%'")
if spec.get('integrations'):
    for i in ('rr-eng','rr-brain'):
        c.execute("delete from integration_models where integration_id=?",(i,)); c.execute("delete from integrations where id=?",(i,))
`;
interface Seed { id: string; recruiter: string; recruiter_name: string; project: string; name: string; resp: string; task?: string; tools?: string[]; knowledge?: string[]; skills?: string[]; manager?: string | null; why?: string; contribution?: string; deliverables?: string; consequences?: string }
const seedIntegrations = () => py(INTEGRATIONS);
const seed = (r: Seed) => py(REQUEST, { now: Date.now(), r });
const clean = (integrations = false) => py(CLEAN, { integrations });
const db = (sql: string, params: unknown[] = []) => py('c.execute(spec["sql"],spec["p"])', { sql, p: params });

/** Crew Members the approval itself created (they report to the recruiter, so they must go first) even when a test failed midway. */
async function recruited(page: Page, prefixes: string[]) {
  const r = await page.request.get('/api/v1/crew');
  return ((await r.json()).items as { id: string; name: string }[]).filter((c) => prefixes.some((p) => c.name.startsWith(p))).map((c) => c.id);
}
async function headersFor(page: Page, origin: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
}
/** Real owner API: project, Task, a recruiting Crew Member with the recruitment grant, and the workspace policy that allows proposals. */
async function fixture(page: Page, origin: string, tag: string) {
  const h = await headersFor(page, origin);
  const pr = await page.request.post('/api/v1/projects', { headers: h, data: { name: `Recruit ${tag}`, slug: `recruit-${tag}-${crypto.randomUUID().slice(0, 6)}` } });
  expect(pr.status()).toBe(201);
  const project = (await pr.json()).id as string;
  const cr = await page.request.post('/api/v1/crew', { headers: h, data: { name: `Chief ${tag}`, responsibilities: `Leads ${tag} work.` } });
  expect(cr.status()).toBe(201);
  const recruiter = (await cr.json()).id as string;
  const tr = await page.request.post(`/api/v1/projects/${project}/tasks`, { headers: h, data: { title: `Ship ${tag}`, lane: 'backlog', priority: 'high', acceptance: ['Write the outline', 'Write the draft'] } });
  expect(tr.status()).toBe(201);
  const task = await tr.json();
  const pol = await (await page.request.get('/api/v1/crew-policy')).json();
  const ps = await page.request.put('/api/v1/crew-policy', { headers: h, data: { expected_version: pol.row_version ?? pol.version, autonomy_enabled: true, max_crew_members: 50, max_recruits_per_day: 20, max_depth: 3 } });
  expect(ps.status(), await ps.text()).toBe(200);
  const gr = await page.request.put(`/api/v1/crew/${recruiter}/grants`, { headers: h, data: { recruit: true, knowledge_write: false, skill_write: false, report: false } });
  expect(gr.status()).toBe(200);
  const asg = await page.request.put(`/api/v1/crew-scheduler/tasks/${task.id}/assignee`, { headers: h, data: { crew_id: recruiter, ready: true, row_version: task.row_version } });
  expect(asg.status()).toBe(200);
  return { project, recruiter, task: task.id as string, recruiterName: `Chief ${tag}` };
}
const note = (page: Page) => page.locator('dialog[open][data-notifications]');
const review = (page: Page) => page.locator('dialog[open][data-recruit-review]');
async function pickOption(page: Page, trigger: string, label: string | RegExp) {
  await review(page).locator(trigger).click();
  await page.locator('.cr-listbox').getByRole('option', { name: label }).click();
}
const axe = async (page: Page, label: string) => {
  await settled(page);
  expect((await new AxeBuilder({ page }).include('dialog[open]').analyze()).violations.map((v) => [label, v.id, v.nodes[0]?.html.slice(0, 120)])).toEqual([]);
};
/** Waits for smooth scrolling inside the dialog (focus on a <summary> scrolls it) to finish so screenshots show the resting state. */
const scrollIdle = (page: Page) => page.evaluate(() => new Promise<void>((done) => {
  const b = document.querySelector('dialog[open] .dialog-body');
  let last = -1, still = 0;
  const tick = () => { const t = b ? b.scrollTop : 0; still = t === last ? still + 1 : 0; last = t; if (still >= 10) done(); else requestAnimationFrame(tick); };
  requestAnimationFrame(tick);
}));
const WIDTHS = [1440, 1024, 768, 390, 320];
async function look(page: Page, width: number, theme: 'dark' | 'light', locale: 'en' | 'id') {
  await page.setViewportSize({ width, height: width < 800 ? 900 : 1000 });
  await page.evaluate(([t, l]) => { localStorage.setItem('crewbit.theme', t!); localStorage.setItem('crewbit.locale', l!); }, [theme, locale]);
}

export function registerRecruitmentUiTests() {
  test.describe('Crew recruitment approval UI (#216 slice B)', () => {
    test('notification → review → owner configuration → approval creates exactly one Manual Crew Member', async ({ page, baseURL }) => {
      test.setTimeout(180_000);
      const origin = new URL(baseURL!).origin;
      let made: string[] = [];
      try {
        await signIn(page, origin);
        seedIntegrations();
        const fx = await fixture(page, origin, 'a');
        made = [fx.recruiter];
        seed({ id: 'rr-a1', recruiter: fx.recruiter, recruiter_name: fx.recruiterName, project: fx.project, task: fx.task, name: 'Tara Tester', resp: 'Own the test strategy.', tools: ['shell', 'browser'], knowledge: ['note-1'],
          contribution: 'Raises release confidence.', deliverables: 'A regression suite.', consequences: 'Releases stay unverified.' });
        const crewBefore = ((await (await page.request.get('/api/v1/crew')).json()).items as unknown[]).length;
        await relogin(page);

        // ---- the notification shows the persisted request and a Review Request action; reading it decides nothing
        await page.locator('#shell .bell').click();
        const row = note(page).locator('[data-nt-kind="crew.recruitment_requested"]').first();
        await expect(row).toBeVisible();
        const detail = row.locator('[data-nt-recruit="rr-a1"]');
        await expect(detail).toContainText(fx.recruiterName);
        await expect(detail).toContainText('Tara Tester');
        await expect(detail).toContainText('Recruit a');
        await expect(detail).toContainText('Nobody covers this work');
        await expect(detail.locator('.pill')).toHaveText('Awaiting your decision');
        await expect(row.locator('[data-action="ntReview"]')).toHaveText(/Review Request/);
        await axe(page, 'notification modal with recruitment');
        // mark it read through the notification's own control path (the API the modal uses), then prove nothing was decided
        const ntf = await page.request.get('/api/v1/alerts?limit=20');
        expect(ntf.status()).toBe(200);
        await note(page).locator('[data-nt-tab="read"]').click();
        await note(page).locator('[data-nt-tab="unread"]').click();
        await expect(note(page).locator('[data-nt-kind="crew.recruitment_requested"]')).toHaveCount(1);
        await page.keyboard.press('Escape');

        // ---- discovery without any notification: Crew → Members → Recruitment requests
        await page.goto('/#/agents');
        await expect(page.locator('[data-crew-page]')).toBeVisible();
        await expect(page.locator('[data-action="crRecruitment"] [data-rr-pending]')).toHaveText('1');
        await page.locator('[data-action="crRecruitment"]').click();
        const list = page.locator('dialog[open][data-recruit-list]');
        await expect(list.locator('[data-rl-note]')).toContainText('revoked');
        await expect(list.locator('[data-rl-id="rr-a1"][data-rl-status="pending"]')).toContainText('Tara Tester');
        await axe(page, 'recruitment list');
        await list.locator('[data-rl-id="rr-a1"] [data-action="rlReview"]').click();

        // ---- review: persisted data, evidence, advisory resources, nothing pre-selected
        const dlg = review(page);
        await expect(dlg).toBeVisible();
        await expect(dlg.locator('[data-rr-status="pending"]')).toBeVisible();
        await expect(dlg.locator('[data-rr-justification]')).toContainText('Nobody covers this work');
        await expect(dlg.locator('[data-rr-evidence]')).toContainText('Raises release confidence.');
        await expect(dlg.locator('[data-rr-evidence]')).toContainText(`Ship a`);
        await expect(dlg.locator('#rr-name')).toHaveValue('Tara Tester');
        await expect(dlg.locator('#rr-engine')).toContainText('Not configured');
        await expect(dlg.locator('#rr-brain')).toContainText('Not configured');
        await expect(dlg.locator('#rr-model')).toBeDisabled();
        await expect(dlg.locator('#rr-manager')).toContainText(fx.recruiterName);
        await expect(dlg.locator('[data-rr-grant]')).toHaveCount(4);
        for (const g of await dlg.locator('[data-rr-grant]').all()) await expect(g).not.toBeChecked();
        await dlg.locator('[data-rr-advisory] summary').click();
        await expect(dlg.locator('[data-rr-advisory-note]')).toContainText('no per-Crew Tool or Knowledge assignment');
        await expect(dlg.locator('[data-rr-advisory]')).toContainText('shell');
        await expect(dlg.locator('[data-rr-contract]')).toContainText('Manual');
        await expect(dlg.locator('[data-rr-contract]')).toContainText('Working schedule');
        await expect(dlg.locator('[data-rr-readiness]')).toContainText('Approval is not possible yet');
        await axe(page, 'review modal');

        // ---- invalid: no Engine chosen → refused client-side with the real message, nothing created
        await dlg.locator('[data-action="rrApprove"]').click();
        await expect(dlg.locator('#rr-engine')).toBeFocused();
        await expect(dlg.getByRole('alert').filter({ hasText: 'Choose an Engine' })).toBeVisible();
        expect(((await (await page.request.get('/api/v1/crew')).json()).items as unknown[]).length).toBe(crewBefore);

        // ---- owner configuration: Engine, Brain, searchable Model from the Brain's real catalog, no manual model name
        await pickOption(page, '#rr-engine', /Recruit Engine/);
        await pickOption(page, '#rr-brain', /Recruit Brain/);
        await expect(dlg.locator('#rr-model')).toBeEnabled();
        await dlg.locator('#rr-model').click();
        await page.locator('.cr-listbox .cr-combo-search').fill('beta');
        await expect(page.locator('.cr-listbox [role=option]')).toHaveCount(1);
        await page.locator('.cr-listbox').getByRole('option', { name: 'rr-model-beta' }).click();
        await expect(dlg.locator('input#rr-model')).toHaveCount(0);
        await dlg.locator('#rr-name').fill('Tara Tester II');
        await dlg.locator('[data-rr-grant="report"]').check();

        // ---- approval needs explicit confirmation; Cancel creates nothing
        await dlg.locator('[data-action="rrApprove"]').click();
        const conf = page.locator('.confirm-dialog[open]');
        await expect(conf.locator('[data-confirm-row="Engine"]')).toContainText('Recruit Engine');
        await expect(conf.locator('[data-confirm-row="Model"]')).toHaveText('rr-model-beta');
        await expect(conf.locator('[data-confirm-row="Mode"]')).toHaveText('Manual');
        await expect(conf.locator('[data-action="confirmCancel"]')).toBeFocused();
        await conf.locator('[data-action="confirmCancel"]').click();
        expect(((await (await page.request.get('/api/v1/crew')).json()).items as unknown[]).length).toBe(crewBefore);
        await expect(dlg.locator('[data-rr-status="pending"]')).toBeVisible();

        // ---- confirm; a double click still creates exactly one Crew Member, and success is shown only after the backend answers
        await dlg.locator('[data-action="rrApprove"]').click();
        await conf.locator('[data-action="confirmOk"]').dblclick();
        const out = dlg.locator('[data-rr-outcome]');
        await expect(out).toBeVisible();
        await expect(out).toContainText('Tara Tester II');
        await expect(out.locator('[data-rr-fact="engine"]')).toContainText('Recruit Engine');
        await expect(out.locator('[data-rr-fact="brain"]')).toContainText('Recruit Brain');
        await expect(out.locator('[data-rr-fact="model"]')).toHaveText('rr-model-beta');
        await expect(out.locator('[data-rr-fact="mode"]')).toHaveText('Manual');
        await expect(out.locator('[data-rr-fact="readiness"] .pill')).toBeVisible();
        await expect(out.locator('[data-rr-remaining]')).toContainText('Working schedule');
        await expect(out.locator('[data-rr-manual]')).toContainText('starts nothing by itself');
        await axe(page, 'outcome');

        // ---- the backend agrees: one member, as configured, Manual, no inherited grants, nothing started
        const crew = ((await (await page.request.get('/api/v1/crew')).json()).items as { id: string; name: string; engine_integration_id: string; brain_model: string; recruited_by: string; creation_source: string }[]);
        expect(crew.length).toBe(crewBefore + 1);
        const created = crew.find((c) => c.name === 'Tara Tester II')!;
        expect([created.engine_integration_id, created.brain_model, created.recruited_by, created.creation_source]).toEqual(['rr-eng', 'rr-model-beta', fx.recruiter, 'crew_recruited']);
        const grants = await (await page.request.get(`/api/v1/crew/${created.id}/grants`)).json();
        expect(grants).toMatchObject({ recruit: false, knowledge_write: false, skill_write: false, report: true });
        const sched = await (await page.request.get(`/api/v1/crew-schedule/${created.id}`)).json();
        expect(sched.item.schedule.mode).toBe('manual');
        expect(sched.item.authorization.configured).toBe(false);
        const execs = await (await page.request.get(`/api/v1/crew-executions?crew_id=${created.id}`)).json();
        expect(execs.items).toHaveLength(0);

        // ---- view the new member; focus returns to where the owner started
        await dlg.locator('[data-action="rrViewNew"]').click();
        await expect(page.locator('dialog[open]').filter({ has: page.locator('[data-crew-inspect]') })).toContainText('Tara Tester II');
        await expect(page.locator('dialog[open] [data-crew-recruit-grant] [data-rg-switch]')).toHaveAttribute('aria-checked', 'false');
        await page.keyboard.press('Escape');

        // ---- the request, its outcome and its history stay retrievable; the notification resolved without being "read" by the decision
        await page.locator('[data-action="crRecruitment"]').click();
        await page.locator('dialog[open][data-recruit-list] [data-rl-tab="approved"]').click();
        await expect(page.locator('dialog[open][data-recruit-list] [data-rl-id="rr-a1"]')).toContainText('Approved');
        await page.locator('dialog[open][data-recruit-list] [data-rl-id="rr-a1"] [data-action="rlReview"]').click();
        await expect(dlg.locator('[data-rr-decision]')).toContainText('Approved');
        await expect(dlg.locator('[data-rr-applied]')).toContainText('rr-model-beta');
        await dlg.locator('[data-rr-history] summary').click();
        await expect(dlg.locator('[data-rr-history]')).toContainText('Approved');
        await expect(dlg.locator('[data-rr-history]')).toContainText('Proposed by the Crew');
        await page.keyboard.press('Escape');
        await page.locator('#shell .bell').click();
        await expect(note(page).locator('[data-nt-recruit="rr-a1"]').first()).toContainText('Approved');
        await expect(note(page).locator('[data-nt-kind^="crew.recruitment_"]')).toHaveCount(2);
      } finally {
        clean(true);
        await cleanup(page, origin, [...(await recruited(page, ['Tara Tester'])), ...made]);
      }
    });

    test('rejection keeps Task progress, records the reason and the Task shows the persisted outcome', async ({ page, baseURL }) => {
      test.setTimeout(120_000);
      const origin = new URL(baseURL!).origin;
      let made: string[] = [];
      try {
        await signIn(page, origin);
        seedIntegrations();
        const fx = await fixture(page, origin, 'b');
        made = [fx.recruiter];
        seed({ id: 'rr-b1', recruiter: fx.recruiter, recruiter_name: fx.recruiterName, project: fx.project, task: fx.task, name: 'Rin Rejected', resp: 'Do things nobody asked for.' });
        const h = await headersFor(page, origin);
        const base = `/api/v1/crew-scheduler/tasks/${fx.task}`;
        expect((await page.request.post(`${base}/progress/review`, { headers: h, data: { continuation: 'continuable', expected_revision: 1 } })).status()).toBe(200);
        const before = (await (await page.request.get(`${base}/progress`)).json()).progress;
        await relogin(page);

        // ---- Task Continuity shows the pending dependency from persisted state, and Continue Task is refused with its reason
        await page.goto(`/#/p/${fx.project}/kanban`);
        await page.getByRole('button', { name: 'Ship b' }).first().click();
        const tr = page.locator('[data-kanban-continuity] [data-task-recruitment]');
        await expect(tr).toBeVisible();
        await expect(tr.locator('[data-tr-waiting]')).toContainText('waiting for you to decide');
        await expect(tr.locator('[data-tr-request="rr-b1"][data-tr-status="pending"]')).toContainText('Rin Rejected');
        await expect(page.locator('[data-kanban-continuity] [data-action="continueTask"]')).toBeDisabled();
        await expect(page.locator('[data-kanban-continuity] [data-tc-eligibility]')).toContainText('Waiting for the owner to decide a Crew recruitment proposal');
        await axe(page, 'task with recruitment dependency');
        await tr.locator('[data-action="trReview"]').click();

        // ---- reject with an optional reason (explicit second step)
        const dlg = review(page);
        await expect(dlg).toBeVisible();
        await dlg.locator('[data-action="rrReject"]').click();
        await expect(dlg.locator('[data-rr-reject-panel]')).toBeVisible();
        await expect(dlg.locator('#rr-reason')).toBeFocused();
        await dlg.locator('#rr-reason').fill('Existing Crew can cover this.');
        await dlg.locator('[data-action="rrRejectConfirm"]').click();
        await expect(dlg.locator('[data-rr-decision]')).toContainText('Rejected');
        await expect(dlg.locator('[data-rr-reason]')).toHaveText('Existing Crew can cover this.');
        await expect(dlg.locator('[data-rr-decision]')).toContainText('Task progress was kept');
        await expect(dlg.locator('[data-action="rrApprove"]')).toHaveCount(0);

        // ---- the backend: nothing created, progress byte-identical, the request persisted as rejected
        expect(((await (await page.request.get('/api/v1/crew')).json()).items as { name: string }[]).some((c) => c.name === 'Rin Rejected')).toBe(false);
        expect((await (await page.request.get(`${base}/progress`)).json()).progress).toEqual(before);
        const req = await (await page.request.get('/api/v1/crew-recruitment/rr-b1')).json();
        expect(req.request).toMatchObject({ status: 'rejected', decision_reason: 'Existing Crew can cover this.', resulting_crew_id: null });

        // ---- reload (the persisted state survives), list tab, Task outcome, and a rejected request cannot be approved from the UI
        await page.reload();
        await page.goto(`/#/p/${fx.project}/kanban`);
        await expect(page.getByRole('button', { name: 'Ship b' }).first()).toBeVisible({ timeout: 15_000 });
        await page.getByRole('button', { name: 'Ship b' }).first().click({ timeout: 15_000 });
        await expect(page.locator('[data-kanban-continuity] [data-tr-request="rr-b1"][data-tr-status="rejected"]')).toContainText('No Crew Member was created');
        await expect(page.locator('[data-kanban-continuity] [data-tr-waiting]')).toHaveCount(0);
        await expect(page.locator('[data-kanban-continuity] [data-tc-eligibility]')).not.toContainText('Waiting for the owner');
        await expect(page.locator('[data-kanban-continuity] [data-tc-percent]')).toBeVisible();
        await page.goto('/#/agents');
        await page.locator('[data-action="crRecruitment"]').click();
        const list = page.locator('dialog[open][data-recruit-list]');
        await list.locator('[data-rl-tab="rejected"]').click();
        await expect(list.locator('[data-rl-id="rr-b1"]')).toContainText('Rejected');
        await list.locator('[data-rl-id="rr-b1"] [data-action="rlReview"]').click();
        await expect(review(page).locator('[data-rr-reason]')).toHaveText('Existing Crew can cover this.');
        await expect(review(page).locator('[data-action="rrApprove"]')).toHaveCount(0);
      } finally {
        clean(true);
        await cleanup(page, origin, made);
      }
    });

    test('stale revisions and concurrent decisions are shown from the backend and never create a Crew Member', async ({ page, baseURL }) => {
      test.setTimeout(120_000);
      const origin = new URL(baseURL!).origin;
      let made: string[] = [];
      try {
        await signIn(page, origin);
        seedIntegrations();
        const fx = await fixture(page, origin, 'c');
        made = [fx.recruiter];
        seed({ id: 'rr-c1', recruiter: fx.recruiter, recruiter_name: fx.recruiterName, project: fx.project, name: 'Cal Concurrent', resp: 'Handle the concurrent case.' });
        seed({ id: 'rr-c2', recruiter: fx.recruiter, recruiter_name: fx.recruiterName, project: fx.project, name: 'Stu Stale', resp: 'Handle the stale case.' });
        const crewBefore = ((await (await page.request.get('/api/v1/crew')).json()).items as unknown[]).length;
        await relogin(page);
        await page.goto('/#/agents');
        await page.locator('[data-action="crRecruitment"]').click();
        const dlg = review(page);

        // another actor decides while this review is open → approving shows the backend's reason and reloads the real state
        await page.locator('dialog[open][data-recruit-list] [data-rl-id="rr-c1"] [data-action="rlReview"]').click();
        await expect(dlg.locator('#rr-name')).toHaveValue('Cal Concurrent');
        await pickOption(page, '#rr-engine', /Recruit Engine/);
        db("update recruitment_requests set status='rejected',decided_at=?,decided_by='owner',decision_reason='Decided elsewhere' where id='rr-c1'", [Date.now()]);
        await dlg.locator('[data-action="rrApprove"]').click();
        await expect(dlg.locator('[data-rr-stale]')).toContainText('already decided');
        await expect(dlg.locator('[data-rr-decision]')).toContainText('Rejected');
        await expect(dlg.locator('[data-rr-reason]')).toHaveText('Decided elsewhere');
        await page.keyboard.press('Escape');

        // the request changed under the open review (a newer revision) → saving/approving is refused, not applied over it
        await page.locator('[data-action="crRecruitment"]').click();
        await page.locator('dialog[open][data-recruit-list] [data-rl-id="rr-c2"] [data-action="rlReview"]').click();
        await dlg.locator('#rr-name').fill('Stu Stale Edited');
        db("update recruitment_requests set revision=revision+1 where id='rr-c2'");
        await dlg.locator('[data-action="rrSave"]').click();
        await expect(dlg.locator('[data-rr-stale]')).toContainText('changed since you opened it');
        await expect(dlg.locator('[data-rr-stale]')).toContainText('unsaved edits are still shown');
        await expect(dlg.locator('#rr-name')).toHaveValue('Stu Stale Edited');
        expect(((await (await page.request.get('/api/v1/crew-recruitment/rr-c2')).json()).request as { name: string; revision: number })).toMatchObject({ name: 'Stu Stale', revision: 2 });

        // recruitment authorization revoked while pending → approval is refused with that reason
        await dlg.locator('#rr-name').fill('Stu Stale');
        await pickOption(page, '#rr-engine', /Recruit Engine/);
        db("update crew_grants set recruit=0 where crew_id=?", [fx.recruiter]);
        await dlg.locator('[data-action="rrApprove"]').click();
        await expect(dlg.getByRole('alert').filter({ hasText: 'no longer authorised' }).first()).toBeVisible();
        expect(((await (await page.request.get('/api/v1/crew')).json()).items as unknown[]).length).toBe(crewBefore);
        await expect(dlg.locator('[data-rr-status="pending"]')).toBeVisible();
      } finally {
        clean(true);
        await cleanup(page, origin, made);
      }
    });

    test('missing integrations offer setup, the unsaved review survives the round trip, keyboard and focus work', async ({ page, baseURL }) => {
      test.setTimeout(120_000);
      const origin = new URL(baseURL!).origin;
      let made: string[] = [];
      let hadEnabled: string[] = [];
      try {
        await signIn(page, origin);
        const fx = await fixture(page, origin, 'd');
        made = [fx.recruiter];
        seed({ id: 'rr-d1', recruiter: fx.recruiter, recruiter_name: fx.recruiterName, project: fx.project, name: 'Dee Draft', resp: 'Draft the plan.' });
        // no Engine or Brain available at all for this test (restored afterwards)
        hadEnabled = JSON.parse(execFileSync('python3', ['-c', `
import os,sqlite3,json
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
c=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
ids=[r[0] for r in c.execute("select id from integrations where enabled=1")]
c.execute("update integrations set enabled=0")
c.commit(); print(json.dumps(ids))`]).toString());
        await relogin(page);
        await page.goto('/#/agents');
        const opener = page.locator('[data-action="crRecruitment"]');
        await opener.focus();
        await page.keyboard.press('Enter');
        const list = page.locator('dialog[open][data-recruit-list]');
        await expect(list).toBeVisible();
        await list.locator('[data-rl-id="rr-d1"] [data-action="rlReview"]').focus();
        await page.keyboard.press('Enter');
        const dlg = review(page);
        await expect(dlg.locator('#rr-name')).toHaveValue('Dee Draft');
        await expect(dlg.locator('[data-rr-setup="runtime"]')).toBeVisible();
        await expect(dlg.locator('[data-rr-setup="models"]')).toBeVisible();
        await dlg.locator('#rr-name').fill('Dee Draft Two');
        await dlg.locator('#rr-description').fill('Kept across setup.');
        await dlg.locator('[data-rr-grant="skill_write"]').check();
        await dlg.locator('[data-rr-setup="runtime"]').click();
        await expect(page).toHaveURL(/#\/integrations/);
        await expect(review(page)).toHaveCount(0);
        await page.goto('/#/agents'); // back to Crew: the review comes back with the draft
        await expect(dlg).toBeVisible();
        await expect(dlg.locator('#rr-name')).toHaveValue('Dee Draft Two');
        await expect(dlg.locator('#rr-description')).toHaveValue('Kept across setup.');
        await expect(dlg.locator('[data-rr-grant="skill_write"]')).toBeChecked();
        await axe(page, 'review modal without integrations');
        // Escape closes; focus returns to the control that opened the review's host (no focus loss to the body)
        await page.keyboard.press('Escape');
        await expect(dlg).toHaveCount(0);
        await expect(page.locator('[data-action="crRecruitment"]')).toBeVisible();
        expect(await page.evaluate(() => document.activeElement === document.body)).toBe(false);
        // closing drops the draft: reopening shows the persisted request again
        await page.locator('[data-action="crRecruitment"]').click();
        await page.locator('dialog[open][data-recruit-list] [data-rl-id="rr-d1"] [data-action="rlReview"]').click();
        await expect(dlg.locator('#rr-name')).toHaveValue('Dee Draft');
      } finally {
        if (hadEnabled.length) db(`update integrations set enabled=1 where id in (${hadEnabled.map(() => '?').join(',')})`, hadEnabled);
        clean(false);
        await cleanup(page, origin, made);
      }
    });
  });
}

export function registerRecruitmentVisualTests() {
  test.describe('Crew recruitment approval UI visual and accessibility matrix (#216 slice B)', () => {
    test('review, list and notification across widths, themes and locales', async ({ page, baseURL }) => {
      test.setTimeout(300_000);
      const origin = new URL(baseURL!).origin;
      let made: string[] = [];
      try {
        await signIn(page, origin);
        seedIntegrations();
        const fx = await fixture(page, origin, 'v');
        made = [fx.recruiter];
        seed({ id: 'rr-v1', recruiter: fx.recruiter, recruiter_name: fx.recruiterName, project: fx.project, task: fx.task, name: 'Vera Visual', resp: 'Make the interface consistent across every width.', tools: ['shell'], knowledge: ['n1'],
          why: 'The interface work is blocked because nobody owns visual consistency, and the owner reviews every screen by hand which is slow and error prone.', contribution: 'Consistent screens.', deliverables: 'A design checklist.', consequences: 'Visual regressions ship.' });
        await relogin(page);
        for (const locale of ['en', 'id'] as const) for (const theme of ['dark', 'light'] as const) for (const width of WIDTHS) {
          await look(page, width, theme, locale);
          await page.goto('/#/agents');
          await page.reload();
          const tag = `${width}-${theme}-${locale}`;
          // notification modal with the recruitment notice
          await page.locator('#shell .bell').click();
          await expect(note(page).locator('[data-nt-recruit="rr-v1"]')).toContainText(locale === 'en' ? '1 related Task' : '1 Task terkait');
          await expect(note(page).locator('[data-nt-recruit="rr-v1"]')).not.toContainText('Task(s)');
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `no page overflow (notification) ${tag}`).toBe(true);
          expect(await page.evaluate(() => { const d = document.querySelector('dialog[open] .dialog-body'); return !d || d.scrollWidth <= d.clientWidth + 1; }), `no clipped notification ${tag}`).toBe(true);
          await settled(page);
          await shot(page, `recruit-notification-${tag}`);
          if (width === 1440 || width === 320) await axe(page, `notification ${tag}`);
          await page.keyboard.press('Escape');
          // list
          await page.locator('[data-action="crRecruitment"]').click();
          const list = page.locator('dialog[open][data-recruit-list]');
          await expect(list.locator('[data-rl-id="rr-v1"]')).toBeVisible();
          expect(await page.evaluate(() => { const d = document.querySelector('dialog[open] .dialog-body'); return !d || d.scrollWidth <= d.clientWidth + 1; }), `no clipped list ${tag}`).toBe(true);
          await settled(page);
          expect(await page.evaluate(() => [...document.querySelectorAll('dialog[open] .rr-row > :first-child')].filter((e) => e.clientWidth < 150).length), `readable list rows ${tag}`).toBe(0);
          await footerAtBottom(page, `recruitment list ${tag}`);
          await shot(page, `recruit-list-${tag}`);
          await list.locator('[data-rl-id="rr-v1"] [data-action="rlReview"]').click();
          // review (evidence open, advisory open)
          const dlg = review(page);
          await expect(dlg.locator('#rr-name')).toHaveValue('Vera Visual');
          await expect(dlg).toContainText(locale === 'en' ? '1 pending request.' : '1 permintaan menunggu.');
          await footerAtBottom(page, `recruitment review ${tag}`);
          await settled(page);
          await shot(page, `recruit-review-top-${tag}`);
          await dlg.locator('[data-rr-advisory] summary').click();
          await expect(dlg.locator('[data-rr-advisory-note]')).toContainText(locale === 'en' ? 'has no per-Crew Tool' : 'belum memiliki entitas penetapan');
          await settled(page);
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `no page overflow (review) ${tag}`).toBe(true);
          expect(await page.evaluate(() => { const d = document.querySelector('dialog[open] .dialog-body'); return !d || d.scrollWidth <= d.clientWidth + 1; }), `no clipped review ${tag}`).toBe(true);
          await expect(dlg.locator('[data-action="rrApprove"]')).toBeVisible();
          await expect(dlg.locator('[data-action="rrApprove"]')).toHaveText(locale === 'en' ? 'Approve & Create' : 'Setujui & Buat');
          await scrollIdle(page);
          await settled(page);
          await shot(page, `recruit-review-${tag}`);
          if (width === 1440 || width === 390) await axe(page, `review ${tag}`);
          await page.keyboard.press('Escape');
        }
      } finally {
        await page.evaluate(() => { localStorage.removeItem('crewbit.theme'); localStorage.removeItem('crewbit.locale'); }).catch(() => undefined);
        clean(true);
        await cleanup(page, origin, made);
      }
    });
  });
}
