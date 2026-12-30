import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { execFileSync } from 'node:child_process';
import { signIn } from './ui-regressions';
import { cleanup, relogin, shot } from './crew-schedule';
import { settled } from './settle';

// Crew reports UI (#216 Slice C). Real owner session, database and Rust-hosted SPA. Reports are normally built by the backend from
// finished Engine executions; here the report rows are written straight into the disposable test database (fixture-style, NOT live
// acceptance). Building, routing, consolidation and delivery are covered by crates/crewbit-server/tests/crew_reports.rs.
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
const SEED = `
now=spec['now']
for r in spec['rows']:
    c.execute("insert into crew_reports(id,dedupe_key,source,report_type,severity,author_crew_id,author_name,recipient_kind,recipient_crew_id,recipient_name,routing,root_crew_id,execution_id,title,body_json,escalation,routed_at,created_at,updated_at) values(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
      (r['id'],r['id'],r['source'],r['type'],r['severity'],r['author'],r['author_name'],'crew' if r.get('to') else 'owner',r.get('to'),r.get('to_name'),'direct_manager' if r.get('to') else 'owner',r['root'],r.get('execution'),r['title'],json.dumps(r['body']),r.get('escalation'),now,now-r['age'],now-r['age']))
    for m in r.get('audience',[]): c.execute("insert into crew_report_audience(report_id,crew_id,created_at) values(?,?,?)",(r['id'],m,now-r['age']))
    if r.get('delivery'): c.execute("insert into crew_report_deliveries(report_id,integration_id,transport,state,error_code,attempted_at,updated_at) values(?,'gone','webhooks','failed','AUTH_FAILED',?,?)",(r['id'],now,now))
if spec.get('execution'):
    e=spec['execution']
    c.execute("insert into projects(id,slug,name,description,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) values('prj_rpt_ui','prj-rpt-ui','Report fixture','','active','ready','projects/prj_rpt_ui','not_configured',?,?)",(now,now))
    c.execute("insert into execution_jobs(id,idempotency_key,kind,payload_json,status,max_attempts,created_at,updated_at) values(?,?,'crew','{}','succeeded',1,?,?)",(e['id'],e['id'],now,now))
    c.execute("insert into crew_executions(id,job_id,crew_id,crew_name,project_id,engine_integration_id,engine_kind,brain_integration_id,model,compat_state,state,max_duration_s,max_requests,max_tokens,max_fallbacks,requested_by,created_at,finished_at) values(?,?,?,?,'prj_rpt_ui','eng','open_code','b','m','compatible','completed',30,5,1000,0,'owner',?,?)",(e['id'],e['id'],e['crew'],e['name'],now,now))
if spec.get('notify'):
    n=spec['notify']
    c.execute("insert into notifications(id,kind,severity,entity_id,summary,created_at,last_at,read_at,occurrences) values('ntf_rpt_ui','crew.report','warning',?,?,?,?,NULL,1)",(n['id'],n['summary'],now,now))
    c.execute("insert into notifications(id,kind,severity,entity_id,summary,created_at,last_at,read_at,occurrences) values('ntf_rpt_esc_ui','crew.report_escalation','warning',?,?,?,?,NULL,1)",('report-escalated:'+n['author'],n['escalation'],now,now))
`;
const CLEAN = `
c.execute("delete from crew_reports where id like 'rpt_ui_%'")
c.execute("delete from crew_executions where id like 'ex_ui_%'")
c.execute("delete from execution_jobs where id like 'ex_ui_%'")
c.execute("delete from projects where id='prj_rpt_ui'")
c.execute("delete from notifications where id in ('ntf_rpt_ui','ntf_rpt_esc_ui')")
`;

