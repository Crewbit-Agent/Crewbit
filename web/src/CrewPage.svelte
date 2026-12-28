<script lang="ts">
  // Workspace → Crew (#205): Members | Organization | Health | Recovery | Schedule. Members is the existing Crew management page,
  // unchanged; the other tabs load on demand. The active tab lives in the URL hash (`#/agents/<tab>`).
  import Crew from './Crew.svelte';
  import CrewTabs from './CrewTabs.svelte';
  import type {CrewTab} from './lib/crewTabs';
  export let locale:'en'|'id';
  export let tab:CrewTab='members';
  export let reauth:()=>void;
  export let navigate:(key:string)=>void;
  export let selectTab:(t:CrewTab)=>void;
  $: en=locale==='en';
  const load={organization:()=>import('./CrewOrg.svelte'),health:()=>import('./CrewHealth.svelte'),recovery:()=>import('./CrewRecovery.svelte'),schedule:()=>import('./CrewSchedule.svelte')};
</script>
{#if tab==='members'}
  <Crew {locale} {reauth}><CrewTabs slot="tabs" {tab} {en} on:select={e=>selectTab(e.detail)}/></Crew>
{:else}
  <div class="k-library aw-page" data-crew-page data-crew-tab-page={tab}>
    <div class="page-heading od-cluster between g12">
      <div class="od-field g4"><div class="od-row g12"><h1 tabindex="-1">Crew</h1></div>
        <p class="muted">{tab==='organization'?(en?'Who reports to whom, from the reporting lines you configured.':'Siapa melapor kepada siapa, berdasarkan garis pelaporan yang Anda atur.')
          :tab==='health'?(en?'Per Crew Member: configuration, availability and activity from recorded state. No provider is contacted to compute it.':'Per Crew Member: konfigurasi, ketersediaan, dan aktivitas dari status tercatat. Tidak ada provider yang dihubungi untuk menghitungnya.')
          :tab==='schedule'?(en?'Operating mode, working schedule and automatic-execution authorization per Crew Member. Nothing starts without your authorization.':'Mode operasi, jadwal kerja, dan otorisasi eksekusi otomatis per Crew Member. Tidak ada yang dimulai tanpa otorisasi Anda.')
          :(en?'Failed or interrupted executions that may need your decision. Nothing is recovered automatically.':'Eksekusi gagal atau terputus yang mungkin perlu keputusan Anda. Tidak ada yang dipulihkan otomatis.')}</p></div>
    </div>
    <CrewTabs {tab} {en} on:select={e=>selectTab(e.detail)}/>
    <div id="crew-panel" role="tabpanel" aria-labelledby={'crew-tab-'+tab} tabindex="-1">
      {#key tab}
        {#await load[tab]()}<p role="status">{en?'Loading…':'Memuat…'}</p>
        {:then m}<svelte:component this={m.default} {locale} {reauth} {navigate}/>
        {:catch}<p role="alert" class="sk-error">{en?'This section could not be loaded. Reload the page.':'Bagian ini tidak dapat dimuat. Muat ulang halaman.'}</p>{/await}
      {/key}
    </div>
  </div>
{/if}
