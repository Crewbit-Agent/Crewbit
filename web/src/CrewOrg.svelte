<script lang="ts">
  // Crew → Organization (#205): the reporting lines that are actually persisted (`manager_id`), nothing invented.
  // Lightweight nested HTML/CSS (no chart library). Cycles cannot be stored (repository + trigger) but are still guarded here.
  import {onMount} from 'svelte';
  import Icon from './Icon.svelte';
  import CrewAvatar from './CrewAvatar.svelte';
  import {AuthApiError,type Integration} from './lib/api/auth';
  import {listCrew,type CrewDetail} from './lib/api/crew';
  import {listHealth,label,tone,ACTIVITY,AVAIL,type HealthItem} from './lib/api/crewHealth';
  import {requestOpen} from './lib/deeplink';
  import {dutyLabel,dutyTone,modeLabel,outcomeLabel,outcomeTone} from './lib/api/crewSchedule';
  export let locale:'en'|'id';
  export let reauth:()=>void;
  export let navigate:(key:string)=>void;
  void (null as unknown as Integration);
  $: en=locale==='en';
  let rows:CrewDetail[]=[],status:Record<string,HealthItem>={},loading=true,error='',statusError='',seq=0;
  async function load(){
    const mine=++seq;loading=true;error='';statusError='';
    const [a,b]=await Promise.allSettled([listCrew({}),listHealth({limit:100})]);
    if(mine!==seq)return;
    for(const r of [a,b])if(r.status==='rejected'&&r.reason instanceof AuthApiError&&r.reason.status===401){reauth();return;}
    if(a.status==='fulfilled')rows=a.value.items;else error=en?'The organization could not be loaded.':'Organisasi tidak dapat dimuat.';
    // status is optional: the structure stays visible when only the health data fails
    if(b.status==='fulfilled')status=Object.fromEntries(b.value.items.map(i=>[i.id,i]));else statusError=en?'Current status could not be loaded.':'Status terkini tidak dapat dimuat.';
    loading=false;
  }
  onMount(()=>void load());
  type Node={m:CrewDetail;kids:Node[]};
  /** Roots: no manager, or a manager outside the active set (archived/removed) — shown under the owner with a note. */
  function build(list:CrewDetail[]):{roots:Node[];loose:CrewDetail[]}{
    const byId=new Map(list.map(m=>[m.id,m]));
    const kids=new Map<string,CrewDetail[]>();
    const roots:CrewDetail[]=[];
    for(const m of list){const p=m.manager_id&&byId.has(m.manager_id)&&m.manager_id!==m.id?m.manager_id:'';if(p)kids.set(p,[...(kids.get(p)??[]),m]);else roots.push(m);}
    const seen=new Set<string>();
    const mk=(m:CrewDetail,depth:number):Node=>{seen.add(m.id);return {m,kids:depth>=24?[]:(kids.get(m.id)??[]).filter(k=>!seen.has(k.id)).map(k=>mk(k,depth+1))};};
    const tree=roots.map(r=>mk(r,0));
    return {roots:tree,loose:list.filter(m=>!seen.has(m.id))};
  }
  $: ({roots,loose}=build(rows));
  const reports=(m:CrewDetail)=>m.manager_id&&!rows.some(r=>r.id===m.manager_id);
  const open=(id:string)=>{requestOpen('crew',id);navigate('agents');};
  const resp=(m:CrewDetail)=>(m.responsibilities||m.description||'').trim();
