<script lang="ts">
  import ScmBreadcrumb from './ScmBreadcrumb.svelte';
  import Icon from './Icon.svelte';
  import type {RoadmapTask} from './lib/api/auth';

  export let navigate:(key:string)=>void;
  export let issues:boolean;
  export let tasks:RoadmapTask[];
  export let projectName:string;
  export let locale:'en'|'id';
  export let taskState:'loading'|'ready'|'error';
  export let board:(task?:RoadmapTask)=>void;
  export let retry:()=>void;

  let query='',kind='',order='desc',page=1;
  let selected:RoadmapTask|undefined;
  let drawer:HTMLDialogElement;
  $: en=locale==='en';
  $: title=issues?(en?'Issues':'Isu'):(en?'Branches':'Cabang');
  $: search=issues?(en?'Search issues':'Cari isu'):(en?'Search branches':'Cari cabang');
  $: unknown=en?'Not verified':'Belum diverifikasi';
  $: agent=en?'Agent':'Agen';
  $: priority=en?'Priority':'Prioritas';
  $: issue=en?'Issue':'Isu';
  $: branch=en?'Branch':'Cabang';
  $: headers=issues?[issue,'Status','Kanban',en?'Assigned':'Ditugaskan',priority,en?'Criteria':'Kriteria']:
    [branch,'Status',issue,agent,en?'Ahead / behind':'Maju / tertinggal','PR'];
  $: linked=tasks.filter(t=>issues?t.external_issue_key:t.external_branch_key);
  $: results=linked.filter(t=>(!kind||t.priority===kind)&&
    [t.title,t.external_issue_key,t.external_branch_key].join(' ').toLowerCase().includes(query.trim().toLowerCase()))
    .sort((a,b)=>(order==='desc'?-1:1)*(a.updated_at-b.updated_at||a.id.localeCompare(b.id)));
  $: pages=Math.ceil(results.length/12);
  $: current=Math.min(page,pages);
  function show(task?:RoadmapTask){
    selected=task;
    drawer.showModal();
  }
