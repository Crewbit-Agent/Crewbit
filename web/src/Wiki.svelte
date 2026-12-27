<script lang="ts">
  import Req from './Req.svelte';
  import {onMount,onDestroy} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import PrdMarkdown from './PrdMarkdown.svelte';
  import {AuthApiError,listWiki,saveWiki,wikiSearch,wikiVersions,hasSessionToken,type WikiVersion,type Project} from './lib/api/auth';
  export let project:Project;
  export let locale:'en'|'id';
  export let navigate:(key:string)=>void;
  export let reauth:()=>void;
  export let prdVersion:number|undefined=undefined;
  type Entry={id:string;title:string;version?:number};
  const modes:[string,string,string,string][]=[
    ['write','Write','Tulis','pencil'],
    ['split','Split','Berdampingan','panel-left'],
    ['preview','Preview','Pratinjau','eye']
  ];
  let entries:Entry[]=[],versions:WikiVersion[]=[],current:WikiVersion|undefined;
  let busy=true,alive=true,closed=false,editing=false,error='',query='',title='',body='',mode='preview';
  let dialog:HTMLDialogElement,historyDialog:HTMLDialogElement;
  $: en=locale==='en';
  $: label=en?'Wiki Codebase':'Wiki Codebase';
  $: add=en?'New article':'Artikel baru';
  $: save=en?'Save':'Simpan';
  $: dirty=editing&&body!==current?.markdown;
  $: currentIndex=current?entries.findIndex(e=>e.id===current!.note_id):-1;
  $: nextEntry=currentIndex>=0?entries[currentIndex+1]:undefined;
  onDestroy(()=>{alive=false;});
  onMount(()=>{void run(async()=>{
    entries=await listWiki(project.id);
    if(entries[0])await select(entries[0]);
  });});
  async function run(action:()=>Promise<void>){
    busy=true;error='';
    try{await action();}
    catch(e){
      if(!alive)return;
      if(e instanceof AuthApiError && [401,403].includes(e.status)&&!dirty&&!dialog.open){reauth();return;}
      error=e instanceof AuthApiError&&e.status===409?(en?'A newer version exists. Export your draft before reloading.':'Ada versi baru. Ekspor draf sebelum memuat ulang.'):(en?'Operation failed. Check the session and content.':'Operasi gagal. Periksa sesi dan konten.');
    }finally{busy=false;}
  }
  function show(v:WikiVersion){
    current=v;body=v.markdown;mode='preview';editing=false;
    if(historyDialog?.open)historyDialog.close();
  }
  function openHistory(){
    if(!historyDialog.open)historyDialog.showModal();
  }
  async function select(entry:Entry){
    const rows=await wikiVersions(project.id,entry.id);
    const chosen=rows.find(v=>!entry.version||v.version_no===entry.version);
    if(!chosen)throw Error();
    versions=rows;title=entry.title;show(chosen);
  }
  function search(){
    const term=query.trim();
    void run(async()=>{
      entries=term?(await wikiSearch(project.id,'"'+term.replaceAll('"','""')+'"')).map(h=>({id:h.note_id,title:h.title,version:h.version_no})):await listWiki(project.id);
    });
  }
  let newTitle='',content='';
  function begin(create:boolean){
    if(!hasSessionToken()){reauth();return;}
    if(create)dialog.showModal();
    else{editing=true;mode='write';}
  }
  function changeMode(next:string){
    if(next==='preview'){mode='preview';return;}
    if(!editing){
      if(!hasSessionToken()){reauth();return;}
      editing=true;
    }
    mode=next;
  }
  function submit(create:boolean){
    if(busy||(!create&&(!current||current.id!==versions[0]?.id)))return;
    void run(async()=>{
      const next=await saveWiki(project.id,create?newTitle.trim():title,create?content:body,create?undefined:current);
      if(!alive)return;
      if(create){title=newTitle.trim();newTitle=content='';dialog.close();}
      versions=create?[next]:[next,...versions];show(next);
      entries=[{id:next.note_id,title},...entries.filter(e=>e.id!==next.note_id)];
      if(query){query='';entries=await listWiki(project.id);}
    });
  }
  function download(){
    const link=document.createElement('a');
    link.href=URL.createObjectURL(new Blob([body],{type:'text/markdown'}));
    link.download='wiki.md';link.click();URL.revokeObjectURL(link.href);
  }
