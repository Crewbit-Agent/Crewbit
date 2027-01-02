<script lang="ts">
  // Global Notification modal (#203): opened from the header bell on any page. Unread/Read tabs over the existing
  // /api/v1/alerts records; nothing is marked read by opening it; paging is on demand.
  import {createEventDispatcher,tick} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import NotificationPrefs from './NotificationPrefs.svelte';
  import {AuthApiError,hasSessionToken,listAlertsPage,markAlertsRead,listIntegrations,listProjects,type Alert} from './lib/api/auth';
  import {getExecution,getCrew} from './lib/api/crew';
  import {getIncident} from './lib/api/crewHealth';
  import {getProgress} from './lib/api/taskContinuity';
  import {getSkill} from './lib/api/skills';
  import {getReport,reportNotice} from './lib/api/reports';
  import {listRequests,getRequest,requestIdOf,statusLabel,statusTone,type RSummary} from './lib/api/recruitment';
  export let en=true;
  export let locale:'en'|'id'='en';
  export let unread=0;
  const dispatch=createEventDispatcher<{reauth:void;unread:number;go:{route:string;open?:{kind:'execution'|'crew'|'incident'|'task'|'recruitment'|'report';id:string}}}>();
  const PAGE=20;
  let prefs:NotificationPrefs;
  let dlg:HTMLDialogElement,tab:'unread'|'read'=(('unread')),items:Alert[]=[],more=false,loading=false,loadingMore=false,error='',actionError='',busy:Record<string,boolean>={},markingAll=false,seq=0,needLogin=false;
  export async function open(){
    tab='unread';items=[];more=false;error='';actionError='';needLogin=false;
    if(!dlg.open)dlg.showModal();
    await load(true);
  }
  async function load(reset:boolean){
    const mine=++seq;
    if(reset)loading=true;else loadingMore=true;
    try{
      const r=await listAlertsPage({state:tab,offset:reset?0:items.length,limit:PAGE+1});
      if(mine!==seq)return;
      more=r.notifications.length>PAGE;
      const page=r.notifications.slice(0,PAGE);
      items=reset?page:[...items,...page.filter(p=>!items.some(i=>i.id===p.id))];
      error='';unread=r.unread;dispatch('unread',r.unread);
      void hydrate(page);
    }catch(e){if(mine===seq)error=e instanceof AuthApiError&&e.status===401?(en?'Your session ended. Sign in again.':'Sesi berakhir. Masuk lagi.'):(en?'Notifications could not be loaded.':'Notifikasi tidak dapat dimuat.');}
    finally{if(mine===seq){loading=false;loadingMore=false;}}
  }
  /** Recruitment notices (#216): the persisted request is the source of truth for who/what/status; one bounded list query plus the project
   * names, only when a recruitment notice is on the page (never one request per row). The notification text itself decides nothing. */
  let reqs:Record<string,RSummary>={},projects:Record<string,string>={};
  async function hydrate(page:Alert[]){
    if(!page.some(a=>a.kind.startsWith('crew.recruitment_')))return;
    try{
      const [r,ps]=await Promise.all([listRequests({limit:100}),listProjects().catch(()=>[])]);
      reqs={...reqs,...Object.fromEntries(r.items.map(x=>[x.id,x]))};projects={...projects,...Object.fromEntries(ps.map(x=>[x.id,x.name]))};
    }catch{/* the notice still shows its own summary and the Review Request action loads the request itself */}
  }
  const isRecruit=(a:Alert)=>a.kind.startsWith('crew.recruitment_')&&!!requestIdOf(a.entity_id);
  function pick(t:'unread'|'read'){if(tab===t)return;tab=t;items=[];more=false;actionError='';void load(true);}
  async function read(a:Alert):Promise<boolean>{
    if(busy[a.id])return false;
    if(!hasSessionToken()){needLogin=true;return false;} // a restored session is read-only until the owner signs in again (same rule as every other write)
    busy={...busy,[a.id]:true};actionError='';
    try{
      const r=await markAlertsRead({ids:[a.id]});
      unread=r.unread;dispatch('unread',r.unread);
      if(tab==='unread')items=items.filter(i=>i.id!==a.id);else items=items.map(i=>i.id===a.id?{...i,read:true}:i);
      return true;
    }catch{actionError=en?'Could not update this notification. Try again.':'Notifikasi tidak dapat diperbarui. Coba lagi.';return false;}
    finally{const b={...busy};delete b[a.id];busy=b;}
  }
  async function readAll(){
    if(markingAll)return;
    if(!hasSessionToken()){needLogin=true;return;}
    markingAll=true;actionError='';
    try{const r=await markAlertsRead({all:true});unread=r.unread;dispatch('unread',r.unread);items=[];more=false;await load(true);}
    catch{actionError=en?'Could not mark all as read. Try again.':'Tidak dapat menandai semua dibaca. Coba lagi.';}
    finally{markingAll=false;}
  }
  // ---- contextual destinations: only persisted ids, verified before navigating ----
  type Dest={route:string;open?:{kind:'execution'|'crew'|'incident'|'task'|'recruitment'|'report';id:string};check:()=>Promise<unknown>};
  function dest(a:Alert):Dest|undefined{
    const e=a.entity_id??'';
    // Recovery (#205): failures, interruptions, limit hits and owner-action notices open the matching incident (or the Recovery tab)
    if(a.kind==='crew.execution_interrupted'&&e==='crew-exec:interrupted')return {route:'agents/recovery',check:async()=>true};
    if((a.kind==='crew.execution_failed'||a.kind==='crew.execution_interrupted'||a.kind==='crew.budget_exceeded'||a.kind==='crew.recovery_required')&&e.startsWith('crew-exec:')){const id=e.split(':')[1]??'';if(id)return {route:'agents/recovery',open:{kind:'incident',id},check:()=>getIncident(id)};}
    if(a.kind.startsWith('crew.execution_')&&e.startsWith('crew-exec:')){const id=e.split(':')[1]??'';if(id)return {route:'agents',open:{kind:'execution',id},check:()=>getExecution(id)};}
    // Task continuity (#207 Slice 3c): `task:<id>:…` notices open that Task's Kanban detail (where progress, checkpoint and the
    // Continue Task action live). A Task that no longer exists is reported as gone, never as a dead link.
    if(a.kind.startsWith('crew.task_')&&e.startsWith('task:')){const id=e.split(':')[1]??'';if(id)return {route:'kanban',open:{kind:'task',id},check:async()=>{if(!(await getProgress(id)).progress)throw new Error('gone');}};}
    // Scheduler (#207): an automatically started execution opens its record; scheduling notices open the Schedule tab
    if(a.kind==='crew.schedule_started'&&e.startsWith('crew-exec:')){const id=e.split(':')[1]??'';if(id)return {route:'agents',open:{kind:'execution',id},check:()=>getExecution(id)};}
    if((a.kind.startsWith('crew.schedule_')||a.kind.startsWith('crew.scheduler_'))&&(e.startsWith('crew-sched:')||e.startsWith('scheduler:')))return {route:'agents/schedule',check:async()=>true};
    // Recruitment (#216 Slice B): opens the review/decision of the persisted request; reading the notice decides nothing.
    if(a.kind.startsWith('crew.recruitment_')){const id=requestIdOf(e);if(id)return {route:'agents',open:{kind:'recruitment',id},check:async()=>{if(!reqs[id])await getRequest(id);}};}
    // Reports (#216 Slice C): a Crew claim opens its report; a manager-availability notice opens the Crew Member concerned.
    if(a.kind==='crew.report'&&e.startsWith('rpt_'))return {route:'agents',open:{kind:'report',id:e},check:()=>getReport(e)};
    if(a.kind==='crew.report_escalation'&&e.includes(':')){const id=e.split(':')[1]??'';if(id)return {route:'agents',open:{kind:'crew',id},check:()=>getCrew(id)};}
    if(a.kind==='crew.recruited'&&e)return {route:'agents',open:{kind:'crew',id:e},check:()=>getCrew(e)};
    if((a.kind==='skill.created'||a.kind==='skill.updated')&&e)return {route:'skills',check:()=>getSkill(e)};
    if(a.kind.startsWith('knowledge.')&&e)return {route:'knowledge',check:async()=>true};
    if(a.kind.startsWith('integration.')&&e)return {route:'integrations',check:async()=>{if(!(await listIntegrations()).items.some(i=>i.id===e))throw new Error('gone');}};
    return undefined;
  }
  let gone:Record<string,boolean>={};
  async function activate(a:Alert){
    const d=dest(a);
    if(!d){if(!a.read)await read(a);return;}
    try{await d.check();}catch{gone={...gone,[a.id]:true};if(!a.read)await read(a);return;}
    if(!a.read&&!(await read(a)))return;
    dlg.close();
    dispatch('go',{route:d.route,open:d.open});
  }
  const ICON:Record<string,string>={'crew.execution_completed':'circle-check','crew.execution_failed':'circle-x','crew.execution_cancelled':'circle-x','crew.execution_started':'play','crew.execution_interrupted':'triangle-alert','crew.recruited':'users','crew.recruitment_requested':'users','crew.recruitment_decided':'users','crew.unauthorized':'shield-alert','crew.recovery_required':'shield-alert','crew.schedule_started':'play','crew.schedule_failing':'triangle-alert','crew.schedule_authorization':'shield-alert','crew.schedule_budget':'triangle-alert','crew.scheduler_paused':'pause','crew.scheduler_resumed':'play','crew.task_completed':'circle-check','crew.task_partial':'hourglass','crew.task_blocked':'lock','crew.task_review':'eye','crew.task_continued':'play','crew.task_continuation_refused':'triangle-alert','crew.task_budget_exhausted':'wallet'};
  const icon=(a:Alert)=>ICON[a.kind]??(a.kind.startsWith('skill.')?'sparkles':a.kind.startsWith('knowledge.')?'book-open':a.kind.startsWith('integration.')?'plug':a.severity==='error'?'circle-alert':a.severity==='warning'?'triangle-alert':'info');
  const TITLES:Record<string,[string,string]>={
    'crew.execution_started':['Execution started','Eksekusi dimulai'],'crew.execution_completed':['Execution completed','Eksekusi selesai'],'crew.execution_failed':['Execution failed','Eksekusi gagal'],
    'crew.execution_cancelled':['Execution cancelled','Eksekusi dibatalkan'],'crew.execution_interrupted':['Execution interrupted','Eksekusi terputus'],'crew.fallback_activated':['Fallback used','Fallback dipakai'],
    'crew.budget_exceeded':['Execution limit reached','Batas eksekusi tercapai'],'crew.recovery_required':['Recovery needs your decision','Pemulihan perlu keputusan Anda'],'crew.recruited':['Crew Member recruited','Crew Member direkrut'],'crew.recruit_limit':['Recruitment limit','Batas rekrutmen'],
    'crew.schedule_started':['Scheduled work started','Pekerjaan terjadwal dimulai'],'crew.schedule_failing':['Scheduled work cannot start','Pekerjaan terjadwal tidak dapat dimulai'],'crew.schedule_authorization':['Authorization needed','Perlu otorisasi'],
    'crew.schedule_budget':['Period budget used','Anggaran periode habis'],'crew.scheduler_paused':['Automatic dispatch paused','Pengiriman otomatis dijeda'],'crew.scheduler_resumed':['Automatic dispatch resumed','Pengiriman otomatis dilanjutkan'],
    'crew.task_completed':['Task complete','Task selesai'],'crew.task_partial':['Task partly done','Task sebagian selesai'],'crew.task_blocked':['Task blocked','Task terblokir'],'crew.task_review':['Task needs your review','Task perlu tinjauan Anda'],
    'crew.task_continued':['Task continued','Task dilanjutkan'],'crew.task_continuation_refused':['Continuation refused','Kelanjutan ditolak'],'crew.task_budget_exhausted':['Task budget used up','Anggaran Task habis'],
    'crew.recruit_rejected':['Recruitment rejected','Rekrutmen ditolak'],'crew.recruitment_requested':['Recruitment needs your approval','Rekrutmen menunggu persetujuan Anda'],'crew.recruitment_decided':['Recruitment decision recorded','Keputusan rekrutmen tercatat'],'crew.unauthorized':['Request refused','Permintaan ditolak'],'crew.operation_failed':['Operation failed','Operasi gagal'],
    'crew.redundant_skills':['Possible redundant Skills','Kemungkinan Skill redundan'],'crew.redundant_knowledge':['Possible redundant Knowledge','Kemungkinan Knowledge redundan'],'crew.report':['Crew report','Laporan Crew'],'crew.report_escalation':['Report needs attention','Laporan perlu perhatian'],
    'knowledge.created':['Knowledge created','Knowledge dibuat'],'knowledge.imported':['Knowledge imported','Knowledge diimpor'],'knowledge.updated':['Knowledge updated','Knowledge diperbarui'],
    'skill.created':['Skill created','Skill dibuat'],'skill.updated':['Skill updated','Skill diperbarui'],'integration.unavailable':['Integration unavailable','Integrasi tidak tersedia'],'integration.recovered':['Integration available','Integrasi tersedia lagi']};
  const title=(a:Alert)=>TITLES[a.kind]?.[en?0:1]??(en?'Notification':'Notifikasi');
  const rtf=()=>new Intl.RelativeTimeFormat(locale,{numeric:'auto'});
  function ago(t:number){
    const s=Math.round((t-Date.now())/1000),a=Math.abs(s);
    if(a<45)return rtf().format(0,'second');
    if(a<3600)return rtf().format(Math.round(s/60),'minute');
    if(a<86400)return rtf().format(Math.round(s/3600),'hour');
    if(a<2592000)return rtf().format(Math.round(s/86400),'day');
    return new Intl.DateTimeFormat(locale,{dateStyle:'medium'}).format(t);
  }
  $: badge=unread>99?'99+':String(unread);
  void tick;
