<script lang="ts">
  import { onMount } from 'svelte';
  import { AuthApiError, changePassword, createProject, getAuthStatus, getPrd, listAgentAdapters, listPrdVersions, listProjects, listWiki, listRoadmapTasks, getScmConnection, listPrototypePages, login, logout, setup, type AgentRegistry, type Project, type PrdDocument, type PrdVersion, type WikiItem, type RoadmapTask, type ScmConnection, type PrototypePage } from './lib/api/auth';

  type View = 'loading' | 'setup' | 'login' | 'workspace';
  let view: View = 'loading';
  let password = '';
  let currentPassword = '';
  let newPassword = '';
  let error = '';
  let notice = '';
  let busy = false;
  import AuthView from './AuthView.svelte';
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
  let activeRoute = 'Overview';
  let locale: 'en' | 'id' = 'en';
  $: period = new Intl.DateTimeFormat(locale, {month:'long', year:'numeric'}).format(new Date());
  let theme: 'dark' | 'light' = 'dark';
  import Shell from './Shell.svelte';
  import Icon from './Icon.svelte';
  import { groups } from './navigation';

  function navigate(key: string, project = selectedProject) {
    const local = groups.some(group => (group.key === 'development' || group.key === 'source') &&
      group.items.some(item => item.route === key));
    if (local) project ??= projects[0];
    if (local && !project) key = 'projects';
    if (selectedProject !== project) {
      selectedProject = project;
      if (project) void openDocuments(project);
      else localStorage.removeItem('crewbit.selectedProject');
    }
    selectRoute(routeNames.get(key) ?? 'Overview');
  }
  function switchProject(project?: Project) {
    const key = routeFor(activeRoute);
    const group = groups.find(group => group.items.some(item => item.route === key));
    const reset = group?.key === 'workspace' || (!project && (group?.key === 'development' || group?.key === 'source'));
    if (!project) {
      clearProject();
      localStorage.removeItem('crewbit.selectedProject');
    }
    navigate(reset ? 'overview' : key, project);
  }
  const routeNames = new Map<string, string>([
    ['overview','Overview'],['projects','Projects'],['prd','PRD Studio'],['prototype','Prototype Studio'],['kanban','Kanban'],['roadmap','Roadmap'],['wiki','Wiki Codebase'],['repository','Repository'],['issues','Issues'],['branches','Branches'],['pull-requests','Pull Requests'],['ci','CI/CD'],['releases','Releases'],['templates','Template Library'],['knowledge','Knowledge Base'],['history','Project History'],['agents','Agents'],['skills','Skills'],['workflows','Workflows'],['health','Agent Health'],['recovery','Recovery Center'],['logs','Execution Logs'],['usage','Token & Cost Usage'],['resources','Resource Monitor'],['integrations','Integrations'],['notifications','Notifications'],['settings','Settings']
  ]);
  function routeFor(name: string): string { const key = [...routeNames.entries()].find(([, label]) => label === name)?.[0] ?? name.toLowerCase().replaceAll(' ', '-'); return key; }
  function selectRoute(name: string): void { activeRoute = name; const key = routeFor(name); location.hash = selectedProject && groups.some(group => (group.key === 'development' || group.key === 'source') && group.items.some(item => item.route === key)) ? `#/p/${selectedProject.id}/${key}` : `#/${key}`; }
  function readHash(): void {
    const parts = location.hash.replace(/^#\/?/, '').split('/').filter(Boolean);
    const key = parts.at(-1) ?? 'overview';
    activeRoute = routeNames.get(key) ?? 'Overview';
    if (parts[0] === 'p' && parts[1]) {
      const project = projects.find(item => item.id === parts[1]);
      if (project && project !== selectedProject) void openDocuments(project);
      else if (!project && view === 'workspace') activeRoute = 'Projects';
    }
  }
  onMount(() => { theme = (localStorage.getItem('crewbit.theme') as 'dark' | 'light') || 'dark'; locale = (localStorage.getItem('crewbit.locale') as 'en' | 'id') || 'en'; applyPreferences(); readHash(); const handler = () => readHash(); window.addEventListener('hashchange', handler); return () => window.removeEventListener('hashchange', handler); });
  function applyPreferences(): void { document.documentElement.dataset.theme = theme; document.documentElement.lang = locale; localStorage.setItem('crewbit.theme', theme); localStorage.setItem('crewbit.locale', locale); }
  function toggleTheme(): void { theme = theme === 'dark' ? 'light' : 'dark'; applyPreferences(); }
  function toggleLocale(): void { locale = locale === 'en' ? 'id' : 'en'; applyPreferences(); }
  function label(name: string): string { if (locale === 'en') return name; const labels: Record<string,string> = { Overview:'Ringkasan', Projects:'Proyek', 'PRD Studio':'Studio PRD', 'Prototype Studio':'Studio Prototipe', Kanban:'Kanban', Roadmap:'Peta Jalan', 'Wiki Codebase':'Wiki Kode', Repository:'Repositori', Issues:'Isu', Branches:'Cabang', 'Pull Requests':'Pull Request', 'CI/CD':'CI/CD', Releases:'Rilis', 'Template Library':'Pustaka Template', 'Knowledge Base':'Basis Pengetahuan', 'Project History':'Riwayat Proyek', Agents:'Agen', Skills:'Keahlian', Workflows:'Alur Kerja', 'Agent Health':'Kesehatan Agen', 'Recovery Center':'Pusat Pemulihan', 'Execution Logs':'Log Eksekusi', 'Token & Cost Usage':'Penggunaan Token & Biaya', 'Resource Monitor':'Monitor Sumber Daya', Integrations:'Integrasi', Notifications:'Notifikasi', Settings:'Pengaturan' }; return labels[name] ?? name; }
  void agentRegistry; void prd; void prdVersions; void wiki; void prdProblem; void roadmapTasks; void scmConnection; void prototypePages; void editorZoom; void updatePassword;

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
        enterWorkspace();
      } else view = status.initialized ? 'login' : 'setup';
    } catch (errorValue) {
      error = messageFor(errorValue);
      view = 'login';
    }
  }

  onMount(() => { void refresh(); });

  async function submitAuth(kind: 'setup' | 'login'): Promise<void> {
    error = '';
    notice = '';
    busy = true;
    try {
      if (kind === 'setup') await setup(password); else await login(password);
      password = '';
      projects = await listProjects();
      agentRegistry = await listAgentAdapters();
      enterWorkspace();
      notice = kind === 'setup' ? 'Setup selesai. Selamat datang di Crewbit.' : 'Login berhasil.';
    } catch (errorValue) {
      error = messageFor(errorValue);
      if (errorValue instanceof AuthApiError && errorValue.problem?.code === 'CONFLICT') view = 'login';
    } finally { password = ''; busy = false; }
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

  let documentRevision = 0;
  function clearProject() {
    documentRevision++;
    selectedProject = undefined;
    prd = undefined;
    prdVersions = [];
    wiki = [];
    roadmapTasks = [];
    scmConnection = null;
    prototypePages = [];
    prdProblem = '';
  }

  function enterWorkspace() {
    clearProject();
    view = 'workspace';
    readHash();
    const saved = localStorage.getItem('crewbit.selectedProject');
    const project = projects.find(item => item.id === saved);
    if (!selectedProject && project && !location.hash.startsWith('#/p/')) void openDocuments(project);
  }

  async function openDocuments(project: Project): Promise<void> {
    clearProject();
    const revision = documentRevision;
    selectedProject = project;
    localStorage.setItem('crewbit.selectedProject', project.id);
    const results = await Promise.allSettled([
      getPrd(project.id), listPrdVersions(project.id), listWiki(project.id),
      listRoadmapTasks(project.id), getScmConnection(project.id), listPrototypePages(project.id)
    ]);
    if (revision !== documentRevision) return;
    const [doc, versions, entries, tasks, scm, pages] = results;
    if (doc.status === 'fulfilled') prd = doc.value;
    if (versions.status === 'fulfilled') prdVersions = versions.value;
    if (entries.status === 'fulfilled') wiki = entries.value;
    if (tasks.status === 'fulfilled') roadmapTasks = tasks.value;
    if (scm.status === 'fulfilled') scmConnection = scm.value;
    if (pages.status === 'fulfilled') prototypePages = pages.value;
    if (results.some(r => r.status === 'rejected')) prdProblem = 'Dokumen proyek belum dapat dimuat.';
  }

  async function signOut(): Promise<void> {
    error = '';
    busy = true;
    try { await logout(); view = 'login'; notice = 'Anda telah logout.'; }
    catch (errorValue) { error = messageFor(errorValue); view = 'login'; }
    finally { clearProject(); projects = []; busy = false; }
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
{#if view === 'workspace'}
  <Shell route={routeFor(activeRoute)} {locale} {theme} {toggleTheme} {toggleLocale} {projects}
    {selectedProject} {navigate} {switchProject} {signOut} />
  <main id="work" class="frame" tabindex="-1">
    {#if activeRoute !== 'Overview' || projects.length}
      <div class="page-heading od-row between wrap g16">
        <h1 tabindex="-1">{label(activeRoute)}</h1>
        <div class="od-cluster g12">
          <button type="button" class="btn primary" data-action="createProject" on:click={() => navigate('projects')}>
            <Icon name="plus" /><span>{locale === 'en' ? 'Create project' : 'Buat proyek'}</span>
          </button>
        </div>
      </div>
    {/if}
    {#if notice}<p class="notice" role="status">{notice}</p>{/if}{#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if activeRoute === 'Projects'}<section class="surface"><h2>Projects</h2>{#if projects.length === 0}<p class="muted">Belum ada proyek. Buat proyek pertama Anda.</p>{:else}<div class="project-grid">{#each projects as project (project.id)}<button class="project-card" on:click={() => { selectedProject = project; localStorage.setItem('crewbit.selectedProject', project.id); selectRoute('PRD Studio'); openDocuments(project); }}><strong>{project.name}</strong><span>{project.slug}</span><small>{project.local_storage_state}</small></button>{/each}</div>{/if}<details open><summary>Buat proyek</summary><form on:submit|preventDefault={addProject}><label for="project-name">Nama proyek</label><input id="project-name" bind:value={projectName} required maxlength="200" /><label for="project-slug">Slug</label><input id="project-slug" bind:value={projectSlug} required /><label for="project-description">Deskripsi (opsional)</label><textarea id="project-description" bind:value={projectDescription}></textarea><button type="submit" disabled={busy}>{busy ? 'Membuat…' : 'Buat proyek lokal'}</button></form></details></section>
    {:else if activeRoute === 'Overview'}
      {#if !projects.length}
        <div class="page-heading od-row between wrap g16">
          <h1 tabindex="-1">{label(activeRoute)}</h1>
          <div class="od-cluster g12">
            <button type="button" class="btn secondary range" disabled aria-label={(locale === 'en' ? 'Date range: ' : 'Rentang tanggal: ')+period}>
              <Icon name="calendar-days" size={16} /><span>{period}</span><Icon name="chevron-down" size={14} />
            </button>
            <button type="button" class="btn primary" data-action="createProject" on:click={() => navigate('projects')}>
              <Icon name="plus" /><span>{locale === 'en' ? 'Create project' : 'Buat proyek'}</span>
            </button>
          </div>
        </div>
        <div class="empty">
          <span class="tile-icon neutral"><Icon name="folder-plus" size={22} /></span>
          <h3 aria-level="2">{locale === 'en' ? 'Create your first project' : 'Buat proyek pertama Anda'}</h3>
          <p>{locale === 'en' ? 'Create a workspace to get started.' : 'Buat ruang kerja untuk memulai.'}</p>
          <button type="button" class="btn primary" data-action="createProject" on:click={() => navigate('projects')}>
            <Icon name="plus" /><span>{locale === 'en' ? 'New project' : 'Proyek baru'}</span>
          </button>
        </div>
      {:else}
        <div class="overview-grid">
          <section class="panel box od-stack g16">
            <div class="panel-head">
              <h2>{locale === 'en' ? 'Recent projects' : 'Proyek terbaru'}</h2>
              <button type="button" class="btn text-link" on:click={() => navigate('projects')}><Icon name="arrow-right" /><span>{locale === 'en' ? 'View all' : 'Lihat semua'}</span></button>
            </div>
            {#each [...projects].sort((a,b) => b.updated_at - a.updated_at).slice(0,3) as project (project.id)}
              <div class="od-row between">
                <button type="button" class="od-row od-fill od-truncate left" on:click={() => switchProject(project)}>{project.name}<small class="od-truncate">{project.slug}</small></button>
                <button class="ib" type="button" aria-label={label('Repository')} on:click={() => navigate('repository',project)}><Icon name="git-branch" size={19} /></button>
              </div>
            {/each}
          </section>
        </div>
      {/if}
    {:else if activeRoute === 'PRD Studio'}<section class="module-grid"><article class="surface"><p class="eyebrow">PRD Studio</p><h2>{prd?.title ?? 'Product requirements'}</h2><p class="muted">{prd?.status ?? (prdProblem || 'Select a project to load its local PRD.')}</p></article><article class="surface"><h3>Versions</h3>{#if prdVersions.length}<ul>{#each prdVersions as version (version.version_no)}<li>v{version.version_no} · {version.created_at}</li>{/each}</ul>{:else}<p class="muted">No verified versions yet.</p>{/if}</article></section>
    {:else if activeRoute === 'Wiki Codebase'}<section class="surface"><p class="eyebrow">Knowledge</p><h2>Wiki Codebase</h2>{#if wiki.length}<div class="stack-list">{#each wiki as item (item.id)}<article><h3>{item.title}</h3><p class="muted">{item.slug}</p></article>{/each}</div>{:else}<p class="muted">No wiki entries for the selected project.</p>{/if}</section>
    {:else if activeRoute === 'Roadmap'}<section class="surface"><p class="eyebrow">Planning</p><h2>Roadmap</h2>{#if roadmapTasks.length}<div class="stack-list">{#each roadmapTasks as task (task.id)}<article><strong>{task.title}</strong><span class="muted">{task.status}</span></article>{/each}</div>{:else}<p class="muted">No roadmap tasks available.</p>{/if}</section>
    {:else if activeRoute === 'Prototype Studio'}<section class="surface"><p class="eyebrow">Prototype Studio</p><h2>Prototype pages</h2>{#if prototypePages.length}<div class="project-grid">{#each prototypePages as page (page.id)}<article class="project-card"><strong>{page.title}</strong><span>{page.slug}</span></article>{/each}</div>{:else}<p class="muted">No prototype pages for the selected project.</p>{/if}</section>
    {:else if activeRoute === 'Repository'}<section class="surface"><p class="eyebrow">Source control</p><h2>Repository</h2>{#if scmConnection}<p>{scmConnection.repository_owner}/{scmConnection.repository_name} · {scmConnection.integration_branch}</p>{:else}<p class="muted">No repository integration configured. Local-first mode remains available.</p>{/if}</section>
    {:else}<section class="surface module-shell"><p class="eyebrow">{label(activeRoute)}</p><h2>{label(activeRoute)}</h2><p class="muted">{locale === 'en' ? 'This capability is unavailable or has no verified data yet. The approved layout remains available without simulated content.' : 'Kapabilitas ini belum tersedia atau belum memiliki data terverifikasi. Tata letak tetap tersedia tanpa konten simulasi.'}</p><div class="empty-state">—</div></section>{/if}
</main>
{:else if view === 'loading'}
  <main id="auth-view" class="cb-auth-page" aria-busy="true">Memeriksa sesi…</main>
{:else}
  <AuthView kind={view} {locale} {theme} {toggleLocale} {toggleTheme} {busy} {notice} {error}
    submit={(value) => { password = value; return submitAuth(view === 'setup' ? 'setup' : 'login'); }} />
{/if}