</script>
<svelte:window on:beforeunload={e=>{if(dirty||busy||content)e.preventDefault();}}/>
<nav class="sys-breadcrumb od-cluster" aria-label={en?'Breadcrumb':'Jejak navigasi'}>
  <button class="btn text-link" disabled={dirty||busy} on:click={()=>navigate('projects')}><span>{en?'Projects':'Proyek'}</span></button>
  <Icon name="chevron-right" size={13}/><span>{project.name}</span><Icon name="chevron-right" size={13}/><span aria-current="page">{label}</span>
</nav>
<div class="od-row between wrap studio-head g16"><div class="od-cluster g12"><h1 tabindex="-1">{label}</h1></div>
  <div class="od-cluster g8">
    {#if current}
      <button class="ib" data-action="downloadWiki" aria-label={en?'Export Markdown':'Ekspor Markdown'} title={en?'Export Markdown':'Ekspor Markdown'} on:click={download}><Icon name="download"/></button>
      <button class="btn secondary" data-action="editWiki" disabled={busy||current.id!==versions[0]?.id} on:click={()=>editing?submit(false):begin(false)}><Icon name={editing?'check':'pencil'}/><span>{editing?save:(en?'Edit':'Sunting')}</span></button>
      <button class="btn primary" data-action="newWiki" disabled={dirty||busy} on:click={()=>begin(true)}><Icon name="plus"/><span>{add}</span></button>
    {/if}
  </div>
</div>
{#if error&&!dialog?.open&&!historyDialog?.open}<p role="alert">{error}</p>{/if}
{#if busy}<small role="status">{en?'Loading…':'Memuat…'}</small>{/if}
{#if !current&&!busy&&!entries.length}
  <section class="panel studio-placeholder"><div class="empty"><Icon name="book-open" size={32}/><h3>{en?'No wiki yet':'Belum ada wiki'}</h3><button class="btn primary" data-action="newWiki" on:click={()=>begin(true)}><Icon name="plus"/><span>{add}</span></button></div></section>
{:else}
  <div class="document-layout" class:closed>
    {#if !closed}
      <nav class="doc-tree panel od-stack g8" aria-label={label}>
        <form class="search" on:submit|preventDefault={search}><Icon name="search"/><input id="wiki-q" aria-label={en?'Search wiki':'Cari wiki'} type="search" maxlength="150" disabled={busy||dirty} bind:value={query} on:input={e=>{if(!e.currentTarget.value){query='';search();}}}/></form>
        <div id="wiki-tree">
          {#each entries as entry (entry.id+':'+entry.version)}
            {@const active=current?.note_id===entry.id&&(!entry.version||current.version_no===entry.version)}
            <button class="menu-item" class:chosen={active} aria-current={active?'page':undefined} data-action="docSection" disabled={busy||dirty} on:click={()=>run(()=>select(entry))}><Icon name="file-text" size={16}/><span class="od-fill">{entry.title}{entry.version?' · v'+entry.version:''}</span></button>
          {:else}<div class="menu-label">{en?'No results':'Tidak ada hasil'}</div><button class="btn quiet" on:click={()=>{query='';search();}}>{en?'Reset':'Atur ulang'}</button>{/each}
        </div>
      </nav>
    {/if}
    {#if current}
      <article class="panel document-main">
        <div class="doc-toolbar od-cluster between">
          <div class="od-row">
            <button class="ib compact" data-action="treeToggle" aria-label={en?'Toggle navigation tree':'Buka/tutup daftar bagian'} title={en?'Toggle navigation tree':'Buka/tutup daftar bagian'} on:click={()=>closed=!closed}><Icon name="panel-left"/></button>
            <span id="wiki-status"><span class="pill planned"><Icon name="pencil" size={14}/>{en?'Draft':'Draf'}</span></span>
          </div>
          <div class="segments icons-only" role="group" aria-label={en?'View':'Tampilan'}>
            {#each modes as v (v[0])}
              <button type="button" data-action="docMode" data-value={v[0]} aria-label={en?v[1]:v[2]} title={en?v[1]:v[2]} aria-pressed={mode===v[0]} on:click={()=>changeMode(v[0])}><Icon name={v[3]} size={17}/></button>
            {/each}
          </div>
        </div>
        <div class="doc-inner"><div class="od-stack g8"><h2>{title}</h2><small>{en?'Version':'Versi'} {current.version_no} · {en?'Updated':'Diperbarui'} {new Intl.DateTimeFormat(locale,{month:'short',day:'numeric',year:'numeric'}).format(new Date(current.created_at))}</small></div>
          <div class={'editor-area '+mode}>
            {#if mode!=='preview'}<div class="od-stack g8"><textarea id="md-source" aria-label="Markdown" spellcheck="false" disabled={busy} bind:value={body}></textarea></div>{/if}
            {#if mode!=='write'}<PrdMarkdown source={body} {en}/>{/if}
          </div>
        </div>
        <div class="doc-bottom od-row between">
          <span class="od-row g4 small save-label" role="status"><Icon name="check-check" size={16}/><span id="save-label">{dirty?(en?'Unsaved changes':'Perubahan belum tersimpan'):(en?'Saved locally':'Tersimpan lokal')}</span></span>
          <div class="od-row g8">
            <button type="button" class="btn text-link" data-action="wikiHistory" aria-label={en?'Version history':'Riwayat versi'} title={en?'Version history':'Riwayat versi'} disabled={busy} on:click={openHistory}><Icon name="history"/></button>
            {#if !editing && nextEntry}
              <button type="button" class="btn text-link" data-action="docSection" data-value={nextEntry.id} disabled={busy||dirty} on:click={()=>run(()=>select(nextEntry))}><Icon name="arrow-right"/><span>{en?'Next section':'Bagian berikutnya'}</span></button>
            {/if}
          </div>
        </div>
      </article>
      <aside class="doc-meta od-stack g16">
        <section class="panel box od-stack g12">
          <h3>{en?'References':'Referensi'}</h3>
          <small>{en?'Source path':'Lokasi sumber'}</small>
          <code></code>
          <hr/>
          <small>{en?'Verified commit':'Commit terverifikasi'}</small>
          <code>{en?'Not verified':'Belum terverifikasi'}</code>
          <button class="btn secondary" data-action="route" data-value="prd" disabled={dirty||busy} on:click={()=>navigate('prd')}><Icon name="file-text"/><span>{prdVersion?'PRD v'+prdVersion:'PRD'}</span></button>
        </section>
        <section class="panel box od-stack g12">
          <h3>{en?'Implementation evidence':'Bukti implementasi'}</h3>
          <small>{en?'No merged changes for this section.':'Belum ada perubahan yang digabungkan untuk bagian ini.'}</small>
        </section>
      </aside>
    {/if}
  </div>
{/if}
<dialog bind:this={dialog} aria-labelledby="wiki-title" on:cancel={e=>{if(busy)e.preventDefault();}}>
  <div class="dialog-head"><h2 id="wiki-title">{add}</h2><DialogClose {en} disabled={busy} /></div>
  <form on:submit|preventDefault={()=>submit(true)}>
    <div class="dialog-body"><div class="od-stack g16">
      {#if error}<p role="alert">{error}</p>{/if}
      <label class="od-field field"><span>{en?'Title':'Judul'}<Req {en}/></span><input required maxlength="100" id="field-name" disabled={busy} bind:value={newTitle}/></label>
      <label class="od-field field"><span>Markdown<Req {en}/></span><textarea required id="field-markdown" rows="6" disabled={busy} bind:value={content}></textarea></label>
    </div></div>
    <div class="dialog-foot"><button class="btn secondary" type="button" disabled={busy} on:click={()=>dialog.close()}>{en?'Cancel':'Batal'}</button><button class="btn primary" disabled={busy||!newTitle.trim()||!content.trim()}>{save}</button></div>
  </form>
</dialog>
<dialog bind:this={historyDialog} aria-labelledby="wiki-history-title" on:cancel={e=>{if(busy)e.preventDefault();}}>
  <div class="dialog-head"><h2 id="wiki-history-title">{en?'Version history':'Riwayat versi'}</h2><DialogClose {en} disabled={busy} /></div>
  <div class="dialog-body"><div class="od-stack g8">
    {#each versions as v (v.id)}
      <button type="button" class="menu-item" data-action="wikiVersion" disabled={dirty||busy} on:click={()=>show(v)}><span class="od-fill">v{v.version_no} · {v.digest.slice(0,10)}</span></button>
    {:else}<small role="status">{en?'No previous versions':'Belum ada versi sebelumnya'}</small>{/each}
  </div></div>
  <div class="dialog-foot"><button class="btn secondary" type="button" disabled={busy} on:click={()=>historyDialog.close()}>{en?'Close':'Tutup'}</button></div>
</dialog>
