<script lang="ts">
  // Crew → Schedule (#207): per-Crew operating mode, working schedule and — since Slice 2 — the scheduler's real state:
  // workspace dispatch (active / paused / why not), Heartbeat facts the scheduler recorded, the owner's automatic-execution
  // authorization with its budget, and the work assigned to the member. Nothing is invented: a member never evaluated
  // shows "None recorded". Engine, Brain and Model are never editable here.
  import {onMount,onDestroy,tick} from 'svelte';
  import Icon from './Icon.svelte';
  import CrewAvatar from './CrewAvatar.svelte';
  import DialogClose from './DialogClose.svelte';
  import Req from './Req.svelte';
  import {AuthApiError} from './lib/api/auth';
  import {crewProblem} from './lib/api/crew';
  import {listProjects,type Project} from './lib/api/auth';
  import {listSchedules,getSchedule,saveSchedule,pauseSchedule,resumeSchedule,pauseScheduler,resumeScheduler,getPolicy,savePolicy,revokePolicy,getHeartbeat,getSchedulerTasks,assignTask,outcomeLabel,outcomeTone,dispatchReason,PRIORITIES,PRIORITY_NAMES,type PolicyDetail,type HeartbeatEntry,type TaskRow,DAYS,DAY_NAMES,MODES,MODE_HELP,HEARTBEAT_LABEL,dutyLabel,dutyTone,modeLabel,reasonLabel,scheduleError,timeZones,inZone,daysSummary,type ScheduleItem,type ScheduleOverview,type ScheduleDetail,type Mode,type Day} from './lib/api/crewSchedule';
  import {contLabel,contTone,codeText} from './lib/api/taskContinuity';
  export let locale:'en'|'id';
  export let reauth:()=>void;
  export let navigate:(key:string)=>void;
  void navigate;
  $: en=locale==='en';
  const PAGE=24;
  let items:ScheduleItem[]=[],overview:ScheduleOverview|undefined,total=0,presets:number[]=[],defaultHb=1800,loading=true,error='',more=false,loadingMore=false,seq=0;
  let query='',mode='',state='',timer:ReturnType<typeof setTimeout>|undefined,tick1:ReturnType<typeof setInterval>|undefined,notice='',rowBusy='';
  async function load(append=false){
    const mine=++seq;
    if(append)loadingMore=true;
    try{
      const r=await listSchedules({q:query.trim()||undefined,mode:mode||undefined,state:state||undefined,offset:append?items.length:0,limit:PAGE});
      if(mine!==seq)return;
      items=append?[...items,...r.items]:r.items;overview=r.overview;total=r.total;presets=r.heartbeat_presets as number[];defaultHb=r.heartbeat_default_s as number;error='';more=items.length<total;
    }catch(e){if(mine===seq){if(e instanceof AuthApiError&&e.status===401){reauth();error='';}else error=en?'Schedules could not be loaded.':'Jadwal tidak dapat dimuat.';}}
    finally{if(mine===seq){loading=false;loadingMore=false;}}
  }
  const refilter=()=>{clearTimeout(timer);timer=setTimeout(()=>void load(),200);};
  $: filtered=!!(query.trim()||mode||state);
  const reset=()=>{query='';mode='';state='';void load();};
  // duty state changes at shift boundaries without any server event: re-read once a minute while the tab is visible
  onMount(()=>{void load();tick1=setInterval(()=>{if(document.visibilityState==='visible'&&!dlg?.open&&!hdlg?.open)void load();},60000);});
  onDestroy(()=>{clearTimeout(timer);clearInterval(tick1);});
  const hbLabel=(s:number)=>HEARTBEAT_LABEL[s]?.[en?0:1]??`${s}s`;
  const tzShort=(z:string)=>z;
  const hours=(i:ScheduleItem)=>i.schedule.all_day?(en?'24/7':'24/7'):`${i.schedule.start}–${i.schedule.end}${i.schedule.overnight?(en?' (overnight)':' (lewat malam)'):''}`;
  const nextLabel=(i:ScheduleItem)=>{const a=i.availability;if(a.next_change==null)return i.schedule.all_day&&a.state==='on_duty'?(en?'Always on duty':'Selalu bertugas'):'—';return (a.state==='on_duty'?(en?'Shift ends ':'Shift berakhir '):(en?'Next shift ':'Shift berikutnya '))+inZone(a.next_change,i.schedule.time_zone,locale);};

  // ---- pause / resume ----
  async function toggle(i:ScheduleItem){
    rowBusy=i.crew.id;notice='';
    try{
      const r=i.schedule.paused?await resumeSchedule(i.crew.id,i.schedule.row_version):await pauseSchedule(i.crew.id,i.schedule.row_version);
      items=items.map(x=>x.crew.id===i.crew.id?r.item:x);void load();
      notice=r.item.schedule.paused?(en?`Automatic operation paused for ${i.crew.name}. A running execution is not affected.`:`Operasi otomatis dijeda untuk ${i.crew.name}. Eksekusi yang berjalan tidak terpengaruh.`)
        :(en?`Automatic operation resumed for ${i.crew.name}. This does not resume any interrupted execution.`:`Operasi otomatis dilanjutkan untuk ${i.crew.name}. Ini tidak melanjutkan eksekusi yang terputus.`);
    }catch(e){const p=crewProblem(e);if(p.status===401)reauth();else{notice=scheduleError(p.code,en);void load();}}
    finally{rowBusy='';}
  }

  // ---- editor ----
  let dlg:HTMLDialogElement,editing:ScheduleItem|undefined,saving=false,formError='',errs:Record<string,string>={};
  let f={mode:'manual' as Mode,enabled:true,all_day:false,days:[] as Day[],start:'09:00',end:'17:00',time_zone:'UTC',hb:false,hbInterval:1800,confirm:false};
  let zones:string[]=[];
  async function edit(i:ScheduleItem){
    editing=i;formError='';errs={};saving=false;
    const s=i.schedule;
    // a never-configured Crew Member opens in Manual with the suggested weekday window; switching mode reveals it
    f={mode:s.mode,enabled:s.enabled,all_day:s.all_day,days:[...s.days],start:s.start,end:s.end,time_zone:s.time_zone,hb:s.heartbeat.enabled,hbInterval:s.heartbeat.interval_s||defaultHb,confirm:false};
    zones=timeZones(s.time_zone);
    await tick();if(!dlg.open)dlg.showModal();
  }
  /** Lifting a block is an owner configuration change: the unchanged schedule is saved again. */
  async function unblock(i:ScheduleItem){
    if(rowBusy)return;rowBusy=i.crew.id;notice='';
    const s=i.schedule;
    try{
      const body:Parameters<typeof saveSchedule>[1]={mode:s.mode,row_version:s.row_version};
      Object.assign(body,{enabled:s.enabled,time_zone:s.time_zone,all_day:s.all_day,heartbeat:{enabled:s.heartbeat.enabled,interval_s:s.heartbeat.interval_s||defaultHb}});
      if(!s.all_day)Object.assign(body,{days:s.days,start:s.start,end:s.end});
      const r=await saveSchedule(i.crew.id,body);
      items=items.map(x=>x.crew.id===r.item.crew.id?r.item:x);notice=en?`Block lifted for ${i.crew.name}.`:`Blokir ${i.crew.name} dibuka.`;await load();
    }catch(e){const p=crewProblem(e);if(p.status===401)reauth();else notice=scheduleError(p.code,en);}
    finally{rowBusy='';}
  }
  const toggleDay=(d:Day)=>{f.days=f.days.includes(d)?f.days.filter(x=>x!==d):DAYS.filter(x=>x===d||f.days.includes(x));delete errs.days;errs={...errs};};
  $: isAuto=f.mode!=='manual';
  function validate(){
    const e:Record<string,string>={};
    if(isAuto){
      if(!zones.includes(f.time_zone))e.time_zone=scheduleError('SCHEDULE_TIMEZONE_INVALID',en);
      if(!f.all_day){
        if(!f.days.length)e.days=scheduleError('SCHEDULE_DAYS_EMPTY',en);
        if(!/^([01]\d|2[0-3]):[0-5]\d$/.test(f.start))e.start=scheduleError('SCHEDULE_TIME_INVALID',en);
        if(!/^([01]\d|2[0-3]):[0-5]\d$/.test(f.end))e.end=scheduleError('SCHEDULE_TIME_INVALID',en);
        if(!e.start&&!e.end&&f.start===f.end)e.end=scheduleError('SCHEDULE_WINDOW_EMPTY',en);
      }
      if(f.mode==='autonomous'&&editing?.schedule.mode!=='autonomous'&&!f.confirm)e.confirm=scheduleError('AUTONOMOUS_CONFIRMATION_REQUIRED',en);
    }
    errs=e;return !Object.keys(e).length;
  }
  async function save(){
    if(!editing||saving)return;
    formError='';if(!validate())return;
    saving=true;
    try{
      const body:Parameters<typeof saveSchedule>[1]={mode:f.mode,row_version:editing.schedule.row_version};
      if(isAuto){
        Object.assign(body,{enabled:f.enabled,time_zone:f.time_zone,all_day:f.all_day,heartbeat:{enabled:f.hb,interval_s:f.hbInterval}});
        if(!f.all_day)Object.assign(body,{days:f.days,start:f.start,end:f.end});
        if(f.mode==='autonomous'&&editing.schedule.mode!=='autonomous')body.confirm_autonomous=true;
      }
      const r=await saveSchedule(editing.crew.id,body);
      items=items.map(x=>x.crew.id===r.item.crew.id?r.item:x);dlg.close();notice=en?`Schedule saved for ${editing.crew.name}.`:`Jadwal disimpan untuk ${editing.crew.name}.`;void load();
    }catch(e){const p=crewProblem(e);if(p.status===401){dlg.close();reauth();}else formError=scheduleError(p.code,en);}
    finally{saving=false;}
  }

  // ---- workspace dispatch switch ----
  let gBusy=false;
  async function globalToggle(){
    if(!overview||gBusy)return;gBusy=true;notice='';
    try{
      const paused=overview.dispatch.global_paused;
      await (paused?resumeScheduler():pauseScheduler());
      notice=paused?(en?'Automatic dispatch resumed. Every Crew Member is revalidated before it receives work.':'Pengiriman otomatis dilanjutkan. Setiap Crew Member divalidasi ulang sebelum menerima pekerjaan.')
        :(en?'Automatic dispatch paused for the workspace. Running executions are not affected and you can still start work manually.':'Pengiriman otomatis dijeda untuk workspace. Eksekusi yang berjalan tidak terpengaruh dan Anda tetap dapat memulai pekerjaan secara manual.');
      await load();
    }catch(e){const p=crewProblem(e);if(p.status===401)reauth();else notice=scheduleError(p.code,en);}
    finally{gBusy=false;}
  }

  // ---- automatic execution: authorization, budget, assigned work ----
  let contOpen:Record<string,boolean>={};
  let adlg:HTMLDialogElement,asel:ScheduleItem|undefined,pd:PolicyDetail|undefined,aLoading=false,aErr='',aSaving=false,aSeq=0,aForm='',projects:Project[]=[],tasks:{assigned:TaskRow[];assignable:TaskRow[]}={assigned:[],assignable:[]},pick='',revokeAsk=false,taskBusy='';
  let pf={authorized:true,projects:[] as string[],priorities:[...PRIORITIES] as string[],allow_unassigned:false,allow_events:true,dur:600,req:30,tok:100000,fb:0,pex:3,preq:90,ptok:300000,pfb:0};
  let perrs:Record<string,string>={};
  const projName=(id:string)=>projects.find(p=>p.id===id)?.name??id;
  async function openAuth(i:ScheduleItem){
    asel=i;contOpen={};pd=undefined;aErr='';aForm='';perrs={};revokeAsk=false;pick='';aLoading=true;const mine=++aSeq;
    await tick();if(!adlg.open)adlg.showModal();
    try{
      const [d,t,pr]=await Promise.all([getPolicy(i.crew.id),getSchedulerTasks(i.crew.id),listProjects().catch(()=>[] as Project[])]);
      if(mine!==aSeq)return;
      pd=d;tasks=t;projects=pr;
      const p=d.policy,df=d.defaults;
      pf={authorized:p?p.authorized:true,projects:p?[...p.projects]:[],priorities:p?[...p.priorities]:[...PRIORITIES],allow_unassigned:p?.allow_unassigned??false,allow_events:p?.allow_events??true,
        dur:p?.per_execution.max_duration_s??df.max_duration_s,req:p?.per_execution.max_requests??df.max_requests,tok:p?.per_execution.max_tokens??df.max_tokens,fb:p?.per_execution.max_fallbacks??df.max_fallbacks,
        pex:p?.per_period.executions??df.period.executions,preq:p?.per_period.requests??df.period.requests,ptok:p?.per_period.tokens??df.period.tokens,pfb:p?.per_period.fallbacks??df.period.fallbacks};
    }catch(e){if(mine===aSeq)aErr=e instanceof AuthApiError&&e.status===401?(reauth(),''):(en?'The authorization could not be loaded.':'Otorisasi tidak dapat dimuat.');}
    finally{if(mine===aSeq)aLoading=false;}
  }
  const tog=(list:string[],v:string)=>list.includes(v)?list.filter(x=>x!==v):[...list,v];
  function pvalidate(){
    const e:Record<string,string>={};
    const num=(k:string,v:number,lo:number,hi:number)=>{if(!Number.isInteger(v)||v<lo||v>hi)e[k]=(en?`Enter a whole number from ${lo} to ${hi}.`:`Masukkan bilangan bulat ${lo} sampai ${hi}.`);};
    num('dur',pf.dur,1,86400);num('req',pf.req,1,1000);num('tok',pf.tok,1,100000000);num('fb',pf.fb,0,3);
    num('pex',pf.pex,1,1000);num('preq',pf.preq,1,100000);num('ptok',pf.ptok,1,1000000000);num('pfb',pf.pfb,0,1000);
    if(!e.req&&!e.preq&&pf.req>pf.preq)e.preq=scheduleError('POLICY_PERIOD_TOO_SMALL',en);
    if(!e.tok&&!e.ptok&&pf.tok>pf.ptok)e.ptok=scheduleError('POLICY_PERIOD_TOO_SMALL',en);
    if(!e.fb&&!e.pfb&&pf.fb>pf.pfb)e.pfb=scheduleError('POLICY_PERIOD_TOO_SMALL',en);
    if(pf.authorized&&!pf.projects.length)e.projects=en?'Select at least one project the Crew Member may work on automatically.':'Pilih minimal satu proyek yang boleh dikerjakan Crew Member secara otomatis.';
    if(!pf.priorities.length)e.priorities=scheduleError('POLICY_PRIORITIES_INVALID',en);
    perrs=e;return !Object.keys(e).length;
  }
  async function saveAuth(){
    if(!asel||aSaving)return;aForm='';if(!pvalidate())return;aSaving=true;
    try{
      const r=await savePolicy(asel.crew.id,{authorized:pf.authorized,projects:pf.projects,priorities:pf.priorities,allow_unassigned:pf.allow_unassigned&&asel.schedule.mode==='autonomous',allow_events:pf.allow_events,
        per_execution:{max_duration_s:pf.dur,max_requests:pf.req,max_tokens:pf.tok,max_fallbacks:pf.fb},per_period:{executions:pf.pex,requests:pf.preq,tokens:pf.ptok,fallbacks:pf.pfb},row_version:pd?.policy?.row_version??0});
      void r;adlg.close();notice=en?`Automatic execution settings saved for ${asel.crew.name}.`:`Pengaturan eksekusi otomatis disimpan untuk ${asel.crew.name}.`;void load();
    }catch(e){const p=crewProblem(e);if(p.status===401){adlg.close();reauth();}else aForm=scheduleError(p.code,en);}
    finally{aSaving=false;}
  }
  async function revoke(){
    if(!asel||aSaving)return;aSaving=true;aForm='';
    try{await revokePolicy(asel.crew.id);adlg.close();notice=en?`Authorization revoked for ${asel.crew.name}. Automatic dispatch stopped and its automatic executions were cancelled.`:`Otorisasi dicabut untuk ${asel.crew.name}. Pengiriman otomatis berhenti dan eksekusi otomatisnya dibatalkan.`;void load();}
    catch(e){const p=crewProblem(e);if(p.status===401){adlg.close();reauth();}else aForm=scheduleError(p.code,en);}
    finally{aSaving=false;revokeAsk=false;}
  }
  async function reloadTasks(){if(asel)tasks=await getSchedulerTasks(asel.crew.id);}
  async function doAssign(t:TaskRow,crew:string|null){
    if(!asel||taskBusy)return;taskBusy=t.id;aForm='';
    try{await assignTask(t.id,crew,crew!==null,t.row_version);await reloadTasks();pick='';}
    catch(e){const p=crewProblem(e);if(p.status===401){adlg.close();reauth();}else{aForm=scheduleError(p.code,en);await reloadTasks().catch(()=>{});}}
    finally{taskBusy='';}
  }
  const usageLine=(label:string,used:number,max:number)=>({label,used,max});
  $: usage=pd?.usage&&pf?[usageLine(en?'Executions':'Eksekusi',pd.usage.executions,pf.pex),usageLine(en?'Requests':'Permintaan',pd.usage.requests,pf.preq),usageLine('Tokens',pd.usage.tokens,pf.ptok),usageLine('Fallbacks',pd.usage.fallbacks,pf.pfb)]:[];

  // ---- history ----
  let hbItems:HeartbeatEntry[]=[],hbNext:number|null=null,hbBusy=false;
  async function moreHeartbeat(){
    if(!hsel||hbBusy||hbNext==null)return;hbBusy=true;
    try{const r=await getHeartbeat(hsel.crew.id,{before:hbNext,limit:25});hbItems=[...hbItems,...r.items];hbNext=r.next_before;}
    catch{hErr=en?'More evaluations could not be loaded.':'Evaluasi lainnya tidak dapat dimuat.';}
    finally{hbBusy=false;}
  }
  let hdlg:HTMLDialogElement,hsel:ScheduleItem|undefined,hist:ScheduleDetail|undefined,hErr='',hLoading=false,hSeq=0,hMoreBusy=false;
  async function history(i:ScheduleItem){
    hsel=i;hist=undefined;hErr='';hLoading=true;const mine=++hSeq;
    await tick();if(!hdlg.open)hdlg.showModal();
    hbItems=[];hbNext=null;
    try{const [d,h]=await Promise.all([getSchedule(i.crew.id,{limit:25}),getHeartbeat(i.crew.id,{limit:25})]);if(mine===hSeq){hist=d;hsel=d.item;hbItems=h.items;hbNext=h.next_before;}}
    catch(e){if(mine===hSeq)hErr=e instanceof AuthApiError&&e.status===401?(reauth(),''):(en?'The history could not be loaded.':'Riwayat tidak dapat dimuat.');}
    finally{if(mine===hSeq)hLoading=false;}
  }
  async function moreHistory(){
    if(!hsel||!hist||hMoreBusy)return;hMoreBusy=true;
    try{const d=await getSchedule(hsel.crew.id,{offset:hist.history.items.length,limit:25});hist={...d,history:{total:d.history.total,items:[...hist.history.items,...d.history.items]}};}
    catch{hErr=en?'More history could not be loaded.':'Riwayat lainnya tidak dapat dimuat.';}
    finally{hMoreBusy=false;}
  }
  const evText=(e:{kind:string;detail:Record<string,unknown>})=>e.kind==='paused'?(en?'Automatic operation paused':'Operasi otomatis dijeda'):e.kind==='resumed'?(en?'Automatic operation resumed':'Operasi otomatis dilanjutkan')
    :(en?'Schedule saved':'Jadwal disimpan')+` · ${modeLabel((e.detail.from_mode as Mode)??'manual',en)} → ${modeLabel((e.detail.mode as Mode)??'manual',en)}`;
