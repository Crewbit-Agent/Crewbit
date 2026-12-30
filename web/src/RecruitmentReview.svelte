<script lang="ts">
  // Crew recruitment review (#216 Slice B). Lazy-loaded from Crew → Members. The owner edits the proposed functional profile,
  // makes every Engine/Brain/Model/reporting/Skill/permission choice themselves, and approves or rejects. Every value shown
  // here is the persisted request or the backend's configuration contract; success is only ever shown after the backend has
  // confirmed that the Crew Member exists. Nothing here starts a Crew Member or enforces anything on its own.
  import {createEventDispatcher,tick} from 'svelte';
  import './recruitment.css';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Combobox from './Combobox.svelte';
  import SkillPicker from './SkillPicker.svelte';
  import Req from './Req.svelte';
  import RecruitmentConfig from './RecruitmentConfig.svelte';
  import CrewAvatar from './CrewAvatar.svelte';
  import {compactState,kindTitle,brainTitle,instanceLabel} from './integrationCatalog';
  import type {Choice} from './lib/choices';
  import {AuthApiError,hasSessionToken,listIntegrations,listProjects,listRoadmapTasks,searchIntegrationModels,type Integration} from './lib/api/auth';
  import {listSkills,type SkillSummary} from './lib/api/skills';
  import {listCrew,getCrew,crewCompatibility,readinessLabel,readinessTone,ENGINE_KINDS,BRAIN_KINDS,NOTIFY_KINDS,type CrewDetail,type CrewCompat} from './lib/api/crew';
  import {getRequest,updateRequest,approveRequest,rejectRequest,cancelRequest,problemOf,messageOf,staleCodes,statusLabel,statusTone,postFieldLabel,advisoryNote,FIELD_CONTROL,
    type RFull,type RDetail,type RApproved,type RGrants,type ROwnerConfig,type RProfile} from './lib/api/recruitment';
  import {stashRecruitDraft,takeRecruitDraft,dropRecruitDraft} from './lib/recruitDraft';
  import {requestIntegrationsFocus} from './lib/crewDraft';
  export let en=true;
  export let locale:'en'|'id'='en';
  export let reauth:()=>void=()=>{};
  const dispatch=createEventDispatcher<{changed:void;viewCrew:string}>();
  const when=(t?:number|null)=>t?new Intl.DateTimeFormat(locale,{dateStyle:'medium',timeStyle:'short'}).format(t):'—';

  let dlg:HTMLDialogElement,confirm:ConfirmDialog,opener:HTMLElement|null=null,leaving=false;
  let state:'idle'|'loading'|'ready'|'error'='idle',loadError='',full:RFull|undefined,d:RDetail|undefined,seq=0;
  let busy=false,saving=false,formError='',stale='',errs:Record<string,string>={},outcome:RApproved|undefined,outcomeCrew:CrewDetail|undefined,rejecting=false,reason='';
  let integrations:Integration[]=[],skillCatalog:SkillSummary[]=[],compat:CrewCompat[]=[],crew:CrewDetail[]=[],projectName='',taskTitles:Record<string,string>={};
  let f={name:'',description:'',responsibilities:'',objectives:'',instructions:'',engine:'',brain:'',model:'',fbOn:false,fbBrain:'',fbModel:'',manager:'',channel:''};
  let picked=new Set<string>(),tools:string[]=[],knowledge:string[]=[],grants:RGrants={recruit:false,knowledge_write:false,skill_write:false,report:false};
  let base:{f:typeof f;skills:string[];tools:string[];knowledge:string[];grants:RGrants}|undefined;
  let models:{primary:string[];fallback:string[]}={primary:[],fallback:[]},modelTimer:ReturnType<typeof setTimeout>|undefined;

  const writable=()=>{if(hasSessionToken())return true;reauth();return false;};
  const fail=(e:unknown)=>{
    if(e instanceof AuthApiError&&(e.status===401||e.status===403)&&!hasSessionToken()){reauth();return '';}
    return messageOf(problemOf(e).code,en);
  };
  const sameList=(a:string[],b:string[])=>a.length===b.length&&a.every((x,i)=>x===b[i]);
  const sameSet=(a:string[],b:string[])=>a.length===b.length&&[...a].sort().every((x,i)=>x===[...b].sort()[i]);
  const sameGrants=(a:RGrants,b:RGrants)=>a.recruit===b.recruit&&a.knowledge_write===b.knowledge_write&&a.skill_write===b.skill_write&&a.report===b.report;

  /** Opens the review for a persisted request id. Everything is read from the backend; nothing is inferred from a notification. */
  export async function open(id:string){
    opener=document.activeElement instanceof HTMLElement?document.activeElement:null;
    outcome=undefined;outcomeCrew=undefined;rejecting=false;reason='';formError='';stale='';errs={};
    if(!dlg.open)dlg.showModal();
    await load(id);
  }
  async function load(id:string,keepDraft=true){
    const mine=++seq;state='loading';loadError='';
    try{
      const [r]=await Promise.all([getRequest(id),loadRefs()]);
      if(mine!==seq)return;
      full=r;d=r.request;adopt(r.request,keepDraft);state='ready';
      void loadContext(r.request);
    }catch(e){if(mine===seq){state='error';loadError=problemOf(e).status===404?messageOf('RECRUITMENT_NOT_FOUND',en):fail(e)||messageOf('NETWORK',en);}}
  }
  async function loadRefs(){
    const [i,s,c,m]=await Promise.all([listIntegrations().then(x=>x.items).catch(()=>[] as Integration[]),listSkills({}).then(x=>x.items).catch(()=>[] as SkillSummary[]),
      crewCompatibility().then(x=>x.items).catch(()=>[] as CrewCompat[]),listCrew({}).then(x=>x.items).catch(()=>[] as CrewDetail[])]);
    integrations=i;skillCatalog=s;compat=c;crew=m;
  }
  /** Project name and Task titles are display context only (bounded: one project, its Tasks). */
  async function loadContext(r:RDetail){
    try{projectName=(await listProjects()).find(p=>p.id===r.project_id)?.name??'';}catch{projectName='';}
    if(r.task_ids.length){try{taskTitles=Object.fromEntries((await listRoadmapTasks(r.project_id)).filter(t=>r.task_ids.includes(t.id)).map(t=>[t.id,t.title]));}catch{taskTitles={};}}
  }
  /** Form state comes from the persisted request: the owner's own choices where set, otherwise what the Crew proposed. Nothing is auto-selected. */
  function adopt(r:RDetail,keepDraft:boolean){
    const c:ROwnerConfig=r.owner_config??{},g=c.grants??{recruit:false,knowledge_write:false,skill_write:false,report:false};
    const nf={name:r.profile.name,description:r.profile.description,responsibilities:r.profile.responsibilities,objectives:r.profile.objectives,instructions:r.profile.instructions,
      engine:c.engine_integration_id??'',brain:c.brain_integration_id??'',model:c.brain_model??'',fbOn:c.fallback_enabled??false,fbBrain:c.fallback_brain_integration_id??'',fbModel:c.fallback_model??'',
      manager:c.manager_id??r.proposed.manager_id??r.recruiter_crew_id,channel:c.report_channel_integration_id??''};
    const ns=c.skill_ids??r.proposed.skill_ids,nt=c.tools??r.proposed.tools,nk=c.knowledge_note_ids??r.proposed.knowledge_note_ids;
    base={f:{...nf},skills:[...ns],tools:[...nt],knowledge:[...nk],grants:{...g}};
    f={...nf};picked=new Set(ns);tools=[...nt];knowledge=[...nk];grants={...g};models={primary:[],fallback:[]};errs={};
    const dr=keepDraft?takeRecruitDraft(r.id,r.revision):undefined;
    if(dr){f={...f,...dr.fields} as typeof f;picked=new Set(dr.skills);tools=[...dr.tools];knowledge=[...dr.knowledge];grants={...dr.grants};}
  }
  $: pending=d?.status==='pending';
  $: dirty=!!base&&pending&&(JSON.stringify(f)!==JSON.stringify(base.f)||!sameSet([...picked],base.skills)||!sameList(tools,base.tools)||!sameList(knowledge,base.knowledge)||!sameGrants(grants,base.grants));

  // ---- integrations and choices: only configured, enabled and eligible instances; nothing is offered that does not exist ----
  $: engines=integrations.filter(i=>ENGINE_KINDS.includes(i.kind)&&i.enabled);
  $: brains=integrations.filter(i=>BRAIN_KINDS.includes(i.kind));
  const stateOf=(i:Integration)=>compactState(i,en);
  const savedName=(id:string)=>{const i=integrations.find(x=>x.id===id);return i?(en?`${instanceLabel(i,kindTitle(i.kind))} (unavailable)`:`${instanceLabel(i,kindTitle(i.kind))} (tidak tersedia)`):(en?'Removed integration':'Integrasi dihapus');};
  $: engineChoices=engines.map(i=>({value:i.id,label:instanceLabel(i,kindTitle(i.kind)),detail:stateOf(i).label,kind:i.kind})) as Choice[];
  const brainOptions=(engine:string,list:Integration[],cm:CrewCompat[],lang:boolean):Choice[]=>list.filter(i=>i.enabled&&i.status==='connected').map(i=>{
    const v=engine?cm.find(c=>c.engine_id===engine&&c.brain_id===i.id):undefined,bad=v?.state==='incompatible';
    return {value:i.id,label:instanceLabel(i,brainTitle(i.kind,lang)),kind:i.kind,disabled:bad,
      detail:v?.state==='unverified'?(lang?'Connected · compatibility unverified':'Terhubung · kompatibilitas belum diverifikasi'):(lang?'Connected':'Terhubung'),
      reason:bad?(lang?'Not compatible with this Engine':'Tidak kompatibel dengan Engine ini'):undefined};
  });
  $: brainChoices=brainOptions(f.engine,brains,compat,en);
  const modelChoices=(l:string[]):Choice[]=>l.map(m=>({value:m,label:m}));
  const eligibleChannel=(i:Integration)=>NOTIFY_KINDS.includes(i.kind)&&i.enabled&&(i.config as Record<string,unknown>)?.notify_alerts===true&&i.status!=='unavailable';
  $: channelChoices=[{value:'',label:en?'Notification In-app':'Notifikasi In-app',kind:'in-app'},
    ...integrations.filter(i=>eligibleChannel(i)||i.id===f.channel).map(i=>({value:i.id,label:(i.name||kindTitle(i.kind))+(eligibleChannel(i)?'':(en?' (unavailable)':' (tidak tersedia)')),detail:stateOf(i).label,kind:i.kind,disabled:!eligibleChannel(i),reason:eligibleChannel(i)?undefined:(en?'Unavailable':'Tidak tersedia')}))] as Choice[];
  $: managerChoices=[{value:'',label:en?'Owner':'Pemilik'},...crew.filter(r=>!r.archived_at).map(r=>({value:r.id,label:r.name}))] as Choice[];
  const crewName=(id:string|null|undefined)=>!id?(en?'Owner':'Pemilik'):(crew.find(r=>r.id===id)?.name??(en?'Unavailable Crew Member':'Crew Member tidak tersedia'));
  const skillName=(id:string)=>skillCatalog.find(x=>x.id===id)?.name??id;
  const intName=(id:string|null|undefined)=>{const i=integrations.find(x=>x.id===id);return i?instanceLabel(i,kindTitle(i.kind)):(id?savedName(id):'—');};

  function findModels(which:'primary'|'fallback',q:string){
    clearTimeout(modelTimer);
    const id=which==='primary'?f.brain:f.fbBrain;
    if(!id){models={...models,[which]:[]};return;}
    modelTimer=setTimeout(async()=>{try{models={...models,[which]:(await searchIntegrationModels(id,q)).models};}catch{models={...models,[which]:[]};}},q?200:0);
  }
  const clearErr=(...k:string[])=>{errs=Object.fromEntries(Object.entries(errs).filter(([x])=>!k.includes(x)));};
  /** A Brain change keeps the Model only if that exact identifier exists in the new Brain's catalog (no manual model-name bypass). */
  async function brainChanged(which:'primary'|'fallback'){
    const id=which==='primary'?f.brain:f.fbBrain,model=which==='primary'?f.model:f.fbModel;
    if(which==='primary')clearErr('brain_integration_id','brain_model','engine_integration_id');else clearErr('fallback_brain_integration_id','fallback_model');
    models={...models,[which]:[]};
    let keep=false;
    if(id&&model){try{keep=(await searchIntegrationModels(id,model)).models.includes(model);}catch{keep=false;}}
    if(!keep){if(which==='primary')f.model='';else f.fbModel='';}
  }
  /** Mirrors what the backend rejects so the indicators agree with the real validation; the backend still has the last word. */
  function validate():Record<string,string>{
    const e:Record<string,string>={};
    if(!f.name.trim())e.name=messageOf('CREW_NAME_REQUIRED',en);
    if(!f.responsibilities.trim())e.responsibilities=messageOf('CREW_RESPONSIBILITIES_REQUIRED',en);
    if(!f.engine)e.engine_integration_id=messageOf('ENGINE_REQUIRED',en);
    if(f.brain&&!f.model.trim())e.brain_model=messageOf('CREW_MODEL_REQUIRED',en);
    if(f.model&&!f.brain)e.brain_integration_id=messageOf('CREW_BRAIN_PROVIDER_REQUIRED',en);
    if(f.fbOn){
      if(!f.fbBrain)e.fallback_brain_integration_id=messageOf('CREW_FALLBACK_BRAIN_REQUIRED',en);
      if(f.fbBrain&&!f.fbModel.trim())e.fallback_model=messageOf('CREW_FALLBACK_MODEL_REQUIRED',en);
      if(!f.brain||!f.model)e.fallback_brain_integration_id??=messageOf('CREW_FALLBACK_NEEDS_PRIMARY',en);
      if(f.fbBrain&&f.fbBrain===f.brain&&f.fbModel===f.model)e.fallback_model=messageOf('CREW_FALLBACK_IDENTICAL',en);
    }
    if(f.channel&&!channelChoices.some(c=>c.value===f.channel&&!c.disabled))e.report_channel_integration_id=en?'Choose an available channel.':'Pilih kanal yang tersedia.';
    return e;
  }
  async function focusFirst(){
    await tick();
    const key=['name','responsibilities','engine_integration_id','brain_integration_id','brain_model','fallback_brain_integration_id','fallback_model','report_channel_integration_id',...Object.keys(errs)].find(k=>errs[k]);
    const host=key?dlg.querySelector<HTMLElement>('#'+(FIELD_CONTROL[key]??'rr-name')):null;
    (host?.matches('input,select,textarea,button')?host:host?.querySelector<HTMLElement>('input,select,textarea,button'))?.focus();
  }
  /** Only what the owner changed is sent: profile fields, and owner configuration fields the approval endpoint supports. */
  function patchBody(r:RDetail){
    if(!base)return undefined;
    const profile:Partial<RProfile>={},config:ROwnerConfig={};
    for(const k of ['name','description','responsibilities','objectives','instructions'] as const)if(f[k]!==base.f[k])profile[k]=f[k];
    if(f.engine!==base.f.engine)config.engine_integration_id=f.engine;
    if(f.brain!==base.f.brain)config.brain_integration_id=f.brain;
    if(f.model!==base.f.model)config.brain_model=f.model;
    if(f.fbOn!==base.f.fbOn)config.fallback_enabled=f.fbOn;
    if(f.fbBrain!==base.f.fbBrain)config.fallback_brain_integration_id=f.fbBrain;
    if(f.fbModel!==base.f.fbModel)config.fallback_model=f.fbModel;
    if(f.manager!==base.f.manager)config.manager_id=f.manager;
    if(f.channel!==base.f.channel)config.report_channel_integration_id=f.channel;
    if(!sameSet([...picked],base.skills))config.skill_ids=[...picked];
    if(!sameList(tools,base.tools))config.tools=[...tools];
    if(!sameList(knowledge,base.knowledge))config.knowledge_note_ids=[...knowledge];
    if(!sameGrants(grants,base.grants))config.grants={...grants};
    const body:{expected_revision:number;profile?:Partial<RProfile>;config?:ROwnerConfig}={expected_revision:r.revision};
    if(Object.keys(profile).length)body.profile=profile;
    if(Object.keys(config).length)body.config=config;
    return body.profile||body.config?body:undefined;
  }
  /** Saves edits as the request's new revision, then re-reads everything so readiness and the contract are the backend's. */
  async function persist():Promise<boolean>{
    if(!d)return false;
    const body=patchBody(d);
    if(!body)return true;
    try{await updateRequest(d.id,body);}
    catch(e){await onError(e);return false;}
    await load(d.id,false);
    return state==='ready';
  }
  async function onError(e:unknown){
    const p=problemOf(e);
    if(e instanceof AuthApiError&&(p.status===401||p.status===403)&&!hasSessionToken()){reauth();return;}
    const msg=messageOf(p.code,en);
    if(staleCodes.has(p.code)){stale=msg;formError='';if(d)await refreshKeepingEdits(d.id);return;}
    formError=msg;
    if(p.field&&FIELD_CONTROL[p.field])errs={...errs,[p.field]:msg};
    await focusFirst();
  }
  /** After a stale/concurrent decision: show the backend's current state; the owner's unsaved edits are kept in view but never applied silently. */
  async function refreshKeepingEdits(id:string){
    const keep={f:{...f},skills:[...picked],tools:[...tools],knowledge:[...knowledge],grants:{...grants}};
    await load(id,false);
    if(state==='ready'&&d?.status==='pending'){stale=stale+' '+(en?'Your unsaved edits are still shown below; review them against the latest version before deciding.':'Perubahan Anda yang belum disimpan masih ditampilkan di bawah; tinjau terhadap versi terbaru sebelum memutuskan.');f={...keep.f};picked=new Set(keep.skills);tools=keep.tools;knowledge=keep.knowledge;grants=keep.grants;}
  }
  async function saveOnly(){
    if(busy||!writable())return;
    errs=validateStructural();formError='';
    if(Object.keys(errs).length){await focusFirst();return;}
    busy=saving=true;
    try{if(await persist())say(en?'Changes saved.':'Perubahan disimpan.');}finally{busy=saving=false;}
  }
  /** Saving a draft only needs the fields to be well-formed, not complete (Engine may still be undecided). */
  function validateStructural():Record<string,string>{const e=validate();delete e.engine_integration_id;return e;}
  let note='',noteTimer:ReturnType<typeof setTimeout>|undefined;
  const say=(m:string)=>{note=m;clearTimeout(noteTimer);noteTimer=setTimeout(()=>note='',5000);};

  async function approve(){
    if(busy||!d||!writable())return;
    errs=validate();formError='';stale='';
    if(Object.keys(errs).length){await focusFirst();return;}
    busy=true;
    try{
      if(!(await persist()))return;
      const r=d;
      if(!r||r.status!=='pending')return;
      const rd=full?.readiness;
      if(rd&&!rd.ready&&rd.code){const msg=messageOf(rd.code,en);formError=msg;if(rd.field&&FIELD_CONTROL[rd.field])errs={[rd.field]:msg};await focusFirst();return;}
      const ok=await confirm.ask({title:en?'Approve and create this Crew Member?':'Setujui dan buat Crew Member ini?',
        lines:[en?'This creates the Crew Member now, in Manual mode. It starts nothing, inherits no permission from the requesting Crew Member, and has no execution authorization until you grant it.':'Ini membuat Crew Member sekarang, dalam mode Manual. Tidak memulai apa pun, tidak mewarisi izin dari Crew Member pemohon, dan tidak memiliki otorisasi eksekusi sampai Anda memberikannya.'],
        rows:[[en?'Crew Member':'Crew Member',r.profile.name],['Engine',intName(f.engine)],['Brain',f.brain?intName(f.brain):(en?'None':'Tidak ada')],['Model',f.model||'—'],
          [en?'Reports to':'Melapor ke',crewName(f.manager||null)],[en?'Mode':'Mode','Manual']],confirm:en?'Approve & Create':'Setujui & Buat',busyLabel:en?'Creating…':'Membuat…'});
      if(!ok)return;
      try{
        // success is shown only once the backend returns the created Crew Member; a duplicate click is blocked by `busy`
        const res=await approveRequest(r.id,r.revision);
        outcome=res;d=res.request;dispatch('changed');
        outcomeCrew=await getCrew(res.crew.id).catch(()=>undefined);
        await tick();dlg.querySelector<HTMLElement>('[data-rr-outcome]')?.focus();
      }catch(e){await onError(e);}
    }finally{busy=false;}
  }
  async function reject(){
    if(busy||!d||!writable())return;
    busy=true;formError='';
    try{
      const r=await rejectRequest(d.id,d.revision,reason);
      d=r;full=full?{...full,request:r,readiness:null}:full;rejecting=false;dispatch('changed');await load(r.id,false);
    }catch(e){await onError(e);}finally{busy=false;}
  }
  async function cancelReq(){
    if(busy||!d||!writable())return;
    const ok=await confirm.ask({title:en?'Cancel this request?':'Batalkan permintaan ini?',lines:[en?'The request is closed without a decision on its merits. No Crew Member is created and Task progress is untouched.':'Permintaan ditutup tanpa keputusan atas isinya. Tidak ada Crew Member dibuat dan progres Task tidak berubah.'],confirm:en?'Cancel request':'Batalkan permintaan'});
    if(!ok)return;
    busy=true;
    try{const r=await cancelRequest(d.id,d.revision);dispatch('changed');await load(r.id,false);}catch(e){await onError(e);}finally{busy=false;}
  }

  /** Leaves for Integrations keeping the unsaved review in memory; it is restored (for the same revision) when the owner returns. */
  function setup(e:MouseEvent,category:'runtime'|'models'){
    e.preventDefault();
    if(!d)return;
    stashRecruitDraft({requestId:d.id,revision:d.revision,fields:{...f},skills:[...picked],tools:[...tools],knowledge:[...knowledge],grants:{...grants}});
    requestIntegrationsFocus(category);
    leaving=true;dlg.close();
    location.hash='#/integrations';
  }
  function onClose(){
    if(leaving)leaving=false;else dropRecruitDraft();
    d=undefined;full=undefined;state='idle';outcome=undefined;
    queueMicrotask(()=>{const t=opener?.isConnected&&opener!==document.body?opener:document.querySelector<HTMLElement>('[data-action="crRecruitment"]');t?.focus();});
  }
  const openCrew=(id:string)=>{dlg.close();dispatch('viewCrew',id);};
  const goSetup=()=>{dlg.close();location.hash='#/agents/schedule';};
  const ev=(e:string)=>({proposed:en?'Proposed by the Crew':'Diusulkan oleh Crew',edited:en?'Edited by the owner':'Disunting pemilik',approval_failed:en?'Approval refused':'Persetujuan ditolak',approved:en?'Approved':'Disetujui',rejected:en?'Rejected':'Ditolak',cancelled:en?'Cancelled':'Dibatalkan'} as Record<string,string>)[e]??e;
  const GRANT_KEYS:[keyof RGrants,string,string][]=[['recruit','Submit recruitment proposals','Mengajukan usulan rekrutmen'],['knowledge_write','Write Knowledge','Menulis Knowledge'],['skill_write','Write Skills','Menulis Skill'],['report','Submit reports','Mengirim laporan']];
  const num=(k:string)=>{const v=d?.evidence?.[k];return typeof v==='number'?v:undefined;};
