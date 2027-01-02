<script lang="ts">
  // Workspace policy for Crew autonomy (#186). Off by default. It is the switch every Crew-originated operation needs in addition to
  // a per-Crew permission; it creates nothing by itself, and a recruitment proposal still needs the owner's approval.
  import {onMount} from 'svelte';
  import Icon from './Icon.svelte';
  import {AuthApiError,hasSessionToken} from './lib/api/auth';
  import {crewPolicy,setCrewPolicy,type CrewPolicy} from './lib/api/crew';
  export let en=true;
  export let reauth:()=>void=()=>{};
  type Limit='max_crew_members'|'max_recruits_per_day'|'max_depth';
  const LIMITS:[Limit,string,string,number,number][]=[
    ['max_crew_members','Maximum Crew Members','Jumlah Crew Member maksimum',1,500],
    ['max_recruits_per_day','Recruitment proposals per day','Usulan rekrutmen per hari',0,100],
    ['max_depth','Maximum recruitment depth','Kedalaman rekrutmen maksimum',0,6]];
  let saved:CrewPolicy|undefined,draft:CrewPolicy|undefined,busy=false,error='',note='';
  $: changed=!!saved&&!!draft&&(saved.autonomy_enabled!==draft.autonomy_enabled||LIMITS.some(([k])=>saved![k]!==draft![k]));
  $: valid=!!draft&&LIMITS.every(([k,,,min,max])=>Number.isInteger(draft![k])&&draft![k]>=min&&draft![k]<=max);
  async function load(){const p=await crewPolicy();saved=p;draft={...p};}
  onMount(async()=>{try{await load();}catch{error=en?'The autonomy settings could not be loaded.':'Pengaturan otonomi tidak dapat dimuat.';}});
  async function save(){
    if(busy||!draft||!changed||!valid)return;
    if(!hasSessionToken()){reauth();return;}
    busy=true;error='';note='';
    try{saved=await setCrewPolicy(draft);draft={...saved};note=en?'Autonomy settings saved.':'Pengaturan otonomi tersimpan.';}
    catch(e){
      if(e instanceof AuthApiError&&e.status===401){reauth();return;}
      error=en?'The autonomy settings were not saved. They have been reloaded.':'Pengaturan otonomi tidak tersimpan. Sudah dimuat ulang.';
      await load().catch(()=>{});
    }finally{busy=false;}
  }
</script>
<section class="panel box sys-section od-stack g16" data-autonomy-policy>
  <div class="od-cluster between"><h2 class="od-row g8"><Icon name="bot"/><span>{en?'Crew autonomy':'Otonomi Crew'}</span></h2></div>
  <p class="muted">{en?'Lets a Crew Member act on its own: propose recruits, write Knowledge or Skills, and send reports. Each one also needs that permission on its own profile. Recruiting always needs your approval, and nothing can delete.':'Mengizinkan Crew Member bertindak sendiri: mengusulkan rekrutmen, menulis Knowledge atau Skill, dan mengirim laporan. Masing-masing juga perlu izin di profilnya. Rekrutmen selalu perlu persetujuan Anda, dan tidak ada yang bisa menghapus.'}</p>
  {#if draft}
    <div class="cr-switch-row"><span id="au-enabled-label">{en?'Autonomous operations':'Operasi otonom'}</span><button type="button" role="switch" class="ig-switch" aria-checked={draft.autonomy_enabled} aria-labelledby="au-enabled-label" disabled={busy} data-au-enabled on:click={()=>{if(draft)draft={...draft,autonomy_enabled:!draft.autonomy_enabled};note='';}}><span class="switch"></span></button></div>
    <div class="sys-fields">
      {#each LIMITS as [key,label,local,min,max] (key)}
        <div class="od-field field"><label for={'au-'+key}>{en?label:local}</label>
          <input id={'au-'+key} type="number" {min} {max} step="1" bind:value={draft[key]} disabled={busy} on:input={()=>note=''}/>
          <small>{min} – {max}</small></div>
      {/each}
    </div>
  {/if}
  {#if error}<small class="cr-err" role="alert">{error}</small>{/if}
  <div class="sys-savebar"><p class="small" role="status">{!draft?'—':changed?(en?'Unsaved changes':'Perubahan belum disimpan'):note}</p>
    <div class="od-cluster g8"><button class="btn quiet" disabled={!changed||busy} on:click={()=>{if(saved)draft={...saved};}}>{en?'Discard draft':'Buang draf'}</button>
      <button class="btn primary" data-au-save disabled={!changed||!valid||busy} on:click={()=>void save()}><Icon name="save"/><span>{en?'Save autonomy':'Simpan otonomi'}</span></button></div></div>
</section>
