<script lang="ts">
  // Crew → Health (#205): Crew-Member-centric operational health from recorded state. The Engine registry is not the
  // primary entity and nothing here contacts a provider. Configuration readiness, operational availability and
  // execution activity are three separate dimensions; unavailable telemetry is shown as unavailable, never as zero.
  import {onMount,onDestroy,tick} from 'svelte';
  import Icon from './Icon.svelte';
  import CrewAvatar from './CrewAvatar.svelte';
  import DialogClose from './DialogClose.svelte';
  import {AuthApiError,subscribeIntegrationEvents} from './lib/api/auth';
  import {listHealth,getHealth,label,tone,CONFIG,AVAIL,ACTIVITY,outcomeLabel,type HealthItem,type HealthOverview,type HealthDetail,type Integ} from './lib/api/crewHealth';
  import {execStateLabel,readinessLabel,reasonText} from './lib/api/crew';
  import {requestOpen} from './lib/deeplink';
  import {dutyLabel,dutyTone,modeLabel,reasonLabel,inZone,daysSummary,HEARTBEAT_LABEL,outcomeLabel as hbOutcome,dispatchReason} from './lib/api/crewSchedule';
  export let locale:'en'|'id';
  export let reauth:()=>void;
  export let navigate:(key:string)=>void;
  $: en=locale==='en';
  const PAGE=24;
  let items:HealthItem[]=[],overview:HealthOverview|undefined,total=0,observedAt=0,loading=true,error='',more=false,loadingMore=false,seq=0;
  let query='',config='',availability='',activity='',scheduling='',attention=false,timer:ReturnType<typeof setTimeout>|undefined,poll:ReturnType<typeof setTimeout>|undefined;
  const fail=(e:unknown)=>{if(e instanceof AuthApiError&&e.status===401){reauth();return '';}return en?'Crew health could not be loaded.':'Kesehatan Crew tidak dapat dimuat.';};
  async function load(append=false){
    const mine=++seq;
    if(append)loadingMore=true;
    try{
      const r=await listHealth({q:query.trim()||undefined,config:config||undefined,availability:availability||undefined,activity:activity||undefined,scheduling:scheduling||undefined,attention:attention||undefined,offset:append?items.length:0,limit:PAGE});
      if(mine!==seq)return;
      items=append?[...items,...r.items]:r.items;overview=r.overview;total=r.total;observedAt=r.observed_at;error='';
      more=items.length<total;
    }catch(e){if(mine===seq)error=fail(e);}
    finally{if(mine===seq){loading=false;loadingMore=false;}}
    clearTimeout(poll);
    // event-driven where possible; a short poll only while something is actually queued or running
    if(items.some(i=>i.activity.state!=='idle'))poll=setTimeout(()=>void load(),5000);
  }
  const refilter=()=>{clearTimeout(timer);timer=setTimeout(()=>void load(),200);};
  $: filtered=!!(query.trim()||config||availability||activity||scheduling||attention);
  const reset=()=>{query='';config='';availability='';activity='';scheduling='';attention=false;void load();};
  let unsub=()=>{};
  const onVisible=()=>{if(document.visibilityState==='visible')void load();};
  onMount(()=>{void load();unsub=subscribeIntegrationEvents(()=>void load());document.addEventListener('visibilitychange',onVisible);});
  onDestroy(()=>{clearTimeout(timer);clearTimeout(poll);unsub();document.removeEventListener('visibilitychange',onVisible);});
  const when=(t?:number|null)=>t?new Intl.DateTimeFormat(locale,{dateStyle:'short',timeStyle:'short'}).format(t):'—';
  const dur=(ms?:number|null)=>{if(ms==null)return '—';const s=Math.floor(ms/1000);return s<60?`${s}s`:s<3600?`${Math.floor(s/60)}m ${s%60}s`:`${Math.floor(s/3600)}h ${Math.floor(s%3600/60)}m`;};
  const num=(v:number|null|undefined)=>v==null?(en?'Unavailable':'Tidak tersedia'):new Intl.NumberFormat(locale).format(v);
  const pct=(v:number|null)=>v==null?(en?'Not enough data':'Belum cukup data'):`${Math.round(v*100)}%`;
  const usageBasis=(b:string)=>({measured:en?'Measured':'Terukur',partial:en?'Partially measured':'Sebagian terukur',unavailable:en?'Unavailable':'Tidak tersedia',none:en?'No executions in this period':'Tidak ada eksekusi pada periode ini'} as Record<string,string>)[b]??b;
  const verification=(i:Integ|null)=>!i?(en?'Not assigned':'Belum ditetapkan'):i.verification==='never'?(en?'Never verified':'Belum pernah diverifikasi'):i.verification==='failed'?(en?'Last verification failed':'Verifikasi terakhir gagal'):i.verification==='passed'?(en?'Last verification passed':'Verifikasi terakhir berhasil'):(en?'Unknown':'Tidak diketahui');
  const fallbackLabel=(i:HealthItem)=>!i.fallback.enabled?(en?'Off':'Mati'):i.fallback.state==='ready'?(en?'Ready':'Siap'):(en?'Unavailable':'Tidak tersedia');
  const openMember=(id:string)=>{requestOpen('crew',id);navigate('agents');};
  // ---- detail ----
  let dlg:HTMLDialogElement,sel:HealthItem|undefined,detail:HealthDetail|undefined,dErr='',dLoading=false,dSeq=0;
  async function inspect(i:HealthItem){
    sel=i;detail=undefined;dErr='';dLoading=true;const mine=++dSeq;
    await tick();if(!dlg.open)dlg.showModal();
    try{const d=await getHealth(i.id);if(mine===dSeq){detail=d;sel=d.item;}}
    catch(e){if(mine===dSeq)dErr=e instanceof AuthApiError&&e.status===401?(reauth(),''):(en?'The detail could not be loaded. The summary above is from the list.':'Detail tidak dapat dimuat. Ringkasan di atas berasal dari daftar.');}
    finally{if(mine===dSeq)dLoading=false;}
  }
  const closeDlg=()=>dlg?.close();
  const goRecovery=()=>{closeDlg();navigate('recovery');};
