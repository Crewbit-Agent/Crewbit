import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { clean, db, resume, seedDraft } from './discovery-ui';
import { settled } from './settle';
import { signIn, snap } from './ui-regressions';

// Crew-assisted Project provisioning (#226 Slice C). Registered by foundation.spec.ts before its password mutation.
// The Crew draft and brief are seeded into the disposable E2E database; review, creation, PRD initialization and the
// repository step run through the real server. "GitHub" is a loopback fixture owned by this file, reached through a
// scoped-token integration with a fixture token: none of this is live acceptance.

type Mode = 'ok' | 'refuse' | 'lose';
type Fake = { port: number; repos: Set<string>; mode: Mode; writes: number; close: () => Promise<void> };

async function fakeGithub(): Promise<Fake> {
  const repo = (full: string) => ({ id: 42, full_name: full, private: true, default_branch: 'main', permissions: { push: true } });
  const fake: Fake = { port: 0, repos: new Set(), mode: 'ok', writes: 0, close: async () => undefined };
  const server: Server = createServer((req, res) => {
    let body = '';
    req.on('data', (c: Buffer) => { body += c.toString(); });
    req.on('end', () => {
      const send = (status: number, value: unknown) => {
        res.writeHead(status, { 'content-type': 'application/json', connection: 'close' });
        res.end(JSON.stringify(value));
      };
      if (req.method !== 'GET') fake.writes++;
      if (req.method === 'GET' && req.url === '/user') return send(200, { login: 'me', id: 7, type: 'User' });
      if (req.method === 'GET' && req.url?.startsWith('/repos/')) {
        const full = req.url.slice('/repos/'.length);
        return fake.repos.has(full) ? send(200, repo(full)) : send(404, { message: 'Not Found' });
      }
      if (req.method === 'POST' && req.url === '/user/repos') {
        const full = `me/${(JSON.parse(body) as { name: string }).name}`;
        if (fake.mode === 'refuse') return send(422, { message: 'name already exists' });
        fake.repos.add(full);
        return fake.mode === 'lose' ? send(502, {}) : send(201, repo(full));
      }
      return send(404, { message: 'Not Found' });
    });
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  fake.port = (server.address() as AddressInfo).port;
  fake.close = () => new Promise<void>((done) => server.close(() => done()));
  return fake;
}

/** A connected GitHub integration pointing at the fixture, created through the owner API. */
async function githubIntegration(page: Page, origin: string, port: number): Promise<string> {
  const name = `Fixture GitHub ${port}`;
  const secret = process.env.CREWBIT_E2E_OWNER!;
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  const headers = { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
  const made = await page.request.post('/api/v1/integrations', {
    headers,
    data: { kind: 'github', name, secret: 'ghp_fixture_token_000000000000000000', config: { mode: 'scoped_token', api_base: `http://127.0.0.1:${port}`, allow_local: true } },
  });
  expect(made.status()).toBe(201);
  const id = (await made.json()).id as string;
  expect((await page.request.post(`/api/v1/integrations/${id}/connect`, { headers })).ok()).toBe(true);
  return name;
}

const BRIEF = {
  overview: { name: 'Barberly', description: 'Bookings for independent barbers', problem: '', vision: '', target_users: ['Barbers'] },
  objectives: { business: [], user: [], success_criteria: ['A customer books without calling'] },
  requirements: { functional: ['Book a slot'], non_functional: [], constraints: ['No paid services'], exclusions: [] },
  features: [{ title: 'Calendar', priority: 'must', behaviour: 'Shows free slots' }],
  technical: { architecture: '', technology: ['Rust'], platforms: ['Web'], deployment: '', integrations: [] },
  planning: { milestones: [], risks: ['No-shows'], assumptions: [], dependencies: [], open_questions: ['Which payment method?'], next_steps: [] },
  decisions: [{ text: 'Use SQLite', status: 'confirmed' }, { text: 'Send SMS reminders', status: 'recommended' }],
};

function seedReady(id: string, title = 'Barber booking') {
  seedDraft(id, title);
  db(`c.execute("UPDATE discovery_briefs SET body_json=? WHERE session_id=? AND revision=1",(json.dumps(spec['brief']),spec['id']))`, { id, brief: BRIEF });
}

const TEMPLATE = 'prov-ui-template';

// Template versions are immutable, so cleanup retires the fixture Template instead of deleting it.
/** A stored Template and two registry Skills selected on the draft, as the Slice B draft form records them. */
function seedStart(id: string): void {
  db(`
now=spec['now']; tid=spec['tid']
c.execute("INSERT OR IGNORE INTO template_items(id,scope_project_id,category,title,status,version_no,row_version,created_at,updated_at) VALUES(?,NULL,'product','Booking Web Template','draft',1,1,?,?)",(tid,now,now))
c.execute("UPDATE template_items SET status='draft' WHERE id=?",(tid,))
c.execute("INSERT OR IGNORE INTO template_versions(id,template_id,version_no,payload_json,digest,provenance_json,created_at) VALUES(?,?,1,?,'fixture-digest','{}',?)",(tid+'-v1',tid,json.dumps({'markdown':'## Requirements\\nTEMPLATE-RULE\\n## Testing strategy\\nTEMPLATE-TESTS'}),now))
ids=[r[0] for r in c.execute("SELECT id FROM skills WHERE enabled=1 ORDER BY slug LIMIT 2")]
for k in ids: c.execute("INSERT OR IGNORE INTO crew_member_skills(crew_id,skill_id,pinned_revision,pinned_digest,assigned_by_kind,assigned_by_id,assigned_at) SELECT ?,s.id,r.revision,r.digest,'owner','owner',? FROM skills s JOIN skill_revisions r ON r.skill_id=s.id AND r.revision=s.current_revision WHERE s.id=?",('disc-crew-'+spec['id'],now,k))
c.execute("UPDATE discovery_sessions SET skill_ids_json=?,starting_point_json=? WHERE id=?",(json.dumps(ids),json.dumps({'kind':'template','id':tid}),spec['id']))`,
  { id, tid: TEMPLATE, now: Date.now() });
}

/** Provisioned drafts are retained history, so the fixture removes its own Projects directly. */
function drop(ids: string[]) {
  db(`
for sid in spec['ids']:
 for (p,) in c.execute("SELECT project_id FROM project_provisionings WHERE session_id=?",(sid,)).fetchall():
  c.execute("DELETE FROM project_provisionings WHERE session_id=?",(sid,))
  c.execute("DELETE FROM projects WHERE id=?",(p,))
c.execute("UPDATE template_items SET status='deprecated' WHERE id='prov-ui-template'")
c.execute("DELETE FROM integrations WHERE name LIKE 'Fixture GitHub %'")`, { ids });
  clean(ids);
}

const dialog = (page: Page) => page.locator('dialog[open][data-discovery]');

/** Pick the integration in the shared dropdown. */
async function chooseIntegration(page: Page, name: string) {
  await page.locator('#dod-integration').click();
  await page.getByRole('option', { name }).click();
  await expect(page.locator('#dod-integration')).toContainText(name);
}

// The Create Project action lives on the Projects page.
async function reopen(page: Page, id: string) {
  await page.goto('/#/projects');
  return resume(page, id);
}

async function openReview(page: Page, id: string) {
  const d = await reopen(page, id);
  const toggle = d.locator('[data-action=dodPaneBrief]');
  if (await toggle.isVisible()) await toggle.click();
  await d.locator('[data-action=dodReviewCreate]').click();
  await expect(d.locator('#dod-name')).toHaveValue('Barberly');
  return d;
}

async function reviewPlan(page: Page, slug: string) {
  const d = dialog(page);
  await d.locator('#dod-slug').fill(slug);
  await d.locator('[data-action=dodReview]').click();
  await expect(d.locator('[data-review-plan]')).toBeVisible();
  return d;
}

const projectsWith = async (page: Page, slug: string) =>
  ((await (await page.request.get('/api/v1/projects')).json()).items as { id: string; slug: string }[]).filter((p) => p.slug === slug);

export function registerProvisioningUiTests() {
  test.describe('Crew-assisted Project provisioning (#226 Slice C)', () => {
    test('review, confirm once, land in PRD Studio and keep the discovery history', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      const id = 'prov-ui-create';
      const slug = `barberly-${Date.now()}`;
      seedReady(id);
      try {
        await signIn(page, origin);
        const d = await openReview(page, id);
        await expect(d.locator('[data-action=dodCreateProject]')).toHaveCount(0);
        await reviewPlan(page, slug);
        await expect(d.locator('[data-review-crew]')).toHaveText('Discovery Crew');
        await expect(d.locator('[data-review-decisions=confirmed]')).toContainText('Use SQLite');
        await expect(d.locator('[data-review-decisions=confirmed]')).not.toContainText('SMS');
        await expect(d.locator('[data-review-decisions=recommended]')).toContainText('Send SMS reminders');
        await expect(d.locator('[data-review-empty]')).toContainText('Database schema');
        await expect(d.locator('[data-action=dodCreateProject]')).toBeDisabled();
        expect(await projectsWith(page, slug)).toEqual([]);
        await d.locator('[data-confirm]').check();
        await d.locator('[data-action=dodCreateProject]').dblclick();

        await expect(dialog(page)).toHaveCount(0);
        await expect(page).toHaveURL(/#\/p\/proj_[a-f0-9]+\/prd$/);
        await expect(page.getByRole('heading', { name: 'PRD Studio', level: 1 })).toBeVisible();
        const created = await projectsWith(page, slug);
        expect(created).toHaveLength(1);
        await expect(page.locator('#md-source')).toHaveValue(/Bookings for independent barbers/);
        await page.locator('[data-action=docSection][data-value="1"]').first().click();
        await expect(page.locator('#md-source')).toHaveValue(/Book a slot/);
        await page.locator('[data-action=docSection][data-value="5"]').first().click();
        await expect(page.locator('[data-section-unspecified]')).toBeVisible();

        await page.locator('[data-action=prdDiscovery]').click();
        const history = dialog(page);
        await expect(history.locator('[data-session-provisioned]')).toBeVisible();
        await expect(history.locator('[data-composer-closed]')).toBeAttached();
        await expect(history.locator('[data-chat-empty]')).toContainText('without a Crew conversation');
        await expect(history.locator('[data-composer]')).toHaveCount(0);
        await expect(history.locator('[data-action=dodReviewCreate]')).toHaveCount(0);
        await expect(history.locator('#dod-brief-name')).toBeDisabled();
        const view = await (await page.request.get(`/api/v1/discovery/sessions/${id}`)).json();
        expect([view.state, view.project_id, view.latest_turn]).toEqual(['provisioned', created[0]!.id, null]);

        // a reload and a restored draft show the stored result, never a second creation
        await signIn(page, origin);
        const restored = await reopen(page, id);
        await restored.locator('[data-action=dodProjectStatus]').click();
        await expect(restored.locator('[data-provisioning-status=completed]')).toBeVisible();
        await expect(restored.locator('[data-action=dodCreateProject]')).toHaveCount(0);
        await restored.locator('[data-action=dodOpenProject]').click();
        await expect(page).toHaveURL(new RegExp(`#/p/${created[0]!.id}/prd$`));
        await restored.waitFor({ state: 'detached' });
        await page.goto('/#/projects');
        await page.locator('[data-action=createProject]').first().click();
        await page.locator('[data-action=createWithCrew]').click();
        await dialog(page).locator('[data-tab=drafts]').click();
        await expect(dialog(page).locator(`[data-draft=${id}]`)).toContainText('Project created');
        await expect(dialog(page).locator(`[data-action=dodDeleteDraft][data-id=${id}]`)).toHaveCount(0);
      } finally { drop([id]); }
    });

    test('a changed configuration or brief withdraws the confirmation, and a taken slug creates nothing', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      const id = 'prov-ui-stale';
      const other = 'prov-ui-taken';
      const slug = `taken-${Date.now()}`;
      seedReady(id);
      seedReady(other, 'Other draft');
      try {
        await signIn(page, origin);
        let d = await openReview(page, other);
        await reviewPlan(page, slug);
        await d.locator('[data-confirm]').check();
        await d.locator('[data-action=dodCreateProject]').click();
        await expect(dialog(page)).toHaveCount(0);

        d = await openReview(page, id);
        await reviewPlan(page, slug);
        await d.locator('[data-confirm]').check();
        await d.locator('#dod-description').fill('Edited after review');
        await expect(d.locator('[data-review-plan]')).toHaveCount(0);
        await expect(d.locator('[data-action=dodCreateProject]')).toHaveCount(0);

        await reviewPlan(page, slug);
        await d.locator('[data-confirm]').check();
        await d.locator('[data-action=dodCreateProject]').click();
        await expect(d.locator('[data-review-error=SLUG_TAKEN]')).toBeVisible();
        expect(await projectsWith(page, slug)).toHaveLength(1);

        // another window saves a new brief revision after this one was reviewed
        await reviewPlan(page, `${slug}-2`);
        await d.locator('[data-confirm]').check();
        db(`
sid=spec['id']
c.execute("UPDATE discovery_briefs SET status='superseded' WHERE session_id=? AND status='current'",(sid,))
c.execute("INSERT INTO discovery_briefs(session_id,revision,source,status,base_revision,body_json,owner_sections_json,created_at) SELECT session_id,2,'owner','current',1,body_json,'[]',created_at FROM discovery_briefs WHERE session_id=? AND revision=1",(sid,))
c.execute("UPDATE discovery_sessions SET brief_revision=2 WHERE id=?",(sid,))`, { id });
        await d.locator('[data-action=dodCreateProject]').click();
        await expect(d.locator('[data-review-error=BRIEF_REVISION_CONFLICT]')).toBeVisible();
        await expect(d.locator('[data-review-plan]')).toHaveCount(0);
        await expect(d.locator('#dod-config-title ~ .pill')).toContainText('v2');
        expect(await projectsWith(page, `${slug}-2`)).toEqual([]);
        await d.locator('[data-action=dodReviewBack]').first().click();
        await expect(d.locator('[data-discovery-session]')).toBeVisible();
      } finally { drop([id, other]); }
    });

    test('repository creation needs authorization, recovers honestly and never replays', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      const ids = ['prov-ui-refused', 'prov-ui-lost', 'prov-ui-existing'];
      const fake = await fakeGithub();
      ids.forEach((id) => seedReady(id));
      const stamp = Date.now();
      try {
        await signIn(page, origin);
        const integration = await githubIntegration(page, origin, fake.port);
        await signIn(page, origin);
        const writesBefore = fake.writes;

        const start = async (id: string, kind: 'new' | 'existing', repo: string) => {
          const d = await openReview(page, id);
          await d.locator(`input[name=dod-review-repo][value=${kind}]`).check();
          await chooseIntegration(page, integration);
          await d.locator('#dod-full-name').fill(repo);
          await reviewPlan(page, `${id}-${stamp}`);
          await d.locator('[data-confirm]').check();
          return d;
        };

        fake.mode = 'refuse';
        let d = await start(ids[0]!, 'new', `me/refused-${stamp}`);
        await expect(d.locator('[data-review-operations]')).toContainText('creates one empty repository');
        await expect(d.locator('[data-action=dodCreateProject]')).toBeDisabled();
        expect(fake.writes).toBe(writesBefore);
        await d.locator('[data-authorize]').check();
        await d.locator('[data-action=dodCreateProject]').click();
        await expect(d.locator('[data-provisioning-status=failed]')).toBeVisible();
        await expect(d.locator('[data-repository-error=VALIDATION_FAILED]')).toBeVisible();
        expect(await projectsWith(page, `${ids[0]}-${stamp}`)).toHaveLength(1);
        await d.locator('[data-action=dodRepoSkip]').click();
        await expect(d.locator('[data-provisioning-status=completed]')).toContainText('Local only');
        await page.keyboard.press('Escape');

        fake.mode = 'lose';
        d = await start(ids[1]!, 'new', `me/lost-${stamp}`);
        await d.locator('[data-authorize]').check();
        await d.locator('[data-action=dodCreateProject]').click();
        await expect(d.locator('[data-provisioning-status=owner_review_required]')).toBeVisible();
        await expect(d.locator('[data-action=dodRepoRun]')).toHaveCount(0);
        const writes = fake.writes;
        await d.locator('[data-action=dodRepoReconcile]').click();
        await expect(d.locator('[data-provisioning-status=owner_review_required]')).toBeVisible();
        await d.locator('[data-action=dodRepoAdopt]').click();
        await expect(d.locator('[data-provisioning-status=completed]')).toContainText('Repository linked');
        expect(fake.writes).toBe(writes);
        await page.keyboard.press('Escape');

        fake.repos.add(`me/present-${stamp}`);
        d = await start(ids[2]!, 'existing', `me/present-${stamp}`);
        await d.locator('[data-action=dodCreateProject]').click();
        await expect(dialog(page)).toHaveCount(0);
        await expect(page).toHaveURL(/\/prd$/);
        expect(fake.writes).toBe(writes);
        const [project] = await projectsWith(page, `${ids[2]}-${stamp}`);
        const scm = await (await page.request.get(`/api/v1/projects/${project!.id}/scm`)).json();
        expect([scm.repository_name, scm.policy_verified]).toEqual([`present-${stamp}`, 0]);
      } finally {
        drop(ids);
        await fake.close();
      }
    });

    test('a Template starting point and several Skills are reviewed, recorded and fill only gaps', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      const id = 'prov-ui-template-draft';
      const slug = `templated-${Date.now()}`;
      seedReady(id);
      try {
        await signIn(page, origin);
        seedStart(id);
        const skills = ((await (await page.request.get('/api/v1/skills')).json()).items as { id: string; name: string }[]);
        const selected = (await (await page.request.get(`/api/v1/discovery/sessions/${id}`)).json()).session.skill_ids as string[];
        expect(selected).toHaveLength(2);
        const d = await openReview(page, id);
        await reviewPlan(page, slug);
        for (const skill of selected) await expect(d.locator('[data-review-plan]')).toContainText(skills.find((s) => s.id === skill)!.name);
        await expect(d.locator('[data-review-plan]')).toContainText('Template: Booking Web Template');
        await expect(d.locator('[data-review-skipped]')).toBeVisible();
        await d.locator('[data-confirm]').check();
        await d.locator('[data-action=dodCreateProject]').click();
        await expect(dialog(page)).toHaveCount(0);
        const [project] = await projectsWith(page, slug);
        const record = await (await page.request.get(`/api/v1/projects/${project!.id}/provisioning`)).json();
        expect(record.provisioning.skills).toHaveLength(2);
        const versions = await (await page.request.get(`/api/v1/projects/${project!.id}/prd/versions`)).json();
        expect(versions[0].sections.testing_strategy).toContain('TEMPLATE-TESTS');
        expect(JSON.stringify(versions[0].sections)).not.toContain('TEMPLATE-RULE');
      } finally { drop([id]); }
    });

    for (const [locale, theme] of [['en', 'dark'], ['en', 'light'], ['id', 'dark'], ['id', 'light']] as const) {
      test(`every provisioning surface is accessible and fits all widths (${locale}, ${theme})`, async ({ page, baseURL }) => {
        test.setTimeout(180_000); // eight surfaces x five widths with an axe scan each
        const origin = new URL(baseURL!).origin;
        const id = `prov-ui-look-${locale}-${theme}`;
        const fake = await fakeGithub();
        seedReady(id);
        const check = async (surface: string, scope: string, anchor?: string) => {
          for (const width of [1440, 1024, 768, 390, 320]) {
            await page.setViewportSize({ width, height: 900 });
            await settled(page);
            if (anchor) await page.locator(anchor).evaluate((el) => el.scrollIntoView({ block: 'start' }));
            const where = `${surface} ${locale} ${theme} ${width}`;
            expect(await page.evaluate((sel) => {
              const root = document.querySelector(sel)!;
              const bad: string[] = [];
              if (document.documentElement.scrollWidth > innerWidth) bad.push('page scrolls sideways');
              for (const el of root.querySelectorAll<HTMLElement>('strong,small,p,li,dd,dt,h1,h3,h4,button,input,select,textarea,summary,label')) {
                const r = el.getBoundingClientRect();
                if (r.width && !el.closest('.sr,.dod-tabs,.context-tabs') && (r.left < -1 || r.right > innerWidth + 1)) bad.push(`outside: ${el.tagName} ${el.textContent?.trim().slice(0, 40)}`);
              }
              return bad;
            }, scope), where).toEqual([]);
            expect((await new AxeBuilder({ page }).include(scope).analyze()).violations, where).toEqual([]);
            await snap(page, `provisioning-${surface}-${locale}-${theme}-${width}`);
          }
          await page.setViewportSize({ width: 1440, height: 900 });
        };
        const scope = 'dialog[open][data-discovery]';
        try {
          await signIn(page, origin);
          const integration = await githubIntegration(page, origin, fake.port);
          seedStart(id);
          await page.evaluate(([l, t]) => { localStorage.setItem('crewbit.locale', l!); localStorage.setItem('crewbit.theme', t!); }, [locale, theme]);
          await signIn(page, origin);
          await expect(page.locator('html')).toHaveAttribute('lang', locale);
          await expect(page.locator('html')).toHaveAttribute('data-theme', theme);

          const d = await openReview(page, id);
          await expect(d.locator('[data-review-plan]')).toHaveCount(0);
          await d.locator('input[name=dod-review-repo][value=new]').check();
          await chooseIntegration(page, integration);
          await d.locator('#dod-full-name').fill(`me/look-${locale}-${theme}`);
          await check('configuration', scope);
          await reviewPlan(page, `look-${locale}-${theme}-${Date.now()}`);
          await check('starting-point', scope, '[data-review-plan]');
          await d.locator('[data-review-prd=requirements] summary').click();
          await d.locator('[data-authorize]').check();
          await d.locator('[data-confirm]').check();
          await d.locator('[data-review-operations]').scrollIntoViewIfNeeded();
          await check('confirmation', scope);

          // hold the real request to observe the active state, then let it through
          let release = () => {};
          const held = new Promise<void>((done) => { release = done; });
          await page.route('**/provisioning', async (route) => {
            if (route.request().method() === 'POST') await held;
            await route.continue();
          });
          fake.mode = 'refuse';
          await d.locator('[data-action=dodCreateProject]').click();
          await expect(d.locator('[data-creating]')).toBeVisible();
          await check('creating', scope);
          release();
          await expect(d.locator('[data-provisioning-status=failed]')).toBeVisible();
          await page.unroute('**/provisioning');
          await check('failure', scope);

          db(`c.execute("UPDATE project_provisionings SET repo_state='unknown',repo_error='INTERRUPTED' WHERE session_id=?",(spec['id'],))`, { id });
          await d.locator('[data-action=dodReviewBack]').click();
          await d.locator('[data-action=dodProjectStatus]').click();
          await expect(d.locator('[data-provisioning-status=interrupted]')).toBeVisible();
          await check('interrupted', scope);
          await d.locator('[data-action=dodRepoSkip]').click();
          await expect(d.locator('[data-provisioning-status=completed]')).toBeVisible();
          await check('success', scope);

          await d.locator('[data-action=dodReviewBack]').click();
          await expect(d.locator('[data-session-provisioned]')).toBeVisible();
          await check('history', scope);
          await d.locator('[data-action=dodProjectStatus]').click();
          await d.locator('[data-action=dodOpenProject]').click();
          await expect(dialog(page)).toHaveCount(0);
          await expect(page.locator('[data-action=prdDiscovery]')).toBeVisible();
          await check('prd', '#work');
        } finally {
          drop([id]);
          await fake.close();
        }
      });
    }
  });
}
