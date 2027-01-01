<script lang="ts">
  import { onMount } from 'svelte';
  import { AuthApiError, createProject, createRoadmapTask, editRoadmapTask, type DraftEdit, getAuthStatus, getPrd, listAgentAdapters, listPrdVersions, listProjects, listRoadmapTasks, getScmConnection, listPrototypePages, login, logout, setup, type AgentRegistry, type Project, type PrdDocument, type PrdVersion, type RoadmapTask, type ScmConnection, type PrototypePage } from './lib/api/auth';

  type View = 'loading' | 'setup' | 'login' | 'workspace';
  let view: View = 'loading';
  let password = '';
  let error = '';
  let notice = '';
  let busy = false;
  import AuthView from './AuthView.svelte';
  let projects: Project[] = [];
  let agentRegistry: AgentRegistry | undefined;
  let selectedProject: Project | undefined;
  let prd: PrdDocument | undefined;
  let prdVersions: PrdVersion[] = [];

  let prdProblem = '';
  let taskState: 'loading' | 'ready' | 'error' = 'loading';
  let roadmapTasks: RoadmapTask[] = [];
  let scmConnection: ScmConnection | null = null;
  let prototypePages: PrototypePage[] = [];
  let editorZoom = 100;
  let activeRoute = 'Overview';
  let locale: 'en' | 'id' = 'en';
  $: period = new Intl.DateTimeFormat(locale, {month:'long', year:'numeric'}).format(new Date());
  let theme: 'dark' | 'light' = 'dark';
  import Kanban from './Kanban.svelte';
  import Projects from './Projects.svelte';
  import ProjectWizard from './ProjectWizard.svelte';
  import { newDraft, type Draft } from './projects';
  import Overview from './Overview.svelte';
  import Shell from './Shell.svelte';
  import PrdStudio from './PrdStudio.svelte';
  const prdDrafts = new Map<string,{base:string;fields:Record<string,string>}>();
  let pendingPrd: {project:string; base:string; fields:Record<string,string>} | undefined;
  function resumePrd(project:string,base:string,fields?:Record<string,string>) {
    if (selectedProject?.id !== project || activeRoute !== 'PRD Studio') return;
    pendingPrd = fields ? {project,base,fields} : undefined;
    clearProject();
    projects = [];
    view = 'login';
    error = locale === 'en' ? 'Sign in again and review the draft before submitting.' : 'Login kembali dan tinjau draf sebelum mengirim.';
  }
  // Loaded on first visit to Settings / Integrations so the initial bundle stays within budget.
  const loadSystemPage=()=>import('./SystemPage.svelte');
  import {getAppearance,type Appearance} from './lib/api/auth';
  import {requestOpen,takeOpen} from './lib/deeplink';
  import {getProgress} from './lib/api/taskContinuity';
  function applyAppearance(value:Appearance) {
    theme=value.theme;
    locale=value.locale;
    applyPreferences();
  }
  async function restoreAppearance(){
    try {
      const value=await getAppearance();
      if(value) applyAppearance(value);
    } catch {
      notice=locale==='en'?'Could not load appearance':'Tampilan gagal dimuat';
    }
  }
  import Telemetry from './Telemetry.svelte';
  import Usage from './Usage.svelte';
  import {isCrewTab,crewHash,type CrewTab} from './lib/crewTabs';
  import Automation from './Automation.svelte';
  import Catalog from './Catalog.svelte';
  import Knowledge from './Knowledge.svelte';
  import Delivery from './Delivery.svelte';
  import Tracking from './Tracking.svelte';
  let linkedTask:RoadmapTask|undefined;
  import SourceControl from './SourceControl.svelte';
  import Wiki from './Wiki.svelte';
  import PrototypeStudio from './PrototypeStudio.svelte';
  import Roadmap from './Roadmap.svelte';
  import Icon from './Icon.svelte';
  import { groups } from './navigation';

  let crewTab: CrewTab = 'members';
  /** Crew internal tabs live at `#/agents[/<tab>]`; they are not navigation levels. */
  function openCrewTab(tab: CrewTab): void {
    crewTab = tab;
    activeRoute = 'Agents';
    const hash = crewHash(tab);
    if (location.hash !== hash) location.hash = hash;
  }
  function navigate(key: string, project = selectedProject) {
    if (key.startsWith('agents/')) key = key.slice(7);
    if (key === 'organization' || key === 'health' || key === 'recovery' || key === 'schedule') { openCrewTab(key); return; }
    if (key === 'agents') crewTab = 'members';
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
    ['overview','Overview'],['projects','Projects'],['prd','PRD Studio'],['prototype','Prototype Studio'],['kanban','Kanban'],['roadmap','Roadmap'],['wiki','Wiki Codebase'],['repository','Repository'],['issues','Issues'],['branches','Branches'],['pull-requests','Pull Requests'],['ci','CI/CD'],['releases','Releases'],['templates','Template Library'],['knowledge','Knowledge Base'],['history','Project History'],['agents','Agents'],['skills','Skills'],['workflows','Workflows'],['logs','Execution Logs'],['usage','Token & Cost Usage'],['resources','Resource Monitor'],['integrations','Integrations'],['settings','Settings']
  ]);
  function routeFor(name: string): string { const key = [...routeNames.entries()].find(([, label]) => label === name)?.[0] ?? name.toLowerCase().replaceAll(' ', '-'); return key; }
  function selectRoute(name: string): void { activeRoute = name; const key = routeFor(name); location.hash = selectedProject && groups.some(group => (group.key === 'development' || group.key === 'source') && group.items.some(item => item.route === key)) ? `#/p/${selectedProject.id}/${key}` : `#/${key}`; }
  // A Task notification: switch to the Task's project, then let the board open it.
  async function openTaskLink(): Promise<void> {
    const id = takeOpen('task');
    if (!id) return;
    try {
      const pid = (await getProgress(id)).progress?.project_id;
      const project = projects.find(p => p.id === pid);
      if (!project) return;
      if (selectedProject?.id !== project.id) await openDocuments(project);
      const task = roadmapTasks.find(t => t.id === id);
      if (task) linkedTask = task;
    } catch { /* the notification already reports a Task that is gone */ }
  }
  function readHash(): void {
    const parts = location.hash.replace(/^#\/?/, '').split('/').filter(Boolean);
    const key = parts.at(-1) ?? 'overview';
    if (key === 'notifications') { // legacy page (#203): land on a valid page and open the modal instead
      requestOpen('notifications');
      location.replace('#/overview');
      return;
    }
    // Crew tabs (#205): `#/agents/<tab>`; the former Monitoring pages `#/health` and `#/recovery` resolve to their Crew tab
    if ((key === 'health' || key === 'recovery') && parts.at(-2) !== 'agents') { location.replace(crewHash(key)); return; }
    if (parts.at(-2) === 'agents' && isCrewTab(key)) { crewTab = key; activeRoute = 'Agents'; return; }
    if (key === 'agents') crewTab = 'members';
    activeRoute = routeNames.get(key) ?? 'Overview';
    if (parts[0] === 'p' && parts[1]) {
      const project = projects.find(item => item.id === parts[1]);
      if (project && project !== selectedProject) void openDocuments(project);
      else if (!project && view === 'workspace') activeRoute = 'Projects';
    }
  }
  onMount(() => { theme = (localStorage.getItem('crewbit.theme') as 'dark' | 'light') || 'dark'; locale = (localStorage.getItem('crewbit.locale') as 'en' | 'id') || 'en'; applyPreferences(); readHash(); const handler = () => readHash(); window.addEventListener('hashchange', handler); const openHandler = (e: Event) => { if ((e as CustomEvent<string>).detail === 'task') void openTaskLink(); }; window.addEventListener('crewbit-open', openHandler); return () => { window.removeEventListener('hashchange', handler); window.removeEventListener('crewbit-open', openHandler); }; });
  function applyPreferences(): void { document.documentElement.dataset.theme = theme; document.documentElement.lang = locale; localStorage.setItem('crewbit.theme', theme); localStorage.setItem('crewbit.locale', locale); }
  function toggleTheme(): void { theme = theme === 'dark' ? 'light' : 'dark'; applyPreferences(); }
  function toggleLocale(): void { locale = locale === 'en' ? 'id' : 'en'; applyPreferences(); }
  function label(name: string): string { if (locale === 'en') return ({ Agents:'Crew' } as Record<string,string>)[name] ?? name; const labels: Record<string,string> = { Overview:'Ringkasan', Projects:'Proyek', 'PRD Studio':'Studio PRD', 'Prototype Studio':'Studio Prototipe', Kanban:'Kanban', Roadmap:'Peta Jalan', 'Wiki Codebase':'Wiki Kode', Repository:'Repositori', Issues:'Isu', Branches:'Cabang', 'Pull Requests':'Pull Request', 'CI/CD':'CI/CD', Releases:'Rilis', 'Template Library':'Pustaka Template', 'Knowledge Base':'Basis Pengetahuan', 'Project History':'Riwayat Proyek', Agents:'Crew', Skills:'Keahlian', Workflows:'Alur Kerja', 'Execution Logs':'Log Eksekusi', 'Token & Cost Usage':'Penggunaan Token & Biaya', 'Resource Monitor':'Monitor Sumber Daya', Integrations:'Integrasi', Settings:'Pengaturan' }; return labels[name] ?? name; }
  void agentRegistry; void prd; void prdVersions; void prdProblem; void roadmapTasks; void scmConnection; void prototypePages; void editorZoom;


  let projectStage: Project['status'] | '' = '';
  function browseStage(status: Project['status']) {
    projectStage = status;
    navigate('projects');
  }
  $: if (activeRoute !== 'Projects') projectStage = '';

  import TaskDrawer from './TaskDrawer.svelte';
  let taskDraft: {projectId:string; original?:RoadmapTask; dependencies:string[]; title:string; description:string; criteria:string; level:DraftEdit['priority']} | undefined;
  let taskError = '';
  let boardVersion = 0;
  function startTask(original?:RoadmapTask, dependencies:string[] = []) {
    if (!selectedProject || busy || taskState !== 'ready') return;
    taskError = '';
    const level = original?.priority ?? 'medium';
    if (level !== 'critical' && level !== 'high' && level !== 'medium' && level !== 'low') return;
    taskDraft = {projectId:selectedProject.id,original,dependencies,title:original?.title ?? '',
      description:original?.description ?? '',criteria:original?.acceptance.join('\n') ?? '',level};
  }

  async function saveTask() {
    const input = taskDraft;
    if (!input || busy || input.projectId !== selectedProject?.id || taskState !== 'ready') return;
    const revision = documentRevision;
    busy = true;
    taskError = '';
    try {
      const fields = {
        title:input.title.trim(), description:input.description.trim(), priority:input.level,
        acceptance:input.criteria.split('\n').map(line => line.trim()).filter(Boolean)
      };
      const created = input.original
        ? await editRoadmapTask(input.projectId,input.original.id,{...fields,row_version:input.original.row_version})
        : await createRoadmapTask(input.projectId,{...fields,dependencies:input.dependencies});
      if (revision !== documentRevision || taskDraft !== input) return;
      roadmapTasks = [created,...roadmapTasks.filter(task => task.id !== created.id)];
      taskDraft = undefined;
      boardVersion++;
    } catch (cause) {
      if (revision !== documentRevision || taskDraft !== input) return;
      if (cause instanceof AuthApiError && ['CSRF_FAILURE','UNAUTHENTICATED'].includes(cause.problem?.code ?? '')) {
        clearProject();
        projects = [];
        view = 'login';
        error = locale === 'en' ? 'Sign in again to submit your task.' : 'Login kembali untuk mengirim tugas.';
      } else {
        taskError = locale === 'en' ? 'Save not confirmed. Check the board before retrying.' : 'Penyimpanan belum terkonfirmasi. Periksa papan sebelum mencoba lagi.';
      }
    } finally { busy = false; }
  }

  $: if (view === 'workspace' && taskDraft && (activeRoute !== 'Kanban' || selectedProject?.id !== taskDraft.projectId)) taskDraft = undefined;

  let draft: Draft | undefined;
  // Project Discovery (#226 Slice B): the existing Create Project action opens a chooser; Discovery and its client
  // are lazy-loaded so the workspace startup bundle never includes them. Storage keys are read as literal strings
  // only on click, keeping the discovery API module out of the initial bundle.
  let chooserOpen = false;
  let chooserLastId = '';
  let chooserLastTitle = '';
  let discoveryOpen = false;
  let discoveryResume = false;
  let discoveryOpenId = '';
  function startProject() {
    notice = error = '';
    try {
      chooserLastId = localStorage.getItem('crewbit.discovery.last') || '';
      chooserLastTitle = localStorage.getItem('crewbit.discovery.last.title') || '';
    } catch {
      chooserLastId = '';
      chooserLastTitle = '';
    }
    chooserOpen = true;
  }
  function closeChooser() { chooserOpen = false; }
  function openDiscoveryFromChooser(resume: boolean) {
    discoveryResume = resume;
    discoveryOpenId = '';
    chooserOpen = false;
    discoveryOpen = true;
  }
  function openManualProject() {
    chooserOpen = false;
    discoveryOpen = false;
    notice = error = '';
    draft = newDraft(locale);
  }
  function closeDiscovery() { discoveryOpen = false; }
  function openDiscoveryHistory(sessionId: string) {
    discoveryResume = false;
    discoveryOpenId = sessionId;
    discoveryOpen = true;
  }
  // Activate the Project that provisioning just saved and continue in its PRD Studio.
  async function openProvisionedProject(projectId: string): Promise<void> {
    projects = await listProjects();
    const project = projects.find(item => item.id === projectId);
    if (!project) throw new Error('project not found');
    discoveryOpen = false;
    if (selectedProject?.id === project.id) await openDocuments(project);
    navigate('prd', project);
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
        await restoreAppearance();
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
      await restoreAppearance();
      enterWorkspace();
    } catch (errorValue) {
      error = messageFor(errorValue);
      if (errorValue instanceof AuthApiError && errorValue.problem?.code === 'CONFLICT') view = 'login';
    } finally { password = ''; busy = false; }
  }

  async function addProject(): Promise<void> {
    if (!draft || busy) return;
    error = notice = '';
    busy = true;
    try {
      const {name, description, goal, constraints, slug, output} = draft;
      const brief = [description.trim(), (locale === 'en' ? 'Objective: ' : 'Tujuan: ') + goal.trim(),
        constraints.trim() && (locale === 'en' ? 'Constraints: ' : 'Batasan: ') + constraints.trim()];
      const created = await createProject({ name: name.trim(), slug, description: brief.filter(Boolean).join('\n\n'), output_locale: output });
      projectStage = '';
      projects = [created, ...projects];
      draft = undefined;
      navigate('projects');
    } catch (errorValue) {
      error = messageFor(errorValue, 'project');
      if (errorValue instanceof AuthApiError && errorValue.problem?.code === 'CSRF_FAILURE') {
        clearProject();
        projects = [];
        view = 'login';
        error = locale === 'en' ? 'Sign in again to submit your project.' : 'Login kembali untuk mengirim proyek.';
      }
    }
    finally { busy = false; }
  }

  let documentRevision = 0;
  function clearProject() {
    documentRevision++;
    selectedProject = undefined;
    prd = undefined;
    prdVersions = [];

    taskState = 'loading';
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
      getPrd(project.id).then(async doc => ({doc,versions:await listPrdVersions(project.id)})),
      listRoadmapTasks(project.id), getScmConnection(project.id), listPrototypePages(project.id)
    ]);
    if (revision !== documentRevision) return;
    const [doc, tasks, scm, pages] = results;
    if (doc.status === 'fulfilled') {
      prd = doc.value.doc;
      prdVersions = doc.value.versions;
    }

    taskState = tasks.status === 'fulfilled' ? 'ready' : 'error';
    if (tasks.status === 'fulfilled') roadmapTasks = tasks.value;
    if (scm.status === 'fulfilled') scmConnection = scm.value;
    if (pages.status === 'fulfilled') prototypePages = pages.value;
    if (results.some(r => r.status === 'rejected')) prdProblem = 'Dokumen proyek belum dapat dimuat.';
  }

  async function signOut(): Promise<void> {
    prdDrafts.clear();
    pendingPrd = undefined;
    taskDraft = undefined;
    chooserOpen = false;
    discoveryOpen = false;
    error = '';
    busy = true;
    try { await logout(); view = 'login'; notice = 'Anda telah logout.'; }
    catch (errorValue) { error = messageFor(errorValue); view = 'login'; }
    finally { clearProject(); projects = []; busy = false; }
  }

  function passwordChanged(){
    prdDrafts.clear();
    pendingPrd=undefined;
    taskDraft=undefined;
    chooserOpen=false;
    discoveryOpen=false;
    clearProject();
    projects=[];
    error='';
    view='login';
    notice=locale==='en'?'Password changed. Sign in again.':'Password diubah. Silakan masuk kembali.';
  }
