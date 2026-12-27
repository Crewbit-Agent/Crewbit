<script lang="ts">
  // Workspace → Crew (#186): persistent Crew Members with identity, organisation, Engine/Brain references and Skills.
  // Readiness is computed by the backend from integration evidence; nothing here claims activity that did not happen.
  import {onMount,onDestroy,tick} from 'svelte';
  import Icon from './Icon.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import FloatingMenu from './FloatingMenu.svelte';
  import DialogClose from './DialogClose.svelte';
  import Req from './Req.svelte';
  import ChoiceList from './ChoiceList.svelte';
  import type {Choice} from './lib/choices';
  import SkillPicker from './SkillPicker.svelte';
  import {compactState,kindTitle} from './integrationCatalog';
  import {AuthApiError,hasSessionToken,listIntegrations,searchIntegrationModels,type Integration} from './lib/api/auth';
  import {listSkills,type SkillSummary} from './lib/api/skills';
  import {listCrew,getCrew,createCrew,editCrew,removeCrew,setCrewEnabled,setCrewArchived,duplicateCrew,crewActivity,assignCrewSkill,unassignCrewSkill,
    crewProblem,crewMessage,reasonText,readinessLabel,readinessTone,DEFAULT_ROLE,ENGINE_KINDS,BRAIN_KINDS,NOTIFY_KINDS,
    type CrewDetail,type CrewActivity,type CrewFields} from './lib/api/crew';
  export let locale:'en'|'id';
  export let reauth:()=>void;
  $: en=locale==='en';
  let rows:CrewDetail[]=[],loading=true,error='',notice='',noticeTimer:ReturnType<typeof setTimeout>|undefined;
  let query='',role='',engineKind='',state='',archivedView=false,seq=0,searchTimer:ReturnType<typeof setTimeout>|undefined;
  let menuFor='',triggers:Record<string,HTMLButtonElement>={},busy=false,toggling:Record<string,boolean>={};
  let confirm:ConfirmDialog;
  let integrations:Integration[]=[],skillCatalog:SkillSummary[]=[];
  const fail=(e:unknown)=>{if(e instanceof AuthApiError&&e.status===401){reauth();return '';}return crewMessage(crewProblem(e).code,en);};
  const say=(m:string)=>{notice=m;clearTimeout(noticeTimer);noticeTimer=setTimeout(()=>notice='',6000);};
  const writable=()=>{if(hasSessionToken())return true;reauth();return false;};
  async function load(){
    const mine=++seq;
    try{
      const r=await listCrew({q:query,role:role||undefined,engine_kind:engineKind||undefined,enabled:state==='enabled'?true:state==='disabled'?false:undefined,archived:archivedView});
      if(mine===seq){rows=r.items;error='';}
    }catch(e){if(mine===seq)error=fail(e);}finally{if(mine===seq)loading=false;}
  }
  async function loadRefs(){
    try{integrations=(await listIntegrations()).items;}catch{integrations=[];}
    try{skillCatalog=(await listSkills({})).items;}catch{skillCatalog=[];}
  }
  onMount(()=>{void load();void loadRefs();});
  onDestroy(()=>{clearTimeout(searchTimer);clearTimeout(noticeTimer);});
  const refilter=()=>{clearTimeout(searchTimer);searchTimer=setTimeout(()=>void load(),200);};
  $: isFiltered=!!(query.trim()||role||engineKind||state);
  const reset=()=>{query='';role='';engineKind='';state='';void load();};
  $: roles=[...new Set(rows.map(r=>r.role))].sort();
  $: engines=integrations.filter(i=>ENGINE_KINDS.includes(i.kind));
  $: brains=integrations.filter(i=>BRAIN_KINDS.includes(i.kind));
  const intName=(id:string|null|undefined)=>{const i=integrations.find(x=>x.id===id);return i?(i.name||kindTitle(i.kind)):'';};
  const nameOf=(id:string|null|undefined)=>rows.find(r=>r.id===id)?.name??'';
  async function toggle(m:CrewDetail){
    if(toggling[m.id]||!writable())return;
    toggling={...toggling,[m.id]:true};
    try{const u=await setCrewEnabled(m.id,!m.enabled);await load();say(u.enabled?(en?`${u.name} enabled.`:`${u.name} diaktifkan.`):(en?`${u.name} disabled.`:`${u.name} dinonaktifkan.`));}
    catch(e){error=fail(e);}finally{const t={...toggling};delete t[m.id];toggling=t;}
  }
  const closeMenu=(restore:boolean)=>{const id=menuFor;menuFor='';if(restore)triggers[id]?.focus();};
  async function dup(m:CrewDetail){
    menuFor='';if(!writable())return;busy=true;
    try{const c=await duplicateCrew(m.id);await load();say(en?`Created “${c.name}”.`:`“${c.name}” dibuat.`);}catch(e){error=fail(e);}finally{busy=false;}
  }
  async function archive(m:CrewDetail,archived:boolean){
    menuFor='';if(!writable())return;busy=true;
    try{await setCrewArchived(m.id,archived);await load();say(archived?(en?`Archived “${m.name}”.`:`“${m.name}” diarsipkan.`):(en?`Restored “${m.name}”.`:`“${m.name}” dipulihkan.`));}
    catch(e){error=fail(e);}finally{busy=false;}
  }
  async function remove(m:CrewDetail){
    menuFor='';if(!writable())return;
    await confirm.ask({title:en?'Delete Crew Member?':'Hapus Crew Member?',danger:true,confirm:en?'Delete Crew Member':'Hapus Crew Member',busyLabel:en?'Deleting…':'Menghapus…',
      lines:[en?`Are you sure you want to delete "${m.name}"? Skill assignments are removed; recorded history stays in the audit trail. This cannot be undone.`:`Yakin ingin menghapus "${m.name}"? Penetapan Skill dihapus; riwayat tetap ada di jejak audit. Tindakan ini tidak dapat dibatalkan.`],
      action:async()=>{try{await removeCrew(m.id);}catch(e){throw new Error(crewMessage(crewProblem(e).code,en),{cause:e});}await load();say(en?`Deleted “${m.name}”.`:`“${m.name}” dihapus.`);}});
  }

  // ---- editor ----
  let editor:HTMLDialogElement,editing:CrewDetail|undefined,saving=false,formError='',errs:Record<string,string>={};
  let f={name:'',avatar:'',description:'',responsibilities:'',objectives:'',instructions:'',engine:'',brainMode:'none',brain:'',model:'',manager:'',channel:''};
  let picked=new Set<string>(),modelHits:string[]=[],modelTimer:ReturnType<typeof setTimeout>|undefined;
  function openEditor(m?:CrewDetail){
    if(!writable())return;void loadRefs();menuFor='';editing=m;formError='';errs={};modelHits=[];
    f={name:m?.name??'',avatar:m?.avatar??'',description:m?.description??'',responsibilities:m?.responsibilities??'',objectives:m?.objectives??'',instructions:m?.instructions??'',
      engine:m?.engine_integration_id??'',brainMode:m?.brain_mode??'none',brain:m?.brain_integration_id??'',model:m?.brain_model??'',manager:m?.manager_id??'',channel:m?.report_channel_integration_id??''};
    picked=new Set(m?.skills.map(s=>s.skill_id)??[]);
    editor.showModal();
  }
  function findModels(){
    clearTimeout(modelTimer);modelHits=[];
    if(f.brainMode!=='integration'||!f.brain)return;
    modelTimer=setTimeout(async()=>{try{modelHits=(await searchIntegrationModels(f.brain,f.model)).models;}catch{modelHits=[];}},250);
  }
  const FIELD_ORDER=['name','responsibilities','brain_integration_id','brain_model'];
  const FIELD_ID:Record<string,string>={name:'cr-name',avatar:'cr-avatar',description:'cr-description',responsibilities:'cr-responsibilities',objectives:'cr-objectives',instructions:'cr-instructions',
    engine_integration_id:'cr-engine-field',brain_mode:'cr-brain-mode',brain_integration_id:'cr-brain-field',brain_model:'cr-model',manager_id:'cr-manager',report_channel_integration_id:'cr-channel-field'};
  /** Mirrors what the backend rejects, so the indicators and the messages agree with the real validation. */
  function validate():Record<string,string>{
    const e:Record<string,string>={};
    if(!f.name.trim())e.name=crewMessage('CREW_NAME_REQUIRED',en);
    if(!f.responsibilities.trim())e.responsibilities=crewMessage('CREW_RESPONSIBILITIES_REQUIRED',en);
    if(f.brainMode==='integration'){
      if(!f.brain)e.brain_integration_id=crewMessage('CREW_BRAIN_PROVIDER_REQUIRED',en);
      if(!f.model.trim())e.brain_model=crewMessage('CREW_MODEL_REQUIRED',en);
    }
    return e;
  }
  async function focusFirst(){
    await tick();
    const key=[...FIELD_ORDER,...Object.keys(errs)].find(k=>errs[k]);
    const host=key?editor.querySelector<HTMLElement>('#'+(FIELD_ID[key]??'cr-name')):null;
    (host?.matches('input,select,textarea')?host:host?.querySelector<HTMLElement>('input,select,textarea'))?.focus();
  }
  async function save(){
    if(saving)return;
    errs=validate();formError='';
    if(Object.keys(errs).length){await focusFirst();return;}
    saving=true;
    const body:CrewFields={name:f.name,avatar:f.avatar,description:f.description,responsibilities:f.responsibilities,objectives:f.objectives,instructions:f.instructions,
      engine_integration_id:f.engine,brain_mode:f.brainMode as CrewFields['brain_mode'],brain_integration_id:f.brainMode==='integration'?f.brain:'',brain_model:f.brainMode==='integration'?f.model:'',manager_id:f.manager,report_channel_integration_id:f.channel};
    try{
      const m=editing?await editCrew(editing.id,body,editing.row_version):await createCrew(body);
      const have=new Set(editing?.skills.map(s=>s.skill_id)??[]);
      for(const id of picked)if(!have.has(id))await assignCrewSkill(m.id,id);
      for(const id of have)if(!picked.has(id))await unassignCrewSkill(m.id,id);
      editor.close();await load();say(editing?(en?`Saved “${m.name}”.`:`“${m.name}” disimpan.`):(en?`Created “${m.name}”.`:`“${m.name}” dibuat.`));
    }catch(e){const p=crewProblem(e);if(p.status===401){reauth();}else{const msg=crewMessage(p.code,en);if(p.field)errs={[p.field]:msg};formError=msg;await focusFirst();}}
    finally{saving=false;}
  }
  // Engine / Brain / report channel choices come from the real integration instances.
  const stateOf=(i:Integration)=>compactState(i,en);
  function engineProblem(i:Integration|undefined):string{
    if(!i)return '';
    if(!i.enabled||i.status==='disabled'||i.status==='unavailable')return en?'Engine unavailable':'Engine tidak tersedia';
    if(i.error_code&&/auth/i.test(i.error_code))return en?'Authentication required':'Autentikasi diperlukan';
    if(!(i.details as Record<string,unknown>|undefined)?.execution_ready)return en?'Execution verification required':'Verifikasi eksekusi diperlukan';
    return '';
  }
  $: engineChoices=[{value:'',label:en?'Not assigned':'Belum ditetapkan'},...engines.map(i=>({value:i.id,label:i.name||kindTitle(i.kind),detail:stateOf(i).label,kind:i.kind}))] as Choice[];
  $: brainChoices=brains.map(i=>({value:i.id,label:i.name||kindTitle(i.kind),detail:stateOf(i).label,kind:i.kind})) as Choice[];
  const eligible=(i:Integration)=>NOTIFY_KINDS.includes(i.kind)&&i.enabled&&(i.config as Record<string,unknown>)?.notify_alerts===true&&i.status!=='unavailable';
  $: channelChoices=[{value:'',label:en?'Notification In-app':'Notifikasi In-app',detail:en?'Crewbit notification center':'Pusat notifikasi Crewbit',kind:'in-app'},
    ...integrations.filter(i=>eligible(i)||i.id===f.channel).map(i=>({value:i.id,label:i.name||kindTitle(i.kind),detail:stateOf(i).label,kind:i.kind,
      note:eligible(i)?undefined:(en?'Unavailable — reports use Notification In-app':'Tidak tersedia — laporan memakai Notifikasi In-app')}))] as Choice[];

  function channelLine(d:CrewDetail):string{
    if(!d.report_channel_integration_id)return en?'Notification In-app':'Notifikasi In-app';
    const i=integrations.find(x=>x.id===d.report_channel_integration_id);
    return (i?(i.name||kindTitle(i.kind)):'—')+(i&&eligible(i)?'':(en?' (unavailable; In-app is used)':' (tidak tersedia; In-app dipakai)'));
  }
  // ---- inspect ----
  let inspectDlg:HTMLDialogElement,detail:CrewDetail|undefined,history:CrewActivity[]=[];
  async function inspect(m:CrewDetail){
    menuFor='';detail=m;history=[];inspectDlg.showModal();
    try{[detail,history]=[await getCrew(m.id),(await crewActivity(m.id)).items];}catch(e){error=fail(e);}
  }
  const when=(t:number)=>new Intl.DateTimeFormat(locale,{dateStyle:'medium',timeStyle:'short'}).format(t);
  const actionLabel=(a:string)=>a.replace('crew.','').replace(/_/g,' ');
  const source=(s:string)=>({human:en?'Created by the owner':'Dibuat oleh pemilik',duplicated:en?'Duplicated':'Duplikat',crew_recruited:en?'Recruited by Crew':'Direkrut oleh Crew'} as Record<string,string>)[s]??s;
