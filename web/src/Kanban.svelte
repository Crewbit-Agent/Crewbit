<script lang="ts">
  import { tick, onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import { taskDependencies, taskHistory, type TaskHistory } from './lib/api/auth';
  import { requestOpen } from './lib/deeplink';
  import type { Project, RoadmapTask } from './lib/api/auth';

  export let theme: 'light' | 'dark';
  export let toggleTheme: () => void;
  export let toggleLocale: () => void;
  export let project: Project | undefined;
  export let tasks: RoadmapTask[];
  export let taskState: 'loading' | 'ready' | 'error';
  export let locale: 'en' | 'id';
  export let startTask: (task?:RoadmapTask,dependencies?:string[]) => void;
  export let creating: boolean;
  export let navigate: (key:string) => void;
  export let reauth: () => void = () => {};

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
  const defaults = { level:'', issue:'', sort:'defaultSort' };
  let applied = {...defaults}, draft = {...defaults};
  let dialog: HTMLDialogElement;
  export let linkedTask:RoadmapTask|undefined=undefined;
  onMount(()=>{
    const target=linkedTask;
    linkedTask=undefined;
    if(target && project && target.project_id===project.id && tasks.some(t=>t.id===target.id))void open(target);
  });
  let detail: RoadmapTask | undefined;
  let expanded = false;
  // A notification or link can ask for a Task while the board is already showing: open it once the dialog exists.
  $: if (dialog && linkedTask && project && linkedTask.project_id === project.id && tasks.some(t => t.id === linkedTask?.id)) { const target = linkedTask; linkedTask = undefined; void open(target); }
  $: issues = [...new Set(tasks.map(t => t.external_issue_key).filter((v): v is string => !!v))];
  $: active = [applied.level,applied.issue].filter(Boolean).length;
  $: visible = selectTasks(tasks,filter,query,applied);

  function selectTasks(rows:RoadmapTask[], lane:string, text:string, options:typeof defaults) {
    const keys = lanes.find(l => l.tone === lane)?.keys;
    const term = text.trim().toLowerCase();
    const result = rows.filter(t => (!keys || keys.includes(t.lane)) &&
      (!options.level || t.priority === options.level) &&
      (!options.issue || t.external_issue_key === options.issue) &&
      [t.id,t.title,t.description,t.external_issue_key].join(' ').toLowerCase().includes(term));
    if (options.sort === 'byPriority') {
      const rank = (t:RoadmapTask) => priorities.findIndex(([key]) => key === t.priority);
      result.sort((a,b) => rank(a)-rank(b));
    } else if (options.sort === 'byIssue') {
      const order = new Intl.Collator('en',{numeric:true});
      result.sort((a,b) => order.compare(a.external_issue_key || '￿',b.external_issue_key || '￿'));
    }
    return result;
  }
  let records: TaskHistory | undefined;
  let historyFailed = false;
  $: events = records ? [
    ...records.revisions.map(r => ({time:r.time,text:'revision v'+r.version+' · '+r.state})),
    ...records.pulls.map(r => ({time:r.time,text:'PR · '+r.head+' · '+r.state}))
  ].sort((a,b) => a.time-b.time) : [];
  let tab = 0;
  let edges: string[] | undefined;
  let edgeError = false;
  let requestId = 0;
  const tabs = ['overview','activity','evidence','revisions','logs'];
  async function open(task?:RoadmapTask) {
    draft = {...applied};
    detail = task;
    tab = 0;
    records = undefined;
    historyFailed = false;
    edges = undefined;
    edgeError = false;
    const id = ++requestId;
    if (task) {
      void taskHistory(task.project_id,task.id).then(data => {
        if (id === requestId) records = data;
      }).catch(() => { if (id === requestId) historyFailed = true; });
      void taskDependencies(task.project_id,task.id).then(rows => {
        if (id === requestId) edges = rows.map(row => row.depends_on_id);
      }).catch(() => { if (id === requestId) edgeError = true; });
    }
    expanded = false;
    await tick();
    dialog.showModal();
    dialog.querySelector('.dialog-body')?.scrollTo(0,0);
    dialog.querySelector<HTMLElement>(task ? 'h2' : '#field-level')?.focus();
  }
  function clearFilters() {
    query = filter = '';
    applied = {...defaults};
    reset();
    dialog.close();
  }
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
{#snippet priority(task:RoadmapTask, full = list)}
  {#each priorities as [key,tone,icon,english,indonesian] (key)}
    {#if task.priority === key}
      <span class="priority od-row g4 tone {tone}" title={(en ? 'Priority: ' : 'Prioritas: ')+(en ? english : indonesian)}>
        <Icon name={icon} /><span class={full ? 'small' : 'sr'}>{en ? english : indonesian}</span>
      </span>
    {/if}
  {/each}
{/snippet}
{#snippet badge(task:RoadmapTask)}
  {#if task.lane === 'blocked'}
    <span class="pill warning"><Icon name="lock" size={14} />{en ? 'Blocked' : 'Terblokir'}</span>
  {:else if task.lane === 'review'}
    <span class="pill warning" data-lane-review><Icon name="eye" size={14} />{en ? 'Awaiting owner review' : 'Menunggu tinjauan pemilik'}</span>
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
      <div class="od-cluster g12"><button type="button" class="btn primary" data-action="newTask" disabled={!ready} on:click={() => startTask()}><Icon name="plus" /><span>{add}</span></button></div>
    </div>
    <div class="od-cluster board-meta">
      <button type="button" class="project-link" on:click={() => document.querySelector<HTMLButtonElement>('.project-picker')?.click()}>
        <Icon name="boxes" size={16} />{project.name}<Icon name="chevron-down" size={13} />
      </button>
      <span>{en ? 'No active milestone' : 'Belum ada milestone aktif'}</span><span class="od-row g4"><Icon name="circle-check-big" size={15} />—/{ready ? tasks.length : '—'} {en ? 'verified' : 'terverifikasi'}</span>
    </div>
    {#if project.status === 'archived'}
      <div class="notice neutral od-row-top"><Icon name="archive" size={18} /><div class="od-fill">{en ? 'Archived project' : 'Proyek diarsipkan'}</div></div>
    {/if}
    <div class="toolbar od-cluster g12">
      <label class="search"><Icon name="search" /><span class="sr">{search}</span><input type="search" id="board-q" placeholder={search} autocomplete="off" bind:value={query} on:input={reset} /></label>
      <button type="button" class="btn secondary" data-action="filterTasks" disabled={!ready} on:click={() => open()}><Icon name="sliders-horizontal" /><span>Filter{active ? ' · '+active : ''}</span></button>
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
    {#if active}
      <div class="od-cluster active-chips">
        {#each priorities as [key,,,english,indonesian] (key)}
          {#if key === applied.level}
            <button type="button" class="btn secondary compact" on:click={() => { applied.level = ''; reset(); }}><Icon name="x" /><span>{en ? 'Priority: '+english : 'Prioritas: '+indonesian}</span></button>
          {/if}
        {/each}
        {#if applied.issue}
          <button type="button" class="btn secondary compact" on:click={() => { applied.issue = ''; reset(); }}><Icon name="x" /><span>Issue: {applied.issue}</span></button>
        {/if}
        <button type="button" class="btn text-link" on:click={clearFilters}><span>{en ? 'Clear filters' : 'Hapus filter'}</span></button>
      </div>
    {/if}
    <div id="board-results">
      {#if !ready}
        <p role="status">{taskState === 'error' ? (en ? 'Tasks unavailable' : 'Tugas tidak tersedia') : (en ? 'Loading…' : 'Memuat…')}</p>
      {:else if !visible.length}
        <div class="empty">
          <span class="tile-icon neutral"><Icon name={query || filter || active ? 'search' : 'kanban'} size={22} /></span>
          {#if query || filter || active}
            <h3 aria-level="2">{en ? 'No results' : 'Tidak ada hasil'}</h3>
            <p>{en ? 'Try another search or clear the filters.' : 'Coba pencarian lain atau hapus filter.'}</p>
            <button class="btn secondary" type="button" on:click={clearFilters}><Icon name="rotate-ccw" /><span>{en ? 'Clear filters' : 'Hapus filter'}</span></button>
          {:else}
            <h3 aria-level="2">{en ? 'No tasks yet' : 'Belum ada tugas'}</h3>
            <p>{en ? 'No roadmap tasks in this project.' : 'Belum ada tugas roadmap di proyek ini.'}</p>
          {/if}
        </div>
      {:else if list}
        <section class="panel list-board">
          <div class="line-task muted small"><span>{en ? 'Task' : 'Tugas'}</span><span>Status</span><span>Crew Member</span><span>{en ? 'Priority' : 'Prioritas'}</span><span>{en ? 'Checklist' : 'Daftar periksa'}</span></div>
          {#each visible.slice((listPage-1)*20,listPage*20) as task (task.id)}
            <button class="line-task" type="button" data-action="task" on:click={() => open(task)}>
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
                      <button class="task-title od-fill" type="button" data-action="task" on:click={() => open(task)}><span class="od-clamp-2">{task.title}</span></button>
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
                  <button type="button" class="btn quiet full" data-action="newTask" disabled={!ready} on:click={() => startTask()}><Icon name="plus" /><span>{add}</span></button>
                {/if}
              </section>
            {/if}
          {/each}
        </div>
      {/if}
    </div>
  </div>
{/if}

{#snippet gate(label:string,source:string)}
  <div class="od-row g12 gate"><span class="od-field od-fill"><span>{label}</span><small>{source}</small></span><span class="pill neutral">—</span></div>
{/snippet}

{#snippet pair(label:string, value?:string|null)}
  <div class="pair"><dt>{label}</dt><dd>{value || '—'}</dd></div>
{/snippet}
{#snippet unavailable(key:string,label:string)}
  <div class="od-field field">
    <label for={'field-'+key}>{label}</label>
    <select id={'field-'+key} name={key} disabled><option value="">{en ? 'Any' : 'Semua'}</option></select>
  </div>
{/snippet}
{#if !creating}
<dialog bind:this={dialog} class:drawer={!!detail} class:task-detail={!!detail} class:expanded
  aria-labelledby="board-dialog-title" on:keydown={e => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); e.stopPropagation(); }
  }}>
  <div class="dialog-head">
    <h2 id="board-dialog-title" tabindex="-1">{detail ? (en ? 'Task #' : 'Tugas #')+(detail.external_issue_key || detail.id.slice(-8)) : en ? 'Filters' : 'Filter'}</h2>
    {#if detail}
      <button class="ib" type="button" aria-label={expanded ? (en ? 'Restore' : 'Pulihkan') : (en ? 'Focus mode' : 'Mode fokus')} on:click={() => expanded = !expanded}>
        <Icon name={expanded ? 'minimize-2' : 'maximize-2'} size={19} />
      </button>
    {/if}
    <button type="button" class="ib" aria-label={en ? 'Switch theme' : 'Ganti tema'} on:click={toggleTheme}><Icon name={theme === 'dark' ? 'sun' : 'moon'} size={19} /></button>
    <button type="button" class="lang-direct" aria-label={en ? 'EN · Switch to Bahasa Indonesia' : 'ID · Ganti ke English'} on:click={toggleLocale}><Icon name="globe" size={16} />{locale.toUpperCase()}</button>
    <DialogClose {en} />
  </div>
  <div class="dialog-body">
    <div class="form-error" role="alert" hidden></div>
    {#if detail}
      {@const task = detail}
      {@const checks = Array.isArray(task.acceptance) ? task.acceptance : []}
      <div class="od-stack g12 task-summary">
        <div class="od-row wrap between"><span class="small" title={task.id}>{project?.name} · #{task.external_issue_key || task.id.slice(-8)}</span>{@render badge(task)}</div>
        <h2>{task.title}</h2>
      </div>
      <nav class="context-tabs" aria-label={en ? 'View' : 'Tampilan'}>
        {#each (en ? ['Overview','Activity','Evidence','Revisions','Logs'] : ['Ringkasan','Aktivitas','Bukti','Revisi','Log']) as label,i (label)}
          <button type="button" data-action="detailTab" data-value={tabs[i]} on:click={event => {
            tab = i;
            dialog.querySelector('.dialog-body')?.scrollTo(0,0);
            event.currentTarget.scrollIntoView({block:'nearest',inline:'nearest'});
          }} aria-current={i === tab ? 'page' : undefined}><span>{label}</span></button>
        {/each}
      </nav>
      <div class="detail-panel">
        {#if tab === 1}
          <ol class="timeline">
            {#each [[en ? 'Created' : 'Dibuat',task.created_at],[en ? 'Last activity' : 'Aktivitas terakhir',task.updated_at]] as [label,time] (label)}
              <li class="od-row-top g12"><span class="tile-icon mint"><Icon name="activity" size={16} /></span><div class="od-field od-fill g4"><span>{label}</span><small>{task.title}</small></div><span class="meta">{new Date(Number(time)).toLocaleString(locale)}</span></li>
            {/each}
          </ol>
          <h3 class="flow-title">{en ? 'Task' : 'Tugas'} #{task.external_issue_key || task.id.slice(-8)}</h3>
          <ol class="timeline">
            {#each [['hash',task.external_issue_key || 'Issue'],['git-branch',task.external_branch_key || 'Branch'],['boxes','Worktree'],['bot','Crew Member'],['play',en ? 'Operation' : 'Operasi'],['git-commit-horizontal','Checkpoint'],['git-pull-request','PR → development'],['shield-check',en ? 'Verification' : 'Verifikasi'],['eye',en ? 'Reviewer' : 'Peninjau'],['git-merge','Merge'],['circle-check',en ? 'Close managed issue' : 'Tutup issue terkelola']] as [glyph,title] (glyph)}
              <li class="od-row-top g12"><span class="tile-icon neutral"><Icon name={glyph ?? 'activity'} size={16} /></span><div class="od-field od-fill g4"><span>{title}</span><small>—</small></div></li>
            {/each}
          </ol>
        {:else if tab === 2}
          <div class="od-stack g16">
            <div class="notice info od-row-top"><Icon name="shield-check" size={18} /><div class="od-fill">{en ? 'Completion requires verified checks and a merge into development.' : 'Penyelesaian perlu pemeriksaan terverifikasi dan merge ke development.'}</div></div>
            <h3>{en ? 'Verification' : 'Verifikasi'}</h3><small>{en ? 'Last checked' : 'Terakhir diperiksa'} · —</small>
            <div>
              {#each (en ? ['Acceptance criteria','Current commit','Build · Lint','Required tests','Security & benchmark','Reviewer','Current head & conflicts','Branch','Documentation','Merge target'] : ['Kriteria penerimaan','Commit saat ini','Build · Lint','Pengujian wajib','Keamanan dan tolok ukur','Peninjau','Head saat ini dan konflik','Branch','Dokumentasi','Target merge']) as label,i (label)}
                {@render gate(label,i === 7 ? task.external_branch_key || '—' : i === 1 ? records?.pulls[0]?.head || '—' : '—')}
              {/each}
            </div>
            <hr /><h3>{en ? 'Verification source' : 'Sumber verifikasi'}</h3>
            <div>{#each checks as check,i (i)}{@render gate('AC-'+String(i+1).padStart(2,'0')+' · '+(typeof check === 'string' ? check : '—'),en ? 'No evidence available' : 'Bukti tidak tersedia')}{/each}</div>
          </div>
        {:else if tab !== 0 && !records}
          <p role="status">{historyFailed ? (en ? 'History unavailable' : 'Riwayat tidak tersedia') : (en ? 'Loading…' : 'Memuat…')}</p>
        {:else if tab === 3 && records?.revisions.length}
          <div class="od-stack g16">
            {#each records.revisions as r (r.id)}
              <article class="revision-record od-stack g12">
                <div class="od-row between wrap"><h3>v{r.version} · {r.reason === 'local_draft_edit' ? (en ? 'Local draft edit' : 'Edit draf lokal') : r.reason}</h3><span class="pill" class:success={r.state === 'applied'} class:warning={r.state !== 'applied'}>{r.state}</span></div>
                <small>{new Date(r.time).toLocaleString(locale)}</small>
              </article>
            {/each}
          </div>
        {:else if tab === 4 && events.length}
          <div class="od-stack g12"><h3>{en ? 'Work log' : 'Log pekerjaan'}</h3><small>UTC · {en ? 'Local data' : 'Data lokal'}</small>
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard access to scrollable log) -->
            <pre class="console" tabindex="0">{#each events.slice(-50) as event,i (i)}<span class="muted">{new Date(event.time).toISOString()}</span> <span class="tone success">INFO</span> {event.text+'\n'}{/each}</pre>
          </div>
        {:else if tab === 3 || tab === 4}
          <div class="empty"><span class="tile-icon neutral"><Icon name={tab === 3 ? 'history' : 'logs'} size={22} /></span>
            <h3>{tab === 3 ? (en ? 'No revisions yet' : 'Belum ada revisi') : (en ? 'No execution records yet' : 'Belum ada catatan eksekusi')}</h3>
            <p>{tab === 3 ? (en ? 'Corrections and their evidence will appear here.' : 'Koreksi dan buktinya akan muncul di sini.') : (en ? 'Start the task to record execution events.' : 'Mulai tugas untuk mencatat peristiwa eksekusi.')}</p>
          </div>
        {:else}
        <div class="od-stack g20">
          <section class="od-stack g8" data-kanban-continuity><h3>{en ? 'Task continuity' : 'Kontinuitas Task'}</h3>
            {#key task.id}{#await import('./TaskContinuity.svelte')}<p role="status">{en ? 'Loading…' : 'Memuat…'}</p>{:then { default: TaskContinuity }}
              <TaskContinuity taskId={task.id} taskTitle={task.title} projectName={project?.name ?? ''} {en} {locale} {reauth} on:openExecution={e => { dialog.close(); requestOpen('execution', e.detail); navigate('agents'); }} />
            {:catch}<p role="alert">{en ? 'Task continuity is unavailable.' : 'Kontinuitas Task tidak tersedia.'}</p>{/await}{/key}
          </section>
          <hr />
          <section class="od-stack g8"><h3>{en ? 'Description' : 'Deskripsi'}</h3><p class="secondary-text multiline">{task.description || '—'}</p></section>
          <section class="od-stack g12">
            <div class="od-row between wrap"><h3>{en ? 'Acceptance criteria' : 'Kriteria penerimaan'}</h3><span class="small num">{en ? '— of '+checks.length+' verified' : '— dari '+checks.length+' terverifikasi'}</span></div>
            <div class="progress" role="progressbar" aria-label={en ? 'Verified tasks' : 'Tugas terverifikasi'}><i class="done" style:width="0%"></i></div>
            <ul class="criteria">
              {#each checks as criterion,i (i)}
                <li class="od-row-top"><Icon name="circle-dashed" tone="muted" /><span class="od-fill">{typeof criterion === 'string' ? criterion : '—'}</span></li>
              {/each}
            </ul>
          </section>
          <hr />
          <section>
            <h3>{en ? 'Worker & execution' : 'Pekerja dan eksekusi'}</h3>
            <dl>
              {@render pair('Crew Member')}{@render pair('Brain')}{@render pair(en ? 'Assigned skills' : 'Skill yang ditugaskan')}
              <div class="pair"><dt>{en ? 'Priority' : 'Prioritas'}</dt><dd>{@render priority(task,true)}</dd></div>
              {@render pair(en ? 'Current operation' : 'Operasi saat ini',task.status)}
              {@render pair(en ? 'Elapsed time' : 'Waktu berjalan')}
              {@render pair(en ? 'Last activity' : 'Aktivitas terakhir',new Date(task.updated_at).toLocaleString(locale))}
              {@render pair('Heartbeat')}{@render pair('Checkpoint')}
              {@render pair(en ? 'Retry budget' : 'Batas percobaan',task.retry_count+' / —')}
              {@render pair(en ? 'Tokens & cost' : 'Token dan biaya')}
            </dl>
          </section>
          <hr />
          <section>
            <h3>{en ? 'Linked references' : 'Referensi terkait'}</h3>
            <dl>
              {@render pair('Issue',task.external_issue_key)}{@render pair('Branch',task.external_branch_key)}
              {@render pair(en ? 'Isolated worktree' : 'Worktree terisolasi')}{@render pair('PR')}
              {@render pair(en ? 'Requirement' : 'Persyaratan')}{@render pair('PRD')}
              {@render pair(en ? 'Prototype' : 'Prototipe')}{@render pair(en ? 'Dependencies' : 'Dependensi',edgeError ? (en ? 'Unavailable' : 'Tidak tersedia') : edges ? edges.map(id => tasks.find(t => t.id === id)?.title ?? id).join(', ') || (en ? 'None' : 'Tidak ada') : '…')}
            </dl>
          </section>
        </div>
        {/if}
      </div>
    {:else}
      <div class="od-grid two g16">
        {@render unavailable('agent','Crew Member')}
        <div class="od-field field">
          <label for="field-level">{en ? 'Priority' : 'Prioritas'}</label>
          <select name="level" id="field-level" bind:value={draft.level}>
            <option value="">{en ? 'Any' : 'Semua'}</option>
            {#each priorities as [key,,,english,indonesian] (key)}<option value={key}>{en ? english : indonesian}</option>{/each}
          </select>
        </div>
        {@render unavailable('type',en ? 'Type' : 'Jenis')}
        {@render unavailable('req',en ? 'Requirement' : 'Persyaratan')}
        <div class="od-field field">
          <label for="field-issue">Issue</label>
          <select name="issue" id="field-issue" disabled={!issues.length} bind:value={draft.issue}>
            <option value="">{en ? 'Any' : 'Semua'}</option>
            {#each issues as issue (issue)}<option value={issue}>{issue}</option>{/each}
          </select>
        </div>
        {@render unavailable('health',en ? 'Crew health' : 'Kesehatan Crew')}
        <div class="od-field field">
          <label for="field-sort">{en ? 'Sort' : 'Urutkan'}</label>
          <select name="sort" id="field-sort" bind:value={draft.sort}>
            <option value="defaultSort">{en ? 'Board order' : 'Urutan papan'}</option>
            <option value="byPriority">{en ? 'Highest priority' : 'Prioritas tertinggi'}</option>
            <option value="byIssue" disabled={!issues.length}>{en ? 'Issue number' : 'Nomor issue'}</option>
          </select>
        </div>
      </div>
    {/if}
  </div>
  <div class="dialog-foot">
    {#if detail}
      {#if detail.status === 'draft' && ['planned','backlog'].includes(detail.lane) && !detail.external_issue_key && !detail.external_branch_key && Array.isArray(detail.acceptance) && detail.acceptance.every(c => typeof c === 'string')}
        <button type="button" class="btn secondary" data-action="editTask" disabled={!edges} on:click={() => { if (detail && edges) { dialog.close(); startTask(detail,edges); } }}><Icon name="pencil" /><span>Edit</span></button>
      {/if}
      <button type="button" class="btn secondary" on:click={() => dialog.close()}><span>{en ? 'Close' : 'Tutup'}</span></button>
    {:else}
      <button type="button" class="btn quiet" on:click={clearFilters}><Icon name="rotate-ccw" /><span>{en ? 'Reset' : 'Atur ulang'}</span></button>
      <button type="button" class="btn primary" on:click={() => { applied = {...draft}; reset(); dialog.close(); }}><Icon name="check" /><span>{en ? 'Apply' : 'Terapkan'}</span></button>
    {/if}
  </div>
</dialog>
{/if}
