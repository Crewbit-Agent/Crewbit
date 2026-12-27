<script lang="ts">
  import Req from './Req.svelte';
  import {onMount,onDestroy,tick} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import {roadmap,canWritePlan,AuthApiError,listRoadmapTasks,type Plan,type Phase,type PlanChange,type Project,type RoadmapTask,type PrdVersion} from './lib/api/auth';

  export let project:Project;
  export let locale:'en'|'id';
  export let versions:PrdVersion[];
  export let tasks:RoadmapTask[];
  export let taskState:string;
  export let agents:string[];
  export let assigned:(rows:RoadmapTask[])=>void;
  export let navigate:(route:string)=>void;
  export let reauth:()=>void;
  let plan:Plan|undefined;
  let busy=false,alive=true,list=false,error='';
  let dialog:HTMLDialogElement;
  let mode:'edit'|'detail'|'publish'|'history'|'tasks'='edit';
  const empty=():Phase=>({id:'',name:'',goal:'',tasks:[],details:{owner:'',requirement:'',criteria:'',start:'',end:'',dep:''}});
  let phase=empty();
  const day=(v:string)=>Date.parse(v+'T00:00:00Z')/86400000;
  $: en=locale==='en';
  $: title=en?'Roadmap':'Peta Jalan';
  $: none=en?'None':'Tidak ada';
  $: unscheduled=en?'Not scheduled':'Belum dijadwalkan';
  $: add=en?'New milestone':'Milestone baru';
  $: edit=en?'Edit milestone':'Edit milestone';
  $: review=en?'Review task plan':'Tinjau rencana tugas';
  $: publish=en?'Approve roadmap':'Setujui peta jalan';
  $: history=en?'Versions':'Versi';
  $: rows=plan?.phases ?? [];
  $: dates=rows.filter(m=>m.details.start);
  $: first=dates.length?Math.min(...dates.map(m=>day(m.details.start))):Math.floor(Date.now()/86400000);
  $: last=dates.length?Math.max(...dates.map(m=>day(m.details.end))):first+27;
  $: weeks=Math.max(4,Math.ceil((last-first+1)/7));
  $: period=weeks>20?Math.ceil(weeks/12):1;
  $: ticks=Math.ceil(weeks/period);
  const short=(n:number,locale:string)=>new Date(n*86400000).toLocaleDateString(locale,{timeZone:'UTC',day:'numeric',month:'short'});
  const full=(n:number,locale:string)=>new Date(n*86400000).toLocaleDateString(locale,{timeZone:'UTC',day:'numeric',month:'short',year:'numeric'});
  const range=(m:Phase,locale:string,unscheduled:string)=>m.details.start?short(day(m.details.start),locale)+' – '+short(day(m.details.end),locale):unscheduled;
  const prd=(id:string|null,versions:PrdVersion[])=>versions.find(v=>v.id===id)?.version_no ?? '—';
  $: pos=rows.findIndex(m=>m.id===phase.id);
  $: modalTitle=mode==='detail'?phase.name:mode==='edit'?(phase.id?edit:add):mode==='history'?history:mode==='tasks'?review:publish;
  $: ready=taskState==='ready' && !!plan?.approved && versions.some(v=>v.id===plan?.approved && v.approved_at!=null) && !busy;
  onDestroy(()=>{alive=false;});
  onMount(()=>{void request();});
  async function request(change?:PlanChange){
    if(busy)return;
    busy=true;error='';
    try{
      const next=await roadmap(project.id,change);
      if(!alive)return;
      plan=next;
      if(change){
        dialog.close();
        if(change.action==='edit'){
          const updated=await listRoadmapTasks(project.id);
          if(alive)assigned(updated);
        }
      }
    }catch(e){
      if(!alive)return;
      if(e instanceof AuthApiError && [401,403].includes(e.status)){reauth();return;}
      error=e instanceof AuthApiError && e.status===409
        ? (en?'Roadmap or PRD changed. Reload before retrying.':'Peta jalan atau PRD berubah. Muat ulang sebelum mencoba lagi.')
        : (en?'Check the roadmap, dates, dependencies and task assignments. Reload to verify the saved state.':'Periksa peta jalan, jadwal, dependensi dan penugasan. Muat ulang untuk memeriksa penyimpanan.');
    }finally{busy=false;}
  }
  async function open(next:typeof mode,m?:Phase){
    if((next==='edit'||next==='publish')&&!canWritePlan()){reauth();return;}
    mode=next;phase=m?structuredClone(m):empty();error='';
    await tick();
    if(alive&&!dialog.open)dialog.showModal();
  }
  function save(){
    if(!plan)return;
    const {start,end}=phase.details;
    if(!!start!==!!end||end<start){
      error=en?'Set both dates in order or leave both blank.':'Isi kedua tanggal secara berurutan atau kosongkan keduanya.';return;
    }
    const seen=new Set([phase.id]);
    let id=phase.details.dep;
    while(id){
      if(seen.has(id)){error=en?'Circular dependency.':'Dependensi membentuk siklus.';return;}
      seen.add(id);id=rows.find(m=>m.id===id)?.details.dep ?? '';
    }
    void request({action:'edit',phase,token:plan.token});
  }
  function move(up:boolean){
    if(!canWritePlan()){reauth();return;}
    if(plan)void request({action:'move',id:phase.id,up,token:plan.token});
  }