async function fixture(page: Page, origin: string, tag: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  const headers = { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
  const create = async (name: string, manager_id?: string) => {
    const r = await page.request.post('/api/v1/crew', { headers, data: { name, description: `${name} profile.`, responsibilities: `${name} duties.`, ...(manager_id ? { manager_id } : {}) } });
    expect(r.status(), await r.text()).toBe(201);
    return (await r.json()).id as string;
  };
  const lead = await create(`Lead ${tag}`);
  const worker = await create(`Worker ${tag}`, lead);
  const usage = { requests: 2, input_tokens: 1200, output_tokens: 300, basis: 'measured' };
  py(SEED, {
    now: Date.now(),
    rows: [
      { id: `rpt_ui_${tag}_w`, source: 'execution', type: 'blocker', severity: 'error', author: worker, author_name: `Worker ${tag}`, to: lead, to_name: `Lead ${tag}`, root: lead, audience: [lead], execution: `ex_ui_${tag}`, age: 60_000, delivery: true,
        title: `Migrate the billing exports ${tag}`, escalation: 'ambiguous_side_effects',
        body: { outcome: { state: 'failed', code: 'ENGINE_EXIT_NONZERO', side_effects: 'possible', fallback_used: false }, usage, cost: null, unverified_claims: ['Exports rewritten'], remaining: ['Verify totals against the ledger'], blockers: ['Ledger access is missing'], next_action: 'Review the failure before continuing' } },
      { id: `rpt_ui_${tag}_l`, source: 'execution', type: 'shift_end', severity: 'info', author: lead, author_name: `Lead ${tag}`, root: lead, age: 30_000,
        title: 'Execution completed', body: { outcome: { state: 'completed', code: null, side_effects: 'none', fallback_used: false }, usage, cost: null } },
    ],
    execution: { id: `ex_ui_${tag}`, crew: worker, name: `Worker ${tag}` },
    notify: { id: `rpt_ui_${tag}_w`, summary: `Worker ${tag}: Ledger access — I cannot reach the ledger`, escalation: `Worker ${tag}'s manager is unavailable, so its reports come to you as configured.`, author: worker },
  });
  return { lead, worker, headers };
}
/** On narrow screens a full-height dialog ends with its footer: no unused space below it. */
export const footerAtBottom = async (page: Page, label: string) => {
  await settled(page);
  expect(await page.evaluate(() => innerWidth > 767 ? [] : [...document.querySelectorAll('dialog[open].full-mobile .dialog-foot')]
    .map((f) => Math.round(f.closest('dialog')!.getBoundingClientRect().bottom - f.getBoundingClientRect().bottom)).filter((gap) => gap > 1)), `footer at bottom ${label}`).toEqual([]);
};
const dlg = (page: Page) => page.locator('dialog[open][data-reports]');
const axe = async (page: Page, label: string) => {
  await settled(page);
  expect((await new AxeBuilder({ page }).include('dialog[open]').analyze()).violations.map((v) => [label, v.id, v.nodes[0]?.html.slice(0, 120)])).toEqual([]);
};
const fits = async (page: Page, label: string) => {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `no page overflow ${label}`).toBe(true);
  expect(await page.evaluate(() => { const d = document.querySelector('dialog[open] .dialog-body'); return !d || d.scrollWidth <= d.clientWidth + 1; }), `no clipped dialog ${label}`).toBe(true);
  // overflow checks miss a title squeezed to a letter per line: every row's text keeps a readable width
  expect(await page.evaluate(() => [...document.querySelectorAll('dialog[open] .rr-row > :first-child')].filter((e) => e.clientWidth < 150).length), `readable rows ${label}`).toBe(0);
  await footerAtBottom(page, label);
};