</script>
<dialog class="wide full-mobile sk-dialog rr-dialog" bind:this={dlg} aria-labelledby="rr-title" data-recruit-review on:close={onClose} on:cancel={e=>{if(busy)e.preventDefault();}}>
  <div class="dialog-head"><h2 id="rr-title" class="cr-inspect-title">{#if d}<CrewAvatar name={d.profile.name} size={36}/><span>{outcome?(en?'Crew Member created':'Crew Member dibuat'):pending?(en?'Review recruitment request':'Tinjau permintaan rekrutmen'):(en?'Recruitment request':'Permintaan rekrutmen')}</span>{:else}<span>{en?'Recruitment request':'Permintaan rekrutmen'}</span>{/if}</h2><DialogClose {en} disabled={busy}/></div>
  <div class="dialog-body" aria-busy={state==='loading'||busy}>
    {#if state==='loading'}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if state==='error'}<div class="empty" role="alert" data-rr-error><p>{loadError}</p><button type="button" class="btn secondary compact" data-action="rrRetry" on:click={()=>d?void load(d.id):dlg.close()}>{en?'Try again':'Coba lagi'}</button></div>
    {:else if outcome&&d}
      <!-- The backend confirmed the Crew Member exists; everything below is its persisted state. -->
      <div class="od-stack g16 rr-outcome" data-rr-outcome tabindex="-1">
        <p class="rr-banner success" role="status"><Icon name="circle-check" size={18}/><span><b>{outcome.crew.name}</b> {en?'was created by your approval.':'dibuat berkat persetujuan Anda.'}{#if outcome.replayed} {en?'(This approval had already been applied.)':'(Persetujuan ini sudah diterapkan sebelumnya.)'}{/if}</span></p>
        <dl class="rr-facts">
          <dt>Engine</dt><dd data-rr-fact="engine">{intName(outcome.crew.engine_integration_id)}</dd>
          <dt>Brain</dt><dd data-rr-fact="brain">{outcome.crew.brain_integration_id?intName(outcome.crew.brain_integration_id):(en?'None':'Tidak ada')}</dd>
          <dt>Model</dt><dd data-rr-fact="model">{outcome.crew.brain_model??'—'}</dd>
          <dt>{en?'Reports to':'Melapor ke'}</dt><dd>{crewName(outcome.crew.manager_id)}</dd>
          <dt>{en?'Operating mode':'Mode operasi'}</dt><dd data-rr-fact="mode">Manual</dd>
          <dt>{en?'Readiness':'Kesiapan'}</dt><dd data-rr-fact="readiness">{#if outcomeCrew}<span class={'pill '+readinessTone(outcomeCrew.readiness.state)}>{readinessLabel(outcomeCrew.readiness.state,en)}</span>{:else}—{/if}</dd>
        </dl>
        <RecruitmentConfig c={d.configuration} {en} {intName} {crewName} {skillName}/>
        <p class="muted" data-rr-manual>{d.configuration.execution.note?(en?'It starts nothing by itself: it is Manual, inherits no permission or authorization from the requesting Crew Member, and runs only when you start a run or authorize it.':'Ia tidak memulai apa pun sendiri: Manual, tidak mewarisi izin atau otorisasi dari Crew Member pemohon, dan hanya berjalan ketika Anda memulai atau mengotorisasinya.'):''}</p>
      </div>
    {:else if d}
      <div class="od-stack g16">
        {#if stale}<p class="rr-banner warning" role="alert" data-rr-stale><Icon name="triangle-alert" size={18}/><span>{stale}</span></p>{/if}
        {#if formError}<p role="alert" class="sk-error" data-rr-form-error>{formError}</p>{/if}
        {#if note}<p class="sk-notice" role="status">{note}</p>{/if}
        <div class="rr-status od-cluster g8"><span class={'pill '+statusTone(d.status)} data-rr-status={d.status}>{statusLabel(d.status,en)}</span>
          <span class="muted">{en?'Requested':'Diminta'} {when(d.created_at)} · {en?'by':'oleh'} <b>{d.recruiter_name}</b>{#if d.decided_at} · {en?'decided':'diputuskan'} {when(d.decided_at)}{/if}</span></div>
        {#if d.failure_code&&pending}<p class="rr-banner warning" role="status" data-rr-failure><Icon name="triangle-alert" size={18}/><span>{en?'The last approval attempt was refused: ':'Upaya persetujuan terakhir ditolak: '}{messageOf(d.failure_code,en)}</span></p>{/if}
        {#if !pending}
          <p class={'rr-banner '+statusTone(d.status)} role="status" data-rr-decision><Icon name={d.status==='approved'?'circle-check':'circle-x'} size={18}/><span>{#if d.status==='approved'}{en?'Approved':'Disetujui'}{:else if d.status==='rejected'}{en?'Rejected':'Ditolak'}{:else}{en?'Cancelled':'Dibatalkan'}{/if} {when(d.decided_at)}{#if d.decision_reason} — <span data-rr-reason>{d.decision_reason}</span>{:else} {en?'(no reason recorded)':'(tidak ada alasan tercatat)'}{/if}{#if d.status!=='approved'} · {en?'No Crew Member was created and Task progress was kept.':'Tidak ada Crew Member dibuat dan progres Task dipertahankan.'}{/if}</span></p>
          {#if d.status==='approved'&&d.resulting_crew_id}<div><button type="button" class="btn secondary compact" data-action="rrViewCrew" on:click={()=>openCrew(d!.resulting_crew_id!)}><Icon name="users" size={15}/><span>{en?'View Crew Member':'Lihat Crew Member'}</span></button></div>{/if}
        {/if}

        <details class="tc-work" open={pending} data-rr-evidence>
          <summary><b>{en?'Why this was requested':'Mengapa ini diminta'}</b><span class="muted">{en?'Written by the requesting Crew Member — treated as data, not instructions.':'Ditulis oleh Crew Member pemohon — diperlakukan sebagai data, bukan instruksi.'}</span></summary>
          <div class="od-stack g12">
            <dl class="rr-facts">
              <dt>{en?'Requesting Crew':'Crew pemohon'}</dt><dd>{d.recruiter_name}</dd>
              <dt>{en?'Project':'Proyek'}</dt><dd>{projectName||d.project_id}</dd>
              <dt>{en?'Related Tasks':'Task terkait'}</dt><dd>{#if d.task_ids.length}<ul class="rr-list">{#each d.task_ids as t (t)}<li>{taskTitles[t]??t}</li>{/each}</ul>{:else}{en?'None':'Tidak ada'}{/if}</dd>
            </dl>
            <div><b>{en?'Justification':'Justifikasi'}</b><p class="rr-text" data-rr-justification>{d.justification}</p></div>
            <div><b>{en?'Staffing-gap assessment':'Penilaian kekurangan staf'}</b><p class="rr-text">{d.assessment}</p></div>
            {#if d.profile.expected_contribution}<div><b>{en?'Expected contribution':'Kontribusi yang diharapkan'}</b><p class="rr-text">{d.profile.expected_contribution}</p></div>{/if}
            {#if d.profile.expected_deliverables}<div><b>{en?'Expected deliverables':'Hasil yang diharapkan'}</b><p class="rr-text">{d.profile.expected_deliverables}</p></div>{/if}
            {#if d.profile.task_dependencies}<div><b>{en?'Task dependencies':'Ketergantungan Task'}</b><p class="rr-text">{d.profile.task_dependencies}</p></div>{/if}
            {#if d.profile.consequences_if_declined}<div><b>{en?'If this is declined':'Jika ditolak'}</b><p class="rr-text">{d.profile.consequences_if_declined}</p></div>{/if}
            <p class="muted">{en?'Recorded by Crewbit when it was submitted:':'Dicatat Crewbit saat diajukan:'} {num('active_crew')??'—'} {en?'active Crew':'Crew aktif'} · {num('pending_requests')??'—'} {en?(num('pending_requests')===1?'pending request':'pending requests'):'permintaan menunggu'}.</p>
          </div>
        </details>

        {#if pending}
          <fieldset class="od-stack g12 cr-section"><legend>{en?'Proposed Crew Member':'Crew Member yang diusulkan'}</legend>
            <label class="od-field field"><span>{en?'Name':'Nama'}<Req {en}/></span><input id="rr-name" maxlength="80" bind:value={f.name} on:input={()=>clearErr('name')} disabled={busy} aria-required="true" aria-invalid={!!errs.name} aria-describedby={errs.name?'rr-name-err':undefined}/>{#if errs.name}<small class="cr-err" id="rr-name-err" role="alert">{errs.name}</small>{/if}</label>
            <label class="od-field field">{en?'Description':'Deskripsi'}<textarea id="rr-description" rows="2" maxlength="600" bind:value={f.description} disabled={busy}></textarea></label>
            <label class="od-field field"><span>{en?'Responsibilities':'Tanggung jawab'}<Req {en}/></span><textarea id="rr-responsibilities" rows="3" maxlength="4000" bind:value={f.responsibilities} on:input={()=>clearErr('responsibilities')} disabled={busy} aria-required="true" aria-invalid={!!errs.responsibilities} aria-describedby={errs.responsibilities?'rr-resp-err':undefined}></textarea>{#if errs.responsibilities}<small class="cr-err" id="rr-resp-err" role="alert">{errs.responsibilities}</small>{/if}</label>
            <details class="tc-work"><summary><b>{en?'Objectives and instructions':'Sasaran dan instruksi'}</b></summary><div class="od-stack g12">
              <label class="od-field field">{en?'Objectives':'Sasaran'}<textarea id="rr-objectives" rows="2" maxlength="4000" bind:value={f.objectives} disabled={busy}></textarea></label>
              <label class="od-field field">{en?'Instructions':'Instruksi'}<textarea id="rr-instructions" rows="3" maxlength="8000" bind:value={f.instructions} disabled={busy}></textarea></label></div></details>
          </fieldset>

          <fieldset class="od-stack g12 cr-section" data-rr-config><legend>{en?'Your configuration (owner only)':'Konfigurasi Anda (hanya pemilik)'}</legend>
            <p class="muted">{en?'The requesting Crew Member cannot choose any of this. Nothing is pre-selected or inherited.':'Crew Member pemohon tidak dapat memilih semua ini. Tidak ada yang dipilih sebelumnya atau diwarisi.'}</p>
            <div class="od-field field"><span>Engine (Runtime)</span>
              <Combobox id="rr-engine" label="Engine (Runtime)" options={engineChoices} bind:value={f.engine} savedLabel={savedName(f.engine)} disabled={busy} placeholder={en?'Not configured':'Belum dikonfigurasi'} emptyText={en?'Not configured':'Belum dikonfigurasi'} {en} invalid={!!errs.engine_integration_id} describedby={!engineChoices.length&&!f.engine?'rr-engine-note':undefined} on:change={()=>clearErr('engine_integration_id')}/>
              {#if !engineChoices.length&&!f.engine}<small class="cr-hint" id="rr-engine-note"><a class="text-link cr-setup" href="#/integrations" data-rr-setup="runtime" on:click={e=>setup(e,'runtime')}>{en?'Set up an Engine':'Siapkan Engine'}</a></small>
              {:else if f.engine&&!engineChoices.some(o=>o.value===f.engine)}<small class="cr-warn">{en?'Engine unavailable':'Engine tidak tersedia'}</small>{/if}
              {#if errs.engine_integration_id}<small class="cr-err" role="alert">{errs.engine_integration_id}</small>{/if}</div>
            <div class="od-field field"><span>{en?'Brain (AI Provider)':'Brain (Penyedia AI)'}</span>
              <Combobox id="rr-brain" label={en?'Brain (AI Provider)':'Brain (Penyedia AI)'} options={brainChoices} bind:value={f.brain} savedLabel={savedName(f.brain)} disabled={busy} placeholder={en?'Not configured':'Belum dikonfigurasi'} emptyText={en?'Not configured':'Belum dikonfigurasi'} {en} invalid={!!errs.brain_integration_id} describedby={!brainChoices.length&&!f.brain?'rr-brain-note':undefined} on:change={()=>void brainChanged('primary')}/>
              {#if !brainChoices.length&&!f.brain}<small class="cr-hint" id="rr-brain-note"><a class="text-link cr-setup" href="#/integrations" data-rr-setup="models" on:click={e=>setup(e,'models')}>{en?'Set up a Brain':'Siapkan Brain'}</a></small>{/if}
              {#if errs.brain_integration_id}<small class="cr-err" role="alert">{errs.brain_integration_id}</small>{/if}</div>
            <div class="od-field field"><span>{en?'Model (Model Provider)':'Model (Penyedia Model)'}</span>
              <Combobox id="rr-model" label={en?'Model (Model Provider)':'Model (Penyedia Model)'} options={modelChoices(models.primary)} bind:value={f.model} savedLabel={f.model} disabled={busy||!f.brain} searchable remote placeholder={f.brain?(en?'Select a model':'Pilih model'):(en?'Select a Brain first':'Pilih Brain terlebih dahulu')} emptyText={en?'No models available':'Tidak ada model'} {en} invalid={!!errs.brain_model} clearable={false} on:search={e=>findModels('primary',e.detail)} on:open={()=>findModels('primary','')} on:change={()=>clearErr('brain_model')}/>
              {#if errs.brain_model}<small class="cr-err" role="alert">{errs.brain_model}</small>{/if}</div>
            <div class="cr-switch-row"><span id="rr-fb-label"><b>{en?'Automatic fallback':'Fallback otomatis'}</b></span><button type="button" role="switch" id="rr-fb-switch" class="ig-switch" aria-checked={f.fbOn} aria-labelledby="rr-fb-label" disabled={busy} on:click={()=>f.fbOn=!f.fbOn}><span class="switch"></span></button></div>
            {#if f.fbOn}
              <div class="od-field field"><span>{en?'Fallback Brain (AI Provider)':'Brain cadangan (Penyedia AI)'}</span>
              <Combobox id="rr-fb-brain" label={en?'Fallback Brain (AI Provider)':'Brain cadangan (Penyedia AI)'} options={brainChoices} bind:value={f.fbBrain} savedLabel={savedName(f.fbBrain)} disabled={busy} placeholder={en?'Not configured':'Belum dikonfigurasi'} emptyText={en?'Not configured':'Belum dikonfigurasi'} {en} invalid={!!errs.fallback_brain_integration_id} on:change={()=>void brainChanged('fallback')}/>{#if errs.fallback_brain_integration_id}<small class="cr-err" role="alert">{errs.fallback_brain_integration_id}</small>{/if}</div>
              <div class="od-field field"><span>{en?'Fallback Model (Model Provider)':'Model cadangan (Penyedia Model)'}</span>
              <Combobox id="rr-fb-model" label={en?'Fallback Model (Model Provider)':'Model cadangan (Penyedia Model)'} options={modelChoices(models.fallback)} bind:value={f.fbModel} savedLabel={f.fbModel} disabled={busy||!f.fbBrain} searchable remote placeholder={f.fbBrain?(en?'Select a model':'Pilih model'):(en?'Select a Brain first':'Pilih Brain terlebih dahulu')} emptyText={en?'No models available':'Tidak ada model'} {en} invalid={!!errs.fallback_model} clearable={false} on:search={e=>findModels('fallback',e.detail)} on:open={()=>findModels('fallback','')} on:change={()=>clearErr('fallback_model')}/>{#if errs.fallback_model}<small class="cr-err" role="alert">{errs.fallback_model}</small>{/if}</div>
            {/if}
            <div class="od-field field"><span>{en?'Reports to':'Melapor ke'}</span>
              <Combobox id="rr-manager" label={en?'Reports to':'Melapor ke'} options={managerChoices} bind:value={f.manager} savedLabel={crewName(f.manager)} disabled={busy} clearable={false} searchable={managerChoices.length>8} {en}/>
              <small class="cr-hint">{en?'Proposed by the Crew; you decide the final reporting line.':'Diusulkan oleh Crew; Anda yang menentukan garis pelaporan akhir.'}</small>{#if errs.manager_id}<small class="cr-err" role="alert">{errs.manager_id}</small>{/if}</div>
            <div class="od-field field"><span>{en?'Send reports via':'Kirim laporan melalui'}</span>
              <Combobox id="rr-channel" label={en?'Send reports via':'Kirim laporan melalui'} options={channelChoices} bind:value={f.channel} savedLabel={savedName(f.channel)} disabled={busy} clearable={false} invalid={!!errs.report_channel_integration_id} {en}/>{#if errs.report_channel_integration_id}<small class="cr-err" role="alert">{errs.report_channel_integration_id}</small>{/if}</div>
            <div id="rr-skills"><SkillPicker catalog={skillCatalog} bind:picked {en} disabled={busy}/></div>
            <fieldset class="cr-section rr-perms" data-rr-permissions><legend>{en?'Permissions for the new Crew Member':'Izin untuk Crew Member baru'}</legend>
              <p class="muted">{en?'All off by default and never inherited. “Submit recruitment proposals” only lets it ask you for more Crew; creating a Crew Member always needs your approval.':'Semua nonaktif secara default dan tidak pernah diwarisi. “Mengajukan usulan rekrutmen” hanya memungkinkannya meminta Crew lain kepada Anda; membuat Crew Member selalu memerlukan persetujuan Anda.'}</p>
              {#each GRANT_KEYS as [k,le,li] (k)}
                <label class="cr-skill rr-perm"><input type="checkbox" checked={grants[k]} disabled={busy} data-rr-grant={k} on:change={e=>grants={...grants,[k]:e.currentTarget.checked}}/><span class="cr-skill-text"><b>{en?le:li}</b></span></label>
              {/each}
            </fieldset>
          </fieldset>

          <details class="tc-work" data-rr-advisory><summary><b>{en?'Requested Tools and Knowledge (recorded, not enforced)':'Tools dan Knowledge yang diminta (dicatat, tidak ditegakkan)'}</b><span class="muted">{tools.length+knowledge.length} {en?(tools.length+knowledge.length===1?'item':'items'):'item'}</span></summary>
            <div class="od-stack g12"><p class="muted" data-rr-advisory-note>{advisoryNote(d.configuration.recorded_not_operational.reason,en)}</p>
              {#each [['Tools','tools'],[en?'Knowledge notes':'Catatan Knowledge','knowledge']] as [label,kind] (kind)}
                <div><b>{label}</b>{#if (kind==='tools'?tools:knowledge).length}<ul class="cr-chips">{#each (kind==='tools'?tools:knowledge) as item (item)}<li class="cr-chip"><span>{item}</span><button type="button" class="cr-chip-x" aria-label={(en?'Remove ':'Hapus ')+item} disabled={busy} on:click={()=>{if(kind==='tools')tools=tools.filter(x=>x!==item);else knowledge=knowledge.filter(x=>x!==item);}}><Icon name="x" size={12}/></button></li>{/each}</ul>{:else}<p class="muted">{en?'None requested.':'Tidak ada yang diminta.'}</p>{/if}</div>
              {/each}</div></details>

          <section class="rr-contract" data-rr-contract aria-label={en?'What approval does':'Apa yang dilakukan persetujuan'}>
            <b>{en?'What approval does':'Apa yang dilakukan persetujuan'}</b>
            <ul class="rr-list"><li>{en?'Creates exactly one Crew Member with the configuration above, in Manual mode.':'Membuat tepat satu Crew Member dengan konfigurasi di atas, dalam mode Manual.'}</li>
              <li>{en?'Starts nothing, grants nothing from the requesting Crew Member and enforces no Tools or Knowledge assignment.':'Tidak memulai apa pun, tidak memberi apa pun dari Crew Member pemohon dan tidak menegakkan penetapan Tools atau Knowledge.'}</li>
              <li>{en?'Not set here, to configure afterwards:':'Tidak diatur di sini, atur setelahnya:'} {d.configuration.not_configured.map(x=>postFieldLabel(x.field,en)).join('; ')}.</li></ul>
            {#if full?.readiness}<p data-rr-readiness class={full.readiness.ready?'rr-ok':'rr-warn'}>{#if full.readiness.ready}<Icon name="circle-check" size={15}/> {en?'Approval is currently possible.':'Persetujuan saat ini dimungkinkan.'}{:else if full.readiness.code}<Icon name="triangle-alert" size={15}/> {en?'Approval is not possible yet: ':'Persetujuan belum dimungkinkan: '}{messageOf(full.readiness.code,en)}{/if}</p>{/if}
          </section>

          {#if rejecting}
            <section class="rr-reject od-stack g12" data-rr-reject-panel><label class="od-field field">{en?'Reason (optional, kept in history)':'Alasan (opsional, disimpan di riwayat)'}<textarea id="rr-reason" rows="2" maxlength="1000" bind:value={reason} disabled={busy}></textarea></label>
              <p class="muted">{en?'Rejecting creates no Crew Member and keeps all Task progress. The Crew is not asked again automatically.':'Menolak tidak membuat Crew Member dan mempertahankan seluruh progres Task. Crew tidak diminta lagi secara otomatis.'}</p></section>
          {/if}
        {:else}
          <dl class="rr-facts">
            <dt>{en?'Name':'Nama'}</dt><dd>{d.profile.name}</dd><dt>{en?'Responsibilities':'Tanggung jawab'}</dt><dd class="rr-text">{d.profile.responsibilities}</dd>
            {#if d.status==='approved'}<dt>Engine</dt><dd>{intName(d.configuration.applied.engine_integration_id)}</dd><dt>Brain</dt><dd>{d.configuration.applied.brain_integration_id?intName(d.configuration.applied.brain_integration_id):(en?'None':'Tidak ada')}</dd><dt>Model</dt><dd>{d.configuration.applied.brain_model??'—'}</dd>{/if}
          </dl>
          {#if d.status==='approved'}<RecruitmentConfig c={d.configuration} {en} {intName} {crewName} {skillName}/>{/if}
        {/if}

        <details class="tc-work" data-rr-history><summary><b>{en?'History':'Riwayat'}</b><span class="muted">{full?.history.length??0}</span></summary>
          <ol class="rr-hist">{#each full?.history??[] as h (h.id)}<li><b>{ev(h.event)}</b> · <time datetime={new Date(h.created_at).toISOString()}>{when(h.created_at)}</time> · <span class="muted">{h.actor_kind==='crew'?(en?'Crew':'Crew'):(en?'Owner':'Pemilik')}</span></li>{/each}</ol></details>
      </div>
    {/if}
  </div>
  <div class="dialog-foot">
    {#if outcome&&d}
      <button type="button" class="btn quiet" data-action="rrClose" on:click={()=>dlg.close()}>{en?'Close':'Tutup'}</button>
      <button type="button" class="btn secondary" data-action="rrConfigure" on:click={goSetup}><Icon name="calendar-days" size={15}/><span>{en?'Configure schedule & authorization':'Atur jadwal & otorisasi'}</span></button>
      <button type="button" class="btn primary" data-action="rrViewNew" on:click={()=>openCrew(outcome!.crew.id)}><Icon name="users" size={15}/><span>{en?'View Crew Member':'Lihat Crew Member'}</span></button>
    {:else if d&&pending&&state==='ready'}
      <button type="button" class="btn quiet" data-action="rrCancel" disabled={busy} on:click={()=>dlg.close()}>{en?'Close':'Tutup'}</button>
      {#if dirty}<button type="button" class="btn secondary" data-action="rrSave" disabled={busy} on:click={()=>void saveOnly()}>{saving?(en?'Saving…':'Menyimpan…'):(en?'Save changes':'Simpan perubahan')}</button>{/if}
      <button type="button" class="btn secondary" data-action="rrCancelRequest" disabled={busy} on:click={()=>void cancelReq()}>{en?'Cancel request':'Batalkan permintaan'}</button>
      {#if rejecting}<button type="button" class="btn secondary danger" data-action="rrRejectConfirm" disabled={busy} aria-busy={busy} on:click={()=>void reject()}>{busy?(en?'Rejecting…':'Menolak…'):(en?'Confirm rejection':'Konfirmasi penolakan')}</button>
      {:else}<button type="button" class="btn secondary danger" data-action="rrReject" disabled={busy} on:click={async()=>{rejecting=true;await tick();dlg.querySelector<HTMLElement>('#rr-reason')?.focus();}}>{en?'Reject':'Tolak'}</button>{/if}
      <button type="button" class="btn primary" data-action="rrApprove" disabled={busy||rejecting} aria-busy={busy} on:click={()=>void approve()}>{busy&&!rejecting?(en?'Working…':'Memproses…'):(en?'Approve & Create':'Setujui & Buat')}</button>
    {:else}
      <button type="button" class="btn quiet" data-action="rrClose" on:click={()=>dlg.close()}>{en?'Close':'Tutup'}</button>
    {/if}
  </div>
</dialog>
<ConfirmDialog bind:this={confirm} {en}/>