</script>
<section class="ch-wrap" data-crew-health>
  {#if overview}
    <dl class="ch-overview" data-health-overview aria-label={en?'Crew overview':'Ringkasan Crew'}>
      <div><dt>{en?'Total Crew':'Total Crew'}</dt><dd data-ov="total">{overview.total}</dd></div>
      <div><dt>{en?'Ready':'Siap'}</dt><dd data-ov="ready">{overview.ready}</dd></div>
      <div><dt>{en?'Working':'Bekerja'}</dt><dd data-ov="working">{overview.working}</dd></div>
      <div><dt>{en?'Idle':'Menganggur'}</dt><dd data-ov="idle">{overview.idle}</dd></div>
      <div><dt>{en?'Needs attention':'Perlu perhatian'}</dt><dd data-ov="attention">{overview.attention}</dd></div>
      <div><dt>{en?'Unresolved incidents':'Insiden belum selesai'}</dt><dd data-ov="incidents">{overview.unresolved_incidents}</dd></div>
    </dl>
  {/if}
  <div class="toolbar k-toolbar od-cluster">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{en?'Search Crew Members':'Cari Crew Member'}</span><input type="search" id="ch-query" placeholder={en?'Search Crew Members':'Cari Crew Member'} autocomplete="off" maxlength="100" bind:value={query} on:input={refilter}/></label>
    <label class="drop"><Icon name="circle-check" size={16}/><span class="sr">{en?'Configuration':'Konfigurasi'}</span><select id="ch-config" bind:value={config} on:change={()=>void load()}><option value="">{en?'All configurations':'Semua konfigurasi'}</option>{#each Object.keys(CONFIG) as k (k)}<option value={k}>{label(CONFIG,k,en)}</option>{/each}</select></label>
    <label class="drop"><Icon name="activity" size={16}/><span class="sr">{en?'Availability':'Ketersediaan'}</span><select id="ch-avail" bind:value={availability} on:change={()=>void load()}><option value="">{en?'All availability':'Semua ketersediaan'}</option>{#each Object.keys(AVAIL) as k (k)}<option value={k}>{label(AVAIL,k,en)}</option>{/each}</select></label>
    <label class="drop"><Icon name="circle-dot" size={16}/><span class="sr">{en?'Activity':'Aktivitas'}</span><select id="ch-activity" bind:value={activity} on:change={()=>void load()}><option value="">{en?'All activity':'Semua aktivitas'}</option>{#each Object.keys(ACTIVITY) as k (k)}<option value={k}>{label(ACTIVITY,k,en)}</option>{/each}</select></label>
    <label class="drop"><Icon name="calendar-days" size={16}/><span class="sr">{en?'Schedule':'Jadwal'}</span><select id="ch-scheduling" bind:value={scheduling} on:change={()=>void load()}><option value="">{en?'All schedules':'Semua jadwal'}</option>{#each ['on_duty','off_duty','paused','disabled','not_scheduled'] as k (k)}<option value={k}>{dutyLabel(k as never,en)}</option>{/each}</select></label>
    <label class="drop"><Icon name="triangle-alert" size={16}/><span class="sr">{en?'Attention':'Perhatian'}</span><select id="ch-attention" value={attention?'1':''} on:change={e=>{attention=e.currentTarget.value==='1';void load();}}><option value="">{en?'All Crew':'Semua Crew'}</option><option value="1">{en?'Needs attention':'Perlu perhatian'}</option></select></label>
    <span class="od-fill"></span>
    {#if filtered}<button type="button" class="btn quiet compact" data-action="chReset" on:click={reset}><Icon name="rotate-ccw" size={15}/><span>{en?'Clear filters':'Hapus filter'}</span></button>{/if}
    <button type="button" class="btn quiet compact" data-action="chRefresh" on:click={()=>void load()}><Icon name="refresh-cw" size={15}/><span>{en?'Refresh':'Segarkan'}</span></button>
  </div>
  <p class="ch-fresh muted" data-health-fresh>{#if observedAt}{en?'Derived from recorded state at ':'Dihitung dari status tercatat pada '}{when(observedAt)}{en?'. Integration results are stored verifications, not live checks.':'. Hasil integrasi adalah verifikasi tersimpan, bukan pemeriksaan langsung.'}{/if}</p>
  <div id="ch-results" aria-live="polite">
    {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if error&&!items.length}<section class="panel"><div class="empty" role="alert" data-health-error><span class="tile-icon warning"><Icon name="triangle-alert" size={22}/></span><h3 aria-level="2">{error}</h3><button class="btn secondary" data-action="chRetry" on:click={()=>{loading=true;void load();}}><Icon name="refresh-cw"/><span>{en?'Retry':'Coba lagi'}</span></button></div></section>
    {:else}
      {#if error}<p class="sk-error" role="alert">{error}</p>{/if}
      {#if !items.length}
        <section class="panel"><div class="empty" data-health-empty><span class="tile-icon neutral"><Icon name="bot" size={22}/></span>
          <h3 aria-level="2">{filtered?(en?'No matching Crew Members':'Tidak ada Crew Member yang cocok'):(en?'No Crew Members yet':'Belum ada Crew Member')}</h3>
          <p>{filtered?(en?'Clear the filters to see every Crew Member.':'Hapus filter untuk melihat semua Crew Member.'):(en?'Create a Crew Member in the Members tab to see its health here.':'Buat Crew Member di tab Members untuk melihat kesehatannya di sini.')}</p>
          {#if filtered}<button class="btn secondary" data-action="chReset" on:click={reset}><Icon name="rotate-ccw"/><span>{en?'Clear filters':'Hapus filter'}</span></button>{/if}</div></section>
      {:else}
        <div class="ch-list" data-health-list>
          {#each items as i (i.id)}
            <article class="ch-card" data-health-card={i.id} class:ch-attn={i.attention}>
              <header class="ch-head">
                <CrewAvatar name={i.name} size={40}/>
                <span class="ch-id"><strong>{i.name}</strong><small class="od-clamp-2">{i.description||i.responsibilities||i.role}</small></span>
                <button type="button" class="btn secondary compact" data-action="chInspect" aria-label={(en?'Inspect ':'Periksa ')+i.name} on:click={()=>void inspect(i)}><Icon name="eye" size={15}/><span>{en?'Inspect':'Periksa'}</span></button>
              </header>
              <div class="ch-pills">
                <span class={'pill '+tone(CONFIG,i.configuration.state)} data-h-config={i.configuration.state}>{en?'Configuration: ':'Konfigurasi: '}{label(CONFIG,i.configuration.state,en)}</span>
                <span class={'pill '+tone(AVAIL,i.availability.state)} data-h-avail={i.availability.state}>{en?'Availability: ':'Ketersediaan: '}{label(AVAIL,i.availability.state,en)}</span>
                <span class={'pill '+tone(ACTIVITY,i.activity.state)} data-h-activity={i.activity.state}>{en?'Activity: ':'Aktivitas: '}{label(ACTIVITY,i.activity.state,en)}</span>
                <span class={'pill '+dutyTone(i.scheduling.availability.state)} data-h-scheduling={i.scheduling.availability.state}>{en?'Schedule: ':'Jadwal: '}{dutyLabel(i.scheduling.availability.state,en)}</span>
                {#if i.work.unfinished>0}<span class={'pill '+(i.work.needs_owner?'warning':'neutral')} data-h-work={i.work.needs_owner?'owner':'ok'}><Icon name={i.work.needs_owner?'eye':'list-checks'} size={13}/>{en?'Tasks: ':'Task: '}{i.work.unfinished} {en?'unfinished':'belum selesai'}{#if i.work.needs_owner} · {en?'needs you':'perlu Anda'}{/if}</span>{/if}
                {#if i.activity.kind==='discovery'&&i.activity.discovery}<span class="pill info" data-h-discovery-active={i.activity.discovery.state}>{en?'Discovery: ':'Discovery: '}{outcomeLabel(i.activity.discovery.state,en)} · {dur(i.activity.discovery.elapsed_ms)}</span>{/if}
                {#if i.discovery&&i.discovery.history.total>0}<span class="pill neutral" data-h-discovery={i.discovery.history.total}>{en?'Discovery turns: ':'Giliran Discovery: '}{i.discovery.history.total}</span>{/if}
                {#if i.incidents.unresolved>0}<button type="button" class="pill danger ch-incidents" data-h-incidents={i.incidents.unresolved} on:click={goRecovery}><Icon name="shield-alert" size={13}/>{i.incidents.unresolved} {en?(i.incidents.unresolved===1?'unresolved incident':'unresolved incidents'):'insiden belum selesai'}</button>{/if}
              </div>
              <dl class="ch-facts">
                <div><dt>Engine</dt><dd>{i.engine?(i.engine.kind):(en?'Not assigned':'Belum ditetapkan')}</dd></div>
                <div><dt>Brain</dt><dd>{i.brain?(i.brain.kind):(en?'Not assigned':'Belum ditetapkan')}</dd></div>
                <div><dt>{en?'Model':'Model'}</dt><dd>{i.model||(en?'Not selected':'Belum dipilih')}</dd></div>
                <div><dt>{en?'Fallback':'Fallback'}</dt><dd>{fallbackLabel(i)}</dd></div>
                <div><dt>{en?'Current run':'Eksekusi saat ini'}</dt><dd>{i.activity.execution?`${execStateLabel(i.activity.execution.state,en)} · ${dur(i.activity.execution.elapsed_ms)}`:(i.activity.kind==='discovery'&&i.activity.discovery?`${outcomeLabel(i.activity.discovery.state,en)} · ${dur(i.activity.discovery.elapsed_ms)}`:(en?'None':'Tidak ada'))}</dd></div>
                <div><dt>{en?'Latest outcome':'Hasil terakhir'}</dt><dd>{i.latest_execution?`${outcomeLabel(i.latest_execution.state,en)} · ${when(i.latest_execution.at)}`:outcomeLabel(null,en)}</dd></div>
              </dl>
            </article>
          {/each}
        </div>
        <div class="ch-foot od-row between"><small class="muted" data-health-count>{items.length} / {total}</small>
          {#if more}<button type="button" class="btn secondary" data-action="chMore" disabled={loadingMore} on:click={()=>void load(true)}>{loadingMore?(en?'Loading…':'Memuat…'):(en?'Show more':'Tampilkan lebih banyak')}</button>{/if}</div>
      {/if}
    {/if}
  </div>
</section>

<dialog class="wide full-mobile sk-dialog" bind:this={dlg} aria-labelledby="ch-title" on:close={()=>{dSeq++;}}>
  {#if sel}
    <div class="dialog-head"><h2 id="ch-title" class="cr-inspect-title"><CrewAvatar name={sel.name} size={36}/><span>{sel.name}</span></h2><DialogClose {en}/></div>
    <div class="dialog-body"><div class="od-stack g16" data-health-detail={sel.id}>
      <section class="od-stack g8"><h3>{en?'Status':'Status'}</h3>
        <div class="ch-pills"><span class={'pill '+tone(CONFIG,sel.configuration.state)}>{en?'Configuration: ':'Konfigurasi: '}{label(CONFIG,sel.configuration.state,en)}</span>
          <span class={'pill '+tone(AVAIL,sel.availability.state)}>{en?'Availability: ':'Ketersediaan: '}{label(AVAIL,sel.availability.state,en)}</span>
          <span class={'pill '+tone(ACTIVITY,sel.activity.state)}>{en?'Activity: ':'Aktivitas: '}{label(ACTIVITY,sel.activity.state,en)}</span>
          <span class={'pill '+dutyTone(sel.scheduling.availability.state)}>{en?'Schedule: ':'Jadwal: '}{dutyLabel(sel.scheduling.availability.state,en)}</span></div>
        {#if sel.configuration.reasons.length}
          <ul class="ch-issues" data-health-attention>{#each sel.configuration.reasons as r (r.code)}<li><span>{reasonText(r.code,en)}</span>
            {#if r.fix==='integrations'}<button type="button" class="btn quiet compact" data-action="chOpenIntegration" on:click={()=>{closeDlg();navigate('integrations');}}>{en?'Open Integration':'Buka Integrasi'}</button>
            {:else}<button type="button" class="btn quiet compact" on:click={()=>{closeDlg();openMember(sel!.id);}}>{en?'Open Crew Member':'Buka Crew Member'}</button>{/if}</li>{/each}</ul>
        {:else if sel.configuration.state==='ready'}<p class="muted">{en?'Nothing requires attention in the recorded configuration.':'Tidak ada yang perlu diperhatikan pada konfigurasi tercatat.'}</p>{/if}
      </section>
      <section class="od-stack g8"><h3>{en?'Configuration':'Konfigurasi'}</h3>
        <dl class="ch-facts">
          <div><dt>Engine</dt><dd>{sel.engine?.kind??(en?'Not assigned':'Belum ditetapkan')}</dd></div>
          <div><dt>Brain</dt><dd>{sel.brain?.kind??(en?'Not assigned':'Belum ditetapkan')}</dd></div>
          <div><dt>Model</dt><dd>{sel.model||(en?'Not selected':'Belum dipilih')}</dd></div>
          <div><dt>{en?'Configured fallback':'Fallback terkonfigurasi'}</dt><dd>{fallbackLabel(sel)}{#if sel.fallback.enabled&&sel.fallback.model} · {sel.fallback.model}{/if}</dd></div>
          <div><dt>Skills</dt><dd data-health-skills>{#if detail}{detail.skills.length?detail.skills.map(s=>s.title).join(', '):(en?'None assigned':'Belum ada')}{:else}…{/if}</dd></div>
          <div><dt>{en?'Authorized tools':'Tool yang diotorisasi'}</dt><dd data-health-tools>{#if detail}{detail.tools.length?detail.tools.join(', '):(en?'None':'Tidak ada')}{:else}…{/if}</dd></div>
          <div><dt>{en?'Knowledge':'Pengetahuan'}</dt><dd>{#if detail}{en?'Read: relevant notes (bounded, per run). Write: ':'Baca: catatan relevan (dibatasi, per eksekusi). Tulis: '}{detail.grants.knowledge_write?(en?'granted':'diizinkan'):(en?'not granted':'tidak diizinkan')}{:else}…{/if}</dd></div>
        </dl></section>
      <section class="od-stack g8"><h3>{en?'Integration availability':'Ketersediaan integrasi'}</h3>
        <p class="muted">{en?'Stored results of the last verification. They are not live checks.':'Hasil verifikasi terakhir yang tersimpan. Bukan pemeriksaan langsung.'}</p>
        <dl class="ch-facts" data-health-integrations>
          <div><dt>Engine</dt><dd>{verification(sel.engine)}{#if sel.engine?.verified_at} · {when(sel.engine.verified_at)}{#if sel.engine.stale} · {en?'older than 24 h':'lebih dari 24 jam'}{/if}{/if}</dd></div>
          <div><dt>{en?'Engine version':'Versi Engine'}</dt><dd>{sel.engine?.version??(en?'Unavailable':'Tidak tersedia')}</dd></div>
          <div><dt>{en?'Runner':'Runner'}</dt><dd>{#if detail?.runner}{detail.runner.can_execute?(en?'Can run Crew executions':'Dapat menjalankan eksekusi Crew'):(en?'Cannot run: ':'Tidak dapat berjalan: ')+(detail.runner.blocked_by??'')}{:else if detail}{en?'No Engine assigned':'Belum ada Engine'}{:else}…{/if}</dd></div>
          <div><dt>{en?'Discovery planning boundary':'Batas perencanaan Discovery'}</dt><dd data-health-planning>{#if detail?.runner}{detail.runner.planning_boundary_enforced?(en?'Enforced (OS process isolation)':'Ditegakkan (isolasi proses OS)'):(en?'Not enforced on this host':'Tidak ditegakkan di host ini')}{:else if detail}{en?'Unknown':'Tidak diketahui'}{:else}…{/if}</dd></div>
          <div><dt>Brain</dt><dd>{verification(sel.brain)}{#if sel.brain?.verified_at} · {when(sel.brain.verified_at)}{#if sel.brain.stale} · {en?'older than 24 h':'lebih dari 24 jam'}{/if}{/if}</dd></div>
          <div><dt>{en?'Compatibility':'Kompatibilitas'}</dt><dd>{(sel.compatibility as {state?:string}|null)?.state??(en?'Unknown':'Tidak diketahui')}</dd></div>
        </dl>
        <button type="button" class="btn quiet compact" data-action="chOpenIntegration" on:click={()=>{closeDlg();navigate('integrations');}}><Icon name="plug" size={15}/><span>{en?'Open Integration':'Buka Integrasi'}</span></button>
      </section>
      <section class="od-stack g8" data-health-work><h3>{en?'Task state':'Status Task'}</h3>
        <p class="muted">{en?'Task state is separate from configuration, availability, activity and schedule. A Crew Member with no Task is idle, not unhealthy.':'Status Task terpisah dari konfigurasi, ketersediaan, aktivitas, dan jadwal. Crew Member tanpa Task hanya menganggur, bukan tidak sehat.'}</p>
        {#if sel.work.unfinished===0}<p>{en?'No unfinished Tasks are assigned.':'Tidak ada Task belum selesai yang ditugaskan.'}</p>
        {:else}<ul data-h-work-list>
          <li>{sel.work.unfinished} {en?'unfinished':'belum selesai'}</li>
          {#each [[sel.work.blocked,'Task blocked','Task terblokir'],[sel.work.budget_exhausted,'Budget exhausted','Anggaran habis'],[sel.work.repository_changed,'Repository state changed','Status repositori berubah'],[sel.work.evidence_changed,'Checkpoint evidence changed','Bukti checkpoint berubah'],[sel.work.awaiting_verification,'Verification required','Perlu verifikasi'],[sel.work.review_required,'Owner review required','Perlu tinjauan pemilik'],[sel.work.recovery_required,'Recovery required','Perlu pemulihan']] as [n,a,b] (a)}
            {#if n}<li>{n} · {en?a:b}</li>{/if}{/each}</ul>
          <button type="button" class="btn quiet compact" on:click={()=>{const id=sel?.id??'';closeDlg();requestOpen('crew',id);navigate('agents');}}>{en?'Open Crew Member':'Buka Crew Member'}</button>{/if}
      </section>
      <section class="od-stack g8" data-health-scheduling><h3>{en?'Scheduling':'Penjadwalan'}</h3>
        <p class="muted">{en?'Off duty and paused are schedule states, not failures. A Heartbeat check never makes a Crew Member Working; only a real execution does.':'Di luar jam kerja dan dijeda adalah status jadwal, bukan kegagalan. Pemeriksaan Heartbeat tidak membuat Crew Member berstatus Bekerja; hanya eksekusi nyata yang membuatnya begitu.'}</p>
        <dl class="ch-facts">
          <div><dt>{en?'Operating mode':'Mode operasi'}</dt><dd>{modeLabel(sel.scheduling.schedule.mode,en)}</dd></div>
          <div><dt>{en?'Schedule state':'Status jadwal'}</dt><dd>{dutyLabel(sel.scheduling.availability.state,en)}{#if sel.scheduling.availability.reason&&sel.scheduling.availability.state!=='on_duty'} · {reasonLabel(sel.scheduling.availability.reason,en)}{/if}</dd></div>
          {#if sel.scheduling.schedule.mode!=='manual'}
            <div><dt>{en?'Working schedule':'Jadwal kerja'}</dt><dd>{sel.scheduling.schedule.all_day?'24/7':`${daysSummary(sel.scheduling.schedule.days,en)} · ${sel.scheduling.schedule.start}–${sel.scheduling.schedule.end}`} · {sel.scheduling.schedule.time_zone}</dd></div>
            <div><dt>{en?'Next change':'Perubahan berikutnya'}</dt><dd>{inZone(sel.scheduling.availability.next_change,sel.scheduling.schedule.time_zone,locale)}</dd></div>
            <div><dt>Heartbeat</dt><dd>{sel.scheduling.schedule.heartbeat.enabled?HEARTBEAT_LABEL[sel.scheduling.schedule.heartbeat.interval_s]?.[en?0:1]??sel.scheduling.schedule.heartbeat.interval_s+'s':(en?'Disabled':'Nonaktif')}</dd></div>
            <div><dt>{en?'Last Heartbeat':'Heartbeat terakhir'}</dt><dd>{sel.scheduling.schedule.heartbeat.last_at?inZone(sel.scheduling.schedule.heartbeat.last_at,sel.scheduling.schedule.time_zone,locale):(en?'None recorded':'Belum ada')}</dd></div>
            <div><dt>{en?'Next Heartbeat':'Heartbeat berikutnya'}</dt><dd>{sel.scheduling.schedule.heartbeat.next_at?inZone(sel.scheduling.schedule.heartbeat.next_at,sel.scheduling.schedule.time_zone,locale):(en?'Not scheduled':'Belum dijadwalkan')}</dd></div>
            <div><dt>{en?'Last Heartbeat outcome':'Hasil Heartbeat terakhir'}</dt><dd data-h-heartbeat-outcome>{sel.scheduling.schedule.heartbeat.last_outcome?hbOutcome(sel.scheduling.schedule.heartbeat.last_outcome,en):(en?'None recorded':'Belum ada')}</dd></div>
            <div><dt>{en?'Automatic dispatch':'Pengiriman otomatis'}</dt><dd data-h-dispatch={sel.scheduling.dispatch.reason??'active'}>{sel.scheduling.dispatch.active?(en?'Eligible to receive work':'Dapat menerima pekerjaan'):dispatchReason(sel.scheduling.dispatch.reason,en)}</dd></div>
            <div><dt>{en?'Authorization':'Otorisasi'}</dt><dd>{sel.scheduling.authorization.authorized?(en?'Authorized by you':'Diotorisasi oleh Anda'):(en?'Not authorized':'Belum diotorisasi')}</dd></div>
          {/if}
        </dl>
        <button type="button" class="btn quiet compact" data-action="chOpenSchedule" on:click={()=>{closeDlg();navigate('schedule');}}><Icon name="calendar-days" size={15}/><span>{en?'Open Schedule':'Buka Jadwal'}</span></button>
      </section>
      <section class="od-stack g8"><h3>{en?'Execution activity':'Aktivitas eksekusi'}</h3>
        <dl class="ch-facts">
          <div><dt>{en?'Current execution':'Eksekusi saat ini'}</dt><dd>{sel.activity.execution?sel.activity.execution.id:(en?'None':'Tidak ada')}</dd></div>
          <div><dt>{en?'Project':'Proyek'}</dt><dd>{sel.activity.execution?.project_id??'—'}</dd></div>
          <div><dt>{en?'Task reference':'Referensi tugas'}</dt><dd>{sel.activity.execution?.task_ref??'—'}</dd></div>
          <div><dt>{en?'Started':'Dimulai'}</dt><dd>{when(sel.activity.execution?.started_at)}</dd></div>
          <div><dt>{en?'Elapsed':'Berjalan'}</dt><dd>{dur(sel.activity.execution?.elapsed_ms)}</dd></div>
          <div><dt>{en?'Latest outcome':'Hasil terakhir'}</dt><dd>{sel.latest_execution?`${outcomeLabel(sel.latest_execution.state,en)} · ${when(sel.latest_execution.at)}`:outcomeLabel(null,en)}</dd></div>
        </dl>
        <div class="od-row g8"><button type="button" class="btn quiet compact" data-action="chOpenMember" on:click={()=>{closeDlg();openMember(sel!.id);}}><Icon name="user" size={15}/><span>{en?'Open Crew Member':'Buka Crew Member'}</span></button>
          <button type="button" class="btn quiet compact" data-action="chOpenLogs" on:click={()=>{closeDlg();navigate('logs');}}><Icon name="logs" size={15}/><span>{en?'Open Execution Logs':'Buka Log Eksekusi'}</span></button></div>
      </section>
      <section class="od-stack g8"><h3>{en?'Execution history (30 days)':'Riwayat eksekusi (30 hari)'}</h3>
        <dl class="ch-facts" data-health-history>
          <div><dt>{en?'Total':'Total'}</dt><dd>{sel.history.total}</dd></div><div><dt>{en?'Completed':'Selesai'}</dt><dd>{sel.history.completed}</dd></div>
          <div><dt>{en?'Failed':'Gagal'}</dt><dd>{sel.history.failed}</dd></div><div><dt>{en?'Cancelled':'Dibatalkan'}</dt><dd>{sel.history.cancelled}</dd></div>
          <div><dt>{en?'Interrupted':'Terputus'}</dt><dd>{sel.history.interrupted}</dd></div><div><dt>{en?'Success rate':'Tingkat berhasil'}</dt><dd>{pct(sel.history.success_rate)}</dd></div>
        </dl></section>
      <section class="od-stack g8"><h3>{en?'Usage (30 days)':'Penggunaan (30 hari)'}</h3>
        <dl class="ch-facts" data-health-usage>
          <div><dt>{en?'Basis':'Dasar'}</dt><dd>{usageBasis(sel.usage.basis)}</dd></div>
          <div><dt>{en?'Provider requests':'Permintaan provider'}</dt><dd>{num(sel.usage.provider_requests)}</dd></div>
          <div><dt>{en?'Input tokens':'Token masukan'}</dt><dd>{num(sel.usage.input_tokens)}</dd></div>
          <div><dt>{en?'Output tokens':'Token keluaran'}</dt><dd>{num(sel.usage.output_tokens)}</dd></div>
          <div><dt>{en?'Cost':'Biaya'}</dt><dd>{en?'Unavailable (no pricing recorded)':'Tidak tersedia (harga tidak tercatat)'}</dd></div>
        </dl></section>
      <section class="od-stack g8" data-health-discovery>
        <h3>{en?'Project Discovery (30 days)':'Project Discovery (30 hari)'}</h3>
        <p class="muted">{en?'Discovery turns happen before a Project exists, so their usage is attributed to the discovery session, never to a Project or Task. Cost is unknown, not zero.':'Giliran Discovery berlangsung sebelum Proyek ada, sehingga penggunaannya diatribusikan ke sesi discovery, bukan ke Proyek atau Task. Biaya tidak diketahui, bukan nol.'}</p>
        {#if sel.discovery}
          {#if sel.discovery.history.total===0}
            <p class="muted" data-health-discovery-empty>{en?'No discovery turns in this period.':'Tidak ada giliran discovery pada periode ini.'}</p>
          {:else}
            <dl class="ch-facts" data-health-discovery-usage>
              <div><dt>{en?'Total':'Total'}</dt><dd>{sel.discovery.history.total}</dd></div>
              <div><dt>{en?'Completed':'Selesai'}</dt><dd>{sel.discovery.history.completed}</dd></div>
              <div><dt>{en?'Failed':'Gagal'}</dt><dd>{sel.discovery.history.failed}</dd></div>
              <div><dt>{en?'Cancelled':'Dibatalkan'}</dt><dd>{sel.discovery.history.cancelled}</dd></div>
              <div><dt>{en?'Interrupted':'Terputus'}</dt><dd>{sel.discovery.history.interrupted}</dd></div>
              <div><dt>{en?'Usage basis':'Dasar penggunaan'}</dt><dd>{usageBasis(sel.discovery.usage.basis)}</dd></div>
              <div><dt>{en?'Provider requests':'Permintaan provider'}</dt><dd>{num(sel.discovery.usage.provider_requests)}</dd></div>
              <div><dt>{en?'Input tokens':'Token masukan'}</dt><dd>{num(sel.discovery.usage.input_tokens)}</dd></div>
              <div><dt>{en?'Output tokens':'Token keluaran'}</dt><dd>{num(sel.discovery.usage.output_tokens)}</dd></div>
              <div><dt>{en?'Cost':'Biaya'}</dt><dd>{en?'Unavailable (no pricing recorded)':'Tidak tersedia (harga tidak tercatat)'}</dd></div>
            </dl>
            {#if sel.discovery.sessions.length}
              <h4>{en?'By discovery session':'Per sesi discovery'}</h4>
              <ul data-health-discovery-sessions>
                {#each sel.discovery.sessions as ds (ds.session_id)}
                  <li><strong>{ds.title||ds.session_id}</strong> · {ds.turns} {en?'turns':'giliran'} ({ds.completed} {en?'completed':'selesai'}{#if ds.failed>0}, {ds.failed} {en?'failed':'gagal'}{/if}{#if ds.active>0}, {ds.active} {en?'active':'aktif'}{/if}) · {when(ds.last_at)}</li>
                {/each}
              </ul>
            {/if}
          {/if}
        {:else}
          <p class="muted">{en?'No discovery activity recorded.':'Belum ada aktivitas discovery tercatat.'}</p>
        {/if}
      </section>
      <section class="od-stack g8"><h3>{en?'Recovery incidents':'Insiden pemulihan'}</h3>
        {#if dLoading}<p role="status">{en?'Loading…':'Memuat…'}</p>
        {:else if dErr}<p class="sk-error" role="alert" data-health-detail-error>{dErr} <button type="button" class="btn quiet compact" data-action="chDetailRetry" on:click={()=>void inspect(sel!)}>{en?'Retry':'Coba lagi'}</button></p>
        {:else if detail}
          {#if detail.recent_incidents.length}<p>{sel.incidents.unresolved} {en?'unresolved':'belum selesai'} · {en?'latest ':'terbaru '}{when(sel.incidents.latest_at)}</p>
            <button type="button" class="btn secondary compact" data-action="chOpenRecovery" on:click={goRecovery}><Icon name="shield-alert" size={15}/><span>{en?'Open Recovery':'Buka Pemulihan'}</span></button>
          {:else}<p class="muted" data-health-no-incidents>{en?'No unresolved incidents.':'Tidak ada insiden yang belum selesai.'}</p>{/if}
        {/if}
      </section>
      <small class="muted">{readinessLabel(sel.configuration.readiness,en)} · {en?'observed ':'diamati '}{when(detail?.observed_at??observedAt)}</small>
    </div></div>
  {/if}
</dialog>
