<script lang="ts">
  // Run Crew (#186, slice 4): start a real execution for one Crew Member and follow it. Everything shown comes from the
  // persisted Crew Member and execution records; the dialog never overrides the saved Engine/Brain/Model/Skills.
  import {createEventDispatcher,onDestroy} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import CrewAvatar from './CrewAvatar.svelte';
  import Req from './Req.svelte';
  import {listProjects,type Project,type Integration,hasSessionToken} from './lib/api/auth';
  import {crewGrants,crewPolicy,crewProblem,fallbackText,reasonText,readinessLabel,readinessTone,startExecution,getExecution,executionEvents,cancelExecution,execMessage,outcomeText,execStateLabel,execTone,usageBasisLabel,EXEC_DEFAULTS,EXEC_ACTIVE,
    type CrewDetail,type CrewExecution,type CrewExecutionEvent,type CrewGrants,type CrewPolicy} from './lib/api/crew';
  export let en=true;
  export let locale:'en'|'id'='en';
  export let integrations:Integration[]=[];
  export let reauth:()=>void=()=>{};
  const dispatch=createEventDispatcher<{changed:void;reports:string}>();
  const intName=(id:string|null|undefined)=>{const i=integrations.find(x=>x.id===id);return i?(i.name||i.kind):(id?'—':'');};
  const when=(t?:number|null)=>t?new Intl.DateTimeFormat(locale,{dateStyle:'medium',timeStyle:'medium'}).format(t):'—';
  const dur=(ms:number)=>{const s=Math.max(0,Math.round(ms/1000));return s<60?`${s}s`:`${Math.floor(s/60)}m ${s%60}s`;};
  const num=(n?:number)=>new Intl.NumberFormat(locale).format(n??0);
  let confirm:ConfirmDialog;

  // ---------------- Run dialog ----------------
  let runDlg:HTMLDialogElement,member:CrewDetail|undefined,projects:Project[]=[],grants:CrewGrants|undefined,policy:CrewPolicy|undefined;
  let projectId='',task='',taskRef='',limits={...EXEC_DEFAULTS},err='',starting=false,key='';
  export async function openRun(m:CrewDetail){
    member=m;projectId='';task='';taskRef='';limits={...EXEC_DEFAULTS};err='';grants=undefined;policy=undefined;key=crypto.randomUUID();
    runDlg.showModal();
    try{projects=(await listProjects()).filter(p=>p.status!=='archived'&&!p.archived_at);}catch{projects=[];}
    try{[grants,policy]=await Promise.all([crewGrants(m.id),crewPolicy()]);}catch{grants=undefined;policy=undefined;}
  }
  $: ready=member?.readiness.state==='ready';
  $: tools=!grants||!policy?[]:policy.autonomy_enabled?[grants.recruit&&(en?'Recruit Crew Members':'Merekrut Crew Member'),grants.knowledge_write&&(en?'Write Knowledge':'Menulis Knowledge'),grants.skill_write&&(en?'Write Skills':'Menulis Skill'),grants.report&&(en?'Submit reports':'Mengirim laporan')].filter(Boolean) as string[]:[];
  async function submit(){
    if(!member||starting)return;
    err='';
    if(!hasSessionToken()){reauth();return;} // starting needs the owner's write session; looking does not
    if(!projectId){err=execMessage('PROJECT_NOT_FOUND',en);return;}
    if(!task.trim()||task.length>8000){err=execMessage('TASK_INVALID',en);return;}
    const m=member;
    const fb=m.fallback_enabled&&m.fallback.state==='ready'?`${intName(m.fallback_brain_integration_id)} · ${m.fallback_model}`:(en?'Off':'Mati');
    const ok=await confirm.ask({title:en?'Start a billable execution?':'Mulai eksekusi berbayar?',
      lines:[en?'This starts the Engine and sends requests to the configured Brain, which may consume provider tokens and incur cost. Crewbit cannot know the cost in advance (no reliable pricing source). The limits below are enforced; a request already sent is not refunded by cancelling.':'Ini menjalankan Engine dan mengirim permintaan ke Brain yang dikonfigurasi; token penyedia dapat terpakai dan menimbulkan biaya. Crewbit tidak dapat mengetahui biayanya sebelumnya (tidak ada sumber harga yang andal). Batas di bawah ditegakkan; permintaan yang sudah terkirim tidak dikembalikan saat dibatalkan.'],
      rows:[[en?'Crew Member':'Crew Member',m.name],['Engine',intName(m.engine_integration_id)],['Brain',intName(m.brain_integration_id)],['Model',m.brain_model??'—'],['Fallback',fb],
        [en?'Project':'Project',projects.find(p=>p.id===projectId)?.name??projectId],[en?'Limits':'Batas',`${limits.max_requests} ${en?'requests':'permintaan'} · ${num(limits.max_tokens)} tokens · ${limits.max_duration_s}s · ${limits.max_fallbacks} fallback`],
        [en?'External writes':'Penulisan eksternal',tools.length?tools.join(', '):(en?'None granted; autonomous tools are not offered':'Tidak ada; alat otonom tidak ditawarkan')]],
      confirm:en?'Start execution':'Mulai eksekusi'});
    if(!ok)return;
    starting=true;
    try{
      const e=await startExecution(m.id,{project_id:projectId,task:task.trim(),task_ref:taskRef.trim()||null,...limits},key);
      runDlg.close();dispatch('changed');await openExecution(e.id??'');
    }catch(x){const p=crewProblem(x);err=execMessage(p.code,en);if(p.status===401||p.status===403)reauth();}
    finally{starting=false;}
  }

  // ---------------- Execution detail ----------------
  let dlg:HTMLDialogElement,exec:CrewExecution|undefined,events:CrewExecutionEvent[]=[],loadErr='',cancelling=false,timer:ReturnType<typeof setTimeout>|undefined,tick=0,copied='',openId='';
  const MAX_EVENTS=120,MAX_SHOWN=20000;
  async function refresh(){
    const id=openId;if(!id)return;
    try{
      const [e,ev]=await Promise.all([getExecution(id),executionEvents(id)]);
      if(id!==openId)return;
      exec=e;events=ev.items.slice(-MAX_EVENTS);loadErr='';
    }catch(x){if(id===openId)loadErr=execMessage(crewProblem(x).code==='NETWORK'?'NETWORK':'REQUEST_FAILED',en);}
    schedule();
  }
  function schedule(){
    clearTimeout(timer);
    if(!openId)return;
    const active=!exec||EXEC_ACTIVE.includes(exec.state??'');
    if(!active&&!loadErr)return;
    tick=Math.min(tick+1,6);
    timer=setTimeout(()=>void refresh(),active&&!loadErr?1500:Math.min(1500*2**tick,15000));
  }
  export async function openExecution(id:string){
    openId=id;exec=undefined;events=[];loadErr='';cancelling=false;copied='';tick=0;
    if(!dlg.open)dlg.showModal();
    await refresh();
  }
  const closed=()=>{openId='';clearTimeout(timer);dispatch('changed');};
  onDestroy(()=>clearTimeout(timer));
  $: active=!!exec&&EXEC_ACTIVE.includes(exec.state??'');
  // Elapsed time of a running execution is derived from the recorded start; this only re-renders it once a second while the dialog shows an active run.
  let now=Date.now();
  const clock=setInterval(()=>{if(active)now=Date.now();},1000);
  onDestroy(()=>clearInterval(clock));
  $: elapsed=exec?.started_at?dur((exec.finished_at??now)-exec.started_at):'—';
  $: output=[...events].reverse().find(e=>e.kind==='engine_output');
  $: outText=(()=>{if(!output)return '';try{return String((JSON.parse(output.detail??'{}') as {excerpt?:string}).excerpt??'');}catch{return '';}})();
  $: outTrunc=(()=>{if(!output)return false;try{return !!(JSON.parse(output.detail??'{}') as {truncated?:boolean}).truncated;}catch{return false;}})();
  const detailText=(d:string)=>d.length>300?d.slice(0,300)+'…':d;
  async function cancel(){
    if(!exec||cancelling)return;
    const id=exec.id!;
    const ok=await confirm.ask({title:en?'Cancel this execution?':'Batalkan eksekusi ini?',danger:true,confirm:en?'Cancel execution':'Batalkan eksekusi',
      lines:[en?'The Engine process is stopped and its access is revoked. Usage already incurred stays recorded. Work already done is not undone.':'Proses Engine dihentikan dan aksesnya dicabut. Pemakaian yang sudah terjadi tetap tercatat. Pekerjaan yang sudah dilakukan tidak dibatalkan.']});
    if(!ok)return;
    cancelling=true;
    try{await cancelExecution(id);}catch(x){loadErr=execMessage(crewProblem(x).code==='NETWORK'?'NETWORK':'REQUEST_FAILED',en);}
    await refresh();cancelling=false;dispatch('changed');
  }
  async function copy(){
    try{await navigator.clipboard.writeText(outText);copied=en?'Copied':'Disalin';}catch{copied=en?'Copy failed':'Gagal menyalin';}
    setTimeout(()=>copied='',2500);
  }
