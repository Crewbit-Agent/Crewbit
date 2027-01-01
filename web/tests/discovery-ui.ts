import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { execFileSync } from 'node:child_process';
import { settled } from './settle';
import { project, signIn, snap } from './ui-regressions';

// Project Discovery UI (#226 Slice B). Registered by foundation.spec.ts before its password mutation.
// Fixtures use only disposable E2E SQLite data. No provider call or inference is faked.
type Json = Record<string, unknown>;

export function db(script: string, arg: Json = {}) {
  execFileSync('python3', ['-c', `
import os,sqlite3,sys,json
from pathlib import Path
d=Path(Path(os.environ['CREWBIT_E2E_HINT']).read_text()).resolve()
c=sqlite3.connect((d/'crewbit.sqlite').as_uri()+'?mode=rw',uri=True)
c.execute('pragma foreign_keys=on')
spec=json.loads(sys.argv[1])
${script}
c.commit()
`, JSON.stringify(arg)]);
}

export function seedDraft(id: string, title = 'Discovery fixture') {
  db(`
now=spec['now']; sid=spec['id']; cid=spec['crew']
c.execute("INSERT OR REPLACE INTO crew_members(id,name,role,enabled,creation_source,created_by_kind,created_by_id,row_version,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?)",(cid,'Discovery Crew','Crew',1,'human','owner','owner',1,now,now))
c.execute("INSERT OR REPLACE INTO discovery_sessions(id,owner_id,crew_id,title,skill_ids_json,starting_point_json,repository_intent_json,max_turns,max_requests,max_tokens,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",(sid,'owner',cid,spec['title'],'[]','{"kind":"blank"}','{"kind":"none"}',20,100,200000,now,now))
brief={'overview':{'name':'','description':'','problem':'','vision':'','target_users':[]},'objectives':{'business':[],'user':[],'success_criteria':[]},'requirements':{'functional':[],'non_functional':[],'constraints':[],'exclusions':[]},'features':[],'technical':{'architecture':'','technology':[],'platforms':[],'deployment':'','integrations':[]},'planning':{'milestones':[],'risks':[],'assumptions':[],'dependencies':[],'open_questions':[],'next_steps':[]},'decisions':[]}
c.execute("INSERT OR REPLACE INTO discovery_briefs(session_id,revision,source,status,base_revision,body_json,owner_sections_json,created_at) VALUES(?,?,?,'current',?,?,?,?)",(sid,1,'owner',0,json.dumps(brief),json.dumps([]),now))
c.execute("UPDATE discovery_sessions SET brief_revision=1 WHERE id=?",(sid,))`, { id, title, crew: `disc-crew-${id}`, now: Date.now() });
}

/** One recorded turn (ledger row, job, owner message). Nothing runs: only the real owner API changes it afterwards. */
function seedTurn(id: string, turn: string, state: 'queued' | 'failed' | 'completed', reply = '') {
  db(`
now=spec['now']; sid=spec['id']; tid=spec['turn']; st=spec['state']
seq=c.execute("SELECT COALESCE(MAX(seq),0)+1 FROM discovery_messages WHERE session_id=?",(sid,)).fetchone()[0]
job={'queued':'queued','failed':'failed','completed':'succeeded'}[st]
c.execute("INSERT INTO execution_jobs(id,idempotency_key,kind,payload_json,status,max_attempts,created_at,updated_at) VALUES(?,?,'discovery_turn','{}',?,1,?,?)",(tid,'e2e:'+tid,job,now,now))
c.execute("INSERT INTO discovery_turns(id,job_id,session_id,message_seq,intent,crew_id,crew_name,engine_integration_id,engine_kind,brain_integration_id,model,compat_state,state,outcome_code,max_duration_s,max_requests,max_tokens,max_fallbacks,requested_by,created_at,finished_at) VALUES(?,?,?,?,'chat',?,'Discovery Crew','e2e','open_code','e2e','fixture-model','ready',?,?,300,12,60000,0,'owner',?,?)",(tid,tid,sid,seq,spec['crew'],st,'ENGINE_EXIT_NONZERO' if st=='failed' else None,now,None if st=='queued' else now))
c.execute("INSERT INTO discovery_messages(session_id,seq,role,content,turn_id,created_at) VALUES(?,?,'owner','Plan a booking app for barbers',?,?)",(sid,seq,tid,now))
if spec['reply']: c.execute("INSERT INTO discovery_messages(session_id,seq,role,content,turn_id,created_at) VALUES(?,?,'crew',?,?,?)",(sid,seq+1,spec['reply'],tid,now))
c.execute("UPDATE discovery_sessions SET conversation_revision=conversation_revision+1 WHERE id=?",(sid,))`,
  { id, turn, state, reply, crew: `disc-crew-${id}`, now: Date.now() });
}