</script>
<div class="k-library aw-page sk-page" data-crew-page>
  <div class="page-heading od-cluster between g12">
    <div class="od-field g4"><div class="od-row g12"><h1 tabindex="-1">Crew</h1><span class="count neutral k-total" data-crew-total>{rows.length}</span></div>
      <p class="muted">{en?'Your AI workforce. Each Crew Member has an identity, an Engine, a Brain, Skills and a place in the organisation. Assigning a Skill grants no permission.':'Tenaga kerja AI Anda. Setiap Crew Member punya identitas, Engine, Brain, Skill, dan posisi dalam organisasi. Menetapkan Skill tidak memberi izin.'}</p></div>
    <div class="od-cluster g8"><button class="btn primary" data-action="crNew" disabled={loading||busy} on:click={()=>openEditor()}><Icon name="plus"/><span>{en?'Create Crew Member':'Buat Crew Member'}</span></button></div>
  </div>
  <div class="toolbar k-toolbar od-cluster">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{en?'Search Crew':'Cari Crew'}</span><input type="search" id="cr-query" placeholder={en?'Search Crew by name, role or description':'Cari Crew berdasarkan nama, peran, atau deskripsi'} autocomplete="off" bind:value={query} on:input={refilter}/></label>
    <label class="drop"><Icon name="users" size={16}/><span class="sr">{en?'Role':'Peran'}</span><select id="cr-role" bind:value={role} on:change={()=>void load()}><option value="">{en?'All roles':'Semua peran'}</option>{#each roles as r (r)}<option value={r}>{r}</option>{/each}</select></label>
    <label class="drop"><Icon name="server" size={16}/><span class="sr">Engine</span><select id="cr-engine" bind:value={engineKind} on:change={()=>void load()}><option value="">{en?'All Engines':'Semua Engine'}</option>{#each ENGINE_KINDS as k (k)}<option value={k}>{k}</option>{/each}</select></label>
    <label class="drop"><Icon name="circle-dot" size={16}/><span class="sr">Status</span><select id="cr-state" bind:value={state} on:change={()=>void load()}><option value="">{en?'All statuses':'Semua status'}</option><option value="enabled">{en?'Enabled':'Aktif'}</option><option value="disabled">{en?'Disabled':'Nonaktif'}</option></select></label>
    <label class="drop"><Icon name="archive" size={16}/><span class="sr">{en?'Show':'Tampilkan'}</span><select id="cr-archived" bind:value={archivedView} on:change={()=>void load()}><option value={false}>{en?'Active':'Aktif'}</option><option value={true}>{en?'Archived':'Diarsipkan'}</option></select></label>
    <span class="od-fill"></span>
    {#if isFiltered}<button type="button" class="btn quiet compact" data-action="crReset" on:click={reset}><Icon name="rotate-ccw" size={15}/><span>{en?'Clear filters':'Hapus filter'}</span></button>{/if}
  </div>
  <div id="cr-results" aria-live="polite">
    {#if notice}<p class="sk-notice" role="status" data-cr-notice>{notice}</p>{/if}
    {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if error&&!rows.length}<section class="panel"><div class="empty" role="alert"><span class="tile-icon warning"><Icon name="triangle-alert" size={22}/></span><h3 aria-level="2">{en?'Crew could not be loaded':'Crew tidak dapat dimuat'}</h3><p>{error}</p><button class="btn secondary" on:click={()=>{loading=true;void load();}}><Icon name="refresh-cw"/><span>{en?'Retry':'Coba lagi'}</span></button></div></section>
    {:else}
      {#if error}<p role="alert" class="sk-error">{error}</p>{/if}
      {#if !rows.length}
        <section class="panel"><div class="empty" data-cr-empty><span class="tile-icon neutral"><Icon name="bot" size={22}/></span>
          <h3 aria-level="2">{isFiltered?(en?'No Crew Members match these filters':'Tidak ada Crew Member yang cocok'):archivedView?(en?'No archived Crew Members':'Belum ada Crew Member terarsip'):(en?'No Crew Members yet':'Belum ada Crew Member')}</h3>
          <p>{isFiltered?(en?'Clear the filters or create a new Crew Member.':'Hapus filter atau buat Crew Member baru.'):(en?'Create your first Crew Member to start building your workforce. Nothing is created automatically.':'Buat Crew Member pertama Anda untuk mulai membangun tenaga kerja. Tidak ada yang dibuat otomatis.')}</p>
          {#if isFiltered}<button class="btn secondary" on:click={reset}><Icon name="rotate-ccw"/><span>{en?'Clear filters':'Hapus filter'}</span></button>{:else if !archivedView}<button class="btn secondary" on:click={()=>openEditor()}><Icon name="plus"/><span>{en?'Create Crew Member':'Buat Crew Member'}</span></button>{/if}
        </div></section>
      {:else}
        <div class="aw-grid">
          {#each rows as m (m.id)}
            <article class="panel aw-card sk-card" class:sk-off={!m.enabled} data-crew-card={m.id} data-crew-name={m.name} data-crew-readiness={m.readiness.state}>
              <div class="aw-card-main sk-card-main">
                <span class="aw-card-top">
                  <span class="sk-glyph-wrap">{#if m.avatar}<span class="cr-avatar" aria-hidden="true">{m.avatar}</span>{:else}<Icon name="bot" size={36}/>{/if}</span>
                  <span class="od-field od-fill g4"><strong class="od-clamp-2">{m.name}</strong><small>{m.role!==DEFAULT_ROLE?m.role:(en?'Crew Member':'Crew Member')}</small></span>
                  <span class="sk-menu-wrap">
                    <button type="button" class="ib compact" data-action="crMenu" data-crew-menu={m.id} bind:this={triggers[m.id]} aria-haspopup="menu" aria-expanded={menuFor===m.id} aria-label={(en?'Actions: ':'Aksi: ')+m.name} title={en?'Actions':'Aksi'} on:click={()=>menuFor=menuFor===m.id?'':m.id}><Icon name="ellipsis" size={18}/></button>
                    {#if menuFor===m.id&&triggers[m.id]}
                      <FloatingMenu anchor={triggers[m.id]!} cls="sk-menu" label={en?'Crew Member actions':'Aksi Crew Member'} on:close={e=>closeMenu(e.detail.restore)}>
                        <button type="button" role="menuitem" class="menu-item" data-action="crInspect" on:click={()=>void inspect(m)}><Icon name="eye" size={16}/><span>{en?'Inspect':'Periksa'}</span></button>
                        {#if !archivedView}<button type="button" role="menuitem" class="menu-item" data-action="crEdit" on:click={()=>openEditor(m)}><Icon name="pencil" size={16}/><span>{en?'Edit':'Sunting'}</span></button>
                        <button type="button" role="menuitem" class="menu-item" data-action="crDuplicate" disabled={busy} on:click={()=>void dup(m)}><Icon name="copy" size={16}/><span>{en?'Duplicate':'Duplikat'}</span></button>{/if}
                        <hr/>
                        <button type="button" role="menuitem" class="menu-item" data-action="crArchive" disabled={busy} on:click={()=>void archive(m,!archivedView)}><Icon name={archivedView?'archive-restore':'archive'} size={16}/><span>{archivedView?(en?'Restore':'Pulihkan'):(en?'Archive':'Arsipkan')}</span></button>
                        <button type="button" role="menuitem" class="menu-item sk-danger" data-action="crDelete" disabled={busy} on:click={()=>void remove(m)}><Icon name="trash-2" size={16}/><span>{en?'Delete':'Hapus'}</span></button>
                      </FloatingMenu>
                    {/if}
                  </span>
                </span>
                <button type="button" class="sk-open" data-action="crOpen" on:click={()=>void inspect(m)}><span class="sk-desc od-clamp-3">{m.description||(en?'No description.':'Belum ada deskripsi.')}</span></button>
                <span class="aw-card-meta">
                  <span class={'pill '+readinessTone(m.readiness.state)} data-crew-state>{readinessLabel(m.readiness.state,en)}</span>
                  {#if m.engine_integration_id}<span class="pill neutral">{intName(m.engine_integration_id)||'Engine'}</span>{/if}
                  {#if m.skills.length}<span class="pill neutral">{m.skills.length} {en?'Skills':'Skill'}</span>{/if}
                  {#if m.manager_id}<span class="pill neutral">{en?'Reports to':'Melapor ke'} {nameOf(m.manager_id)||'…'}</span>{/if}
                </span>
              </div>
              <div class="aw-card-foot od-row between"><span class="small">{m.enabled?(en?'Enabled':'Aktif'):(en?'Disabled':'Nonaktif')}</span>
                <button type="button" role="switch" class="ig-switch" aria-checked={m.enabled} aria-label={(en?'Enabled: ':'Aktif: ')+m.name} data-action="crToggle" disabled={!!toggling[m.id]||archivedView} on:click={()=>void toggle(m)}><span class="switch"></span></button></div>
            </article>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</div>

<dialog class="wide full-mobile sk-dialog" bind:this={editor} aria-labelledby="cr-edit-title">
  <div class="dialog-head"><h2 id="cr-edit-title">{editing?(en?'Edit Crew Member':'Sunting Crew Member'):(en?'Create Crew Member':'Buat Crew Member')}</h2><DialogClose {en} disabled={saving}/></div>
  <form on:submit|preventDefault={save} novalidate>
    <div class="dialog-body"><div class="od-stack g16">
      {#if formError}<p role="alert" class="sk-error" data-cr-error>{formError}</p>{/if}
      <fieldset class="od-stack g12 cr-section"><legend>{en?'General':'Umum'}</legend>
        <div class="cr-row">
          <label class="od-field field"><span>{en?'Name':'Nama'}<Req {en}/></span><input maxlength="80" id="cr-name" bind:value={f.name} disabled={saving} aria-required="true" aria-invalid={!!errs.name} aria-describedby={errs.name?'cr-name-err':undefined}/>
            {#if errs.name}<small class="cr-err" id="cr-name-err" role="alert">{errs.name}</small>{/if}</label>
          <label class="od-field field">Avatar<input maxlength="8" id="cr-avatar" placeholder="AB" bind:value={f.avatar} disabled={saving}/></label>
        </div>
        <label class="od-field field">{en?'Description':'Deskripsi'}<textarea rows="2" maxlength="600" id="cr-description" bind:value={f.description} disabled={saving}></textarea></label>
        <label class="od-field field"><span>{en?'Responsibilities':'Tanggung jawab'}<Req {en}/></span><textarea rows="3" maxlength="4000" id="cr-responsibilities" bind:value={f.responsibilities} disabled={saving} aria-required="true" aria-invalid={!!errs.responsibilities} aria-describedby={errs.responsibilities?'cr-resp-err':undefined}></textarea>
          {#if errs.responsibilities}<small class="cr-err" id="cr-resp-err" role="alert">{errs.responsibilities}</small>{/if}</label>
        <label class="od-field field">{en?'Objectives':'Sasaran'}<textarea rows="2" maxlength="4000" id="cr-objectives" bind:value={f.objectives} disabled={saving}></textarea></label>
        <label class="od-field field">{en?'Instructions':'Instruksi'}<textarea rows="3" maxlength="16000" id="cr-instructions" bind:value={f.instructions} disabled={saving}></textarea></label>
      </fieldset>
      <div class="od-field field"><span id="cr-engine-label">Engine</span>
        <div id="cr-engine-field"><ChoiceList name="engine" label="Engine" options={engineChoices} bind:value={f.engine} disabled={saving} describedby="cr-engine-note"/></div>
        {#if !engines.length}<small class="cr-warn" id="cr-engine-note">{en?'Engine not configured.':'Engine belum dikonfigurasi.'} <a href="#/integrations">{en?'Set up an Engine':'Siapkan Engine'}</a></small>
        {:else if f.engine&&engineProblem(integrations.find(i=>i.id===f.engine))}<small class="cr-warn" id="cr-engine-note" data-engine-problem>{engineProblem(integrations.find(i=>i.id===f.engine))}</small>{/if}
      </div>
      <label class="od-field field">Brain
        <select id="cr-brain-mode" bind:value={f.brainMode} disabled={saving} on:change={findModels}><option value="none">{en?'Not configured':'Belum dikonfigurasi'}</option><option value="integration">{en?'A configured provider':'Penyedia yang dikonfigurasi'}</option><option value="engine_managed">{en?'Managed by the Engine':'Dikelola oleh Engine'}</option></select></label>
      {#if f.brainMode==='integration'}
        <div class="od-field field"><span>{en?'Provider':'Penyedia'}<Req {en}/></span>
          <div id="cr-brain-field">{#if brainChoices.length}<ChoiceList name="brain" label={en?'Brain provider':'Penyedia Brain'} options={brainChoices} bind:value={f.brain} disabled={saving} invalid={!!errs.brain_integration_id} describedby={errs.brain_integration_id?'cr-brain-err':undefined}/>
            {:else}<small class="cr-warn">{en?'No Brain provider configured.':'Belum ada penyedia Brain.'} <a href="#/integrations">{en?'Set up a provider':'Siapkan penyedia'}</a></small>{/if}</div>
          {#if errs.brain_integration_id}<small class="cr-err" id="cr-brain-err" role="alert">{errs.brain_integration_id}</small>{/if}</div>
        <label class="od-field field"><span>{en?'Model':'Model'}<Req {en}/></span><input id="cr-model" list="cr-model-list" autocomplete="off" bind:value={f.model} disabled={saving||!f.brain} on:input={findModels} aria-required="true" aria-invalid={!!errs.brain_model} aria-describedby={errs.brain_model?'cr-model-err':undefined}/><datalist id="cr-model-list">{#each modelHits as mo (mo)}<option value={mo}></option>{/each}</datalist>
          {#if errs.brain_model}<small class="cr-err" id="cr-model-err" role="alert">{errs.brain_model}</small>{/if}</label>
      {/if}
      <label class="od-field field">{en?'Reports to':'Melapor ke'}
        <select id="cr-manager" bind:value={f.manager} disabled={saving}><option value="">{en?'Owner':'Pemilik'}</option>{#each rows.filter(r=>r.id!==editing?.id&&!r.archived_at) as r (r.id)}<option value={r.id}>{r.name}</option>{/each}</select>
        {#if errs.manager_id}<small class="cr-err" role="alert">{errs.manager_id}</small>{/if}</label>
      <div class="od-field field"><span>{en?'Send reports via':'Kirim laporan melalui'}</span>
        <div id="cr-channel-field"><ChoiceList name="channel" label={en?'Report channel':'Kanal laporan'} options={channelChoices} bind:value={f.channel} disabled={saving}/></div>
        {#if errs.report_channel_integration_id}<small class="cr-err" role="alert">{errs.report_channel_integration_id}</small>{/if}</div>
      <SkillPicker catalog={skillCatalog} bind:picked {en} disabled={saving}/>
    </div></div>
    <div class="dialog-foot"><button type="button" class="btn quiet" disabled={saving} on:click={()=>editor.close()}>{en?'Cancel':'Batal'}</button><button class="btn primary" data-action="crSave" disabled={saving}>{saving?(en?'Saving…':'Menyimpan…'):(en?'Save':'Simpan')}</button></div>
  </form>
</dialog>

<dialog class="wide full-mobile sk-dialog" bind:this={inspectDlg} aria-labelledby="cr-inspect-title">
  {#if detail}
  <div class="dialog-head"><h2 id="cr-inspect-title">{detail.name}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g16" data-crew-inspect>
    <p class="muted">{[detail.role!==DEFAULT_ROLE?detail.role:'',detail.description].filter(Boolean).join(' · ')}</p>
    <section class="od-stack g8"><h3>{en?'Readiness':'Kesiapan'}</h3>
      <p><span class={'pill '+readinessTone(detail.readiness.state)}>{readinessLabel(detail.readiness.state,en)}</span> <small class="muted">{en?'Configuration only; it says nothing about current activity.':'Hanya konfigurasi; tidak menunjukkan aktivitas saat ini.'}</small></p>
      {#if detail.readiness.reasons.length}<ul data-crew-reasons>{#each detail.readiness.reasons as r (r.code)}<li data-reason={r.code}>{reasonText(r.code,en)} {#if r.fix!==""}· {/if}{#if r.fix==='integrations'}<a href="#/integrations">{en?'Open Integrations':'Buka Integrasi'}</a>{:else if r.fix==='skills'}<a href="#/skills">{en?'Open Skills':'Buka Skill'}</a>{/if}</li>{/each}</ul>{/if}</section>
    <section class="od-stack g8"><h3>Engine &amp; Brain</h3>
      <p>Engine: {intName(detail.engine_integration_id)||(en?'Not assigned':'Belum ditetapkan')}</p>
      <p>Brain: {detail.brain_mode==='engine_managed'?(en?'Managed by the Engine':'Dikelola oleh Engine'):detail.brain_mode==='integration'?(intName(detail.brain_integration_id)||'—')+' · '+(detail.brain_model??'—'):(en?'Not configured':'Belum dikonfigurasi')}</p></section>
    <section class="od-stack g8"><h3>Skills ({detail.skills.length})</h3>
      {#if detail.skills.length}<ul>{#each detail.skills as s (s.skill_id)}<li>{s.name} <small class="muted">{s.origin} · r{s.pinned_revision}{s.stale?(en?' · newer revision available':' · revisi lebih baru tersedia'):''}{s.enabled?'':(en?' · disabled':' · nonaktif')}</small></li>{/each}</ul>{:else}<p class="muted">{en?'No Skills assigned.':'Belum ada Skill.'}</p>{/if}</section>
    <section class="od-stack g8"><h3>{en?'Organization':'Organisasi'}</h3>
      <p>{en?'Reports to':'Melapor ke'}: {nameOf(detail.manager_id)||(en?'the owner':'pemilik')}</p>
      <p>{en?'Direct reports':'Bawahan langsung'}: {detail.direct_reports.length?detail.direct_reports.map(nameOf).join(', '):'—'}</p>
      <p>{en?'Reports via':'Laporan melalui'}: {channelLine(detail)}</p>
      <p>{source(detail.creation_source)} · {when(detail.created_at)}</p></section>
    <section class="od-stack g8"><h3>{en?'Activity':'Aktivitas'}</h3>
      {#if history.length}<ul data-crew-activity>{#each history as a (a.id)}<li>{when(a.occurred_at)} · {actionLabel(a.action)} <small class="muted">({a.actor_type})</small></li>{/each}</ul>{:else}<p class="muted">{en?'No recorded activity.':'Belum ada aktivitas tercatat.'}</p>{/if}</section>
  </div></div>
  <div class="dialog-foot"><button type="button" class="btn quiet" on:click={()=>inspectDlg.close()}>{en?'Close':'Tutup'}</button><button type="button" class="btn secondary" data-action="crInspectEdit" on:click={()=>{const d=detail;inspectDlg.close();if(d&&!d.archived_at)openEditor(d);}}><Icon name="pencil"/><span>{en?'Edit':'Sunting'}</span></button></div>
  {/if}
</dialog>
<ConfirmDialog {en} bind:this={confirm}/>
