<script lang="ts">
  import ScmBreadcrumb from './ScmBreadcrumb.svelte';
  import {onMount} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import {getScmConnection,recentRequests,type ScmConnection,type ScmRequest} from './lib/api/auth';

  export let projectId:string;
  export let projectName:string;
  export let locale:'en'|'id';
  export let requests:boolean;
  export let navigate:(route:string)=>void;

  let connection:ScmConnection|null=null;
  let rows:ScmRequest[]=[];
  let loading=true,failed=false,query='',state='',order='desc',page=1;
  let selected:ScmRequest|undefined;
  let dialog:HTMLDialogElement;
  $: en=locale==='en';
  $: heading=requests?(en?'Pull Requests':'Pull Request'):(en?'Repository':'Repositori');
  $: unknown=en?'Not verified':'Belum diverifikasi';
  $: search=en?'Search PRs, branches or issues':'Cari PR, branch, atau issue';
  $: columns=[heading,'Status',en?'Owner':'Pemilik',en?'Checks':'Pemeriksaan',en?'Review':'Tinjauan'];
  let states:Record<string,string>;
  $: states={requested:en?'Awaiting approval':'Menunggu persetujuan',open:en?'Open':'Terbuka',draft:en?'Draft':'Draf',changes:en?'Changes requested':'Perlu revisi',conflict:en?'Conflict':'Konflik',failed:en?'Failed':'Gagal',ready:en?'Ready to merge':'Siap digabung',merged:en?'Merged':'Digabungkan',closed:en?'Closed':'Ditutup',stale:en?'Stale':'Kedaluwarsa'};
  $: stateOptions=[['',en?'All statuses':'Semua status'],['open',en?'Open':'Terbuka'],['draft',en?'Draft':'Draf'],['changes',en?'Changes requested':'Perlu revisi'],['conflict',en?'Conflict':'Konflik'],['failed',en?'Failed':'Gagal'],['requested',en?'Awaiting approval':'Menunggu persetujuan'],['ready',en?'Ready to merge':'Siap digabung'],['merged',en?'Merged':'Digabungkan'],['closed',en?'Closed':'Ditutup']];
  $: roles=en?['Project Manager','Business Analyst','Software Architect','UI/UX Designer','Backend Developer','Frontend Developer','Database Engineer','QA Engineer','Security Engineer','DevOps Engineer','Code Reviewer','Technical Writer','Architect']:['Manajer Proyek','Analis Bisnis','Arsitek Perangkat Lunak','Desainer UI/UX','Pengembang Backend','Pengembang Frontend','Engineer Database','Engineer QA','Engineer Keamanan','Engineer DevOps','Peninjau Kode','Penulis Teknis','Arsitek'];
  $: filtered=rows.filter(r=>(!state||state===r.state)&&
    [r.issue_key,r.branch_name,r.head_sha,r.external_number?'#'+r.external_number:''].join(' ').toLowerCase().includes(query.trim().toLowerCase()));
  $: sorted=order==='desc'?filtered:[...filtered].reverse();
  $: pages=Math.ceil(sorted.length/12);
  async function load(){
    loading=true;failed=false;
    try{
      if(requests)rows=await recentRequests(projectId);
      else connection=await getScmConnection(projectId);
    }catch{failed=true;}
    finally{loading=false;}
  }
  onMount(()=>{void load();});
</script>

