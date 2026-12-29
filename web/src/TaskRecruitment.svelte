<script lang="ts">
  // Recruitment dependency of a Task (#216 Slice B), read from the persisted requests linked to it (bounded: five newest). It
  // explains why a Task waits and what the owner decided; it never changes the Task, its progress, checkpoint or eligibility.
  import './recruitment.css';
  import Icon from './Icon.svelte';
  import {requestOpen} from './lib/deeplink';
  import {listRequests,statusLabel,statusTone,type RSummary} from './lib/api/recruitment';
  export let taskId:string;
  export let en=true;
  export let locale:'en'|'id'='en';
  /** Changes whenever the parent reloaded the Task, so the dependency state is re-read with it. */
  export let refreshKey='';
  let items:RSummary[]=[],seq=0;
  const when=(t?:number|null)=>t?new Intl.DateTimeFormat(locale,{dateStyle:'medium',timeStyle:'short'}).format(t):'—';
  async function load(key:string){const mine=++seq;if(key===undefined)return;try{const r=await listRequests({task_id:taskId,limit:5});if(mine===seq)items=r.items;}catch{if(mine===seq)items=[];}}
  $: void load(refreshKey);
  const review=(id:string)=>{requestOpen('recruitment',id);location.hash='#/agents';};
  $: waiting=items.filter(r=>r.status==='pending');
</script>
{#if items.length}
  <section class="od-stack g8 tc-recruit" data-task-recruitment={taskId} aria-label={en?'Recruitment dependency':'Ketergantungan rekrutmen'}>
    <b>{en?'Recruitment dependency':'Ketergantungan rekrutmen'}</b>
    {#if waiting.length}<p class="notice warning od-row-top" role="status" data-tr-waiting><Icon name="hourglass" size={18}/><span class="od-fill">{en?'This Task is waiting for you to decide a Crew recruitment request. Nothing runs and no tokens are used meanwhile; its progress and checkpoint are kept.':'Task ini menunggu keputusan Anda atas permintaan rekrutmen Crew. Tidak ada yang berjalan dan tidak ada token terpakai; progres dan checkpoint tetap tersimpan.'}</span></p>{/if}
    <ul class="cr-hist">
      {#each items as r (r.id)}
        <li class="rr-row menu-item" data-tr-request={r.id} data-tr-status={r.status}>
          <span class="od-stack g4"><b>{r.name}</b><span class="muted">{en?'requested by':'diminta oleh'} {r.recruiter_name} · {when(r.created_at)}{#if r.decided_at} · {en?'decided':'diputuskan'} {when(r.decided_at)}{/if}</span>
            {#if r.status==='approved'}<small class="muted">{en?'Approved. The new Crew Member is Manual; approval did not start or complete this Task.':'Disetujui. Crew Member baru berstatus Manual; persetujuan tidak memulai atau menyelesaikan Task ini.'}</small>
            {:else if r.status==='rejected'||r.status==='cancelled'}<small class="muted">{en?'No Crew Member was created. This Task keeps its progress; whether it can continue depends on the eligibility shown above.':'Tidak ada Crew Member dibuat. Task ini mempertahankan progresnya; apakah dapat dilanjutkan bergantung pada kelayakan yang ditampilkan di atas.'}</small>{/if}</span>
          <span class="od-cluster g8"><span class={'pill '+statusTone(r.status)}>{statusLabel(r.status,en)}</span><button type="button" class="btn secondary compact rr-open" data-action="trReview" on:click={()=>review(r.id)}><Icon name={r.status==='pending'?'pencil':'eye'} size={15}/><span>{r.status==='pending'?(en?'Review request':'Tinjau permintaan'):(en?'View':'Lihat')}</span></button></span>
        </li>
      {/each}
    </ul>
  </section>
{/if}
