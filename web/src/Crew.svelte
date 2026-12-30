<script lang="ts">
  // Workspace → Crew (#186): persistent Crew Members with identity, organisation, Engine/Brain references and Skills.
  // Readiness is computed by the backend from integration evidence; nothing here claims activity that did not happen.
  import {onMount,onDestroy,tick} from 'svelte';
  import {stashCrewDraft,takeCrewDraft,dropCrewDraft,requestIntegrationsFocus} from './lib/crewDraft';
  import Icon from './Icon.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import FloatingMenu from './FloatingMenu.svelte';
  import DialogClose from './DialogClose.svelte';
  import Req from './Req.svelte';
  import CrewAvatar from './CrewAvatar.svelte';
  import CrewRun from './CrewRun.svelte';
  import {takeOpen} from './lib/deeplink';
  import {listRequests} from './lib/api/recruitment';
  import {pendingRecruitDraft} from './lib/recruitDraft';
  import CrewExecHistory from './CrewExecHistory.svelte';
  import Combobox from './Combobox.svelte';
  import type {Choice} from './lib/choices';
  import SkillPicker from './SkillPicker.svelte';
  import {compactState,kindTitle,brainTitle,instanceLabel} from './integrationCatalog';
  import {AuthApiError,hasSessionToken,listIntegrations,listProjects,searchIntegrationModels,type Integration} from './lib/api/auth';
  import {listSkills,type SkillSummary} from './lib/api/skills';
  import {listSchedules,dutyLabel,dutyTone,modeLabel,type ScheduleItem} from './lib/api/crewSchedule';
  import {listAssigned,contLabel,contTone,codeText,type AssignedTask} from './lib/api/taskContinuity';
  import {listCrew,getCrew,createCrew,editCrew,removeCrew,setCrewEnabled,setCrewArchived,duplicateCrew,crewActivity,crewCompatibility,fallbackText,compatLabel,type CrewCompat,assignCrewSkill,unassignCrewSkill,
    crewProblem,crewMessage,reasonText,readinessLabel,readinessTone,DEFAULT_ROLE,ENGINE_KINDS,BRAIN_KINDS,NOTIFY_KINDS,
    type CrewDetail,type CrewActivity,type CrewFields,listExecutions,execStateLabel,type CrewExecution} from './lib/api/crew';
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
  /** Which Crew Members have a queued/running execution right now (backend state only). Polled only while one exists. */
  let activeBy:Record<string,CrewExecution>={},activeTimer:ReturnType<typeof setTimeout>|undefined,run:CrewRun;
  async function loadActive(){
    clearTimeout(activeTimer);
    try{
      const r=await Promise.all([listExecutions({state:'running',limit:200}),listExecutions({state:'queued',limit:200})]);
      const m:Record<string,CrewExecution>={};for(const e of [...r[1].items,...r[0].items])if(e.crew_id)m[e.crew_id]=e;
      activeBy=m;
    }catch{/* keep the last known state; the next load retries */}
    if(Object.keys(activeBy).length)activeTimer=setTimeout(()=>void loadActive(),4000);
  }
  /** Operating mode and duty state per Crew Member (read-only here; configured under Crew → Schedule). */
  let schedBy:Record<string,ScheduleItem>={},schedLoaded=false,schedTimer:ReturnType<typeof setInterval>|undefined;
  async function loadSched(){
    try{
      const m:Record<string,ScheduleItem>={};
      for(let off=0;off<1000;){const r=await listSchedules({offset:off,limit:100});for(const i of r.items)m[i.crew.id]=i;off+=r.items.length;if(!r.items.length||off>=r.total)break;}
      schedBy=m;schedLoaded=true;
    }catch{/* keep the last known indicators */}
  }
  /** Unfinished work assigned to each Crew Member (one bounded query). Whether a member is *working* still comes only from an execution. */
  let workBy:Record<string,AssignedTask[]>={},projectName:Record<string,string>={},workOpen:Record<string,boolean>={};
  async function loadWork(){
    try{
      const [r,ps]=await Promise.all([listAssigned(),listProjects().catch(()=>[])]);
      const m:Record<string,AssignedTask[]>={};for(const t of r.assigned)if(t.assignee_crew_id)(m[t.assignee_crew_id]??=[]).push(t);
      workBy=m;projectName=Object.fromEntries(ps.map(x=>[x.id,x.name]));
    }catch{/* keep the last known work; cards simply show none */}
  }
  const currentTask=(id:string)=>{const e=activeBy[id];return e?.task_ref?workBy[id]?.find(t=>t.id===e.task_ref):undefined;};
  async function loadRefs(){
    try{integrations=(await listIntegrations()).items;}catch{integrations=[];}
    try{skillCatalog=(await listSkills({})).items;}catch{skillCatalog=[];}
    try{compat=(await crewCompatibility()).items;}catch{compat=[];}
  }
  /** Recruitment (#216 Slice B): the review and list modals are separate lazy chunks, loaded the first time they are needed. */
  let ReviewC:typeof import('./RecruitmentReview.svelte').default|undefined,ListC:typeof import('./RecruitmentList.svelte').default|undefined,review:{open:(id:string)=>Promise<void>}|undefined,rlist:{open:()=>Promise<void>}|undefined,pendingReq=0;
  async function loadPending(){
    try{pendingReq=(await listRequests({status:'pending',limit:11})).items.length;}catch{/* keep the last known count; the list itself is authoritative */}
  }
  async function openReview(id:string){
    if(!ReviewC){ReviewC=(await import('./RecruitmentReview.svelte')).default;await tick();}
    await review?.open(id);
  }
  async function openRecruitList(){
    if(!ListC){ListC=(await import('./RecruitmentList.svelte')).default;await tick();}
    await rlist?.open();
  }
  /** Reports (#216 Slice C): one lazy dialog for the executive view, a manager's view and a single report. */
  let ReportsC:typeof import('./ReportsDialog.svelte').default|undefined,reports:{open:(o?:{manager?:{id:string;name:string};reportId?:string;executionId?:string})=>Promise<void>}|undefined;
  async function openReports(o?:{manager?:{id:string;name:string};reportId?:string;executionId?:string}){
    if(!ReportsC){ReportsC=(await import('./ReportsDialog.svelte')).default;await tick();}
    await reports?.open(o);
  }
  /** A notification asked for a specific execution or Crew Member: open it once the page is ready. */
  async function consumeOpen(){
    const ex=takeOpen('execution');if(ex)await run?.openExecution(ex);
    const rr=takeOpen('recruitment');if(rr)await openReview(rr);
    const rp=takeOpen('report');if(rp)await openReports({reportId:rp});
    const cm=takeOpen('crew');
    if(cm){const m=rows.find(r=>r.id===cm)??await getCrew(cm).catch(()=>undefined);if(m)await inspect(m);}
  }
  const onOpen=()=>void consumeOpen();
  /** Back from Integrations before this page was swapped out (a slow route load): the page is still mounted, so reopen the unsaved review here. */
  function onHash(){const rd=pendingRecruitDraft();if(rd&&location.hash.startsWith('#/agents'))void openReview(rd);}
  onMount(()=>{window.addEventListener('crewbit-open',onOpen);window.addEventListener('hashchange',onHash);schedTimer=setInterval(()=>{if(document.visibilityState==='visible')void loadSched();},60000);void (async()=>{await Promise.all([load(),loadRefs(),loadActive(),loadSched(),loadWork(),loadPending()]);restoreDraft();await tick();{const rd=pendingRecruitDraft();if(rd)await openReview(rd);}await consumeOpen();})();return ()=>{window.removeEventListener('crewbit-open',onOpen);window.removeEventListener('hashchange',onHash);};});
  onDestroy(()=>{clearInterval(schedTimer);clearTimeout(activeTimer);clearTimeout(searchTimer);clearTimeout(noticeTimer);});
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
  let f={name:'',description:'',responsibilities:'',objectives:'',instructions:'',engine:'',brain:'',model:'',fbOn:false,fbBrain:'',fbModel:'',manager:'',channel:''};
  let picked=new Set<string>(),compat:CrewCompat[]=[],models:{primary:string[];fallback:string[]}={primary:[],fallback:[]},modelTimer:ReturnType<typeof setTimeout>|undefined;
  function openEditor(m?:CrewDetail){
    if(!writable())return;void loadRefs();menuFor='';editing=m;formError='';errs={};models={primary:[],fallback:[]};
    f={name:m?.name??'',description:m?.description??'',responsibilities:m?.responsibilities??'',objectives:m?.objectives??'',instructions:m?.instructions??'',
      engine:m?.engine_integration_id??'',brain:m?.brain_integration_id??'',model:m?.brain_model??'',fbOn:m?.fallback_enabled??false,fbBrain:m?.fallback_brain_integration_id??'',fbModel:m?.fallback_model??'',manager:m?.manager_id??'',channel:m?.report_channel_integration_id??''};
    picked=new Set(m?.skills.map(s=>s.skill_id)??[]);
    editor.showModal();
  }
  /** Leaves for Integrations keeping the unsaved form in memory; the form is restored when the owner returns. Nothing is auto-selected. */
  let leaving=false;
  function setup(e:MouseEvent,category:'runtime'|'models'){
    e.preventDefault();
    stashCrewDraft({editingId:editing?.id,fields:{...f},skills:[...picked]});
    requestIntegrationsFocus(category);
    leaving=true;editor.close();
    location.hash='#/integrations';
  }
  function restoreDraft(){
    const d=takeCrewDraft();if(!d||!editor)return;
    editing=d.editingId?rows.find(r=>r.id===d.editingId):undefined;
    if(d.editingId&&!editing)return;
    formError='';errs={};models={primary:[],fallback:[]};
    f={...f,...d.fields} as typeof f;picked=new Set(d.skills);
    editor.showModal();
  }
  /** Models come from the stored catalog of the chosen Brain (no discovery, no inference); queried when the list opens or the search changes. */
  function findModels(which:'primary'|'fallback',q:string){
    clearTimeout(modelTimer);
    const id=which==='primary'?f.brain:f.fbBrain;
    if(!id){models={...models,[which]:[]};return;}
    modelTimer=setTimeout(async()=>{try{models={...models,[which]:(await searchIntegrationModels(id,q)).models};}catch{models={...models,[which]:[]};}},q?200:0);
  }
  const clearErr=(...k:string[])=>{errs=Object.fromEntries(Object.entries(errs).filter(([x])=>!k.includes(x)));};
  /** A Brain change keeps the Model only if that exact identifier exists in the new Brain's catalog. */
  async function brainChanged(which:'primary'|'fallback'){
    const id=which==='primary'?f.brain:f.fbBrain,model=which==='primary'?f.model:f.fbModel;
    if(which==='primary')clearErr('brain_integration_id','brain_model','engine_integration_id');else clearErr('fallback_brain_integration_id','fallback_model');
    models={...models,[which]:[]};
    let keep=false;
    if(id&&model){try{keep=(await searchIntegrationModels(id,model)).models.includes(model);}catch{keep=false;}}
    if(!keep){if(which==='primary')f.model='';else f.fbModel='';}
  }
  const FIELD_ORDER=['name','responsibilities','brain_integration_id','brain_model','fallback_brain_integration_id','fallback_model'];
  const FIELD_ID:Record<string,string>={name:'cr-name',description:'cr-description',responsibilities:'cr-responsibilities',objectives:'cr-objectives',instructions:'cr-instructions',
    engine_integration_id:'cr-engine',brain_integration_id:'cr-brain',brain_model:'cr-model',fallback_brain_integration_id:'cr-fb-brain',fallback_model:'cr-fb-model',manager_id:'cr-manager',report_channel_integration_id:'cr-channel-field'};
  /** Mirrors what the backend rejects, so the indicators and the messages agree with the real validation. */
  function validate():Record<string,string>{
    const e:Record<string,string>={};
    if(!f.name.trim())e.name=crewMessage('CREW_NAME_REQUIRED',en);
    if(!f.responsibilities.trim())e.responsibilities=crewMessage('CREW_RESPONSIBILITIES_REQUIRED',en);
    if(!channelOk(f.channel))e.report_channel_integration_id=en?'Choose an available channel.':'Pilih kanal yang tersedia.';
    if(f.brain&&!f.model.trim())e.brain_model=crewMessage('CREW_MODEL_REQUIRED',en);
    if(f.fbOn){
      if(!f.fbBrain)e.fallback_brain_integration_id=crewMessage('CREW_FALLBACK_BRAIN_REQUIRED',en);
      if(f.fbBrain&&!f.fbModel.trim())e.fallback_model=crewMessage('CREW_FALLBACK_MODEL_REQUIRED',en);
      if(!f.brain||!f.model)e.fallback_brain_integration_id??=crewMessage('CREW_FALLBACK_NEEDS_PRIMARY',en);
      if(f.fbBrain===f.brain&&f.fbModel===f.model&&f.fbBrain)e.fallback_model=crewMessage('CREW_FALLBACK_IDENTICAL',en);
    }
    return e;
  }
  async function focusFirst(){
    await tick();
    const key=[...FIELD_ORDER,...Object.keys(errs)].find(k=>errs[k]);
    const host=key?editor.querySelector<HTMLElement>('#'+(FIELD_ID[key]??'cr-name')):null;
    (host?.matches('input,select,textarea,button')?host:host?.querySelector<HTMLElement>('input,select,textarea,button'))?.focus();
  }
  async function save(){
    if(saving)return;
    errs=validate();formError='';
    if(Object.keys(errs).length){await focusFirst();return;}
    saving=true;
    const body:CrewFields={name:f.name,description:f.description,responsibilities:f.responsibilities,objectives:f.objectives,instructions:f.instructions,
      engine_integration_id:f.engine,brain_integration_id:f.brain,brain_model:f.model,fallback_enabled:f.fbOn,fallback_brain_integration_id:f.fbBrain,fallback_model:f.fbModel,manager_id:f.manager,report_channel_integration_id:f.channel};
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
  const engineTitle=(i:Integration)=>instanceLabel(i,kindTitle(i.kind));
  $: engineChoices=engines.filter(i=>i.enabled).map(i=>({value:i.id,label:engineTitle(i),detail:stateOf(i).label,kind:i.kind})) as Choice[];
  /** Only enabled, connected Brain instances; an incompatible one stays visible but disabled with its reason. */
  const brainOptions=(engine:string,list:Integration[],cm:CrewCompat[],lang:boolean):Choice[]=>list.filter(i=>i.enabled&&i.status==='connected').map(i=>{
    const v=engine?cm.find(c=>c.engine_id===engine&&c.brain_id===i.id):undefined,bad=v?.state==='incompatible';
    return {value:i.id,label:instanceLabel(i,brainTitle(i.kind,lang)),kind:i.kind,disabled:bad,
      detail:v?.state==='unverified'?(lang?'Connected · compatibility unverified':'Terhubung · kompatibilitas belum diverifikasi'):(lang?'Connected':'Terhubung'),
      reason:bad?(lang?'Not compatible with this Engine':'Tidak kompatibel dengan Engine ini'):undefined};
  });
  $: brainChoices=brainOptions(f.engine,brains,compat,en);
  $: fbBrainChoices=brainChoices;
  const modelChoices=(l:string[]):Choice[]=>l.map(m=>({value:m,label:m}));
  const savedName=(id:string)=>{const i=integrations.find(x=>x.id===id);return i?(en?`${instanceLabel(i,kindTitle(i.kind))} (unavailable)`:`${instanceLabel(i,kindTitle(i.kind))} (tidak tersedia)`):(en?'Removed integration':'Integrasi dihapus');};
  const eligible=(i:Integration)=>NOTIFY_KINDS.includes(i.kind)&&i.enabled&&(i.config as Record<string,unknown>)?.notify_alerts===true&&i.status!=='unavailable';
  const channelOk=(id:string)=>!id||integrations.some(i=>i.id===id&&eligible(i));
  $: channelChoices=[{value:'',label:en?'Notification In-app':'Notifikasi In-app',kind:'in-app'},
    ...integrations.filter(i=>eligible(i)||i.id===f.channel).map(i=>({value:i.id,label:(i.name||kindTitle(i.kind))+(eligible(i)?'':(en?' (unavailable)':' (tidak tersedia)')),detail:stateOf(i).label,kind:i.kind,
      disabled:!eligible(i),reason:eligible(i)?undefined:(en?'Unavailable':'Tidak tersedia')}))] as Choice[];
  $: managerChoices=[{value:'',label:en?'Owner':'Pemilik'},...rows.filter(r=>r.id!==editing?.id&&!r.archived_at).map(r=>({value:r.id,label:r.name}))] as Choice[];

  function channelLine(d:CrewDetail):string{
    if(!d.report_channel_integration_id)return en?'Notification In-app':'Notifikasi In-app';
    const i=integrations.find(x=>x.id===d.report_channel_integration_id);
    return (i?(i.name||kindTitle(i.kind)):'—')+(i&&eligible(i)?'':(en?' (unavailable; choose another channel)':' (tidak tersedia; pilih kanal lain)'));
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
    <div class="od-cluster g8"><button class="btn secondary" data-action="crReports" on:click={()=>void openReports()}><Icon name="file-text"/><span>{en?'Reports':'Laporan'}</span></button><button class="btn secondary" data-action="crRecruitment" on:click={()=>void openRecruitList()}><Icon name="users"/><span>{en?'Recruitment requests':'Permintaan rekrutmen'}</span>{#if pendingReq}<span class="count neutral rr-pending-count" data-rr-pending={pendingReq} aria-label={en?`${pendingReq>10?'More than 10':pendingReq} awaiting your decision`:`${pendingReq>10?'Lebih dari 10':pendingReq} menunggu keputusan Anda`}>{pendingReq>10?'10+':pendingReq}</span>{/if}</button><button class="btn primary" data-action="crNew" disabled={loading||busy} on:click={()=>openEditor()}><Icon name="plus"/><span>{en?'Create Crew Member':'Buat Crew Member'}</span></button></div>
  </div>
  <slot name="tabs"/>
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
                  <span class="sk-glyph-wrap"><CrewAvatar name={m.name}/></span>
                  <span class="od-field od-fill g4"><strong class="od-clamp-2">{m.name}</strong><small>{m.role!==DEFAULT_ROLE?m.role:(en?'Crew Member':'Crew Member')}</small></span>
                  <span class="sk-menu-wrap">
                    <button type="button" class="ib compact" data-action="crMenu" data-crew-menu={m.id} bind:this={triggers[m.id]} aria-haspopup="menu" aria-expanded={menuFor===m.id} aria-label={(en?'Actions: ':'Aksi: ')+m.name} title={en?'Actions':'Aksi'} on:click={()=>menuFor=menuFor===m.id?'':m.id}><Icon name="ellipsis" size={18}/></button>
                    {#if menuFor===m.id&&triggers[m.id]}
                      <FloatingMenu anchor={triggers[m.id]!} cls="sk-menu" label={en?'Crew Member actions':'Aksi Crew Member'} on:close={e=>closeMenu(e.detail.restore)}>
                        {#if !archivedView}<button type="button" role="menuitem" class="menu-item" data-action="crRun" disabled={!m.enabled} on:click={()=>{menuFor='';void run.openRun(m);}}><Icon name="play" size={16}/><span>{en?'Run Crew':'Jalankan Crew'}</span></button>{/if}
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
                {#if activeBy[m.id]&&currentTask(m.id)}{@const ct=currentTask(m.id)!}<small class="muted od-truncate" data-crew-current-task>{en?'Working on':'Mengerjakan'} “{ct.title}” · {projectName[ct.project_id]??'—'}</small>
                {:else if schedLoaded&&!archivedView&&!activeBy[m.id]&&schedBy[m.id]?.availability.state==='off_duty'&&schedBy[m.id]?.availability.window_start}<small class="muted" data-crew-next>{en?'Next working period':'Periode kerja berikutnya'}: {when(schedBy[m.id]!.availability.window_start!)}</small>{/if}
                <span class="aw-card-meta">
                  <span class={'pill '+readinessTone(m.readiness.state)} data-crew-state>{readinessLabel(m.readiness.state,en)}</span>
                  {#if schedLoaded&&!archivedView}{@const sc=schedBy[m.id]}<a class={'pill '+(sc&&sc.schedule.mode!=='manual'?dutyTone(sc.availability.state):'neutral')} href="#/agents/schedule" data-crew-sched={m.id} data-crew-mode={sc?.schedule.mode??'manual'} title={en?'Configure the schedule':'Atur jadwal'}><Icon name={sc&&sc.schedule.mode!=='manual'?'calendar-days':'play'} size={13}/>{#if sc&&sc.schedule.mode!=='manual'}{modeLabel(sc.schedule.mode,en)} · {dutyLabel(sc.availability.state,en)}{:else}Manual{/if}</a>{/if}
                  {#if activeBy[m.id]}<button type="button" class="pill warning cr-working" data-crew-working={m.id} on:click={()=>void run.openExecution(activeBy[m.id]!.id??'')}><Icon name="activity" size={13}/>{execStateLabel(activeBy[m.id]!.state??'',en)}</button>{/if}
                  {#if workBy[m.id]?.length&&!archivedView}{@const w=workBy[m.id]!}<button type="button" class={'pill '+contTone(w[0]!.continuation)} data-crew-work={m.id} data-crew-work-count={w.length} title={w[0]!.title} on:click={()=>void inspect(m)}><Icon name="list-checks" size={13}/>{w.length} {en?'unfinished':'belum selesai'} · {contLabel(w[0]!.continuation,en)}</button>{/if}
                  {#if m.engine_integration_id}<span class="pill neutral">{intName(m.engine_integration_id)||'Engine'}</span>{/if}
                  {#if m.skills.length}<span class="pill neutral">{m.skills.length} {en?'Skills':'Skill'}</span>{/if}
                  {#if m.manager_id}<span class="pill neutral">{en?'Reports to':'Melapor ke'} {nameOf(m.manager_id)||'…'}</span>{/if}
                </span>
              </div>
              <div class="aw-card-foot od-row between"><span class="od-row g8"><span class="small">{m.enabled?(en?'Enabled':'Aktif'):(en?'Disabled':'Nonaktif')}</span>
                {#if !archivedView}<button type="button" class="btn secondary compact" data-action="crRunBtn" data-crew-run-btn={m.id} disabled={!m.enabled||!!activeBy[m.id]} on:click={()=>void run.openRun(m)}><Icon name="play" size={14}/><span>{en?'Run Crew':'Jalankan Crew'}</span></button>{/if}</span>
                <button type="button" role="switch" class="ig-switch" aria-checked={m.enabled} aria-label={(en?'Enabled: ':'Aktif: ')+m.name} data-action="crToggle" disabled={!!toggling[m.id]||archivedView} on:click={()=>void toggle(m)}><span class="switch"></span></button></div>
            </article>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</div>

<dialog class="wide full-mobile sk-dialog" bind:this={editor} aria-labelledby="cr-edit-title" on:close={()=>{if(leaving)leaving=false;else dropCrewDraft();}}>
  <div class="dialog-head"><h2 id="cr-edit-title">{editing?(en?'Edit Crew Member':'Sunting Crew Member'):(en?'Create Crew Member':'Buat Crew Member')}</h2><DialogClose {en} disabled={saving}/></div>
  <form on:submit|preventDefault={save} novalidate>
    <div class="dialog-body"><div class="od-stack g16">
      {#if formError}<p role="alert" class="sk-error" data-cr-error>{formError}</p>{/if}
      <fieldset class="od-stack g12 cr-section"><legend>{en?'General':'Umum'}</legend>
        <div class="cr-row"><span class="cr-av-preview" data-crew-preview><CrewAvatar name={f.name} size={48}/></span>
          <label class="od-field field"><span>{en?'Name':'Nama'}<Req {en}/></span><input maxlength="80" id="cr-name" bind:value={f.name} on:input={()=>clearErr('name')} disabled={saving} aria-required="true" aria-invalid={!!errs.name} aria-describedby={errs.name?'cr-name-err':undefined}/>
            {#if errs.name}<small class="cr-err" id="cr-name-err" role="alert">{errs.name}</small>{/if}</label>
        </div>
        <label class="od-field field">{en?'Description':'Deskripsi'}<textarea rows="2" maxlength="600" id="cr-description" bind:value={f.description} disabled={saving}></textarea></label>
        <label class="od-field field"><span>{en?'Responsibilities':'Tanggung jawab'}<Req {en}/></span><textarea rows="3" maxlength="4000" id="cr-responsibilities" bind:value={f.responsibilities} on:input={()=>clearErr('responsibilities')} disabled={saving} aria-required="true" aria-invalid={!!errs.responsibilities} aria-describedby={errs.responsibilities?'cr-resp-err':undefined}></textarea>
          {#if errs.responsibilities}<small class="cr-err" id="cr-resp-err" role="alert">{errs.responsibilities}</small>{/if}</label>
        <label class="od-field field">{en?'Objectives':'Sasaran'}<textarea rows="2" maxlength="4000" id="cr-objectives" bind:value={f.objectives} disabled={saving}></textarea></label>
        <label class="od-field field">{en?'Instructions':'Instruksi'}<textarea rows="3" maxlength="16000" id="cr-instructions" bind:value={f.instructions} disabled={saving}></textarea></label>
      </fieldset>
      <div class="od-field field"><span>{en?'Engine (Runtime)':'Engine (Runtime)'}</span>
        <Combobox id="cr-engine" label={en?'Engine (Runtime)':'Engine (Runtime)'} options={engineChoices} bind:value={f.engine} savedLabel={savedName(f.engine)} disabled={saving} placeholder={en?'Not configured':'Belum dikonfigurasi'} emptyText={en?'Not configured':'Belum dikonfigurasi'} {en} describedby={!engineChoices.length&&!f.engine?'cr-engine-note':undefined}/>
        {#if !engineChoices.length&&!f.engine}<small class="cr-hint" id="cr-engine-note"><a class="text-link cr-setup" href="#/integrations" on:click={e=>setup(e,'runtime')}>{en?'Set up an Engine':'Siapkan Engine'}</a></small>
        {:else if f.engine&&!engineChoices.some(o=>o.value===f.engine)}<small class="cr-warn" data-engine-problem>{en?'Engine unavailable':'Engine tidak tersedia'}</small>{/if}
        {#if errs.engine_integration_id}<small class="cr-err" role="alert">{errs.engine_integration_id}</small>{/if}</div>
      <div class="od-field field"><span>{en?'Brain (AI Provider)':'Brain (Penyedia AI)'}</span>
        <Combobox id="cr-brain" label={en?'Brain (AI Provider)':'Brain (Penyedia AI)'} options={brainChoices} bind:value={f.brain} savedLabel={savedName(f.brain)} disabled={saving} placeholder={en?'Not configured':'Belum dikonfigurasi'} emptyText={en?'Not configured':'Belum dikonfigurasi'} {en} invalid={!!errs.brain_integration_id} describedby={!brainChoices.length&&!f.brain?'cr-brain-note':undefined} on:change={()=>void brainChanged('primary')}/>
        {#if !brainChoices.length&&!f.brain}<small class="cr-hint" id="cr-brain-note"><a class="text-link cr-setup" href="#/integrations" on:click={e=>setup(e,'models')}>{en?'Set up a Brain':'Siapkan Brain'}</a></small>{/if}
        {#if errs.brain_integration_id}<small class="cr-err" role="alert">{errs.brain_integration_id}</small>{/if}</div>
      <div class="od-field field"><span>{en?'Model (Model Provider)':'Model (Penyedia Model)'}{#if f.brain}<Req {en}/>{/if}</span>
        <Combobox id="cr-model" label={en?'Model (Model Provider)':'Model (Penyedia Model)'} options={modelChoices(models.primary)} bind:value={f.model} savedLabel={f.model} disabled={saving||!f.brain} searchable remote placeholder={f.brain?(en?'Select a model':'Pilih model'):(en?'Select a Brain first':'Pilih Brain terlebih dahulu')} emptyText={en?'No models available':'Tidak ada model'} {en} invalid={!!errs.brain_model} clearable={false} on:change={()=>clearErr('brain_model')}
          on:open={()=>findModels('primary','')} on:search={e=>findModels('primary',e.detail)}/>
        {#if f.brain&&!models.primary.length&&!f.model}<small class="cr-hint"><a class="text-link cr-setup" href="#/integrations" on:click={e=>setup(e,'models')}>{en?'Manage models in Integrations':'Kelola model di Integrasi'}</a></small>{/if}
        {#if errs.brain_model}<small class="cr-err" role="alert">{errs.brain_model}</small>{/if}</div>
      <div class="cr-switch-row"><span id="cr-fb-label"><b>{en?'Automatic fallback':'Fallback otomatis'}</b></span>
        <button type="button" role="switch" id="cr-fb-switch" class="ig-switch" aria-checked={f.fbOn} aria-labelledby="cr-fb-label" disabled={saving} on:click={()=>f.fbOn=!f.fbOn}><span class="switch"></span></button></div>
      {#if f.fbOn}
        <div class="od-field field"><span>{en?'Fallback Brain (AI Provider)':'Brain cadangan (Penyedia AI)'}<Req {en}/></span>
          <Combobox id="cr-fb-brain" label={en?'Fallback Brain (AI Provider)':'Brain cadangan (Penyedia AI)'} options={fbBrainChoices} bind:value={f.fbBrain} savedLabel={savedName(f.fbBrain)} disabled={saving} placeholder={en?'Not configured':'Belum dikonfigurasi'} emptyText={en?'Not configured':'Belum dikonfigurasi'} {en} invalid={!!errs.fallback_brain_integration_id} describedby={!fbBrainChoices.length&&!f.fbBrain?'cr-fb-brain-note':undefined} on:change={()=>void brainChanged('fallback')}/>
          {#if !fbBrainChoices.length&&!f.fbBrain}<small class="cr-hint" id="cr-fb-brain-note"><a class="text-link cr-setup" href="#/integrations" on:click={e=>setup(e,'models')}>{en?'Set up a Brain':'Siapkan Brain'}</a></small>{/if}
          {#if errs.fallback_brain_integration_id}<small class="cr-err" role="alert">{errs.fallback_brain_integration_id}</small>{/if}</div>
        <div class="od-field field"><span>{en?'Fallback Model (Model Provider)':'Model cadangan (Penyedia Model)'}<Req {en}/></span>
          <Combobox id="cr-fb-model" label={en?'Fallback Model (Model Provider)':'Model cadangan (Penyedia Model)'} options={modelChoices(models.fallback)} bind:value={f.fbModel} savedLabel={f.fbModel} disabled={saving||!f.fbBrain} searchable remote placeholder={f.fbBrain?(en?'Select a model':'Pilih model'):(en?'Select a Brain first':'Pilih Brain terlebih dahulu')} emptyText={en?'No models available':'Tidak ada model'} {en} invalid={!!errs.fallback_model} clearable={false} on:change={()=>clearErr('fallback_model')}
            on:open={()=>findModels('fallback','')} on:search={e=>findModels('fallback',e.detail)}/>
          {#if errs.fallback_model}<small class="cr-err" role="alert">{errs.fallback_model}</small>{/if}</div>
      {/if}
      <div class="od-field field"><span>{en?'Reports to':'Melapor ke'}</span>
        <Combobox id="cr-manager" label={en?'Reports to':'Melapor ke'} options={managerChoices} bind:value={f.manager} savedLabel={nameOf(f.manager)||(en?'Unavailable Crew Member':'Crew Member tidak tersedia')} disabled={saving} clearable={false} searchable={managerChoices.length>8} {en}/>
        {#if errs.manager_id}<small class="cr-err" role="alert">{errs.manager_id}</small>{/if}</div>
      <div class="od-field field"><span>{en?'Send reports via':'Kirim laporan melalui'}</span>
        <Combobox id="cr-channel" label={en?'Send reports via':'Kirim laporan melalui'} options={channelChoices} bind:value={f.channel} savedLabel={savedName(f.channel)} disabled={saving} clearable={false} invalid={!!errs.report_channel_integration_id} {en}/>
        {#if f.channel&&!channelOk(f.channel)}<small class="cr-warn" data-channel-problem>{en?'This channel is unavailable. Choose another channel before saving.':'Kanal ini tidak tersedia. Pilih kanal lain sebelum menyimpan.'}</small>{/if}
        {#if errs.report_channel_integration_id}<small class="cr-err" role="alert">{errs.report_channel_integration_id}</small>{/if}</div>
      <SkillPicker catalog={skillCatalog} bind:picked {en} disabled={saving}/>
    </div></div>
    <div class="dialog-foot"><button type="button" class="btn quiet" disabled={saving} on:click={()=>editor.close()}>{en?'Cancel':'Batal'}</button><button class="btn primary" data-action="crSave" disabled={saving}>{saving?(en?'Saving…':'Menyimpan…'):(en?'Save':'Simpan')}</button></div>
  </form>
</dialog>

<dialog class="wide full-mobile sk-dialog" bind:this={inspectDlg} aria-labelledby="cr-inspect-title">
  {#if detail}
  <div class="dialog-head"><h2 id="cr-inspect-title" class="cr-inspect-title"><CrewAvatar name={detail.name} size={36}/><span>{detail.name}</span></h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g16" data-crew-inspect>
    <p class="muted">{[detail.role!==DEFAULT_ROLE?detail.role:'',detail.description].filter(Boolean).join(' · ')}</p>
    <section class="od-stack g8"><h3>{en?'Readiness':'Kesiapan'}</h3>
      <p><span class={'pill '+readinessTone(detail.readiness.state)}>{readinessLabel(detail.readiness.state,en)}</span> <small class="muted">{en?'Configuration only; it says nothing about current activity.':'Hanya konfigurasi; tidak menunjukkan aktivitas saat ini.'}</small></p>
      {#if detail.readiness.reasons.length}<ul data-crew-reasons>{#each detail.readiness.reasons as r (r.code)}<li data-reason={r.code}>{reasonText(r.code,en)} {#if r.fix!==""}· {/if}{#if r.fix==='integrations'}<a href="#/integrations">{en?'Open Integrations':'Buka Integrasi'}</a>{:else if r.fix==='skills'}<a href="#/skills">{en?'Open Skills':'Buka Skill'}</a>{/if}</li>{/each}</ul>{/if}</section>
    <section class="od-stack g8"><h3>Engine &amp; Brain</h3>
      <p>Engine: {intName(detail.engine_integration_id)||(en?'Not assigned':'Belum ditetapkan')}</p>
      <p>Brain: {detail.brain_mode==='engine_managed'?(en?'Legacy Engine-managed (select a Brain and Model)':'Lama, dikelola Engine (pilih Brain dan Model)'):detail.brain_integration_id?(intName(detail.brain_integration_id)||'—')+' · '+(detail.brain_model??'—'):(en?'Not configured':'Belum dikonfigurasi')}</p>
      {#if detail.compatibility}<p data-crew-compat>{en?'Compatibility':'Kompatibilitas'}: {compatLabel(detail.compatibility.state,en)}</p>{/if}
      <p data-crew-fallback>{en?'Fallback':'Fallback'}: {detail.fallback.state==='off'?(en?'Off':'Mati'):detail.fallback.state==='ready'?(intName(detail.fallback_brain_integration_id)||'—')+' · '+(detail.fallback_model??'—'):(fallbackText(detail.fallback.code,en)||(en?'Unavailable':'Tidak tersedia'))}</p></section>
    <section class="od-stack g8"><h3>Skills ({detail.skills.length})</h3>
      {#if detail.skills.length}<ul>{#each detail.skills as s (s.skill_id)}<li>{s.name} <small class="muted">{s.origin} · r{s.pinned_revision}{s.stale?(en?' · newer revision available':' · revisi lebih baru tersedia'):''}{s.enabled?'':(en?' · disabled':' · nonaktif')}</small></li>{/each}</ul>{:else}<p class="muted">{en?'No Skills assigned.':'Belum ada Skill.'}</p>{/if}</section>
    {#if !detail.archived_at}{#await import('./RecruitmentGrant.svelte') then {default:RecruitmentGrant}}{#key detail.id}<RecruitmentGrant crewId={detail.id} {en} {reauth}/>{/key}{/await}{/if}
    <section class="od-stack g8"><h3>{en?'Organization':'Organisasi'}</h3>
      <p>{en?'Reports to':'Melapor ke'}: {nameOf(detail.manager_id)||(en?'the owner':'pemilik')}</p>
      <p>{en?'Direct reports':'Bawahan langsung'}: {detail.direct_reports.length?detail.direct_reports.map(nameOf).join(', '):'—'}</p>
      <p>{en?'Reports via':'Laporan melalui'}: {channelLine(detail)}</p>
      <div><button type="button" class="btn secondary compact" data-action="crMemberReports" on:click={()=>{if(detail)void openReports({manager:{id:detail.id,name:detail.name}});}}>{en?'View reports':'Lihat laporan'}</button></div>
      {#await import('./ReportPolicy.svelte') then {default:ReportPolicy}}{#key detail.id}<ReportPolicy crewId={detail.id} {en} {reauth}/>{/key}{/await}
      <p>{source(detail.creation_source)} · {when(detail.created_at)}</p></section>
    <section class="od-stack g8" data-crew-work-detail><h3>{en?'Unfinished work':'Pekerjaan belum selesai'}</h3>
      {#if workBy[detail.id]?.length}
        {#each workBy[detail.id]!.slice(0,8) as t (t.id)}
          <details class="tc-work" data-crew-task={t.id} on:toggle={e=>{if((e.currentTarget as HTMLDetailsElement).open)workOpen={...workOpen,[t.id]:true};}}>
            <summary><span class="od-row wrap g8"><b class="od-truncate">{t.title}</b><span class={'pill '+contTone(t.continuation)}>{contLabel(t.continuation,en)}</span>{#if t.claimed}<span class="pill info">{en?'Execution running':'Eksekusi berjalan'}</span>{/if}</span><small class="muted">{projectName[t.project_id]??'—'}{#if t.end_reason} · {codeText(t.end_reason,en)}{/if}</small></summary>
            {#if workOpen[t.id]}{#await import('./TaskContinuity.svelte')}<p role="status">{en?'Loading…':'Memuat…'}</p>{:then {default:TaskContinuity}}
              <TaskContinuity taskId={t.id} taskTitle={t.title} projectName={projectName[t.project_id]??''} {en} {locale} {reauth} on:changed={()=>void loadWork()} on:continued={()=>{void loadActive();void loadWork();}} on:openExecution={e=>void run.openExecution(e.detail)}/>
            {:catch}<p role="alert">{en?'Task continuity is unavailable.':'Kontinuitas Task tidak tersedia.'}</p>{/await}{/if}
          </details>{/each}
        {#if workBy[detail.id]!.length>8}<small class="muted">{en?'Showing 8 of':'Menampilkan 8 dari'} {workBy[detail.id]!.length}.</small>{/if}
      {:else}<p class="muted">{en?'No unfinished Tasks are assigned. A healthy idle Crew Member is not a problem.':'Tidak ada Task belum selesai yang ditugaskan. Crew Member yang menganggur dengan sehat bukan masalah.'}</p>{/if}
    </section>
    {#key detail.id}<CrewExecHistory crewId={detail.id} {en} {locale} names={intName} on:open={e=>void run.openExecution(e.detail)}/>{/key}
    <section class="od-stack g8"><h3>{en?'Activity':'Aktivitas'}</h3>
      {#if history.length}<ul data-crew-activity>{#each history as a (a.id)}<li>{when(a.occurred_at)} · {actionLabel(a.action)} <small class="muted">({a.actor_type})</small></li>{/each}</ul>{:else}<p class="muted">{en?'No recorded activity.':'Belum ada aktivitas tercatat.'}</p>{/if}</section>
  </div></div>
  <div class="dialog-foot"><button type="button" class="btn quiet" on:click={()=>inspectDlg.close()}>{en?'Close':'Tutup'}</button><button type="button" class="btn secondary" data-action="crInspectEdit" on:click={()=>{const d=detail;inspectDlg.close();if(d&&!d.archived_at)openEditor(d);}}><Icon name="pencil"/><span>{en?'Edit':'Sunting'}</span></button></div>
  {/if}
</dialog>
<ConfirmDialog {en} bind:this={confirm}/>
{#if ReviewC}<svelte:component this={ReviewC} bind:this={review} {en} {locale} {reauth} on:changed={()=>{void load();void loadPending();void loadWork();}} on:viewCrew={e=>void (async()=>{const m=rows.find(r=>r.id===e.detail)??await getCrew(e.detail).catch(()=>undefined);if(m)await inspect(m);})()}/>{/if}
{#if ListC}<svelte:component this={ListC} bind:this={rlist} {en} {locale} {reauth} on:review={e=>void openReview(e.detail)}/>{/if}
{#if ReportsC}<svelte:component this={ReportsC} bind:this={reports} {en} {locale} {reauth}/>{/if}
<CrewRun {en} {locale} {integrations} {reauth} bind:this={run} on:reports={e=>void openReports({executionId:e.detail})} on:changed={()=>{void load();void loadActive();void loadWork();}}/>
