<script lang="ts">
  // Skill inspection (#184): identity, origin, revision, real instructions, resources and security notes.
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import PrdMarkdown from './PrdMarkdown.svelte';
  import {getSkill,skillFile,problemCode,type SkillDetail,type SkillFile} from './lib/api/skills';
  import {categoryLabel,originLabel,skillMessage,formatBytes} from './lib/skills/skills';
  export let en=true;
  let dialog:HTMLDialogElement;
  let detail:SkillDetail|undefined,error='',loading=false;
  let shown:SkillFile|undefined,shownError='',fileBusy='';
  export async function open(id:string){
    detail=undefined;error='';shown=undefined;shownError='';loading=true;dialog.showModal();
    try{detail=await getSkill(id);}catch(e){error=skillMessage(problemCode(e).code,en);}finally{loading=false;}
  }
  async function view(path:string){
    if(!detail)return;
    fileBusy=path;shownError='';
    try{shown=await skillFile(detail.id,path);}catch(e){shownError=skillMessage(problemCode(e).code,en);}finally{fileBusy='';}
  }
  const date=(ms:number)=>new Date(ms).toLocaleString(en?'en':'id');
  const sourceKind=(k:string|null|undefined,o:string)=>o==='builtin'?(en?'Shipped with Crewbit':'Disertakan bersama Crewbit'):({github:'GitHub',url:'URL',upload:en?'Upload':'Unggahan',local:en?'Server folder':'Folder server',duplicate:en?'Duplicated skill':'Skill hasil duplikasi','legacy-draft':en?'Earlier local draft':'Draf lokal sebelumnya'} as Record<string,string>)[k??'']??(en?'Created in Crewbit':'Dibuat di Crewbit');
</script>
<dialog class="wide full-mobile sk-dialog" bind:this={dialog} aria-labelledby="sk-inspect-title">
  <div class="dialog-head"><h2 id="sk-inspect-title">{detail?.name??(en?'Skill':'Skill')}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g16">
    {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if error}<p role="alert" class="sk-error">{error}</p>
    {:else if detail}
      <dl class="sk-facts" data-sk-inspect={detail.id}>
        <dt>{en?'Identifier':'Pengenal'}</dt><dd><code>{detail.slug}</code></dd>
        <dt>{en?'Origin':'Asal'}</dt><dd>{originLabel(detail.origin,en)}</dd>
        <dt>{en?'Category':'Kategori'}</dt><dd>{categoryLabel(detail.category,en)}</dd>
        <dt>{en?'Status':'Status'}</dt><dd>{detail.enabled?(en?'Enabled':'Aktif'):(en?'Disabled':'Nonaktif')}</dd>
        <dt>{en?'Revision':'Revisi'}</dt><dd>#{detail.revision} · <code title={detail.digest}>{detail.digest.slice(0,12)}</code></dd>
        <dt>{en?'Source':'Sumber'}</dt><dd>{sourceKind(detail.source_kind,detail.origin)}{#if detail.origin==='imported'&&detail.source_ref} · <span class="od-wrap">{detail.source_ref}</span>{/if}{#if detail.source_revision} · <code>{detail.source_revision.slice(0,12)}</code>{/if}</dd>
        <dt>{en?'Created':'Dibuat'}</dt><dd>{date(detail.created_at)}</dd>
        <dt>{en?'Modified':'Diubah'}</dt><dd>{date(detail.updated_at)}</dd>
        <dt>{en?'Description':'Deskripsi'}</dt><dd>{detail.description}</dd>
        <dt>{en?'Crew assignments':'Penugasan Crew'}</dt><dd class="muted">{en?'Assigning skills to Crew Members arrives with Functional Crew Management; none exist yet.':'Penugasan skill ke Crew Member hadir bersama Functional Crew Management; belum ada.'}</dd>
      </dl>
      <p class="sk-warn muted" role="note"><Icon name="shield-alert" size={16}/><span>{en?'A skill is reusable instructions. It grants no permissions, tools or credentials and cannot override your rules, approvals or repository governance.':'Skill adalah instruksi yang dapat digunakan ulang. Skill tidak memberi izin, tool, atau kredensial dan tidak dapat mengesampingkan aturan, persetujuan, atau tata kelola repositori Anda.'}</span></p>
      {#if detail.has_scripts}<p class="sk-warn" role="note" data-sk-warning="contains_scripts"><Icon name="triangle-alert" size={16}/><span>{en?'Includes script files. Crewbit never runs them automatically.':'Menyertakan file skrip. Crewbit tidak pernah menjalankannya otomatis.'}</span></p>{/if}
      <section class="od-stack g8"><h3 aria-level="2">{en?'Instructions':'Instruksi'}</h3>
        <div class="sk-preview" data-sk-instructions><PrdMarkdown outputId="sk-inspect-md" source={detail.skill_md.replace(/^---\n[\s\S]*?\n---\n?/,'')} {en}/></div>
        <details><summary>SKILL.md</summary><pre class="sk-raw" data-sk-raw>{detail.skill_md}</pre></details></section>
      <section class="od-stack g8"><h3 aria-level="2">{en?'Supporting files':'File pendukung'} ({detail.files.length})</h3>
        {#if detail.files.length}
          <ul class="sk-files">{#each detail.files as f (f.path)}
            <li><Icon name={f.is_script?'terminal':'file-text'} size={14}/><button type="button" class="aw-agent-link od-truncate" data-action="skFile" data-value={f.path} disabled={fileBusy===f.path} on:click={()=>view(f.path)}>{f.path}</button><small>{formatBytes(f.size)}</small>{#if f.is_script}<span class="pill warning">{en?'script':'skrip'}</span>{/if}</li>
          {/each}</ul>
          {#if shownError}<p role="alert" class="sk-error">{shownError}</p>{/if}
          {#if shown}<div class="od-stack g4"><strong>{shown.path}</strong>{#if shown.binary}<p class="muted">{en?'Binary file — not displayed.':'File biner — tidak ditampilkan.'}</p>{:else}<pre class="sk-raw" data-sk-file>{shown.text}</pre>{/if}</div>{/if}
        {:else}<p class="muted">{en?'This skill is a single SKILL.md document.':'Skill ini hanya berupa satu dokumen SKILL.md.'}</p>{/if}</section>
      <section class="od-stack g8"><h3 aria-level="2">{en?'Revisions':'Revisi'}</h3>
        <ul class="sk-files">{#each detail.revisions as r (r.revision)}<li><span>#{r.revision}</span><code>{r.digest.slice(0,12)}</code><small>{date(r.created_at)}</small></li>{/each}</ul></section>
    {/if}
  </div></div>
  <div class="dialog-foot"><button type="button" class="btn secondary" on:click={()=>dialog.close()}>{en?'Close':'Tutup'}</button></div>
</dialog>
