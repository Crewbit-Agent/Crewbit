<script lang="ts">
  import Req from './Req.svelte';
  import {onMount} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import PrdMarkdown from './PrdMarkdown.svelte';
  import {AuthApiError,hasSessionToken,listTemplates,projectHistory,templateVersions,pinTemplate,saveTemplate,
    type TemplateItem,type TemplateVersion,type ArchiveSummary} from './lib/api/auth';
  export let locale:'en'|'id';
  export let archive:boolean;
  export let navigate:(key:string)=>void;
  export let reauth:()=>void;
  const kinds:Record<string,[string,string,string]>={
    architecture:['Architecture','Arsitektur','network'],database:['Database schema','Skema basis data','database'],
    ci:['CI/CD','CI/CD','workflow'],code:['Code pattern','Pola kode','code-xml'],security:['Security pattern','Pola keamanan','shield-check']
  };
  let items:TemplateItem[]=[],projects:ArchiveSummary[]=[],versions:TemplateVersion[]=[];
  let active:TemplateItem|undefined,selected:ArchiveSummary|undefined;
  let modal:HTMLDialogElement;
  let title='',body='',category='architecture',filter='',query='',sort='recent',error='';
  let page=1,onlyPin=false,loading=true,busy=false,editing=false;
  $: en=locale==='en';
  $: heading=archive?(en?'Project History':'Riwayat Proyek'):(en?'Template Library':'Pustaka Template');
  $: create=en?'Create template':'Buat template';
  let mode:'cards'|'list'='cards';
  $: search=archive?(en?'Search project history':'Cari riwayat proyek'):(en?'Search templates':'Cari template');
  function clearFilters(){
    query=filter='';
    onlyPin=false;
    page=1;
    document.getElementById('library-query')?.focus();
  }
  $: close=en?'Close':'Tutup';
  $: edit=en?'Edit':'Sunting';
  $: q=query.trim().toLowerCase();
  $: templates=items.filter(a=>(!filter||a.category===filter)&&(!onlyPin||a.pinned)&&a.title.toLowerCase().includes(q))
    .sort((a,b)=>sort==='az'?a.title.localeCompare(b.title):b.updated_at-a.updated_at);
  $: histories=projects.filter(a=>(!filter||a.archived===(filter==='archived'))&&[a.name,a.repo,a.description].join(' ').toLowerCase().includes(q))
    .sort((a,b)=>sort==='az'?a.name.localeCompare(b.name):b.updated_at-a.updated_at);
  $: max=Math.ceil(archive?histories.length/10:templates.length/12);
  $: n=Math.max(1,Math.min(page,max));
  function counts(a:ArchiveSummary){return [a.prd,a.prototype,a.roadmap,a.revisions,a.releases,a.lessons];}
  function failure(e:unknown){
    error=e instanceof AuthApiError&&e.status===409?(en?'Changed elsewhere. Reload before saving.':'Data berubah. Muat ulang sebelum menyimpan.'):(en?'Request failed':'Permintaan gagal');
  }
  async function load(){
    loading=true;error='';
    try{if(archive)projects=await projectHistory();else items=await listTemplates();}
    catch(e){failure(e);}finally{loading=false;}
  }
  onMount(()=>{void load();});
  function start(item?:TemplateItem){
    if(!hasSessionToken()){reauth();return;}
    error='';active=item;editing=true;
    title=item?.title??'';category=item?.category??'architecture';body=item?versions[0]!.markdown:'';
    modal.showModal();
  }
  async function inspect(item:TemplateItem){
    busy=true;error='';
    try{
      versions=await templateVersions(item.id);
      if(versions[0]?.version_no!==item.version_no){await load();return;}
      active=item;editing=false;modal.showModal();
    }catch(e){failure(e);}finally{busy=false;}
  }
  async function write(pin?:TemplateItem){
    if(!hasSessionToken()){reauth();return;}
    busy=true;error='';
    try{
      if(pin)await pinTemplate(pin);
      else {await saveTemplate(title,category,body,active);modal.close();page=1;}
      await load();
    }catch(e){failure(e);}finally{busy=false;}
  }
