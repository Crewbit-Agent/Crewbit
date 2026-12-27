<script lang="ts">
  import Req from './Req.svelte';
  import {onMount,onDestroy} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import {listPrototypePages,getPrototypeDraft,createPrototype,updatePrototypeDraft,listPrototypeVersions,snapshotPrototype,hasSessionToken,AuthApiError,type Project,type PrototypeDraft,type PrototypePage,type PrototypeVersion} from './lib/api/auth';
  export let project:Project;
  export let approved:boolean;
  export let locale:'en'|'id';
  export let navigate:(route:string)=>void;
  export let reauth:()=>void;
  type Layer={id:string;type:'heading'|'text'|'button';text:string};
  const devices=[['desktop','monitor',1280],['tablet','tablet',820],['mobile','smartphone',390]] as const;
  let device:typeof devices[number]=devices[0];
  let left='layers',focus=false;
  $: panels=[['pages','files',en?'Pages':'Halaman'],['layers','layers',en?'Layers':'Lapisan'],['components','component',en?'Components':'Komponen'],['assets','box',en?'Assets':'Aset']] as const;
  $: document.body.classList.toggle('studio-focus',focus);
  let width=0,zoom=0,side=true,inspect=true;
  let pan=false,spacePan=false;
  let drag:{id:number;x:number;y:number}|undefined;
  let viewport:HTMLDivElement;
  function stopPan(){
    spacePan=false;
    drag=undefined;
  }
  function canvasKey(event:KeyboardEvent){
    if(!draft||tab!=='preview'||dialog?.open||event.defaultPrevented)return;
    if(event.key==='Escape'){
      pan=false;
      stopPan();
    }else if(event.code==='Space' && (event.target===viewport||event.target===document.body)){
      event.preventDefault();
      spacePan=true;
    }
  }
  function startPan(event:PointerEvent){
    if(!(pan||spacePan)||event.button!==0||!event.isPrimary||drag)return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag={id:event.pointerId,x:event.clientX+viewport.scrollLeft,y:event.clientY+viewport.scrollTop};
  }
  function movePan(event:PointerEvent){
    if(drag?.id!==event.pointerId)return;
    viewport.scrollLeft=drag.x-event.clientX;
    viewport.scrollTop=drag.y-event.clientY;
  }
  let contentHeight=0,leftWidth=236,rightWidth=284;
  $: height=Math.max(640,contentHeight);
  type Pane='left'|'right';
  function resizePane(pane:Pane,value:number){
    const size=Math.min(460,Math.max(196,Math.round(value)));
    if(pane==='left')leftWidth=size;
    else rightWidth=size;
  }
  function splitKey(event:KeyboardEvent,pane:Pane){
    const current=pane==='left'?leftWidth:rightWidth;
    const step=pane==='left'?16:-16;
    const sizes:Record<string,number>={Home:196,End:460,ArrowLeft:current-step,ArrowRight:current+step};
    if(!Object.hasOwn(sizes,event.key))return;
    event.preventDefault();
    resizePane(pane,sizes[event.key]!);
  }
  function startResize(event:PointerEvent,pane:Pane){
    if(event.button!==0||!event.isPrimary)return;
    const node=event.currentTarget as HTMLElement;
    const start=pane==='left'?leftWidth:rightWidth;
    node.setPointerCapture(event.pointerId);
    node.onpointermove=move=>{
      if(move.pointerId===event.pointerId)resizePane(pane,start+(pane==='left'?1:-1)*(move.clientX-event.clientX));
    };
    node.onlostpointercapture=()=>{node.onpointermove=null;};
  }
  let pages:PrototypePage[]=[],versions:PrototypeVersion[]=[];
  let draft:PrototypeDraft|undefined;
  let layers:Layer[]=[],undo:Layer[][]=[],redo:Layer[][]=[];
  let busy=true,alive=true,error='',tab='preview',title='',slug='',text='';
  let kind:Layer['type']='heading';
  let dialog:HTMLDialogElement;
  $: if(tab!=='preview'||!draft){pan=false;stopPan();}
  $: en=locale==='en';
  $: name=en?'Prototype Studio':'Studio Prototipe';
  $: add=en?'New page':'Halaman baru';
  $: scale=zoom||Math.max(.2,Math.min(1,Math.max(180,width-56)/device[2]));
  $: tabs=[['preview',en?'Editor':'Editor'],['code',en?'Code':'Kode'],['versions',en?'Versions':'Versi']] as const;
  onDestroy(()=>{alive=false;document.body.classList.remove('studio-focus');});
  onMount(()=>{
    const compact=window.matchMedia('(max-width: 1040px)');
    const syncPanels=()=>{side=inspect=!compact.matches;};
    syncPanels();
    compact.addEventListener('change',syncPanels);
    return ()=>compact.removeEventListener('change',syncPanels);
  });
  onMount(()=>{void run(async()=>{
    pages=await listPrototypePages(project.id);
    if(pages[0])await load(pages[0].id);
  });});
  async function run(action:()=>Promise<void>){
    busy=true;error='';
    try{await action();}
    catch(e){
      if(!alive)return;
      if(e instanceof AuthApiError && [401,403].includes(e.status)){reauth();return;}
      error=e instanceof AuthApiError && e.status===409?(en?'Revision changed. Reload to review.':'Revisi berubah. Muat ulang untuk meninjau.'):(en?'Unable to complete the operation. Check the page and revision.':'Operasi gagal. Periksa halaman dan revisi.');
    }finally{busy=false;}
  }
  function writable(){
    if(busy||!approved)return false;
    if(!hasSessionToken()){reauth();return false;}
    return true;
  }
  function parse(value:unknown):Layer[]{
    const root=value as {type:string;children:Layer[]};
    if(root?.type!=='page'||!Array.isArray(root.children)||root.children.length>256||Object.keys(root).length!==2)throw Error();
    const ids=new Set<string>();
    for(const item of root.children){
      if(!item||typeof item.id!=='string'||!/^[a-zA-Z0-9_-]{1,64}$/.test(item.id)||ids.has(item.id)||Object.keys(item).length!==3||!['heading','text','button'].includes(item.type)||typeof item.text!=='string'||/[<>]/.test(item.text))throw Error();
      ids.add(item.id);
    }
    return root.children;
  }
  async function load(id:string){
    const [next,history]=await Promise.all([getPrototypeDraft(project.id,id),listPrototypeVersions(project.id,id)]);
    pan=false;stopPan();layers=parse(next.tree);draft=next;versions=history;undo=[];redo=[];tab='preview';
  }
  function create(){
    if(!writable())return;
    void run(async()=>{
      const next=await createPrototype(project.id,title.trim(),slug);
      pages=[...pages,next.page];draft=next;layers=[];versions=[];undo=[];redo=[];tab='preview';title=slug='';
      dialog.close();
    });
  }
  function change(next:Layer[],action='edit'){
    if(!draft||!writable())return;
    const current=draft;
    void run(async()=>{
      const updated=await updatePrototypeDraft(project.id,current.page.id,current.revision,{type:'page',children:next});
      undo=action==='undo'?undo.slice(0,-1):[...undo.slice(-99),layers];
      redo=action==='undo'?[...redo,layers]:action==='redo'?redo.slice(0,-1):[];
      draft=updated;layers=next;text='';
    });
  }
  function snapshot(){
    if(!draft||!writable())return;
    const current=draft;
    void run(async()=>{
      const v=await snapshotPrototype(project.id,current.page.id,current.revision);
      versions=[v,...versions.filter(x=>x.id!==v.id)];tab='versions';
    });
  }
  function download(){
    const a=document.createElement('a');
    a.href=URL.createObjectURL(new Blob([JSON.stringify(draft,null,2)],{type:'application/json'}));
    a.download='prototype.json';a.click();URL.revokeObjectURL(a.href);
  }
  function newPage(){if(writable())dialog.showModal();}