</script>
<nav class="sys-breadcrumb od-cluster" aria-label={en?'Breadcrumb':'Jejak navigasi'}>
  <button class="btn text-link" data-action="route" on:click={()=>navigate('projects')}><span>{en?'Projects':'Proyek'}</span></button>
  <Icon name="chevron-right" size={13}/><span>{project.name}</span><Icon name="chevron-right" size={13}/><span aria-current="page">{title}</span>
</nav>
<div class="od-row between wrap studio-head g16">
  <div class="od-cluster g12"><h1 tabindex="-1">{title}</h1>
    {#if plan && rows.length}<span class="version-chip">v{plan.history.length+Number(plan.draft)}</span><span class="pill" class:neutral={plan.draft} class:success={!plan.draft}>{plan.draft?(en?'Draft':'Draf'):(en?'Approved':'Disetujui')}</span>{/if}
  </div>
  <div class="od-cluster g8">
    {#if plan && rows.length}
      <button class="btn secondary" data-action="phaseEdit" disabled={!ready} on:click={()=>open('edit')}><Icon name="plus"/><span>{add}</span></button>
      {#if plan.draft}<button class="btn primary" data-action="publishMap" disabled={!ready} on:click={()=>open('publish')}><Icon name="check"/><span>{publish}</span></button>
      {:else}<button class="btn primary" data-action="taskPlan" on:click={()=>open('tasks')}><Icon name="list-checks"/><span>{review}</span></button>{/if}
    {/if}
  </div>
</div>
{#if error && !dialog?.open}<p role="alert">{error}</p>{/if}
{#if plan?.approved && taskState==='ready' && !versions.some(v=>v.id===plan?.approved)}<p role="alert">{en?'Reload to review the approved PRD.':'Muat ulang untuk meninjau PRD yang disetujui.'}</p>{/if}
{#if taskState==='error'}<p role="alert">{en?'Tasks unavailable':'Tugas tidak tersedia'}</p>{/if}
{#if !plan}
  {#if busy}<p role="status">{en?'Loading…':'Memuat…'}</p>{/if}
{:else if !rows.length}
  <div class="panel studio-placeholder"><div class="empty"><Icon name="route" size={32}/><h3>{en?'No roadmap yet':'Belum ada peta jalan'}</h3>
    {#if plan.approved}
      <p>{en?'Plan milestones based on the approved requirements.':'Susun milestone berdasarkan persyaratan yang disetujui.'}</p>
      <button class="btn primary" data-action="generateMap" disabled={!ready} on:click={()=>open('edit')}><Icon name="route"/><span>{en?'Create roadmap':'Buat peta jalan'}</span></button>
    {:else}
      <p>{en?'Approve a PRD first.':'Setujui PRD terlebih dahulu.'}</p>
      <button class="btn primary" on:click={()=>navigate('prd')}><Icon name="file-text"/><span>{en?'Open PRD':'Buka PRD'}</span></button>
    {/if}
  </div></div>
{:else}
  <div class="od-stack g16">
    {#if !plan.approved || (plan.history.length && plan.history[0]?.prd_id!==plan.approved)}
      <div class="notice warning od-row-top">{en?'Review the approved PRD before publishing.':'Tinjau PRD yang disetujui sebelum publikasi.'}</div>
    {/if}
    <div class="studio-controls"><div class="od-cluster g12">
      <button class="text-link" on:click={()=>navigate('prd')}>PRD v{prd(plan.approved,versions)}<Icon name="arrow-up-right" size={15}/></button>
      <span class="small">{taskState==='ready' && !tasks.length?'0/0':'—'} {en?'verified':'terverifikasi'}</span>
      {#if plan.history.length}<button class="ib" data-action="mapVersions" aria-label={history} on:click={()=>open('history')}><Icon name="history"/></button>{/if}
    </div><div class="segments" role="group" aria-label={en?'View':'Tampilan'}>
      {#each [false,true] as value (value)}
        <button data-action="mapMode" aria-pressed={list===value} on:click={()=>list=value}><Icon name={value?'list':'chart-column'}/><span>{value?(en?'List':'Daftar'):(en?'Timeline':'Linimasa')}</span></button>
      {/each}
    </div></div>
    <section class="panel map-panel">
      <div class="map-summary od-cluster between"><h2 class="section-title">{en?'Milestones':'Milestone'} <span class="count neutral">{rows.length}</span></h2><small class="od-row"><Icon name="calendar-days" size={16}/>{dates.length?full(first,locale)+' – '+full(last,locale):unscheduled}</small></div>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard scrolling of the timeline) -->
      <div class="map-scroll" role="region" aria-label={title} tabindex="0"><div class="map-content" class:table-mode={list} style:--ticks={ticks}>
        <div class="phase-row phase-labels" class:list><span>{en?'Milestone name':'Nama milestone'}</span>
          {#if list}<span>{en?'Planned dates':'Jadwal rencana'}</span><span>{en?'Owner':'Penanggung jawab'}</span>
          {:else}<div class="phase-ticks">{#each Array.from({length:ticks},(_,i)=>i) as i (i)}<span>{short(first+i*7*period,locale)}</span>{/each}</div>{/if}
          <span>{en?'Verified progress':'Progres terverifikasi'}</span><span></span>
        </div>
        {#each rows as m,i (m.id)}
          {@const d=m.details}
          {@const dep=rows.find(r=>r.id===d.dep)}
          {@const blocked=!!dep && !m.tasks.length}
          <div class="phase-row" class:list>
            <button class="phase-name od-row g12" data-action="phase" on:click={()=>open('detail',m)}><span class="phase-index mono">{String(i+1).padStart(2,'0')}</span><span class="od-field od-fill"><strong class="od-truncate">{m.name}</strong><small>{dep?'↳ '+dep.name:(en?'No dependencies':'Tanpa dependensi')}</small></span></button>
            {#if list}<div class="small">{range(m,locale,unscheduled)}</div><span class="od-row">{d.owner||none}</span>
            {:else}<div class="phase-track" style:--days={weeks*7}>
              {#if d.start}<button class="phase-bar" class:warning={blocked} class:info={!!m.tasks.length} class:planned={!blocked&&!m.tasks.length} style:grid-column={day(d.start)-first+1+'/span '+(day(d.end)-day(d.start)+1)} title={m.name+' · '+range(m,locale,unscheduled)} aria-label={m.name+' · '+range(m,locale,unscheduled)} on:click={()=>open('detail',m)}><span class="od-truncate">{range(m,locale,unscheduled)}</span></button>
              {:else}<button class="small" style="grid-column:1/-1" on:click={()=>open('detail',m)}>{unscheduled}</button>{/if}
            </div>{/if}
            <div class="phase-state od-stack g8"><span class="pill" class:warning={blocked} class:neutral={!blocked}>{blocked?(en?'Blocked':'Terhambat'):m.tasks.length?(en?'Assigned':'Ditugaskan'):(en?'Planned':'Direncanakan')}</span><span class="meta">{m.tasks.length?'—':(en?'No linked tasks':'Belum ada tugas tertaut')}</span></div>
            <div class="od-row g4"><button class="ib compact" data-action="phaseEdit" disabled={!ready} aria-label={edit} on:click={()=>open('edit',m)}><Icon name="pencil" size={16}/></button><button class="ib compact" aria-label={m.name} on:click={()=>open('detail',m)}><Icon name="chevron-right"/></button></div>
          </div>
        {/each}
      </div></div>
    </section>
    <div class="od-cluster between"><small>{en?'Planned dates':'Jadwal rencana'}</small><button class="btn text-link" on:click={()=>navigate('kanban')}><Icon name="arrow-up-right"/><span>{en?'Open board':'Buka papan'}</span></button></div>
  </div>
{/if}
<dialog bind:this={dialog} class:wide={mode==='edit'} class:full-mobile={mode==='edit'} class:drawer={mode==='detail'} aria-labelledby="map-title" on:cancel={event=>{if(busy)event.preventDefault();}}>
  <div class="dialog-head"><h2 id="map-title">{modalTitle}</h2><DialogClose {en} disabled={busy} /></div>
  <div class="dialog-body">
    {#if error}<p role="alert">{error}</p>{/if}
    {#if mode==='edit'}
      <form inert={busy} id="phase-form" class="od-stack g12" on:submit|preventDefault={save}>
        <div class="od-field field"><label for="field-name">{en?'Milestone name':'Nama milestone'}<Req {en}/></label><input id="field-name" maxlength="100" required bind:value={phase.name}/></div>
        <div class="od-field field"><label for="field-goal">{en?'Goal':'Tujuan'}<Req {en}/></label><textarea id="field-goal" rows="2" required bind:value={phase.goal}></textarea></div>
        <div class="od-grid two g12">
          <div class="od-field field"><label for="field-start">{en?'Planned start':'Rencana mulai'}</label><input id="field-start" type="date" min="2020-01-01" max="2045-12-31" bind:value={phase.details.start}/></div>
          <div class="od-field field"><label for="field-end">{en?'Planned finish':'Rencana selesai'}</label><input id="field-end" type="date" min="2020-01-01" max="2045-12-31" bind:value={phase.details.end}/></div>
          <div class="od-field field"><label for="field-owner">{en?'Owner':'Penanggung jawab'}</label><select id="field-owner" bind:value={phase.details.owner}><option value="">{none}</option>{#each [...new Set([...agents,phase.details.owner].filter(Boolean))] as agent (agent)}<option value={agent}>{agent}</option>{/each}</select></div>
          <div class="od-field field"><label for="field-dep">{en?'Predecessor':'Prasyarat'}</label><select id="field-dep" bind:value={phase.details.dep}><option value="">{none}</option>{#each rows.filter(r=>r.id!==phase.id) as r (r.id)}<option value={r.id}>{r.name}</option>{/each}</select></div>
        </div>
        <div class="od-field field"><label for="field-req">{en?'Requirement':'Persyaratan'}<Req {en}/></label><input id="field-req" required bind:value={phase.details.requirement}/></div>
        <div class="od-field field"><label for="field-criteria">{en?'Acceptance criteria':'Kriteria penerimaan'}<Req {en}/></label><textarea id="field-criteria" rows="2" required bind:value={phase.details.criteria}></textarea></div>
        <details><summary>{en?'Assigned tasks':'Tugas terkait'}</summary><div class="od-stack g8">
          {#each tasks as task (task.id)}<label><input type="checkbox" value={task.id} bind:group={phase.tasks}/>#{task.id} · {task.title}</label>{:else}{en?'No tasks':'Belum ada tugas'}{/each}
        </div></details>
        <div class="notice neutral od-row-top"><Icon name="info"/><div class="od-fill">{en?'Saving updates Kanban assignments immediately.':'Penyimpanan langsung memperbarui penugasan Kanban.'}</div></div>
      </form>
    {:else if mode==='detail'}
      <div class="od-stack g16"><small>{range(phase,locale,unscheduled)}</small><p>{phase.goal}</p><dl>
        <dt>{en?'Owner':'Penanggung jawab'}</dt><dd>{phase.details.owner||none}</dd>
        <dt>{en?'Requirement':'Persyaratan'}</dt><dd>{phase.details.requirement}</dd>
        <dt>{en?'Acceptance criteria':'Kriteria penerimaan'}</dt><dd>{phase.details.criteria}</dd>
        <dt>{en?'Predecessor':'Prasyarat'}</dt><dd>{rows.find(r=>r.id===phase.details.dep)?.name||none}</dd>
      </dl><h3>{en?'Assigned tasks':'Tugas terkait'} · {phase.tasks.length}</h3>
      {#each tasks.filter(t=>phase.tasks.includes(t.id)) as t (t.id)}<div class="od-row between wrap"><button class="text-link" on:click={()=>navigate('kanban')}>{t.title}</button><span class="pill neutral">{t.status}</span></div>{/each}</div>
    {:else if mode==='history'}
      {#each plan?.history??[] as h (h.version)}<details><summary>v{h.version} · PRD v{prd(h.prd_id,versions)}</summary>
        {#each h.phases as m (m.id)}<div class="od-stack g8"><strong>{m.name}</strong><small>{range(m,locale,unscheduled)} · {m.details.owner||none}</small><p>{m.goal}</p><p>{m.details.requirement} · {m.details.criteria}</p><small>{m.tasks.join(', ')}</small></div>{/each}
      </details>{/each}
    {:else}
      <div class="od-stack g16"><h3>PRD v{prd(plan?.approved??null,versions)}</h3>
        {#each rows as m (m.id)}<div class="od-stack g8"><strong>{m.name}</strong><small>{range(m,locale,unscheduled)} · {m.details.owner||none}</small><p>{m.goal}</p><p>{m.details.requirement} · {m.details.criteria}</p>
          {#each tasks.filter(t=>m.tasks.includes(t.id)) as t (t.id)}<span>{t.title}</span>{/each}
        </div>{/each}
        {#if mode==='tasks'}<h3>{en?'Unassigned tasks':'Tugas tanpa milestone'}</h3>{#each tasks.filter(t=>!t.milestone_id) as t (t.id)}<span>{t.title}</span>{:else}{none}{/each}{/if}
      </div>
    {/if}
  </div>
  <div class="dialog-foot">
    {#if mode==='detail'}
      <button class="ib" disabled={!ready||pos<=0} aria-label={en?'Move up':'Naik'} on:click={()=>move(true)}><Icon name="arrow-up"/></button>
      <button class="ib" disabled={!ready||pos>=rows.length-1} aria-label={en?'Move down':'Turun'} on:click={()=>move(false)}><Icon name="arrow-down"/></button>
      <button class="btn secondary" disabled={!ready} on:click={()=>open('edit',phase)}><Icon name="pencil"/><span>{edit}</span></button>
      <button class="btn primary" on:click={()=>open('tasks')}><Icon name="list-checks"/><span>{review}</span></button>
    {:else}
      <button class="btn secondary" disabled={busy} on:click={()=>dialog.close()}><span>{en?'Close':'Tutup'}</span></button>
      {#if mode==='edit'}<button class="btn primary" form="phase-form" type="submit" disabled={!ready}><span>{en?'Save':'Simpan'}</span></button>
      {:else if mode==='publish'}<button class="btn primary" disabled={!ready} on:click={()=>plan&&request({action:'publish',token:plan.token})}><span>{publish}</span></button>
      {:else if mode==='tasks'}<button class="btn primary" on:click={()=>navigate('kanban')}><span>Kanban</span></button>{/if}
    {/if}
  </div>
</dialog>
