<script lang="ts">
  import ScmBreadcrumb from './ScmBreadcrumb.svelte';
  import {onMount} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import {deliveryHistory,type DeliveryObservation} from './lib/api/auth';
  export let projectId:string;
  export let projectName:string;
  export let ci:boolean;
  export let locale:'en'|'id';
  export let navigate:(key:string)=>void;
  let rows:DeliveryObservation[]=[],selected:DeliveryObservation|undefined;
  let loading=true,failed=false,query='',state='',period='',order='desc',page=1;
  let dialog:HTMLDialogElement;
  $: en=locale==='en';
  function releaseStatus(state:string,en:boolean){
    switch(state){
      case 'published':return {label:en?'Published':'Diterbitkan',tone:'success',icon:'tag'};
      case 'review':return {label:en?'In review':'Dalam tinjauan',tone:'planned',icon:'eye'};
      case 'draft':return {label:en?'Draft':'Draf',tone:'neutral',icon:'file-text'};
      default:return {label:state,tone:'neutral',icon:'circle-dashed'};
    }
  }
  $: heading=ci?'CI/CD':en?'Releases':'Rilis';
  $: search=ci?(en?'Search runs, branches or commits':'Cari eksekusi, branch, atau commit'):(en?'Search versions or changelog':'Cari versi atau catatan perubahan');
  $: unknown=en?'Not verified':'Belum diverifikasi';
  $: columns=ci?['Workflow',en?'Result':'Hasil',en?'Jobs':'Pekerjaan',en?'Branch':'Cabang',en?'Duration':'Durasi',en?'Actions':'Tindakan']:
    [en?'Version':'Versi','Status','Commit',en?'Date':'Tanggal',en?'Artifacts':'Artefak'];
  $: statuses=ci?['queued','running','passed','failed','canceled']:['draft','review','published'];
  let ciStates:Record<string,string>;
  $: ciStates={queued:en?'Queued':'Dalam antrean',running:en?'Running':'Berjalan',passed:en?'Passed':'Lulus',failed:en?'Failed':'Gagal',canceled:en?'Canceled':'Dibatalkan'};
  $: candidateCount=rows.filter(r=>r.state==='draft'||r.state==='review').length;
  $: latest=rows.find(r=>r.state==='published');
  $: matches=rows.filter(r=>(!state||r.state===state)&&(!period||r.observed_at>=Date.now()-Number(period)*86400000)&&
    [r.title,r.branch,r.head_sha,'#'+r.external_id].join(' ').toLowerCase().includes(query.trim().toLowerCase()));
  $: sorted=order==='asc'?[...matches].reverse():matches;
  $: pages=Math.ceil(sorted.length/12);
  async function load(){
    loading=true;failed=false;
    try{rows=await deliveryHistory(projectId,ci);}
    catch{failed=true;}
    finally{loading=false;}
  }
  function show(row:DeliveryObservation){selected=row;dialog.showModal();}
  onMount(()=>{void load();});
