<script lang="ts">
  // Task context of one Execution (#207 Slice 3c): was it new work or a continuation, which checkpoints bracket it, what it
  // reported, and what the Task has consumed in total. Read-only; historical Engine/Brain/Model stay with the Execution record.
  import {onMount} from 'svelte';
  import './task-continuity.css';
  import {getProgress,getBudget,listRevisions,getRevision,verificationOf,verificationLabel,contLabel,codeText,remaining,
    type Progress,type Budget,type RevisionRow,type Revision} from './lib/api/taskContinuity';
  import {requestOpen} from './lib/deeplink';
  export let executionId:string;
  export let taskId:string;
  export let en=true;
  export let locale:'en'|'id'='en';
  export let openExecution:(id:string)=>void=()=>{};
  const num=(n:number)=>new Intl.NumberFormat(locale).format(n);
  let state:'loading'|'none'|'ready'|'error'='loading',progress:Progress|undefined,budget:Budget|undefined,revs:RevisionRow[]=[],last:Revision|undefined;
  onMount(async()=>{
    try{
      const p=await getProgress(taskId);
      if(!p.progress){state='none';return;}
      progress=p.progress;
      const [b,r]=await Promise.all([getBudget(taskId).catch(()=>undefined),listRevisions(taskId,{execution_id:executionId,limit:100})]);
      budget=b;revs=r.items;
      if(revs[0])last=(await getRevision(taskId,revs[0].revision)).revision;
      state='ready';
    }catch(x){state=(x as {status?:number})?.status===404?'none':'error';}
  });
  $: idx=progress?.executions.indexOf(executionId)??-1;
  $: previous=idx>0?progress?.executions[idx-1]:undefined;
  $: first=revs.length?revs[revs.length-1]!.revision:undefined;
  $: steps=last?.snapshot.steps??[];
  $: outcome=Object.entries(steps.map(x=>verificationLabel(verificationOf(x),en)).reduce((a:Record<string,number>,l)=>({...a,[l]:(a[l]??0)+1}),{})).map(([l,n])=>`${n} ${l}`).join(' · ');
  $: ended=revs.find(r=>r.boundary==='execution_end');
  const openTask=()=>{requestOpen('task',taskId);location.hash='#/kanban';};
</script>
<section class="od-stack g8 tc" data-exec-task={taskId}><h3>{en?'Task':'Task'}</h3>
  {#if state==='loading'}<p role="status">{en?'Loading…':'Memuat…'}</p>
  {:else if state==='error'}<p role="alert" class="muted">{en?'Task progress could not be loaded.':'Progres Task tidak dapat dimuat.'}</p>
  {:else if state==='none'}<p class="muted">{en?'No Task progress is recorded for this reference.':'Tidak ada progres Task tercatat untuk referensi ini.'}</p>
  {:else if progress}
    <dl class="tc-kv">
      <dt>{en?'Kind of work':'Jenis pekerjaan'}</dt><dd data-exec-task-mode={idx>0?'continued':idx===0?'new':'unknown'}>{idx>0?(en?'Continued existing Task work (Continue Task, not Resume or Retry)':'Melanjutkan pekerjaan Task (Continue Task, bukan Resume atau Retry)'):idx===0?(en?'Started new Task work':'Memulai pekerjaan Task baru'):(en?'Not recorded':'Tidak tercatat')}</dd>
      {#if previous}<dt>{en?'Previous Execution':'Eksekusi sebelumnya'}</dt><dd><button type="button" class="btn quiet compact" on:click={()=>openExecution(previous!)}><code>{previous.slice(0,12)}</code></button></dd>{/if}
      <dt>{en?'Starting checkpoint':'Checkpoint awal'}</dt><dd>{first&&first>1?'r'+(first-1):(en?'None (first work on this Task)':'Tidak ada (pekerjaan pertama pada Task ini)')}</dd>
      <dt>{en?'Resulting checkpoint':'Checkpoint hasil'}</dt><dd>{ended?'r'+ended.revision:revs[0]?'r'+revs[0].revision+(en?' (execution has not ended)':' (eksekusi belum berakhir)'):(en?'No progress was recorded':'Tidak ada progres tercatat')}</dd>
      <dt>{en?'Progress reported':'Progres dilaporkan'}</dt><dd>{revs.length} {en?'revisions':'revisi'}</dd>
      <dt>{en?'Verification outcome':'Hasil verifikasi'}</dt><dd data-exec-task-verification>{outcome||'—'}</dd>
      <dt>{en?'Task state now':'Status Task sekarang'}</dt><dd>{contLabel(progress.continuation,en)}{#if progress.end_reason} · {codeText(progress.end_reason,en)}{/if}</dd>
      {#if budget}<dt>{en?'Cumulative Task use':'Pemakaian Task kumulatif'}</dt><dd>{#each remaining(budget).filter(r=>r.key==='executions'||r.key==='tokens'||r.key==='requests') as r (r.key)}{num(r.used)}/{num(r.limit)} {r.key==='executions'?(en?'executions':'eksekusi'):r.key==='tokens'?'tokens':(en?'requests':'permintaan')} · {/each}<small class="muted">{budget.usage.unmeasured_executions?(en?'unmeasured usage counted at its limit':'pemakaian tak terukur dihitung sebesar batasnya'):(en?'all measured':'semua terukur')}</small></dd>{/if}
    </dl>
    <div><button type="button" class="btn secondary compact" on:click={openTask}>{en?'Open Task':'Buka Task'}</button></div>
  {/if}
</section>
