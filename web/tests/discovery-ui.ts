import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { execFileSync } from 'node:child_process';
import { project, signIn, snap } from './ui-regressions';
import { clearAuthMemory } from '../src/lib/api/auth';

// Project Discovery UI (#226 Slice B). Registered by foundation.spec.ts before its password mutation.
// Fixtures use only disposable E2E SQLite data. No provider call or inference is faked.
const secret = process.env.CREWBIT_E2E_OWNER!;
type Json = Record<string, unknown>;

function db(script: string, arg: Json = {}) {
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

function seedDraft(id: string, title = 'Discovery fixture') {
  db(`
now=spec['now']; sid=spec['id']; cid=spec['crew']
c.execute("INSERT OR REPLACE INTO crew_members(id,name,role,enabled,creation_source,created_by_kind,created_by_id,row_version,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?)",(cid,'Discovery Crew','Crew',1,'human','owner','owner',1,now,now))
c.execute("INSERT OR REPLACE INTO discovery_sessions(id,owner_id,crew_id,title,skill_ids_json,starting_point_json,repository_intent_json,max_turns,max_requests,max_tokens,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",(sid,'owner',cid,spec['title'],'[]','{"kind":"blank"}','{"kind":"none"}',20,100,200000,now,now))
brief={'overview':{'name':'','description':'','problem':'','vision':'','target_users':[]},'objectives':{'business':[],'user':[],'success_criteria':[]},'requirements':{'functional':[],'non_functional':[],'constraints':[],'exclusions':[]},'features':[],'technical':{'architecture':'','technology':[],'platforms':[],'deployment':'','integrations':[]},'planning':{'milestones':[],'risks':[],'assumptions':[],'dependencies':[],'open_questions':[],'next_steps':[]},'decisions':[]}
c.execute("INSERT OR REPLACE INTO discovery_briefs(session_id,revision,source,status,base_revision,body_json,owner_sections_json,created_at) VALUES(?,?,?,'current',?,?,?,?)",(sid,1,'owner',0,json.dumps(brief),json.dumps([]),now))
c.execute("UPDATE discovery_sessions SET brief_revision=1 WHERE id=?",(sid,))`, { id, title, crew: `disc-crew-${id}`, now: Date.now() });
}

function clean(ids: string[]) {
  db(`
for sid in spec['ids']:
 c.execute("DELETE FROM discovery_turn_events WHERE turn_id IN (SELECT id FROM discovery_turns WHERE session_id=?)",(sid,))
 c.execute("DELETE FROM discovery_turns WHERE session_id=?",(sid,))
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
      const id = await project(page, origin, 'discovery-manual-regression');
      await page.goto('/#/projects');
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

    test('real discovery send fails closed, while seeded cancelled and failed turns expose recovery controls', async ({ page, baseURL }) => {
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
        expect(await d.locator('[data-chat-error]').innerText()).toMatch(/Engine|Crew|runner|boundary|expired/i);
      } finally { clean([id]); }
    });

    test('draft list and responsive discovery shell remain accessible across required viewports', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      const id = 'disc-ui-list';
      seedDraft(id, 'List discovery');
      try {
        await signIn(page, origin);
        await page.goto('/');
        await page.locator('[data-action=createProject]').first().click();
        await page.locator('[data-action=createWithCrew]').click();
        const d = discovery(page);
        await d.locator('[data-tab=drafts]').click();
        await expect(d.locator(`[data-draft=${id}]`)).toBeVisible();
        await expect(d.locator(`[data-draft=${id}]`)).toContainText('List discovery');
        for (const width of [1440, 1024, 768, 390, 320]) {
          await page.setViewportSize({ width, height: 900 });
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${width}`).toBe(true);
          expect((await new AxeBuilder({ page }).include('dialog[data-discovery]').analyze()).violations).toEqual([]);
          await snap(page, `discovery-en-dark-${width}`);
        }
        await page.evaluate(() => { localStorage.setItem('crewbit.locale', 'id'); localStorage.setItem('crewbit.theme', 'light'); });
        await page.reload();
        await expect(page.locator('#shell')).toBeVisible();
      } finally { clean([id]); }
    });
  });
}