<ScmBreadcrumb {projectName} {navigate} {en} {heading}/>
<div class="git-work">
  <div class="page-heading od-row between wrap g16">
    <h1 tabindex="-1">{heading}</h1>
    <div class="od-cluster g12">
      {#if requests}
        <button class="btn primary" data-action="gitPickPR" disabled><Icon name="plus"/><span>{en?'Create pull request':'Buat pull request'}</span></button>
      {:else}
        <button class="btn primary" data-action="route" data-value="integrations" on:click={()=>navigate('integrations')}><Icon name="folder-plus"/><span>{en?'Connect project repository':'Siapkan repositori proyek'}</span></button>
      {/if}
    </div>
  </div>
  {#if loading}
    <div class="git-pending" role="status">{en?'Loading…':'Memuat…'}<span class="skeleton"></span></div>
  {:else if failed}
    <div class="notice danger od-row-top" role="alert"><Icon name="circle-x" size={18}/><div class="od-fill">
      {en?'Unable to read local records.':'Catatan lokal gagal dimuat.'}
      <button class="btn text-link" on:click={load}>{en?'Retry':'Coba lagi'}</button>
    </div></div>
  {:else}
    <div class="studio-alert"><div class="notice warning od-row-top"><Icon name="triangle-alert" size={18}/><div class="od-fill">
      {en?'GitHub status is unverified until a repository is connected.':'Hubungkan repositori proyek sebelum menautkan issue atau branch.'}
      <button class="btn text-link git-inline" data-action="route" data-value="integrations" on:click={()=>navigate('integrations')}><Icon name="settings-2"/><span>{en?'Configure':'Konfigurasi'}</span></button>
    </div></div></div>
    {#if requests}
      <div class="toolbar git-bar od-cluster">
        <label class="search"><Icon name="search" size={17}/><span class="sr">{search}</span><input type="search" id="git-query" placeholder={search} autocomplete="off" bind:value={query} on:input={()=>page=1}/></label>
        <label class="drop"><Icon name="list-filter" size={16}/><span class="sr">Status</span>
          <select id="git-filter-state" bind:value={state} on:change={()=>page=1}>{#each stateOptions as [key,name] (key)}<option value={key}>{name}</option>{/each}</select><Icon name="chevron-down" size={14}/>
        </label>
        <label class="drop"><Icon name="bot" size={16}/><span class="sr">{en?'Crew Member':'Crew Member'}</span><select disabled id="git-filter-agent"><option value="">{en?'All Crew Members':'Semua Crew Member'}</option>{#each roles as role (role)}<option value={role}>{role}</option>{/each}</select><Icon name="chevron-down" size={14}/></label>
        <label class="drop"><Icon name="arrow-down-up" size={16}/><span class="sr">{en?'Sort':'Urutkan'}</span>
          <select id="git-filter-order" bind:value={order} on:change={()=>page=1}><option value="desc">{en?'Newest first':'Terbaru dahulu'}</option><option value="asc">{en?'Oldest first':'Terlama dahulu'}</option></select><Icon name="chevron-down" size={14}/>
        </label>
      </div>
      <div id="git-list" aria-live="polite">
        {#if sorted.length}
          <div class="panel git-table" role="table" aria-label={heading} style="--cols:minmax(0,2.8fr) minmax(122px,1.25fr) minmax(120px,1.2fr) minmax(150px,1fr) minmax(105px,1fr)">
            <div class="git-row git-labels" role="row">{#each columns as col (col)}<div role="columnheader">{col}</div>{/each}</div>
            {#each sorted.slice((page-1)*12,page*12) as row (row.id)}
              <div class="git-row" role="row">
                <div role="cell" class="git-cell"><span class="git-caption"></span>
                  <button type="button" class="git-link od-row g12" data-action="prInfo" data-value={row.id} on:click={()=>{selected=row;dialog.showModal();}}>
                    <span class="git-symbol tone neutral"><Icon name="git-pull-request" size={19}/></span>
                    <span class="od-field g4"><strong>{row.external_number?'#'+row.external_number:row.issue_key}</strong><small>{row.branch_name} → {row.base_branch} · {new Date(row.created_at).toLocaleString(locale)}</small></span>
                  </button>
                </div>
                {#each columns.slice(1) as col,i (col)}<div role="cell" class="git-cell"><span class="git-caption">{col}</span>{#if i===0}<span class="pill neutral">{states[row.state]??unknown}</span>{:else}{unknown}{/if}</div>{/each}
              </div>
            {/each}
          </div>
          {#if pages>1}<div class="od-row center">
            <button class="ib" data-action="gitPage" disabled={page===1} aria-label={en?'Back':'Kembali'} on:click={()=>page--}><Icon name="chevron-left"/></button>
            <span class="num small">{page} / {pages}</span>
            <button class="ib" data-action="gitPage" disabled={page===pages} aria-label={en?'Next':'Berikutnya'} on:click={()=>page++}><Icon name="chevron-right"/></button>
          </div>{/if}
        {:else if rows.length}
          <div class="empty"><span class="tile-icon neutral"><Icon name="search" size={22}/></span><h3 aria-level="2">{en?'No results':'Tidak ada hasil'}</h3><p>{en?'Try another filter.':'Coba filter lain.'}</p>
            <button class="btn secondary" data-action="gitClear" on:click={()=>{query=state='';order='desc';page=1;}}><Icon name="rotate-ccw"/><span>{en?'Clear':'Atur ulang'}</span></button>
          </div>
        {:else}
          <div class="empty"><span class="tile-icon neutral"><Icon name="git-pull-request" size={22}/></span><h3 aria-level="2">{en?'No pull requests yet':'Belum ada pull request'}</h3><p>{en?'Start a task, then submit the Crew’s changes for review.':'Mulai tugas, lalu ajukan perubahan Crew untuk ditinjau.'}</p>
            <button class="btn text-link git-inline" data-action="route" data-value="kanban" on:click={()=>navigate('kanban')}><Icon name="kanban"/><span>{en?'Open Kanban':'Buka Kanban'}</span></button>
          </div>
        {/if}
      </div>
    {:else if !connection}
      <div class="empty"><span class="tile-icon neutral"><Icon name="folder-git-2" size={22}/></span><h3 aria-level="2">{en?'Connect the project repository before linking issues or branches.':'Siapkan repositori proyek sebelum menautkan issue atau branch.'}</h3><p>{en?'Connect the project repository with protected main/development branches. Issue creation is available after the repository is connected.':'Hubungkan repositori proyek dengan branch main/development terlindungi. Pembuatan issue tersedia setelah repositori terhubung.'}</p></div>
    {:else}
      {@const repo=connection.repository_owner+'/'+connection.repository_name}
      <div class="od-stack g16">
        <div class="od-row between wrap g12"><span class="git-strip"><Icon name="folder-git-2" size={18}/><code>{repo}</code></span><div class="git-strip"><Icon name="refresh-cw" size={15}/>{unknown}</div></div>
        <div class="git-grid">
          <div class="od-stack g16">
            <section class="panel git-files"><div class="panel-head"><h2><Icon name="folder-open" size={18}/>{en?'Files':'Berkas'}</h2></div>
              <div class="empty"><span class="tile-icon neutral"><Icon name="cloud-off" size={22}/></span><h3>{en?'No verified snapshot':'Belum ada snapshot terverifikasi'}</h3><p>{en?'Files and README require repository read access.':'Berkas dan README memerlukan akses baca repositori.'}</p></div>
            </section>
          </div>
          <div class="od-stack g16">
            <section class="panel git-panel"><div class="panel-head"><h2>{repo}</h2></div><div class="od-stack g16">
              <div class="git-strip"><span class="pill neutral">{unknown}</span></div><p class="secondary-text">{connection.actor_login}</p>
              <div class="git-stats">{#each [['issues',en?'Open issues':'Issue terbuka'],['branches',en?'Branches':'Branch'],['pull-requests',en?'Open PRs':'PR terbuka']] as stat (stat[0])}
                <button data-action="route" data-value={stat[0]} on:click={()=>navigate(stat[0]!)}><strong>—</strong><small>{stat[1]}</small></button>
              {/each}</div>
            </div></section>
            <section class="panel git-panel"><div class="panel-head"><h2>{en?'Branch rules':'Aturan branch'}</h2></div>
              {#each [connection.default_branch,connection.integration_branch] as branch (branch)}
                <button class="git-line" data-action="gitBranch" disabled><Icon name="git-branch" size={17}/><span class="od-field g4"><strong><code>{branch}</code></strong><small>{branch==='main'?(en?'Production':'Produksi'):(en?'Development':'Pengembangan')}</small></span><span class="pill neutral">{unknown}</span></button>
              {/each}
            </section>
            <section class="panel git-panel"><div class="panel-head"><h2>{en?'Recent commits':'Commit terbaru'}</h2></div><p class="secondary-text">{unknown}</p></section>
          </div>
        </div>
      </div>
    {/if}
  {/if}
</div>
<dialog bind:this={dialog} aria-labelledby="pr-title">
  <div class="dialog-head"><h2 id="pr-title">{selected?.issue_key} · {heading}</h2><DialogClose {en} /></div>
  {#if selected}<div class="dialog-body"><div class="od-stack g16"><code>{selected.branch_name} → {selected.base_branch}</code><code>{selected.head_sha}</code><p>{states[selected.state]} · {new Date(selected.created_at).toLocaleString(locale)}</p></div></div>{/if}
  <div class="dialog-foot"><button class="btn secondary" on:click={()=>dialog.close()}>{en?'Close':'Tutup'}</button></div>
</dialog>
