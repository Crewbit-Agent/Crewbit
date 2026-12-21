<script lang="ts">
  import { onDestroy } from 'svelte';
  import Icon from './Icon.svelte';
  import { listMilestones, listRoadmapTasks, type Project, type ScmConnection, type RoadmapTask } from './lib/api/auth';

  export let projects: Project[];
  export let project: Project | undefined;
  export let locale: 'en' | 'id';
  export let navigate: (key: string, project?: Project) => void;
  export let switchProject: (project?: Project) => void;
  export let scmConnection: ScmConnection | null;

  const stages = [
    ['active','success','','Active','Aktif'],
    ['planned','planned','pencil','Draft','Draf'],
    ['archived','neutral','archive','Archived','Diarsipkan'],
    ['provisioning','info','loader-circle','Provisioning','Menyiapkan']
  ] as const;
  const metrics = [
    ['mint','circle-check-big','Verified tasks','Tugas terverifikasi'],
    ['info','bot','Active workers','Pekerja aktif'],
    ['warning','clock-3','Pending approvals','Menunggu persetujuan'],
    ['planned','wallet','Session cost','Biaya sesi']
  ] as const;
  const health = [
    ['git-branch','repository','Repository','Repositori'],
    ['workflow','ci','CI checks','Pemeriksaan CI'],
    ['heart-pulse','agents','Agent health','Kondisi agent']
  ] as const;

  let revision = 0;
  let tasks: RoadmapTask[] | undefined;
  let failed = false;
  let milestone = '';
  async function load(scope: Project[], selected?: Project) {
    const current = ++revision;
    tasks = undefined;
    failed = false;
    milestone = '';
    const pending = [...scope];
    const rows: RoadmapTask[] = [];
    async function worker() {
      while (current === revision) {
        const next = pending.pop();
        if (!next) return;
        rows.push(...await listRoadmapTasks(next.id));
      }
    }
    try {
      const [items] = await Promise.all([
        selected ? listMilestones(selected.id) : [],
        ...Array.from({length: Math.min(scope.length, 4)}, worker)
      ]);
      if (current !== revision) return;
      milestone = items.find(item => item.status === 'in_progress')?.title ?? items.find(item => item.status === 'planned')?.title ?? '';
      tasks = rows.sort((a,b) => b.updated_at - a.updated_at || a.id.localeCompare(b.id));
    } catch {
      if (current === revision) {
        revision++;
        failed = true;
      }
    }
  }
  onDestroy(() => { revision++; });
  $: load(project ? [project] : projects, project);
  $: en = locale === 'en';
  $: unavailable = en ? 'Unavailable' : 'Tidak tersedia';
  $: blocked = tasks?.filter(task => task.lane === 'blocked');
  $: recent = [...projects].sort((a,b) => b.updated_at - a.updated_at).slice(0,3);
  const today = new Date();
  const start = new Date(today.getFullYear(), today.getMonth(), 1);
  const end = new Date(today.getFullYear(), today.getMonth()+1, 1);
  $: activity = tasks?.filter(task => task.updated_at >= +start && task.updated_at < +end).slice(0,3);
  $: dates = new Intl.DateTimeFormat(locale,{month:'short',day:'numeric'});
  $: period = new Intl.DateTimeFormat(locale,{month:'long',year:'numeric'}).format(today);
  function openTask(task: RoadmapTask) {
    const owner = projects.find(item => item.id === task.project_id);
    if (owner) navigate('kanban',owner);
  }
</script>

