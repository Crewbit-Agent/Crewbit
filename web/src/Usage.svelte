<script lang="ts">
  import Icon from './Icon.svelte';
  import {projectCrew, projectUsage, type CrewRef, type Project, type UsageTotal} from './lib/api/auth';
  export let locale: 'en'|'id';
  export let projects: Project[];
  export let initial: string|undefined;
  let project = initial ?? '';
  let crew = '', members: CrewRef[] = [], membersOf = '';
  let rows: UsageTotal[] = [];
  let loading = false, failed = false, generation = 0;
  $: en = locale === 'en';
  $: unavailable=en?'Unavailable':'Belum tersedia';
  $: budgetTitle=en?'Budget protection':'Perlindungan anggaran';
  $: if (project) void load(project, project === membersOf ? crew : '');
  $: input = rows.reduce((n,r)=>n+BigInt(r.input_tokens),0n);
  $: output = rows.reduce((n,r)=>n+BigInt(r.output_tokens),0n);
  $: tokens = input + output;
  $: count = rows.reduce((n,r)=>n+r.requests,0);
  $: currencies = [...new Set(rows.map(r=>r.currency))];
  $: total = currencies.length===1 && currencies[0] && rows.every(r=>r.consumed_units!==null)
    ? money(rows.reduce((n,r)=>n+BigInt(r.consumed_units!),0n).toString(),currencies[0],locale) : '—';

  async function load(id:string, member:string) {
    const current = ++generation;
    if (id !== membersOf) { crew = ''; members = []; membersOf = id; }
    loading = true;
    failed = false;
    rows = [];
    try {
      const [result, found] = await Promise.all([projectUsage(id, member), projectCrew(id)]);
      if (current === generation) { rows = result; members = found; }
    } catch {
      if (current === generation) failed = true;
    } finally {
      if (current === generation) loading = false;
    }
  }

  function money(units:string|null,currency:string|null,lang:string) {
    if (units===null || !currency) return '—';
    const digits=units.padStart(7,'0');
    return currency+' '+BigInt(digits.slice(0,-6)).toLocaleString(lang)+(lang==='id'?',':'.')+digits.slice(-6);
  }

  function download() {
    const lines=['source,currency,cost_micros,input_tokens,output_tokens,requests',
      ...rows.map(r=>[r.pricing_source,r.currency,r.consumed_units,r.input_tokens,r.output_tokens,r.requests].join(','))];
    const link=document.createElement('a');
    link.href=URL.createObjectURL(new Blob([lines.join('\r\n')],{type:'text/csv'}));
    link.download='usage-summary.csv';
    link.click();
    setTimeout(()=>URL.revokeObjectURL(link.href),1000);
  }
</script>

