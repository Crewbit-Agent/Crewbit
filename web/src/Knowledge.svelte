<script lang="ts">
  import Req from './Req.svelte';
  import {onMount,onDestroy,tick} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import PrdMarkdown from './PrdMarkdown.svelte';
  import {AuthApiError,hasSessionToken,libraryNotes,noteVersions,saveNote,type Project,type WikiItem,type WikiVersion} from './lib/api/auth';
  export let projects:Project[];
  export let locale:'en'|'id';
  export let navigate:(key:string)=>void;
  export let reauth:()=>void;
  let scope='',query='',sort='recent',page=1,serial=0;
  let rows:WikiItem[]=[],versions:WikiVersion[]=[],active:WikiItem|undefined;
  let preview=false;
  let excerpts=new Map<string,string>();
  $: unavailable=en?'Unavailable':'Belum tersedia';
  let loading=true,busy=false,failed=false,error='',mode='',title='',body='';
  let reading=false;
  let mobile:HTMLDialogElement;
  let modal:HTMLDialogElement,base:WikiVersion|undefined,restore:WikiVersion|undefined;
  let timer:ReturnType<typeof setTimeout>;
  $: en=locale==='en';
  $: name=en?'Knowledge Base':'Basis Pengetahuan';
  $: add=en?'New note':'Catatan baru';
  $: edit=en?'Edit':'Sunting';
  $: history=en?'Versions':'Versi';
  $: recover=en?'Restore':'Pulihkan';
  $: find=en?'Search knowledge':'Cari pengetahuan';
  $: project=projects.find(p=>p.id===scope);
  $: locked=!!scope&&(!project||project.status==='archived');
  $: sorted=sort==='recent'?rows:[...rows].sort((a,b)=>a.title.localeCompare(b.title,locale));
  $: pages=Math.ceil(sorted.length/12);
  $: current=versions[0];
  const date=(value:number)=>new Date(value).toLocaleDateString(locale,{year:'numeric',month:'short',day:'numeric'});
  const dateTime=(value:number)=>new Date(value).toLocaleString(locale,{day:'numeric',month:'short',year:'numeric',hour:'2-digit',minute:'2-digit'});
  onMount(()=>{void load();});
  onDestroy(()=>{serial++;clearTimeout(timer);});
  async function load(id='',refresh=true){
    clearTimeout(timer);
    const key=++serial;
    loading=true;failed=false;active=undefined;versions=[];
    try{
      if(refresh){
        const values=await libraryNotes(scope,query.trim());
        if(key!==serial)return;
        excerpts=new Map();
        rows=values;page=1;
        await tick();
        if(key!==serial)return;
      }
      const target=sorted.find(r=>r.id===id)??sorted[(page-1)*12];
      if(!target)return;
      const data=await noteVersions(scope,target.id);
      if(key!==serial)return;
      if(!data.length)throw Error();
      const markdown=data[0]!.markdown;
      const firstBreak=markdown.indexOf('\n');
      const text=markdown.startsWith('#')&&firstBreak>=0?markdown.slice(firstBreak+1):markdown;
      const excerpt=text.replace(/[`#*]/g,'').trim().slice(0,170);
      excerpts=new Map(excerpts).set(target.id,excerpt);
      active=target;versions=data;
    }catch{if(key===serial)failed=true;}
    finally{if(key===serial)loading=false;}
  }
  function resetSearch(){
    query='';
    document.getElementById('library-query')?.focus();
    void load();
  }
  function search(){
    clearTimeout(timer);serial++;loading=true;
    timer=setTimeout(()=>void load(),220);
  }
  async function selectNote(id:string){
    await load(id,false);
    await tick();
    if(active?.id!==id||!mobile?.isConnected)return;
    if(innerWidth<=840){reading=true;mobile.showModal();}
    else document.querySelector('.k-note-body h2')?.scrollIntoView({block:'nearest'});
  }
  function open(action:string,version?:WikiVersion){
    mobile.close();
    if(action!=='history'&&!hasSessionToken()){reauth();return;}
    preview=false;mode=action;error='';restore=version;
    base=action==='new'?undefined:current;
    title=base?active?.title??'':'';
    body=version?.markdown??base?.markdown??'';
    if(!modal.open)modal.showModal();
  }
  async function submit(){
    if(busy||locked||!title.trim()||!body.trim())return;
    busy=true;error='';
    try{
      const saved=await saveNote(scope,title.trim(),body,base,restore?.id);
      if(!modal?.open)return;
      modal.close();query='';sort='recent';
      await load(saved.note_id);
    }catch(e){
      error=e instanceof AuthApiError&&e.status===409?(en?'A newer version exists. Copy your draft before reloading.':'Ada versi baru. Salin draf sebelum memuat ulang.'):(en?'Unable to save. Check content and session.':'Gagal menyimpan. Periksa isi dan sesi.');
    }finally{busy=false;}
  }
  function download(){
    const a=document.createElement('a');
    a.href=URL.createObjectURL(new Blob([body],{type:'text/markdown'}));
    a.download='note.md';a.click();URL.revokeObjectURL(a.href);
  }
</script>
<svelte:window on:beforeunload={e=>{if(modal?.open&&mode!=='history')e.preventDefault();}}/>
<div class="k-library">
  <div class="page-heading od-cluster between g12"><div class="od-row g12"><h1 tabindex="-1">{name}</h1></div><div class="od-cluster g8">
    <button class="btn secondary k-vault-btn" data-action="kVault" disabled><Icon name="cloud-off"/><span>Obsidian</span><span class="pill neutral">{en?'Unavailable':'Tidak tersedia'}</span></button>
    <button class="btn primary" data-action="kNewNote" disabled={locked||busy||loading} on:click={()=>open('new')}><Icon name="plus"/><span>{add}</span></button>
  </div></div>
  <div class="toolbar k-toolbar od-cluster">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{find}</span><input id="library-query" type="search" placeholder={find} maxlength="50" autocomplete="off" bind:value={query} on:input={search}/></label>
    <label class="drop"><Icon name={scope?'folder':'globe'} size={16}/><span class="sr">{en?'Scope':'Lingkup'}</span>
      <select id="k-scope" value={scope} on:change={e=>{scope=e.currentTarget.value;query='';void load();}}><option value="">{en?'Global · all projects':'Global · semua proyek'}</option>
        {#each projects as p (p.id)}<option value={p.id}>{p.name}{p.status==='archived'?(en?' · Archived':' · Diarsipkan'):''}</option>{/each}
      </select><Icon name="chevron-down" size={14}/>
    </label>
    {#each [['kind','layers',en?'All types':'Semua jenis'],['status','list-filter',en?'All statuses':'Semua status']] as item (item[0])}
      <label class="drop"><Icon name={item[1]!} size={16}/><span class="sr">{item[2]}</span><select id={'kl-'+item[0]} disabled><option>{item[2]}</option></select><Icon name="chevron-down" size={14}/></label>
    {/each}
    <button class="btn secondary" disabled data-action="kFilters"><Icon name="sliders-horizontal"/><span>{en?'Filters':'Filter'}</span></button><span class="od-fill"></span>
    <label class="drop"><Icon name="arrow-down-up" size={16}/><span class="sr">{en?'Sort':'Urutkan'}</span><select id="kl-sort" value={sort} on:change={e=>{sort=e.currentTarget.value;void load();}}><option value="recent">{en?'Recently updated':'Baru diperbarui'}</option><option value="az">{en?'Name A–Z':'Nama A–Z'}</option></select><Icon name="chevron-down" size={14}/></label>
  </div>
  <div id="k-results">
    {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if failed}<div role="alert" class="notice danger od-row-top">{en?'Notes unavailable':'Catatan tidak tersedia'}<button class="btn text-link" on:click={()=>load()}>{en?'Retry':'Coba lagi'}</button></div>
    {:else if (!active||!current)&&query.trim()}
      <div class="empty">
        <span class="tile-icon neutral"><Icon name="search" size={22}/></span>
        <h3 aria-level="2">{en?'No results':'Tidak ada hasil'}</h3>
        <p>{en?'Choose a different search term or clear the filters.':'Coba kata lain atau hapus filter.'}</p>
        <button class="btn quiet compact" data-action="kReset" on:click={resetSearch}><Icon name="rotate-ccw"/><span>{en?'Clear filters':'Hapus filter'}</span></button>
      </div>
    {:else if !active||!current}
      <section class="panel"><div class="empty"><span class="tile-icon neutral"><Icon name="book-open" size={22}/></span>
        <h3 aria-level="2">{en?'No knowledge in this scope':'Belum ada catatan dalam cakupan ini'}</h3>
        <p>{en?'Add a local Markdown note or visit Project History.':'Buat catatan Markdown lokal atau buka Riwayat Proyek.'}</p>
        <button class="btn secondary" data-action="route" data-value="history" on:click={()=>navigate('history')}><Icon name="history"/><span>{en?'Project History':'Riwayat Proyek'}</span></button>
      </div></section>
    {:else}
      <div class="k-reader"><div class="panel k-index"><div class="k-index-top od-row between"><strong>{project?.name??'Global'}</strong><span class="count neutral">{rows.length}</span></div>
        {#each sorted.slice((page-1)*12,page*12) as row (row.id)}
          <button type="button" class="k-note-entry" data-action="kSelectNote" data-value={row.id} aria-current={row.id===active.id?'true':undefined} on:click={()=>selectNote(row.id)}>
            <span class="od-row between"><span class="od-row g4 meta"><Icon name="file-text" size={15}/>Markdown</span>{#if row.status==='validated'}<span class="pill success"><Icon name="shield-check" size={14}/>{en?'Validated':'Tervalidasi'}</span>{:else}<span class="pill planned"><Icon name="pencil" size={14}/>{en?'Draft':'Draf'}</span>{/if}</span>
            <strong class="od-clamp-2">{row.title}</strong>
            {#if excerpts.has(row.id)}<span class="small od-clamp-2">{excerpts.get(row.id)}</span>{/if}
            <span class="meta od-row between"><span class="od-truncate">Crewbit</span><span class="od-fixed">{date(row.updated_at)}</span></span>
          </button>
        {/each}
        {#if pages>1}<div class="od-row center">
          <button class="ib" data-action="kPage" disabled={page===1} aria-label={en?'Previous':'Sebelumnya'} on:click={()=>{page--;void load('',false);}}><Icon name="chevron-left"/></button>
          <span class="num small">{page} / {pages}</span>
          <button class="ib" data-action="kPage" disabled={page===pages} aria-label={en?'Next':'Berikutnya'} on:click={()=>{page++;void load('',false);}}><Icon name="chevron-right"/></button>
        </div>{/if}
      </div>
      <article class="panel box k-note-body">{#if !reading}{@render article()}{/if}</article></div>
    {/if}
  </div>
</div>
<dialog class="wide full-mobile k-modal" bind:this={modal} on:close={()=>preview=false} aria-labelledby="note-title" on:cancel={e=>{if(busy)e.preventDefault();}}>
  <div class="dialog-head"><h2 id="note-title">{mode==='history'?history:restore?recover:base?edit:add}</h2><DialogClose {en} disabled={busy} /></div>
  {#if mode==='history'}
    <div class="dialog-body"><div class="od-stack g16">
      {#each versions as v (v.id)}<details><summary>v{v.version_no} · {new Date(v.created_at).toLocaleString(locale)}</summary><pre>{v.markdown}</pre>
        {#if v.id!==current?.id}<button class="btn secondary" data-action="kRestoreNote" disabled={locked} on:click={()=>open('restore',v)}><Icon name="history"/><span>{recover}</span></button>{/if}
      </details>{/each}
    </div></div><div class="dialog-foot"><button class="btn secondary" on:click={()=>modal.close()}>{en?'Close':'Tutup'}</button></div>
  {:else}
    <form on:submit|preventDefault={submit}>
      <div class="dialog-body"><div class="od-stack g16">
        {#if error}<p role="alert">{error}</p>{/if}
        <label class="od-field field"><span>{en?'Title':'Judul'}<Req {en}/></span><input id="field-title" required maxlength="120" disabled={!!base||busy} bind:value={title}/></label>
        <div class="od-grid two g12"><label class="od-field field">{en?'Type':'Tipe'}<select disabled><option>Markdown</option></select></label><label class="od-field field">{en?'Scope':'Lingkup'}<select disabled><option>{project?.name??'Global'}</option></select></label></div>
        <label class="od-field field"><span>Markdown<Req {en}/></span><textarea id="field-body" rows="11" required maxlength="30000" readonly={!!restore} disabled={busy} bind:value={body}></textarea></label>
        <details bind:open={preview}><summary>{en?'Preview':'Pratinjau'}</summary>{#if preview}<PrdMarkdown outputId="note-preview" source={body} {en}/>{/if}</details>
      </div></div>
      <div class="dialog-foot"><button type="button" class="ib" aria-label="Download Markdown" on:click={download}><Icon name="download"/></button>
        <button type="button" class="btn secondary" disabled={busy} on:click={()=>modal.close()}>{en?'Cancel':'Batal'}</button>
        <button class="btn primary" disabled={busy||locked||!title.trim()||!body.trim()}>{restore?recover:en?'Save':'Simpan'}</button></div>
    </form>
  {/if}
</dialog>

{#snippet article()}
  {#if active&&current}
<div class="od-stack g16">
        <div class="od-cluster between"><div class="od-cluster">{#if active.status==='validated'}<span class="pill success"><Icon name="shield-check" size={14}/>{en?'Validated':'Tervalidasi'}</span>{:else}<span class="pill planned"><Icon name="pencil" size={14}/>{en?'Draft':'Draf'}</span>{/if}
          <span class="pill neutral"><Icon name="clock-3" size={14}/>{en?'Local draft':'Draf lokal'}</span></div>
          <button class="ib" data-action="kNoteHistory" aria-label={history} on:click={()=>open('history')}><Icon name="history"/></button></div>
        <h2>{active.title}</h2>
        <div class="od-cluster k-meta"><span class="od-row g4"><Icon name="file-text" size={15}/>Markdown</span><span>v{current.version_no}</span><span class="od-row g4"><Icon name={scope?'folder':'globe'} size={14}/>{project?.name??'Global'}</span><span>{dateTime(current.created_at)}</span></div>
        <div class="od-cluster g8"></div>
        {#if active.status==='draft'}<div class="notice neutral od-row-top"><Icon name="pencil" size={18}/><div class="od-fill">{en?'Validate this draft before reusing it.':'Validasi draf ini sebelum menggunakannya lagi.'}</div></div>{/if}
        <div class="od-cluster g8 k-note-actions">
          <button class="btn secondary" data-action="kNoteEdit" disabled={locked} on:click={()=>open('edit')}><Icon name="pencil"/><span>{edit}</span></button>
          <button class="ib" disabled aria-label={en?'Archive':'Arsipkan'} title={unavailable}><Icon name="archive"/></button>
          <button class="btn primary" disabled title={unavailable}><Icon name="shield-check"/><span>{en?'Validate':'Validasi'}</span></button>
        </div><hr/><PrdMarkdown source={current.markdown} {en}/><hr/>
        <dl>
          <div class="pair"><dt>{en?'Source':'Sumber'}</dt><dd>Crewbit</dd></div>
          <div class="pair"><dt>{en?'Validated by':'Divalidasi oleh'}</dt><dd>{unavailable}</dd></div>
          <div class="pair"><dt>{en?'Vault path':'Lokasi vault'}</dt><dd><code>{unavailable}</code></dd></div>
        </dl>
        <details><summary>{en?'Usage history':'Riwayat penggunaan'} · —</summary><p>{unavailable}</p></details>
      </div>
  {/if}
{/snippet}
<dialog class="drawer git-drawer k-modal" bind:this={mobile} aria-label={name} on:close={()=>reading=false}>
  <div class="dialog-head"><h2 class="od-truncate">{name}</h2><DialogClose {en} /></div>
  <div class="dialog-body">{#if reading}{@render article()}{/if}</div>
  <div class="dialog-foot"><button class="btn secondary" on:click={()=>mobile.close()}>{en?'Close':'Tutup'}</button></div>
</dialog>
