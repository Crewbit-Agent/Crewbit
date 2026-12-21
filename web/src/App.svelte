<script lang="ts">
  import { AuthApiError, changePassword, createProject, getAuthStatus, getPrd, listAgentAdapters, listPrdVersions, listProjects, listWiki, listRoadmapTasks, getScmConnection, listPrototypePages, login, logout, setup, type AgentRegistry, type Project, type PrdDocument, type PrdVersion, type WikiItem, type RoadmapTask, type ScmConnection, type PrototypePage } from './lib/api/auth';

  type View = 'loading' | 'setup' | 'login' | 'workspace';
  let view: View = 'loading';
  let password = '';
  let currentPassword = '';
  let newPassword = '';
  let error = '';
  let notice = '';
  let busy = false;
  let showPassword = false;
  let projects: Project[] = [];
  let projectName = '';
  let projectSlug = '';
  let projectDescription = '';
  let agentRegistry: AgentRegistry | undefined;
  let selectedProject: Project | undefined;
  let prd: PrdDocument | undefined;
  let prdVersions: PrdVersion[] = [];
  let wiki: WikiItem[] = [];
  let prdProblem = '';
  let roadmapTasks: RoadmapTask[] = [];
  let scmConnection: ScmConnection | null = null;
  let prototypePages: PrototypePage[] = [];
  let editorZoom = 100;
  let projectSlugEdited = false;

  function markSlugEdited(): void { projectSlugEdited = true; }
  $: if (!projectSlugEdited && projectName) projectSlug = slugify(projectName);

  function slugify(value: string): string {
    const slug = value.normalize('NFKD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 64);
    return slug.length >= 3 ? slug : `${slug}-project`.slice(0, 64);
  }

  function messageFor(errorValue: unknown, operation: 'auth' | 'project' = 'auth'): string {
    if (!(errorValue instanceof AuthApiError)) return 'Tidak dapat terhubung ke Crewbit. Coba lagi.';
    const code = errorValue.problem?.code;
    if (code === 'TOO_MANY_REQUESTS') return 'Terlalu banyak percobaan. Coba lagi nanti.';
    if (operation === 'project') {
      if (code === 'INVALID_REQUEST') return 'Nama atau slug proyek tidak valid. Gunakan slug 3–64 karakter: huruf kecil, angka, dan tanda hubung.';
      if (code === 'CONFLICT') return 'Slug proyek sudah digunakan. Pilih slug lain.';
      if (code === 'UNAUTHENTICATED' || code === 'CSRF_FAILURE') return 'Sesi kedaluwarsa. Silakan login kembali.';
      if (code === 'FORBIDDEN') return 'Anda tidak berwenang membuat proyek.';
      return 'Proyek tidak dapat dibuat. Coba lagi.';
    }
    if (code === 'UNAUTHENTICATED') return 'Passphrase salah.';
    if (code === 'SETUP_REQUIRED') return 'Crewbit belum disiapkan.';
    if (code === 'FORBIDDEN') return 'Setup hanya dapat dilakukan dari mesin lokal.';
    if (code === 'CONFLICT') return 'Crewbit sudah disiapkan. Silakan login.';
    if (code === 'INVALID_REQUEST') return 'Periksa passphrase dan coba lagi.';
    if (code === 'CSRF_FAILURE') return 'Sesi kedaluwarsa. Silakan login kembali.';
    return 'Permintaan tidak dapat diproses. Coba lagi.';
  }

  async function refresh(): Promise<void> {
    try {
      const status = await getAuthStatus();
      if (status.authenticated) {
        projects = await listProjects();
        agentRegistry = await listAgentAdapters();
        view = 'workspace';
      } else view = status.initialized ? 'login' : 'setup';
    } catch (errorValue) {
      error = messageFor(errorValue);
      view = 'login';
    }
  }

  refresh();

  async function submitAuth(kind: 'setup' | 'login'): Promise<void> {
    error = '';
    notice = '';
    busy = true;
    try {
      if (kind === 'setup') await setup(password); else await login(password);
      password = '';
      view = 'workspace';
      projects = await listProjects();
      agentRegistry = await listAgentAdapters();
      notice = kind === 'setup' ? 'Setup selesai. Selamat datang di Crewbit.' : 'Login berhasil.';
    } catch (errorValue) {
      error = messageFor(errorValue);
      if (errorValue instanceof AuthApiError && errorValue.problem?.code === 'CONFLICT') view = 'login';
    } finally { busy = false; }
  }

  async function addProject(): Promise<void> {
    error = '';
    notice = '';
    busy = true;
    try {
      projectSlug = slugify(projectSlug || projectName);
      await createProject({ name: projectName.trim(), slug: projectSlug, description: projectDescription || undefined });
      projectName = '';
      projectSlug = '';
      projectDescription = '';
      projects = await listProjects();
      notice = 'Proyek lokal dibuat.';
    } catch (errorValue) { error = messageFor(errorValue, 'project'); }
    finally { busy = false; }
  }

  async function openDocuments(project: Project): Promise<void> {
    selectedProject = project;
    prdProblem = '';
    try { prd = await getPrd(project.id); prdVersions = await listPrdVersions(project.id); wiki = await listWiki(project.id); roadmapTasks = await listRoadmapTasks(project.id); scmConnection = await getScmConnection(project.id); prototypePages = await listPrototypePages(project.id); }
    catch { prdProblem = 'Dokumen proyek belum dapat dimuat.'; }
  }

  async function signOut(): Promise<void> {
    error = '';
    busy = true;
    try { await logout(); view = 'login'; notice = 'Anda telah logout.'; }
    catch (errorValue) { error = messageFor(errorValue); view = 'login'; }
    finally { busy = false; }
  }

  async function updatePassword(): Promise<void> {
    error = '';
    notice = '';
    busy = true;
    try {
      await changePassword(currentPassword, newPassword);
      currentPassword = '';
      newPassword = '';
      view = 'login';
      notice = 'Passphrase diubah. Silakan login kembali.';
    } catch (errorValue) { error = messageFor(errorValue); }
    finally { busy = false; }
  }
</script>

<main class="shell">
  <header class="brand"><span class="mark" aria-hidden="true">C</span><span>Crewbit</span></header>
  {#if view === 'loading'}
    <section class="card" aria-busy="true"><p>Memeriksa sesi…</p></section>
  {:else if view === 'workspace'}
    <section class="card" aria-labelledby="welcome-title">
      <p class="eyebrow">Workspace lokal</p><h1 id="welcome-title">Selamat datang di Crewbit</h1>
      {#if notice}<p class="notice" role="status">{notice}</p>{/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <div class="project-section">
        <h2>Proyek lokal</h2>
        {#if projects.length === 0}<p class="muted">Belum ada proyek. Buat proyek pertama Anda.</p>
        {:else}<ul class="project-list">{#each projects as project (project.id)}<li><button class="project-link" type="button" on:click={() => openDocuments(project)}><strong>{project.name}</strong><span>{project.slug} · {project.local_storage_state}</span></button></li>{/each}</ul>{/if}
        <details class="password-panel"><summary>Buat proyek</summary>
          <form on:submit|preventDefault={addProject}>
            <label for="project-name">Nama proyek</label><input id="project-name" bind:value={projectName} required maxlength="200" />
            <label for="project-slug">Slug</label><input id="project-slug" bind:value={projectSlug} required />
            <label for="project-description">Deskripsi (opsional)</label><textarea id="project-description" bind:value={projectDescription} maxlength="1000"></textarea>
            <button type="submit" disabled={busy}>{busy ? 'Membuat…' : 'Buat proyek lokal'}</button>
          </form>
        </details>
      </div>
      {#if selectedProject}<div class="project-section" aria-live="polite"><h2>PRD Studio · {selectedProject.name}</h2>{#if prdProblem}<p class="error">{prdProblem}</p>{:else}<p class="muted">Status PRD: {prd?.status ?? 'draft'} · versi {prdVersions[0]?.version_no ?? '—'}</p><p class="muted">{wiki.length} catatan Wiki Codebase tersimpan.</p><h3>GitHub Development Workflow</h3><p class="muted">{scmConnection ? `${scmConnection.repository_owner}/${scmConnection.repository_name} · actor ${scmConnection.actor_login} · base ${scmConnection.integration_branch}` : 'SCM belum terhubung; mode lokal tetap aktif.'}</p><h3>Prototype editor</h3><div class="editor-toolbar" role="toolbar" aria-label="Prototype editor controls"><button class="secondary" type="button" on:click={() => editorZoom = Math.max(25, editorZoom - 10)} aria-label="Zoom out">−</button><span>{editorZoom}%</span><button class="secondary" type="button" on:click={() => editorZoom = Math.min(400, editorZoom + 10)} aria-label="Zoom in">+</button><button class="secondary" type="button" on:click={() => editorZoom = 100}>Reset</button></div><p class="muted">{prototypePages.length} halaman tersimpan; draf aman dengan ID stabil dan versi.</p><h3>Kanban</h3><div class="kanban" aria-label="Roadmap Kanban">{#each ['backlog', 'planned', 'in_progress', 'review', 'done'] as lane (lane)}<section class="kanban-lane"><h4>{lane}</h4>{#each roadmapTasks.filter((task) => task.lane === lane) as task (task.id)}<article class="kanban-card"><strong>{task.title}</strong><span>{task.priority} · {task.status}</span></article>{/each}</section>{/each}</div>{#if prdVersions[0]}<details><summary>Versi terbaru</summary><pre class="document-preview">{JSON.stringify(prdVersions[0].sections, null, 2)}</pre></details>{/if}{/if}</div>{/if}
      {#if agentRegistry}<div class="project-section"><h2>Agent runtime</h2><p class="muted">Mode manual aktif. Runtime eksternal opsional dan belum dikonfigurasi.</p><ul class="project-list">{#each agentRegistry.supported as adapter (adapter.kind)}<li><strong>{adapter.kind}</strong><span>{adapter.health} · tidak aktif</span></li>{/each}</ul></div>{/if}
      <details class="password-panel"><summary>Ganti passphrase</summary>
        <form on:submit|preventDefault={updatePassword}>
          <label for="current-password">Passphrase saat ini</label>
          <input id="current-password" type="password" autocomplete="current-password" bind:value={currentPassword} required />
          <label for="new-password">Passphrase baru</label>
          <input id="new-password" type="password" autocomplete="new-password" minlength="15" bind:value={newPassword} required />
          <button type="submit" disabled={busy}>{busy ? 'Menyimpan…' : 'Ubah passphrase'}</button>
        </form>
      </details>
      <button class="secondary" type="button" on:click={signOut} disabled={busy}>Logout</button>
    </section>
  {:else}
    <section class="card" aria-labelledby="auth-title">
      <p class="eyebrow">Owner access</p>
      <h1 id="auth-title">{view === 'setup' ? 'Siapkan Crewbit' : 'Login ke Crewbit'}</h1>
      <p class="muted">{view === 'setup' ? 'Buat passphrase owner untuk memulai workspace lokal.' : 'Masukkan passphrase owner Anda.'}</p>
      {#if notice}<p class="notice" role="status">{notice}</p>{/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <form on:submit|preventDefault={() => submitAuth(view === 'setup' ? 'setup' : 'login')}>
        <label for="password">Passphrase</label>
        <div class="password-input"><input id="password" type={showPassword ? 'text' : 'password'} autocomplete={view === 'setup' ? 'new-password' : 'current-password'} minlength={view === 'setup' ? 15 : undefined} bind:value={password} required /><button class="toggle" type="button" on:click={() => showPassword = !showPassword} aria-label={showPassword ? 'Sembunyikan passphrase' : 'Tampilkan passphrase'}>{showPassword ? 'Sembunyikan' : 'Tampilkan'}</button></div>
        <button type="submit" disabled={busy}>{busy ? 'Memproses…' : view === 'setup' ? 'Mulai setup' : 'Login'}</button>
      </form>
      {#if view === 'setup'}<p class="help">Setup hanya tersedia dari mesin lokal dan hanya sekali.</p>{/if}
    </section>
  {/if}
</main>
