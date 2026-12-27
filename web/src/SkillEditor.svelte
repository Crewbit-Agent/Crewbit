<script lang="ts">
  import Req from './Req.svelte';
  // Custom Skill editor (#184): structured fields; the server composes and validates SKILL.md.
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import PrdMarkdown from './PrdMarkdown.svelte';
  import {createSkill,editSkill,getSkill,problemCode,type SkillSummary} from './lib/api/skills';
  import {categoryLabel,skillMessage,slugify} from './lib/skills/skills';
  export let en=true;
  export let categories:readonly string[]=[];
  export let onSaved:(s:SkillSummary,created:boolean)=>void;
  let dialog:HTMLDialogElement;
  let id:string|undefined,baseRevision=0,slug='';
  let name='',description='',category='general',instructions='';
  let initial='';
  let busy=false,loading=false,tab:'edit'|'preview'='edit';
  let errors:Record<string,string>={},general='';
  const snapshot=()=>JSON.stringify([name,description,category,instructions]);
  export async function open(skill?:SkillSummary){
    id=skill?.id;slug=skill?.slug??'';askDiscard=false;errors={};general='';tab='edit';
    name=skill?.name??'';description=skill?.description??'';category=skill?.category??'general';instructions='';baseRevision=skill?.revision??0;
    initial=snapshot();dialog.showModal();
    if(skill){
      loading=true;
      try{
        const d=await getSkill(skill.id);
        baseRevision=d.revision;instructions=bodyOf(d.skill_md);initial=snapshot();
      }catch(e){general=skillMessage(problemCode(e).code,en);}finally{loading=false;}
    }
  }
  /** Body text after the frontmatter (display only; the server remains authoritative). */
  const bodyOf=(md:string)=>{const m=md.replace(/\r\n/g,'\n').match(/^---\n[\s\S]*?\n---\n?/);return (m?md.replace(/\r\n/g,'\n').slice(m[0].length):md).replace(/^\n+/,'').trimEnd();};
  $: autoSlug=id?slug:slugify(name);
  $: preview='---\nname: '+(autoSlug||'…')+'\ndescription: '+JSON.stringify(description.trim())+'\n---\n\n'+instructions;
  function fieldFor(f:string){return f==='body'?'instructions':f;}
  async function save(){
    if(busy||loading)return;
    busy=true;errors={};general='';
    try{
      const fields={name,description,category,instructions,...(id?{base_revision:baseRevision}:{})};
      const s=id?await editSkill(id,fields):await createSkill(fields);
      initial=snapshot();dialog.close();onSaved(s,!id);
    }catch(e){
      const p=problemCode(e),msg=skillMessage(p.code,en);
      if(p.field&&['name','description','category','body'].includes(p.field))errors={[fieldFor(p.field)]:msg};else general=msg;
    }finally{busy=false;}
  }
  function guard(e:Event){
    if(busy){e.preventDefault();return;}
    if(snapshot()!==initial){e.preventDefault();askDiscard=true;}
  }
  let askDiscard=false;
  function discard(){askDiscard=false;initial=snapshot();dialog.close();}
</script>
<dialog class="wide full-mobile sk-dialog" bind:this={dialog} aria-labelledby="sk-edit-title" on:cancel={guard}>
  <div class="dialog-head"><h2 id="sk-edit-title">{id?(en?'Edit skill':'Sunting skill'):(en?'New custom skill':'Skill kustom baru')}</h2><DialogClose {en} disabled={busy}/></div>
  <form on:submit|preventDefault={save}>
    <div class="dialog-body"><div class="od-stack g16">
      {#if askDiscard}
        <p class="sk-warn" role="alert" data-sk-discard><Icon name="triangle-alert" size={16}/><span>{en?'You have unsaved changes.':'Ada perubahan yang belum disimpan.'}</span>
          <button type="button" class="btn quiet compact" on:click={()=>askDiscard=false}>{en?'Keep editing':'Lanjut menyunting'}</button>
          <button type="button" class="btn secondary compact danger" data-action="skDiscard" on:click={discard}>{en?'Discard':'Buang'}</button></p>
      {/if}
      {#if general}<p role="alert" class="sk-error" data-sk-error>{general}</p>{/if}
      <label class="od-field field"><span>{en?'Name':'Nama'}<Req {en}/></span>
        <input required maxlength="100" id="sk-name" bind:value={name} disabled={busy||loading} aria-invalid={!!errors.name} aria-describedby="sk-name-hint"/>
        <small id="sk-name-hint" class="muted">{en?'Identifier':'Pengenal'}: <code>{autoSlug||'—'}</code>{id?(en?' (fixed)':' (tetap)'):''}</small>
        {#if errors.name}<small class="sk-error" role="alert">{errors.name}</small>{/if}</label>
      <label class="od-field field"><span>{en?'Description (what it does and when to use it)':'Deskripsi (fungsi dan kapan digunakan)'}<Req {en}/></span>
        <textarea required rows="3" maxlength="1024" id="sk-description" bind:value={description} disabled={busy||loading} aria-invalid={!!errors.description}></textarea>
        <small class="muted">{description.length}/1024</small>
        {#if errors.description}<small class="sk-error" role="alert">{errors.description}</small>{/if}</label>
      <label class="od-field field">{en?'Category':'Kategori'}
        <select id="sk-category" bind:value={category} disabled={busy||loading}>{#each categories as c (c)}<option value={c}>{categoryLabel(c,en)}</option>{/each}</select>
        {#if errors.category}<small class="sk-error" role="alert">{errors.category}</small>{/if}</label>
      <div class="od-field field"><div class="od-cluster between"><label for="sk-instructions">{en?'Instructions (Markdown)':'Instruksi (Markdown)'}<Req {en}/></label>
        <div class="segments" role="group" aria-label={en?'Editor view':'Tampilan editor'}>
          <button type="button" data-action="skTab" data-value="edit" aria-pressed={tab==='edit'} on:click={()=>tab='edit'}>{en?'Edit':'Sunting'}</button>
          <button type="button" data-action="skTab" data-value="preview" aria-pressed={tab==='preview'} on:click={()=>tab='preview'}>{en?'Preview':'Pratinjau'}</button></div></div>
        {#if tab==='edit'}
          <textarea required rows="14" id="sk-instructions" class="sk-mono" bind:value={instructions} disabled={busy||loading} aria-invalid={!!errors.instructions}></textarea>
        {:else}
          <div class="sk-preview" data-sk-preview><PrdMarkdown outputId="sk-edit-md" source={instructions} {en}/><details><summary>SKILL.md</summary><pre>{preview}</pre></details></div>
        {/if}
        {#if errors.instructions}<small class="sk-error" role="alert">{errors.instructions}</small>{/if}
        <small class="muted">{en?'The SKILL.md frontmatter (name, description) is generated and validated when you save.':'Frontmatter SKILL.md (name, description) dibuat dan divalidasi saat Anda menyimpan.'}</small></div>
    </div></div>
    <div class="dialog-foot">
      <button type="button" class="btn secondary" data-action="skEditCancel" disabled={busy} on:click={()=>dialog.requestClose()}>{en?'Cancel':'Batal'}</button>
      <button class="btn primary" data-action="skSave" disabled={busy||loading||!name.trim()||!description.trim()||!instructions.trim()}>{#if busy}<Icon name="loader-circle" size={15}/>{/if}<span>{en?'Save skill':'Simpan skill'}</span></button>
    </div>
  </form>
</dialog>