{#snippet badge(status: Project['status'])}
  {#each stages as [key,tone,icon,english,indonesian] (key)}
    {#if key === status}
      <span class="pill {tone}">{#if icon}<Icon name={icon} size={14} />{:else}<i class="dot"></i>{/if}{en ? english : indonesian}</span>
    {/if}
  {/each}
{/snippet}
{#snippet empty(icon:string,title:string,description:string)}
  <div class="empty">
    <span class="tile-icon neutral"><Icon name={icon} size={22} /></span>
    <h3>{title}</h3><p>{description}</p>
  </div>
{/snippet}
{#snippet loading()}
  <p role="status">{failed ? unavailable : en ? 'Loading…' : 'Memuat…'}</p>
{/snippet}

<div class="overview">
  <div class="page-heading od-row between wrap g16">
    <h1 tabindex="-1">{en ? 'Overview' : 'Ringkasan'}</h1>
    <div class="od-cluster g12">
      <button type="button" class="btn secondary range" disabled>
        <Icon name="calendar-days" size={16} /><span>{period}</span><Icon name="chevron-down" size={14} />
      </button>
      {#if project}
        <button class="btn primary" type="button" on:click={() => navigate('kanban')}>
          <span>{en ? 'Open Kanban' : 'Buka Kanban'}</span><Icon name="arrow-up-right" />
        </button>
      {:else}
        <button type="button" class="btn primary" data-action="createProject" on:click={() => navigate('projects')}>
          <Icon name="plus" /><span>{en ? 'Create project' : 'Buat proyek'}</span>
        </button>
      {/if}
    </div>
  </div>
  <div class="overview-grid">
    <div class="metrics">
      {#each metrics as [tone,icon,english,indonesian], i (icon)}
        <div class="stat-tile panel {tone}" title={unavailable}>
          <div class="od-row stat-label"><Icon name={icon} size={19} tone="tone" /><span>{en ? english : indonesian}</span></div>
          <div class="od-row between stat-bottom">
            <div class="stat-number num">—{#if !i && tasks}<span class="unit">/ {tasks.length}</span>{/if}</div>
          </div>
        </div>
      {/each}
    </div>
    <section class="panel box od-stack g16">
      {#if project}
        <h2 class="section-title">{en ? 'Current milestone' : 'Milestone saat ini'}</h2>
        {#if !tasks}{@render loading()}
        {:else if milestone || tasks.length}
          {@render empty('flag',milestone || project.name,en ? 'Verification progress unavailable' : 'Progres verifikasi tidak tersedia')}
        {:else}
          {@render empty('flag',en ? 'No tasks yet' : 'Belum ada tugas',en ? 'A milestone will appear once work begins.' : 'Milestone akan muncul saat pekerjaan dimulai.')}
        {/if}
      {:else}
        <div class="panel-head">
          <h2>{en ? 'Recent projects' : 'Proyek terbaru'}</h2>
          <button type="button" class="btn text-link" on:click={() => navigate('projects')}><Icon name="arrow-right" /><span>{en ? 'View all' : 'Lihat semua'}</span></button>
        </div>
        {#each recent as item (item.id)}
          <div class="od-row between">
            <button type="button" class="od-row od-fill od-truncate left" on:click={() => switchProject(item)}>
              {item.name}<small class="od-truncate">{item.slug} · —/{tasks?.filter(task => task.project_id === item.id).length ?? '—'}</small>
            </button>
            {@render badge(item.status)}
            <button class="ib" type="button" aria-label={en ? 'Repository' : 'Repositori'} on:click={() => navigate('repository',item)}><Icon name="git-branch" size={19} /></button>
          </div>
        {/each}
      {/if}
    </section>
    <section class="panel box attention">
      <div class="panel-head"><h2 class="od-row g12">{en ? 'Needs attention' : 'Perlu perhatian'}<span class="count neutral">{blocked?.length ?? '—'}</span></h2></div>
      {#if !blocked}{@render loading()}
      {:else if blocked.length}
        <div class="attention-list">
          {#each blocked as task (task.id)}
            <button class="attention-row od-row g12" type="button" on:click={() => openTask(task)}>
              <span class="tile-icon danger"><Icon name="circle-x" size={19} /></span>
              <span class="od-field od-fill"><strong class="od-truncate">{task.title}</strong><small class="od-truncate">#{task.id} · {task.lane}</small></span>
              <Icon name="chevron-right" tone="muted" />
            </button>
          {/each}
        </div>
      {:else}
        {@render empty('circle-check',en ? 'All clear' : 'Semua beres',en ? 'No blocked roadmap tasks.' : 'Tidak ada tugas roadmap terblokir.')}
      {/if}
    </section>
    <section class="panel box recent">
      <div class="panel-head"><h2>{en ? 'Recent activity' : 'Aktivitas terbaru'}</h2></div>
      {#if !activity}{@render loading()}
      {:else if activity.length}
        <ol class="timeline">
          {#each activity as task (task.id)}
            <li class="od-row-top g12">
              <span class="tile-icon mint"><Icon name="activity" size={16} /></span>
              <div class="od-field od-fill g4"><button type="button" class="event-title" on:click={() => openTask(task)}>{task.title}</button><small>#{task.id} · {task.lane}</small></div>
              <span class="meta">{dates.format(task.updated_at)}</span>
            </li>
          {/each}
        </ol>
      {:else}
        {@render empty('activity',en ? 'No activity yet' : 'Belum ada aktivitas',en ? 'New activity will appear here.' : 'Aktivitas baru akan muncul di sini.')}
      {/if}
    </section>
    {#if project}
      <section class="panel box health">
        <div class="panel-head"><h2>{en ? 'Project health' : 'Kondisi proyek'}</h2></div>
        {#each health as [icon,key,english,indonesian] (key)}
          <button type="button" class="health-row od-row g12" on:click={() => navigate(key)}>
            <Icon name={icon} size={18} tone="muted" /><span class="od-fill">{en ? english : indonesian}</span>
            {#if key === 'repository'}
              <span class="repo-text mono od-truncate">{scmConnection ? scmConnection.repository_owner+'/'+scmConnection.repository_name : project.scm_state}</span>
            {:else}<span class="pill neutral"><i class="dot"></i>{unavailable}</span>{/if}
            <Icon name="chevron-right" size={15} tone="muted" />
          </button>
        {/each}
      </section>
    {:else}
      <section class="panel box od-stack g16">
        <h2 class="section-title">{en ? 'Project status' : 'Status proyek'}</h2>
        {#each stages as [key] (key)}
          {@const count = projects.filter(item => item.status === key).length}
          {#if key !== 'provisioning' || count}
            <button class="od-row between" type="button" on:click={() => navigate('projects')}>
              {@render badge(key)}<span class="od-row">{count}<Icon name="chevron-right" size={16} /></span>
            </button>
          {/if}
        {/each}
      </section>
    {/if}
  </div>
</div>