<div class="mon-page aw-page">
  <div class="page-heading od-cluster between g12">
    <div class="od-row g12"><h1 tabindex="-1">{en?'Token & Cost':'Token & Biaya'}</h1></div>
    <div class="od-cluster g8">
      <span class="pill neutral"><Icon name="wifi-off" size={14}/>{en?'Stream off':'Stream nonaktif'}</span>
      <button class="btn secondary" data-action="usExport" disabled={!rows.length||!project} on:click={download}><Icon name="download"/><span>{en?'Export CSV':'Ekspor CSV'}</span></button>
    </div>
  </div>
  <p class="mon-page-desc">{en?'Estimated usage and cost from the local usage ledger. Costs are estimates, not provider invoices.':'Perkiraan pemakaian dan biaya dari ledger proyek lokal. Biaya adalah estimasi, bukan tagihan provider.'}</p>
  <div class="toolbar mon-toolbar us-toolbar"><div class="mon-filterbar us-filterbar">
    <div class="segments" role="group" aria-label={en?'Date range':'Rentang tanggal'}>
      {#each ([['today','sun','Today','Hari ini'],['7d','calendar-days','Weekly','Mingguan'],['30d','calendar-range','Monthly','Bulanan'],['custom','calendar-range','Custom','Kustom']] as const) as [key,icon,english,indo] (key)}
        <button type="button" data-action="usRange" data-value={key} disabled aria-pressed="false" title={unavailable}><Icon name={icon} size={17}/><span>{en?english:indo}</span></button>
      {/each}
    </div>
    <label class="drop"><Icon name="folder" size={16}/><span class="sr">{en?'Project':'Proyek'}</span>
      <select id="us-project" bind:value={project}>
        <option disabled value="">{en?'Select a project':'Pilih proyek'}</option>
        {#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </select><Icon name="chevron-down" size={14}/>
    </label>
    <label class="drop"><Icon name="bot" size={16}/><span class="sr">{en?'All Crew Members':'Semua Crew Member'}</span>
      <select id="us-agent" bind:value={crew} disabled={!members.length} title={members.length?undefined:unavailable}>
        <option value="">{en?'All Crew Members':'Semua Crew Member'}</option>
        {#each members as m (m.id)}<option value={m.id}>{m.name}</option>{:else}<option disabled value="-">{en?'No Crew Member data':'Crew Member belum tersedia'}</option>{/each}
      </select><Icon name="chevron-down" size={14}/>
    </label>
    {#each ([['provider','network','All providers','Semua provider'],['role','git-fork','All Brains','Semua Brain']] as const) as [key,icon,english,indo] (key)}
      <label class="drop"><Icon name={icon} size={16}/><span class="sr">{en?english:indo}</span>
        <select id={'us-'+key} disabled title={unavailable}>
          <option>{en?english:indo}</option>
          {#if key==='provider' && en}<option disabled>No provider info</option>{/if}
        </select><Icon name="chevron-down" size={14}/>
      </label>
    {/each}
    <button class="btn quiet compact" data-action="usReset" disabled={!project||loading} on:click={()=>load(project,crew)}><Icon name="rotate-ccw" size={16}/><span>{en?'Reload usage data':'Muat ulang data'}</span></button>
  </div></div>
  <div id="us-body">
    {#if !project}<p>{en?'Select a project to view usage.':'Pilih proyek untuk melihat pemakaian.'}</p>
    {:else if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if failed}<p role="alert">{en?'Usage unavailable':'Pemakaian tidak tersedia'}</p>
    {:else}
      <div class="mon-kpis four">
        <div class="mon-kpi panel"><span class="tile-icon info"><Icon name="wallet" size={18}/></span><div><small>{en?'Total tokens · All dates with recorded usage':'Total token · Semua tanggal pemakaian'}</small><b class="num">{tokens.toLocaleString(locale)}</b><span>{input.toLocaleString(locale)} input · {output.toLocaleString(locale)} output</span></div></div>
        <div class="mon-kpi panel"><span class="tile-icon warning"><Icon name="wallet" size={18}/></span><div><small>{en?'Estimated cost':'Estimasi biaya'}</small><b class="num">{total}</b><span>{en?'Estimate · not an invoice':'Estimasi · bukan tagihan'} · {count} {en?'requests':'request'}</span></div></div>
        <div class="mon-kpi panel"><span class="tile-icon planned"><Icon name="database" size={18}/></span><div><small>{en?'Cached tokens':'Token cached'}</small><b class="num">—</b><span>{en?'No cached-token data available':'Data token cached tidak tersedia'}</span></div></div>
        <div class="mon-kpi panel"><span class="tile-icon mint"><Icon name="circle-check-big" size={18}/></span><div><small>{en?'Avg. per completed task':'Rata-rata per tugas selesai'}</small><b class="num">—</b><span>{en?'No completed task in this range':'Tidak ada tugas selesai di rentang ini'}</span></div></div>
      </div>
      {#if !count}
        <div class="panel mon-pad"><div class="empty"><span class="tile-icon neutral"><Icon name="chart-column" size={22}/></span><h3>{en?'No usage records in this range':'Tidak ada catatan pemakaian di rentang ini'}</h3>
          <p>{en?'Select another project or refresh to check for new usage records.':'Pilih proyek lain atau muat ulang untuk memeriksa catatan pemakaian baru.'}</p>
          <button class="btn secondary" on:click={()=>load(project,crew)}><Icon name="rotate-ccw"/><span>{en?'Reload usage data':'Muat ulang data'}</span></button>
        </div></div>
      {:else}
        <div class="us-main-grid"><section class="panel mon-pad us-break">
          <div class="od-row between g12 wrap"><div><h2>{en?'Usage breakdown':'Rincian pemakaian'}</h2><small>{en?'Separate currencies; — means unavailable.':'Mata uang terpisah; — berarti belum tersedia.'}</small></div></div>
          <div class="mon-table-wrap"><table class="mon-table"><thead><tr><th>{en?'Source':'Sumber'}</th><th>Input</th><th>Output</th><th>{en?'Cost':'Biaya'}</th></tr></thead>
            <tbody>{#each rows as row (row.pricing_source+row.currency)}
              <tr><td data-label={en?'Source':'Sumber'}>{row.pricing_source==='provider'?'Provider':en?'Owner import':'Impor pemilik'}</td><td data-label="Input">{row.input_tokens}</td><td data-label="Output">{row.output_tokens}</td><td data-label={en?'Cost':'Biaya'}>{money(row.consumed_units,row.currency,locale)}</td></tr>
            {/each}</tbody>
          </table></div>
        </section></div>
      {/if}
      <section class="panel mon-pad us-budget neutral">
        <div class="od-row between g12 wrap">
          <div><h2>{budgetTitle}</h2><small>{projects.find(p=>p.id===project)?.name} · {en?'Budget period and enforcement unavailable. Costs are estimates, not provider invoices.':'Periode dan penerapan anggaran saat ini belum tersedia. Biaya adalah estimasi, bukan tagihan provider.'}</small></div>
          <div class="aw-cluster"><span class="pill neutral"><Icon name="circle-help" size={14}/>{unavailable}</span></div>
        </div>
        <div class="us-budget-nums">
          {#each (en?['Spent (estimated)','Monthly limit','Remaining','Warning threshold / Critical threshold']:['Terpakai (estimasi)','Batas bulanan','Sisa','Ambang peringatan / Ambang kritis']) as label (label)}
            <div><small>{label}</small><b class="num">—</b></div>
          {/each}
        </div>
        <div class="us-budget-bar" aria-hidden="true"></div>
        <div class="od-row between g12 wrap">
          <div class="us-percent"><strong class="num">n/a</strong><small>{en?'Spent (estimated)':'Terpakai (estimasi)'}</small></div>
          <div class="aw-cluster"><button class="btn secondary compact" data-action="usBudgetModal" disabled><Icon name="sliders-horizontal"/><span>{en?'Configure budget':'Atur anggaran'}</span></button></div>
        </div>
        <ol class="us-lifecycle" aria-label={budgetTitle}>
          {#each (en?['Consumption','Threshold','Notification','Policy evaluation','Human approval or pause']:['Konsumsi','Ambang','Notifikasi','Evaluasi kebijakan','Persetujuan manusia atau jeda']) as step,i (step)}
            <li class="us-life-step pending"><span class="us-life-n">{i+1}</span><div class="od-field g2"><strong>{step}</strong><small>{en?(i===0||i===4?'—':i===1?'Warning and critical thresholds have no setting':i===2?'Notification state unavailable':'Policy evaluation unavailable'):(i===0||i===4?'—':i===1?'Ambang peringatan/kritis belum tersedia':i===2?'Status notifikasi belum tersedia':'Evaluasi kebijakan belum tersedia')}</small></div></li>
          {/each}
        </ol>
      </section>
    {/if}
  </div>
</div>
