<script lang="ts">
  // Crew → Schedule (#207, Slice 1): per-Crew operating mode and working schedule, with the duty state derived from the
  // stored configuration in the schedule's own time zone. Configuration only: no scheduler dispatches work in this
  // version, and the page says so. Engine, Brain and Model are never editable here.
  import {onMount,onDestroy,tick} from 'svelte';
  import Icon from './Icon.svelte';
  import CrewAvatar from './CrewAvatar.svelte';
  import DialogClose from './DialogClose.svelte';
  import Req from './Req.svelte';
  import {AuthApiError} from './lib/api/auth';
  import {crewProblem} from './lib/api/crew';
  import {listSchedules,getSchedule,saveSchedule,pauseSchedule,resumeSchedule,DAYS,DAY_NAMES,MODES,MODE_HELP,HEARTBEAT_LABEL,dutyLabel,dutyTone,modeLabel,reasonLabel,scheduleError,timeZones,inZone,daysSummary,type ScheduleItem,type ScheduleOverview,type ScheduleDetail,type Mode,type Day} from './lib/api/crewSchedule';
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

  // ---- history ----
  let hdlg:HTMLDialogElement,hsel:ScheduleItem|undefined,hist:ScheduleDetail|undefined,hErr='',hLoading=false,hSeq=0,hMoreBusy=false;
  async function history(i:ScheduleItem){
    hsel=i;hist=undefined;hErr='';hLoading=true;const mine=++hSeq;
    await tick();if(!hdlg.open)hdlg.showModal();
    try{const d=await getSchedule(i.crew.id,{limit:25});if(mine===hSeq){hist=d;hsel=d.item;}}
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
  <p class="cs-banner" role="note" data-schedule-dispatch><Icon name="info" size={16}/><span>{en?'Schedules and operating modes are saved configuration. Automatic dispatch is not active in this version: no Crew Member starts work on its own, whatever its mode.':'Jadwal dan mode operasi adalah konfigurasi tersimpan. Pengiriman otomatis belum aktif pada versi ini: tidak ada Crew Member yang memulai pekerjaan sendiri, apa pun modenya.'}</span></p>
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
                </dl>
              {/if}
              <div class="od-row g8 cs-actions">
                <button type="button" class="btn secondary compact" data-action="csEdit" aria-label={(en?'Edit schedule of ':'Ubah jadwal ')+i.crew.name} on:click={()=>void edit(i)}><Icon name="pencil" size={15}/><span>{en?'Edit schedule':'Ubah jadwal'}</span></button>
                {#if i.schedule.mode!=='manual'}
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
            <p class="muted cs-hint">{en?'A Heartbeat is a local check for actionable work. It makes no model request by itself. Outside working hours nothing new starts; a running execution is allowed to finish.':'Heartbeat adalah pemeriksaan lokal untuk pekerjaan yang dapat ditindaklanjuti. Ia tidak membuat permintaan model sendiri. Di luar jam kerja tidak ada yang baru dimulai; eksekusi yang berjalan dibiarkan selesai.'}</p>
          </fieldset>
          {#if f.mode==='autonomous'}
            <fieldset class="od-stack g8 cs-auth"><legend>{en?'Authorization':'Otorisasi'}</legend>
              <p class="muted cs-hint">{en?'Autonomous mode grants no permissions by itself: recruitment, Knowledge and Skill changes, Tools and external writes stay as you configured them. Detailed limits and the authorization policy arrive with the scheduler; until then nothing starts automatically.':'Mode Otonom tidak memberi izin apa pun sendiri: perekrutan, perubahan Knowledge dan Skill, Tool, dan penulisan eksternal tetap seperti yang Anda atur. Batas rinci dan kebijakan otorisasi hadir bersama scheduler; sampai saat itu tidak ada yang dimulai otomatis.'}</p>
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
      <p class="muted">{en?'Your schedule decisions, newest first (the latest 200 are kept). Heartbeat evaluations are listed here once the scheduler records them; none have been recorded.':'Keputusan jadwal Anda, terbaru lebih dulu (200 terakhir disimpan). Evaluasi Heartbeat akan tercantum di sini setelah scheduler mencatatnya; belum ada yang tercatat.'}</p>
      {#if hLoading}<p role="status">{en?'Loading…':'Memuat…'}</p>
      {:else if hErr}<p class="sk-error" role="alert">{hErr}</p>
      {:else if hist}
        {#if !hist.history.items.length}<p data-schedule-history-empty>{en?'No schedule decisions recorded yet.':'Belum ada keputusan jadwal yang tercatat.'}</p>
        {:else}<ul class="cv-events" data-schedule-history-list>{#each hist.history.items as e (e.id)}<li><span>{evText(e)}</span><small class="muted">{inZone(e.occurred_at,hsel.schedule.time_zone,locale)}</small></li>{/each}</ul>
          <div class="od-row between"><small class="muted">{hist.history.items.length} / {hist.history.total}</small>{#if hist.history.items.length<hist.history.total}<button type="button" class="btn secondary compact" data-action="csHistoryMore" disabled={hMoreBusy} on:click={()=>void moreHistory()}>{en?'Show more':'Tampilkan lebih banyak'}</button>{/if}</div>
        {/if}
      {/if}
    </div></div>
  {/if}
</dialog>