/** A stored Crew proposal (revision 2 on base 1) that changes the overview and the features. */
function seedProposal(id: string) {
  db(`
sid=spec['id']
b=json.loads(c.execute("SELECT body_json FROM discovery_briefs WHERE session_id=? AND status='current'",(sid,)).fetchone()[0])
b['overview']['name']='Barberly'; b['overview']['description']='Booking for independent barbers'
b['requirements']['functional']=['Online booking']
c.execute("INSERT INTO discovery_briefs(session_id,revision,source,status,base_revision,body_json,owner_sections_json,created_at) VALUES(?,2,'crew','proposed',1,?,'[]',?)",(sid,json.dumps(b),spec['now']))
c.execute("UPDATE discovery_sessions SET brief_revision=2 WHERE id=?",(sid,))`, { id, now: Date.now() });
}

export async function resume(page: Page, id: string) {
  await page.evaluate((sid) => localStorage.setItem('crewbit.discovery.last', sid), id);
  await page.locator('[data-action=createProject]').first().click();
  await page.locator('[data-action=resumeDraft]').click();
  const d = discovery(page);
  await expect(d.locator('[data-discovery-session]')).toBeVisible();
  return d;
}

export function clean(ids: string[]) {
  db(`
for sid in spec['ids']:
 jobs=[r[0] for r in c.execute("SELECT job_id FROM discovery_turns WHERE session_id=?",(sid,))]
 c.execute("DELETE FROM discovery_turns WHERE session_id=?",(sid,))
 for j in jobs: c.execute("DELETE FROM execution_jobs WHERE id=?",(j,))
 c.execute("DELETE FROM discovery_briefs WHERE session_id=?",(sid,))
 c.execute("DELETE FROM discovery_sessions WHERE id=?",(sid,))
for cid in spec['crew']:
 c.execute("DELETE FROM crew_members WHERE id=?",(cid,))`, { ids, crew: ids.map(id => `disc-crew-${id}`) });
}


function discovery(page: Page) { return page.locator('dialog[open][data-discovery]'); }

