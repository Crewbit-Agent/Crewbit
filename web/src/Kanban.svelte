<script lang="ts">
  import Icon from './Icon.svelte';
  import type { Project, RoadmapTask } from './lib/api/auth';

  export let project: Project | undefined;
  export let tasks: RoadmapTask[];
  export let taskState: 'loading' | 'ready' | 'error';
  export let locale: 'en' | 'id';
  export let navigate: (key:string) => void;

  // OpenDesign groups blocked work with planned tasks, not failed runs.
  const lanes = [
    { name:['Planned','Belum Mulai'], tone:'planned', icon:'circle-dashed', keys:['planned','backlog','blocked'] },
    { name:['In progress','Dikerjakan'], tone:'info', icon:'circle-dot', keys:['in_progress','review'] },
    { name:['Completed','Selesai'], tone:'success', icon:'circle-check-big', keys:['done'] },
    { name:['Failed','Gagal'], tone:'danger', icon:'circle-x', keys:['failed'] }
  ];
  const priorities = [
    ['critical','danger','triangle-alert','Critical','Kritis'],
    ['high','warning','signal-high','High','Tinggi'],
    ['medium','info','signal-medium','Medium','Sedang'],
    ['low','neutral','signal-low','Low','Rendah']
  ] as const;
  let query = '', filter = '', list = false;
  let pages: Record<string,number> = {};
  $: en = locale === 'en';
  $: search = en ? 'Search tasks' : 'Cari tugas';
  $: status = en ? 'Task status' : 'Status tugas';
  $: add = en ? 'New task' : 'Tugas baru';
  $: visible = tasks.filter(t => (!filter || lanes.find(l => l.tone === filter)?.keys.includes(t.lane)) &&
    [t.id,t.title,t.description,t.external_issue_key].join(' ').toLowerCase().includes(query.trim().toLowerCase()));
  $: ready = taskState === 'ready';
  $: listPage = pages.list ?? 1;
  function reset() { pages = {}; }
</script>

