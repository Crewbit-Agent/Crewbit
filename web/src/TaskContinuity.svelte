<script lang="ts">
  // Task Continuity panel (#207 Slice 3c). Loaded lazily by Kanban Task detail and Crew detail. Every value comes from the
  // persisted Slice 3b backend model; it never starts an Execution by being opened and never changes protected configuration.
  import {createEventDispatcher,onDestroy,onMount} from 'svelte';
  import './task-continuity.css';
  import Icon from './Icon.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import {AuthApiError,apiRequest,hasSessionToken,listIntegrations} from './lib/api/auth';
  import {getCrew,crewProblem} from './lib/api/crew';
  import {emptyProgress,getProgress,getContinuity,getBudget,getCheckpoint,listRevisions,getRevision,verifySteps,reviewTask,continueTask,
    verificationOf,verificationLabel,verificationTone,verificationHelp,percentText,contLabel,contTone,codeText,isRepoCode,remaining,budgetExact,treeSummary,
    type Progress,type Inspect,type Continuity,type Budget,type RevisionRow,type Revision,type Step} from './lib/api/taskContinuity';
  export let taskId:string;
  export let projectName='';
  export let taskTitle='';
  export let en=true;
  export let locale:'en'|'id'='en';
  export let reauth:()=>void=()=>{};
  const dispatch=createEventDispatcher<{changed:void;continued:string;openExecution:string}>();
  const when=(t?:number|null)=>t?new Intl.DateTimeFormat(locale,{dateStyle:'medium',timeStyle:'short'}).format(t):'—';
  const num=(n:number)=>new Intl.NumberFormat(locale).format(n);
  let confirm:ConfirmDialog;
  let progress:Progress|undefined,inspect:Inspect|undefined,cont:Continuity|undefined,budget:Budget|undefined;
  let starting=false,fresh=false,state:'loading'|'ready'|'error'='loading',note='',noteTone='',busy=false,seq=0,timer:ReturnType<typeof setTimeout>|undefined,dead=false;
  const say=(m:string,tone='')=>{note=m;noteTone=tone;};
  const fail=(x:unknown)=>{
    if(x instanceof AuthApiError&&(x.status===401||x.status===403)){reauth();return en?'Sign in again to continue.':'Masuk kembali untuk melanjutkan.';}
    const c=crewProblem(x).code;return codeText(c,en)||c;
  };
  async function load(quiet=false){
    const mine=++seq;clearTimeout(timer);
    if(!quiet)state='loading';
    try{
      const [p,c,b]=await Promise.all([getProgress(taskId),getContinuity(taskId),getBudget(taskId)]);
      if(mine!==seq||dead)return;
      fresh=!p.progress;progress=p.progress??emptyProgress(taskId);inspect=p.evidence??undefined;cont=c;budget=b;state='ready';syncBudget();
    }catch(x){if(mine===seq&&!dead){if(!quiet||!progress)state='error';say(fail(x),'danger');}}
    // Poll only while an Execution holds the Task, and stop as soon as it does not.
    if(!dead&&cont?.manual.code==='TASK_CLAIMED')timer=setTimeout(()=>void load(true),4000);
  }
  onMount(()=>void load());
  onDestroy(()=>{dead=true;clearTimeout(timer);});

  $: steps=progress?.steps??[];
  $: live=steps.filter(s=>s.state!=='invalidated');
  $: done=live.filter(s=>s.state==='verified');
  $: reported=live.filter(s=>s.state==='claimed');
  $: remainingSteps=live.filter(s=>s.state==='pending'||s.state==='stale');
  $: manual=cont?.manual;
  $: code=manual?.code??null;
  $: exhausted=!!budget?.next_execution_would_exceed||progress?.end_reason==='TASK_BUDGET_EXHAUSTED';
  $: needsOwner=!!progress&&['review_required','recovery_required','blocked','awaiting_verification'].includes(progress.continuation);
  $: tree=progress?.repo?.worktree;
  $: repoCode=isRepoCode(code)?code:isRepoCode(progress?.end_reason)?progress?.end_reason??null:null;
  $: stoppedWhy=progress?.end_reason?(codeText(progress.end_reason,en)||progress.end_reason):'';
  const stepIcon=(s:Step)=>({verified:'shield-check',claimed:'hourglass',pending:'circle-dashed',stale:'triangle-alert',invalidated:'circle-x'} as Record<string,string>)[s.state]??'circle-dashed';

  function writable(){if(hasSessionToken())return true;say(en?'Sign in again to make changes.':'Masuk kembali untuk membuat perubahan.','danger');reauth();return false;}
  async function verify(s:Step){
    if(!progress||!writable())return;
    const ok=await confirm.ask({title:en?'Confirm this step?':'Konfirmasi langkah ini?',
      lines:[en?'You are confirming, as the owner, that this step is actually done. The Crew Member cannot do this for itself.':'Anda mengonfirmasi, sebagai pemilik, bahwa langkah ini benar-benar selesai. Crew Member tidak dapat melakukannya sendiri.'],
      rows:[[en?'Step':'Langkah',s.title]],confirm:en?'Confirm step':'Konfirmasi langkah'});
    if(!ok)return;
    busy=true;
    try{await verifySteps(taskId,[s.id],progress.revision);say(en?'Step confirmed.':'Langkah dikonfirmasi.');dispatch('changed');await load(true);}
    catch(x){say(fail(x),'danger');await load(true);}finally{busy=false;}
  }
  async function review(decision:'continuable'|'blocked',acceptRepo:boolean){
    if(!progress||!writable())return;
    const ok=await confirm.ask({title:decision==='continuable'?(en?'Accept and allow continuation?':'Setujui dan izinkan kelanjutan?'):(en?'Keep this Task blocked?':'Biarkan Task ini terblokir?'),
      lines:[decision==='continuable'
        ?(en?'Crewbit will treat the current files and repository as the new baseline. It never resets, cleans, stashes or checks anything out, and nothing starts until you press Continue Task or the next eligible Heartbeat.':'Crewbit akan memperlakukan file dan repositori saat ini sebagai baseline baru. Crewbit tidak pernah reset, clean, stash, atau checkout, dan tidak ada yang berjalan sampai Anda menekan Continue Task atau Heartbeat berikutnya yang memenuhi syarat.')
        :(en?'The Task stays blocked until you review it again.':'Task tetap terblokir sampai Anda meninjaunya lagi.')],
      confirm:decision==='continuable'?(en?'Accept':'Setujui'):(en?'Keep blocked':'Tetap blokir')});
    if(!ok)return;
    busy=true;
    try{await reviewTask(taskId,decision,progress.revision,acceptRepo||undefined);say(en?'Review saved.':'Tinjauan disimpan.');dispatch('changed');await load(true);}
    catch(x){say(fail(x),'danger');await load(true);}finally{busy=false;}
  }

  // ---- Continue Task ----
  const lim=(l:{executions:number;requests:number;tokens:number;duration_s:number;fallbacks:number})=>`${l.executions} ${en?'executions':'eksekusi'} · ${num(l.requests)} ${en?'requests':'permintaan'} · ${num(l.tokens)} tokens · ${Math.round(l.duration_s/60)} ${en?'min':'mnt'} · ${l.fallbacks} fallback`;
  async function startContinue(){
    if(starting||!progress||!manual?.eligible||!manual.assignee||!budget||!writable())return;
    // `starting` guards against a double press without disabling the button: a disabled button cannot get focus back when the dialog closes.
    starting=true;say('');
    let crewLine:[string,string][];
    try{
      const [crew,ints]=await Promise.all([getCrew(manual.assignee),listIntegrations().catch(()=>({items:[]}))]);
      const nm=(i?:string|null)=>{const x=(ints as {items:{id:string;name?:string;kind:string}[]}).items?.find(v=>v.id===i);return x?(x.name||x.kind):(i?'—':'—');};
      crewLine=[[en?'Assigned Crew Member':'Crew Member penerima',crew.name],['Engine',nm(crew.engine_integration_id)],['Brain',nm(crew.brain_integration_id)],[en?'Model':'Model',crew.brain_model??'—']];
    }catch(x){say(fail(x),'danger');starting=false;return;}
    const r=remaining(budget),left={executions:0,requests:0,tokens:0,...Object.fromEntries(r.map(v=>[v.key,v.left]))} as Record<'executions'|'requests'|'tokens',number>;
    const ok=await confirm.ask({title:en?'Continue this Task?':'Lanjutkan Task ini?',
      lines:[en?'This starts a NEW Execution that continues the same Task from its saved progress and last checkpoint. It is not Resume (Engine sessions are not resumed) and not Retry (Recovery). It may consume provider tokens; Crewbit cannot know the cost.':'Ini memulai Eksekusi BARU yang melanjutkan Task yang sama dari progres tersimpan dan checkpoint terakhir. Ini bukan Resume (sesi Engine tidak dilanjutkan) dan bukan Retry (Recovery). Eksekusi dapat memakai token provider; Crewbit tidak dapat mengetahui biayanya.',
        ...(budgetExact(budget)?[]:[en?'Some earlier usage is unmeasured and counts at its full limit, so the remaining budget below is a conservative estimate.':'Sebagian pemakaian sebelumnya tidak terukur dan dihitung sebesar batasnya, sehingga sisa anggaran di bawah adalah perkiraan konservatif.'])],
      rows:[[en?'Task':'Task',taskTitle||taskId],[en?'Project':'Proyek',projectName||'—'],...crewLine,
        [en?'Last checkpoint':'Checkpoint terakhir',`r${progress.checkpoint_revision} · ${when(progress.updated_at)}`],
        [en?'Remaining work':'Pekerjaan tersisa',remainingSteps.length?remainingSteps.map(s=>s.title).slice(0,5).join('; ')+(remainingSteps.length>5?` (+${remainingSteps.length-5})`:''):(en?'Not defined yet':'Belum ditentukan')],
        [en?'Remaining Task budget':'Sisa anggaran Task',`${left.executions} ${en?'executions':'eksekusi'} · ${num(left.requests)} ${en?'requests':'permintaan'} · ${num(left.tokens)} tokens`],
        [en?'Per-execution limits':'Batas per eksekusi',en?'The assigned Crew Member’s authorization (not changed here)':'Otorisasi Crew Member penerima (tidak diubah di sini)'],
        [en?'Known blockers':'Hambatan diketahui',progress.blockers.length?progress.blockers.join('; '):(en?'None recorded':'Tidak ada tercatat')],
        [en?'Repository':'Repositori',tree?treeSummary(tree,en):(en?'No working tree recorded':'Belum ada working tree tercatat')],
        [en?'Cost':'Biaya',en?'Not tracked (no reliable pricing); never assumed zero':'Tidak dilacak (tidak ada harga andal); tidak pernah dianggap nol']],
      confirm:en?'Continue Task':'Lanjutkan Task'});
    if(!ok){starting=false;return;}
    busy=true;
    try{
      const r2=await continueTask(taskId,{crew_id:manual.assignee,expected_revision:progress.revision});
      say(en?'A new Execution started from the saved checkpoint.':'Eksekusi baru dimulai dari checkpoint tersimpan.','success');
      dispatch('changed');dispatch('continued',r2.execution_id);await load(true);
    }catch(x){const c=crewProblem(x).code;say(codeText(c,en)||fail(x),'danger');await load(true);}
    finally{busy=false;starting=false;}
  }

  // ---- checkpoint + immutable revisions (lazy, bounded) ----
  let cp:Awaited<ReturnType<typeof getCheckpoint>>['checkpoint']|undefined,cpState:''|'loading'|'error'='';
  async function openCheckpoint(ev:Event){
    if(!(ev.currentTarget as HTMLDetailsElement).open||cp)return;
    cpState='loading';
    try{cp=(await getCheckpoint(taskId)).checkpoint;cpState='';}catch{cpState='error';}
  }
  let revs:RevisionRow[]=[],revNext:number|null|undefined,revState:''|'loading'|'error'='',picked:Revision|undefined,pickState:''|'loading'|'error'='';
  async function loadRevs(more:boolean){
    revState='loading';
    try{const r=await listRevisions(taskId,{limit:10,before:more?revNext??undefined:undefined});revs=more?[...revs,...r.items]:r.items;revNext=r.next_before;revState='';}
    catch{revState='error';}
  }
  async function openRevs(ev:Event){if((ev.currentTarget as HTMLDetailsElement).open&&!revs.length&&!revState)await loadRevs(false);}
  async function pick(r:number){
    pickState='loading';
    try{picked=(await getRevision(taskId,r)).revision;pickState='';}catch{pickState='error';}
  }
  const boundary=(b:string)=>({execution_end:en?'Execution ended':'Eksekusi berakhir',verification:en?'Verification':'Verifikasi',handoff:en?'Repository handoff':'Serah terima repositori',owner:en?'Owner review':'Tinjauan pemilik',report:en?'Progress report':'Laporan progres'} as Record<string,string>)[b]??b;

  // ---- owner budget decision (existing owner-authorized service) ----
  let bf={max_executions:0,max_requests:0,max_tokens:0,max_duration_s:0,max_fallbacks:0};
  // The form mirrors the saved limits until the owner edits it; a reload never overwrites what they are typing.
  let editing=false;
  function syncBudget(){if(editing||!budget)return;const l=budget.budget.limits;bf={max_executions:l.executions,max_requests:l.requests,max_tokens:l.tokens,max_duration_s:l.duration_s,max_fallbacks:l.fallbacks};}
  async function saveBudget(){
    if(!budget||!writable())return;
    const ok=await confirm.ask({title:en?'Change the Task budget?':'Ubah anggaran Task?',
      lines:[en?'This is an owner decision recorded in the audit log. Crew Members and the Heartbeat can never raise it.':'Ini adalah keputusan pemilik yang dicatat dalam audit. Crew Member dan Heartbeat tidak pernah dapat menaikkannya.'],
      rows:[[en?'New limits':'Batas baru',lim({executions:bf.max_executions,requests:bf.max_requests,tokens:bf.max_tokens,duration_s:bf.max_duration_s,fallbacks:bf.max_fallbacks})]],confirm:en?'Save budget':'Simpan anggaran'});
    if(!ok)return;
    busy=true;
    try{await apiRequest(`/api/v1/crew-scheduler/tasks/${encodeURIComponent(taskId)}/budget`,{method:'PUT',body:JSON.stringify({...bf,row_version:budget.budget.row_version})});
      say(en?'Budget saved.':'Anggaran disimpan.','success');editing=false;dispatch('changed');await load(true);}
    catch(x){say(fail(x),'danger');}finally{busy=false;}
  }
  const budgetKey=(k:string)=>({executions:en?'Executions':'Eksekusi',requests:en?'Provider requests':'Permintaan provider',tokens:'Tokens',duration_s:en?'Duration (s)':'Durasi (dtk)',fallbacks:'Fallback'} as Record<string,string>)[k]??k;