export function registerDiscoveryUiTests() {
  test.describe('Project Discovery UI (#226 Slice B)', () => {
    test('chooser keeps Crew-assisted primary and manual creation regression', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const slug = `discovery-manual-${Date.now()}`; // unique, so the scenario can repeat on one server
      const id = await project(page, origin, slug);
      await page.goto('/#/projects');
      const listed = await (await page.request.get('/api/v1/projects')).json();
      expect(listed.items.map((p: { id: string }) => p.id)).toContain(id);
      await expect(page.locator('#work').getByText(slug).first()).toBeVisible();
      await page.locator('[data-action=createProject]').first().click();
      const chooser = page.locator('dialog[open][data-create-chooser]');
      await expect(chooser).toBeVisible();
      await expect(chooser.locator('[data-action=createWithCrew]')).toBeVisible();
      await expect(chooser.locator('[data-action=createManual]')).toBeVisible();
      await expect(chooser).not.toContainText('Create with AI');
      await chooser.locator('[data-action=createManual]').click();
      await expect(page.locator('dialog.wide')).toBeVisible();
      await expect(page.locator('dialog.wide')).toContainText(/Project name|Nama proyek/);
    });

    test('setup shows real eligibility, no preselection, defaults and repository validation', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      await page.goto('/');
      await page.locator('[data-action=createProject]').first().click();
      await page.locator('[data-action=createWithCrew]').click();
      const d = discovery(page);
      await expect(d).toBeVisible();
      await expect(d.locator('[data-discovery-setup]')).toBeVisible();
      await expect(d.locator('input[name=dod-crew]:checked')).toHaveCount(0);
      await expect(d.locator('[data-setup-budget]')).toContainText('20');
      await expect(d.locator('[data-setup-budget]')).toContainText('100');
      await expect(d.locator('[data-setup-budget]')).toContainText('200,000');
      await expect(d.locator('[data-setup-knowledge]')).toContainText(/Knowledge|Pengetahuan/);
      await d.locator('input[name=dod-repo][value=new]').check();
      await d.locator('#dod-repo-name').fill('bad name');
      await expect(d.locator('[data-repo-invalid]')).toBeVisible();
      await expect(d.locator('[data-action=dodCreate]')).toBeDisabled();
      await d.locator('#dod-repo-name').fill('owner/discovery-ui');
      await expect(d.locator('[data-repo-invalid]')).toHaveCount(0);
      await page.setViewportSize({ width: 390, height: 900 });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
      expect((await new AxeBuilder({ page }).include('dialog[data-discovery]').analyze()).violations).toEqual([]);
    });

    test('restores seeded draft, edits brief, preserves budget usage and marks review readiness', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      const id = 'disc-ui-brief';
      seedDraft(id, 'Restored discovery brief');
      try {
        await signIn(page, origin);
        await page.evaluate((sid) => localStorage.setItem('crewbit.discovery.last', sid), id);
        await page.locator('[data-action=createProject]').first().click();
        await page.locator('[data-action=resumeDraft]').click();
        const d = discovery(page);
        await expect(d.locator('[data-discovery-session]')).toBeVisible();
        await expect(d.locator('[data-session-title]')).toHaveText('Restored discovery brief');
        const toggle = d.locator('[data-action=dodPaneBrief]');
        if (await toggle.isVisible()) await toggle.click();
        await expect(d.locator('[data-brief-section]')).toHaveCount(7);
        await d.locator('#dod-brief-name').fill('Restored Project');
        await expect(d.locator('[data-action=dodSaveBrief]')).toBeEnabled();
        const briefSave = page.waitForResponse((response) =>
          response.url().includes(`/api/v1/discovery/sessions/${id}/brief`)
          && response.request().method() === 'PUT'
          && response.ok(),
        );
        await d.locator('[data-action=dodSaveBrief]').click();
        await briefSave;
        await expect(d.locator('[data-brief-saved]')).toContainText('revision v2');
        await expect(d.locator('[data-brief-status]')).toContainText('Saved · revision v2');
        await expect(d.locator('[data-action=dodReviewReady]')).toBeEnabled();
        await d.locator('#dod-budget-turns').fill('25');
        const budgetSave = page.waitForResponse((response) =>
          response.url().includes(`/api/v1/discovery/sessions/${id}/budget`)
          && response.request().method() === 'PUT'
          && response.ok(),
        );
        await d.locator('[data-action=dodSaveBudget]').click();
        await budgetSave;
        await expect(d.locator('[data-action=dodSaveBudget]')).toBeDisabled();
        await expect(d.locator('#dod-budget-turns')).toHaveValue('25');
        await expect(d.locator('[data-action=dodReviewReady]')).toBeEnabled();
        await d.locator('[data-brief-config] summary').click();
        await d.locator('[data-action=dodReviewReady]').click();
        await expect(d.locator('[data-action=dodReviewReady]')).toContainText('not ready for review');
        await expect(d.locator('[data-action=dodReviewReady]')).toHaveAttribute('aria-busy', 'false');
        // On desktop both panes render side by side and the pane switch is hidden
        // (dod-pane-switch is display:none above 959px); on mobile it must be clicked.
        if (await d.locator('[data-action=dodPaneChat]').isVisible({ timeout: 3000 }).catch(() => false)) {
          await d.locator('[data-action=dodPaneChat]').click();
        }
        await expect(d.locator('[data-chat-empty]')).toBeVisible();
      } finally {
        clean([id]);
        await page.context().clearCookies().catch(() => undefined);
      }
    });

    test('real discovery send is refused for an unconfigured Crew Member and stores nothing', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      const id = 'disc-ui-send';
      seedDraft(id, 'Recovery discovery');
      try {
        await signIn(page, origin);
        await page.evaluate((sid) => localStorage.setItem('crewbit.discovery.last', sid), id);
        await page.locator('[data-action=createProject]').first().click();
        await page.locator('[data-action=resumeDraft]').click();
        const d = discovery(page);
        await expect(d.locator('[data-discovery-session]')).toBeVisible();
        await d.locator('#dod-message-input').fill('A real message is required');
        await d.locator('[data-action=dodSend]').click();
        await expect(d.locator('[data-chat-error]')).toBeVisible();
        expect(await d.locator('[data-chat-error]').innerText()).toMatch(/Engine|Crew|runner|boundary/i);
        const messages = await page.request.get(`/api/v1/discovery/sessions/${id}/messages`);
        expect((await messages.json()).items).toEqual([]);
        await expect(d.locator('#dod-message-input')).toHaveValue('A real message is required');
      } finally { clean([id]); }
    });

    test('a queued turn is cancelled and a failed turn stays recoverable through the real API', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      const id = 'disc-ui-recovery';
      const turns = async () => (await (await page.request.get(`/api/v1/discovery/sessions/${id}`)).json()).latest_turn;
      seedDraft(id, 'Turn recovery');
      seedTurn(id, `${id}-t1-${Date.now()}`, 'queued');
      try {
        await signIn(page, origin);
        let d = await resume(page, id);
        await expect(d.locator('[data-turn-processing]')).toBeVisible();
        await d.locator('#dod-message-input').fill('blocked while a turn is open');
        await expect(d.locator('[data-action=dodSend]')).toBeDisabled();
        await d.locator('[data-action=dodCancel]').click();
        await expect(d.locator('[data-turn-banner=cancelled]')).toBeVisible();
        await expect(d.locator('[data-action=dodRetryTurn]')).toBeEnabled();
        expect((await turns()).state).toBe('cancelled');

        const failed = `${id}-t2-${Date.now()}`;
        seedTurn(id, failed, 'failed');
        await signIn(page, origin);
        d = await resume(page, id);
        await expect(d.locator('[data-turn-banner=failed]')).toContainText('ENGINE_EXIT_NONZERO');
        await expect(d.locator('[data-msg-role=owner]')).toHaveCount(2); // history survives both outcomes
        await d.locator('[data-action=dodRetryTurn]').click();
        // The Crew Member has no Engine here: the retry is refused and no new turn is recorded.
        await expect(d.locator('[data-chat-error]')).toBeVisible();
        expect((await turns()).id).toBe(failed);
      } finally { clean([id]); }
    });

    test('a Crew proposal changes nothing until the owner accepts the selected sections', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      const id = 'disc-ui-proposal';
      const stored = async () => (await (await page.request.get(`/api/v1/discovery/sessions/${id}/brief`)).json());
      seedDraft(id, 'Proposal review');
      seedProposal(id);
      try {
        await signIn(page, origin);
        const d = await resume(page, id);
        await expect(d.locator('[data-brief-proposal]')).toBeVisible();
        await expect(d.locator('#dod-brief-name')).toHaveValue('');
        expect(JSON.stringify((await stored()).current)).not.toContain('Barberly');
        // Both sections are preselected, so the proposal can be accepted without touching a checkbox first.
        await expect(d.locator('[data-action=dodAcceptProposal]')).toBeEnabled();
        await d.locator('[data-proposal-section=requirements] [data-action=dodProposalToggle]').uncheck();
        await expect(d.locator('[data-proposal-section=overview] [data-action=dodProposalToggle]')).toBeChecked();
        await d.locator('[data-action=dodAcceptProposal]').click();
        await expect(d.locator('[data-brief-proposal]')).toHaveCount(0);
        await expect(d.locator('#dod-brief-name')).toHaveValue('Barberly');
        const current = JSON.stringify((await stored()).current);
        expect(current).toContain('Barberly');
        expect(current).not.toContain('Online booking'); // the unselected section was not applied
      } finally { clean([id]); }
    });

    for (const [locale, theme] of [['en', 'dark'], ['en', 'light'], ['id', 'dark'], ['id', 'light']] as const) {
      test(`every discovery surface is accessible and fits all widths (${locale}, ${theme})`, async ({ page, baseURL }) => {
        test.setTimeout(120_000); // four surfaces x five widths with an axe scan each
        const origin = new URL(baseURL!).origin;
        const id = `disc-ui-look-${locale}-${theme}`;
        seedDraft(id, 'Barber booking');
        seedTurn(id, `${id}-t1-${Date.now()}`, 'completed', 'Who books the appointment: the customer or the barber?');
        seedProposal(id);
        try {
          await signIn(page, origin);
          await page.evaluate(([l, t, sid]) => {
            localStorage.setItem('crewbit.locale', l!); localStorage.setItem('crewbit.theme', t!); localStorage.setItem('crewbit.discovery.last', sid!);
          }, [locale, theme, id]);
          await page.reload();
          await expect(page.locator('#shell')).toBeVisible();
          await expect(page.locator('html')).toHaveAttribute('lang', locale);
          await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
          const check = async (surface: string, scope: string) => {
            for (const width of [1440, 1024, 768, 390, 320]) {
              await page.setViewportSize({ width, height: 900 });
              const where = `${surface} ${locale} ${theme} ${width}`;
              const panes = surface === 'session' && width < 960 ? ['Chat', 'Brief'] : [''];
              for (const pane of panes) {
                if (pane) await page.locator(`[data-action=dodPane${pane}]`).click();
                await settled(page);
                expect(await page.evaluate((sel) => {
                  const el = document.querySelector(sel)!;
                  const box = el.getBoundingClientRect();
                  return document.documentElement.scrollWidth <= innerWidth && el.scrollWidth <= el.clientWidth + 1 && box.left >= 0 && box.right <= innerWidth;
                }, scope), `${where} overflows`).toBe(true);
                // Text and controls stay inside the viewport, and a Crew card stacks its rows instead of squeezing them side by side.
                expect(await page.evaluate((sel) => {
                  const root = document.querySelector(sel)!;
                  const bad: string[] = [];
                  for (const el of root.querySelectorAll<HTMLElement>('b,strong,small,p,dd,h3,h4,pre,button,input,textarea')) {
                    const r = el.getBoundingClientRect();
                    if (r.width && !el.closest('.sr') && (r.left < -1 || r.right > innerWidth + 1)) bad.push(`outside: ${el.tagName} ${el.textContent?.trim().slice(0, 40)}`);
                  }
                  for (const box of root.querySelectorAll('.dod-crew-grid .dod-crew, .dod-proposal-item .dod-check > span')) {
                    let bottom = -Infinity;
                    for (const child of box.children) {
                      const r = child.getBoundingClientRect();
                      if (r.top < bottom - 1) bad.push(`overlap: ${child.textContent?.trim().slice(0, 40)}`);
                      bottom = r.bottom;
                    }
                  }
                  return bad;
                }, scope), where).toEqual([]);
                expect((await new AxeBuilder({ page }).include(scope).analyze()).violations, where).toEqual([]);
                await snap(page, `discovery-${surface}${pane && `-${pane.toLowerCase()}`}-${locale}-${theme}-${width}`);
              }
            }
            await page.setViewportSize({ width: 1440, height: 900 });
          };
          await page.locator('[data-action=createProject]').first().click();
          await expect(page.locator('dialog[open][data-create-chooser]')).toBeVisible();
          await check('chooser', 'dialog[open][data-create-chooser]');
          await page.locator('[data-action=createWithCrew]').click();
          const d = discovery(page);
          await expect(d.locator('[data-discovery-setup]')).toBeVisible();
          await check('setup', 'dialog[open][data-discovery]');
          await d.locator('[data-tab=drafts]').click();
          await expect(d.locator(`[data-draft=${id}]`)).toContainText('Barber booking');
          await check('drafts', 'dialog[open][data-discovery]');
          await page.keyboard.press('Escape');
          await expect(d).toHaveCount(0);
          const session = await resume(page, id);
          await expect(session.locator('[data-msg-role=crew]')).toBeVisible();
          await expect(session.locator('[data-brief-proposal]')).toBeVisible();
          await check('session', 'dialog[open][data-discovery]');
        } finally { clean([id]); }
      });
    }
  });
}
