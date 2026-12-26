<script lang="ts">
  // Add Skill (#184): choose a method, fetch & validate a package, then review it before anything is installed.
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import {previewImport,confirmImport,cancelImport,problemCode,type SkillCapabilities,type SkillImportReview,type SkillSummary} from './lib/api/skills';
  import {categoryLabel,skillMessage,warningText,formatBytes,encodeFiles,relativePath} from './lib/skills/skills';
  import PrdMarkdown from './PrdMarkdown.svelte';
  export let en=true;
  export let caps:SkillCapabilities|undefined;
  export let categories:readonly string[]=[];
  export let onInstalled:(s:SkillSummary,outcome:string)=>void;
  export let onCreate:()=>void;
  type Method='github'|'url'|'upload'|'local';
  let dialog:HTMLDialogElement;
  let step:'choose'|'source'|'review'='choose';
  let method:Method='github';
  let source='',busy=false,error='',candidates:string[]=[];
  let picked:{path:string;file:File}[]=[];
  let review:SkillImportReview|undefined;
  let category='general',enable=true,replace=false;
  export function open(){reset();dialog.showModal();}
  function reset(){step='choose';source='';error='';candidates=[];picked=[];review=undefined;busy=false;replace=false;}
  $: methods=[
    {key:'create',icon:'pencil',title:en?'Create custom skill':'Buat skill kustom',text:en?'Write a new skill in the editor.':'Tulis skill baru di editor.'},
    {key:'github',icon:'git-branch',title:en?'Import from GitHub':'Impor dari GitHub',text:en?'A public repository folder containing SKILL.md.':'Folder repositori publik yang berisi SKILL.md.'},
    {key:'url',icon:'globe',title:en?'Import from URL':'Impor dari URL',text:en?'A direct https:// link to a SKILL.md document.':'Tautan https:// langsung ke dokumen SKILL.md.'},
    {key:'upload',icon:'upload',title:en?'Upload skill':'Unggah skill',text:en?'A SKILL.md file or a skill folder from this computer.':'File SKILL.md atau folder skill dari komputer ini.'},
    ...(caps?.import.local?[{key:'local',icon:'folder',title:en?'Server folder':'Folder server',text:en?'A folder on the Crewbit server (not on this computer).':'Folder di server Crewbit (bukan di komputer ini).'}]:[])
  ];
  function pick(key:string){
    error='';candidates=[];
    if(key==='create'){dialog.close();onCreate();return;}
    method=key as Method;step='source';
  }
  function onFiles(e:Event,folder:boolean){
    const list=[...((e.currentTarget as HTMLInputElement).files??[])];
    picked=list.map(f=>({path:folder?relativePath(f):f.name,file:f})).filter(p=>!/(^|\/)(\.git|\.DS_Store)(\/|$)/.test(p.path));
    error='';
  }
  async function run(url?:string){
    if(busy)return;
    busy=true;error='';candidates=[];
    try{
      if(url!==undefined)source=url;
      const req=method==='upload'?{kind:'upload' as const,files:await encodeFiles(picked)}
        :method==='local'?{kind:'local' as const,path:source.trim()}:{kind:method,url:source.trim()};
      review=await previewImport(req);
      category=review.category;replace=false;
      enable=!review.has_scripts;
      step='review';
    }catch(e){
      const p=problemCode(e);error=skillMessage(p.code,en);candidates=p.candidates;
    }finally{busy=false;}
  }
  $: ex=review?.existing;
  $: blocked=!!ex&&(ex.origin!=='imported'||ex.same_content);
  $: canInstall=!!review&&!busy&&!blocked&&(!ex||replace);
  async function install(){
    if(!review||!canInstall)return;
    busy=true;error='';
    try{
      const r=await confirmImport(review.token,{category,enabled:enable,replace});
      const done=r;review=undefined;dialog.close();onInstalled(done.skill,done.outcome);
    }catch(e){error=skillMessage(problemCode(e).code,en);}finally{busy=false;}
  }
  async function cancel(){
    if(review){const t=review.token;review=undefined;void cancelImport(t).catch(()=>undefined);}
    if(dialog.open)dialog.close();
  }
  const sourceText=(r:SkillImportReview)=>({github:'GitHub',url:'URL',upload:en?'Upload':'Unggahan',local:en?'Server folder':'Folder server'} as Record<string,string>)[r.source_kind]??r.source_kind;
