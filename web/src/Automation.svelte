<script lang="ts">
  import {onMount} from 'svelte';
  import Icon from './Icon.svelte';
  import {AuthApiError,automationList,automationVersions,saveAutomation,hasSessionToken,
    type AutomationKind,type AutomationSummary,type AutomationRevision,type AgentRegistry,type Project} from './lib/api/auth';
  export let kind:AutomationKind;
  export let locale:'en'|'id';
  export let registry:AgentRegistry|undefined;
  export let projects:Project[];
  export let reauth:()=>void;
  const categories={
    agents:['custom'],
    skills:['planning','design','engineering','data','quality','security','operations','knowledge','writing'],
    workflows:['delivery','planning','quality','recovery','knowledge','release','maintenance']
  };
  const states=['idle','running','waiting','stalled','recovering','offline','failed'];
  const tones=['neutral','info','planned','warning','info','neutral','danger'];
  const statusLabel=(key:string,english:boolean)=>english?key.charAt(0).toUpperCase()+key.slice(1):labels[key];
  const icons=['circle','loader-circle','hourglass','triangle-alert','refresh-ccw','wifi-off','octagon-x'];
  const labels:Record<string,string>={custom:'Kustom',planning:'Perencanaan',design:'Desain',engineering:'Rekayasa',quality:'Kualitas',security:'Keamanan',operations:'Operasi',knowledge:'Pengetahuan',writing:'Penulisan',delivery:'Pengiriman',recovery:'Pemulihan',release:'Rilis',maintenance:'Pemeliharaan',idle:'Siaga',running:'Berjalan',waiting:'Menunggu',stalled:'Tersendat',recovering:'Memulihkan',offline:'Luring',failed:'Gagal'};
  let view='cards';
  $: activeProjects=projects.filter(p=>p.archived_at==null&&p.status!=='archived');
  $: views=[['cards','layout-grid',en?'Cards':'Kartu'],['list','list',en?'List':'Daftar']] as const;
  $: unassigned=en?'Unassigned':'Belum ditugaskan';
  let rows:AutomationSummary[]=[],versions:AutomationRevision[]=[];
  let base:AutomationSummary|undefined;
  let query='',filter='',sort='recent',state='',name='',category='',content='',error='';
  let busy=false,loading=true,editing=false;
  let dialog:HTMLDialogElement;
  $: en=locale==='en';
  $: agent=kind==='agents';
  $: skill=kind==='skills';
  $: prefix=agent?'ag':skill?'sk':'wf';
  $: heading=agent?(en?'Agents':'Agen'):skill?(en?'Skills':'Keahlian'):(en?'Workflows':'Alur Kerja');
  $: add=agent?(en?'Create agent':'Buat agent'):skill?(en?'New skill':'Skill baru'):(en?'New workflow':'Alur kerja baru');
  $: draft=en?'Draft':'Draf';
  $: search=(en?'Search ':'Cari ')+heading.toLowerCase();
  $: columns=[heading,'Status',...(agent?[en?'Current task':'Tugas saat ini','Runtime',en?'Success rate':'Tingkat sukses']:skill?[en?'Scope':'Lingkup',en?'Source':'Sumber',en?'Runs':'Eksekusi']:[en?'Trigger':'Pemicu',en?'Steps':'Langkah',en?'Last run':'Eksekusi terakhir'])];
  $: visible=rows.filter(r=>(!state||state==='draft')&&(!filter||r.category===filter)&&
    (r.name+' '+r.category).toLowerCase().includes(query.trim().toLowerCase()))
    .sort((a,b)=>sort==='name'?a.name.localeCompare(b.name):b.updated_at-a.updated_at);
  function reset(){query='';state='';filter='';sort='recent';}
  function fail(e:unknown){
    error=e instanceof AuthApiError&&e.status===409?(en?'Draft changed. Reopen before editing.':'Draf berubah. Buka kembali sebelum menyunting.'):(en?'Request failed':'Permintaan gagal');
  }
  async function load(){
    loading=true;error='';
    try{rows=await automationList(kind);}catch(e){fail(e);}finally{loading=false;}
  }
  onMount(()=>{void load();});
  async function open(item?:AutomationSummary){
    if(!item&&!hasSessionToken()){reauth();return;}
    busy=true;error='';
    try{
      versions=item?await automationVersions(kind,item.id):[];
      if(item&&versions[0]?.revision!==item.row_version){await load();return;}
      base=item;editing=!item;
      name=item?.name??'';category=item?.category??categories[kind][0]!;
      content=versions[0]?.content??'';
      dialog.showModal();
    }catch(e){fail(e);}finally{busy=false;}
  }
  async function submit(){
    if(busy)return;
    busy=true;error='';
    try{
      await saveAutomation(kind,{name,category,content},base);
      dialog.close();reset();await load();
    }catch(e){fail(e);}finally{busy=false;}
  }
