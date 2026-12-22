<script lang="ts">
  import Icon from './Icon.svelte';
  import {projectUsage, type Project, type UsageTotal} from './lib/api/auth';
  export let locale: 'en'|'id';
  export let projects: Project[];
  export let initial: string|undefined;
  let project = initial ?? '';
  let rows: UsageTotal[] = [];
  let loading = false, failed = false, generation = 0;
  $: en = locale === 'en';
  $: if (project) void load(project);
  $: tokens = rows.reduce((n,r)=>n+BigInt(r.input_tokens)+BigInt(r.output_tokens),0n);
  $: count = rows.reduce((n,r)=>n+r.requests,0);
  $: currencies = [...new Set(rows.map(r=>r.currency))];
  $: total = currencies.length===1 && currencies[0] && rows.every(r=>r.consumed_units!==null)
    ? money(rows.reduce((n,r)=>n+BigInt(r.consumed_units!),0n).toString(),currencies[0],locale) : '—';

  async function load(id:string) {
    const current = ++generation;
    loading = true;
    failed = false;
    rows = [];
    try {
      const result = await projectUsage(id);
      if (current === generation) rows = result;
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
    <div class="od-row g12"><h1 tabindex="-1">{en?'Token & cost usage':'Pemakaian token & biaya'}</h1></div>
    <div class="od-cluster g8">
      <button class="btn secondary" data-action="usExport" disabled={!rows.length||!project} on:click={download}><Icon name="download"/><span>{en?'Export summary':'Ekspor ringkasan'}</span></button>
    </div>
  </div>
  <p class="mon-page-desc">{en?'All recorded requests for this project. Owner imports are not independently verified.':'Semua permintaan tercatat untuk proyek ini. Impor pemilik belum diverifikasi secara independen.'}</p>
  <div class="mon-toolbar us-toolbar"><div class="mon-filterbar us-filterbar">
    <label class="drop"><Icon name="folder" size={16}/><span class="sr">{en?'Project':'Proyek'}</span>
      <select id="us-project" bind:value={project}>
        <option disabled value="">{en?'Select a project':'Pilih proyek'}</option>
        {#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </select><Icon name="chevron-down" size={14}/>
    </label>
    <button class="btn quiet compact" data-action="usReset" disabled={!project||loading} on:click={()=>load(project)}><Icon name="rotate-ccw" size={16}/><span>{en?'Refresh':'Segarkan'}</span></button>
  </div></div>
  <div id="us-body">
    {#if !project}<p>{en?'Select a project to view usage.':'Pilih proyek untuk melihat pemakaian.'}</p>
    {:else if loading}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if failed}<p role="alert">{en?'Usage unavailable':'Pemakaian tidak tersedia'}</p>
    {:else}
      <div class="mon-kpis four">
        <div class="mon-kpi panel"><span class="tile-icon info"><Icon name="wallet" size={18}/></span><div><small>Token</small><b class="num">{count?tokens.toLocaleString(locale):'—'}</b><span>Input + output</span></div></div>
        <div class="mon-kpi panel"><span class="tile-icon warning"><Icon name="wallet" size={18}/></span><div><small>{en?'Recorded cost':'Biaya tercatat'}</small><b class="num">{total}</b><span>{count} {en?'requests':'permintaan'}</span></div></div>
        <div class="mon-kpi panel"><span class="tile-icon planned"><Icon name="database" size={18}/></span><div><small>Cache</small><b class="num">—</b><span>{en?'Not reported':'Belum dilaporkan'}</span></div></div>
        <div class="mon-kpi panel"><span class="tile-icon mint"><Icon name="circle-check-big" size={18}/></span><div><small>{en?'Average per task':'Rata-rata per tugas'}</small><b class="num">—</b><span>{en?'No task attribution':'Belum terhubung ke tugas'}</span></div></div>
      </div>
      {#if !count}
        <div class="panel mon-pad"><div class="empty"><span class="tile-icon neutral"><Icon name="chart-column" size={22}/></span><h3>{en?'No usage reported':'Belum ada laporan pemakaian'}</h3></div></div>
      {:else}
        <div class="us-main-grid"><section class="panel mon-pad us-break">
          <div class="od-row between g12 wrap"><div><h2>{en?'Cost breakdown':'Rincian biaya'}</h2><small>{en?'Separate currencies; — means unavailable.':'Mata uang terpisah; — berarti belum tersedia.'}</small></div></div>
          <div class="mon-table-wrap"><table class="mon-table"><thead><tr><th>{en?'Source':'Sumber'}</th><th>Input</th><th>Output</th><th>{en?'Cost':'Biaya'}</th></tr></thead>
            <tbody>{#each rows as row (row.pricing_source+row.currency)}
              <tr><td data-label={en?'Source':'Sumber'}>{row.pricing_source==='provider'?'Provider':en?'Owner import':'Impor pemilik'}</td><td data-label="Input">{row.input_tokens}</td><td data-label="Output">{row.output_tokens}</td><td data-label={en?'Cost':'Biaya'}>{money(row.consumed_units,row.currency,locale)}</td></tr>
            {/each}</tbody>
          </table></div>
        </section></div>
      {/if}
    {/if}
  </div>
</div>
