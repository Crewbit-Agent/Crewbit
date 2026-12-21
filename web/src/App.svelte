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
  let activeRoute = 'Overview';
  let locale: 'en' | 'id' = 'en';
  let theme: 'dark' | 'light' = 'dark';
  const modules: Array<[string, string[]]> = [
    ['Workspace',['Overview','Projects']], ['Development',['PRD Studio','Prototype Studio','Kanban','Roadmap','Wiki Codebase']],
    ['Source Control',['Repository','Issues','Branches','Pull Requests','CI/CD','Releases']], ['Knowledge',['Template Library','Knowledge Base','Project History']],
    ['Automation',['Agents','Skills','Workflows']], ['Monitoring',['Agent Health','Recovery Center','Execution Logs','Token & Cost Usage','Resource Monitor']],
    ['System',['Integrations','Notifications','Settings']]
  ];
  const routeNames = new Map<string, string>([
    ['overview','Overview'],['projects','Projects'],['prd','PRD Studio'],['prototype','Prototype Studio'],['kanban','Kanban'],['roadmap','Roadmap'],['wiki','Wiki Codebase'],['repository','Repository'],['issues','Issues'],['branches','Branches'],['pull-requests','Pull Requests'],['ci','CI/CD'],['releases','Releases'],['templates','Template Library'],['knowledge','Knowledge Base'],['history','Project History'],['agents','Agents'],['skills','Skills'],['workflows','Workflows'],['health','Agent Health'],['recovery','Recovery Center'],['logs','Execution Logs'],['usage','Token & Cost Usage'],['resources','Resource Monitor'],['integrations','Integrations'],['notifications','Notifications'],['settings','Settings']
  ]);
  function routeFor(name: string): string { const key = [...routeNames.entries()].find(([, label]) => label === name)?.[0] ?? name.toLowerCase().replaceAll(' ', '-'); return key; }
  function selectRoute(name: string): void { activeRoute = name; const key = routeFor(name); location.hash = selectedProject && !['Overview','Projects'].includes(name) ? `#/p/${selectedProject.id}/${key}` : `#/${key}`; }
  function readHash(): void { const parts = location.hash.replace(/^#\/?/, '').split('/').filter(Boolean); const key = parts.at(-1) ?? 'overview'; activeRoute = routeNames.get(key) ?? 'Overview'; if (parts[0] === 'p' && parts[1]) { const project = projects.find((item) => item.id === parts[1]); if (project) selectedProject = project; } }
  onMount(() => { theme = (localStorage.getItem('crewbit.theme') as 'dark' | 'light') || 'dark'; locale = (localStorage.getItem('crewbit.locale') as 'en' | 'id') || 'en'; applyPreferences(); readHash(); const handler = () => readHash(); window.addEventListener('hashchange', handler); return () => window.removeEventListener('hashchange', handler); });
  function applyPreferences(): void { document.documentElement.dataset.theme = theme; document.documentElement.lang = locale; localStorage.setItem('crewbit.theme', theme); localStorage.setItem('crewbit.locale', locale); }
  function toggleTheme(): void { theme = theme === 'dark' ? 'light' : 'dark'; applyPreferences(); }
  function toggleLocale(): void { locale = locale === 'en' ? 'id' : 'en'; applyPreferences(); }
  function label(name: string): string { if (locale === 'en') return name; const labels: Record<string,string> = { Overview:'Ringkasan', Projects:'Proyek', 'PRD Studio':'Studio PRD', 'Prototype Studio':'Studio Prototipe', Kanban:'Kanban', Roadmap:'Peta Jalan', 'Wiki Codebase':'Wiki Kode', Repository:'Repositori', Issues:'Isu', Branches:'Cabang', 'Pull Requests':'Pull Request', 'CI/CD':'CI/CD', Releases:'Rilis', 'Template Library':'Pustaka Template', 'Knowledge Base':'Basis Pengetahuan', 'Project History':'Riwayat Proyek', Agents:'Agen', Skills:'Keahlian', Workflows:'Alur Kerja', 'Agent Health':'Kesehatan Agen', 'Recovery Center':'Pusat Pemulihan', 'Execution Logs':'Log Eksekusi', 'Token & Cost Usage':'Penggunaan Token & Biaya', 'Resource Monitor':'Monitor Sumber Daya', Integrations:'Integrasi', Notifications:'Notifikasi', Settings:'Pengaturan' }; return labels[name] ?? name; }
  void showPassword; void agentRegistry; void prd; void prdVersions; void wiki; void prdProblem; void roadmapTasks; void scmConnection; void prototypePages; void editorZoom; void updatePassword;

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
        const savedProject = localStorage.getItem('crewbit.selectedProject');
        selectedProject = projects.find((project) => project.id === savedProject);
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
    selectedProject = project; localStorage.setItem('crewbit.selectedProject', project.id);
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
<main id="work" class:frame={view === 'workspace'} class:cb-auth-page={view !== 'workspace'}>
  {#if view === 'workspace'}<header id="shell" class="top-line topbar"><div class="brand-group od-row"><img class="brand-logo" src="/assets/crewbit-logo-compact.png" alt="Crewbit" /></div>
    {#if view === 'workspace'}<button class="project-picker secondary" on:click={() => selectRoute('Projects')} aria-label="Project selector">{selectedProject?.name ?? (locale === 'en' ? 'All projects' : 'Semua proyek')}⌄</button><nav class="primary-nav pill-nav" aria-label="Primary navigation">{#each modules as group (group[0])}<button class:active={group[0] === activeRoute} on:click={() => selectRoute(group[1][0] ?? group[0])}>{group[0]}</button>{/each}</nav><div class="tools top-actions od-row"><button class="secondary" aria-label="Search" on:click={() => selectRoute('Overview')}>⌕</button><button class="secondary" aria-label="Notifications" on:click={() => selectRoute('Notifications')}>◌</button><button class="secondary" aria-label="Toggle theme" on:click={toggleTheme} aria-pressed={theme === 'light'}>{theme === 'dark' ? '☼' : '☾'}</button><button class="secondary" on:click={toggleLocale} aria-label="Language">{locale.toUpperCase()}</button><button class="secondary" on:click={signOut}>Logout</button></div>{/if}
  </header>{/if}
  {#if view === 'loading'}<section class="surface"><p aria-busy="true">Memeriksa sesi…</p></section>
  {:else if view === 'workspace'}
    <div class="under-line context-nav od-row">{#each (modules.find((g) => g[1].includes(activeRoute))?.[1] ?? modules[0]?.[1] ?? []) as item (item)}<button class:active={item === activeRoute} on:click={() => selectRoute(item)}>{label(item)}</button>{/each}</div>
    <section class="page-heading od-row-top"><div><p class="eyebrow">{locale === 'en' ? 'Workspace' : 'Ruang Kerja'}</p><h1>{label(activeRoute)}</h1><p class="muted">{selectedProject ? `Project: ${selectedProject.name}` : 'All projects'}</p></div><button on:click={() => selectRoute('Projects')}>Create project</button></section>
    {#if notice}<p class="notice" role="status">{notice}</p>{/if}{#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if activeRoute === 'Projects'}<section class="surface"><h2>Projects</h2>{#if projects.length === 0}<p class="muted">Belum ada proyek. Buat proyek pertama Anda.</p>{:else}<div class="project-grid">{#each projects as project (project.id)}<button class="project-card" on:click={() => { selectedProject = project; localStorage.setItem('crewbit.selectedProject', project.id); selectRoute('PRD Studio'); openDocuments(project); }}><strong>{project.name}</strong><span>{project.slug}</span><small>{project.local_storage_state}</small></button>{/each}</div>{/if}<details open><summary>Buat proyek</summary><form on:submit|preventDefault={addProject}><label for="project-name">Nama proyek</label><input id="project-name" bind:value={projectName} required maxlength="200" /><label for="project-slug">Slug</label><input id="project-slug" bind:value={projectSlug} required /><label for="project-description">Deskripsi (opsional)</label><textarea id="project-description" bind:value={projectDescription}></textarea><button type="submit" disabled={busy}>{busy ? 'Membuat…' : 'Buat proyek lokal'}</button></form></details></section>
    {:else if activeRoute === 'Overview'}<section class="overview-grid"><article class="surface overview-main"><div class="overview-head"><div><p class="eyebrow">Workspace Overview</p><h2>{locale === 'en' ? 'Build with confidence' : 'Bangun dengan percaya diri'}</h2><p class="muted">{locale === 'en' ? 'A verified view of your local projects and delivery health.' : 'Ringkasan proyek lokal dan kesehatan delivery terverifikasi.'}</p></div><button on:click={() => selectRoute('Kanban')}>Open Kanban</button></div><div class="metric-grid"><div><strong>{projects.length}</strong><span>Projects</span></div><div><strong>0</strong><span>Active workers</span></div><div><strong>0</strong><span>Pending approvals</span></div><div><strong>—</strong><span>Session cost</span></div></div></article><aside class="surface"><h3>Current milestone</h3><p class="muted">No verified milestone data yet.</p><h3>Needs attention</h3><p class="muted">No outstanding local alerts.</p></aside></section>
    {:else if activeRoute === 'PRD Studio'}<section class="module-grid"><article class="surface"><p class="eyebrow">PRD Studio</p><h2>{prd?.title ?? 'Product requirements'}</h2><p class="muted">{prd?.status ?? (prdProblem || 'Select a project to load its local PRD.')}</p></article><article class="surface"><h3>Versions</h3>{#if prdVersions.length}<ul>{#each prdVersions as version (version.version_no)}<li>v{version.version_no} · {version.created_at}</li>{/each}</ul>{:else}<p class="muted">No verified versions yet.</p>{/if}</article></section>
    {:else if activeRoute === 'Wiki Codebase'}<section class="surface"><p class="eyebrow">Knowledge</p><h2>Wiki Codebase</h2>{#if wiki.length}<div class="stack-list">{#each wiki as item (item.id)}<article><h3>{item.title}</h3><p class="muted">{item.slug}</p></article>{/each}</div>{:else}<p class="muted">No wiki entries for the selected project.</p>{/if}</section>
    {:else if activeRoute === 'Roadmap'}<section class="surface"><p class="eyebrow">Planning</p><h2>Roadmap</h2>{#if roadmapTasks.length}<div class="stack-list">{#each roadmapTasks as task (task.id)}<article><strong>{task.title}</strong><span class="muted">{task.status}</span></article>{/each}</div>{:else}<p class="muted">No roadmap tasks available.</p>{/if}</section>
    {:else if activeRoute === 'Prototype Studio'}<section class="surface"><p class="eyebrow">Prototype Studio</p><h2>Prototype pages</h2>{#if prototypePages.length}<div class="project-grid">{#each prototypePages as page (page.id)}<article class="project-card"><strong>{page.title}</strong><span>{page.slug}</span></article>{/each}</div>{:else}<p class="muted">No prototype pages for the selected project.</p>{/if}</section>
    {:else if activeRoute === 'Repository'}<section class="surface"><p class="eyebrow">Source control</p><h2>Repository</h2>{#if scmConnection}<p>{scmConnection.repository_owner}/{scmConnection.repository_name} · {scmConnection.integration_branch}</p>{:else}<p class="muted">No repository integration configured. Local-first mode remains available.</p>{/if}</section>
    {:else}<section class="surface module-shell"><p class="eyebrow">{label(activeRoute)}</p><h2>{label(activeRoute)}</h2><p class="muted">{locale === 'en' ? 'This capability is unavailable or has no verified data yet. The approved layout remains available without simulated content.' : 'Kapabilitas ini belum tersedia atau belum memiliki data terverifikasi. Tata letak tetap tersedia tanpa konten simulasi.'}</p><div class="empty-state">—</div></section>{/if}
  {:else}<section class="surface auth-card" aria-labelledby="auth-title"><p class="eyebrow">Owner access</p><div class="auth-tools"><button class="secondary" on:click={toggleLocale}>{locale.toUpperCase()}</button><button class="secondary" on:click={toggleTheme}>{theme === 'dark' ? '☼' : '☾'}</button></div><h1 id="auth-title">{view === 'setup' ? (locale === 'en' ? 'Set up Crewbit' : 'Siapkan Crewbit') : (locale === 'en' ? 'Sign in to Crewbit' : 'Login ke Crewbit')}</h1><p class="muted">{view === 'setup' ? (locale === 'en' ? 'Create an owner passphrase to start your local workspace.' : 'Buat passphrase owner untuk memulai workspace lokal.') : (locale === 'en' ? 'Enter the workspace owner passphrase to continue.' : 'Masukkan passphrase owner Anda.')}</p>{#if notice}<p class="notice" role="status">{notice}</p>{/if}{#if error}<p class="error" role="alert">{error}</p>{/if}<form on:submit|preventDefault={() => submitAuth(view === 'setup' ? 'setup' : 'login')}><label for="password">{locale === 'en' ? 'Password' : 'Passphrase'}</label><input id="password" type="password" aria-label="Passphrase" minlength={view === 'setup' ? 15 : undefined} bind:value={password} required /><button type="submit" disabled={busy}>{busy ? (locale === 'en' ? 'Processing…' : 'Memproses…') : view === 'setup' ? (locale === 'en' ? 'Start setup' : 'Mulai setup') : (locale === 'en' ? 'Sign in' : 'Login')}</button></form></section>{/if}
</main>