</script>
<section class="co-wrap" data-crew-org aria-label={en?'Organization':'Organisasi'}>
  {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
  {:else if error}<div class="panel"><div class="empty" role="alert"><span class="tile-icon warning"><Icon name="triangle-alert" size={22}/></span><h3 aria-level="2">{error}</h3><button class="btn secondary" data-action="orgRetry" on:click={()=>void load()}><Icon name="refresh-cw"/><span>{en?'Retry':'Coba lagi'}</span></button></div></div>
  {:else}
    {#if statusError}<p class="sk-error" role="alert" data-org-status-error>{statusError} <button type="button" class="btn quiet compact" data-action="orgRetry" on:click={()=>void load()}>{en?'Retry':'Coba lagi'}</button></p>{/if}
    <ul class="co-tree" role="tree" aria-label={en?'Reporting lines':'Garis pelaporan'}>
      <li role="treeitem" aria-selected="false" aria-expanded="true" class="co-item co-owner" data-org-owner>
        <div class="co-card co-owner-card"><span class="co-owner-mark" aria-hidden="true"><Icon name="user" size={20}/></span>
          <span class="co-main"><strong>{en?'Owner':'Pemilik'}</strong><small>{en?'Human owner of this workspace':'Pemilik manusia ruang kerja ini'}</small></span></div>
        {#if rows.length}
          <ul role="group" class="co-kids">
            {#each roots as n (n.m.id)}{@render nodeView(n,0)}{/each}
          </ul>
        {:else}
          <p class="co-empty" data-org-empty>{en?'No Crew Members yet. Create one in the Members tab; reporting lines appear here.':'Belum ada Crew Member. Buat di tab Members; garis pelaporan akan muncul di sini.'}</p>
        {/if}
      </li>
    </ul>
    {#if loose.length}
      <section class="panel" data-org-invalid role="alert"><h3>{en?'Invalid reporting lines':'Garis pelaporan tidak valid'}</h3>
        <p class="muted">{en?'These Crew Members could not be placed in the hierarchy. Change who they report to in the Members tab.':'Crew Member ini tidak dapat ditempatkan dalam hierarki. Ubah atasan mereka di tab Members.'}</p>
        <ul class="co-loose">{#each loose as m (m.id)}<li><button type="button" class="btn quiet" on:click={()=>open(m.id)}>{m.name}</button></li>{/each}</ul></section>
    {/if}
  {/if}
</section>

{#snippet nodeView(n:Node,depth:number)}
  {@const h=status[n.m.id]}
  <li role="treeitem" aria-selected="false" aria-expanded={n.kids.length?true:undefined} class="co-item" style:--depth={Math.min(depth,5)} data-org-node={n.m.id}>
    <div class="co-card" class:co-off={!n.m.enabled}>
      <CrewAvatar name={n.m.name} size={40}/>
      <span class="co-main">
        <button type="button" class="co-name" data-action="orgOpen" on:click={()=>open(n.m.id)}>{n.m.name}</button>
        <small>{n.m.role}{reports(n.m)?(en?' · reports to an unavailable member':' · atasan tidak tersedia'):''}</small>
        {#if resp(n.m)}<span class="co-resp od-clamp-2">{resp(n.m)}</span>{/if}
        <span class="co-meta">
          {#if !n.m.enabled}<span class="pill neutral">{en?'Disabled':'Nonaktif'}</span>{/if}
          {#if h}<span class={'pill '+tone(ACTIVITY,h.activity.state)} data-org-activity>{label(ACTIVITY,h.activity.state,en)}</span>
            {#if n.m.enabled}<span class={'pill '+tone(AVAIL,h.availability.state)}>{label(AVAIL,h.availability.state,en)}</span>{/if}
            {#if h.scheduling.schedule.mode!=='manual'}<span class={'pill '+dutyTone(h.scheduling.availability.state)} data-org-schedule>{modeLabel(h.scheduling.schedule.mode,en)} · {dutyLabel(h.scheduling.availability.state,en)}</span>{#if h.scheduling.schedule.heartbeat.last_outcome}<span class={'pill '+outcomeTone(h.scheduling.schedule.heartbeat.last_outcome)} data-org-heartbeat>{en?'Heartbeat: ':'Heartbeat: '}{outcomeLabel(h.scheduling.schedule.heartbeat.last_outcome,en)}</span>{/if}{/if}
          {:else if statusError}<span class="pill neutral">{en?'Status unavailable':'Status tidak tersedia'}</span>{/if}
          <span class="pill neutral">{n.kids.length} {en?(n.kids.length===1?'direct report':'direct reports'):'bawahan langsung'}</span>
        </span>
      </span>
    </div>
    {#if n.kids.length}<ul role="group" class="co-kids">{#each n.kids as k (k.m.id)}{@render nodeView(k,depth+1)}{/each}</ul>{/if}
  </li>
{/snippet}