</script>

<dialog class="wide full-mobile sk-dialog" bind:this={runDlg} aria-labelledby="run-title" data-crew-run>
  {#if member}
  <div class="dialog-head"><h2 id="run-title" class="cr-inspect-title"><CrewAvatar name={member.name} size={36}/><span>{en?'Run Crew':'Jalankan Crew'}: {member.name}</span></h2><DialogClose {en} disabled={starting}/></div>
  <form on:submit|preventDefault={submit} novalidate>
    <div class="dialog-body"><div class="od-stack g16">
      {#if err}<p role="alert" class="sk-error" data-run-error>{err}</p>{/if}
      <section class="od-stack g8" data-run-config>
        <p><span class={'pill '+readinessTone(member.readiness.state)} data-run-readiness>{readinessLabel(member.readiness.state,en)}</span> <small class="muted">{en?'This is the saved configuration. Change it with Edit, not here.':'Ini konfigurasi tersimpan. Ubah lewat Sunting, bukan di sini.'}</small></p>
        {#if !ready}<ul data-run-reasons>{#each member.readiness.reasons as r (r.code)}<li>{reasonText(r.code,en)}</li>{/each}</ul>{/if}
        <p>Engine (Runtime): {intName(member.engine_integration_id)||(en?'Not assigned':'Belum ditetapkan')}</p>
        <p>Brain (AI Provider): {intName(member.brain_integration_id)||(en?'Not configured':'Belum dikonfigurasi')}</p>
        <p>Model (Model Provider): {member.brain_model??'—'}</p>
        <p>Fallback: {member.fallback.state==='off'?(en?'Off':'Mati'):member.fallback.state==='ready'?intName(member.fallback_brain_integration_id)+' · '+(member.fallback_model??'—'):(fallbackText(member.fallback.code,en)||(en?'Unavailable':'Tidak tersedia'))}</p>
        <p>Skills: {member.skills.filter(s=>s.enabled).map(s=>s.name).join(', ')||(en?'None assigned':'Tidak ada')}</p>
        <p>{en?'Tools':'Alat'}: {tools.length?tools.join(', '):(en?'No autonomous tools (off by owner policy or not granted to this Crew Member)':'Tanpa alat otonom (mati oleh kebijakan pemilik atau tidak diberikan ke Crew Member ini)')}</p>
        <p>Knowledge: {en?'read-only search of the selected Project’s Knowledge':'pencarian baca-saja pada Knowledge Project yang dipilih'}</p>
      </section>
      <label class="od-field field"><span>Project<Req {en}/></span>
        <select id="run-project" bind:value={projectId} disabled={starting} aria-required="true"><option value="">{en?'Choose a Project':'Pilih Project'}</option>{#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>
        {#if !projects.length}<small class="cr-hint">{en?'No Project exists yet. Create one first; none is created for you.':'Belum ada Project. Buat dulu; tidak ada yang dibuat otomatis.'}</small>{/if}</label>
      <label class="od-field field"><span>{en?'Task instructions':'Instruksi tugas'}<Req {en}/></span><textarea id="run-task" rows="5" maxlength="8000" bind:value={task} disabled={starting} aria-required="true"></textarea></label>
      <label class="od-field field">{en?'Task reference (optional)':'Referensi tugas (opsional)'}<input id="run-ref" maxlength="200" bind:value={taskRef} disabled={starting}/></label>
      <details class="od-stack g8"><summary>{en?'Execution limits':'Batas eksekusi'}</summary>
        <div class="od-stack g8">
          <label class="od-field field">{en?'Duration (seconds)':'Durasi (detik)'}<input id="run-dur" type="number" min="1" max="86400" bind:value={limits.max_duration_s} disabled={starting}/></label>
          <label class="od-field field">{en?'Provider requests':'Permintaan penyedia'}<input id="run-req" type="number" min="1" max="1000" bind:value={limits.max_requests} disabled={starting}/></label>
          <label class="od-field field">Tokens<input id="run-tok" type="number" min="1" max="100000000" bind:value={limits.max_tokens} disabled={starting}/></label>
          <label class="od-field field">{en?'Fallbacks allowed':'Fallback diizinkan'}<input id="run-fb" type="number" min="0" max="3" bind:value={limits.max_fallbacks} disabled={starting}/></label>
        </div></details>
    </div></div>
    <div class="dialog-foot"><button type="button" class="btn quiet" disabled={starting} on:click={()=>runDlg.close()}>{en?'Cancel':'Batal'}</button>
      <button class="btn primary" data-action="runStart" disabled={starting||!ready}><Icon name="play"/><span>{starting?(en?'Starting…':'Memulai…'):(en?'Review and start':'Tinjau dan mulai')}</span></button></div>
  </form>
  {/if}
</dialog>

<dialog class="wide full-mobile sk-dialog" bind:this={dlg} aria-labelledby="exec-title" on:close={closed} data-crew-exec>
  <div class="dialog-head"><h2 id="exec-title" class="cr-inspect-title">{#if exec}<CrewAvatar name={exec.crew_name??''} size={36}/><span>{exec.crew_name}</span>{:else}<span>{en?'Execution':'Eksekusi'}</span>{/if}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g16">
    {#if loadErr}<p role="alert" class="sk-error" data-exec-error>{loadErr} {#if active}<small>{en?'Retrying…':'Mencoba lagi…'}</small>{/if}</p>{/if}
    {#if !exec}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else}
      <section class="od-stack g8" data-exec-summary>
        <p><span class={'pill '+execTone(exec.state??'')} data-exec-state>{execStateLabel(exec.state??'',en)}</span>
          {#if cancelling&&active}<small class="muted">{en?'Cancelling… waiting for the backend to confirm.':'Membatalkan… menunggu konfirmasi backend.'}</small>{/if}</p>
        {#if exec.outcome_code}<p data-exec-outcome>{outcomeText(exec.outcome_code,en)}</p>{/if}
        <p class="muted small">ID: <code>{exec.id}</code></p>
        <p>{en?'Created':'Dibuat'}: {when(exec.created_at)}</p>
        <p>{en?'Started':'Mulai'}: {when(exec.started_at)}</p>
        <p>{en?'Finished':'Selesai'}: {when(exec.finished_at)}</p>
        <p>{en?'Elapsed':'Durasi'}: <span data-exec-elapsed>{elapsed}</span></p>
        <p>Project: {exec.project_id}{#if exec.task_ref} · {exec.task_ref}{/if}</p>
      </section>
      <section class="od-stack g8"><h3>{en?'Configured':'Dikonfigurasi'}</h3>
        <p>Engine: {exec.engine_kind} · {intName(exec.engine_integration_id)}</p>
        <p>Brain: {intName(exec.brain_integration_id)} · {exec.model}</p>
        <p>Fallback: {exec.fallback_enabled?intName(exec.fallback_brain_integration_id)+' · '+(exec.fallback_model??'—'):(en?'Off':'Mati')}</p></section>
      <section class="od-stack g8"><h3>{en?'Actually used':'Yang sebenarnya dipakai'}</h3>
        <p data-exec-actual>{#if exec.active_brain_integration_id}{intName(exec.active_brain_integration_id)} · {exec.active_model}{:else}{en?'No provider request has been made yet.':'Belum ada permintaan ke penyedia.'}{/if}</p>
        <p data-exec-fallback>{exec.fallback_used?(en?'The configured fallback was used.':'Fallback yang dikonfigurasi dipakai.'):(en?'The fallback was not used.':'Fallback tidak dipakai.')}</p></section>
      <section class="od-stack g8"><h3>{en?'Usage':'Pemakaian'} <small class="muted">({usageBasisLabel(exec.usage_basis,en)})</small></h3>
        <p data-exec-usage>{#if exec.usage_basis==='unavailable'}{en?'Token usage is unavailable for this execution.':'Pemakaian token tidak tersedia untuk eksekusi ini.'}{:else}{num(exec.input_tokens)} {en?'input':'masuk'} · {num(exec.output_tokens)} {en?'output':'keluar'} · {num(exec.provider_requests)} {en?'requests':'permintaan'}{/if}</p>
        <p class="muted small">{en?'Cost is not shown: there is no reliable pricing source, and unknown cost is never shown as zero.':'Biaya tidak ditampilkan: tidak ada sumber harga yang andal, dan biaya yang tidak diketahui tidak pernah ditampilkan sebagai nol.'}</p>
        <p class="muted small">{en?'Limits':'Batas'}: {exec.max_requests} · {num(exec.max_tokens)} tokens · {exec.max_duration_s}s · {exec.side_effects==='possible'?(en?'side effects possible':'efek samping mungkin'):(en?'no side effects recorded':'tidak ada efek samping tercatat')}</p></section>
      {#if exec.task_ref}{#key (exec.id??'')+(exec.state??'')}{#await import('./ExecTask.svelte') then {default:ExecTask}}<ExecTask executionId={exec.id??''} taskId={exec.task_ref} {en} {locale} openExecution={id=>void openExecution(id)}/>{/await}{/key}{/if}
      <section class="od-stack g8"><h3>{en?'Output':'Keluaran'}</h3>
        {#if outText}
          <pre class="cr-output" data-exec-output role="region" aria-label={en?'Execution output':'Keluaran eksekusi'}>{outText.length>MAX_SHOWN?outText.slice(0,MAX_SHOWN):outText}</pre>
          {#if outText.length>MAX_SHOWN||outTrunc}<small class="muted">{en?'Output was shortened for display and storage.':'Keluaran dipersingkat untuk tampilan dan penyimpanan.'}</small>{/if}
          <div><button type="button" class="btn secondary compact" data-action="execCopy" on:click={()=>void copy()}><Icon name="copy" size={15}/><span>{copied||(en?'Copy output':'Salin keluaran')}</span></button></div>
        {:else}<p class="muted" data-exec-nooutput>{active?(en?'The Engine has not returned output yet. Output is shown when the Engine finishes; it is not streamed.':'Engine belum mengembalikan keluaran. Keluaran tampil setelah Engine selesai; tidak di-stream.'):(en?'No output was recorded.':'Tidak ada keluaran tercatat.')}</p>{/if}
      </section>
      <details class="od-stack g8"><summary>{en?'Technical diagnostics':'Diagnostik teknis'} ({events.length})</summary>
        <ol class="cr-events" data-exec-events>{#each events as ev (ev.sequence)}<li><code>{ev.kind}</code> <small class="muted">{when(ev.occurred_at)}</small>{#if ev.kind!=='engine_output'}<small class="cr-ev-detail">{detailText(ev.detail??'')}</small>{/if}</li>{/each}</ol></details>
    {/if}
  </div></div>
  <div class="dialog-foot"><button type="button" class="btn quiet" on:click={()=>dlg.close()}>{en?'Close':'Tutup'}</button>
    {#if exec&&!active}<button type="button" class="btn secondary" data-action="execReports" on:click={()=>{const id=exec?.id??'';dlg.close();dispatch('reports',id);}}>{en?'View reports':'Lihat laporan'}</button>{/if}
    {#if active}<button type="button" class="btn secondary danger" data-action="execCancel" disabled={cancelling} on:click={()=>void cancel()}>{cancelling?(en?'Cancelling…':'Membatalkan…'):(en?'Cancel execution':'Batalkan eksekusi')}</button>{/if}</div>
</dialog>
<ConfirmDialog {en} bind:this={confirm}/>