export function registerReportUiTests() {
  test.describe('Crew reports UI (#216 slice C)', () => {
    test('executive overview → report evidence → acknowledge; manager view and delivery settings persist', async ({ page, baseURL }) => {
      test.setTimeout(120_000);
      const origin = new URL(baseURL!).origin;
      let made: string[] = [];
      try {
        await signIn(page, origin);
        py(CLEAN);
        const fx = await fixture(page, origin, 'a');
        made = [fx.worker, fx.lead];
        await relogin(page);
        await page.goto('/#/agents');
        const opener = page.locator('[data-action="crReports"]');
        await opener.click();
        const d = dlg(page);
        await expect(d.locator('[data-rp-executions]')).toHaveText('2 · 1 failed');
        await expect(d.locator('[data-rp-tokens]')).toHaveText('2,400 / 600');
        await expect(d.locator('[data-rp-totals]')).toContainText('Unknown');
        await axe(page, 'executive overview');
        await d.locator('[data-rp-tab="escalations"]').click();
        await expect(d.locator('[data-rp-list] li')).toHaveCount(1);
        await d.locator(`[data-rp-id="rpt_ui_a_w"] [data-action="rpOpen"]`).click();
        const detail = d.locator('[data-rp-detail="rpt_ui_a_w"]');
        await expect(detail.locator('[data-rp-recipient]')).toContainText('Lead a · Direct manager');
        await expect(detail).toContainText('Claimed, not verified');
        await expect(detail).toContainText('Ledger access is missing');
        const failed = detail.locator('[data-rp-delivery="failed"]');
        await expect(failed).toContainText('The channel rejected the credential');
        await expect(failed.locator('code')).toBeHidden();
        await failed.locator('summary').click();
        await expect(failed.locator('code')).toHaveText('AUTH_FAILED');
        await axe(page, 'report detail');
        await detail.locator('[data-action="rpAcknowledge"]').click();
        await expect(detail.locator('[data-rp-ack]')).toBeVisible();
        expect((await (await page.request.get('/api/v1/crew-reports/rpt_ui_a_w')).json()).acknowledged_at).toBeTruthy();
        await page.keyboard.press('Escape');
        await expect(d).toHaveCount(0);
        await expect(opener).toBeFocused();

        // ---- manager view from the Crew Member, and delivery settings stored by the backend
        await page.locator('[data-action="crOpen"]').filter({ hasText: 'Lead a profile.' }).click();
        const inspect = page.locator('dialog[open]').filter({ has: page.locator('[data-crew-inspect]') });
        const flag = inspect.locator('[data-report-policy] [data-rp-flag="on_progress"]');
        await inspect.locator('[data-report-policy] summary').click();
        await expect(flag).toHaveAttribute('aria-checked', 'false');
        await flag.click();
        await expect(flag).toHaveAttribute('aria-checked', 'true');
        expect((await (await page.request.get(`/api/v1/crew/${fx.lead}/report-policy`)).json()).on_progress).toBe(true);
        await inspect.locator('[data-action="crMemberReports"]').click();
        await d.locator('[data-rp-tab="reports"]').click();
        await expect(d.locator('[data-rp-list] li')).toHaveCount(1);
        await expect(d.locator('[data-rp-id="rpt_ui_a_w"]')).toContainText('Worker a → Lead a');
        await d.locator('[data-rp-tab="own"]').click();
        await expect(d.locator('[data-rp-id="rpt_ui_a_l"]')).toBeVisible();
        await page.keyboard.press('Escape');
        await page.keyboard.press('Escape');

        // ---- Execution detail links to exactly that execution's report
        await page.locator('[data-action="crOpen"]').filter({ hasText: 'Worker a profile.' }).click();
        await page.locator('dialog[open] [data-exec-open="ex_ui_a"]').click();
        await page.locator('dialog[open][data-crew-exec] [data-action="execReports"]').click();
        await expect(d.locator('[data-rp-list] li')).toHaveCount(1);
        await expect(d.locator('[data-rp-id="rpt_ui_a_w"]')).toBeVisible();
        await page.keyboard.press('Escape');
        await page.keyboard.press('Escape');

        // ---- a report notification opens that report; reading it changes no report state
        await page.locator('#shell .bell').click();
        await page.locator('dialog[open][data-notifications] [data-nt-kind="crew.report"]').first().locator('[data-action="ntOpen"], button').first().click();
        await expect(dlg(page).locator('[data-rp-detail="rpt_ui_a_w"]')).toBeVisible();
      } finally {
        py(CLEAN);
        await cleanup(page, origin, made);
      }
    });

    test('reports across widths, themes and locales', async ({ page, baseURL }) => {
      test.setTimeout(600_000);
      const origin = new URL(baseURL!).origin;
      let made: string[] = [];
      try {
        await signIn(page, origin);
        py(CLEAN);
        const fx = await fixture(page, origin, 'v');
        made = [fx.worker, fx.lead];
        await relogin(page);
        for (const locale of ['en', 'id'] as const) for (const theme of ['dark', 'light'] as const) for (const width of [1440, 1024, 768, 390, 320]) {
          await page.setViewportSize({ width, height: width < 800 ? 900 : 1000 });
          await page.evaluate(([t, l]) => { localStorage.setItem('crewbit.theme', t!); localStorage.setItem('crewbit.locale', l!); }, [theme, locale]);
          await page.goto('/#/agents');
          await page.reload();
          const tag = `${width}-${theme}-${locale}`;
          await page.locator('[data-action="crReports"]').click();
          const d = dlg(page);
          await expect(d.locator('[data-rp-totals]')).toBeVisible();
          await fits(page, `overview ${tag}`);
          await settled(page);
          await shot(page, `reports-overview-${tag}`);
          if (width === 1440 || width === 320) await axe(page, `overview ${tag}`);
          await d.locator('[data-rp-tab="reports"]').click();
          await expect(d.locator('[data-rp-id="rpt_ui_v_w"]')).toBeVisible();
          await fits(page, `list ${tag}`);
          await settled(page);
          await shot(page, `reports-list-${tag}`);
          await d.locator('[data-rp-tab="escalations"]').click();
          await expect(d.locator('[data-rp-list] li')).toHaveCount(1);
          await fits(page, `escalations ${tag}`);
          await settled(page);
          await shot(page, `reports-escalations-${tag}`);
          if (width === 1440 || width === 320) await axe(page, `escalations ${tag}`);
          await d.locator('[data-rp-id="rpt_ui_v_w"] [data-action="rpOpen"]').click();
          await expect(d.locator('[data-rp-detail]')).toBeVisible();
          await fits(page, `detail ${tag}`);
          await expect(d.locator('[data-rp-detail] dl')).toContainText(locale === 'en' ? 'Failed · The Engine exited with an error' : 'Gagal · Engine berhenti dengan galat');
          // the codes stay available, closed until asked for
          await expect(d.locator('[data-rp-detail] .rr-tech code').first()).toBeHidden();
          await settled(page);
          await shot(page, `reports-detail-${tag}`);
          if (width === 1440 || width === 320) await axe(page, `detail ${tag}`);
          await page.keyboard.press('Escape');
          await expect(d).toHaveCount(0);
          // manager consolidation and the manager's direct reports
          await page.locator('[data-action="crOpen"]').filter({ hasText: 'Lead v profile.' }).click();
          await page.locator('dialog[open] [data-action="crMemberReports"]').click();
          await expect(d.locator('[data-rp-totals]')).toBeVisible();
          await fits(page, `manager ${tag}`);
          await settled(page);
          await shot(page, `reports-manager-${tag}`);
          await expect(d.locator('[data-rp-members]')).toContainText(locale === 'en' ? '1 execution ·' : '1 eksekusi ·');
          if (width === 1440 || width === 320) await axe(page, `manager ${tag}`);
          await d.locator('[data-rp-tab="reports"]').click();
          await expect(d.locator('[data-rp-list] li')).toHaveCount(1);
          await fits(page, `manager direct ${tag}`);
          await settled(page);
          await shot(page, `reports-manager-direct-${tag}`);
          await page.keyboard.press('Escape');
          await expect(d).toHaveCount(0);
          await page.keyboard.press('Escape');
          // the report and escalation notices
          await page.locator('#shell .bell').click();
          const notices = page.locator('dialog[open][data-notifications]');
          await expect(notices.locator('[data-nt-kind="crew.report"]').first()).toBeVisible();
          await expect(notices.locator('[data-nt-kind="crew.report_escalation"]').first()).toContainText(locale === 'en' ? 'manager is unavailable' : 'Manajer Worker v tidak tersedia');
          // words a Crew Member wrote are never translated
          await expect(notices.locator('[data-nt-kind="crew.report"]').first()).toContainText('I cannot reach the ledger');
          await fits(page, `notification ${tag}`);
          await settled(page);
          await shot(page, `reports-notification-${tag}`);
          if (width === 1440 || width === 320) await axe(page, `notification ${tag}`);
          await page.keyboard.press('Escape');
        }
      } finally {
        py(CLEAN);
        await cleanup(page, origin, made);
      }
    });
  });
}
