<script lang="ts">
  // The five internal Crew tabs (#205, #207). Internal to the Crew page: not a navigation level. Roving tabindex, arrow keys, Home/End.
  import {createEventDispatcher} from 'svelte';
  import {CREW_TABS,type CrewTab} from './lib/crewTabs';
  export let tab:CrewTab='members';
  export let en=true;
  const dispatch=createEventDispatcher<{select:CrewTab}>();
  const names:Record<CrewTab,[string,string]>={members:['Members','Anggota'],organization:['Organization','Organisasi'],health:['Health','Kesehatan'],recovery:['Recovery','Pemulihan'],schedule:['Schedule','Jadwal']};
  function key(e:KeyboardEvent){
    const i=CREW_TABS.indexOf(tab);let n=i;
    if(e.key==='ArrowRight')n=(i+1)%CREW_TABS.length;else if(e.key==='ArrowLeft')n=(i-1+CREW_TABS.length)%CREW_TABS.length;
    else if(e.key==='Home')n=0;else if(e.key==='End')n=CREW_TABS.length-1;else return;
    e.preventDefault();dispatch('select',CREW_TABS[n]!);
    queueMicrotask(()=>document.getElementById('crew-tab-'+CREW_TABS[n])?.focus());
  }
</script>
<div class="cw-tabs" role="tablist" aria-label={en?'Crew sections':'Bagian Crew'} data-crew-tabs>
  {#each CREW_TABS as t (t)}
    <button type="button" role="tab" id={'crew-tab-'+t} data-crew-tab={t} aria-selected={tab===t} aria-controls={tab==='members'?undefined:'crew-panel'} tabindex={tab===t?0:-1} on:click={()=>dispatch('select',t)} on:keydown={key}>{names[t][en?0:1]}</button>
  {/each}
</div>
