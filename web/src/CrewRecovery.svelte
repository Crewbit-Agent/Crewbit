<script lang="ts">
  // Crew → Recovery (#205): failed or interrupted Crew executions that may need an owner decision. Every action here is
  // owner-initiated; nothing is recovered automatically. Retry starts a NEW linked execution after backend validation;
  // Resume is shown only as an explained limitation because no production runner can resume.
  import {onMount,onDestroy,tick,createEventDispatcher} from 'svelte';
  import Icon from './Icon.svelte';
  import CrewAvatar from './CrewAvatar.svelte';
  import DialogClose from './DialogClose.svelte';
  import {AuthApiError,hasSessionToken,listProjects,type Project} from './lib/api/auth';
  import {listCrew,type CrewDetail} from './lib/api/crew';
  import {listIncidents,getIncident,acknowledgeIncident,resolveIncident,retryIncident,CATEGORIES,ELIGIBILITIES,REVIEW_STATES,categoryLabel,categoryWhy,categoryFix,categoryOpensIntegration,eligibilityLabel,eligibilityTone,reviewLabel,refusalMessage,resumeReason,type Incident,type IncidentDetail} from './lib/api/crewHealth';
  import {crewProblem,EXEC_DEFAULTS} from './lib/api/crew';
  import {requestOpen,takeOpen} from './lib/deeplink';
  export let locale:'en'|'id';
  export let reauth:()=>void;
  export let navigate:(key:string)=>void;
  void createEventDispatcher;
  $: en=locale==='en';
  const PAGE=20;
  let items:Incident[]=[],total=0,truncated=false,loading=true,error='',loadingMore=false,seq=0;
  let query='',crewId='',projectId='',category='',eligibility='',review='unresolved',range='',timer:ReturnType<typeof setTimeout>|undefined;
  let crew:CrewDetail[]=[],projects:Project[]=[],refsError=false;
  const fail=(e:unknown)=>{if(e instanceof AuthApiError&&e.status===401){reauth();return '';}return en?'Recovery incidents could not be loaded.':'Insiden pemulihan tidak dapat dimuat.';};
  async function load(append=false){
    const mine=++seq;if(append)loadingMore=true;
    try{
      const r=await listIncidents({q:query.trim()||undefined,crew_id:crewId||undefined,project_id:projectId||undefined,category:category||undefined,eligibility:eligibility||undefined,review:review||undefined,range:range||undefined,offset:append?items.length:0,limit:PAGE});
      if(mine!==seq)return;
      items=append?[...items,...r.items]:r.items;total=r.total;truncated=r.truncated;error='';
    }catch(e){if(mine===seq)error=fail(e);}
    finally{if(mine===seq){loading=false;loadingMore=false;}}
  }
  async function loadRefs(){
    // filter choices are optional: a failure here never blocks the incident list
    const [a,b]=await Promise.allSettled([listCrew({}),listProjects()]);
    if(a.status==='fulfilled')crew=a.value.items;if(b.status==='fulfilled')projects=b.value;refsError=a.status==='rejected'||b.status==='rejected';
  }
  const refilter=()=>{clearTimeout(timer);timer=setTimeout(()=>void load(),200);};
  $: filtered=!!(query.trim()||crewId||projectId||category||eligibility||range||review!=='unresolved');
  const reset=()=>{query='';crewId='';projectId='';category='';eligibility='';range='';review='unresolved';void load();};
  const onOpen=()=>void consumeOpen();
  async function consumeOpen(){const id=takeOpen('incident');if(id)await inspect(id);}
  onMount(()=>{window.addEventListener('crewbit-open',onOpen);void (async()=>{await Promise.all([load(),loadRefs()]);await consumeOpen();})();});
  onDestroy(()=>{clearTimeout(timer);window.removeEventListener('crewbit-open',onOpen);});
  const when=(t?:number|null)=>t?new Intl.DateTimeFormat(locale,{dateStyle:'short',timeStyle:'short'}).format(t):'—';
  const num=(v?:number|null)=>v==null?'—':new Intl.NumberFormat(locale).format(v);
  const projName=(id:string)=>projects.find(p=>p.id===id)?.name??id;
  // ---- detail ----
  let dlg:HTMLDialogElement,d:IncidentDetail|undefined,dErr='',dLoading=false,dSeq=0,busy=false,actionError='',needLogin=false,notice='';
  let mode:''|'resolve'|'retry'='',reason='',task='',confirm=false,lim={max_duration_s:EXEC_DEFAULTS.max_duration_s,max_requests:EXEC_DEFAULTS.max_requests,max_tokens:EXEC_DEFAULTS.max_tokens};
  async function inspect(id:string){
    d=undefined;dErr='';dLoading=true;actionError='';needLogin=false;notice='';mode='';const mine=++dSeq;
    await tick();if(!dlg.open)dlg.showModal();
    try{const r=await getIncident(id);if(mine===dSeq)d=r;}
    catch(e){if(mine===dSeq)dErr=e instanceof AuthApiError&&e.status===401?(reauth(),''):e instanceof AuthApiError&&e.status===404?(en?'This incident no longer exists.':'Insiden ini sudah tidak ada.'):(en?'The incident could not be loaded.':'Insiden tidak dapat dimuat.');}
    finally{if(mine===dSeq)dLoading=false;}
  }
  const writable=()=>{if(hasSessionToken()){needLogin=false;return true;}needLogin=true;return false;};
  async function act(fn:()=>Promise<IncidentDetail>,done:string){
    if(busy||!writable())return;busy=true;actionError='';
    try{d=await fn();notice=done;mode='';await load();}
    catch(e){const p=crewProblem(e);if(p.status===401)reauth();else actionError=refusalMessage(p.code,en);}
    finally{busy=false;}
  }
  const ack=()=>d&&act(()=>acknowledgeIncident(d!.id),en?'Incident acknowledged.':'Insiden diakui.');
  const resolve=()=>d&&act(()=>resolveIncident(d!.id,reason),en?'Incident resolved.':'Insiden diselesaikan.');
  async function retry(){
    if(!d||busy||!writable())return;
    if(!task.trim()){actionError=refusalMessage('TASK_INVALID',en);return;}
    if(!confirm){actionError=refusalMessage('COST_CONFIRMATION_REQUIRED',en);return;}
    busy=true;actionError='';
    try{
      const e=await retryIncident(d.id,{task,confirm_cost:true,...lim},`retry-${d.id}-${(d.retries??0)+1}`);
      notice=(en?'A new execution was started: ':'Eksekusi baru dimulai: ')+e.id;mode='';task='';confirm=false;
      d=await getIncident(d.id);await load();
    }catch(e){const p=crewProblem(e);if(p.status===401)reauth();else actionError=refusalMessage(p.code,en);}
    finally{busy=false;}
  }
  const closeDlg=()=>dlg?.close();
  const openExecution=(id:string)=>{closeDlg();requestOpen('execution',id);navigate('agents');};
  const openMember=(id:string)=>{closeDlg();requestOpen('crew',id);navigate('agents');};
  const eventLabel=(k:string)=>k.replaceAll('_',' ');
  $: canRetry=!!d&&!d.retry_blocked&&d.review_state!=='resolved'&&d.eligibility!=='not_recoverable'&&d.eligibility!=='unavailable';
  $: retryNote=!d?'':d.retry_blocked?refusalMessage(d.retry_blocked,en):d.review_state==='resolved'?refusalMessage('INCIDENT_RESOLVED',en):'';
