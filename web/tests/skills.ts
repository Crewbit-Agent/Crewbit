import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { mkdirSync, mkdtempSync, symlinkSync, writeFileSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { signIn, snap } from './ui-regressions';

// Skill Registry (#184). Registered from foundation.spec.ts so it shares the disposable Rust server.
const secret = process.env.CREWBIT_E2E_OWNER!;
type Json = Record<string, unknown>;

async function headersFor(page: Page, origin: string) {
  const login = await page.request.post('/api/v1/auth/login', { headers: { origin }, data: { password: secret } });
  return { origin, 'X-CSRF-Token': (await login.json()).csrf_token as string };
}
const skillMd = (name: string, body = 'Do the work carefully.') => `---\nname: ${name}\ndescription: Test skill ${name}. Use when testing.\n---\n\n# ${name}\n${body}\n`;
/** A reload drops the in-memory CSRF token, so writes need a fresh sign-in. */
async function relogin(page: Page) {
  await page.context().clearCookies();
  await page.goto('/');
  await page.locator('#auth-login-password').fill(secret);
  await page.locator('[data-auth-submit]').click();
  await expect(page.locator('#shell')).toBeVisible();
}
async function openSkills(page: Page, width = 1440) {
  await page.setViewportSize({ width, height: 900 });
  await page.goto('/#/skills');
  await expect(page.locator('[data-skills-page]')).toBeVisible();
  await expect(page.locator('[data-skill-card]').first()).toBeVisible();
}
const issues = async (page: Page, scope?: string) => {
  const b = new AxeBuilder({ page });
  const r = await (scope ? b.include(scope) : b).analyze();
  return r.violations.map(v => [v.id, ...v.nodes.map(n => n.html.slice(0, 120))]);
};
const card = (page: Page, slug: string) => page.locator(`[data-skill-card="${slug}"]`);
async function menu(page: Page, slug: string, action: string) {
  await card(page, slug).locator('[data-action=skMenu]').click();
  await page.locator(`.sk-menu [data-action=${action}]`).click();
}

/** Rendered (not DOM-only) usability: every item of the open menu is inside the viewport and is what a click would hit. */
async function menuProblems(page: Page) {
  return page.evaluate(() => {
    const m = document.querySelector('.fm-menu') as HTMLElement | null;
    if (!m) return ['menu closed'];
    const bad: string[] = [];
    for (const i of m.querySelectorAll('[role=menuitem]')) {
      const r = i.getBoundingClientRect(), hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      if (r.top < 0 || r.bottom > innerHeight || r.left < 0 || r.right > innerWidth) bad.push(`${i.getAttribute('data-action')} outside viewport`);
      else if (!hit || !(hit === i || i.contains(hit))) bad.push(`${i.getAttribute('data-action')} covered/clipped`);
    }
    if (m.parentElement !== document.body) bad.push('not portalled to body');
    return bad;
  });
}
async function pickMethod(page: Page, method: string) {
  await page.locator('[data-action=skAdd]').click();
  await page.locator(`dialog[open] [data-action=skMethod][data-value=${method}]`).click();
}

export function registerSkillTests() {
  test.describe('skill registry (#184)', () => {
    test('API: 20 built-ins, owner-only, CSRF-protected, bounded lifecycle with real persistence', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      expect((await page.request.get('/api/v1/skills')).status()).toBe(401);
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      const list = await (await page.request.get('/api/v1/skills?origin=builtin')).json();
      expect(list.items).toHaveLength(26);
      expect(list.counts.builtin).toBe(26);
      expect(list.items.map((s: Json) => s.slug)).toEqual(expect.arrayContaining(['project-discovery', 'security-review', 'git-github-workflow', 'technical-documentation']));
      expect((await page.request.post('/api/v1/skills', { headers: { origin }, data: { name: 'No Csrf', description: 'd', category: 'general', instructions: 'x' } })).status()).toBe(403);
      const detail = await (await page.request.get('/api/v1/skills/builtin-security-review')).json();
      expect(detail.skill_md).toContain('## Procedure');
      expect(detail.files.map((f: Json) => f.path)).toEqual(['references/checklist.md']);
      const file = await (await page.request.get('/api/v1/skills/builtin-security-review/files?path=references/checklist.md')).json();
      expect(file.text).toContain('Security review checklist');
      expect((await page.request.get('/api/v1/skills/builtin-security-review/files?path=../x')).status()).toBe(400);
      // built-ins are protected
      expect((await page.request.delete('/api/v1/skills/builtin-debugging', { headers: h })).status()).toBe(409);
      const edit = await page.request.patch('/api/v1/skills/builtin-debugging', { headers: h, data: { name: 'x', description: 'd', category: 'quality', instructions: 'i', base_revision: 1 } });
      expect(edit.status()).toBe(409);
      expect((await edit.json()).field_errors[0].code).toBe('SKILL_READ_ONLY');
      // custom lifecycle
      const created = await page.request.post('/api/v1/skills', { headers: h, data: { name: 'API Custom', description: 'Created via API.', category: 'writing', instructions: 'Step 1' } });
      expect(created.status()).toBe(201);
      const c = await created.json();
      expect([c.slug, c.origin, c.revision]).toEqual(['api-custom', 'custom', 1]);
      expect((await page.request.post('/api/v1/skills', { headers: h, data: { name: 'api custom', description: 'd', category: 'writing', instructions: 'x' } })).status()).toBe(409);
      expect((await page.request.post('/api/v1/skills', { headers: h, data: { name: 'Code Review', description: 'd', category: 'quality', instructions: 'x' } })).status()).toBe(409);
      expect((await page.request.post('/api/v1/skills', { headers: h, data: { name: 'Bad', description: 'd', category: 'nope', instructions: 'x' } })).status()).toBe(400);
      const edited = await (await page.request.patch(`/api/v1/skills/${c.id}`, { headers: h, data: { name: 'API Custom', description: 'Edited.', category: 'writing', instructions: 'Step 2', base_revision: 1 } })).json();
      expect(edited.revision).toBe(2);
      expect((await page.request.patch(`/api/v1/skills/${c.id}`, { headers: h, data: { name: 'API Custom', description: 'Stale.', category: 'writing', instructions: 'x', base_revision: 1 } })).status()).toBe(409);
      const off = await (await page.request.post(`/api/v1/skills/${c.id}/enabled`, { headers: h, data: { enabled: false } })).json();
      expect(off.enabled).toBe(false);
      expect((await (await page.request.get('/api/v1/skills?enabled=false&origin=custom')).json()).items.map((s: Json) => s.slug)).toContain('api-custom');
      const zip = await page.request.get(`/api/v1/skills/${c.id}/export`);
      expect(zip.headers()['content-type']).toBe('application/zip');
      expect((await zip.body()).subarray(0, 4).toString('hex')).toBe('504b0304');
      expect((await page.request.delete(`/api/v1/skills/${c.id}`, { headers: h })).status()).toBe(204);
      expect((await page.request.get(`/api/v1/skills/${c.id}`)).status()).toBe(404);
      expect((await (await page.request.get('/api/v1/skills')).json()).counts.builtin).toBe(26);
    });

    test('API: imports reject unsafe paths, malformed documents, private networks and unauthorised folders', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      const b64 = (s: string) => Buffer.from(s).toString('base64');
      const preview = (data: Json) => page.request.post('/api/v1/skills/imports/preview', { headers: h, data });
      const code = async (r: Awaited<ReturnType<typeof preview>>) => (await r.json()).field_errors?.[0]?.code;
      for (const path of ['../SKILL.md', '/etc/SKILL.md', 'a/../../x/SKILL.md', 'a\\b/SKILL.md', '.git/SKILL.md']) {
        const r = await preview({ kind: 'upload', files: [{ path, content_base64: b64(skillMd('evil')) }] });
        expect(r.status(), path).toBe(400);
        expect(await code(r)).toBe('UNSAFE_PATH');
      }
      expect(await code(await preview({ kind: 'upload', files: [{ path: 'SKILL.md', content_base64: b64('no frontmatter') }] }))).toBe('FRONTMATTER_MISSING');
      expect(await code(await preview({ kind: 'upload', files: [{ path: 'SKILL.md', content_base64: b64('---\nname: Bad Name\ndescription: d\n---\nx') }] }))).toBe('NAME_INVALID');
      expect(await code(await preview({ kind: 'upload', files: [{ path: 'SKILL.md', content_base64: b64(skillMd('big')) }, { path: 'big.bin', content_base64: Buffer.alloc(300 * 1024).toString('base64') }] }))).toBe('FILE_TOO_LARGE');
      expect(await code(await preview({ kind: 'upload', files: [{ path: 'notes.md', content_base64: b64('x') }] }))).toBe('SKILL_MD_MISSING');
      expect(await code(await preview({ kind: 'github', url: 'https://evil.example/o/r' }))).toBe('SOURCE_URL_INVALID');
      expect(await code(await preview({ kind: 'url', url: 'http://example.com/SKILL.md' }))).toBe('INVALID_URL');
      for (const url of ['https://127.0.0.1/SKILL.md', 'https://169.254.169.254/SKILL.md', 'https://10.1.2.3/SKILL.md', 'https://user:pw@example.com/SKILL.md']) {
        const r = await preview({ kind: 'url', url });
        expect(r.status(), url).toBe(400);
      }
      const caps = await (await page.request.get('/api/v1/skills/capabilities')).json();
      expect(caps.import.local).toBe(true);
      expect(await code(await preview({ kind: 'local', path: '/etc' }))).toBe('PATH_NOT_ALLOWED');
      expect(await code(await preview({ kind: 'local', path: caps.import.local_roots[0] + '/../..' }))).toBe('PATH_NOT_ALLOWED');
      expect(await code(await preview({ kind: 'local', path: 'relative' }))).toBe('PATH_NOT_ALLOWED');
      expect((await page.request.post('/api/v1/skills/imports/missing-token/confirm', { headers: h, data: {} })).status()).toBe(404);
    });

    test('Skills page: search, filters, enable/disable persistence, duplicate, edit, export, remove', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      await openSkills(page);
      await expect(page.locator('[data-skill-total]')).toHaveText('26');
      await expect(page.locator('[data-skill-count=builtin]')).toHaveText('26');
      await expect(page.locator('[data-skill-count=custom]')).toHaveText('0');
      await expect(page.locator('[data-skill-card]')).toHaveCount(26);
      // search + category + status filters return real registry rows
      await page.locator('#sk-query').fill('security');
      await expect(card(page, 'security-review')).toBeVisible();
      await expect(page.locator('[data-skill-card]')).not.toHaveCount(26);
      await page.locator('#sk-query').fill('zzzz-no-such-skill');
      await expect(page.locator('[data-sk-empty]')).toBeVisible();
      await page.locator('[data-action=skReset]').first().click();
      await expect(page.locator('[data-skill-card]')).toHaveCount(26);
      await page.locator('#sk-category-filter').selectOption('operations');
      await expect(page.locator('[data-skill-card]')).toHaveCount(2);
      await expect(card(page, 'ci-cd-deployment')).toBeVisible();
      await page.locator('[data-action=skReset]').first().click();
      // built-in card menu: no Edit; Delete is visible but locked and does nothing
      await card(page, 'debugging').locator('[data-action=skMenu]').click();
      await expect(page.locator('.sk-menu [data-action=skEdit]')).toHaveCount(0);
      const locked = page.locator('.sk-menu [data-action=skDelete]');
      await expect(locked).toBeVisible();
      await expect(locked).toHaveAttribute('aria-disabled', 'true');
      await expect(locked).toContainText('Delete');
      await expect(locked).toHaveAttribute('title', 'Built-in skills cannot be deleted.');
      await snap(page, 'skills-menu-builtin');
      await locked.click({ force: true });
      await expect(page.locator('dialog.confirm-dialog[open]')).toHaveCount(0);
      await expect(card(page, 'debugging')).toBeVisible();
      await expect(card(page, 'debugging')).not.toContainText(/\br\d+\b/);
      await page.keyboard.press('Escape');
      await expect(page.locator('.sk-menu')).toHaveCount(0);
      // disable persists across reload
      await card(page, 'debugging').locator('[data-action=skToggle]').click();
      await expect(card(page, 'debugging')).toHaveAttribute('data-skill-enabled', 'false');
      await page.reload();
      await expect(card(page, 'debugging')).toHaveAttribute('data-skill-enabled', 'false');
      await page.locator('#sk-state-filter').selectOption('disabled');
      await expect(page.locator('[data-skill-card]')).toHaveCount(1);
      await relogin(page);
      await openSkills(page);
      await card(page, 'debugging').locator('[data-action=skToggle]').click();
      await expect(card(page, 'debugging')).toHaveAttribute('data-skill-enabled', 'true');
      // duplicate a built-in into a Custom skill
      await menu(page, 'code-review', 'skDuplicate');
      await expect(card(page, 'code-review-copy')).toHaveAttribute('data-skill-origin', 'custom');
      await expect(page.locator('[data-skill-count=custom]')).toHaveText('1');
      await expect(card(page, 'code-review')).toHaveAttribute('data-skill-origin', 'builtin');
      // edit the copy: unsaved-change guard, then save
      await menu(page, 'code-review-copy', 'skEdit');
      const editor = page.locator('dialog[open]');
      await expect(editor.locator('#sk-instructions')).toHaveValue(/## Procedure/);
      await editor.locator('#sk-instructions').fill('Edited procedure for the copy.');
      await editor.locator('[data-action=skEditCancel]').click();
      await expect(editor.locator('[data-sk-discard]')).toBeVisible();
      await editor.locator('button', { hasText: 'Keep editing' }).click();
      await editor.locator('#sk-description').fill('Edited description of the copy.');
      await editor.locator('[data-action=skSave]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await expect(page.locator('[data-sk-notice]')).toContainText('Saved');
      await card(page, 'code-review-copy').locator('[data-action=skOpen]').click();
      const inspect = page.locator('dialog[open]');
      await expect(inspect.locator('[data-sk-instructions]')).toContainText('Edited procedure for the copy.');
      await expect(inspect).toContainText('Edited description of the copy.');
      await expect(inspect.locator('[data-sk-raw]')).toContainText('name: code-review-copy');
      await page.waitForTimeout(400);
      await snap(page, 'skills-inspect');
      await expect(inspect).not.toContainText('A skill is reusable instructions');
      await expect(inspect.getByRole('heading', { name: 'Revisions' })).toHaveCount(0);
      await page.keyboard.press('Escape');
      await page.reload();
      await expect(card(page, 'code-review-copy')).not.toContainText(/\br\d+\b/);
      // export downloads a real zip
      await card(page, 'code-review-copy').locator('[data-action=skMenu]').click();
      const [download] = await Promise.all([page.waitForEvent('download'), page.locator('.sk-menu [data-action=skExport]').click()]);
      expect(download.suggestedFilename()).toBe('code-review-copy.zip');
      expect(readFileSync((await download.path())!).subarray(0, 2).toString()).toBe('PK');
      // native confirmation, cancel keeps it; confirm removes only this skill
      await relogin(page);
      await openSkills(page);
      await menu(page, 'code-review-copy', 'skDelete');
      const confirm = page.locator('dialog.confirm-dialog[open]');
      await expect(confirm).toContainText('Delete Skill?');
      await page.waitForTimeout(400);
      await snap(page, 'skills-delete-confirm');
      await expect(confirm).toContainText(/Are you sure you want to delete ".+"\? This action cannot be undone\./);
      await confirm.locator('[data-action=confirmCancel]').click();
      await expect(card(page, 'code-review-copy')).toBeVisible();
      await menu(page, 'code-review-copy', 'skDelete');
      await page.locator('dialog.confirm-dialog[open] [data-action=confirmOk]').click();
      await expect(card(page, 'code-review-copy')).toHaveCount(0);
      await expect(page.locator('[data-skill-count=builtin]')).toHaveText('26');
      expect(await issues(page)).toEqual([]);
    });

    test('Add Skill: create custom skill with field validation; import SKILL.md, a folder with scripts and a server folder after review', async ({ page, baseURL }) => {
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      await openSkills(page);
      // create: field-specific validation (name collides with a Built-in)
      await pickMethod(page, 'create');
      let dlg = page.locator('dialog[open]');
      await dlg.locator('#sk-name').fill('Code Review');
      await dlg.locator('#sk-description').fill('A skill.');
      await dlg.locator('#sk-instructions').fill('Steps.');
      await expect(dlg.locator('#sk-name-hint')).toContainText('code-review');
      await dlg.locator('[data-action=skSave]').click();
      await expect(dlg.locator('#sk-name-hint ~ .sk-error')).toContainText('Built-in');
      await page.waitForTimeout(400);
      await snap(page, 'skills-editor');
      await dlg.locator('#sk-name').fill('Release Checklist');
      await dlg.locator('#sk-category').selectOption('operations');
      await dlg.locator('[data-action=skTab][data-value=preview]').click();
      await expect(dlg.locator('[data-sk-preview]')).toContainText('Steps.');
      await dlg.locator('[data-action=skSave]').click();
      await expect(card(page, 'release-checklist')).toHaveAttribute('data-skill-origin', 'custom');
      // import a single SKILL.md by upload
      await pickMethod(page, 'upload');
      dlg = page.locator('dialog[open]');
      await dlg.locator('#sk-files').setInputFiles({ name: 'SKILL.md', mimeType: 'text/markdown', buffer: Buffer.from(skillMd('uploaded-doc', 'Uploaded body text.')) });
      await dlg.locator('[data-action=skReview]').click();
      await expect(dlg.locator('[data-sk-review=name]')).toContainText('uploaded-doc');
      await expect(dlg.locator('[data-sk-review=scripts]')).toContainText('None');
      await dlg.locator('[data-action=skImportConfirm]').click();
      await expect(card(page, 'uploaded-doc')).toHaveAttribute('data-skill-origin', 'imported');
      await expect(card(page, 'uploaded-doc')).toHaveAttribute('data-skill-enabled', 'true');
      // imported skill deletion through the real UI (counts update)
      await pickMethod(page, 'upload');
      dlg = page.locator('dialog[open]');
      await dlg.locator('#sk-files').setInputFiles({ name: 'SKILL.md', mimeType: 'text/markdown', buffer: Buffer.from(skillMd('delete-me', 'Disposable.')) });
      await dlg.locator('[data-action=skReview]').click();
      await dlg.locator('[data-action=skImportConfirm]').click();
      await expect(page.locator('[data-skill-count=imported]')).toHaveText('2');
      await menu(page, 'delete-me', 'skDelete');
      await expect(page.locator('dialog.confirm-dialog[open]')).toContainText('This action cannot be undone.');
      await page.locator('dialog.confirm-dialog[open] [data-action=confirmOk]').click();
      await expect(card(page, 'delete-me')).toHaveCount(0);
      await expect(page.locator('[data-skill-count=imported]')).toHaveText('1');
      // the import cancel path leaves nothing behind
      await pickMethod(page, 'upload');
      dlg = page.locator('dialog[open]');
      await dlg.locator('#sk-files').setInputFiles({ name: 'SKILL.md', mimeType: 'text/markdown', buffer: Buffer.from(skillMd('cancelled-doc')) });
      await dlg.locator('[data-action=skReview]').click();
      await dlg.locator('[data-action=skImportCancel]').click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await expect(card(page, 'cancelled-doc')).toHaveCount(0);
      // malformed document is rejected with a field-level message
      await pickMethod(page, 'upload');
      dlg = page.locator('dialog[open]');
      await dlg.locator('#sk-files').setInputFiles({ name: 'SKILL.md', mimeType: 'text/markdown', buffer: Buffer.from('# no frontmatter') });
      await dlg.locator('[data-action=skReview]').click();
      await expect(dlg.locator('[data-sk-error]')).toContainText('frontmatter');
      await page.keyboard.press('Escape');
      // import a folder that contains a script: warned, not enabled by default, never executed
      const dir = mkdtempSync(join(tmpdir(), 'crewbit-skill-'));
      const folder = join(dir, 'folder-skill');
      mkdirSync(join(folder, 'scripts'), { recursive: true });
      mkdirSync(join(folder, 'references'));
      writeFileSync(join(folder, 'SKILL.md'), skillMd('folder-skill'));
      writeFileSync(join(folder, 'scripts', 'touch.sh'), '#!/bin/sh\ntouch "$0.executed"\n', { mode: 0o755 });
      writeFileSync(join(folder, 'references', 'notes.md'), 'Reference notes.');
      await pickMethod(page, 'upload');
      dlg = page.locator('dialog[open]');
      await dlg.locator('#sk-folder').setInputFiles(folder);
      await dlg.locator('[data-action=skReview]').click();
      await expect(dlg.locator('[data-sk-review=scripts]')).toContainText('never run automatically');
      await expect(dlg.locator('[data-sk-warning=contains_scripts]')).toBeVisible();
      await expect(dlg.locator('#sk-enable')).not.toBeChecked();
      await page.waitForTimeout(400);
      await snap(page, 'skills-import-review');
      await dlg.locator('[data-action=skImportConfirm]').click();
      await expect(card(page, 'folder-skill')).toHaveAttribute('data-skill-enabled', 'false');
      await expect(card(page, 'folder-skill')).toContainText(/scripts/i);
      await card(page, 'folder-skill').locator('[data-action=skOpen]').click();
      await page.locator('dialog[open] [data-action=skFile][data-value="references/notes.md"]').click();
      await expect(page.locator('dialog[open] [data-sk-file]')).toContainText('Reference notes.');
      await page.keyboard.press('Escape');
      expect(() => readFileSync(join(folder, 'scripts', 'touch.sh.executed'))).toThrow();
      // server-folder import: only inside the authorised root; symlinks rejected
      const caps = await (await page.request.get('/api/v1/skills/capabilities')).json();
      const root = caps.import.local_roots[0] as string;
      const local = join(root, 'local-skill');
      mkdirSync(local);
      writeFileSync(join(local, 'SKILL.md'), skillMd('local-skill', 'From the server folder.'));
      await pickMethod(page, 'local');
      dlg = page.locator('dialog[open]');
      await expect(dlg).toContainText('not on your browser');
      await dlg.locator('#sk-source').fill('/etc');
      await dlg.locator('[data-action=skReview]').click();
      await expect(dlg.locator('[data-sk-error]')).toContainText('outside');
      await dlg.locator('#sk-source').fill(local);
      await dlg.locator('[data-action=skReview]').click();
      await expect(dlg.locator('[data-sk-review=source]')).toContainText('local-skill');
      await expect(dlg.locator('[data-sk-review=source]')).not.toContainText(root);
      await dlg.locator('[data-action=skImportConfirm]').click();
      await expect(card(page, 'local-skill')).toHaveAttribute('data-skill-origin', 'imported');
      // API phase (a new API login replaces the browser session, so it comes last)
      const h = await headersFor(page, origin);
      symlinkSync('/etc/hosts', join(local, 'linked'));
      const r = await page.request.post('/api/v1/skills/imports/preview', { headers: h, data: { kind: 'local', path: local } });
      expect((await r.json()).field_errors[0].code).toBe('UNSAFE_ENTRY');
      // update flow: re-import changed content requires explicit replace
      writeFileSync(join(local, 'SKILL.md'), skillMd('local-skill', 'Changed on the server.'));
      await page.request.delete('/api/v1/skills/imports/none', { headers: h });
      const p2 = await page.request.post('/api/v1/skills/imports/preview', { headers: h, data: { kind: 'upload', files: [{ path: 'SKILL.md', content_base64: Buffer.from(skillMd('uploaded-doc', 'Changed body.')).toString('base64') }] } });
      const review = await p2.json();
      expect(review.existing).toMatchObject({ origin: 'imported', same_content: false });
      const refuse = await page.request.post(`/api/v1/skills/imports/${review.token}/confirm`, { headers: h, data: {} });
      expect(refuse.status()).toBe(409);
      expect((await refuse.json()).field_errors[0].code).toBe('SKILL_NAME_TAKEN');
      const p3 = await (await page.request.post('/api/v1/skills/imports/preview', { headers: h, data: { kind: 'upload', files: [{ path: 'SKILL.md', content_base64: Buffer.from(skillMd('uploaded-doc', 'Changed body.')).toString('base64') }] } })).json();
      const ok = await (await page.request.post(`/api/v1/skills/imports/${p3.token}/confirm`, { headers: h, data: { replace: true } })).json();
      expect([ok.outcome, ok.skill.revision]).toEqual(['updated', 2]);
    });

    test('Skills page: empty/error states, mobile layout, Indonesian, themes and accessibility', async ({ page, baseURL }) => {
      test.setTimeout(120_000);
      await signIn(page, new URL(baseURL!).origin);
      await relogin(page); // Add Skill is a write: needs an in-memory CSRF token
      for (const theme of ['dark', 'light']) {
        await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
        for (const width of [1440, 768, 390]) {
          await openSkills(page, width);
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${theme} ${width}`).toBe(true);
          await snap(page, `skills-${theme}-${width}`);
          if (process.env.CREWBIT_SHOTS_DIR) await page.screenshot({ path: `${process.env.CREWBIT_SHOTS_DIR}/skills-all-${theme}-${width}.png`, fullPage: true });
        }
      }
      await page.waitForTimeout(400); // theme transition
      expect(await issues(page)).toEqual([]);
      // add dialog, accessible
      await page.locator('[data-action=skAdd]').click();
      await expect(page.locator('dialog[open] [data-action=skMethod]')).toHaveCount(5);
      await page.waitForTimeout(400); // dialog reveal animation
      await snap(page, 'skills-add');
      expect(await issues(page, 'dialog[open]')).toEqual([]);
      await page.keyboard.press('Escape');
      await page.setViewportSize({ width: 1440, height: 900 });
      // error state when the registry cannot be loaded
      await page.route(/\/api\/v1\/skills(\?.*)?$/, r => r.fulfill({ status: 500, contentType: 'application/problem+json', body: JSON.stringify({ code: 'INTERNAL_ERROR', message: 'x', request_id: 'r', retryable: true }) }));
      await page.goto('/#/skills');
      await page.reload();
      await expect(page.locator('[data-sk-load-error]')).toBeVisible();
      await snap(page, 'skills-error');
      await page.unroute(/\/api\/v1\/skills(\?.*)?$/);
      // Indonesian labels
      await page.goto('/#/skills');
      await page.reload();
      await page.locator('#shell .lang-direct').click();
      await page.locator('.popover .menu-item', { hasText: 'Bahasa Indonesia' }).click();
      await expect(page.locator('[data-action=skAdd]')).toContainText('Tambah Skill');
      await expect(page.locator('[data-skill-card]').first()).toBeVisible();
      await snap(page, 'skills-id');
      await page.locator('#sk-query').fill('zzzz-none');
      await expect(page.locator('[data-sk-empty]')).toContainText('Tidak ada skill yang cocok');
      await snap(page, 'skills-empty');
      await page.locator('#shell .lang-direct').click();
      await page.locator('.popover .menu-item', { hasText: 'English' }).click();
    });

    test('card context menus are never clipped, flip at viewport edges and stay anchored (#184)', async ({ page, baseURL }) => {
      test.setTimeout(240_000);
      const origin = new URL(baseURL!).origin;
      await signIn(page, origin);
      const h = await headersFor(page, origin);
      expect((await page.request.post('/api/v1/skills', { headers: h, data: { name: 'menu-custom', description: 'Disposable menu test skill.', category: 'general', instructions: 'x' } })).status()).toBe(201);
      const pv = await (await page.request.post('/api/v1/skills/imports/preview', { headers: h, data: { kind: 'upload', files: [{ path: 'SKILL.md', content_base64: Buffer.from(skillMd('menu-imported')).toString('base64') }] } })).json();
      expect((await page.request.post(`/api/v1/skills/imports/${pv.token}/confirm`, { headers: h, data: {} })).ok()).toBe(true);
      await relogin(page);
      const expected: Record<string, string[]> = {
        'project-discovery': ['skInspect', 'skDuplicate', 'skExport', 'skDelete'],
        'menu-custom': ['skInspect', 'skEdit', 'skDuplicate', 'skExport', 'skDelete'],
        'menu-imported': ['skInspect', 'skDuplicate', 'skExport', 'skDelete']
      };
      const sides = new Set<string>();
      for (const [w, ht] of [[1440, 900], [820, 1000], [390, 844]] as const) {
        await openSkills(page, w);
        await page.setViewportSize({ width: w, height: ht });
        for (const [slug, actions] of Object.entries(expected)) {
          for (const block of ['start', 'center', 'end'] as const) {
            const c = card(page, slug);
            await c.evaluate((e, b) => e.scrollIntoView({ block: b as ScrollLogicalPosition }), block);
            const trigger = c.locator('[data-action=skMenu]');
            await trigger.click();
            const menuEl = page.locator('.fm-menu');
            await expect(menuEl).toBeVisible();
            expect(await menuEl.locator('[role=menuitem]').evaluateAll(a => a.map(x => x.getAttribute('data-action')))).toEqual(actions);
            expect(await menuProblems(page), `${slug} ${block} ${w}`).toEqual([]);
            sides.add(await menuEl.evaluate(e => (e as HTMLElement).dataset.placement!));
            // anchored: menu edge sits a few px from the trigger on the placement side
            const [m, t] = [await menuEl.boundingBox(), await trigger.boundingBox()];
            expect(Math.min(Math.abs(m!.y - (t!.y + t!.height)), Math.abs(m!.y + m!.height - t!.y))).toBeLessThanOrEqual(8);
            if (slug === 'project-discovery') {
              const del = menuEl.locator('[data-action=skDelete]');
              await expect(del).toHaveAttribute('aria-disabled', 'true');
              await expect(del).toBeInViewport();
            }
            await page.keyboard.press('Escape');
            await expect(menuEl).toHaveCount(0);
            await expect(trigger).toBeFocused();
          }
        }
      }
      expect([...sides].sort(), 'both opening directions are exercised').toEqual(['above', 'below']);
      // one menu at a time, outside click closes, scrolling keeps the menu on its trigger, keyboard navigation
      await openSkills(page, 1440);
      await page.setViewportSize({ width: 1440, height: 900 });
      await card(page, 'debugging').locator('[data-action=skMenu]').click();
      await card(page, 'code-review').locator('[data-action=skMenu]').click();
      await expect(page.locator('.fm-menu')).toHaveCount(1);
      await page.keyboard.press('ArrowDown');
      await expect(page.locator('.fm-menu [role=menuitem]').nth(1)).toBeFocused();
      await page.keyboard.press('End');
      await expect(page.locator('.fm-menu [role=menuitem]').last()).toBeFocused();
      await page.keyboard.press('Home');
      await expect(page.locator('.fm-menu [role=menuitem]').first()).toBeFocused();
      const trg = card(page, 'code-review').locator('[data-action=skMenu]');
      await page.evaluate(() => scrollBy(0, 30));
      await page.waitForTimeout(150);
      const [m2, t2] = [await page.locator('.fm-menu').boundingBox(), await trg.boundingBox()];
      expect(Math.min(Math.abs(m2!.y - (t2!.y + t2!.height)), Math.abs(m2!.y + m2!.height - t2!.y))).toBeLessThanOrEqual(8);
      await page.setViewportSize({ width: 700, height: 520 }); // resizing re-places the open menu inside the new viewport
      await page.waitForTimeout(200);
      // either the menu was re-placed inside the new viewport, or its trigger left the viewport and the menu closed
      if (await page.locator('.fm-menu').count()) expect(await menuProblems(page), 'after resize').toEqual([]);
      else expect(await trg.isVisible() && await trg.evaluate(e => { const r = e.getBoundingClientRect(); return r.top >= 0 && r.bottom <= innerHeight; })).toBe(false);
      await page.mouse.click(6, 300);
      await expect(page.locator('.fm-menu')).toHaveCount(0);
      await page.setViewportSize({ width: 1440, height: 900 });
      // choosing an action closes the menu and does not trigger the card underneath
      await menu(page, 'menu-custom', 'skInspect');
      await expect(page.locator('.fm-menu')).toHaveCount(0);
      await expect(page.locator('dialog[open]')).toHaveCount(1);
      await page.keyboard.press('Escape');
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      // Delete works for disposable Custom and Imported skills (never owner-created ones) and the Built-in one stays locked
      for (const slug of ['menu-custom', 'menu-imported']) {
        await menu(page, slug, 'skDelete');
        await page.locator('dialog.confirm-dialog[open] [data-action=confirmOk]').click();
        await expect(card(page, slug)).toHaveCount(0);
      }
      await expect(card(page, 'project-discovery')).toBeVisible();
    });
  });
}
