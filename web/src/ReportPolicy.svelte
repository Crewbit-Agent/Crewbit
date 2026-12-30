<script lang="ts">
  // Delivery preferences for one Crew Member's routine reports (#216 Slice C). They decide what is sent over "Reports via" when a
  // report reaches the owner; every report is kept, and approval requests and safety escalations are not preferences.
  import {onMount} from 'svelte';
  import {AuthApiError,hasSessionToken} from './lib/api/auth';
  import {reportPolicy,setReportPolicy,type ReportPolicy} from './lib/api/reports';
  export let crewId:string;
  export let en=true;
  export let reauth:()=>void=()=>{};
  let policy:ReportPolicy|undefined,busy=false,error='';
  const FLAGS:['on_completion'|'on_period_end'|'on_progress'|'on_blocked'|'on_failure'|'on_budget',string,string][]=[
    ['on_completion','Task completion','Task selesai'],['on_period_end','End of working period','Akhir periode kerja'],['on_progress','Task progress','Progres Task'],
    ['on_blocked','Task blocked','Task terblokir'],['on_failure','Execution failure','Eksekusi gagal'],['on_budget','Budget limit reached','Batas anggaran tercapai']];
  onMount(async()=>{try{policy=await reportPolicy(crewId);}catch{error=en?'Report settings could not be loaded.':'Pengaturan laporan tidak dapat dimuat.';}});
  async function save(next:ReportPolicy){
    if(busy)return;
    if(!hasSessionToken()){reauth();return;}
    busy=true;error='';
    try{policy=await setReportPolicy(crewId,next);}
    catch(e){
      if(e instanceof AuthApiError&&e.status===401){reauth();return;}
      error=en?'Report settings were not saved. They have been reloaded.':'Pengaturan laporan tidak tersimpan. Sudah dimuat ulang.';
      policy=await reportPolicy(crewId).catch(()=>policy);
    }finally{busy=false;}
  }
</script>
<details class="od-stack g8" data-report-policy>
  <summary>{en?'Report delivery':'Pengiriman laporan'}</summary>
  <p class="muted">{en?'Chooses what is sent over “Reports via” when a report reaches you. Every report is still kept in Crewbit; approvals and safety escalations are always raised.':'Menentukan apa yang dikirim lewat “Laporan melalui” saat laporan sampai ke Anda. Semua laporan tetap tersimpan; persetujuan dan eskalasi keamanan selalu disampaikan.'}</p>
  {#if policy}
    {#each FLAGS as [key,a,b] (key)}
      <div class="cr-switch-row"><span id={'rp-'+key+crewId}>{en?a:b}</span><button type="button" role="switch" class="ig-switch" aria-checked={policy[key]} aria-labelledby={'rp-'+key+crewId} disabled={busy} data-rp-flag={key} on:click={()=>policy&&void save({...policy,[key]:!policy[key]})}><span class="switch"></span></button></div>
    {/each}
    <label class="od-field g4"><span>{en?'If the manager is unavailable':'Jika manajer tidak tersedia'}</span>
      <select value={policy.manager_unavailable} disabled={busy} data-rp-unavailable on:change={(e)=>policy&&void save({...policy,manager_unavailable:e.currentTarget.value==='owner'?'owner':'hold'})}>
        <option value="hold">{en?'Keep it for the manager and tell me':'Simpan untuk manajer dan beri tahu saya'}</option>
        <option value="owner">{en?'Send it to me':'Kirim ke saya'}</option></select></label>
  {/if}
  {#if error}<small class="cr-err" role="alert">{error}</small>{/if}
</details>