</script>
<dialog class="wide full-mobile sk-dialog" bind:this={dialog} aria-labelledby="sk-add-title" on:cancel={e=>{if(busy){e.preventDefault();return;}void cancel();}} on:close={()=>{if(review)void cancel();}}>
  <div class="dialog-head"><h2 id="sk-add-title">{step==='review'?(en?'Review import':'Tinjau impor'):(en?'Add Skill':'Tambah Skill')}</h2><DialogClose {en} disabled={busy}/></div>
  <div class="dialog-body"><div class="od-stack g16">
    {#if step==='choose'}
      <p class="muted">{en?'Skills are reusable instructions for your Crew. Imported content is reviewed before it is saved and is never run automatically.':'Skill adalah instruksi yang dapat digunakan ulang oleh Crew Anda. Konten impor ditinjau sebelum disimpan dan tidak pernah dijalankan otomatis.'}</p>
      <div class="sk-methods">{#each methods as m (m.key)}
        <button type="button" class="sk-method" data-action="skMethod" data-value={m.key} on:click={()=>pick(m.key)}>
          <span class="tile-icon planned"><Icon name={m.icon} size={19}/></span>
          <span class="od-field g4"><strong>{m.title}</strong><small>{m.text}</small></span>
          <Icon name="chevron-right" size={16}/>
        </button>
      {/each}</div>
    {:else if step==='source'}
      {#if method==='github'}
        <label class="od-field field">{en?'GitHub URL':'URL GitHub'}
          <input id="sk-source" type="url" inputmode="url" autocomplete="off" placeholder="https://github.com/owner/repo/tree/main/skills/name" bind:value={source} disabled={busy}/>
          <small class="muted">{en?'Public repositories only. The exact commit is recorded as the source revision.':'Hanya repositori publik. Commit yang tepat dicatat sebagai revisi sumber.'}</small></label>
      {:else if method==='url'}
        <label class="od-field field">{en?'Document URL (https)':'URL dokumen (https)'}
          <input id="sk-source" type="url" inputmode="url" autocomplete="off" placeholder="https://example.com/my-skill/SKILL.md" bind:value={source} disabled={busy}/>
          <small class="muted">{en?'Only the SKILL.md document is fetched. Private and local network addresses are blocked.':'Hanya dokumen SKILL.md yang diambil. Alamat jaringan privat dan lokal diblokir.'}</small></label>
      {:else if method==='upload'}
        <div class="od-field field"><span>{en?'Files from this computer':'File dari komputer ini'}</span>
          <div class="od-cluster g8">
            <label class="btn secondary compact"><Icon name="file-text" size={15}/><span>{en?'Choose SKILL.md / files':'Pilih SKILL.md / file'}</span><input class="sr" id="sk-files" type="file" multiple on:change={e=>onFiles(e,false)} disabled={busy}/></label>
            <label class="btn secondary compact"><Icon name="folder" size={15}/><span>{en?'Choose skill folder':'Pilih folder skill'}</span><input class="sr" id="sk-folder" type="file" webkitdirectory on:change={e=>onFiles(e,true)} disabled={busy}/></label>
          </div>
          <small class="muted" data-sk-picked>{picked.length?(en?`${picked.length} file(s) selected`:`${picked.length} file dipilih`):(en?'Nothing selected yet.':'Belum ada yang dipilih.')}</small></div>
      {:else}
        <label class="od-field field">{en?'Folder on the Crewbit server':'Folder di server Crewbit'}
          <input id="sk-source" autocomplete="off" placeholder="/path/to/skill-folder" bind:value={source} disabled={busy}/>
          <small class="muted">{en?'This is a path on the machine running Crewbit, not on your browser’s computer. Allowed folders:':'Ini adalah path di mesin yang menjalankan Crewbit, bukan di komputer browser Anda. Folder yang diizinkan:'} {(caps?.import.local_roots??[]).join(', ')}</small></label>
      {/if}
      {#if error}<p role="alert" class="sk-error" data-sk-error>{error}</p>{/if}
      {#if candidates.length}
        <div class="od-stack g8"><small class="muted">{en?'Skills found here — pick one:':'Skill ditemukan di sini — pilih salah satu:'}</small>
          {#each candidates as c (c)}<button type="button" class="btn quiet compact sk-candidate" data-action="skCandidate" disabled={busy} on:click={()=>run(c)}><Icon name="sparkles" size={14}/><span class="od-truncate">{c.replace(/^https:\/\/github\.com\//,'')}</span></button>{/each}
        </div>
      {/if}
    {:else if review}
      <dl class="sk-facts">
        <dt>{en?'Name':'Nama'}</dt><dd data-sk-review="name">{review.name} <code>{review.slug}</code></dd>
        <dt>{en?'Description':'Deskripsi'}</dt><dd>{review.description}</dd>
        <dt>{en?'Source':'Sumber'}</dt><dd data-sk-review="source">{sourceText(review)} · <span class="od-wrap">{review.source_ref}</span></dd>
        {#if review.source_revision}<dt>{en?'Source revision':'Revisi sumber'}</dt><dd><code data-sk-review="revision">{review.source_revision.slice(0,12)}</code></dd>{/if}
        <dt>{en?'Category':'Kategori'}</dt><dd><select id="sk-review-category" bind:value={category} disabled={busy}>{#each categories as c (c)}<option value={c}>{categoryLabel(c,en)}</option>{/each}</select></dd>
        <dt>{en?'Scripts':'Skrip'}</dt><dd data-sk-review="scripts">{review.has_scripts?(en?'Included — never run automatically':'Disertakan — tidak pernah dijalankan otomatis'):(en?'None':'Tidak ada')}</dd>
        <dt>{en?'Files':'File'}</dt><dd>{review.files.length+1} · {formatBytes(review.total_bytes)}</dd>
      </dl>
      <ul class="sk-files" aria-label={en?'Package files':'File paket'}>
        <li><Icon name="file-text" size={14}/><span>SKILL.md</span></li>
        {#each review.files as f (f.path)}<li><Icon name={f.is_script?'terminal':'file-text'} size={14}/><span class="od-truncate">{f.path}</span><small>{formatBytes(f.size)}</small>{#if f.is_script}<span class="pill warning">{en?'script':'skrip'}</span>{/if}</li>{/each}
      </ul>
      {#each review.warnings as w (w)}<p class="sk-warn" role="note" data-sk-warning={w}><Icon name="triangle-alert" size={16}/><span>{warningText(w,en)}</span></p>{/each}
      <p class="sk-warn muted" role="note"><Icon name="shield-alert" size={16}/><span>{en?'Imported instructions are untrusted. They cannot grant permissions, tools or credentials, or override your rules.':'Instruksi impor tidak tepercaya. Instruksi tidak dapat memberi izin, tool, atau kredensial, atau mengesampingkan aturan Anda.'}</span></p>
      <details><summary>{en?'Instructions preview':'Pratinjau instruksi'}</summary><div class="sk-preview"><PrdMarkdown outputId="sk-review-md" source={review.instructions_preview} {en}/></div></details>
      {#if ex}
        <p class="sk-warn" role="alert" data-sk-existing={ex.origin}>
          <Icon name="info" size={16}/><span>
          {#if ex.origin!=='imported'}{en?'A skill with this name already exists and cannot be replaced by an import.':'Skill dengan nama ini sudah ada dan tidak dapat diganti oleh impor.'}
          {:else if ex.same_content}{en?'This exact content is already installed.':'Konten yang sama persis sudah terpasang.'}
          {:else}{en?'An imported skill with this name is installed. Importing adds a new revision only if you confirm the update below.':'Skill impor dengan nama ini sudah terpasang. Impor hanya menambah revisi baru jika Anda menyetujui pembaruan di bawah.'}{/if}</span></p>
        {#if ex.origin==='imported'&&!ex.same_content}<label class="od-row g8"><input type="checkbox" id="sk-replace" bind:checked={replace}/><span>{en?'Replace the installed content with this revision':'Ganti konten terpasang dengan revisi ini'}</span></label>{/if}
      {/if}
      <label class="od-row g8"><input type="checkbox" id="sk-enable" bind:checked={enable} disabled={busy}/><span>{en?'Enable after import':'Aktifkan setelah impor'}</span></label>
      {#if error}<p role="alert" class="sk-error" data-sk-error>{error}</p>{/if}
    {/if}
  </div></div>
  <div class="dialog-foot">
    {#if step==='choose'}
      <button type="button" class="btn secondary" on:click={()=>dialog.close()}>{en?'Close':'Tutup'}</button>
    {:else if step==='source'}
      <button type="button" class="btn secondary" disabled={busy} on:click={()=>{step='choose';error='';candidates=[];}}>{en?'Back':'Kembali'}</button>
      <button type="button" class="btn primary" data-action="skReview" disabled={busy||(method==='upload'?!picked.length:!source.trim())} on:click={()=>run()}>{#if busy}<Icon name="loader-circle" size={15}/>{/if}<span>{busy?(en?'Fetching…':'Mengambil…'):(en?'Review':'Tinjau')}</span></button>
    {:else}
      <button type="button" class="btn secondary" data-action="skImportCancel" disabled={busy} on:click={cancel}>{en?'Cancel':'Batal'}</button>
      <button type="button" class="btn primary" data-action="skImportConfirm" disabled={!canInstall} on:click={install}><span>{ex&&replace?(en?'Update skill':'Perbarui skill'):(en?'Import skill':'Impor skill')}</span></button>
    {/if}
  </div>
</dialog>
