<script lang="ts">
  // Per-Crew "may submit recruitment proposals" authorization (#216 Slice B). It authorizes asking the owner for more Crew only;
  // creating a Crew Member always needs the owner's explicit approval. Migration 0032 revoked every earlier recruit grant, so this
  // is the explicit re-authorization point. Changing it never touches the other grants.
  import {onMount} from 'svelte';
  import {AuthApiError,hasSessionToken} from './lib/api/auth';
  import {crewGrants,crewPolicy,setCrewGrants,crewMessage,crewProblem,type CrewGrants,type CrewPolicy} from './lib/api/crew';
  export let crewId:string;
  export let en=true;
  export let reauth:()=>void=()=>{};
  let grants:CrewGrants|undefined,policy:CrewPolicy|undefined,busy=false,err='',state:'loading'|'ready'|'error'='loading';
  onMount(async()=>{try{[grants,policy]=await Promise.all([crewGrants(crewId),crewPolicy()]);state='ready';}catch{state='error';}});
  async function toggle(){
    if(busy||!grants)return;
    if(!hasSessionToken()){reauth();return;}
    busy=true;err='';
    try{grants=await setCrewGrants(crewId,{...grants,recruit:!grants.recruit});}
    catch(e){if(e instanceof AuthApiError&&e.status===401){reauth();}else err=crewMessage(crewProblem(e).code,en);}
    finally{busy=false;}
  }
</script>
<section class="od-stack g8" data-crew-recruit-grant>
  <div class="cr-switch-row"><span id={'rg-l-'+crewId}><b>{en?'Recruitment proposals':'Usulan rekrutmen'}</b><br/><small class="muted">{en?'May ask you to recruit a colleague. It can never create one: every request needs your approval.':'Boleh meminta Anda merekrut rekan. Tidak pernah dapat membuatnya: setiap permintaan memerlukan persetujuan Anda.'}</small></span>
    {#if state==='ready'&&grants}<button type="button" role="switch" class="ig-switch" aria-checked={grants.recruit} aria-labelledby={'rg-l-'+crewId} disabled={busy} data-rg-switch on:click={()=>void toggle()}><span class="switch"></span></button>{/if}</div>
  {#if state==='error'}<small class="cr-warn" role="alert">{en?'Recruitment permission could not be loaded.':'Izin rekrutmen tidak dapat dimuat.'}</small>{/if}
  {#if state==='ready'&&policy&&!policy.autonomy_enabled}<small class="muted" data-rg-policy>{en?'Autonomous operations are off in the workspace policy, so proposals are refused until you turn them on (a separate owner decision, not changed here).':'Operasi otonom nonaktif dalam kebijakan workspace, jadi usulan ditolak sampai Anda mengaktifkannya (keputusan pemilik terpisah, tidak diubah di sini).'}</small>{/if}
  {#if err}<small class="cr-err" role="alert">{err}</small>{/if}
</section>