</script>
<ScmBreadcrumb {projectName} {navigate} {en} {heading}/>
<div class="git-work">
  <div class="page-heading od-row between wrap g16"><h1 tabindex="-1">{heading}</h1><div class="od-cluster g12">
    {#if ci}<button class="btn text-link git-inline" data-action="route" data-value="pull-requests" on:click={()=>navigate('pull-requests')}><Icon name="git-pull-request"/><span>{en?'Pull Requests':'Pull Request'}</span></button>
    {:else}<button class="btn primary" data-action="gitDraft" disabled><Icon name="plus"/><span>{en?'Create release':'Buat rilis'}</span></button>{/if}
  </div></div>
  <div class="studio-alert"><div class="notice warning od-row-top"><Icon name="triangle-alert" size={18}/><div class="od-fill">
    {en?'GitHub status is unverified until a repository is connected.':'Hubungkan repositori proyek sebelum menautkan issue atau branch.'}
    <button class="btn text-link git-inline" data-action="route" data-value="integrations" on:click={()=>navigate('integrations')}><Icon name="settings-2"/><span>{en?'Configure':'Konfigurasi'}</span></button>
  </div></div></div>
  {#if loading}<div class="git-pending" role="status">{en?'Loading…':'Memuat…'}<span class="skeleton"></span></div>
  {:else if failed}<div class="notice danger od-row-top" role="alert"><Icon name="circle-x" size={18}/><div class="od-fill">{en?'History unavailable.':'Riwayat tidak tersedia.'}<button class="btn text-link" on:click={load}>{en?'Retry':'Coba lagi'}</button></div></div>
  {:else}
    <div class={'od-stack '+(ci?'g16':'g20')}>
      {#if ci}<div class="git-strip"><Icon name="workflow" size={17}/>{en?'GitHub Actions · Not verified · repository unknown':'GitHub Actions · Belum diverifikasi · hanya data lokal'}</div>
      {:else}
        <section class="panel git-release-summary">
          <div class="od-stack g8"><small>{en?'Production version':'Versi produksi'}</small><h2 class="git-break">{latest?.title??(en?'None':'Tidak ada')}</h2><code class="git-break">{latest?latest.branch+' · '+latest.head_sha.slice(0,10):'main · —'}</code></div>
          <div class="od-stack g8"><small>{en?'Changes available for release':'Perubahan siap dirilis'}</small><h2>{candidateCount} PR</h2><code>development · —</code></div>
          <div class="od-stack g8"><small>{en?'Approve release':'Setujui rilis'}</small><div class="git-branches"><code>development</code><Icon name="arrow-right" size={16}/><code>main</code></div><span class="pill neutral"><Icon name="shield-check" size={14}/>{en?'Local only':'Lokal saja'}</span></div>
        </section>
        {#if !rows.length}<div class="notice neutral od-row-top"><Icon name="git-merge" size={18}/><div class="od-fill">{en?'Merge a pull request into development before creating a release.':'Gabungkan pull request ke development sebelum membuat rilis.'}</div></div>{/if}
        <h2 class="section-title">{en?'Release history':'Riwayat rilis'}</h2>
      {/if}
      <div class="toolbar git-bar od-cluster">
        <label class="search"><Icon name="search" size={17}/><span class="sr">{search}</span><input type="search" id="git-query" placeholder={search} autocomplete="off" bind:value={query} on:input={()=>page=1}/></label>
        {#if ci}<label class="drop"><Icon name="workflow" size={16}/><span class="sr">Workflow</span><select id="git-filter-kind" disabled><option value="">{en?'All workflows':'Semua alur kerja'}</option><option value="verify">{en?'Verify changes':'Verifikasi perubahan'}</option><option value="release">{en?'Release checks':'Pemeriksaan rilis'}</option></select><Icon name="chevron-down" size={14}/></label>{/if}
        <label class="drop"><Icon name="list-filter" size={16}/><span class="sr">Status</span><select id="git-filter-state" bind:value={state} on:change={()=>page=1}><option value="">{en?'All statuses':'Semua status'}</option>
          {#each statuses as status (status)}<option value={status}>{ci?ciStates[status]:releaseStatus(status,en).label}</option>{/each}</select><Icon name="chevron-down" size={14}/></label>
        {#if ci}<label class="drop"><Icon name="calendar" size={16}/><span class="sr">{en?'Date':'Tanggal'}</span><select id="git-filter-period" bind:value={period} on:change={()=>page=1}><option value="">{en?'All dates':'Semua tanggal'}</option><option value="7">{en?'Last 7 days':'7 hari terakhir'}</option><option value="30">{en?'Last 30 days':'30 hari terakhir'}</option></select><Icon name="chevron-down" size={14}/></label>{/if}
        <label class="drop"><Icon name="arrow-down-up" size={16}/><span class="sr">{en?'Sort':'Urutkan'}</span><select id="git-filter-order" bind:value={order} on:change={()=>page=1}><option value="desc">{en?'Newest first':'Terbaru dahulu'}</option><option value="asc">{en?'Oldest first':'Terlama dahulu'}</option></select><Icon name="chevron-down" size={14}/></label>
      </div>
      <div id="git-list" aria-live="polite">
        {#if !sorted.length}
          <div class="empty"><span class="tile-icon neutral"><Icon name={rows.length?'search':ci?'workflow':'tag'} size={22}/></span>
            <h3 aria-level="2">{rows.length?(en?'No results':'Tidak ada hasil'):ci?(en?'No workflow runs':'Belum ada eksekusi'):(en?'No releases yet':'Belum ada rilis')}</h3>
            <p>{rows.length?(en?'Try another filter.':'Coba filter lain.'):ci?(en?'Open a pull request to queue checks for its latest commit.':'Buka pull request untuk menjadwalkan pemeriksaan commit terbaru.'):(en?'Merge a pull request into development before creating a release.':'Gabungkan pull request ke development sebelum membuat rilis.')}</p>
            {#if rows.length}<button class="btn secondary" data-action="gitClear" on:click={()=>{query=state=period='';order='desc';page=1;}}><Icon name="rotate-ccw"/><span>{en?'Clear':'Atur ulang'}</span></button>
            {:else}<button class="btn text-link git-inline" data-action="route" data-value="pull-requests" on:click={()=>navigate('pull-requests')}><Icon name="git-pull-request"/><span>{en?'Pull Requests':'Pull Request'}</span></button>{/if}
          </div>
        {:else}
          <div class="panel git-table" role="table" aria-label={heading} style:--cols={ci?'minmax(0,1.3fr) minmax(106px,.75fr) 158px minmax(0,1.4fr) minmax(85px,.5fr) 66px':'minmax(0,2fr) minmax(122px,.85fr) minmax(152px,1fr) minmax(140px,1fr) minmax(100px,.8fr)'}>
            <div class="git-row git-labels" role="row">{#each columns as col (col)}<div role="columnheader">{col}</div>{/each}</div>
            {#each sorted.slice((page-1)*12,page*12) as row (row.external_id)}
              {@const date=new Date(row.observed_at).toLocaleString(locale)}
              {@const status=releaseStatus(row.state,en)}
              <div class="git-row" role="row">
                {#each columns as col,i (col)}
                  <div role="cell" class="git-cell"><span class="git-caption">{i?col:''}</span>
                    {#if !i}<button class="git-link od-row g12" data-action={ci?'gitRun':'gitRelease'} data-value={row.external_id} on:click={()=>show(row)}>
                      <span class={'git-symbol tone '+(ci?'neutral':row.state==='published'?'success':'planned')}><Icon name={ci?'workflow':'tag'} size={19}/></span><span class="od-field g4"><strong>{row.title}{ci?' #'+row.external_id:''}</strong><small>{ci?date:'#'+row.external_id}</small></span></button>
                    {:else if !ci&&i===1}<span class={'pill '+status.tone}><Icon name={status.icon} size={14}/>{status.label}</span>
                    {:else if !ci&&i===2}<div class="od-stack g4"><code>{row.head_sha.slice(0,10)}</code><small class="git-break">{row.branch}</small></div>
                    {:else if !ci&&i===4}<button class="btn text-link git-inline" on:click={()=>show(row)}><Icon name="arrow-right"/><span>{en?'Details':'Detail'}</span></button>
                    {:else if i===1}<span class="pill neutral">{row.state}</span>
                    {:else if ci&&i===3}<div class="od-stack g4"><code>{row.branch}</code><code>{row.head_sha.slice(0,10)}</code></div>
                    {:else if !ci&&i===3}<small>{date}</small>
                    {:else if i===columns.length-1}<button class="btn text-link" on:click={()=>show(row)}>{en?'Details':'Detail'}</button>
                    {:else}—{/if}
                  </div>
                {/each}
              </div>
            {/each}
          </div>
          {#if pages>1}<div class="od-row center">
            <button class="ib" data-action="gitPage" aria-label={en?'Back':'Kembali'} disabled={page===1} on:click={()=>page--}><Icon name="chevron-left"/></button>
            <span class="num small">{page} / {pages}</span>
            <button class="ib" data-action="gitPage" aria-label={en?'Next':'Berikutnya'} disabled={page===pages} on:click={()=>page++}><Icon name="chevron-right"/></button>
          </div>{/if}
        {/if}
      </div>
    </div>
  {/if}
</div>
<dialog class="drawer git-drawer" class:wide={!ci} bind:this={dialog} aria-labelledby="delivery-title">
  <div class="dialog-head"><h2 id="delivery-title">{selected?.title}</h2><DialogClose {en} /></div>
  {#if selected&&!ci}
    {@const status=releaseStatus(selected.state,en)}
    <div class="dialog-body"><div class="od-stack g16">
      <div class="od-cluster between"><span class={'pill '+status.tone}><Icon name={status.icon} size={14}/>{status.label}</span>
        <small>{en?'Observed':'Diamati'} · {new Date(selected.observed_at).toLocaleString(locale)}</small></div>
      <div class="git-branches"><Icon name="git-branch" size={17}/><code class="git-break">{selected.branch}</code><code class="git-break">{selected.head_sha}</code></div>
      <h3>{en?'Release notes':'Catatan rilis'}</h3><p class="multiline secondary-text">{unknown}</p>
      <hr/><h3>{en?'Release review':'Tinjauan rilis'}</h3>
      <div>
        {#each [[en?'Candidate':'Kandidat',selected.head_sha.slice(0,10)], [en?'Release checks':'Pemeriksaan rilis','CI/CD'], [en?'Release approval':'Persetujuan rilis','development → main'], ['Tag',selected.title]] as [label,source] (label)}
          <div class="od-row g12 gate"><span class="od-field od-fill"><span>{label}</span><small class="git-break">{source}</small></span><span class="pill neutral">{unknown}</span></div>
        {/each}
      </div>
      {#if selected.state==='published'}<h3>{en?'Artifacts':'Artefak'}</h3><p>{unknown}</p>{/if}
    </div></div>
  {:else if selected}<div class="dialog-body"><div class="od-stack g16"><span class="pill neutral">{selected.state}</span><code>{selected.branch}</code><code class="git-break">{selected.head_sha}</code><small>{en?'Observed':'Diamati'} · {new Date(selected.observed_at).toLocaleString(locale)}</small><p>GitHub · {unknown}</p></div></div>{/if}
  <div class="dialog-foot"><button class="btn secondary" on:click={()=>dialog.close()}>{en?'Close':'Tutup'}</button></div>
</dialog>