</script>
<NotificationPrefs bind:this={prefs} {en} reauth={()=>{dlg.close();dispatch('reauth');}}/>
<dialog class="nt-dialog" bind:this={dlg} aria-labelledby="nt-title" data-notifications>
  <div class="dialog-head od-row g12"><h2 id="nt-title" class="nt-title"><Icon name="bell" size={20}/><span>{en?'Notifications':'Notifikasi'}</span>{#if unread}<span class="count neutral" data-nt-count aria-label={(en?'Unread: ':'Belum dibaca: ')+unread}>{badge}</span>{/if}</h2><DialogClose {en}/></div>
  <div class="nt-tabs"><div class="nt-tablist" role="tablist" aria-label={en?'Notification state':'Status notifikasi'}>
    <button type="button" role="tab" id="nt-tab-unread" aria-selected={tab==='unread'} aria-controls="nt-panel" data-nt-tab="unread" on:click={()=>pick('unread')}>{en?'Unread':'Belum Dibaca'}</button>
    <button type="button" role="tab" id="nt-tab-read" aria-selected={tab==='read'} aria-controls="nt-panel" data-nt-tab="read" on:click={()=>pick('read')}>{en?'Read':'Sudah Dibaca'}</button></div>
    {#if tab==='unread'&&items.length}<button type="button" class="btn quiet compact nt-all" data-action="ntReadAll" disabled={markingAll} on:click={()=>void readAll()}><Icon name="check" size={14}/><span>{en?'Mark all as read':'Tandai semua dibaca'}</span></button>{/if}
    <button type="button" class="btn quiet compact nt-all" data-action="nfPrefs" on:click={()=>void prefs.open()}><Icon name="sliders-horizontal" size={14}/><span>{en?'Preferences':'Preferensi'}</span></button>
  </div>
  <div class="dialog-body nt-body" id="nt-panel" role="tabpanel" aria-labelledby={'nt-tab-'+tab} aria-live="polite">
    {#if needLogin}<p role="alert" class="sk-error" data-nt-login>{en?'Sign in again to change notifications.':'Masuk lagi untuk mengubah notifikasi.'} <button type="button" class="btn secondary compact" data-action="ntSignIn" on:click={()=>{dlg.close();dispatch('reauth');}}>{en?'Sign in':'Masuk'}</button></p>{/if}
    {#if actionError}<p role="alert" class="sk-error" data-nt-action-error>{actionError}</p>{/if}
    {#if loading}<p role="status" class="muted">{en?'Loading…':'Memuat…'}</p>
    {:else if error}<div class="empty" role="alert" data-nt-error><p>{error}</p><button type="button" class="btn secondary compact" data-action="ntRetry" on:click={()=>void load(true)}>{en?'Try again':'Coba lagi'}</button></div>
    {:else if !items.length}<p class="empty muted" data-nt-empty={tab}>{tab==='unread'?(en?'You’re all caught up.':'Semua sudah terbaca.'):(en?'No read notifications.':'Belum ada notifikasi yang dibaca.')}</p>
    {:else}
      <ul class="nt-list" data-nt-list={tab}>
        {#each items as a (a.id)}
          <li class="nt-row" class:unread={!a.read} data-nt-id={a.id} data-nt-kind={a.kind}>
            <button type="button" class="nt-item" disabled={!!busy[a.id]} on:click={()=>void activate(a)}>
              <span class="nt-icon" aria-hidden="true"><Icon name={icon(a)} size={18}/></span>
              <span class="nt-text"><b>{title(a)}</b>{#if !(isRecruit(a)&&reqs[requestIdOf(a.entity_id)])}<span class="nt-desc">{a.kind==='crew.report_escalation'?reportNotice(a.summary,en):a.summary}</span>{/if}
                {#if isRecruit(a)}{@const rq=reqs[requestIdOf(a.entity_id)]}{#if rq}<span class="nt-recruit" data-nt-recruit={rq.id} data-nt-recruit-status={rq.status}>
                <span class="rr-line"><span class={'pill '+statusTone(rq.status)}>{statusLabel(rq.status,en)}</span></span>
                <span class="rr-line">{en?'Requested by':'Diminta oleh'} <b>{rq.recruiter_name}</b> · {en?'proposed':'diusulkan'}: <b>{rq.name}</b>{rq.role?` (${rq.role})`:''}</span>
                <span class="rr-line">{en?'Project':'Proyek'}: {projects[rq.project_id]??rq.project_id}{rq.task_ids.length?` · ${rq.task_ids.length} ${en?(rq.task_ids.length===1?'related Task':'related Tasks'):'Task terkait'}`:''}</span>
                <span class="rr-line">{rq.justification.length>180?rq.justification.slice(0,180)+'…':rq.justification}</span>
                <span class="rr-line muted">{en?'Requested':'Diminta'} <time datetime={new Date(rq.created_at).toISOString()}>{ago(rq.created_at)}</time>{#if rq.decided_at} · {en?'decided':'diputuskan'} <time datetime={new Date(rq.decided_at).toISOString()}>{ago(rq.decided_at)}</time>{/if}</span></span>{/if}{/if}
                <small class="muted"><time datetime={new Date(a.last_at).toISOString()}>{ago(a.last_at)}</time>{#if a.occurrences>1} · ×{a.occurrences}{/if}{#if gone[a.id]} · <span data-nt-gone>{en?'No longer available':'Tidak tersedia lagi'}</span>{/if}</small></span>
              {#if !a.read}<span class="nt-dot" data-nt-dot title={en?'Unread':'Belum dibaca'}></span><span class="sr">{en?'Unread':'Belum dibaca'}</span>{/if}
            </button>
            {#if isRecruit(a)}{@const decided=!!reqs[requestIdOf(a.entity_id)]&&reqs[requestIdOf(a.entity_id)]?.status!=='pending'}<div class="nt-actions"><button type="button" class="btn secondary compact" data-action="ntReview" disabled={!!busy[a.id]} on:click={()=>void activate(a)}><Icon name={decided?'eye':'pencil'} size={14}/><span>{decided?(en?'View decision':'Lihat keputusan'):(en?'Review Request':'Tinjau Permintaan')}</span></button></div>{/if}
          </li>
        {/each}
      </ul>
      {#if more}<button type="button" class="btn quiet compact" data-action="ntMore" disabled={loadingMore} on:click={()=>void load(false)}>{loadingMore?(en?'Loading…':'Memuat…'):(en?'Load more':'Muat lebih banyak')}</button>{/if}
    {/if}
  </div>
</dialog>