</script>

<section class="tc" data-task-continuity={taskId} aria-busy={state==='loading'}>
  {#if state==='loading'}<p role="status">{en?'Loading Task progress…':'Memuat progres Task…'}</p>
  {:else if state==='error'||!progress}<div class="notice danger od-row-top" role="alert"><Icon name="triangle-alert" size={18}/><div class="od-fill">{note||(en?'Task progress is unavailable.':'Progres Task tidak tersedia.')}</div></div>
    <button type="button" class="btn secondary" on:click={()=>void load()}>{en?'Try again':'Coba lagi'}</button>
  {:else}
    {#if note}<p class={'notice od-row-top '+(noteTone||'neutral')} role="status" data-tc-note><Icon name={noteTone==='danger'?'triangle-alert':'info'} size={18}/><span class="od-fill">{note}</span></p>{/if}

    <div class="tc-head" data-tc-summary>
      <div class="od-row wrap g8"><span class={'pill '+contTone(progress.continuation)} data-tc-continuation={progress.continuation}><i class="dot"></i>{contLabel(progress.continuation,en)}</span>
        {#if cont?.manual.code==='TASK_CLAIMED'}<span class="pill info"><Icon name="activity" size={13}/>{en?'Execution running':'Eksekusi berjalan'}</span>{/if}
        <small class="muted">{en?'Updated':'Diperbarui'} {when(progress.updated_at)}</small></div>
      {#if progress.percent!==null&&progress.counts.total}
        <progress class="tc-meter" max={progress.counts.total} value={progress.counts.verified} aria-label={en?'Verified steps':'Langkah terverifikasi'}></progress>
      {/if}
      <p data-tc-percent><b>{percentText(progress,en)}</b>{#if reported.length} <small class="muted">· {reported.length} {en?'reported by the Crew Member, not yet verified':'dilaporkan Crew Member, belum diverifikasi'}</small>{/if}</p>
      {#if fresh}<small class="muted" data-tc-fresh>{en?'No work has been recorded for this Task yet. Nothing starts until you continue it or an eligible Heartbeat picks it up.':'Belum ada pekerjaan tercatat untuk Task ini. Tidak ada yang berjalan sampai Anda melanjutkannya atau Heartbeat yang memenuhi syarat mengambilnya.'}</small>{/if}
      {#if progress.percent===null&&!fresh}<small class="muted">{en?'No steps are defined yet, so no percentage is shown.':'Belum ada langkah yang ditentukan, sehingga persentase tidak ditampilkan.'}</small>{/if}
      {#if stoppedWhy&&!fresh}<p data-tc-stopped><b>{en?'Why it stopped':'Mengapa berhenti'}:</b> {stoppedWhy}</p>{/if}
      {#if !fresh}<p data-tc-next><b>{en?'Next action':'Tindakan berikutnya'}:</b> {progress.next_action??(en?'Not recorded':'Tidak tercatat')}</p>{/if}
      {#if needsOwner}<p class="notice warning od-row-top" data-tc-owner><Icon name="eye" size={18}/><span class="od-fill">{en?'Owner action is needed before this Task can move on.':'Diperlukan tindakan pemilik sebelum Task ini dapat berlanjut.'}</span></p>{/if}
    </div>

    {#await import('./TaskRecruitment.svelte') then {default:TaskRecruitment}}<TaskRecruitment {taskId} {en} {locale} refreshKey={progress.revision+':'+(code??'')}/>{/await}
    {#await import('./TaskReports.svelte') then {default:TaskReports}}<TaskReports {taskId} {en} {locale}/>{/await}

    <div class="tc-actions">
      <button type="button" class="btn primary" data-action="continueTask" disabled={busy||!manual?.eligible} aria-describedby="tc-why" on:click={()=>void startContinue()}><Icon name="play"/><span>{en?'Continue Task':'Lanjutkan Task'}</span></button>
      {#if progress.continuation==='review_required'||progress.continuation==='blocked'||progress.continuation==='recovery_required'}
        <button type="button" class="btn secondary" data-action="reviewAccept" disabled={busy||(progress.continuation==='recovery_required')} on:click={()=>void review('continuable',!!repoCode)}><Icon name="shield-check"/><span>{repoCode?(en?'Accept current repository and allow':'Setujui repositori saat ini dan izinkan'):(en?'Reviewed, allow continuation':'Sudah ditinjau, izinkan kelanjutan')}</span></button>
      {/if}
    </div>
    <p id="tc-why" class="muted small" data-tc-eligibility>{manual?.eligible?(en?'Eligible: it starts a new Execution only when you confirm.':'Memenuhi syarat: Eksekusi baru hanya dimulai setelah Anda konfirmasi.'):codeText(code,en)||(en?'Not available right now.':'Tidak tersedia saat ini.')}
      {#if progress.continuation==='recovery_required'} <a href="#/crew/recovery">{en?'Open Recovery':'Buka Recovery'}</a>{/if}</p>
    {#if cont&&!cont.automatic.eligible&&manual?.eligible}<small class="muted" data-tc-auto>{en?'Automatic Heartbeat:':'Heartbeat otomatis:'} {codeText(cont.automatic.code,en)}</small>{/if}

    <section class="od-stack g8" data-tc-steps><h3>{en?'Steps':'Langkah'}</h3>
      {#if !steps.length}<p class="muted">{en?'The Crew Member has not reported any steps yet.':'Crew Member belum melaporkan langkah apa pun.'}</p>
      {:else}<ul class="tc-steps">{#each steps as s (s.id)}{@const v=verificationOf(s)}
        <li class="tc-step" data-step={s.id} data-verification={v}>
          <span class="tc-title od-row-top g8"><Icon name={stepIcon(s)} size={16}/><span>{s.title}</span></span>
          <span class={'pill '+verificationTone(v)} title={verificationHelp(v,en)}>{verificationLabel(v,en)}</span>
          <small>{verificationHelp(v,en)}{#if s.state==='claimed'||s.state==='stale'} <button type="button" class="btn quiet compact" disabled={busy} on:click={()=>void verify(s)}>{en?'Confirm as owner':'Konfirmasi sebagai pemilik'}</button>{/if}</small>
        </li>{/each}</ul>
        <small class="muted">{done.length} {en?'verified':'terverifikasi'} · {reported.length} {en?'reported':'dilaporkan'} · {remainingSteps.length} {en?'remaining':'tersisa'}{#if progress.counts.total!==live.length||steps.length!==live.length} · {steps.length-live.length} {en?'no longer count':'tidak dihitung'}{/if}</small>{/if}
    </section>

    {#if progress.blockers.length}<section class="od-stack g8" data-tc-blockers><h3>{en?'Blockers':'Hambatan'}</h3><ul>{#each progress.blockers as b (b)}<li>{b}</li>{/each}</ul></section>{/if}
    {#if progress.decisions.length}<section class="od-stack g8"><h3>{en?'Decisions':'Keputusan'}</h3><ul>{#each progress.decisions as d (d)}<li>{d}</li>{/each}</ul></section>{/if}

    <section class="od-stack g8" data-tc-artifacts><h3>{en?'Deliverables':'Hasil kerja'}</h3>
      {#if progress.artifacts.length}<ul>{#each progress.artifacts as a (a.path)}{@const st=inspect?.artifacts.find(x=>x.path===a.path)?.state??'unverifiable'}
        <li class="od-row wrap g8"><span class="mono od-truncate">{a.path}</span><span class={'pill '+(st==='ok'?'success':st==='unverifiable'?'neutral':'danger')}>{st==='ok'?(en?'Backend-checked: unchanged':'Dicek backend: tidak berubah'):st==='unverifiable'?(en?'Unavailable':'Tidak tersedia'):st==='missing'?(en?'Missing':'Hilang'):(en?'Modified':'Berubah')}</span></li>{/each}</ul>
        <small class="muted">{en?'Only recorded files are checked by digest. Commits, test results and URLs a Crew Member mentions are shown as reported, never as verified.':'Hanya file tercatat yang dicek lewat digest. Commit, hasil pengujian, dan URL yang disebut Crew Member ditampilkan sebagai laporan, bukan terverifikasi.'}</small>
      {:else}<p class="muted">{en?'No file artifacts recorded.':'Belum ada artefak file tercatat.'}</p>{/if}
    </section>

    <section class="od-stack g8" data-tc-repo><h3>{en?'Repository continuity':'Kontinuitas repositori'}</h3>
      <dl class="tc-kv">
        <dt>{en?'Branch':'Branch'}</dt><dd>{tree?.branch??progress.repo.branch??'—'}{#if tree?.detached} · <b>{en?'detached HEAD':'detached HEAD'}</b>{/if}</dd>
        <dt>HEAD</dt><dd class="mono">{(tree?.commit??(progress.repo.last_commit as string|undefined)??'—').slice(0,12)}</dd>
        <dt>{en?'Working tree':'Working tree'}</dt><dd>{treeSummary(tree,en)}</dd>
        {#if inspect?.repository}<dt>{en?'Now':'Saat ini'}</dt><dd class="mono">{inspect.repository.branch??'—'} · {(inspect.repository.commit??'—').slice(0,12)}</dd>{/if}
      </dl>
      {#if tree&&tree.conflicts}<p class="notice danger od-row-top" role="alert"><Icon name="triangle-alert" size={18}/><span class="od-fill">{en?'Unresolved merge conflicts. Crewbit will not continue until you resolve them yourself.':'Ada konflik merge yang belum diselesaikan. Crewbit tidak akan melanjutkan sampai Anda menyelesaikannya sendiri.'}</span></p>{/if}
      {#if repoCode}<p class="notice warning od-row-top" role="status" data-tc-repo-warning={repoCode}><Icon name="eye" size={18}/><span class="od-fill">{codeText(repoCode,en)} {en?'Automatic continuation is unsafe, so the Task waits for your review. Crewbit never resets, cleans or overwrites your changes.':'Kelanjutan otomatis tidak aman, sehingga Task menunggu tinjauan Anda. Crewbit tidak pernah reset, clean, atau menimpa perubahan Anda.'}</span></p>{/if}
      <small class="muted">{en?'Counts only; file names and contents are not shown here.':'Hanya jumlah; nama dan isi file tidak ditampilkan di sini.'}</small>
    </section>

    {#if budget}<section class="od-stack g8" data-tc-budget><h3>{en?'Task budget':'Anggaran Task'}</h3>
      {#if exhausted}<p class="notice danger od-row-top" role="alert" data-tc-exhausted><Icon name="wallet" size={18}/><span class="od-fill">{codeText(budget.next_execution_would_exceed??'TASK_BUDGET_EXHAUSTED',en)} {en?'Progress is kept.':'Progres tetap tersimpan.'}</span></p>{/if}
      <small class="muted">{en?'Cumulative over every Execution of this Task. This is separate from the per-Execution limits, the Heartbeat period budget and any workspace budget.':'Kumulatif atas semua Eksekusi Task ini. Terpisah dari batas per Eksekusi, anggaran periode Heartbeat, dan anggaran workspace.'}</small>
      {#each remaining(budget) as r (r.key)}<div class="tc-usage"><span>{budgetKey(r.key)}</span><progress max={Math.max(r.limit,1)} value={Math.min(r.used,r.limit)} aria-label={budgetKey(r.key)}></progress><small class="num">{num(r.used)} / {num(r.limit)}</small></div>{/each}
      <dl class="tc-kv"><dt>{en?'Measured tokens':'Token terukur'}</dt><dd>{num(budget.usage.measured_input_tokens)} {en?'in':'masuk'} · {num(budget.usage.measured_output_tokens)} {en?'out':'keluar'}</dd>
        <dt>{en?'Unmeasured executions':'Eksekusi tak terukur'}</dt><dd>{budget.usage.unmeasured_executions}{#if budget.usage.unmeasured_executions} · {en?'counted at their full limits':'dihitung sebesar batasnya'}{/if}</dd>
        <dt>{en?'Reserved (running)':'Dicadangkan (berjalan)'}</dt><dd>{budget.usage.in_flight}</dd>
        <dt>{en?'Cost':'Biaya'}</dt><dd>{en?'Not tracked; never assumed zero':'Tidak dilacak; tidak pernah dianggap nol'}</dd>
        <dt>{en?'Limits set by':'Batas ditetapkan oleh'}</dt><dd>{budget.budget.explicit?(en?'You':'Anda')+' · '+when(budget.budget.updated_at):(en?'Default (no owner decision yet)':'Default (belum ada keputusan pemilik)')}</dd></dl>
      {#if !budgetExact(budget)}<small class="muted" data-tc-inexact>{en?'Remaining capacity is a conservative estimate because some usage is unmeasured or still running.':'Sisa kapasitas adalah perkiraan konservatif karena sebagian pemakaian tidak terukur atau masih berjalan.'}</small>{/if}
      <details><summary>{en?'Change budget (owner decision)':'Ubah anggaran (keputusan pemilik)'}</summary>
        <div class="tc-form">
          {#each [['max_executions',en?'Executions':'Eksekusi'],['max_requests',en?'Requests':'Permintaan'],['max_tokens','Tokens'],['max_duration_s',en?'Seconds':'Detik'],['max_fallbacks','Fallback']] as [k,l] (k)}
            <div class="od-field field"><label for={'tc-b-'+k}>{l}</label><input id={'tc-b-'+k} type="number" min="0" bind:value={bf[k as keyof typeof bf]} on:input={()=>editing=true} disabled={busy}/></div>{/each}
        </div>
        <button type="button" class="btn secondary" disabled={busy} on:click={()=>void saveBudget()}>{en?'Save budget':'Simpan anggaran'}</button>
      </details></section>{/if}

    <details data-tc-checkpoint on:toggle={openCheckpoint}><summary><b>{en?'Last valid checkpoint':'Checkpoint valid terakhir'}</b>&nbsp;<small class="muted">r{progress.checkpoint_revision}</small></summary>
      {#if cpState==='loading'}<p role="status">{en?'Loading…':'Memuat…'}</p>{:else if cpState==='error'}<p role="alert" class="muted">{en?'The checkpoint could not be loaded.':'Checkpoint tidak dapat dimuat.'}</p>
      {:else if cp}<dl class="tc-kv"><dt>{en?'Revision':'Revisi'}</dt><dd>r{cp.revision} · {boundary(cp.boundary)} · {cp.actor}</dd><dt>{en?'Recorded':'Dicatat'}</dt><dd>{when(cp.at)}</dd>
        <dt>{en?'Last completed':'Selesai terakhir'}</dt><dd>{steps.find(s=>s.id===cp?.snapshot.last_completed_step)?.title??cp.snapshot.last_completed_step??'—'}</dd>
        <dt>{en?'Next action':'Tindakan berikutnya'}</dt><dd>{cp.snapshot.next_action??'—'}</dd>
        <dt>{en?'Steps':'Langkah'}</dt><dd>{cp.snapshot.steps?.length??0}</dd>
        <dt>{en?'Native Engine checkpoint':'Checkpoint Engine native'}</dt><dd>{en?'None (Crewbit progress checkpoint only)':'Tidak ada (hanya checkpoint progres Crewbit)'}</dd></dl>
        {#if progress.last_execution_id}<button type="button" class="btn quiet compact" on:click={()=>dispatch('openExecution',progress?.last_execution_id??'')}>{en?'Open related Execution':'Buka Eksekusi terkait'}</button>{/if}
      {:else}<p class="muted">{en?'No checkpoint has been written yet.':'Belum ada checkpoint yang ditulis.'}</p>{/if}
    </details>

    <details data-tc-revisions on:toggle={openRevs}><summary><b>{en?'Revision history':'Riwayat revisi'}</b>&nbsp;<small class="muted">{en?'immutable':'tak dapat diubah'}</small></summary>
      {#if revs.length}<ul class="tc-rev">{#each revs as r (r.revision)}<li><button type="button" class="menu-item" data-revision={r.revision} on:click={()=>void pick(r.revision)}><span class="od-fill"><b>r{r.revision}</b> · {boundary(r.boundary)} · {r.actor}<br/><small class="muted">{when(r.at)} · {r.steps} {en?'steps':'langkah'} · {contLabel(r.continuation,en)}</small></span></button></li>{/each}</ul>
        {#if revNext}<button type="button" class="btn quiet compact" disabled={revState==='loading'} on:click={()=>void loadRevs(true)}>{en?'Load older':'Muat lebih lama'}</button>{/if}
      {:else if revState==='loading'}<p role="status">{en?'Loading…':'Memuat…'}</p>{:else if revState==='error'}<p role="alert" class="muted">{en?'Revisions could not be loaded.':'Revisi tidak dapat dimuat.'}</p>{:else}<p class="muted">{en?'No revisions yet.':'Belum ada revisi.'}</p>{/if}
      {#if pickState==='loading'}<p role="status">{en?'Loading…':'Memuat…'}</p>{:else if pickState==='error'}<p role="alert" class="muted">{en?'That revision could not be loaded.':'Revisi itu tidak dapat dimuat.'}</p>
      {:else if picked}<div class="od-stack g8" data-revision-detail={picked.revision}><h4>r{picked.revision} · {boundary(picked.boundary)}</h4>
        <dl class="tc-kv"><dt>{en?'Recorded':'Dicatat'}</dt><dd>{when(picked.at)} · {picked.actor}</dd><dt>{en?'State':'Status'}</dt><dd>{contLabel(picked.snapshot.continuation,en)}</dd>
          <dt>{en?'Next action':'Tindakan berikutnya'}</dt><dd>{picked.snapshot.next_action??'—'}</dd>
          <dt>{en?'Steps':'Langkah'}</dt><dd>{(picked.snapshot.steps??[]).map(s=>`${s.title} — ${verificationLabel(verificationOf(s),en)}`).join('; ')||'—'}</dd></dl>
        {#if picked.execution_id}<button type="button" class="btn quiet compact" on:click={()=>dispatch('openExecution',picked?.execution_id??'')}>{en?'Open Execution':'Buka Eksekusi'}</button>{/if}</div>{/if}
    </details>

    <small class="muted">{en?'Progress is what the Crew Member reported and Crewbit stored. It is not hidden reasoning or a transcript.':'Progres adalah yang dilaporkan Crew Member dan disimpan Crewbit. Ini bukan penalaran tersembunyi atau transkrip.'}</small>
  {/if}
</section>
<ConfirmDialog {en} bind:this={confirm}/>
