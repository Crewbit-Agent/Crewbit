<script lang="ts">
  // Workspace → Skills (#184): one registry of Built-in, Imported and Custom skills.
  import {onMount,onDestroy} from 'svelte';
  import Icon from './Icon.svelte';
  import SkillIcon from './SkillIcon.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import SkillAdd from './SkillAdd.svelte';
  import SkillEditor from './SkillEditor.svelte';
  import SkillInspect from './SkillInspect.svelte';
  import {AuthApiError,hasSessionToken} from './lib/api/auth';
  import {listSkills,skillCapabilities,setSkillEnabled,duplicateSkill,removeSkill,skillExportUrl,problemCode,
    type SkillSummary,type SkillList,type SkillCapabilities} from './lib/api/skills';
  import {categoryLabel,originLabel,skillMessage} from './lib/skills/skills';
  export let locale:'en'|'id';
  export let reauth:()=>void;
  $: en=locale==='en';
  let data:SkillList|undefined,caps:SkillCapabilities|undefined;
  let loading=true,error='',notice='',noticeTimer:ReturnType<typeof setTimeout>|undefined;
  let query='',origin='',category='',state='';
  let toggling:Record<string,boolean>={},busy=false,menuFor='';
  let add:SkillAdd,editor:SkillEditor,inspect:SkillInspect,confirm:ConfirmDialog;
  let searchTimer:ReturnType<typeof setTimeout>|undefined,seq=0;
  const fail=(e:unknown)=>{if(e instanceof AuthApiError&&e.status===401){reauth();return '';}return skillMessage(problemCode(e).code,en);};
  async function load(){
    const mine=++seq;
    try{
      const r=await listSkills({q:query,origin:origin||undefined,category:category||undefined,enabled:state===''?undefined:state==='enabled'});
      if(mine===seq){data=r;error='';}
    }catch(e){if(mine===seq)error=fail(e);}finally{if(mine===seq)loading=false;}
  }
  onMount(()=>{void load();skillCapabilities().then(c=>caps=c).catch(()=>undefined);});
  onDestroy(()=>{clearTimeout(searchTimer);clearTimeout(noticeTimer);});
  function refilter(){clearTimeout(searchTimer);searchTimer=setTimeout(()=>void load(),180);}
  function say(text:string){notice=text;clearTimeout(noticeTimer);noticeTimer=setTimeout(()=>notice='',5000);}
  $: isFiltered=!!(query.trim()||origin||category||state);
  function reset(){query='';origin='';category='';state='';void load();}
  /** A reload drops the in-memory CSRF token: writes need a fresh sign-in (same rule as the other pages). */
  const writable=()=>{if(hasSessionToken())return true;reauth();return false;};
  async function toggle(s:SkillSummary){
    if(toggling[s.id]||!writable())return;
    toggling={...toggling,[s.id]:true};
    try{const u=await setSkillEnabled(s.id,!s.enabled);await load();say(u.enabled?(en?`${u.name} enabled.`:`${u.name} diaktifkan.`):(en?`${u.name} disabled.`:`${u.name} dinonaktifkan.`));}
    catch(e){error=fail(e);}finally{const t={...toggling};delete t[s.id];toggling=t;}
  }
  async function dup(s:SkillSummary){
    menuFor='';if(!writable())return;busy=true;
    try{const c=await duplicateSkill(s.id);await load();say(en?`Created custom copy “${c.name}”.`:`Salinan kustom “${c.name}” dibuat.`);}
    catch(e){error=fail(e);}finally{busy=false;}
  }
  async function remove(s:SkillSummary){
    menuFor='';if(s.origin==='builtin'||!writable())return;
    await confirm.ask({
      title:en?'Delete Skill?':'Hapus Skill?',danger:true,confirm:en?'Delete Skill':'Hapus Skill',busyLabel:en?'Deleting…':'Menghapus…',
      lines:[en?`Are you sure you want to delete "${s.name}"? This action cannot be undone.`:`Yakin ingin menghapus "${s.name}"? Tindakan ini tidak dapat dibatalkan.`],
      action:async()=>{
        try{await removeSkill(s.id);}catch(e){throw new Error(skillMessage(problemCode(e).code,en),{cause:e});}
        await load();say(en?`Deleted “${s.name}”.`:`“${s.name}” dihapus.`);
      }});
  }
  function exportSkill(s:SkillSummary){
    menuFor='';
    const a=document.createElement('a');a.href=skillExportUrl(s.id);a.download=s.slug+'.zip';document.body.append(a);a.click();a.remove();
  }
  function installed(s:SkillSummary,outcome:string){
    void load();
    say(outcome==='unchanged'?(en?`“${s.name}” is already up to date.`:`“${s.name}” sudah terbaru.`)
      :outcome==='updated'?(en?`Updated “${s.name}” to revision ${s.revision}.`:`“${s.name}” diperbarui ke revisi ${s.revision}.`)
      :(en?`Imported “${s.name}”.`:`“${s.name}” diimpor.`));
  }
  function saved(s:SkillSummary,created:boolean){void load();say(created?(en?`Created “${s.name}”.`:`“${s.name}” dibuat.`):(en?`Saved “${s.name}”.`:`“${s.name}” disimpan.`));}
  function onWindow(e:Event){if(menuFor&&!(e.target as Element|null)?.closest('.sk-menu-wrap'))menuFor='';}
  function onKey(e:KeyboardEvent){if(e.key==='Escape'&&menuFor){const id=menuFor;menuFor='';document.querySelector<HTMLElement>(`[data-skill-menu="${id}"]`)?.focus();}}
  $: counts=data?.counts;
  $: categories=data?.categories??[];
  $: chips=[['','All','Semua',counts?.total??0],['builtin','Built-in','Bawaan',counts?.builtin??0],['imported','Imported','Impor',counts?.imported??0],['custom','Custom','Kustom',counts?.custom??0]] as const;