</script>
<div class="k-library aw-page">
  <div class="page-heading od-cluster between g12"><div class="od-row g12"><h1 tabindex="-1">{heading}</h1><span class="count neutral k-total">{rows.length}</span></div>
    <div class="od-cluster g8">
      {#if skill}<button class="btn secondary" data-action="skImport" disabled><Icon name="upload"/><span>{en?'Import':'Impor'}</span></button>{/if}
      <button class="btn primary" data-action={prefix+'New'} disabled={busy||loading} on:click={()=>open()}><Icon name="plus"/><span>{add}</span></button>
    </div>
  </div>
  {#if agent}
    <div class="aw-status-strip" role="group" aria-label="Status">
      <button type="button" class="aw-stat-chip" class:on={!state} data-action="agStatusFilter" aria-pressed={!state} on:click={()=>state=''}><span>{en?'All':'Semua'}</span><b class="num">{rows.length}</b></button>
      {#each states as key,i (key)}
        <button type="button" class="aw-stat-chip" class:on={state===key} data-action="agStatusFilter" data-value={key} aria-pressed={state===key} on:click={()=>state=state===key?'':key}><Icon name={icons[i]!} size={15} tone={'tone '+tones[i]}/><span>{statusLabel(key,en)}</span><b class="num">0</b></button>
      {/each}
    </div>
    {#if activeProjects.length}
      <section class="panel aw-team">
        <div class="od-row between wrap g8">
          <div class="od-field g4">
            <h3 aria-level="2">{en?'Team composition':'Komposisi tim'}</h3>
            <small>{en?'Only enabled profiles count toward each active project’s team. Draft profiles cannot be assigned or provide capacity.':'Hanya profil aktif yang dihitung dalam tim setiap proyek aktif. Profil draf belum dapat ditugaskan atau menyediakan kapasitas.'}</small>
          </div>
          <span class="pill neutral"><Icon name="users" size={14}/>{loading||error?'—':0} {en?'enabled':'aktif'}</span>
        </div>
        <div class="aw-team-grid">{#each activeProjects as p (p.id)}
          <div class="aw-team-row">
            <span class="aw-team-name"><Icon name={p.status==='planned'?'folder-closed':'folder'} size={15}/>
              <span class="od-field g4"><strong class="od-truncate">{p.name}</strong><small>{loading||error?'—':0} {heading.toLowerCase()} · {loading||error?'—':0} {en?'slots':'slot'}</small></span>
            </span>
            <span class="aw-team-avatars"><small>{loading||error?'—':unassigned}</small></span>
          </div>
        {/each}</div>
      </section>
    {/if}
  {/if}
  <div class="toolbar k-toolbar od-cluster">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{search}</span><input type="search" id={prefix+'-query'} placeholder={search} autocomplete="off" maxlength="50" bind:value={query}/></label>
    {#if !agent}
      <label class="drop"><Icon name="layers" size={16}/><span class="sr">{en?'Category':'Kategori'}</span><select id={prefix+'-category'} bind:value={filter}><option value="">{en?'All categories':'Semua kategori'}</option>{#each categories[kind] as c (c)}<option value={c}>{en?c:labels[c]??c}</option>{/each}</select><Icon name="chevron-down" size={14}/></label>
    {/if}
    <label class="drop"><Icon name="circle-dot" size={16}/><span class="sr">Status</span><select id={prefix+(agent?'-status':'-state')} bind:value={state}><option value="">{en?'All statuses':'Semua status'}</option><option value="draft">{draft}</option>{#if agent}{#each states as k (k)}<option value={k}>{statusLabel(k,en)}</option>{/each}{/if}</select><Icon name="chevron-down" size={14}/></label>
    <label class="drop"><Icon name={kind==='workflows'?'zap':'folder'} size={16}/><span class="sr">{en?'Scope':'Lingkup'}</span><select disabled id={agent?'ag-project':skill?'sk-scope':'wf-trigger'}><option>{agent?(en?'All projects':'Semua proyek'):skill?'Global':'Manual'}</option></select><Icon name="chevron-down" size={14}/></label>
    <span class="od-fill"></span>
    <label class="drop"><Icon name="arrow-down-up" size={16}/><span class="sr">{en?'Sort':'Urutkan'}</span><select id={prefix+'-sort'} bind:value={sort}><option value="recent">{en?'Recent':'Terbaru'}</option><option value="name">A–Z</option></select><Icon name="chevron-down" size={14}/></label>
    {#if agent}
      <div class="segments icons-only" role="group" aria-label={en?'View':'Tampilan'}>
        {#each views as [key,icon,label] (key)}
          <button type="button" data-action="agView" data-value={key} aria-label={label} title={label} aria-pressed={view===key} on:click={()=>view=key}><Icon name={icon} size={17}/></button>
        {/each}
      </div>
    {/if}
  </div>
  <div id={prefix+'-results'} aria-live="polite">
    {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if error}<p role="alert">{error}<button class="btn secondary" on:click={load}>{en?'Retry':'Coba lagi'}</button></p>
    {:else if !visible.length}
      <section class="panel"><div class="empty"><span class="tile-icon neutral"><Icon name={agent?'bot':skill?'sparkles':'workflow'} size={22}/></span>
        <h3 aria-level="2">{agent?(en?'No agents match these filters':'Tidak ada agent yang cocok'):skill&&!rows.length?(en?'No skills yet':'Belum ada skill'):(en?'No results':'Tidak ada hasil')}</h3>
        <p>{agent?(en?'Clear the filters or create a new profile.':'Hapus filter atau buat profil baru.'):(en?'Clear the filters or create a draft.':'Hapus filter atau buat draf.')}</p>
        <button class="btn secondary" data-action={prefix+'Reset'} on:click={reset}><Icon name="rotate-ccw"/><span>{en?'Clear filters':'Hapus filter'}</span></button>
      </div></section>
    {:else if agent&&view==='cards'}
      <div class="aw-grid">
        {#each visible as r (r.id)}
          <article class="panel aw-card aw-off">
            <button type="button" class="aw-card-main" data-action="agOpen" data-value={r.id} disabled={busy} on:click={()=>open(r)}>
              <span class="aw-card-top">
                <span class="aw-avatar"><Icon name="bot"/></span>
                <span class="od-field od-fill g4"><strong class="od-truncate">{r.name}</strong><small>{en?r.category:labels[r.category]??r.category} · v{r.row_version}</small></span>
                <span class="pill planned"><Icon name="pencil" size={14}/>{draft}</span>
              </span>
              <span class="aw-current aw-quiet od-row g8"><Icon name="minus" size={15}/><small>{en?'No current task':'Tidak ada tugas saat ini'}</small></span>
              <span class="aw-tags"><span class="aw-tag aw-more">{en?'No skills assigned':'Belum ada skill'}</span></span>
              <span class="aw-card-meta">
                <span class="od-row g4"><Icon name="cpu" size={14}/><span class="od-truncate">Model —</span></span>
                <span class="aw-meta-sep"></span><span class="od-row g4"><Icon name="server" size={14}/><span>Adapter —</span></span>
                <span class="aw-fill"></span><span class="num">—</span>
              </span>
            </button>
            <div class="aw-card-foot">
              <span class="small od-row g8"><Icon name="folder" size={14}/><span class="od-truncate">{unassigned}</span></span>
              <span class="aw-fill"></span><span class="pill neutral"><Icon name="circle-pause" size={14}/>{en?'Disabled':'Nonaktif'}</span>
              <button type="button" class="btn secondary compact" data-action="agQuick" disabled><Icon name="circle-play" size={15}/><span>{en?'Enable':'Aktifkan'}</span></button>
            </div>
          </article>
        {/each}
      </div>
    {:else}
      <div class="panel aw-table {agent?'':prefix+'-table'}" role="table" aria-label={heading}>
        <div class="aw-row aw-labels" role="row">{#each columns as col (col)}<span role="columnheader">{col}</span>{/each}<span role="columnheader"><span class="sr">{en?'Actions':'Aksi'}</span></span></div>
        {#each visible as r (r.id)}
          <div class="aw-row" role="row"><div role="cell"><button type="button" class="aw-agent-link" data-action={prefix+'Open'} data-value={r.id} disabled={busy} on:click={()=>open(r)}>
            <span class={agent?'aw-avatar sm':'tile-icon neutral'}><Icon name={agent?'bot':skill?'sparkles':'workflow'} size={17}/></span><span class="od-field g4"><strong>{r.name}</strong><small>{en?r.category:labels[r.category]??r.category} · v{r.row_version}</small></span>
          </button></div><span role="cell"><span class="pill planned"><Icon name="pencil" size={14}/>{draft}</span></span>
          <span role="cell" class="od-field g4"><strong class="od-truncate">{agent?'—':skill?'Global':'Manual'}</strong></span>
          <span role="cell" class="od-field g4">{agent?'—':skill?'Manual':r.steps}</span>
          <span role="cell" class="num">{agent?'—':skill?'0':en?'Never run':'Belum dijalankan'}</span>
          <span role="cell" class="aw-row-actions">{#if !skill}<button class="btn secondary compact" data-action={agent?'agQuick':'wfRunNow'} disabled><Icon name="play" size={15}/><span>{en?'Run':'Jalankan'}</span></button>{/if}</span></div>
        {/each}
      </div>
    {/if}
  </div>
</div>
<dialog class="wide full-mobile" bind:this={dialog} aria-labelledby="automation-title" on:cancel={e=>{if(busy)e.preventDefault();}}>
  <div class="dialog-head"><h2 id="automation-title">{base?.name??add}</h2></div>
  <form on:submit|preventDefault={submit}>
    <div class="dialog-body"><div class="od-stack g16">
      <p>{en?'Local draft only. Execution is unavailable.':'Hanya draf lokal. Eksekusi tidak tersedia.'}</p>
      {#if error}<p role="alert">{error}</p>{/if}
      {#if editing}
        <label class="od-field field">{en?'Name':'Nama'}<input required maxlength="100" id="field-name" bind:value={name} disabled={busy}/></label>
        {#if !agent}<label class="od-field field">{en?'Category':'Kategori'}<select id="field-category" bind:value={category} disabled={busy}>{#each categories[kind] as k (k)}<option value={k}>{en?k:labels[k]??k}</option>{/each}</select></label>{/if}
        <label class="od-field field">{agent?(en?'Instructions':'Instruksi'):skill?'SKILL.md':en?'Steps (one per line, up to 32, 200 characters each)':'Langkah (satu per baris, maksimal 32, masing-masing 200 karakter)'}
          <textarea required rows="10" maxlength="30000" id="field-content" bind:value={content} disabled={busy}></textarea>
        </label>
      {:else}
        {#each versions as v,i (v.revision)}<details open={i===0}><summary>v{v.revision} · {v.name} · {new Date(v.created_at).toLocaleString(locale)}</summary><pre>{v.content}</pre></details>{/each}
      {/if}
      {#if agent&&registry}
        {#each registry.supported as adapter (adapter.kind)}<details><summary>{adapter.kind} · {adapter.health}</summary><p>{adapter.capabilities.join(', ')}</p></details>{/each}
      {/if}
    </div></div>
    <div class="dialog-foot">
      <button type="button" class="btn secondary" disabled={busy} on:click={()=>dialog.close()}>{en?'Close':'Tutup'}</button>
      {#if editing}<button class="btn primary" disabled={busy||!name.trim()||!content.trim()}>{en?'Save draft':'Simpan draf'}</button>
      {:else}<button type="button" class="btn primary" data-action={prefix+'Edit'} on:click={()=>{if(!hasSessionToken())reauth();else editing=true;}}>{en?'Edit':'Sunting'}</button>{/if}
    </div>
  </form>
</dialog>