</script>
<section class="cv-wrap" data-crew-recovery>
  <p class="muted cv-note">{en?'An incident is a failed or interrupted Crew execution. Acknowledging or resolving it never changes what happened. Resume is unavailable: no runner can continue a run.':'Insiden adalah eksekusi Crew yang gagal atau terputus. Mengakui atau menyelesaikannya tidak mengubah apa yang terjadi. Resume tidak tersedia: tidak ada runner yang dapat melanjutkan eksekusi.'}</p>
  <div class="toolbar k-toolbar od-cluster">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{en?'Search incidents':'Cari insiden'}</span><input type="search" id="cv-query" placeholder={en?'Search incidents, Crew or tasks':'Cari insiden, Crew, atau tugas'} autocomplete="off" maxlength="100" bind:value={query} on:input={refilter}/></label>
    <label class="drop"><Icon name="users" size={16}/><span class="sr">{en?'Crew Member':'Crew Member'}</span><select id="cv-crew" bind:value={crewId} on:change={()=>void load()}><option value="">{en?'All Crew':'Semua Crew'}</option>{#each crew as c (c.id)}<option value={c.id}>{c.name}</option>{/each}</select></label>
    <label class="drop"><Icon name="folder-closed" size={16}/><span class="sr">{en?'Project':'Proyek'}</span><select id="cv-project" bind:value={projectId} on:change={()=>void load()}><option value="">{en?'All projects':'Semua proyek'}</option>{#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select></label>
    <label class="drop"><Icon name="triangle-alert" size={16}/><span class="sr">{en?'Category':'Kategori'}</span><select id="cv-category" bind:value={category} on:change={()=>void load()}><option value="">{en?'All categories':'Semua kategori'}</option>{#each CATEGORIES as k (k)}<option value={k}>{categoryLabel(k,en)}</option>{/each}</select></label>
    <label class="drop"><Icon name="shield-alert" size={16}/><span class="sr">{en?'Recovery eligibility':'Kelayakan pemulihan'}</span><select id="cv-elig" bind:value={eligibility} on:change={()=>void load()}><option value="">{en?'Any eligibility':'Semua kelayakan'}</option>{#each ELIGIBILITIES as k (k)}<option value={k}>{eligibilityLabel(k,en)}</option>{/each}</select></label>
    <label class="drop"><Icon name="circle-check" size={16}/><span class="sr">{en?'Resolution state':'Status penyelesaian'}</span><select id="cv-review" bind:value={review} on:change={()=>void load()}><option value="unresolved">{en?'Unresolved':'Belum selesai'}</option><option value="">{en?'All states':'Semua status'}</option>{#each REVIEW_STATES as k (k)}<option value={k}>{reviewLabel(k,en)}</option>{/each}</select></label>
    <label class="drop"><Icon name="clock" size={16}/><span class="sr">{en?'Time range':'Rentang waktu'}</span><select id="cv-range" bind:value={range} on:change={()=>void load()}><option value="">{en?'All time':'Semua waktu'}</option><option value="24h">{en?'Last 24 hours':'24 jam terakhir'}</option><option value="7d">{en?'Last 7 days':'7 hari terakhir'}</option><option value="30d">{en?'Last 30 days':'30 hari terakhir'}</option></select></label>
    <span class="od-fill"></span>
    {#if filtered}<button type="button" class="btn quiet compact" data-action="cvReset" on:click={reset}><Icon name="rotate-ccw" size={15}/><span>{en?'Clear filters':'Hapus filter'}</span></button>{/if}
  </div>
  {#if refsError}<p class="sk-error" role="alert" data-recovery-refs-error>{en?'Some filter choices could not be loaded; the incident list is unaffected.':'Sebagian pilihan filter tidak dapat dimuat; daftar insiden tidak terpengaruh.'} <button type="button" class="btn quiet compact" data-action="cvRefsRetry" on:click={()=>void loadRefs()}>{en?'Retry':'Coba lagi'}</button></p>{/if}
  <div id="cv-results" aria-live="polite">
    {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if error&&!items.length}<section class="panel"><div class="empty" role="alert" data-recovery-error><span class="tile-icon warning"><Icon name="triangle-alert" size={22}/></span><h3 aria-level="2">{error}</h3><button class="btn secondary" data-action="cvRetry" on:click={()=>{loading=true;void load();}}><Icon name="refresh-cw"/><span>{en?'Retry':'Coba lagi'}</span></button></div></section>
    {:else if !items.length}
      <section class="panel"><div class="empty" data-recovery-empty><span class="tile-icon neutral"><Icon name="shield-check" size={22}/></span>
        <h3 aria-level="2">{filtered?(en?'No matching incidents':'Tidak ada insiden yang cocok'):(en?'No recovery incidents':'Tidak ada insiden pemulihan')}</h3>
        <p>{filtered?(en?'Clear the filters to see every incident.':'Hapus filter untuk melihat semua insiden.'):(en?'Failed or interrupted Crew executions appear here. None have been recorded.':'Eksekusi Crew yang gagal atau terputus muncul di sini. Belum ada yang tercatat.')}</p>
        {#if filtered}<button class="btn secondary" data-action="cvReset" on:click={reset}><Icon name="rotate-ccw"/><span>{en?'Clear filters':'Hapus filter'}</span></button>{/if}</div></section>
    {:else}
      <div class="cv-list" data-recovery-list>
        {#each items as i (i.id)}
          <article class="cv-card" data-incident={i.id} data-category={i.category}>
            <header class="cv-head"><CrewAvatar name={i.crew_name} size={36}/>
              <span class="cv-id"><strong>{i.crew_name}</strong><small>{categoryLabel(i.category,en)}</small></span>
              <button type="button" class="btn secondary compact" data-action="cvInspect" aria-label={(en?'Inspect incident of ':'Periksa insiden ')+i.crew_name} on:click={()=>void inspect(i.id)}><Icon name="eye" size={15}/><span>{en?'Inspect':'Periksa'}</span></button></header>
            <div class="ch-pills">
              <span class={'pill '+eligibilityTone(i.eligibility)} data-elig={i.eligibility}>{eligibilityLabel(i.eligibility,en)}</span>
              <span class={'pill '+(i.review_state==='resolved'?'success':i.review_state==='acknowledged'?'info':'warning')} data-review={i.review_state}>{reviewLabel(i.review_state,en)}</span>
              <span class="pill neutral">{i.execution_state==='interrupted'?(en?'Interrupted':'Terputus'):(en?'Failed':'Gagal')}</span>
              {#if i.retries>0}<span class="pill neutral">{i.retries} {en?(i.retries===1?'retry':'retries'):'percobaan ulang'}</span>{/if}
            </div>
            <dl class="ch-facts">
              <div><dt>{en?'Execution':'Eksekusi'}</dt><dd class="cv-mono">{i.id}</dd></div>
              <div><dt>{en?'Project':'Proyek'}</dt><dd>{projName(i.project_id)}{#if i.task_ref} · {i.task_ref}{/if}</dd></div>
              <div><dt>Engine</dt><dd>{i.engine_kind}</dd></div>
              <div><dt>{en?'Brain / Model':'Brain / Model'}</dt><dd>{i.active_model??i.model}</dd></div>
              <div><dt>{en?'When':'Kapan'}</dt><dd>{when(i.occurred_at)}</dd></div>
            </dl>
            <p class="cv-why">{categoryWhy(i.category,en)}</p>
          </article>
        {/each}
      </div>
      <div class="ch-foot od-row between"><small class="muted" data-recovery-count>{items.length} / {total}{#if truncated} · {en?'showing the most recent 1000 incidents':'menampilkan 1000 insiden terbaru'}{/if}</small>
        {#if items.length<total}<button type="button" class="btn secondary" data-action="cvMore" disabled={loadingMore} on:click={()=>void load(true)}>{loadingMore?(en?'Loading…':'Memuat…'):(en?'Show more':'Tampilkan lebih banyak')}</button>{/if}</div>
    {/if}
  </div>
</section>

<dialog class="wide full-mobile sk-dialog" bind:this={dlg} aria-labelledby="cv-title" on:close={()=>{dSeq++;mode='';}}>
  <div class="dialog-head"><h2 id="cv-title">{d?categoryLabel(d.category,en):(en?'Incident':'Insiden')}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g16" data-recovery-detail={d?.id}>
    {#if dLoading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if dErr}<p class="sk-error" role="alert" data-recovery-detail-error>{dErr}</p>
    {:else if d}
      {#if notice}<p class="sk-notice" role="status" data-recovery-notice>{notice}</p>{/if}
      {#if needLogin}<p role="alert" class="sk-error" data-recovery-login>{en?'Sign in again to change incidents.':'Masuk lagi untuk mengubah insiden.'} <button type="button" class="btn secondary compact" data-action="cvSignIn" on:click={()=>{closeDlg();reauth();}}>{en?'Sign in':'Masuk'}</button></p>{/if}
      {#if actionError}<p role="alert" class="sk-error" data-recovery-action-error>{actionError}</p>{/if}
      <section class="od-stack g8"><div class="ch-pills">
        <span class={'pill '+eligibilityTone(d.eligibility)}>{eligibilityLabel(d.eligibility,en)}</span>
        <span class={'pill '+(d.review_state==='resolved'?'success':d.review_state==='acknowledged'?'info':'warning')}>{reviewLabel(d.review_state,en)}</span></div>
        <p>{categoryWhy(d.category,en)}</p><p class="muted"><strong>{en?'Suggested remediation: ':'Saran perbaikan: '}</strong>{categoryFix(d.category,en)}</p>
        <p class="muted cv-tech">{en?'Recorded failure: ':'Kegagalan tercatat: '}<code>{d.outcome_code??'—'}</code> · {en?'side effects: ':'efek samping: '}{d.side_effects==='none'?(en?'none recorded':'tidak tercatat'):(en?'possible (not verified)':'mungkin (belum diverifikasi)')}</p></section>
      <section class="od-stack g8"><h3>{en?'Context':'Konteks'}</h3>
        <dl class="ch-facts">
          <div><dt>{en?'Crew Member':'Crew Member'}</dt><dd>{d.crew_name}</dd></div>
          <div><dt>{en?'Execution':'Eksekusi'}</dt><dd class="cv-mono">{d.id}</dd></div>
          <div><dt>{en?'Project / task':'Proyek / tugas'}</dt><dd>{projName(d.project_id)}{#if d.task_ref} · {d.task_ref}{/if}</dd></div>
          <div><dt>Engine</dt><dd>{d.engine_kind}</dd></div>
          <div><dt>{en?'Configured Brain / Model':'Brain / Model terkonfigurasi'}</dt><dd>{d.brain_integration_id} · {d.model}</dd></div>
          <div><dt>{en?'Actual Brain / Model':'Brain / Model sebenarnya'}</dt><dd>{d.active_brain_integration_id?`${d.active_brain_integration_id} · ${d.active_model??''}`:(en?'No provider request completed':'Tidak ada permintaan provider yang selesai')}</dd></div>
          <div><dt>{en?'Fallback':'Fallback'}</dt><dd>{!d.fallback_enabled?(en?'Off':'Mati'):d.fallback_used?(en?'Used':'Dipakai'):(en?'Configured, not used':'Dikonfigurasi, tidak dipakai')} · {d.provider_failures} {en?'provider failure(s)':'kegagalan provider'}</dd></div>
          <div><dt>{en?'Occurred':'Terjadi'}</dt><dd>{when(d.occurred_at)}</dd></div>
          {#if d.retry_of}<div><dt>{en?'Retry of':'Percobaan ulang dari'}</dt><dd class="cv-mono">{d.retry_of}</dd></div>{/if}
        </dl></section>
      <section class="od-stack g8"><h3>{en?'Budget consumed':'Anggaran terpakai'}</h3>
        <dl class="ch-facts" data-recovery-budget>
          <div><dt>{en?'Provider requests':'Permintaan provider'}</dt><dd>{num(d.consumed.provider_requests)} / {num(d.limits.max_requests)}</dd></div>
          <div><dt>{en?'Tokens (in + out)':'Token (masuk + keluar)'}</dt><dd>{d.consumed.usage_basis==='unavailable'?(en?'Unavailable':'Tidak tersedia'):num(d.consumed.input_tokens+d.consumed.output_tokens)} / {num(d.limits.max_tokens)}</dd></div>
          <div><dt>{en?'Usage basis':'Dasar penggunaan'}</dt><dd>{d.consumed.usage_basis}</dd></div>
        </dl></section>
      {#if d.checkpoint_present}<section class="od-stack g8"><h3>Checkpoint</h3><p class="muted">{en?'A checkpoint is recorded for this run. It is not used: no runner can resume.':'Checkpoint tercatat untuk eksekusi ini. Tidak dipakai: tidak ada runner yang dapat melanjutkan.'}</p></section>{/if}
      <section class="od-stack g8"><h3>{en?'Events':'Peristiwa'}</h3>
        <ol class="cv-events" data-recovery-events>{#each d.events as e (e.sequence)}<li><span class="cv-ev-kind">{eventLabel(e.kind??"")}</span><small class="muted">{when(e.occurred_at)}</small></li>{/each}</ol></section>
      <section class="od-stack g8"><h3>{en?'Recovery':'Pemulihan'}</h3>
        <div class="od-row g8 cv-actions">
          <button type="button" class="btn quiet compact" data-action="cvOpenExecution" on:click={()=>openExecution(d!.id)}><Icon name="activity" size={15}/><span>{en?'Inspect execution':'Periksa eksekusi'}</span></button>
          <button type="button" class="btn quiet compact" data-action="cvOpenMember" on:click={()=>openMember(d!.crew_id)}><Icon name="user" size={15}/><span>{en?'Inspect Crew Member':'Periksa Crew Member'}</span></button>
          <button type="button" class="btn quiet compact" data-action="cvOpenLogs" on:click={()=>{closeDlg();navigate('logs');}}><Icon name="logs" size={15}/><span>{en?'Open Execution Logs':'Buka Log Eksekusi'}</span></button>
          {#if categoryOpensIntegration(d.category)}<button type="button" class="btn quiet compact" data-action="cvOpenIntegration" on:click={()=>{closeDlg();navigate('integrations');}}><Icon name="plug" size={15}/><span>{en?'Open Integration':'Buka Integrasi'}</span></button>{/if}
        </div>
        <div class="od-row g8 cv-actions">
          {#if d.review_state==='unacknowledged'}<button type="button" class="btn secondary compact" data-action="cvAck" disabled={busy} on:click={()=>void ack()}><Icon name="check" size={15}/><span>{en?'Acknowledge':'Akui'}</span></button>{/if}
          {#if d.review_state!=='resolved'}<button type="button" class="btn secondary compact" data-action="cvResolve" disabled={busy} on:click={()=>{mode=mode==='resolve'?'':'resolve';actionError='';}}><Icon name="circle-check" size={15}/><span>{en?'Resolve':'Selesaikan'}</span></button>{/if}
          {#if canRetry}<button type="button" class="btn primary compact" data-action="cvRetryOpen" disabled={busy} on:click={()=>{mode=mode==='retry'?'':'retry';actionError='';}}><Icon name="refresh-cw" size={15}/><span>{en?'Retry…':'Coba ulang…'}</span></button>{/if}
        </div>
        {#if d.review_state==='resolved'}<p class="muted" data-recovery-resolved>{en?'Resolved ':'Diselesaikan '}{when(d.resolved_at)} · {d.resolved_by}{#if d.resolution_reason} · “{d.resolution_reason}”{/if}</p>
        {:else if d.review_state==='acknowledged'}<p class="muted">{en?'Acknowledged ':'Diakui '}{when(d.acknowledged_at)} · {d.acknowledged_by}</p>{/if}
        {#if mode==='resolve'}
          <div class="od-stack g8 cv-form" data-recovery-resolve-form><label class="od-field field">{en?'Reason (optional)':'Alasan (opsional)'}<textarea rows="2" maxlength="500" id="cv-reason" bind:value={reason} disabled={busy}></textarea></label>
            <div class="od-row g8"><button type="button" class="btn primary compact" data-action="cvResolveConfirm" disabled={busy} on:click={()=>void resolve()}>{en?'Mark resolved':'Tandai selesai'}</button></div></div>
        {/if}
        {#if mode==='retry'}
          <div class="od-stack g8 cv-form" data-recovery-retry-form>
            <p class="muted">{en?'Retry starts a NEW execution linked to this one; the original stays failed. The task is not stored with executions, so enter it again. Everything is re-validated now (Crew, Engine, Brain, Model, project, limits).':'Coba ulang memulai eksekusi BARU yang terhubung ke ini; yang asli tetap gagal. Tugas tidak disimpan bersama eksekusi, jadi isi lagi. Semuanya divalidasi ulang sekarang (Crew, Engine, Brain, Model, proyek, batas).'}</p>
            <label class="od-field field">{en?'Task':'Tugas'}<textarea rows="3" maxlength="8000" id="cv-task" bind:value={task} disabled={busy}></textarea></label>
            <div class="cv-limits">
              <label class="od-field field">{en?'Max requests':'Maks permintaan'}<input type="number" min="1" max="1000" bind:value={lim.max_requests} disabled={busy}/></label>
              <label class="od-field field">{en?'Max tokens':'Maks token'}<input type="number" min="1" bind:value={lim.max_tokens} disabled={busy}/></label>
              <label class="od-field field">{en?'Max seconds':'Maks detik'}<input type="number" min="1" max="86400" bind:value={lim.max_duration_s} disabled={busy}/></label>
            </div>
            <label class="cv-check"><input type="checkbox" id="cv-confirm" bind:checked={confirm} disabled={busy}/><span>{en?'I confirm this retry may use the provider and may incur cost.':'Saya mengonfirmasi percobaan ulang ini dapat memakai provider dan dapat menimbulkan biaya.'}</span></label>
            <div class="od-row g8"><button type="button" class="btn primary compact" data-action="cvRetryConfirm" disabled={busy} on:click={()=>void retry()}>{en?'Start retry':'Mulai percobaan ulang'}</button></div>
          </div>
        {/if}
        {#if retryNote&&!canRetry}<p class="muted" data-recovery-retry-unavailable>{en?'Retry unavailable: ':'Coba ulang tidak tersedia: '}{retryNote}</p>{/if}
        <p class="muted" data-recovery-resume-unavailable>{en?'Resume unavailable: ':'Resume tidak tersedia: '}{resumeReason(d.resume.reason,en)}</p>
        {#if (d.retry_ids??[]).length}<p class="muted" data-recovery-retries>{en?'Retries: ':'Percobaan ulang: '}{#each d.retry_ids??[] as r (r)}<button type="button" class="btn quiet compact cv-mono" on:click={()=>openExecution(r)}>{r.slice(0,8)}</button>{/each}</p>{/if}
      </section>
    {/if}
  </div></div>
</dialog>
