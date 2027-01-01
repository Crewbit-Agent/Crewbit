<script lang="ts">
  import {onMount} from 'svelte';
  import Icon from './Icon.svelte';
  import {executionLogs,projectCrew,resourceSnapshot,type CrewRef,type Project,type ExecutionLog,type ResourceSnapshot} from './lib/api/auth';
  export let logs:boolean;
  export let projects:Project[];
  export let initial:string|undefined;
  export let locale:'en'|'id';
  let project=initial??'', query='', level='', expanded='';
  let advanced=false, date='';
  let crew='', members:CrewRef[]=[];
  $: resetLabel=en?'Reset filters':'Reset filter';
  function localDay(timestamp:number){
    const day=new Date(timestamp);
    return [day.getFullYear(),String(day.getMonth()+1).padStart(2,'0'),String(day.getDate()).padStart(2,'0')].join('-');
  }
  let live=false, loading=false, failed=false, generation=0, page=1;
  let events:ExecutionLog[]=[];
  let sample:ResourceSnapshot|undefined;
  let samples:ResourceSnapshot[]=[];
  $: queueTitle=en?'Queue history':'Riwayat antrean';
  $: guardSteps=en
    ? ['Threshold reached','Resource guard','Concurrency reduction','Queue management','Resource recovery','Normal execution']
    : ['Ambang tercapai','Resource guard','Pengurangan konkurensi','Manajemen antrean','Pemulihan resource','Eksekusi normal'];
  $: memory=en?'Memory':'Memori';
  $: maximum=Math.max(6,...samples.map(row=>row.queued));
  $: step=606/Math.max(1,samples.length);
  $: barWidth=Math.max(3,Math.min(18,step*.58));
  const y=(value:number,max:number)=>14+(1-value/max)*154;
  const severity=(row:ExecutionLog)=>row.status==='failed'?'error':row.status==='paused'?'warn':'info';
  const per=20;
  $: en=locale==='en';
  $: unavailable=en?'Unavailable':'Tidak tersedia';
  $: states=en?{queued:'Queued',running:'Running',failed:'Failed',paused:'Paused',succeeded:'Succeeded'}:
    {queued:'Dalam antrean',running:'Berjalan',failed:'Gagal',paused:'Dijeda',succeeded:'Berhasil'};
  $: filtered=events.filter(r=>(!date||localDay(r.occurred_at)===date)&&(!level||severity(r)===level)&&
    [r.job_id,r.sequence,r.status,states[r.status],r.crew_name??''].join(' ').toLowerCase().includes(query.trim().toLowerCase()));
  $: polling=live&&!expanded&&page===1;
  $: pages=Math.max(1,Math.ceil(filtered.length/per));
  $: current=Math.min(page,pages);
  $: title=logs?(en?'Execution logs':'Log eksekusi'):(en?'Resource Monitor':'Monitor Resource');
  $: timestampFormat=new Intl.DateTimeFormat(locale,{day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'});
  $: void selectProject(project);

  // a Crew Member belongs to the project it was listed for, so changing project clears the filter
  async function selectProject(id:string){
    crew='';members=[];
    void refresh(id,true);
    if(!logs||!id)return;
    try{const found=await projectCrew(id);if(id===project)members=found;}catch{/* the filter stays disabled */}
  }
  function selectCrew(){page=1;expanded='';void refresh(project);}

  async function refresh(id:string,reset=false){
    const ticket=++generation;
    if(reset){events=[];page=1;expanded='';live=false;}
    failed=false;
    loading=!logs||!!id;
    if(!loading)return;
    try{
      if(logs){
        const rows=await executionLogs(id,crew);
        if(ticket===generation){events=rows;if(!rows.some(r=>r.sequence===expanded))expanded="";}
      }else{
        const result=await resourceSnapshot();
        if(ticket===generation){
          sample=result;
          samples=[...samples.slice(-47),result];
        }
      }
    }catch{
      if(ticket===generation){failed=true;events=[];sample=undefined;live=false;}
    }finally{
      if(ticket===generation)loading=false;
    }
  }
  onMount(()=>{
    const timer=setInterval(()=>{
      if(polling&&!loading&&!document.hidden)void refresh(project);
    },15000);
    return ()=>clearInterval(timer);
  });
  function resetFilters(){const narrowed=!!crew;date='';query='';level='';crew='';page=1;expanded='';if(narrowed)void refresh(project);}
  function download(){
    const rows=filtered.map(r=>[r.sequence,r.occurred_at,r.status,r.attempts,
      /^[a-z0-9][a-z0-9-]{0,127}$/i.test(r.job_id)?r.job_id:'[redacted]'].join(','));
    const a=document.createElement('a');
    a.href=URL.createObjectURL(new Blob([['sequence,unix_ms,status,attempts,job_id',...rows].join('\r\n')],{type:'text/csv'}));
    a.download='execution.csv';
    a.click();
    setTimeout(()=>URL.revokeObjectURL(a.href),1000);
  }
</script>

<div class="mon-page aw-page">
  <div class="page-heading od-cluster between g12">
    <div class="od-row g12"><h1 tabindex="-1">{title}</h1></div>
    <div class="od-cluster g8">
      {#if logs}
        <span class="pill neutral"><Icon name={live?'activity':'pause'} size={14}/>{polling?'15 s':en?'Paused':'Dijeda'}</span>
        <button class="btn secondary" data-action="lgToggle" disabled={!project} on:click={()=>{live=!live;if(live){expanded='';page=1;void refresh(project);}}}><Icon name={live?'pause':'play'}/><span>{live?(en?'Pause log stream':'Jeda stream log'):(en?'Resume log stream':'Lanjutkan stream log')}</span></button>
        <button class="btn secondary" data-action="lgExport" disabled={!filtered.length} on:click={download}><Icon name="download"/><span>{en?'Export CSV':'Ekspor CSV'}</span></button>
      {:else}
        <span class="pill neutral"><Icon name="wifi-off" size={14}/>Offline</span>
        <button class="btn secondary" data-action="rsPerf" disabled><Icon name="activity"/><span>{en?'Performance mode':'Mode performa'}: {en?'Disabled':'Nonaktif'}</span></button>
        <button class="btn secondary" data-action="rsThresholds" disabled><Icon name="sliders-horizontal"/><span>{en?'Thresholds':'Ambang'}</span></button>
      {/if}
    </div>
  </div>
  {#if failed}<p role="alert">{unavailable} <button class="btn secondary" on:click={()=>refresh(project)}>{en?'Retry':'Coba lagi'}</button></p>{/if}
  {#if logs}
    <p class="mon-page-desc">{en?'Search and inspect structured execution events across Crew, workflows and providers.':'Cari dan periksa peristiwa eksekusi terstruktur dari Crew, workflow, dan provider.'}</p>
    <div id="lg-summary"><div class="lg-summary">
      <div class="lg-stat panel"><small>{en?'Visible events':'Peristiwa terlihat'}</small><b class="num">{filtered.length}</b></div>
      <div class="lg-stat panel"><small>{en?'Warnings':'Peringatan'}</small><b class="num tone warning">{filtered.filter(r=>severity(r)==='warn').length}</b></div>
      <div class="lg-stat panel"><small>{en?'Errors & critical':'Error & kritis'}</small><b class="num tone danger">{filtered.filter(r=>severity(r)==='error').length}</b></div>
      <div class="lg-stat panel"><small>{en?'Stream state':'Status stream'}</small><b class="lg-stream-b"><span class="mon-dot" class:warning={!polling} class:success={polling}></span>{polling?(en?'Log stream live':'Stream log langsung'):(en?'Log stream paused':'Stream log dijeda')}</b><small>{events[0]?(en?'Latest event':'Peristiwa terbaru')+': '+new Date(events[0].occurred_at).toLocaleTimeString(locale):''}</small></div>
    </div></div>
    <section class="mon-block" aria-labelledby="lg-feed-title">
      <div class="mon-section-head"><h2 id="lg-feed-title">{en?'Event feed':'Daftar peristiwa'}</h2></div>
      <div class="toolbar mon-toolbar lg-toolbar"><div class="mon-filterbar">
        <label class="search"><Icon name="search" size={17}/><span class="sr">{en?'Search':'Cari'}</span><input type="search" id="lg-q" placeholder={en?'Search message, task, correlation ID or field':'Cari pesan, tugas, correlation ID, atau field'} bind:value={query} on:input={()=>{page=1;expanded='';}}/></label>
        <label class="drop"><Icon name="list-filter" size={16}/><span class="sr">Level</span><select id="lg-level" bind:value={level} on:change={()=>{page=1;expanded='';}}><option value="">{en?'All levels':'Semua tingkat'}</option>{#each ['info','warn','error'] as l (l)}<option value={l}>{l}</option>{/each}</select><Icon name="chevron-down" size={14}/></label>
        <label class="drop"><Icon name="layers" size={16}/><span class="sr">{en?'All sources':'Semua sumber'}</span><select id="lg-source" disabled title={unavailable}><option>{en?'All sources':'Semua sumber'}</option></select><Icon name="chevron-down" size={14}/></label>
        <label class="drop"><Icon name="folder" size={16}/><span class="sr">{en?'Project':'Proyek'}</span><select id="lg-project" bind:value={project}><option value="" disabled>{en?'Select project':'Pilih proyek'}</option>{#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select><Icon name="chevron-down" size={14}/></label>
        <label class="drop"><Icon name="bot" size={16}/><span class="sr">{en?'All Crew Members':'Semua Crew Member'}</span><select id="lg-agent" bind:value={crew} on:change={selectCrew} disabled={!members.length} title={members.length?undefined:unavailable}><option value="">{en?'All Crew Members':'Semua Crew Member'}</option>{#each members as m (m.id)}<option value={m.id}>{m.name}</option>{/each}</select><Icon name="chevron-down" size={14}/></label>
        <label class="drop"><Icon name="network" size={16}/><span class="sr">{en?'All providers':'Semua provider'}</span><select id="lg-provider" disabled title={unavailable}><option>{en?'All providers':'Semua provider'}</option></select><Icon name="chevron-down" size={14}/></label>
        <button type="button" class="btn secondary compact" data-action="lgAdv" aria-expanded={advanced} on:click={()=>advanced=!advanced}>
          <Icon name="sliders-horizontal" size={16}/><span>{advanced?(en?'Hide advanced filters':'Sembunyikan filter lanjutan'):(en?'Advanced filters':'Filter lanjutan')}</span>
        </button>
        <button class="btn quiet compact" data-action="lgReset" on:click={resetFilters}><Icon name="rotate-ccw" size={16}/><span>{resetLabel}</span></button>
      </div>
      {#if advanced}
        <div class="lg-advanced panel">
          <label class="od-field g4"><span>{en?'Task':'Tugas'}</span><input id="lg-task" type="search" disabled placeholder={unavailable}/></label>
        <label class="drop"><Icon name="workflow" size={16}/><span class="sr">{en?'Workflow':'Alur kerja'}</span><select id="lg-workflow" disabled title={unavailable}><option>{en?'Workflow':'Alur kerja'}</option></select><Icon name="chevron-down" size={14}/></label>
          <label class="od-field g4"><span>{en?'Exact date':'Tanggal'}</span><input id="lg-date" type="date" bind:value={date} on:input={()=>{page=1;expanded='';}}/></label>
        <label class="drop"><Icon name="archive" size={16}/><span class="sr">{en?'Retention':'Retensi'}</span><select id="lg-retention" disabled title={unavailable}><option>{en?'Retention':'Retensi'}</option></select><Icon name="chevron-down" size={14}/></label>
        </div>
      {/if}
      </div>
      <div class="lg-results" id="lg-results" aria-live="off">
        {#if !project}<p>{en?'Select project':'Pilih proyek'}</p>
        {:else if loading&&!events.length}<p role="status">{en?'Loading…':'Memuat…'}</p>
        {:else if filtered.length}
          <div class="lg-list">
            {#each filtered.slice((current-1)*per,current*per) as row (row.sequence)}
              {@const open=expanded===row.sequence}
              <article class={'lg-row panel lg-'+severity(row)} class:open data-log={row.sequence}>
                <button type="button" class="lg-main" data-action="lgRow" data-value={row.sequence} aria-expanded={open} on:click={()=>expanded=open?'':row.sequence}>
                  <span class="lg-time num">{new Date(row.occurred_at).toLocaleTimeString(locale)}<small>{new Date(row.occurred_at).toLocaleDateString(locale)}</small></span>
                  <span class="lg-lv"><span class="pill neutral">{severity(row)}</span></span>
                  <span class="lg-src">SQLite</span>
                  <span class="lg-msg"><strong>{states[row.status]}</strong><small><span class="mono">{row.job_id}</span></small></span>
                  <span class="lg-chev"><Icon name={open?'chevron-up':'chevron-down'} size={17}/></span>
                </button>
                {#if open}<div class="lg-detail"><div class="lg-detail-grid"><span><small>ID</small><strong>{row.sequence}</strong></span><span><small>{en?'Attempts':'Percobaan'}</small><strong>{row.attempts}</strong></span>{#if row.crew_name}<span><small>Crew Member</small><strong>{row.crew_name}</strong></span>{/if}</div></div>{/if}
              </article>
            {/each}
          </div>
          <div class="lg-pager">
            <button class="btn secondary compact" data-action="lgPage" disabled={current===1} on:click={()=>{expanded='';page=current-1;}}><Icon name="chevron-left" size={16}/><span>{en?'Previous':'Sebelumnya'}</span></button>
            <span class="num meta">{current} / {pages}</span>
            <button class="btn secondary compact" data-action="lgPage" disabled={current===pages} on:click={()=>{expanded='';page=current+1;}}><span>{en?'Next':'Berikutnya'}</span><Icon name="chevron-right" size={16}/></button>
          </div>
        {:else if !failed}<div class="empty"><span class="tile-icon neutral"><Icon name="logs" size={22}/></span><h3>{en?'No log entries match':'Tidak ada log yang cocok'}</h3>
          <p>{en?'Broaden the filters or clear them to inspect recent activity.':'Perluas filter atau hapus untuk melihat aktivitas terbaru.'}</p>
          <button class="btn secondary" data-action="lgReset" on:click={resetFilters}><Icon name="rotate-ccw"/><span>{resetLabel}</span></button>
        </div>{/if}
      </div>
    </section>
  {:else}
    <p class="mon-page-desc">{en?'Monitor stored job counts and the logical size of the SQLite database across all projects. Running jobs may include expired leases.':'Pantau jumlah pekerjaan tersimpan dan ukuran SQLite di semua proyek. Pekerjaan berjalan bisa mencakup sewa kedaluwarsa.'}</p>
    <div class="mon-toolbar rs-toolbar">
      <span class="meta"><Icon name="wifi-off" size={15}/> SQLite · {en?'Logical size excluding WAL':'Ukuran logis tanpa WAL'}: {sample?sample.database_bytes.toLocaleString(locale)+' B':'—'} · {en?'Last sample':'Sampel terakhir'}: {sample?new Date(sample.sampled_at).toLocaleString(locale,{dateStyle:'long',timeStyle:'long'}):'—'}</span>
      <div class="aw-cluster">
        <span class="pill neutral"><Icon name="wifi-off" size={14}/>{en?'Resource pressure':'Tekanan resource'}: {unavailable}</span>
        <button class={live?'btn quiet compact':'btn primary compact'} data-action="rsConnect" disabled={loading} on:click={()=>{live=!live;if(live)void refresh(project);}}>
          <Icon name={live?'pause':'play'} size={16}/><span>{live?(en?'Pause':'Jeda'):(en?'Resume':'Lanjutkan')}</span>
        </button>
      </div>
    </div>
    <div id="rs-body">
      {#if sample}
        <div class="rs-offline">
          <div class="notice warning od-row-top">
            <Icon name="wifi-off" size={18}/>
            <div class="od-fill">
              <strong>{en?'Host telemetry unavailable · showing stored data only':'Telemetri host tidak tersedia · hanya data tersimpan'}</strong><br/>
              <span>{en?'Refresh to update job counts and the SQLite database size.':'Penyegaran hanya memperbarui jumlah pekerjaan dan ukuran SQLite.'}</span>
            </div>
          </div>
          <button class="btn secondary compact" data-action="rsRefresh" disabled={loading} on:click={()=>refresh(project)}>
            <Icon name="refresh-cw" size={16}/><span>{en?'Refresh sample':'Perbarui sampel'}</span>
          </button>
        </div>
        <div class="mon-kpis four rs-kpis">
          {#each [
            {label:'CPU',icon:'cpu',detail:en?'Load average':'Beban rata-rata'},
            {label:memory,icon:'layers',detail:en?'Memory and swap usage':'Memori dan swap'},
            {label:'Disk',icon:'box',detail:en?'Used and total space':'Ruang terpakai dan total'}
          ] as metric (metric.icon)}
            <div class="mon-kpi panel">
              <span class="tile-icon neutral"><Icon name={metric.icon} size={19}/></span>
              <div>
                <small>{metric.label}</small><b class="num">—</b>
                <span>{metric.detail}: {unavailable}</span>
                <div class="rs-meter" aria-hidden="true"><div class="progress"></div></div>
              </div>
            </div>
          {/each}
          <div class="mon-kpi panel">
            <span class="tile-icon neutral"><Icon name="list" size={19}/></span>
            <div>
              <small>{en?'Concurrency & queue':'Konkurensi & antrean'}</small>
              <b class="num">— / —</b>
              <span>{states.running} {sample.running} · {en?'Waiting':'Menunggu'} {sample.queued} · {en?'Paused / held':'Ditahan'} {sample.paused}</span>
              <small>{en?'Metrics stream disconnected · showing stored job counts':'Stream metrik terputus · menampilkan jumlah tersimpan'}</small>
            </div>
          </div>
        </div>
        <div class="rs-main-grid">
          <section class="panel mon-pad rs-chart-panel">
            <div class="od-row between g8 wrap">
              <div><h2>{en?'Resource history · 24 hours':'Riwayat resource · 24 jam'}</h2><small>{en?'Host telemetry unavailable · This server does not provide historical CPU or memory usage readings.':'Telemetri host tidak tersedia · Server tidak menyediakan riwayat CPU dan memori.'}</small></div>
              <div class="us-legend"><span><i class="us-swatch input"></i>CPU</span><span><i class="us-swatch cached"></i>{memory}</span></div>
            </div>
            <div class="rs-stale">
              <svg class="us-chart rs-chart" viewBox="0 0 660 196" role="img" aria-label={`CPU & ${memory}: ${unavailable}`}>
                <title>CPU &amp; {memory}: {unavailable}</title>
                {#each [0,25,50,75,100] as value (value)}
                  <line x1="40" x2="646" y1={y(value,100)} y2={y(value,100)} class="us-grid-line"/>
                  <text x="33" y={y(value,100)+4} text-anchor="end" class="us-axis">{value}%</text>
                {/each}
              </svg>
            </div>
          </section>
          <section class="panel mon-pad rs-chart-panel">
            <div class="od-row between g8 wrap">
              <div><h2>{queueTitle}</h2><small>{en?'Samples since opening this page':'Sampel sejak halaman dibuka'} · {samples.length}/48</small></div>
            </div>
            <div class={sample?'rs-stale':''}>
              <svg class="us-chart rs-chart" viewBox="0 0 660 196" role="img" aria-label={queueTitle}>
                <title>{queueTitle}</title>
                {#each [0,Math.round(maximum/2),maximum] as value (value)}
                  <line x1="40" x2="646" y1={y(value,maximum)} y2={y(value,maximum)} class="us-grid-line"/>
                  <text x="33" y={y(value,maximum)+4} text-anchor="end" class="us-axis">{value}</text>
                {/each}
                {#each samples as row,i (row)}
                  {#if row.queued>0}
                    <rect x={40+step*i+(step-barWidth)/2} y={y(row.queued,maximum)} width={barWidth} height={168-y(row.queued,maximum)} rx="2" class="rs-qbar">
                      <title>{timestampFormat.format(row.sampled_at)} · {row.queued}</title>
                    </rect>
                  {/if}
                {/each}
              </svg>
            </div>
          </section>
        </div>
        <section class="panel mon-pad rs-guard neutral">
          <div class="od-row between g12 wrap">
            <div>
              <h2 id="rs-guard-title"><Icon name="shield" size={19}/> {en?'Resource protection lifecycle':'Siklus perlindungan resource'}</h2>
              <small>{en?'This server does not report guard state.':'Server ini tidak melaporkan status guard.'}</small>
            </div>
            <div class="aw-cluster"><span class="pill neutral">{unavailable}</span></div>
          </div>
          <ol class="mon-flow" aria-labelledby="rs-guard-title">
            {#each guardSteps as step,i (step)}
              <li class="todo"><span class="mon-flow-n">{i+1}</span><span>{step}</span></li>
            {/each}
          </ol>
          <div class="od-row between g12 wrap rs-guard-foot">
            <div class="aw-cluster">
              <button class="btn secondary compact" data-action="rsSpike" disabled><Icon name="zap" size={16}/><span>{en?'Simulate load spike':'Simulasikan lonjakan beban'}</span></button>
              <button class="btn quiet compact" data-action="rsCleanup" disabled><Icon name="trash-2" size={16}/><span>{en?'Safe cleanup':'Pembersihan aman'}</span></button>
            </div>
            <span class="meta"><Icon name="workflow" size={14}/> {en?'Stored job counts include expired leases.':'Jumlah pekerjaan tersimpan mencakup sewa kedaluwarsa.'}</span>
          </div>
          <div class="meta">{en?'Thresholds and automatic protection':'Ambang batas dan perlindungan otomatis'}: {unavailable}</div>
        </section>
        <section class="panel mon-pad rs-break">
          <h2>{en?'Host & Engine breakdown':'Rincian host & Engine'}</h2>
          <div class="rs-kv-grid">
            <div>
              <div class="rs-kv-row"><span>{en?'Crewbit backend':'Backend Crewbit'}</span><b><span class="num">—</span></b></div>
              <div class="rs-kv-row"><span>{en?'Hermes Engine':'Engine Hermes'}</span><b><span class="num">—</span></b></div>
              <div class="rs-kv-row">
                <span>{en?'SQLite database':'Database SQLite'}</span>
                <b><span class="num">{sample.database_bytes.toLocaleString(locale)} B · {en?'excluding WAL':'tanpa WAL'}</span></b>
              </div>
            </div>
            <div>
              {#each (en?['Git worktrees','Log storage','Build cache']:['Worktree Git','Penyimpanan log','Cache build']) as label (label)}
                <div class="rs-kv-row"><span>{label}</span><b><span class="num">—</span></b></div>
              {/each}
            </div>
          </div>
          <div class="rs-workers">
            <div class="od-row between g8 wrap">
              <h3>{en?'Worker status':'Status worker'}</h3>
              <small class="meta">{sample.engines.length?(en?'Running Engines, sampled with this page.':'Engine yang berjalan, disampel bersama halaman ini.'):(en?'No Engine is running.':'Tidak ada Engine yang berjalan.')}</small>
            </div>
            <div class="rs-worker-grid">
              {#each sample.engines as e (e.execution_id)}
                <div class="rs-worker" data-rs-engine={e.execution_id}>
                  <span class="tile-icon neutral"><Icon name="server" size={17}/></span>
                  <div class="od-field od-fill g2">
                    <strong>{e.crew_name}</strong>
                    <small>{e.engine_kind==='codex'?'Codex':'OpenCode'} · {e.processes===null?(en?'Usage unavailable':'Pemakaian tidak tersedia'):`${e.processes} ${en?(e.processes===1?'process':'processes'):'proses'} · ${((e.memory_bytes??0)/1048576).toLocaleString(locale,{maximumFractionDigits:0})} MiB · CPU ${(e.cpu_percent??0).toLocaleString(locale,{maximumFractionDigits:1})}%`}</small>
                  </div>
                  <span class="pill neutral">{states.running}</span>
                </div>
              {:else}
              <div class="rs-worker">
                <span class="tile-icon neutral"><Icon name="server" size={17}/></span>
                <div class="od-field od-fill g2">
                  <strong>{en?'Worker telemetry':'Telemetri worker'}</strong>
                  <small>{en?'No Engine or queue worker telemetry is reported by this server.':'Server ini tidak melaporkan telemetri worker Engine atau antrean.'}</small>
                </div>
                <span class="pill neutral">{unavailable}</span>
              </div>
              {/each}
            </div>
          </div>
        </section>
        <details class="us-table-details">
          <summary><Icon name="rows-3" size={15}/> {en?'View latest resource samples':'Lihat sampel resource terbaru'}</summary>
          <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard scrolling of the sample table) -->
          <div class="mon-table-wrap" role="region" aria-label={queueTitle} tabindex="0">
            <table class="mon-table">
              <thead><tr><th>{en?'Sample':'Sampel'}</th><th>CPU</th><th>{memory}</th><th>{queueTitle}</th><th>{en?'Network':'Jaringan'}</th></tr></thead>
              <tbody>
                {#each samples.slice(-10) as row (row)}
                  <tr><td>{timestampFormat.format(row.sampled_at)}</td><td class="num">—</td><td class="num">—</td><td class="num">{row.queued}</td><td class="num">—</td></tr>
                {/each}
              </tbody>
            </table>
          </div>
        </details>
      {:else if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>{/if}
    </div>
  {/if}
</div>
