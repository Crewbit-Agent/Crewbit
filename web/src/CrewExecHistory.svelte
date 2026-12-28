<script lang="ts">
  // Execution history of one Crew Member (#186, slice 4): bounded server-side pages, filters, original attribution.
  import {createEventDispatcher,onMount} from 'svelte';
  import {listExecutions,execStateLabel,execTone,outcomeText,type CrewExecution} from './lib/api/crew';
  export let crewId:string;
  export let en=true;
  export let locale:'en'|'id'='en';
  export let names:(id:string|null|undefined)=>string=()=>'';
  const dispatch=createEventDispatcher<{open:string}>();
  const PAGE=10;
  let items:CrewExecution[]=[],state='',more=false,loading=true,error='',seq=0;
  const when=(t?:number|null)=>t?new Intl.DateTimeFormat(locale,{dateStyle:'short',timeStyle:'short'}).format(t):'—';
  const dur=(e:CrewExecution)=>e.started_at&&e.finished_at?`${Math.max(0,Math.round((e.finished_at-e.started_at)/1000))}s`:'—';
  async function load(reset:boolean){
    const mine=++seq;loading=true;
    try{
      const r=await listExecutions({crew_id:crewId,state:state||undefined,offset:reset?0:items.length,limit:PAGE+1});
      if(mine!==seq)return;
      more=r.items.length>PAGE;const page=r.items.slice(0,PAGE);
      items=reset?page:[...items,...page.filter(p=>!items.some(i=>i.id===p.id))];error='';
    }catch{if(mine===seq)error=en?'Execution history could not be loaded.':'Riwayat eksekusi tidak dapat dimuat.';}
    finally{if(mine===seq)loading=false;}
  }
  onMount(()=>void load(true));
</script>
<section class="od-stack g8" data-crew-executions>
  <div class="od-row between"><h3>{en?'Executions':'Eksekusi'}</h3>
    <label class="drop"><span class="sr">{en?'Filter by state':'Filter status'}</span><select id="cr-exec-state" bind:value={state} on:change={()=>void load(true)}>
      <option value="">{en?'All states':'Semua status'}</option>{#each ['queued','running','completed','failed','cancelled','interrupted'] as s (s)}<option value={s}>{execStateLabel(s,en)}</option>{/each}</select></label></div>
  {#if error}<p role="alert" class="sk-error">{error}</p>{/if}
  {#if items.length}
    <ul class="cr-hist">{#each items as e (e.id)}
      <li><button type="button" class="menu-item" data-exec-open={e.id} on:click={()=>dispatch('open',e.id??'')}>
        <span class={'pill '+execTone(e.state??'')}>{execStateLabel(e.state??'',en)}</span>
        <span class="od-fill"><b>{when(e.started_at??e.created_at)}</b> · {dur(e)}<br/><small class="muted">{e.engine_kind} · {names(e.active_brain_integration_id??e.brain_integration_id)} · {e.active_model??e.model} · {(e.input_tokens??0)+(e.output_tokens??0)} tokens{#if e.outcome_code} · {outcomeText(e.outcome_code,en)}{/if}</small></span></button></li>{/each}</ul>
    {#if more}<button type="button" class="btn quiet compact" disabled={loading} on:click={()=>void load(false)}>{en?'Load more':'Muat lebih banyak'}</button>{/if}
  {:else if !loading}<p class="muted" data-exec-empty>{state?(en?'No executions in this state.':'Tidak ada eksekusi dengan status ini.'):(en?'This Crew Member has not run yet.':'Crew Member ini belum pernah berjalan.')}</p>{/if}
</section>