</script>
<section class="ch-wrap cs-wrap" data-crew-schedule>
  <p class="cs-banner" role="note" data-schedule-dispatch data-dispatch-active={overview?.dispatch.active?'true':'false'}><Icon name="info" size={16}/><span>{#if !overview}{en?'Checking the scheduler…':'Memeriksa scheduler…'}{:else if overview.dispatch.active}{en?'Automatic dispatch is active. A Crew Member starts work on its own only when it is Scheduled or Autonomous, on duty, authorized by you and has eligible work assigned to it. Manual Crew Members never start work by themselves, and a running execution is never started or stopped by a schedule change.':'Pengiriman otomatis aktif. Crew Member hanya memulai pekerjaan sendiri jika Terjadwal atau Otonom, sedang bertugas, diotorisasi oleh Anda, dan memiliki pekerjaan yang memenuhi syarat. Crew Member Manual tidak pernah memulai pekerjaan sendiri, dan perubahan jadwal tidak memulai atau menghentikan eksekusi yang berjalan.'}{:else}{dispatchReason(overview.dispatch.reason,en)}. {en?'No Crew Member starts work on its own while this is the case; you can still start work manually.':'Tidak ada Crew Member yang memulai pekerjaan sendiri selama ini berlaku; Anda tetap dapat memulai pekerjaan secara manual.'}{/if}</span>
    {#if overview&&(overview.dispatch.active||overview.dispatch.global_paused)}<button type="button" class="btn quiet compact" data-action={overview.dispatch.global_paused?'csGlobalResume':'csGlobalPause'} disabled={gBusy} on:click={()=>void globalToggle()}><Icon name={overview.dispatch.global_paused?'play':'pause'} size={15}/><span>{overview.dispatch.global_paused?(en?'Resume dispatch':'Lanjutkan pengiriman'):(en?'Pause all dispatch':'Jeda semua pengiriman')}</span></button>{/if}</p>
  {#if overview}
    <dl class="ch-overview" data-schedule-overview aria-label={en?'Schedule overview':'Ringkasan jadwal'}>
      <div><dt>{en?'Scheduled':'Terjadwal'}</dt><dd data-ov="scheduled">{overview.scheduled}</dd></div>
      <div><dt>{en?'Autonomous':'Otonom'}</dt><dd data-ov="autonomous">{overview.autonomous}</dd></div>
      <div><dt>{en?'On duty':'Bertugas'}</dt><dd data-ov="on_duty">{overview.on_duty}</dd></div>
      <div><dt>{en?'Off duty':'Di luar jam kerja'}</dt><dd data-ov="off_duty">{overview.off_duty}</dd></div>
      <div><dt>{en?'Paused':'Dijeda'}</dt><dd data-ov="paused">{overview.paused}</dd></div>
      <div><dt>{en?'Next event':'Peristiwa berikutnya'}</dt><dd class="cs-next" data-ov="next">{#if overview.next_event}{overview.next_event.crew_name}<small>{overview.next_event.kind==='shift_end'?(en?'shift ends':'shift berakhir'):(en?'shift starts':'shift dimulai')} · {new Intl.DateTimeFormat(locale,{dateStyle:'short',timeStyle:'short'}).format(overview.next_event.at)}</small>{:else}<small>{en?'None scheduled':'Tidak ada yang dijadwalkan'}</small>{/if}</dd></div>
    </dl>
  {/if}
  <div class="toolbar k-toolbar od-cluster">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{en?'Search Crew Members':'Cari Crew Member'}</span><input type="search" id="cs-query" placeholder={en?'Search Crew Members':'Cari Crew Member'} autocomplete="off" maxlength="100" bind:value={query} on:input={refilter}/></label>
    <label class="drop"><Icon name="sliders-horizontal" size={16}/><span class="sr">{en?'Operating mode':'Mode operasi'}</span><select id="cs-mode" bind:value={mode} on:change={()=>void load()}><option value="">{en?'All modes':'Semua mode'}</option>{#each Object.keys(MODES) as k (k)}<option value={k}>{MODES[k as Mode][en?0:1]}</option>{/each}</select></label>
    <label class="drop"><Icon name="clock-3" size={16}/><span class="sr">{en?'Schedule state':'Status jadwal'}</span><select id="cs-state" bind:value={state} on:change={()=>void load()}><option value="">{en?'All states':'Semua status'}</option>{#each ['on_duty','off_duty','paused','disabled','not_scheduled'] as k (k)}<option value={k}>{dutyLabel(k as never,en)}</option>{/each}</select></label>
    <span class="od-fill"></span>
    {#if filtered}<button type="button" class="btn quiet compact" data-action="csReset" on:click={reset}><Icon name="rotate-ccw" size={15}/><span>{en?'Clear filters':'Hapus filter'}</span></button>{/if}
    <button type="button" class="btn quiet compact" data-action="csRefresh" on:click={()=>void load()}><Icon name="refresh-cw" size={15}/><span>{en?'Refresh':'Segarkan'}</span></button>
  </div>
  {#if notice}<p class="cs-notice" role="status" data-schedule-notice>{notice}</p>{/if}
  <div id="cs-results" aria-live="polite">
    {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if error&&!items.length}<section class="panel"><div class="empty" role="alert" data-schedule-error><span class="tile-icon warning"><Icon name="triangle-alert" size={22}/></span><h3 aria-level="2">{error}</h3><button class="btn secondary" data-action="csRetry" on:click={()=>{loading=true;void load();}}><Icon name="refresh-cw"/><span>{en?'Try again':'Coba lagi'}</span></button></div></section>
    {:else}
      {#if error}<p class="sk-error" role="alert">{error}</p>{/if}
      {#if !items.length}
        <section class="panel"><div class="empty" data-schedule-empty><span class="tile-icon neutral"><Icon name="calendar-days" size={22}/></span>
          <h3 aria-level="2">{filtered?(en?'No matching Crew Members':'Tidak ada Crew Member yang cocok'):(en?'No Crew Members yet':'Belum ada Crew Member')}</h3>
          <p>{filtered?(en?'Clear the filters to see every Crew Member.':'Hapus filter untuk melihat semua Crew Member.'):(en?'Create a Crew Member in the Members tab to configure its schedule.':'Buat Crew Member di tab Members untuk mengatur jadwalnya.')}</p>
          {#if filtered}<button class="btn secondary" data-action="csReset" on:click={reset}><Icon name="rotate-ccw"/><span>{en?'Clear filters':'Hapus filter'}</span></button>{/if}</div></section>
      {:else}
        <div class="ch-list" data-schedule-list>
          {#each items as i (i.crew.id)}
            {@const a=i.availability}
            <article class="ch-card cs-card" data-schedule-card={i.crew.id} data-mode={i.schedule.mode}>
              <header class="ch-head">
                <CrewAvatar name={i.crew.name} size={40}/>
                <span class="ch-id"><strong>{i.crew.name}</strong><small class="od-clamp-2">{i.crew.role}</small></span>
                <span class="pill neutral" data-s-mode={i.schedule.mode}>{modeLabel(i.schedule.mode,en)}</span>
              </header>
              <div class="ch-pills">
                <span class={'pill '+dutyTone(a.state)} data-s-duty={a.state}>{dutyLabel(a.state,en)}</span>
                {#if a.reason&&a.state!=='on_duty'}<span class="muted cs-reason" data-s-reason={a.reason}>{reasonLabel(a.reason,en)}</span>{/if}
                {#if a.crew_disabled&&i.schedule.mode!=='manual'}<span class="pill neutral">{en?'Crew Member disabled':'Crew Member dinonaktifkan'}</span>{/if}
              </div>
              {#if i.schedule.mode==='manual'}
                <p class="muted cs-manual">{en?'Manual: work starts only when you start it.':'Manual: pekerjaan hanya dimulai saat Anda memulainya.'}</p>
              {:else}
                <dl class="ch-facts">
                  <div><dt>{en?'Working days':'Hari kerja'}</dt><dd>{i.schedule.all_day?(en?'Every day (24/7)':'Setiap hari (24/7)'):daysSummary(i.schedule.days,en)}</dd></div>
                  <div><dt>{en?'Working hours':'Jam kerja'}</dt><dd>{hours(i)}</dd></div>
                  <div><dt>{en?'Time zone':'Zona waktu'}</dt><dd>{tzShort(i.schedule.time_zone)}</dd></div>
                  <div><dt>{en?'Schedule':'Jadwal'}</dt><dd>{nextLabel(i)}</dd></div>
                  <div><dt>Heartbeat</dt><dd>{i.schedule.heartbeat.enabled?hbLabel(i.schedule.heartbeat.interval_s):(en?'Disabled':'Nonaktif')}</dd></div>
                  <div><dt>{en?'Last Heartbeat':'Heartbeat terakhir'}</dt><dd data-s-last>{i.schedule.heartbeat.last_at?inZone(i.schedule.heartbeat.last_at,i.schedule.time_zone,locale):(en?'None recorded':'Belum ada')}</dd></div>
                  <div><dt>{en?'Next Heartbeat':'Heartbeat berikutnya'}</dt><dd data-s-next>{i.schedule.heartbeat.next_at?inZone(i.schedule.heartbeat.next_at,i.schedule.time_zone,locale):(en?'Not scheduled':'Belum dijadwalkan')}</dd></div>
                  <div><dt>{en?'Last outcome':'Hasil terakhir'}</dt><dd data-s-outcome={i.schedule.heartbeat.last_outcome??''}>{#if i.schedule.heartbeat.last_outcome}<span class={'pill '+outcomeTone(i.schedule.heartbeat.last_outcome)}>{outcomeLabel(i.schedule.heartbeat.last_outcome,en)}</span>{:else}{en?'None recorded':'Belum ada'}{/if}</dd></div>
                  <div><dt>{en?'Automatic execution':'Eksekusi otomatis'}</dt><dd data-s-auth={i.authorization.authorized?'authorized':'none'}>{i.authorization.authorized?(en?'Authorized by you':'Diotorisasi oleh Anda'):i.authorization.revoked_at?(en?'Revoked':'Dicabut'):(en?'Not authorized':'Belum diotorisasi')}</dd></div>
                </dl>
                {#if i.schedule.heartbeat.blocked_code}<p class="muted cs-reason" data-s-dispatch={'BLOCKED:'+i.schedule.heartbeat.blocked_code}>{dispatchReason('BLOCKED:'+i.schedule.heartbeat.blocked_code,en)}</p>
                {:else if i.dispatch.reason&&i.dispatch.reason!=='OUTSIDE_WORKING_HOURS'&&i.dispatch.reason!=='SCHEDULE_PAUSED'&&i.dispatch.reason!=='SCHEDULE_DISABLED'}<p class="muted cs-reason" data-s-dispatch={i.dispatch.reason}>{dispatchReason(i.dispatch.reason,en)}</p>{/if}
                {#if i.schedule.heartbeat.backoff_until}<p class="muted cs-reason" data-s-backoff>{en?'Waiting after a failure until ':'Menunggu setelah kegagalan hingga '}{inZone(i.schedule.heartbeat.backoff_until,i.schedule.time_zone,locale)}</p>{/if}
              {/if}
              <div class="od-row g8 cs-actions">
                <button type="button" class="btn secondary compact" data-action="csEdit" aria-label={(en?'Edit schedule of ':'Ubah jadwal ')+i.crew.name} on:click={()=>void edit(i)}><Icon name="pencil" size={15}/><span>{en?'Edit schedule':'Ubah jadwal'}</span></button>
                {#if i.schedule.mode!=='manual'}
                  <button type="button" class="btn secondary compact" data-action="csAuth" aria-label={(en?'Automatic execution settings of ':'Pengaturan eksekusi otomatis ')+i.crew.name} on:click={()=>void openAuth(i)}><Icon name="shield-check" size={15}/><span>{en?'Authorization':'Otorisasi'}</span></button>
                  {#if i.schedule.heartbeat.blocked_code}<button type="button" class="btn secondary compact" data-action="csUnblock" disabled={rowBusy===i.crew.id} aria-label={(en?'Lift the dispatch block of ':'Buka blokir pengiriman ')+i.crew.name} on:click={()=>void unblock(i)}><Icon name="play" size={15}/><span>{en?'I fixed it, unblock':'Sudah diperbaiki, buka blokir'}</span></button>{/if}
                  <button type="button" class="btn quiet compact" data-action={i.schedule.paused?'csResume':'csPause'} disabled={rowBusy===i.crew.id} aria-label={(i.schedule.paused?(en?'Resume automatic operation of ':'Lanjutkan operasi otomatis '):(en?'Pause automatic operation of ':'Jeda operasi otomatis '))+i.crew.name} on:click={()=>void toggle(i)}><Icon name={i.schedule.paused?'play':'pause'} size={15}/><span>{i.schedule.paused?(en?'Resume':'Lanjutkan'):(en?'Pause':'Jeda')}</span></button>
                {/if}
                <button type="button" class="btn quiet compact" data-action="csHistory" aria-label={(en?'Scheduling history of ':'Riwayat penjadwalan ')+i.crew.name} on:click={()=>void history(i)}><Icon name="history" size={15}/><span>{en?'History':'Riwayat'}</span></button>
              </div>
            </article>
          {/each}
        </div>
        <div class="ch-foot od-row between"><small class="muted" data-schedule-count>{items.length} / {total}</small>
          {#if more}<button type="button" class="btn secondary" data-action="csMore" disabled={loadingMore} on:click={()=>void load(true)}>{loadingMore?(en?'Loading…':'Memuat…'):(en?'Show more':'Tampilkan lebih banyak')}</button>{/if}</div>
      {/if}
    {/if}
  </div>
</section>

<dialog class="wide full-mobile sk-dialog" bind:this={dlg} aria-labelledby="cs-title" on:close={()=>{editing=undefined;}}>
  {#if editing}
    <div class="dialog-head"><h2 id="cs-title" class="cr-inspect-title"><CrewAvatar name={editing.crew.name} size={36}/><span>{en?'Schedule · ':'Jadwal · '}{editing.crew.name}</span></h2><DialogClose {en} disabled={saving}/></div>
    <form novalidate on:submit|preventDefault={()=>void save()} data-schedule-form>
      <div class="dialog-body"><div class="od-stack g16">
        <fieldset class="od-stack g8 cs-modes"><legend>{en?'Operating mode':'Mode operasi'}<Req {en}/></legend>
          {#each Object.keys(MODES) as k (k)}
            <label class="cs-mode" class:cs-mode-on={f.mode===k}><input type="radio" name="cs-mode-radio" value={k} bind:group={f.mode} disabled={saving} data-schedule-mode={k}/><span><strong>{MODES[k as Mode][en?0:1]}</strong><small>{MODE_HELP[k as Mode][en?0:1]}</small></span></label>
          {/each}
        </fieldset>
        {#if isAuto}
          <label class="cv-check"><input type="checkbox" id="cs-enabled" bind:checked={f.enabled} disabled={saving}/><span>{en?'Schedule enabled (turn off to keep the settings without using them)':'Jadwal aktif (matikan untuk menyimpan pengaturan tanpa memakainya)'}</span></label>
          <label class="cv-check"><input type="checkbox" id="cs-allday" bind:checked={f.all_day} disabled={saving}/><span>{en?'Available 24/7':'Tersedia 24/7'}</span></label>
          {#if !f.all_day}
            <fieldset class="od-stack g8" aria-describedby={errs.days?'cs-days-err':undefined}><legend>{en?'Working days':'Hari kerja'}<Req {en}/></legend>
              <div class="cs-days" role="group">{#each DAYS as d (d)}<label class="cs-day" class:cs-day-on={f.days.includes(d)}><input type="checkbox" checked={f.days.includes(d)} disabled={saving} data-schedule-day={d} on:change={()=>toggleDay(d)}/><span>{DAY_NAMES[d][en?0:1]}</span></label>{/each}</div>
              {#if errs.days}<small class="field-error" id="cs-days-err" role="alert">{errs.days}</small>{/if}
            </fieldset>
            <div class="cs-times">
              <label class="od-field field"><span>{en?'Start':'Mulai'}<Req {en}/></span><input type="time" id="cs-start" bind:value={f.start} disabled={saving} aria-required="true" aria-invalid={!!errs.start} on:input={()=>{delete errs.start;errs={...errs};}}/>{#if errs.start}<small class="field-error" role="alert">{errs.start}</small>{/if}</label>
              <label class="od-field field"><span>{en?'End':'Selesai'}<Req {en}/></span><input type="time" id="cs-end" bind:value={f.end} disabled={saving} aria-required="true" aria-invalid={!!errs.end} on:input={()=>{delete errs.end;errs={...errs};}}/>{#if errs.end}<small class="field-error" role="alert" data-schedule-end-error>{errs.end}</small>{/if}</label>
            </div>
            <p class="muted cs-hint">{f.start>=f.end?(en?'The end is earlier than the start, so each shift runs overnight into the next day and belongs to the day it starts on.':'Waktu selesai lebih awal dari mulai, sehingga setiap shift berlangsung semalam hingga hari berikutnya dan termasuk hari saat dimulai.'):(en?'Times are in the time zone below, not your browser’s.':'Waktu mengikuti zona waktu di bawah, bukan zona waktu browser Anda.')}</p>
          {/if}
          <label class="od-field field"><span>{en?'Time zone':'Zona waktu'}<Req {en}/></span>
            <select id="cs-tz" bind:value={f.time_zone} disabled={saving} aria-required="true" aria-invalid={!!errs.time_zone}>{#each zones as z (z)}<option value={z}>{z}</option>{/each}</select>
            {#if errs.time_zone}<small class="field-error" role="alert">{errs.time_zone}</small>{/if}</label>
          <fieldset class="od-stack g8"><legend>Heartbeat</legend>
            <label class="cv-check"><input type="checkbox" id="cs-hb" bind:checked={f.hb} disabled={saving}/><span>{en?'Enable Heartbeat (disabled by default)':'Aktifkan Heartbeat (nonaktif secara default)'}</span></label>
            {#if f.hb}
              <label class="od-field field"><span>{en?'Interval':'Interval'}</span><select id="cs-hb-interval" bind:value={f.hbInterval} disabled={saving}>{#each presets as p (p)}<option value={p}>{hbLabel(p)}{p===defaultHb?(en?' (suggested)':' (disarankan)'):''}</option>{/each}</select></label>
            {/if}
            <p class="muted cs-hint">{en?'A Heartbeat is a local check for actionable work. It makes no model request by itself. Outside working hours nothing new starts; a running execution is allowed to finish.':'Heartbeat adalah pemeriksaan lokal untuk pekerjaan yang dapat ditindaklanjuti. Ia tidak membuat permintaan model sendiri; hanya pekerjaan yang ditemukan yang dikirim ke Execution Manager. Di luar jam kerja tidak ada yang baru dimulai; eksekusi yang berjalan dibiarkan selesai.'}</p>
          </fieldset>
          {#if f.mode==='autonomous'}
            <fieldset class="od-stack g8 cs-auth"><legend>{en?'Authorization':'Otorisasi'}</legend>
              <p class="muted cs-hint">{en?'Autonomous mode grants no permissions by itself: recruitment, Knowledge and Skill changes, Tools and external writes stay as you configured them. Set the projects, limits and budget under Authorization after saving; until you authorize, nothing starts automatically.':'Mode Otonom tidak memberi izin apa pun sendiri: perekrutan, perubahan Knowledge dan Skill, Tool, dan penulisan eksternal tetap seperti yang Anda atur. Atur proyek, batas, dan anggaran di Otorisasi setelah menyimpan; sebelum Anda mengotorisasi, tidak ada yang dimulai otomatis.'}</p>
              {#if editing.schedule.mode!=='autonomous'}
                <label class="cv-check"><input type="checkbox" id="cs-confirm" bind:checked={f.confirm} disabled={saving} aria-invalid={!!errs.confirm} on:change={()=>{delete errs.confirm;errs={...errs};}}/><span>{en?'I authorize this Crew Member to operate in Autonomous mode within the limits I set.':'Saya mengizinkan Crew Member ini beroperasi dalam mode Otonom dalam batas yang saya tetapkan.'}<Req {en}/></span></label>
                {#if errs.confirm}<small class="field-error" role="alert" data-schedule-confirm-error>{errs.confirm}</small>{/if}
              {/if}
            </fieldset>
          {/if}
        {:else}
          <p class="muted" data-schedule-manual-note>{en?'Manual Crew Members have no working schedule and no Heartbeat. Your saved schedule settings are kept if you switch back later.':'Crew Member Manual tidak punya jadwal kerja dan Heartbeat. Pengaturan jadwal yang tersimpan dipertahankan jika Anda beralih lagi nanti.'}</p>
        {/if}
        <p class="muted cs-hint">{en?'The Engine, Brain and Model are not changed here.':'Engine, Brain, dan Model tidak diubah di sini.'}</p>
        {#if formError}<p class="sk-error" role="alert" data-schedule-form-error>{formError}</p>{/if}
      </div></div>
      <div class="dialog-foot"><button type="button" class="btn quiet" disabled={saving} on:click={()=>dlg.close()}>{en?'Cancel':'Batal'}</button><button type="submit" class="btn primary" data-action="csSave" disabled={saving}>{saving?(en?'Saving…':'Menyimpan…'):(en?'Save schedule':'Simpan jadwal')}</button></div>
    </form>
  {/if}
</dialog>

<dialog class="wide full-mobile sk-dialog" bind:this={hdlg} aria-labelledby="cs-hist-title" on:close={()=>{hSeq++;}}>
  {#if hsel}
    <div class="dialog-head"><h2 id="cs-hist-title" class="cr-inspect-title"><CrewAvatar name={hsel.crew.name} size={36}/><span>{en?'Scheduling history · ':'Riwayat penjadwalan · '}{hsel.crew.name}</span></h2><DialogClose {en}/></div>
    <div class="dialog-body"><div class="od-stack g12" data-schedule-history>
      <p class="muted">{en?'Your schedule decisions, newest first (the latest 200 are kept). Heartbeat evaluations the scheduler recorded are listed below (identical repeated outcomes are counted, not repeated).':'Keputusan jadwal Anda, terbaru lebih dulu (200 terakhir disimpan). Evaluasi Heartbeat yang dicatat scheduler tercantum di bawah (hasil identik yang berulang dihitung, tidak diulang).'}</p>
      {#if hLoading}<p role="status">{en?'Loading…':'Memuat…'}</p>
      {:else if hErr}<p class="sk-error" role="alert">{hErr}</p>
      {:else if hist}
        {#if !hist.history.items.length}<p data-schedule-history-empty>{en?'No schedule decisions recorded yet.':'Belum ada keputusan jadwal yang tercatat.'}</p>
        {:else}<ul class="cv-events" data-schedule-history-list>{#each hist.history.items as e (e.id)}<li><span>{evText(e)}</span><small class="muted">{inZone(e.occurred_at,hsel.schedule.time_zone,locale)}</small></li>{/each}</ul>
          <div class="od-row between"><small class="muted">{hist.history.items.length} / {hist.history.total}</small>{#if hist.history.items.length<hist.history.total}<button type="button" class="btn secondary compact" data-action="csHistoryMore" disabled={hMoreBusy} on:click={()=>void moreHistory()}>{en?'Show more':'Tampilkan lebih banyak'}</button>{/if}</div>
        {/if}
        <h3 class="cs-sub">{en?'Heartbeat evaluations':'Evaluasi Heartbeat'}</h3>
        {#if !hbItems.length}<p data-heartbeat-empty>{en?'No Heartbeat evaluation recorded yet.':'Belum ada evaluasi Heartbeat yang tercatat.'}</p>
        {:else}<ul class="cv-events" data-heartbeat-list>{#each hbItems as h (h.id)}<li><span><span class={'pill '+outcomeTone(h.outcome)}>{outcomeLabel(h.outcome,en)}</span> <small class="muted">{h.trigger==='heartbeat'?'Heartbeat':h.trigger==='schedule'?(en?'Working window opened':'Jendela kerja dibuka'):(en?'Event':'Peristiwa')}</small></span><small class="muted">{inZone(h.occurred_at,hsel.schedule.time_zone,locale)}</small></li>{/each}</ul>
          {#if hbNext!=null}<div class="od-row"><button type="button" class="btn secondary compact" data-action="csHeartbeatMore" disabled={hbBusy} on:click={()=>void moreHeartbeat()}>{en?'Show more':'Tampilkan lebih banyak'}</button></div>{/if}
        {/if}
      {/if}
    </div></div>
  {/if}
</dialog>

<dialog class="wide full-mobile sk-dialog" bind:this={adlg} aria-labelledby="cs-auth-title" on:close={()=>{aSeq++;asel=undefined;}}>
  {#if asel}
    <div class="dialog-head"><h2 id="cs-auth-title" class="cr-inspect-title"><CrewAvatar name={asel.crew.name} size={36}/><span>{en?'Automatic execution · ':'Eksekusi otomatis · '}{asel.crew.name}</span></h2><DialogClose {en} disabled={aSaving}/></div>
    <form novalidate on:submit|preventDefault={()=>void saveAuth()} on:input={()=>{if(Object.keys(perrs).length)perrs={};}} data-auth-form>
      <div class="dialog-body"><div class="od-stack g16">
        {#if aLoading}<p role="status">{en?'Loading…':'Memuat…'}</p>
        {:else if aErr}<p class="sk-error" role="alert">{aErr}</p>
        {:else}
          <p class="muted cs-hint">{en?'A mode grants nothing by itself. This is your explicit authorization for work to start without you. The Engine, Brain, Model, Tools and external-write permissions stay exactly as configured elsewhere, and a Crew Member can never change any of this.':'Mode tidak memberi izin apa pun sendiri. Ini adalah otorisasi eksplisit Anda agar pekerjaan dimulai tanpa Anda. Engine, Brain, Model, Tool, dan izin penulisan eksternal tetap seperti yang diatur di tempat lain, dan Crew Member tidak pernah dapat mengubah semua ini.'}</p>
          <label class="cv-check"><input type="checkbox" id="cs-p-auth" bind:checked={pf.authorized} disabled={aSaving} data-policy-authorized/><span>{en?'Authorize automatic execution within the limits below':'Izinkan eksekusi otomatis dalam batas di bawah'}</span></label>
          <fieldset class="od-stack g8" aria-describedby={perrs.projects?'cs-p-proj-err':undefined}><legend>{en?'Projects it may work on':'Proyek yang boleh dikerjakan'}</legend>
            {#if !projects.length}<p class="muted cs-hint">{en?'There are no projects yet.':'Belum ada proyek.'}</p>{/if}
            <div class="cs-days" role="group">{#each projects as pr (pr.id)}<label class="cs-day cs-proj" class:cs-day-on={pf.projects.includes(pr.id)}><input type="checkbox" checked={pf.projects.includes(pr.id)} disabled={aSaving} data-policy-project={pr.id} on:change={()=>{pf.projects=tog(pf.projects,pr.id);delete perrs.projects;perrs={...perrs};}}/><span>{pr.name}</span></label>{/each}</div>
            {#if perrs.projects}<small class="field-error" id="cs-p-proj-err" role="alert">{perrs.projects}</small>{/if}</fieldset>
          <fieldset class="od-stack g8"><legend>{en?'Task priorities':'Prioritas tugas'}</legend>
            <div class="cs-days" role="group">{#each PRIORITIES as pr (pr)}<label class="cs-day" class:cs-day-on={pf.priorities.includes(pr)}><input type="checkbox" checked={pf.priorities.includes(pr)} disabled={aSaving} on:change={()=>{pf.priorities=tog(pf.priorities,pr);delete perrs.priorities;perrs={...perrs};}}/><span>{PRIORITY_NAMES[pr]?.[en?0:1]??pr}</span></label>{/each}</div>
            {#if perrs.priorities}<small class="field-error" role="alert">{perrs.priorities}</small>{/if}</fieldset>
          <label class="cv-check"><input type="checkbox" bind:checked={pf.allow_events} disabled={aSaving}/><span>{en?'Also react to events (a task assigned, a dependency finished) between Heartbeats':'Juga bereaksi terhadap peristiwa (tugas ditugaskan, dependensi selesai) di antara Heartbeat'}</span></label>
          {#if asel.schedule.mode==='autonomous'}<label class="cv-check"><input type="checkbox" bind:checked={pf.allow_unassigned} disabled={aSaving} data-policy-unassigned/><span>{en?'Allow it to pick up unassigned ready tasks in the allowed projects (Autonomous only)':'Izinkan mengambil tugas siap yang belum ditugaskan di proyek yang diizinkan (hanya Otonom)'}</span></label>{/if}
          <fieldset class="od-stack g8"><legend>{en?'Limits for each execution':'Batas tiap eksekusi'}</legend>
            <div class="cs-times">
              <label class="od-field field"><span>{en?'Max duration (s)':'Durasi maks (dtk)'}</span><input type="number" min="1" max="86400" bind:value={pf.dur} disabled={aSaving} aria-invalid={!!perrs.dur}/>{#if perrs.dur}<small class="field-error" role="alert">{perrs.dur}</small>{/if}</label>
              <label class="od-field field"><span>{en?'Max requests':'Permintaan maks'}</span><input type="number" min="1" max="1000" bind:value={pf.req} disabled={aSaving} aria-invalid={!!perrs.req}/>{#if perrs.req}<small class="field-error" role="alert">{perrs.req}</small>{/if}</label>
              <label class="od-field field"><span>{en?'Max tokens':'Token maks'}</span><input type="number" min="1" max="100000000" bind:value={pf.tok} disabled={aSaving} aria-invalid={!!perrs.tok}/>{#if perrs.tok}<small class="field-error" role="alert">{perrs.tok}</small>{/if}</label>
              <label class="od-field field"><span>{en?'Max fallbacks':'Fallback maks'}</span><input type="number" min="0" max="3" bind:value={pf.fb} disabled={aSaving} aria-invalid={!!perrs.fb}/>{#if perrs.fb}<small class="field-error" role="alert">{perrs.fb}</small>{/if}</label>
            </div></fieldset>
          <fieldset class="od-stack g8"><legend>{en?'Budget for each working period':'Anggaran tiap periode kerja'}</legend>
            <p class="muted cs-hint">{en?'The period is the working window (or the local day for 24/7) in the schedule’s time zone. Reserved before an execution starts; a failed or retried execution never resets it, and usage the provider did not report counts as fully used. Monetary budgets are not available because provider cost is not reliably known.':'Periode adalah jendela kerja (atau hari lokal untuk 24/7) pada zona waktu jadwal. Dicadangkan sebelum eksekusi dimulai; eksekusi yang gagal atau diulang tidak pernah mengatur ulangnya, dan penggunaan yang tidak dilaporkan penyedia dihitung terpakai penuh. Anggaran moneter tidak tersedia karena biaya penyedia tidak diketahui secara andal.'}</p>
            <div class="cs-times">
              <label class="od-field field"><span>{en?'Executions':'Eksekusi'}</span><input type="number" min="1" max="1000" bind:value={pf.pex} disabled={aSaving} aria-invalid={!!perrs.pex}/>{#if perrs.pex}<small class="field-error" role="alert">{perrs.pex}</small>{/if}</label>
              <label class="od-field field"><span>{en?'Requests':'Permintaan'}</span><input type="number" min="1" max="100000" bind:value={pf.preq} disabled={aSaving} aria-invalid={!!perrs.preq}/>{#if perrs.preq}<small class="field-error" role="alert">{perrs.preq}</small>{/if}</label>
              <label class="od-field field"><span>Tokens</span><input type="number" min="1" max="1000000000" bind:value={pf.ptok} disabled={aSaving} aria-invalid={!!perrs.ptok}/>{#if perrs.ptok}<small class="field-error" role="alert">{perrs.ptok}</small>{/if}</label>
              <label class="od-field field"><span>Fallbacks</span><input type="number" min="0" max="1000" bind:value={pf.pfb} disabled={aSaving} aria-invalid={!!perrs.pfb}/>{#if perrs.pfb}<small class="field-error" role="alert">{perrs.pfb}</small>{/if}</label>
            </div>
            {#if pd?.period&&pd.usage}
              <div class="cs-usage" data-policy-usage><small class="muted">{en?'Current period':'Periode saat ini'}: {inZone(pd.period.start,asel.schedule.time_zone,locale)} – {inZone(pd.period.end,asel.schedule.time_zone,locale)}</small>
                {#each usage as u (u.label)}<div class="cs-usage-row"><span>{u.label}</span><progress max={Math.max(u.max,1)} value={Math.min(u.used,u.max)} aria-label={u.label}></progress><small>{u.used} / {u.max}</small></div>{/each}</div>
            {:else if asel.availability.state!=='on_duty'}<small class="muted">{en?'Usage is shown while the Crew Member is on duty.':'Penggunaan ditampilkan saat Crew Member sedang bertugas.'}</small>{/if}
          </fieldset>
          <fieldset class="od-stack g8" data-assigned-work><legend>{en?'Work assigned to this Crew Member':'Pekerjaan yang ditugaskan'}</legend>
            {#if !tasks.assigned.length}<p class="muted cs-hint">{en?'Nothing is assigned. It never invents work: with no assigned task, a Heartbeat records “No work to do” and starts nothing.':'Belum ada yang ditugaskan. Ia tidak pernah membuat pekerjaan sendiri: tanpa tugas yang ditugaskan, Heartbeat mencatat “Tidak ada pekerjaan” dan tidak memulai apa pun.'}</p>
            {:else}<ul class="cv-events">{#each tasks.assigned as t (t.id)}<li><span><strong>{t.title}</strong> <small class="muted">{projName(t.project_id)} · {t.status} · {PRIORITY_NAMES[t.priority]?.[en?0:1]??t.priority}</small> <span class={'pill '+contTone(t.continuation)} data-s-cont={t.continuation??'none'}>{contLabel(t.continuation,en)}</span>{#if t.end_reason} <small class="muted">{codeText(t.end_reason,en)}</small>{/if}</span>{#if t.status==='draft'||t.status==='ready'}<button type="button" class="btn quiet compact" data-action="csUnassign" disabled={!!taskBusy} on:click={()=>void doAssign(t,null)}>{en?'Unassign':'Batalkan'}</button>{/if}</li>{/each}</ul>{/if}
            {#if tasks.assigned.length}<div class="od-stack g8" data-s-continuity>
              <small class="muted">{en?'Unfinished work keeps its progress when a working period ends. The next working period':'Pekerjaan yang belum selesai mempertahankan progresnya saat periode kerja berakhir. Periode kerja berikutnya'}{#if asel.availability.state!=='on_duty'&&(asel.availability.window_start??asel.availability.next_change)}: <b>{inZone((asel.availability.window_start??asel.availability.next_change)!,asel.schedule.time_zone,locale)}</b>{/if}. {en?'A working period does not guarantee an execution: it also needs authorization, readiness, dependencies, budget and no Recovery restriction.':'Periode kerja tidak menjamin eksekusi: juga memerlukan otorisasi, kesiapan, dependensi, anggaran, dan tidak ada pembatasan Recovery.'}</small>
              {#each tasks.assigned.slice(0,5) as t (t.id)}
                <details class="tc-work" on:toggle={e=>{if((e.currentTarget as HTMLDetailsElement).open)contOpen={...contOpen,[t.id]:true};}}><summary>{en?'Continuity: ':'Kontinuitas: '}{t.title}</summary>
                  {#if contOpen[t.id]}{#await import('./TaskContinuity.svelte')}<p role="status">{en?'Loading…':'Memuat…'}</p>{:then {default:TaskContinuity}}
                    <TaskContinuity taskId={t.id} taskTitle={t.title} projectName={projName(t.project_id)} {en} {locale} {reauth} on:changed={()=>void reloadTasks()}/>
                  {:catch}<p role="alert">{en?'Task continuity is unavailable.':'Kontinuitas Task tidak tersedia.'}</p>{/await}{/if}
                </details>{/each}
            </div>{/if}
            {#if tasks.assignable.length}<div class="od-row g8"><label class="od-field field cs-pick"><span class="sr">{en?'Task to assign':'Tugas yang ditugaskan'}</span><select bind:value={pick} data-assign-select><option value="">{en?'Assign a task…':'Tugaskan sebuah tugas…'}</option>{#each tasks.assignable as t (t.id)}<option value={t.id}>{t.title} · {projName(t.project_id)}</option>{/each}</select></label>
              <button type="button" class="btn secondary compact" data-action="csAssign" disabled={!pick||!!taskBusy} on:click={()=>{const t=tasks.assignable.find(x=>x.id===pick);if(t)void doAssign(t,asel?.crew.id??null);}}>{en?'Assign and approve':'Tugaskan dan setujui'}</button></div>
              <small class="muted">{en?'Assigning approves the task to start automatically when the Crew Member is on duty and authorized. Unassigning returns it to draft. Nothing else moves a task to “ready”.':'Menugaskan menyetujui tugas untuk dimulai otomatis saat Crew Member bertugas dan diotorisasi. Membatalkan penugasan mengembalikannya ke draf. Tidak ada hal lain yang memindahkan tugas ke “ready”.'}</small>{/if}
          </fieldset>
          {#if pd?.policy?.authorized}
            <div class="cs-revoke">{#if !revokeAsk}<button type="button" class="btn quiet sk-danger" data-action="csRevokeAsk" disabled={aSaving} on:click={()=>{revokeAsk=true;}}><Icon name="circle-x" size={15}/><span>{en?'Revoke authorization…':'Cabut otorisasi…'}</span></button>
              {:else}<p class="sk-error" role="alert">{en?'Revoking stops automatic dispatch immediately and cancels this Crew Member’s automatic executions that are still running. Executions you started yourself are not touched.':'Mencabut menghentikan pengiriman otomatis seketika dan membatalkan eksekusi otomatis Crew Member ini yang masih berjalan. Eksekusi yang Anda mulai sendiri tidak disentuh.'}</p>
                <div class="od-row g8"><button type="button" class="btn quiet" on:click={()=>{revokeAsk=false;}}>{en?'Keep authorization':'Pertahankan otorisasi'}</button><button type="button" class="btn secondary sk-danger" data-action="csRevoke" disabled={aSaving} on:click={()=>void revoke()}>{en?'Revoke now':'Cabut sekarang'}</button></div>{/if}</div>
          {/if}
        {/if}
        {#if aForm}<p class="sk-error" role="alert" data-auth-form-error>{aForm}</p>{/if}
      </div></div>
      <div class="dialog-foot"><button type="button" class="btn quiet" disabled={aSaving} on:click={()=>adlg.close()}>{en?'Close':'Tutup'}</button><button type="submit" class="btn primary" data-action="csAuthSave" disabled={aSaving||aLoading||!!aErr}>{aSaving?(en?'Saving…':'Menyimpan…'):(en?'Save authorization':'Simpan otorisasi')}</button></div>
    </form>
  {/if}
</dialog>