</script>
{#if view === 'workspace'}
  <Shell route={routeFor(activeRoute)} {locale} {theme} {toggleTheme} {toggleLocale} {projects}
    {selectedProject} {navigate} {switchProject} {signOut} {startProject} />
  {#if draft}
    <ProjectWizard {theme} {toggleTheme} {toggleLocale} {draft} {projects} {locale} {busy} {error} submit={addProject}
      cancel={() => { draft = undefined; error = ''; }} />
  {/if}
  <main id="work" class="frame" tabindex="-1">
    {#if activeRoute !== 'Overview' && activeRoute !== 'Projects' && activeRoute !== 'Kanban' && activeRoute !== 'PRD Studio' && activeRoute !== 'Roadmap' && activeRoute !== 'Prototype Studio' && activeRoute !== 'Wiki Codebase' && activeRoute !== 'Repository' && activeRoute !== 'Pull Requests' && activeRoute !== 'Issues' && activeRoute !== 'Branches' && activeRoute !== 'CI/CD' && activeRoute !== 'Releases' && activeRoute !== 'Knowledge Base' && activeRoute !== 'Project History' && activeRoute !== 'Template Library' && !['Agents','Skills','Workflows','Token & Cost Usage','Execution Logs','Resource Monitor','Integrations','Settings'].includes(activeRoute)}
      <div class="page-heading od-row between wrap g16">
        <h1 tabindex="-1">{label(activeRoute)}</h1>
        <div class="od-cluster g12">
          <button type="button" class="btn primary" data-action="createProject" on:click={startProject}>
            <Icon name="plus" /><span>{locale === 'en' ? 'Create project' : 'Buat proyek'}</span>
          </button>
        </div>
      </div>
    {/if}
    {#if notice}<p class="notice" role="status">{notice}</p>{/if}{#if error && !draft}<p class="error" role="alert">{error}</p>{/if}
    {#if activeRoute === 'Projects'}
      {#key projects}
        <Projects stage={projectStage} {projects} {locale} {navigate} {switchProject} {startProject} />
      {/key}
    {:else if activeRoute === 'Overview'}
      {#if !projects.length}
        <div class="page-heading od-row between wrap g16">
          <h1 tabindex="-1">{label(activeRoute)}</h1>
          <div class="od-cluster g12">
            <button type="button" class="btn secondary range" disabled aria-label={(locale === 'en' ? 'Date range: ' : 'Rentang tanggal: ')+period}>
              <Icon name="calendar-days" size={16} /><span>{period}</span><Icon name="chevron-down" size={14} />
            </button>
            <button type="button" class="btn primary" data-action="createProject" on:click={startProject}>
              <Icon name="plus" /><span>{locale === 'en' ? 'Create project' : 'Buat proyek'}</span>
            </button>
          </div>
        </div>
        <div class="empty">
          <span class="tile-icon neutral"><Icon name="folder-plus" size={22} /></span>
          <h3 aria-level="2">{locale === 'en' ? 'Create your first project' : 'Buat proyek pertama Anda'}</h3>
          <p>{locale === 'en' ? 'Create a workspace to get started.' : 'Buat ruang kerja untuk memulai.'}</p>
          <button type="button" class="btn primary" data-action="createProject" on:click={startProject}>
            <Icon name="plus" /><span>{locale === 'en' ? 'New project' : 'Proyek baru'}</span>
          </button>
        </div>
      {:else}
        <Overview {browseStage} {startProject} {projects} project={selectedProject} {locale} {navigate} {switchProject} {scmConnection} />
      {/if}
    {:else if activeRoute === 'PRD Studio'}
      {#if !selectedProject}
        <div class="panel studio-placeholder"><div class="empty"><h3>{locale === 'en' ? 'Select a project' : 'Pilih proyek'}</h3><button class="btn primary" on:click={() => navigate('projects')}>{locale === 'en' ? 'Projects' : 'Proyek'}</button></div></div>
      {:else if !prd}
        <p role="status">{prdProblem || (locale === 'en' ? 'Loading…' : 'Memuat…')}</p>
      {:else}
        {#key prd.id}
          <PrdStudio drafts={prdDrafts} project={selectedProject} {locale} {navigate} {resumePrd} openDiscovery={openDiscoveryHistory} pending={pendingPrd} consume={() => pendingPrd = undefined}
            versions={prdVersions} tasks={taskState === 'ready' ? roadmapTasks.length : undefined}
            saved={version => {
              if (prd?.id === version.document_id) prdVersions = [version,...prdVersions.filter(v => v.id !== version.id)];
            }} />
        {/key}
      {/if}
    {:else if activeRoute === 'Wiki Codebase'}
      {#if selectedProject}
        {#key selectedProject.id}
          <Wiki project={selectedProject} {locale} {navigate} prdVersion={prdVersions.find(v=>v.approved_at)?.version_no ?? prdVersions[0]?.version_no} reauth={()=>{clearProject();projects=[];view='login';}}/>
        {/key}
      {:else}<button class="btn primary" on:click={()=>navigate('projects')}>{locale==='en'?'Select a project':'Pilih proyek'}</button>{/if}
    {:else if activeRoute === 'Kanban'}
      {#if taskDraft && selectedProject && taskDraft.projectId === selectedProject.id}
        <TaskDrawer {theme} {toggleTheme} {toggleLocale} {locale} {busy} {taskState}
          project={selectedProject} tasks={roadmapTasks} draft={taskDraft} error={taskError}
          cancel={() => taskDraft = undefined} submit={saveTask} />
      {/if}
      {#key selectedProject?.id + ':' + boardVersion}
        <Kanban bind:linkedTask {startTask} creating={!!taskDraft} {theme} {toggleTheme} {toggleLocale} project={selectedProject} tasks={roadmapTasks} {taskState} {locale} {navigate} reauth={()=>{clearProject();projects=[];view='login';}} />
      {/key}
    {:else if activeRoute === 'Roadmap'}
      {#if selectedProject}
        {#key selectedProject.id}
          <Roadmap project={selectedProject} {locale} {navigate} versions={prdVersions} tasks={roadmapTasks}
            agents={agentRegistry?.configured.filter(a=>a.enabled).map(a=>a.kind) ?? []}
            {taskState} reauth={() => {clearProject(); projects=[]; view='login';}}
            assigned={rows => roadmapTasks=rows} />
        {/key}
      {:else}
        <div class="panel studio-placeholder"><div class="empty"><h3>{locale === 'en' ? 'Select a project' : 'Pilih proyek'}</h3><button class="btn primary" on:click={() => navigate('projects')}>{locale === 'en' ? 'Projects' : 'Proyek'}</button></div></div>
      {/if}
    {:else if activeRoute === 'Prototype Studio'}
      {#if selectedProject}
        {#key selectedProject.id}
          <PrototypeStudio project={selectedProject} {navigate} {locale} approved={!!prdVersions[0]?.approved_at}
            reauth={()=>{clearProject();projects=[];view='login';}}/>
        {/key}
      {:else}
        <button class="btn primary" on:click={()=>navigate('projects')}>{locale==='en'?'Select a project':'Pilih proyek'}</button>
      {/if}
    {:else if activeRoute==='Integrations'||activeRoute==='Settings'}
      {#key activeRoute}{#await loadSystemPage() then {default:SystemPage}}<SystemPage {signOut} {passwordChanged} {navigate} route={routeFor(activeRoute)} {locale} {theme} registry={agentRegistry} {applyAppearance} reauth={()=>{clearProject();projects=[];view='login';}}/>{/await}{/key}
    {:else if activeRoute==='Execution Logs'||activeRoute==='Resource Monitor'}
      {#key [activeRoute,selectedProject?.id].join(':')}<Telemetry logs={activeRoute==='Execution Logs'} {locale} {projects} initial={selectedProject?.id}/>{/key}
    {:else if activeRoute==='Token & Cost Usage'}
      {#key selectedProject?.id}<Usage {locale} {projects} initial={selectedProject?.id}/>{/key}
    {:else if activeRoute==='Agents'}
      {#await import('./CrewPage.svelte') then {default:CrewPage}}<CrewPage {locale} tab={crewTab} {navigate} selectTab={openCrewTab} reauth={()=>{clearProject();projects=[];view='login';}}/>{/await}
    {:else if activeRoute==='Skills'}
      {#await import('./Skills.svelte') then {default:Skills}}<Skills {locale} reauth={()=>{clearProject();projects=[];view='login';}}/>{/await}
    {:else if activeRoute==='Agents'||activeRoute==='Workflows'}
      {#key activeRoute}<Automation kind="workflows" {locale} {projects} registry={agentRegistry} reauth={()=>{clearProject();projects=[];view='login';}}/>{/key}
    {:else if activeRoute === 'Project History' || activeRoute === 'Template Library'}
      {#key activeRoute}<Catalog archive={activeRoute==='Project History'} {locale} {navigate} reauth={()=>{clearProject();projects=[];view='login';}}/>{/key}
    {:else if activeRoute === 'Knowledge Base'}
      <Knowledge {projects} {locale} {navigate} reauth={()=>{clearProject();projects=[];view='login';}}/>
    {:else if activeRoute === 'CI/CD' || activeRoute === 'Releases'}
      {#if selectedProject}
        {#key selectedProject.id+activeRoute}
          <Delivery projectName={selectedProject.name} projectId={selectedProject.id} ci={activeRoute==='CI/CD'} {locale} {navigate}/>
        {/key}
      {:else}<button class="btn primary" on:click={()=>navigate('projects')}>{locale==='en'?'Select a project':'Pilih proyek'}</button>{/if}
    {:else if activeRoute === 'Issues' || activeRoute === 'Branches'}
      {#if selectedProject}
        {#key selectedProject.id+activeRoute}
          <Tracking projectName={selectedProject.name} {navigate} issues={activeRoute==='Issues'} {locale} {taskState} tasks={roadmapTasks}
            retry={()=>selectedProject&&openDocuments(selectedProject)}
            board={task=>{linkedTask=task;navigate('kanban');if(!task)startTask();}}/>
        {/key}
      {:else}<button class="btn primary" on:click={()=>navigate('projects')}>{locale==='en'?'Select a project':'Pilih proyek'}</button>{/if}
    {:else if activeRoute === 'Repository' || activeRoute === 'Pull Requests'}
      {#if selectedProject}
        {#key selectedProject.id+activeRoute}
          <SourceControl projectName={selectedProject.name} projectId={selectedProject.id} requests={activeRoute==='Pull Requests'} {locale} {navigate}/>
        {/key}
      {:else}<button class="btn primary" on:click={()=>navigate('projects')}>{locale==='en'?'Select a project':'Pilih proyek'}</button>{/if}
    {:else}<section class="surface module-shell"><p class="eyebrow">{label(activeRoute)}</p><h2>{label(activeRoute)}</h2><p class="muted">{locale === 'en' ? 'This capability is unavailable or has no verified data yet. The approved layout remains available without simulated content.' : 'Kapabilitas ini belum tersedia atau belum memiliki data terverifikasi. Tata letak tetap tersedia tanpa konten simulasi.'}</p><div class="empty-state">—</div></section>{/if}
</main>
  {#if chooserOpen}
    {#await import('./CreateChooser.svelte') then {default: CreateChooser}}
      <CreateChooser {locale} lastDraftId={chooserLastId} lastDraftTitle={chooserLastTitle}
        close={closeChooser} withCrew={() => openDiscoveryFromChooser(false)}
        resumeLast={() => openDiscoveryFromChooser(true)} manual={openManualProject} />
    {/await}
  {/if}
  {#if discoveryOpen}
    {#await import('./Discovery.svelte') then {default: Discovery}}
      <Discovery {locale} {theme} {toggleTheme} {toggleLocale} {projects} {navigate}
        close={closeDiscovery} manual={openManualProject} resumeLast={discoveryResume}
        openId={discoveryOpenId} openProject={openProvisionedProject} />
    {/await}
  {/if}
{:else if view === 'loading'}
  <main id="auth-view" class="cb-auth-page" aria-busy="true">Memeriksa sesi…</main>
{:else}
  <AuthView kind={view} {locale} {theme} {toggleLocale} {toggleTheme} {busy} {notice} {error}
    submit={(value) => { password = value; return submitAuth(view === 'setup' ? 'setup' : 'login'); }} />
{/if}