{#snippet pager(key:string,page:number,count:number)}
  {#if count > 1}
    <div class="od-row center">
      <button type="button" class="ib" disabled={page === 1} aria-label={en ? 'Back' : 'Kembali'} on:click={() => pages[key] = page-1}><Icon name="chevron-left" size={18} /></button>
      <span class="num small">{page} / {count}</span>
      <button type="button" class="ib" disabled={page === count} aria-label={en ? 'Next' : 'Berikutnya'} on:click={() => pages[key] = page+1}><Icon name="chevron-right" size={18} /></button>
    </div>
  {/if}
{/snippet}
{#snippet priority(task:RoadmapTask)}
  {#each priorities as [key,tone,icon,english,indonesian] (key)}
    {#if task.priority === key}
      <span class="priority od-row g4 tone {tone}" title={(en ? 'Priority: ' : 'Prioritas: ')+(en ? english : indonesian)}>
        <Icon name={icon} /><span class={list ? 'small' : 'sr'}>{en ? english : indonesian}</span>
      </span>
    {/if}
  {/each}
{/snippet}
{#snippet badge(task:RoadmapTask)}
  {#if task.lane === 'blocked'}
    <span class="pill warning"><Icon name="lock" size={14} />{en ? 'Blocked' : 'Terblokir'}</span>
  {:else if task.status === 'draft'}
    <span class="pill planned"><Icon name="pencil" size={14} />{en ? 'Draft' : 'Draf'}</span>
  {:else}
    <span class="pill neutral"><i class="dot"></i>{task.status}</span>
  {/if}
{/snippet}
{#snippet identifier(task:RoadmapTask)}
  <span class="mono muted" title={task.id}>#{task.external_issue_key || task.id.slice(-8)}</span>
{/snippet}
{#snippet agent()}
  <span class="agent-mark neutral" aria-hidden="true">–</span><span class={list ? 'od-truncate' : 'od-fill meta od-truncate'}>—</span>
{/snippet}
{#if !project}
  <div class="empty">
    <span class="tile-icon neutral"><Icon name="kanban" size={22} /></span>
    <h3>{en ? 'Select a project to open its board.' : 'Pilih proyek untuk membuka papan.'}</h3><p></p>
    <button type="button" class="btn primary" on:click={() => navigate('projects')}><Icon name="folder" /><span>{en ? 'Projects' : 'Proyek'}</span></button>
  </div>
{:else}
  <nav class="sys-breadcrumb od-cluster" aria-label={en ? 'Breadcrumb' : 'Jejak navigasi'}>
    <button type="button" class="btn text-link" on:click={() => navigate('projects')}><span>{en ? 'Projects' : 'Proyek'}</span></button>
    <Icon name="chevron-right" size={13} /><span>{project.name}</span><Icon name="chevron-right" size={13} /><span aria-current="page">Kanban</span>
  </nav>
  <div class="board-page">
    <div class="page-heading od-row between wrap g16">
      <h1 tabindex="-1">Kanban</h1>
      <div class="od-cluster g12"><button type="button" class="btn primary" disabled><Icon name="plus" /><span>{add}</span></button></div>
    </div>
    <div class="od-cluster board-meta">
      <button type="button" class="project-link" on:click={() => document.querySelector<HTMLButtonElement>('.project-picker')?.click()}>
        <Icon name="boxes" size={16} />{project.name}<Icon name="chevron-down" size={13} />
      </button>
      <span>—</span><span class="od-row g4"><Icon name="circle-check-big" size={15} />—/{ready ? tasks.length : '—'} {en ? 'verified' : 'terverifikasi'}</span>
    </div>
    {#if project.status === 'archived'}
      <div class="notice neutral od-row-top"><Icon name="archive" size={18} /><div class="od-fill">{en ? 'Archived project' : 'Proyek diarsipkan'}</div></div>
    {/if}
    <div class="toolbar od-cluster g12">
      <label class="search"><Icon name="search" /><span class="sr">{search}</span><input type="search" id="board-q" placeholder={search} autocomplete="off" bind:value={query} on:input={reset} /></label>
      <button type="button" class="btn secondary" disabled><Icon name="sliders-horizontal" /><span>Filter</span></button>
      <label class="drop">
        <Icon name="circle-dot" size={16} /><span class="sr">{status}</span>
        <select id="board-lane" aria-label={status} bind:value={filter} on:change={reset}>
          <option value="">{en ? 'All tasks' : 'Semua tugas'}</option>
          {#each lanes as lane (lane.tone)}<option value={lane.tone}>{lane.name[en ? 0 : 1]}</option>{/each}
          <option disabled>{en ? 'Canceled' : 'Dibatalkan'}</option>
        </select><Icon name="chevron-down" size={14} />
      </label>
      <span class="od-fill"></span>
      <span class="board-live od-row g12"><span class="pill info"><Icon name="activity" size={14} />— {en ? 'running' : 'berjalan'}</span></span>
      <div class="segments" role="group" aria-label={en ? 'Task view' : 'Tampilan tugas'}>
        {#each [false,true] as mode (mode)}
          {@const label = mode ? (en ? 'List' : 'Daftar') : (en ? 'Board' : 'Papan')}
          <button type="button" aria-label={label} title={label} aria-pressed={list === mode} on:click={() => list = mode}>
            <Icon name={mode ? 'list' : 'kanban'} /><span>{label}</span>
          </button>
        {/each}
      </div>
    </div>
    <div id="board-results">
      {#if !ready}
        <p role="status">{taskState === 'error' ? (en ? 'Tasks unavailable' : 'Tugas tidak tersedia') : (en ? 'Loading…' : 'Memuat…')}</p>
      {:else if !visible.length}
        <div class="empty">
          <span class="tile-icon neutral"><Icon name={query || filter ? 'search' : 'kanban'} size={22} /></span>
          {#if query || filter}
            <h3 aria-level="2">{en ? 'No results' : 'Tidak ada hasil'}</h3>
            <p>{en ? 'Try another search or clear the filters.' : 'Coba pencarian lain atau hapus filter.'}</p>
            <button class="btn secondary" type="button" on:click={() => { query = filter = ''; reset(); }}><Icon name="rotate-ccw" /><span>{en ? 'Clear filters' : 'Hapus filter'}</span></button>
          {:else}
            <h3 aria-level="2">{en ? 'No tasks yet' : 'Belum ada tugas'}</h3>
            <p>{en ? 'No roadmap tasks in this project.' : 'Belum ada tugas roadmap di proyek ini.'}</p>
          {/if}
        </div>
      {:else if list}
        <section class="panel list-board">
          <div class="line-task muted small"><span>{en ? 'Task' : 'Tugas'}</span><span>Status</span><span>Agent</span><span>{en ? 'Priority' : 'Prioritas'}</span><span>{en ? 'Checklist' : 'Daftar periksa'}</span></div>
          {#each visible.slice((listPage-1)*20,listPage*20) as task (task.id)}
            <button class="line-task" type="button" disabled>
              <span class="od-row">{@render identifier(task)}<span class="od-truncate">{task.title}</span></span>
              {@render badge(task)}<span class="od-row">{@render agent()}</span>{@render priority(task)}
              <span class="od-row small"><Icon name="list-checks" size={16} />—/{task.acceptance?.length ?? '—'}</span>
            </button>
          {/each}
          {@render pager('list',listPage,Math.ceil(visible.length/20))}
        </section>
      {:else}
        <!-- The horizontal scroll region needs keyboard focus when all card actions are disabled. -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div class="board-grid" role="region" aria-label="Kanban" tabindex="0" class:single={!!filter}>
          {#each lanes as lane (lane.tone)}
            {#if !filter || filter === lane.tone}
              {@const items = visible.filter(t => lane.keys.includes(t.lane))}
              {@const page = pages[lane.tone] ?? 1}
              {@const label = lane.name[en ? 0 : 1]}
              <section class="lane od-stack g12" aria-label={label}>
                <div class="lane-head od-row {lane.tone}"><span class="tone od-row"><Icon name={lane.icon} /></span><h3 aria-level="2">{label}</h3><span class="count">{items.length}</span></div>
                {#each items.slice((page-1)*12,page*12) as task (task.id)}
                  <article class="task-card panel od-stack g12">
                    <div class="od-row-top between">
                      <button class="task-title od-fill" type="button" disabled><span class="od-clamp-2">{task.title}</span></button>
                      <button class="ib compact" type="button" disabled aria-label={(en ? 'Actions' : 'Aksi')+' #'+task.id}><Icon name="ellipsis" size={18} /></button>
                    </div>
                    <div class="od-cluster">
                      {@render identifier(task)}{@render badge(task)}
                      {#if task.acceptance?.length}<span class="od-row g4 small num"><Icon name="list-checks" size={15} />—/{task.acceptance.length}</span>{/if}
                    </div>
                    <div class="od-row task-foot">{@render agent()}{@render priority(task)}</div>
                  </article>
                {:else}
                  <div class="empty-lane">{en ? 'No tasks here' : 'Tidak ada tugas di sini'}</div>
                {/each}
                {@render pager(lane.tone,page,Math.ceil(items.length/12))}
                {#if lane.tone === 'planned' && project.status === 'active'}
                  <button type="button" class="btn quiet full" disabled><Icon name="plus" /><span>{add}</span></button>
                {/if}
              </section>
            {/if}
          {/each}
        </div>
      {/if}
    </div>
  </div>
{/if}