</script>
<svelte:window on:keydown={canvasKey} on:keyup={event=>{if(event.code==='Space')spacePan=false;}} on:blur={stopPan}/>
<nav class="sys-breadcrumb od-cluster" aria-label={en?'Breadcrumb':'Jejak navigasi'}>
  <button class="btn text-link" on:click={()=>navigate('projects')}><span>{en?'Projects':'Proyek'}</span></button><Icon name="chevron-right" size={13}/><span>{project.name}</span><Icon name="chevron-right" size={13}/><span aria-current="page">{name}</span>
</nav>
<div class="od-row between wrap studio-head g16">
  <div class="od-cluster g12"><h1 tabindex="-1">{name}</h1>{#if draft}<button class="version-chip" type="button" data-action="versionsMenu" aria-label={'v'+draft.revision+(en?' · Draft revision history':' · Riwayat revisi draf')} on:click={()=>tab='versions'}>v{draft.revision}<Icon name="chevron-down" size={14}/></button><span class="pill planned"><Icon name="pencil" size={14}/>{en?'Draft':'Draf'}</span>{/if}</div>
  {#if draft}<div class="od-cluster g8"><button class="btn secondary" on:click={download}>{en?'Export JSON':'Ekspor JSON'}</button><button class="btn primary" data-action="saveVersion" disabled={busy||!approved} on:click={snapshot}>{en?'Save version':'Simpan versi'}</button></div>{/if}
</div>
{#if error && !dialog?.open}<p role="alert">{error}</p>{/if}
{#if busy}<small role="status">{en?'Loading…':'Memuat…'}</small>{/if}
{#if !draft && !busy}
  <section class="panel box studio-placeholder"><div class="empty"><Icon name="monitor" size={32}/><h3 aria-level="2">{name}</h3>
    {#if approved}<button class="btn primary" data-action="createProto" on:click={newPage}><Icon name="monitor"/><span>{add}</span></button>
    {:else}<button class="btn primary" on:click={()=>navigate('prd')}><Icon name="file-text"/><span>{en?'Open PRD':'Buka PRD'}</span></button>{/if}
  </div></section>
{/if}
{#if draft || pages.length}
  <div class="studio-bar od-row between"><nav class="context-tabs" aria-label={name}>{#each tabs as t (t[0])}<button data-action="studioTab" data-value={t[0]} aria-current={tab===t[0]?'page':undefined} on:click={()=>tab=t[0]}>{t[1]}</button>{/each}</nav></div>
  {#if !draft}
    {#each pages as p (p.id)}<button class="btn text-link" disabled={busy} on:click={()=>run(()=>load(p.id))}>{p.title}</button>{/each}
  {:else if tab==='preview'}
    <div class="ed-wrap">
      <div class="ed-toolbar panel" role="toolbar" aria-label={name}>
        <div class="ed-tool-group">
          <button class="ib ed-ib" class:active={side} data-action="edToggleLeft" aria-pressed={side} aria-label={en?'Pages and layers':'Halaman dan lapisan'} on:click={()=>side=!side}><Icon name="panel-left"/></button>
          <label class="studio-select ed-page-pick"><span class="sr">{en?'Page':'Halaman'}</span><select id="ed-page" disabled={busy} value={draft.page.id} on:change={e=>run(()=>load(e.currentTarget.value))}>{#each pages as p (p.id)}<option value={p.id}>{p.title}</option>{/each}</select></label>
          <div class="segments icons-only" role="group" aria-label="Viewport">{#each devices as d (d[0])}<button data-action="edDevice" data-value={d[0]} aria-label={d[0]} aria-pressed={device===d} on:click={()=>{device=d;zoom=0;pan=false;stopPan();}}><Icon name={d[1]}/></button>{/each}</div>
        </div>
        <div class="ed-tool-group">
          <button class="ib ed-ib ed-undo" aria-label={en?'Undo':'Urungkan'} disabled={!approved||busy||!undo.length} on:click={()=>change(undo.at(-1)!,'undo')}><Icon name="undo-2"/></button>
          <button class="ib ed-ib ed-redo" aria-label={en?'Redo':'Ulangi'} disabled={!approved||busy||!redo.length} on:click={()=>change(redo.at(-1)!,'redo')}><Icon name="rotate-cw"/></button>
        </div>
        <div class="ed-selinfo-wrap"><span id="ed-selinfo" class="ed-selinfo od-truncate">{en?'No selection':'Tidak ada pilihan'}</span></div>
        <div class="ed-tool-group ed-tool-right">
          <label class="ed-zoom-pick"><span class="sr">Zoom</span><select id="ed-zoom" bind:value={zoom}><option value={0}>{en?'Fit to screen':'Sesuaikan layar'}</option>{#each [0.5,0.75,1,1.25,1.5] as n (n)}<option value={n}>{n*100}%</option>{/each}</select></label>
          <span class="ed-zoom-label" id="ed-zoom-label">{Math.round(scale*100)}%</span>
          {#each ['minus','plus','expand'] as icon,i (icon)}
            <button class="ib ed-ib" data-action={['edZoomOut','edZoomIn','edFit'][i]} aria-label={(en?['Zoom out','Zoom in','Fit to screen']:['Perkecil','Perbesar','Sesuaikan layar'])[i]} on:click={()=>zoom=i===2?0:Math.min(2,Math.max(.2,Math.round((scale+(i ? .1 : -.1))*100)/100))}><Icon name={icon}/></button>
          {/each}
          <button class="ib ed-ib" data-action="edPan" class:active={pan} aria-pressed={pan}
            aria-label={en?'Pan tool':'Alat geser kanvas'} on:click={()=>{pan=!pan;stopPan();}}><Icon name="target"/></button>
          <button class="btn secondary compact" disabled><Icon name="pin"/><span>{en?'Comment':'Komentar'}</span></button>
          <button class="ib ed-ib" aria-label="JSON" on:click={download}><Icon name="download"/></button>
          <button class="ib ed-ib" aria-label={en?'Focus':'Fokus'} on:click={()=>focus=!focus}><Icon name="maximize-2"/></button>
          <button class="ib ed-ib" data-action="edToggleRight" class:active={inspect} aria-pressed={inspect} aria-label={en?'Inspector':'Inspektur'} on:click={()=>inspect=!inspect}><Icon name="sliders-horizontal"/></button>
        </div>
      </div>
      <div class="ed-shell" id="ed-shell" class:left-closed={!side} class:right-closed={!inspect} style:--ed-left={side?leftWidth+'px':'0px'} style:--ed-right={inspect?rightWidth+'px':'0px'}>
        <aside class="ed-left panel" aria-label={en?'Layers':'Lapisan'}>
          <div class="ed-ftabs" role="tablist" aria-label={en?'Layers':'Lapisan'}>
            {#each panels as panel (panel[0])}<button role="tab" class="ed-ftab" class:active={left===panel[0]} data-action="edLeftTab" data-value={panel[0]} aria-selected={left===panel[0]} aria-label={panel[2]} title={panel[2]} on:click={()=>left=panel[0]}><Icon name={panel[1]}/></button>{/each}
          </div>
          <div class="ed-left-body" id="ed-left-body"><div class="ed-panel-body">
            {#if left==='pages'}
              <div class="ed-lp-head"><span class="ed-caption">{en?'Pages':'Halaman'} · {pages.length}</span><button class="ib ed-ib" aria-label={add} disabled={busy||!approved} on:click={newPage}><Icon name="plus"/></button></div>
              {#each pages as p (p.id)}<button class="menu-item" disabled={busy} on:click={()=>run(()=>load(p.id))}>{p.title}</button>{/each}
            {:else if left==='components'}
      <select aria-label={en?'Type':'Jenis'} bind:value={kind}><option value="heading">{en?'Heading':'Judul'}</option><option value="text">{en?'Text':'Teks'}</option><option value="button">{en?'Button':'Tombol'}</option></select>
      <input id="layer-text" aria-label={en?'Content':'Isi'} maxlength="2048" bind:value={text} disabled={busy}/>
      <button class="btn primary" data-action="addLayer" disabled={!approved||busy||!text.trim()||layers.length>=256} on:click={()=>change([...layers,{id:crypto.randomUUID(),type:kind,text}])}>{en?'Add':'Tambah'}</button>

            {:else if left==='layers'}
              {#each layers as layer (layer.id)}<div class="od-row between"><span>{layer.text}</span><button class="ib" aria-label={en?'Remove':'Hapus'} disabled={!approved||busy} on:click={()=>change(layers.filter(x=>x.id!==layer.id))}><Icon name="x"/></button></div>{/each}
            {:else}<small>{en?'Unavailable':'Belum tersedia'}</small>{/if}
          </div></div>
        </aside>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions (ARIA window splitter requires keyboard focus and arrow keys) -->
        <div class="ed-split" data-ed-split="left" role="separator" aria-orientation="vertical"
          aria-label={en?'Resize left panel':'Ubah lebar panel kiri'} aria-controls="ed-left-body"
          aria-valuemin="196" aria-valuemax="460" aria-valuenow={leftWidth} tabindex="0"
          on:pointerdown={event=>startResize(event,'left')} on:keydown={event=>splitKey(event,'left')}></div>
        <section class="ed-canvas-pane panel" aria-label={name}>
          <div class="ed-canvas-label"><small class="od-row g4"><Icon name="shield-check" size={14}/>{en?'Isolated · Network disabled':'Terisolasi · Jaringan nonaktif'}</small><span class="ed-canvas-meta"><strong>{draft.page.title}</strong> · {device[0]} · <code>{device[2]} px</code></span></div>
          <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard scrolling) -->
          <div class="ed-viewport" id="ed-viewport" role="region" tabindex="0" aria-label="Viewport" bind:this={viewport} bind:clientWidth={width}>
            <div class="ed-artboard" id="ed-artboard" data-width={device[2]} style:width={Math.round(device[2]*scale)+'px'} style:height={Math.round(height*scale)+'px'}>
              <div class="ed-stage" id="ed-stage" style:width={device[2]+'px'} style:height={height+'px'} style:transform={'scale('+scale+')'}><div class="ed-frame" id="ed-frame" style:height={height+'px'} inert><div bind:offsetHeight={contentHeight}>{#each layers as layer (layer.id)}{#if layer.type==='heading'}<h2>{layer.text}</h2>{:else if layer.type==='button'}<button disabled>{layer.text}</button>{:else}<p>{layer.text}</p>{/if}{/each}</div></div></div>
              <div class="ed-overlay" id="ed-overlay"><div class="ed-hit" id="ed-hit" role="presentation"
                on:pointerdown={startPan} on:pointermove={movePan}
                on:lostpointercapture={event=>{if(drag?.id===event.pointerId)drag=undefined;}}></div><div id="ed-boxes"></div><div id="ed-pins"></div></div>
            </div>
          </div>
          <div class="ed-canvas-foot"><span><Icon name="target" size={14}/>{draft.page.title}</span><small>{device[0]}</small></div>
        </section>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions (ARIA window splitter requires keyboard focus and arrow keys) -->
        <div class="ed-split" data-ed-split="right" role="separator" aria-orientation="vertical"
          aria-label={en?'Resize right panel':'Ubah lebar panel kanan'} aria-controls="ed-right-body"
          aria-valuemin="196" aria-valuemax="460" aria-valuenow={rightWidth} tabindex="0"
          on:pointerdown={event=>startResize(event,'right')} on:keydown={event=>splitKey(event,'right')}></div>
        <aside class="ed-right panel" aria-label={en?'Inspector':'Inspektur'}><div class="ed-right-head"><h2>{en?'Inspector':'Inspektur'}</h2><span class="ed-right-badge">{en?'Draft':'Draf'}</span></div>
          <div class="ed-right-body" id="ed-right-body"><div class="ed-inspector"><div class="ed-page-facts"><div><small>{en?'Page':'Halaman'}</small><strong>{draft.page.title}</strong></div><div><small>{en?'Path':'Jalur'}</small><code>/{draft.page.slug}</code></div></div></div></div>
        </aside>
      </div>
    </div>
  {:else if tab==='versions'}
    <div class="panel box od-stack g16">{#each versions as v (v.id)}<div class="version-row od-cluster g12"><strong>r{v.revision}</strong><code>{v.digest.slice(0,12)}</code><button class="btn secondary" disabled={!approved||busy} on:click={()=>{if(writable())try{change(parse(JSON.parse(v.tree_json)));}catch{error=en?'Unsupported version':'Versi tidak didukung';}}}>{en?'Restore as draft':'Pulihkan sebagai draf'}</button></div>{:else}<p>{en?'No versions':'Belum ada versi'}</p>{/each}</div>
  {:else if tab==='code'}<pre><code>{JSON.stringify(draft.tree,null,2)}</code></pre>
  {:else}<div class="panel box"><p>{en?'Design controls unavailable':'Kontrol desain belum tersedia'}</p></div>{/if}
{/if}
<dialog bind:this={dialog} aria-labelledby="page-title">
  <div class="dialog-head"><h2 id="page-title">{add}</h2><DialogClose {en} /></div>
  <form on:submit|preventDefault={create}><div class="dialog-body"><div class="od-stack g12">
    {#if error}<p role="alert">{error}</p>{/if}
    <label class="od-field field"><span>{en?'Name':'Nama'}<Req {en}/></span><input id="field-name" required maxlength="100" bind:value={title}/></label>
    <label class="od-field field"><span>{en?'Path':'Jalur'}<Req {en}/></span><input id="field-path" required pattern="[a-z0-9][a-z0-9_\-]*" maxlength="80" bind:value={slug}/></label>
  </div></div><div class="dialog-foot"><button class="btn secondary" type="button" disabled={busy} on:click={()=>dialog.close()}>{en?'Cancel':'Batal'}</button><button class="btn primary" disabled={busy||!title.trim()}>{en?'Create':'Buat'}</button></div></form>
</dialog>