</script>
<div class="k-library">
  <div class="page-heading od-cluster between g12"><div class="od-row g12"><h1 tabindex="-1">{heading}</h1><span class="count neutral k-total">{archive?projects.length:items.length}</span></div>
    <div class="od-cluster g8">
      {#if archive}<button class="btn secondary" data-action="route" data-value="projects" on:click={()=>navigate('projects')}><Icon name="folder"/><span>{en?'Projects':'Proyek'}</span></button>
      {:else}<button class="btn primary" data-action="kCreate" disabled={busy||loading} on:click={()=>start()}><Icon name="plus"/><span>{create}</span></button>{/if}
    </div>
  </div>
  <div class="toolbar k-toolbar od-cluster">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{search}</span><input id="library-query" type="search" placeholder={search} maxlength="50" autocomplete="off" bind:value={query} on:input={()=>page=1}/></label>
    <label class="drop"><Icon name={archive?'circle-dot':'layers'} size={16}/><span class="sr">{archive?'Status':en?'Category':'Kategori'}</span>
      <select id={archive?'kl-state':'kl-kind'} bind:value={filter} on:change={()=>page=1}>
        <option value="">{archive?'Status':en?'All categories':'Semua kategori'}</option>
        {#if archive}<option value="complete">{en?'Completed':'Selesai'}</option><option value="archived">{en?'Archived':'Diarsipkan'}</option>
        {:else}{#each Object.entries(kinds) as [key,label] (key)}<option value={key}>{label[en?0:1]}</option>{/each}{/if}
      </select><Icon name="chevron-down" size={14}/>
    </label>
    {#if !archive}
      <label class="drop"><Icon name="circle-dot" size={16}/><span class="sr">{en?'All statuses':'Semua status'}</span><select disabled id="kl-status" aria-label={en?'All statuses':'Semua status'}><option value="">{en?'All statuses':'Semua status'}</option><option value="validated">{en?'Validated':'Tervalidasi'}</option><option value="draft">{en?'Draft':'Draf'}</option><option value="deprecated">{en?'Deprecated':'Tidak digunakan lagi'}</option></select><Icon name="chevron-down" size={14}/></label>
      <button class="btn secondary" disabled data-action="kFilters"><Icon name="sliders-horizontal"/><span>{en?'Filters':'Filter'}</span></button>
      <button class="ib k-icon-control" data-action="kPins" aria-label={en?'Pinned':'Disematkan'} aria-pressed={onlyPin} on:click={()=>{onlyPin=!onlyPin;page=1;}}><Icon name="star" size={18}/></button>
    {/if}
    <span class="od-fill"></span>
    <label class="drop"><Icon name="arrow-down-up" size={16}/><span class="sr">{en?'Sort':'Urutkan'}</span><select id="kl-sort" bind:value={sort} on:change={()=>page=1}><option value="recent">{en?'Recently updated':'Baru diperbarui'}</option><option value="az">{en?'Name A–Z':'Nama A–Z'}</option></select><Icon name="chevron-down" size={14}/></label>
    {#if !archive}
      <div class="segments icons-only" role="group" aria-label={en?'View':'Tampilan'}>
        {#each (['cards','list'] as const) as value (value)}
          {@const label=value==='cards'?(en?'Cards':'Kartu'):(en?'List':'Daftar')}
          <button type="button" data-action="kView" data-value={value} title={label} aria-label={label} aria-pressed={mode===value} on:click={()=>mode=value}><Icon name={value==='cards'?'layout-grid':'list'}/></button>
        {/each}
      </div>
    {/if}
  </div>
  <div id="k-results" aria-live="polite">
    {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if error}<p role="alert">{error}<button class="btn secondary" on:click={load}>{en?'Retry':'Coba lagi'}</button></p>
    {:else if archive&&!projects.length}
      <div class="empty"><span class="tile-icon neutral"><Icon name="inbox" size={22}/></span><h3 aria-level="2">{en?'No completed or archived projects':'Belum ada proyek selesai atau diarsipkan'}</h3><p>{en?'Completed work appears here once every active task is verified.':'Pekerjaan muncul di sini setelah semua tugas aktif terverifikasi.'}</p><button class="btn secondary" data-action="route" data-value="projects" on:click={()=>navigate('projects')}><Icon name="folder"/><span>{en?'Projects':'Proyek'}</span></button></div>
    {:else if !max}
      <div class="empty">
        <span class="tile-icon neutral"><Icon name="search" size={22}/></span>
        <h3 aria-level="2">{en?'No results':'Tidak ada hasil'}</h3>
        <p>{en?'Choose a different search term or clear the filters.':'Coba kata lain atau hapus filter.'}</p>
        <button class="btn quiet compact" data-action="kReset" on:click={clearFilters}><Icon name="rotate-ccw"/><span>{en?'Clear filters':'Hapus filter'}</span></button>
      </div>
    {:else if archive}
      <div class="k-history">{#each histories.slice((n-1)*10,n*10) as h (h.id)}
        {@const coverage=counts(h).filter(Boolean).length}
        <section class="panel k-worklog">
          <button type="button" class="k-hname" data-action="kArchive" on:click={()=>{selected=h;modal.showModal();}}><span class="tile-icon {h.archived?'neutral':'mint'}"><Icon name={h.archived?'archive':'folder-git-2'} size={21}/></span><span class="od-field od-fill"><strong class="od-truncate">{h.name}</strong><code class="od-truncate">{h.repo??'—'}</code><small class="od-clamp-2">{h.description??''}</small></span></button>
          <div class="od-stack g8"><div class="od-row between"><small>{en?'Artifact coverage':'Cakupan artefak'}</small><strong>{coverage}/6</strong></div><progress value={coverage} max="6" aria-label={en?'Artifacts':'Artefak'}></progress><div class="od-cluster g8 small"><span>{h.completed}/{h.total} {en?'tasks':'tugas'}</span></div></div>
          <div class="k-hstate od-stack g8"><span class="pill {h.archived?'neutral':'mint'}">{h.archived?(en?'Archived':'Diarsipkan'):(en?'Completed':'Selesai')}</span><small>{new Date(h.updated_at).toLocaleDateString(locale)}</small></div>
          <div class="k-hactions od-stack g8"><button class="btn secondary" data-action="kArchive" on:click={()=>{selected=h;modal.showModal();}}><Icon name="folder-open"/><span>{en?'View artifacts':'Lihat artefak'}</span></button><button class="btn text-link" disabled><Icon name="book-open"/><span>{en?'Retrospective':'Retrospektif'}</span></button></div>
        </section>
      {/each}</div>
    {:else}
      <div class="k-grid k-mode-{mode}">{#each templates.slice((n-1)*12,n*12) as a (a.id)}
        {@const kind=kinds[a.category]!}
        <article class="panel k-card"><button class="k-card-main" type="button" data-action="kInspect" disabled={busy} on:click={()=>inspect(a)}><span class="tile-icon mint"><Icon name={kind[2]} size={20}/></span><span class="k-card-copy"><span class="k-card-kind od-row g4"><Icon name={kind[2]} size={15}/>{kind[en?0:1]}<i></i><span>v{a.version_no}</span></span><strong class="od-clamp-2">{a.title}</strong><span class="k-card-meta od-row between"><span class="od-row g4 small"><Icon name="folder" size={14}/><span class="od-truncate">Crewbit</span></span><span class="pill neutral">{en?'Draft':'Draf'}</span></span></span><span class="k-list-date small">{new Date(a.updated_at).toLocaleDateString(locale)}</span></button><button class="ib k-star" data-action="kPin" disabled={busy} aria-pressed={a.pinned} aria-label={(en?'Pin':'Sematkan')+' · '+a.title} on:click={()=>write(a)}><Icon name="star" size={18}/></button></article>
      {/each}</div>
    {/if}
    {#if max>1}<div class="pagination"><button class="ib" aria-label={en?'Previous':'Sebelumnya'} disabled={n<=1} on:click={()=>page=n-1}><Icon name="chevron-left"/></button><span>{n}/{max}</span><button class="ib" aria-label={en?'Next':'Berikutnya'} disabled={n>=max} on:click={()=>page=n+1}><Icon name="chevron-right"/></button></div>{/if}
  </div>
</div>
<dialog class="wide full-mobile k-modal" bind:this={modal} aria-labelledby="catalog-title" on:cancel={e=>{if(busy)e.preventDefault();}}>
  <div class="dialog-head"><h2 id="catalog-title">{archive?selected?.name:editing?(active?edit:create):active?.title}</h2><DialogClose {en} disabled={busy} /></div>
  {#if editing}
    <form on:submit|preventDefault={()=>write()}>
      <div class="dialog-body"><div class="od-stack g16">
        {#if error}<p role="alert">{error}</p>{/if}
        <label class="od-field field"><span>{en?'Template name':'Nama template'}<Req {en}/></span><input id="field-title" required maxlength="120" disabled={busy} bind:value={title}/></label>
        <label class="od-field field">{en?'Category':'Kategori'}<select id="field-kind" disabled={busy||!!active} bind:value={category}>{#each Object.entries(kinds) as [key,label] (key)}<option value={key}>{label[en?0:1]}</option>{/each}</select></label>
        <label class="od-field field"><span>Markdown<Req {en}/></span><textarea id="field-body" rows="11" required maxlength="30000" disabled={busy} bind:value={body}></textarea></label>
      </div></div>
      <div class="dialog-foot"><button type="button" class="btn secondary" disabled={busy} on:click={()=>modal.close()}>{close}</button><button class="btn primary" disabled={busy||!title.trim()||!body.trim()}>{en?'Save':'Simpan'}</button></div>
    </form>
  {:else}
    <div class="dialog-body"><div class="od-stack g16">
      {#if selected}
        <dl>{#each counts(selected) as count,i (i)}<dt>{['PRD',en?'Prototype':'Prototipe',en?'Roadmap':'Peta jalan',en?'Revisions':'Revisi',en?'Releases':'Rilis',en?'Lessons':'Pelajaran'][i]}</dt><dd>{count}</dd>{/each}</dl>
      {:else if active&&versions[0]}
        <PrdMarkdown outputId="template-preview" source={versions[0].markdown} {en}/>
        {#each versions as v (v.version_no)}<details><summary>v{v.version_no} · {v.title}</summary><pre>{v.markdown}</pre></details>{/each}
      {/if}
    </div></div>
    <div class="dialog-foot"><button class="btn secondary" on:click={()=>modal.close()}>{close}</button>{#if active}<button class="btn primary" data-action="kEdit" on:click={()=>start(active)}>{edit}</button>{/if}</div>
  {/if}
</dialog>