</script>
<svelte:window on:click={onWindow} on:keydown={onKey}/>
<div class="k-library aw-page sk-page" data-skills-page>
  <div class="page-heading od-cluster between g12">
    <div class="od-field g4"><div class="od-row g12"><h1 tabindex="-1">Skills</h1><span class="count neutral k-total" data-skill-total>{counts?.total??'—'}</span></div>
      <p class="muted">{en?'Reusable expertise for your Crew: instructions, procedures and resources. Skills grant no permissions.':'Keahlian yang dapat digunakan ulang oleh Crew Anda: instruksi, prosedur, dan sumber daya. Skill tidak memberi izin.'}</p></div>
    <div class="od-cluster g8"><button class="btn primary" data-action="skAdd" disabled={loading||busy} on:click={()=>{if(writable())add.open();}}><Icon name="plus"/><span>{en?'Add Skill':'Tambah Skill'}</span></button></div>
  </div>
  {#if data||loading}<div class="aw-status-strip" role="group" aria-label={en?'Origin':'Asal'}>
    {#each chips as [key,enLabel,idLabel,n] (key)}
      <button type="button" class="aw-stat-chip" class:on={origin===key} data-action="skOrigin" data-value={key||'all'} aria-pressed={origin===key} on:click={()=>{origin=key;void load();}}><span>{en?enLabel:idLabel}</span><b class="num" data-skill-count={key||'all'}>{n}</b></button>
    {/each}
  </div>{/if}
  {#if data||loading}<div class="toolbar k-toolbar od-cluster">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{en?'Search skills':'Cari skill'}</span><input type="search" id="sk-query" placeholder={en?'Search skills':'Cari skill'} autocomplete="off" bind:value={query} on:input={refilter}/></label>
    <label class="drop"><Icon name="layers" size={16}/><span class="sr">{en?'Category':'Kategori'}</span><select id="sk-category-filter" bind:value={category} on:change={()=>void load()}><option value="">{en?'All categories':'Semua kategori'}</option>{#each categories as c (c)}<option value={c}>{categoryLabel(c,en)}</option>{/each}</select><Icon name="chevron-down" size={14}/></label>
    <label class="drop"><Icon name="circle-dot" size={16}/><span class="sr">Status</span><select id="sk-state-filter" bind:value={state} on:change={()=>void load()}><option value="">{en?'All statuses':'Semua status'}</option><option value="enabled">{en?'Enabled':'Aktif'}</option><option value="disabled">{en?'Disabled':'Nonaktif'}</option></select><Icon name="chevron-down" size={14}/></label>
    <span class="od-fill"></span>
    {#if isFiltered}<button type="button" class="btn quiet compact" data-action="skReset" on:click={reset}><Icon name="rotate-ccw" size={15}/><span>{en?'Clear filters':'Hapus filter'}</span></button>{/if}
  </div>{/if}
  <div id="sk-results" aria-live="polite">
    {#if notice}<p class="sk-notice" role="status" data-sk-notice>{notice}</p>{/if}
    {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if error&&!data}<section class="panel"><div class="empty" role="alert" data-sk-load-error><span class="tile-icon warning"><Icon name="triangle-alert" size={22}/></span><h3 aria-level="2">{en?'Skills could not be loaded':'Skill tidak dapat dimuat'}</h3><p>{error}</p><button class="btn secondary" on:click={()=>{loading=true;void load();}}><Icon name="rotate-ccw"/><span>{en?'Retry':'Coba lagi'}</span></button></div></section>
    {:else if data}
      {#if error}<p role="alert" class="sk-error">{error}</p>{/if}
      {#if !data.items.length}
        <section class="panel"><div class="empty" data-sk-empty><span class="tile-icon neutral"><Icon name="sparkles" size={22}/></span>
          <h3 aria-level="2">{isFiltered?(en?'No skills match these filters':'Tidak ada skill yang cocok'):(en?'No skills yet':'Belum ada skill')}</h3>
          <p>{isFiltered?(en?'Clear the filters or add a new skill.':'Hapus filter atau tambahkan skill baru.'):(en?'Create a custom skill or import one to get started.':'Buat skill kustom atau impor satu untuk memulai.')}</p>
          {#if isFiltered}<button class="btn secondary" on:click={reset}><Icon name="rotate-ccw"/><span>{en?'Clear filters':'Hapus filter'}</span></button>{:else}<button class="btn secondary" on:click={()=>add.open()}><Icon name="plus"/><span>{en?'Add Skill':'Tambah Skill'}</span></button>{/if}
        </div></section>
      {:else}
        <div class="aw-grid">
          {#each data.items as s (s.id)}
            <article class="panel aw-card sk-card" class:sk-off={!s.enabled} data-skill-card={s.slug} data-skill-origin={s.origin} data-skill-enabled={s.enabled}>
              <div class="aw-card-main sk-card-main">
                <span class="aw-card-top">
                  <span class="sk-glyph-wrap"><SkillIcon slug={s.slug} category={s.category}/></span>
                  <span class="od-field od-fill g4"><strong class="od-clamp-2">{s.name}</strong><small>{categoryLabel(s.category,en)}</small></span>
                  <span class="sk-menu-wrap">
                    <button type="button" class="ib compact" data-action="skMenu" data-skill-menu={s.id} aria-haspopup="menu" aria-expanded={menuFor===s.id} aria-label={(en?'Actions: ':'Aksi: ')+s.name} title={en?'Actions':'Aksi'} on:click={()=>menuFor=menuFor===s.id?'':s.id}><Icon name="ellipsis" size={18}/></button>
                    {#if menuFor===s.id}
                      <div class="sk-menu" role="menu" aria-label={en?'Skill actions':'Aksi skill'}>
                        <button type="button" role="menuitem" class="menu-item" data-action="skInspect" on:click={()=>{menuFor='';inspect.open(s.id);}}><Icon name="eye" size={16}/><span>{en?'Inspect':'Periksa'}</span></button>
                        {#if s.origin==='custom'}<button type="button" role="menuitem" class="menu-item" data-action="skEdit" on:click={()=>{menuFor='';if(writable())void editor.open(s);}}><Icon name="pencil" size={16}/><span>{en?'Edit':'Sunting'}</span></button>{/if}
                        <button type="button" role="menuitem" class="menu-item" data-action="skDuplicate" disabled={busy} on:click={()=>dup(s)}><Icon name="copy" size={16}/><span>{en?'Duplicate':'Duplikat'}</span></button>
                        <button type="button" role="menuitem" class="menu-item" data-action="skExport" on:click={()=>exportSkill(s)}><Icon name="download" size={16}/><span>{en?'Export':'Ekspor'}</span></button>
                        <hr/>{#if s.origin==='builtin'}<button type="button" role="menuitem" class="menu-item sk-locked" data-action="skDelete" aria-disabled="true" aria-describedby={'sk-lock-'+s.id} title={en?'Built-in skills cannot be deleted.':'Skill bawaan tidak dapat dihapus.'}><Icon name="lock" size={16}/><span>{en?'Delete':'Hapus'}</span><span id={'sk-lock-'+s.id} class="sr-only">{en?'Built-in skills cannot be deleted.':'Skill bawaan tidak dapat dihapus.'}</span></button>{:else}<button type="button" role="menuitem" class="menu-item sk-danger" data-action="skDelete" disabled={busy} on:click={()=>remove(s)}><Icon name="trash-2" size={16}/><span>{en?'Delete':'Hapus'}</span></button>{/if}
                      </div>
                    {/if}
                  </span>
                </span>
                <button type="button" class="sk-open" data-action="skOpen" on:click={()=>inspect.open(s.id)}>
                  <span class="sk-desc od-clamp-3">{s.description}</span>
                </button>
                <span class="aw-card-meta">
                  <span class={'pill '+(s.origin==='builtin'?'neutral':s.origin==='imported'?'info':'planned')}>{originLabel(s.origin,en)}</span>
                  {#if s.has_scripts}<span class="pill warning" title={en?'Contains scripts that Crewbit never runs automatically':'Berisi skrip yang tidak pernah dijalankan otomatis'}><Icon name="terminal" size={13}/>{en?'scripts':'skrip'}</span>{/if}
                                  </span>
              </div>
              <div class="aw-card-foot">
                <span class="small" data-skill-state>{s.enabled?(en?'Enabled':'Aktif'):(en?'Disabled':'Nonaktif')}</span><span class="aw-fill"></span>
                <button type="button" role="switch" class="ig-switch" aria-checked={s.enabled} aria-label={(en?'Enabled: ':'Aktif: ')+s.name} data-action="skToggle" disabled={!!toggling[s.id]} on:click={()=>toggle(s)}><span class="switch"></span></button>
              </div>
            </article>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</div>
<ConfirmDialog {en} bind:this={confirm}/>
<SkillAdd {en} {caps} {categories} onInstalled={installed} onCreate={()=>void editor.open()} bind:this={add}/>
<SkillEditor {en} {categories} onSaved={saved} bind:this={editor}/>
<SkillInspect {en} bind:this={inspect}/>