</script>
<ScmBreadcrumb {projectName} {navigate} {en} heading={title}/>
<div class="git-work">
  <div class="page-heading od-row between wrap g16">
    <h1 tabindex="-1">{title}</h1>
    <div class="od-cluster g12">
      {#if issues}
        <button class="btn secondary" data-action="newTask" disabled={taskState!=='ready'} on:click={()=>board()}><Icon name="kanban"/><span>{en?'New task':'Tugas baru'}</span></button>
        <button class="btn primary" data-action="gitNewIssue" disabled><Icon name="plus"/><span>{en?'New issue':'Isu baru'}</span></button>
      {:else}
        <button class="btn secondary" data-action="gitRules" on:click={()=>show()}><Icon name="shield-check"/><span>{en?'Branch rules':'Aturan cabang'}</span></button>
        <button class="btn primary" data-action="gitCreateBranch" disabled><Icon name="plus"/><span>{en?'New branch':'Cabang baru'}</span></button>
      {/if}
    </div>
  </div>
  <div class="studio-alert"><div class="notice warning od-row-top"><Icon name="triangle-alert" size={18}/><div class="od-fill">
    {en?'Local task references only. GitHub status is not verified.':'Hanya referensi tugas lokal. Status GitHub belum diverifikasi.'}
  </div></div></div>
  <div class="toolbar git-bar od-cluster">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{search}</span><input type="search" id="git-query" placeholder={search} autocomplete="off" bind:value={query} on:input={()=>page=1}/></label>
    <label class="drop"><Icon name="list-filter" size={16}/><span class="sr">Status</span><select id="git-filter-state" disabled><option>{en?'All statuses':'Semua status'}</option></select><Icon name="chevron-down" size={14}/></label>
    <label class="drop"><Icon name="bot" size={16}/><span class="sr">{agent}</span><select id="git-filter-agent" disabled><option>{en?'All agents':'Semua agen'}</option></select><Icon name="chevron-down" size={14}/></label>
    {#if issues}
      <label class="drop"><Icon name="flag" size={16}/><span class="sr">{priority}</span>
        <select id="git-filter-kind" bind:value={kind} on:change={()=>page=1}><option value="">{priority}</option>
          {#each ['critical','high','medium','low'] as level,i (level)}<option value={level}>{en?level:['Kritis','Tinggi','Sedang','Rendah'][i]}</option>{/each}
        </select><Icon name="chevron-down" size={14}/>
      </label>
      <label class="drop"><Icon name="arrow-down-up" size={16}/><span class="sr">{en?'Sort':'Urutkan'}</span>
        <select id="git-filter-order" bind:value={order} on:change={()=>page=1}><option value="desc">{en?'Newest':'Terbaru'}</option><option value="asc">{en?'Oldest':'Terlama'}</option></select><Icon name="chevron-down" size={14}/>
      </label>
    {/if}
  </div>
  <div id="git-list" aria-live="polite">
    {#if taskState==='loading'}
      <div class="git-pending" role="status">{en?'Loading…':'Memuat…'}<span class="skeleton"></span></div>
    {:else if taskState==='error'}
      <div class="notice danger od-row-top" role="alert"><Icon name="circle-x" size={18}/><div class="od-fill">{en?'Tasks unavailable.':'Tugas tidak tersedia.'}
        <button class="btn text-link" on:click={retry}>{en?'Retry':'Coba lagi'}</button>
      </div></div>
    {:else if !results.length}
      <div class="empty"><span class="tile-icon neutral"><Icon name={linked.length?'search':issues?'circle-dot':'git-branch'} size={22}/></span>
        <h3 aria-level="2">{linked.length?(en?'No results':'Tidak ada hasil'):(en?'No linked tasks':'Belum ada tugas tertaut')}</h3>
        <p>{linked.length?(en?'Try another filter.':'Coba filter lain.'):(en?'No references recorded for this project.':'Belum ada referensi untuk proyek ini.')}</p>
        {#if linked.length}<button class="btn secondary" data-action="gitClear" on:click={()=>{query=kind='';order='desc';page=1;}}><Icon name="rotate-ccw"/><span>{en?'Clear':'Atur ulang'}</span></button>{/if}
      </div>
    {:else}
      <div class="panel git-table" role="table" aria-label={title} style:--cols={issues?'minmax(0,2.5fr) minmax(90px,.75fr) minmax(116px,1.12fr) minmax(116px,1.25fr) minmax(84px,.72fr) minmax(96px,.9fr)':'minmax(0,2.8fr) minmax(108px,.9fr) 82px minmax(118px,1.25fr) minmax(100px,1fr) 80px'}>
        <div class="git-row git-labels" role="row">{#each headers as label (label)}<div role="columnheader">{label}</div>{/each}</div>
        {#each results.slice((current-1)*12,current*12) as task (task.id)}
          <div class="git-row" role="row">
            <div role="cell" class="git-cell"><span class="git-caption"></span>
              <button type="button" class="git-link od-row g12" data-action={issues?'gitIssue':'gitBranch'} data-value={task.id} on:click={()=>show(task)}>
                <span class="git-symbol tone neutral"><Icon name={issues?'circle-dot':'git-branch'} size={19}/></span>
                <span class="od-field g4"><strong>{issues?task.title:task.external_branch_key}</strong><small>{issues?task.external_issue_key:task.title} · {new Date(task.updated_at).toLocaleString(locale)}</small></span>
              </button>
            </div>
            {#each headers.slice(1) as label,i (label)}
              <div role="cell" class="git-cell"><span class="git-caption">{label}</span>
                {#if i===0}<span class="pill neutral">{unknown}</span>
                {:else if i===1 && issues}<button class="btn text-link" data-action="task" on:click={()=>board(task)}><Icon name="kanban"/><span>{task.lane}</span></button>
                {:else if i===1}{task.external_issue_key||'—'}
                {:else if issues&&i===3}{task.priority}
                {:else if issues&&i===4}<span class="od-row g8 num"><Icon name="list-checks" size={16}/>{Array.isArray(task.acceptance)?task.acceptance.length:'—'}</span>
                {:else}{unknown}{/if}
              </div>
            {/each}
          </div>
        {/each}
      </div>
      {#if pages>1}<div class="od-row center">
        <button class="ib" data-action="gitPage" aria-label={en?'Back':'Kembali'} disabled={current===1} on:click={()=>page=current-1}><Icon name="chevron-left"/></button>
        <span class="num small">{current} / {pages}</span>
        <button class="ib" data-action="gitPage" aria-label={en?'Next':'Berikutnya'} disabled={current===pages} on:click={()=>page=current+1}><Icon name="chevron-right"/></button>
      </div>{/if}
    {/if}
  </div>
</div>
<dialog class="drawer git-drawer" bind:this={drawer} aria-labelledby="tracking-title">
  <div class="dialog-head"><h2 id="tracking-title">{selected?(issues?issue:branch):(en?'Branch rules':'Aturan cabang')}</h2></div>
  <div class="dialog-body"><div class="od-stack g16">
    {#if selected}
      <div class="od-stack g10"><div class="od-cluster"><span class="pill neutral">{unknown}</span></div><h2 class="git-break">{issues?selected.title:selected.external_branch_key}</h2></div>
      <dl><dt>{issue}</dt><dd>{selected.external_issue_key||'—'}</dd><dt>{branch}</dt><dd><code>{selected.external_branch_key||'—'}</code></dd><dt>Kanban</dt><dd>{selected.title} · {selected.lane}</dd></dl>
      <p>{selected.description??''}</p>
      <ul>{#each (Array.isArray(selected.acceptance)?selected.acceptance:[]) as criterion,i (i)}{#if typeof criterion==='string'}<li>{criterion}</li>{/if}{/each}</ul>
    {:else}
      <dl><dt>{en?'Integration target':'Tujuan integrasi'}</dt><dd><code>development</code></dd><dt>{en?'Owner release':'Rilis pemilik'}</dt><dd><code>main</code></dd></dl>
      <div class="notice neutral od-row-top"><Icon name="lock" size={18}/><div class="od-fill">GitHub · {unknown}</div></div>
    {/if}
  </div></div>
  <div class="dialog-foot"><button class="btn secondary" on:click={()=>drawer.close()}>{en?'Close':'Tutup'}</button>
    {#if selected}<button class="btn primary" data-action="task" on:click={()=>{drawer.close();board(selected);}}><Icon name="kanban"/><span>Kanban</span></button>{/if}
  </div>
</dialog>
