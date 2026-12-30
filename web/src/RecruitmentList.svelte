<script lang="ts">
  // Recruitment requests (#216 Slice B): a contextual, owner-only list opened from Crew → Members. It reads the persisted
  // requests (bounded keyset pages), so a pending request is always retrievable, whatever happened to its notification.
  import {createEventDispatcher} from 'svelte';
  import './recruitment.css';
  import './notification-modal.css';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import {AuthApiError} from './lib/api/auth';
  import {listRequests,messageOf,problemOf,statusLabel,statusTone,type RSummary} from './lib/api/recruitment';
  export let en=true;
  export let locale:'en'|'id'='en';
  export let reauth:()=>void=()=>{};
  const dispatch=createEventDispatcher<{review:string}>();
  type F=''|'pending'|'approved'|'rejected'|'cancelled';
  const PAGE=25;
  let dlg:HTMLDialogElement,items:RSummary[]=[],next:string|null=null,filter:F='pending',loading=false,more=false,error='',seq=0,opener:HTMLElement|null=null;
  const when=(t?:number|null)=>t?new Intl.DateTimeFormat(locale,{dateStyle:'medium',timeStyle:'short'}).format(t):'—';
  export async function open(){opener=document.activeElement instanceof HTMLElement?document.activeElement:null;if(!dlg.open)dlg.showModal();await load(true);}
  async function load(reset:boolean){
    const mine=++seq;if(reset){loading=true;items=[];next=null;}else more=true;
    try{
      const r=await listRequests({status:filter,limit:PAGE,before:reset?null:next});
      if(mine!==seq)return;
      items=reset?r.items:[...items,...r.items.filter(x=>!items.some(i=>i.id===x.id))];next=r.next_before;error='';
    }catch(e){
      if(mine!==seq)return;
      if(e instanceof AuthApiError&&e.status===401){reauth();return;}
      error=messageOf(problemOf(e).code,en);
    }finally{if(mine===seq){loading=false;more=false;}}
  }
  const pick=(v:F)=>{filter=v;void load(true);};
  const TABS:[F,string,string][]=[['pending','Awaiting decision','Menunggu keputusan'],['approved','Approved','Disetujui'],['rejected','Rejected','Ditolak'],['cancelled','Cancelled','Dibatalkan'],['','All','Semua']];
  const go=(id:string)=>{dlg.close();dispatch('review',id);};
</script>
<dialog class="wide full-mobile sk-dialog rr-dialog" bind:this={dlg} aria-labelledby="rl-title" data-recruit-list on:close={()=>queueMicrotask(()=>opener?.isConnected&&opener.focus())}>
  <div class="dialog-head"><h2 id="rl-title">{en?'Recruitment requests':'Permintaan rekrutmen'}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g12">
    <p class="muted" data-rl-note>{en?'A Crew Member can only propose a colleague; nothing is created until you approve it. Recruitment permissions that existed before this version were all revoked; authorize a Crew Member again under its details (“Recruitment proposals”). Keep every recruitment permission off before downgrading to a version that still creates Crew Members directly.':'Crew Member hanya dapat mengusulkan rekan; tidak ada yang dibuat sampai Anda menyetujuinya. Izin rekrutmen yang ada sebelum versi ini semuanya dicabut; otorisasi ulang Crew Member di detailnya (“Usulan rekrutmen”). Biarkan semua izin rekrutmen nonaktif sebelum turun ke versi yang masih membuat Crew Member secara langsung.'}</p>
    <div class="nt-tabs"><div class="nt-tablist" role="tablist" aria-label={en?'Request status':'Status permintaan'}>
      {#each TABS as [k,le,li] (k)}<button type="button" role="tab" aria-selected={filter===k} data-rl-tab={k||'all'} on:click={()=>pick(k)}>{en?le:li}</button>{/each}</div></div>
    <div role="tabpanel" aria-live="polite">
      {#if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
      {:else if error}<div class="empty" role="alert"><p>{error}</p><button type="button" class="btn secondary compact" on:click={()=>void load(true)}>{en?'Try again':'Coba lagi'}</button></div>
      {:else if !items.length}<p class="empty muted" data-rl-empty>{filter==='pending'?(en?'No requests are waiting for your decision.':'Tidak ada permintaan yang menunggu keputusan Anda.'):(en?'No requests here.':'Tidak ada permintaan di sini.')}</p>
      {:else}
        <ul class="cr-hist" data-rl-list>
          {#each items as r (r.id)}
            <li class="rr-row menu-item" data-rl-id={r.id} data-rl-status={r.status}>
              <span class="od-stack g4"><b>{r.name}</b><span class="muted">{r.role?r.role+' · ':''}{en?'requested by':'diminta oleh'} {r.recruiter_name} · {when(r.created_at)}</span></span>
              <span class="od-cluster g8"><span class={'pill '+statusTone(r.status)}>{statusLabel(r.status,en)}</span><button type="button" class="btn secondary compact rr-open" data-action="rlReview" on:click={()=>go(r.id)}><Icon name={r.status==='pending'?'pencil':'eye'} size={15}/><span>{r.status==='pending'?(en?'Review request':'Tinjau permintaan'):(en?'View':'Lihat')}</span></button></span>
            </li>
          {/each}
        </ul>
        {#if next}<button type="button" class="btn quiet compact" data-action="rlMore" disabled={more} on:click={()=>void load(false)}>{more?(en?'Loading…':'Memuat…'):(en?'Load more':'Muat lebih banyak')}</button>{/if}
      {/if}
    </div>
  </div></div>
  <div class="dialog-foot"><button type="button" class="btn quiet" on:click={()=>dlg.close()}>{en?'Close':'Tutup'}</button></div>
</dialog>
