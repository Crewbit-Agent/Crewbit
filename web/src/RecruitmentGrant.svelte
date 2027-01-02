<script lang="ts">
  // Per-Crew permissions for autonomous operations (#186, #216). Each one is off by default and also needs the workspace autonomy
  // policy. "Recruitment proposals" authorizes asking the owner for more Crew only; creating a Crew Member always needs the owner's
  // explicit approval. Migration 0032 revoked every earlier recruit grant, so this is the explicit re-authorization point.
  import {onMount} from 'svelte';
  import {AuthApiError,hasSessionToken} from './lib/api/auth';
  import {crewGrants,crewPolicy,setCrewGrants,crewMessage,crewProblem,type CrewGrants,type CrewPolicy} from './lib/api/crew';
  export let crewId:string;
  export let en=true;
  export let reauth:()=>void=()=>{};
  const OTHERS:[Exclude<keyof CrewGrants,'recruit'>,string,string,string,string][]=[
    ['knowledge_write','Write Knowledge','Menulis Knowledge','May create, import and update Knowledge notes.','Boleh membuat, mengimpor, dan memperbarui catatan Knowledge.'],
    ['skill_write','Write Skills','Menulis Skill','May create and update custom Skills. Built-in Skills stay protected.','Boleh membuat dan memperbarui Skill kustom. Skill bawaan tetap terlindungi.'],
    ['report','Submit reports','Mengirim laporan','May report to its manager or to you, including redundant Knowledge or Skills.','Boleh melapor ke manajernya atau ke Anda, termasuk Knowledge atau Skill yang berulang.']];
  let grants:CrewGrants|undefined,policy:CrewPolicy|undefined,busy=false,err='',state:'loading'|'ready'|'error'='loading';
  onMount(async()=>{try{[grants,policy]=await Promise.all([crewGrants(crewId),crewPolicy()]);state='ready';}catch{state='error';}});
  async function toggle(key:keyof CrewGrants){
    if(busy||!grants)return;
    if(!hasSessionToken()){reauth();return;}
    busy=true;err='';
    try{grants=await setCrewGrants(crewId,{...grants,[key]:!grants[key]});}
    catch(e){if(e instanceof AuthApiError&&e.status===401){reauth();}else err=crewMessage(crewProblem(e).code,en);}
    finally{busy=false;}
  }
</script>
<section class="od-stack g8" data-crew-recruit-grant>
  <div class="cr-switch-row"><span id={'rg-l-'+crewId}><b>{en?'Recruitment proposals':'Usulan rekrutmen'}</b><br/><small class="muted">{en?'May ask you to recruit a colleague. It can never create one: every request needs your approval.':'Boleh meminta Anda merekrut rekan. Tidak pernah dapat membuatnya: setiap permintaan memerlukan persetujuan Anda.'}</small></span>
    {#if state==='ready'&&grants}<button type="button" role="switch" class="ig-switch" aria-checked={grants.recruit} aria-labelledby={'rg-l-'+crewId} disabled={busy} data-rg-switch on:click={()=>void toggle('recruit')}><span class="switch"></span></button>{/if}</div>
  {#if state==='ready'&&grants}
    {#each OTHERS as [key,a,b,c,d] (key)}
      <div class="cr-switch-row"><span id={'gr-'+key+crewId}><b>{en?a:b}</b><br/><small class="muted">{en?c:d}</small></span>
        <button type="button" role="switch" class="ig-switch" aria-checked={grants[key]} aria-labelledby={'gr-'+key+crewId} disabled={busy} data-grant={key} on:click={()=>void toggle(key)}><span class="switch"></span></button></div>
    {/each}
  {/if}
  {#if state==='error'}<small class="cr-warn" role="alert">{en?'Crew permissions could not be loaded.':'Izin Crew tidak dapat dimuat.'}</small>{/if}
  {#if state==='ready'&&policy&&!policy.autonomy_enabled}<small class="muted" data-rg-policy>{en?'Autonomous operations are off in the workspace policy, so these are refused until you turn them on in Settings → Crew & Execution.':'Operasi otonom nonaktif dalam kebijakan workspace, jadi izin ini ditolak sampai Anda mengaktifkannya di Pengaturan → Crew & Eksekusi.'}</small>{/if}
  {#if err}<small class="cr-err" role="alert">{err}</small>{/if}
</section>
