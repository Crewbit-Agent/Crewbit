<script lang="ts">
  import {onMount} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import {listAgentAdapters,recoverySignals,type AgentRegistry,type RecoverySignal} from './lib/api/auth';
  export let health:boolean;
  export let locale:'en'|'id';
  export let navigate:(key:string)=>void;
  let registry:AgentRegistry|undefined;
  let signals:RecoverySignal[]=[];
  let selected:RecoverySignal|undefined;
  let dialog:HTMLDialogElement;
  let query='',status='',busy=false,failed=false,live=false;
  const states=['failed','paused','lease_expired'] as const;
  $: en=locale==='en';
  $: labels=en?{failed:'Failed',paused:'Paused',lease_expired:'Lease expired'}:
    {failed:'Gagal',paused:'Dijeda',lease_expired:'Masa sewa habis'};
  $: streamLabel=en?'Live · polls every 15s':'Live · interval 15 detik';
  $: recovery=en?'Recovery Center':'Pusat Pemulihan';
  $: heading=health?(en?'Agent Health':'Kesehatan Agent'):recovery;
  $: search=health?(en?'Search adapters':'Cari adapter'):(en?'Search incidents, agents or tasks':'Cari insiden, agent, atau tugas');
  $: q=query.trim().toLowerCase();
  $: rows=signals.filter(r=>(!status||status===r.status)&&[r.id,r.status,labels[r.status]].join(' ').toLowerCase().includes(q));
  $: agents=registry?.configured.filter(a=>[a.kind,a.transport,a.health].join(' ').includes(q))??[];
  $: columns=en?['Job','Severity','Status','Agent / Task','Attempts','Updated','Actions']:['Pekerjaan','Keparahan','Status','Agen / Tugas','Percobaan','Diperbarui','Aksi'];
  const chipsByLocale:{en:[string,string,string][];id:[string,string,string][]}={
    en:[['active','Active','activity'],['idle','Idle','circle'],['running','Running','loader-circle'],['waiting','Waiting','hourglass'],['stalled','Stalled','triangle-alert'],['recovering','Recovering','refresh-ccw'],['offline','Offline','wifi-off'],['failed','Failed','octagon-x']],
    id:[['active','Aktif','activity'],['idle','Idle','circle'],['running','Berjalan','loader-circle'],['waiting','Menunggu','hourglass'],['stalled','Tersendat','triangle-alert'],['recovering','Pemulihan','refresh-ccw'],['offline','Offline','wifi-off'],['failed','Gagal','octagon-x']]
  };
  $: agentChips=chipsByLocale[locale];
  $: hasAdapters=(registry?.configured.length??0)>0;
  $: cards=[
    ['warning','shield-alert',en?'Active':'Aktif',String(signals.length),en?'Failed, paused or lease-expired signals':'Gagal, dijeda, atau masa sewa habis'],
    ['info','refresh-ccw',en?'Recovering':'Dalam pemulihan','—',en?'Recovery status unavailable':'Status pemulihan tidak tersedia dari server'],
    ['success','circle-check-big',en?'Resolved':'Terselesaikan','—',en?'No verified resolution history available':'Riwayat penyelesaian tidak tersedia'],
    ['mint','activity',en?'Recovery success rate':'Tingkat keberhasilan pemulihan','—',en?'30-day outcomes unavailable':'Hasil 30 hari tidak ada']
  ] as const;
  $: lifecycleMeta=en?'Reference only: recovery policy, watchdog timing and retry limits are unavailable':'Hanya referensi: kebijakan pemulihan, jeda watchdog, dan batas percobaan tidak tersedia';
  $: providerDetail=en?'Provider health, circuit status and rate windows are unavailable. Quota and billing data are not exposed; job signals do not indicate provider availability.':'Kesehatan provider, status circuit, dan jendela rate limit tidak tersedia. Kuota dan tagihan hanya ditampilkan bila ada; selain itu ditandai belum tersedia.';
  $: lifecycle=en?'Reliability lifecycle':'Siklus keandalan';
  $: steps=en?['Agent execution','Heartbeat','Stall detection','Incident','Checkpoint recovery','Retry / fallback','Resume','Quality validation','Task completion']:
    ['Eksekusi agent','Heartbeat','Deteksi stall','Insiden','Pemulihan checkpoint','Percobaan ulang / fallback','Lanjutkan','Validasi kualitas','Tugas selesai'];
  $: providerColumns=en?['Provider & model availability','Status','Circuit breaker','Latency','Timeout rate','Rate limit / quota','Actions']:
    ['Ketersediaan provider & model','Status','Circuit breaker','Latensi','Tingkat timeout','Rate limit / kuota','Aksi'];
  async function refresh(){
    if(busy)return;
    busy=true;
    try{
      const [jobs,adapters]=await Promise.all([recoverySignals(),health?listAgentAdapters():undefined]);
      signals=jobs;registry=adapters;failed=false;
    }catch{failed=true;live=false;signals=[];registry=undefined;dialog?.close();}
    finally{busy=false;}
  }
  onMount(()=>{
    void refresh();
    const timer=setInterval(()=>{if(live&&!document.hidden&&!dialog.open)void refresh();},15000);
    return ()=>clearInterval(timer);
  });
</script>
<div class="mon-page aw-page">
  <div class="page-heading od-cluster between g12">
    <div class="od-row g12"><h1 tabindex="-1">{heading}</h1>{#if health&&registry}<span class="count neutral k-total">{registry.configured.length}</span>{/if}</div>
    <div class="od-cluster g8">
      <span class="pill" class:success={live} class:warning={!live}><Icon name={live?'activity':'pause'} size={14}/>{live?streamLabel:en?'Paused · data may be stale':'Dijeda · data mungkin sudah tidak terbaru'}</span>
      {#if health}
        <button class="btn secondary" data-action="mhIncidents" on:click={()=>navigate('recovery')}><Icon name="shield-alert"/><span>{recovery} · {registry?signals.length:'—'}</span></button>
      {:else}
        <button class="btn secondary" data-action="rcPolicy" disabled><Icon name="sliders-horizontal"/><span>{en?'Recovery policy':'Kebijakan pemulihan'}</span></button>
        <button class="btn secondary" data-action="rcScenario" disabled><Icon name="activity"/><span>{en?'Simulate a stall':'Simulasikan stall'}</span></button>
      {/if}
    </div>
  </div>
  <div class="toolbar k-toolbar od-cluster mon-toolbar">
    <label class="search"><Icon name="search" size={17}/><span class="sr">{search}</span><input type="search" id={health?'mh-q':'rc-q'} placeholder={search} bind:value={query} maxlength="100" autocomplete="off"/></label>
    {#if !health}
      <label class="drop"><Icon name="list-filter" size={16}/><span class="sr">Status</span><select id="rc-status" bind:value={status}><option value="">{en?'All statuses':'Semua status'}</option>{#each states as s (s)}<option value={s}>{labels[s]}</option>{/each}<option disabled>{en?'Incident state: n/a':'Status insiden – n/a'}</option></select><Icon name="chevron-down" size={14}/></label>
      <label class="drop"><Icon name="signal-high" size={16}/><span class="sr">{columns[1]}</span><select id="rc-sev" disabled><option>{en?'All severities':'Semua tingkat'}</option></select><Icon name="chevron-down" size={14}/></label>
    {/if}
    <div class="mon-stream od-row g8"><div class="segments" role="group" aria-label={en?'Refresh':'Segarkan'}>
      <button data-action="monStream" data-value="live" aria-pressed={live} disabled={busy} on:click={()=>{live=true;void refresh();}}><Icon name="scan"/><span>{streamLabel}</span></button>
      <button data-action="monStream" data-value="paused" aria-pressed={!live} on:click={()=>live=false}><Icon name="pause"/><span>{en?'Stream paused':'Stream dijeda'}</span></button>
    </div></div>
  </div>
  <div id={health?'mh-body':'rc-body'}>
    {#if failed}<p role="alert">{en?'Monitoring unavailable':'Pemantauan tidak tersedia'} <button class="btn secondary" on:click={refresh}>{en?'Retry':'Coba lagi'}</button></p>
    {:else if busy&&!registry&&!signals.length}<p role="status">{en?'Loading…':'Memuat…'}</p>
    {:else if health}
      <section class="mon-block" aria-labelledby="mh-agent-title">
        <div class="mon-section-head">
          <div>
            <h2 id="mh-agent-title">{en?'Agents':'Agent'} <span class="count neutral">{registry?.configured.length??0}</span></h2>
            <small>{en?'Heartbeat, progress and provider availability are not reported for agents.':'Heartbeat, progres, dan ketersediaan provider tidak dilaporkan untuk agent.'}</small>
          </div>
          <span class="mon-legend"><Icon name="info" size={15}/><span>{en?'Agent runtime telemetry is not reported; only configured adapters are listed.':'Telemetri runtime agent tidak dilaporkan; hanya adapter terkonfigurasi yang ditampilkan.'}</span></span>
        </div>
        <div class="mon-chips" role="group" aria-label={en?'Agent state unavailable':'Status agent tidak tersedia'}>
          {#each agentChips as [key,label,glyph] (key)}
            <button type="button" class="mon-chip" aria-pressed="false" disabled title={en?'Agent state telemetry unavailable':'Telemetri status agent tidak tersedia'}><Icon name={glyph} size={15}/><span>{label}</span><b class="num">{hasAdapters?'—':'0'}</b></button>
          {/each}
        </div>
        <div id="mh-agents">
          {#if agents.length}
            <div class="mon-agent-grid">
              {#each agents as a (a.kind)}
                <article class="mon-agent panel neutral" data-agent={a.kind}>
                  <div class="mon-agent-top">
                    <span class="tile-icon neutral"><Icon name="bot" size={18}/></span>
                    <div class="od-field od-fill g2"><strong>{a.kind}</strong><small>{a.transport} · {a.enabled?(en?'Enabled':'Aktif'):(en?'Disabled':'Nonaktif')}</small></div>
                    <span class="pill neutral">{a.health}</span>
                  </div>
                  <div class="mon-mini-grid">
                    <span><small>{en?'Heartbeat':'Heartbeat'}</small><b class="num">—</b></span>
                    <span><small>{en?'Last progress':'Progres terakhir'}</small><b class="num">—</b></span>
                    <span><small>{en?'Provider':'Penyedia'}</small><b class="num">—</b></span>
                    <span><small>{en?'Agent telemetry':'Telemetri agent'}</small><b class="num">{en?'Unavailable':'Tidak tersedia'}</b></span>
                  </div>
                </article>
              {/each}
            </div>
          {:else}{@render empty()}{/if}
        </div>
      </section>
      <section class="mon-section" aria-labelledby="mh-provider-title">
        <div class="mon-section-head"><div><h2 id="mh-provider-title">{en?'Provider & model availability':'Ketersediaan provider & model'}</h2><small>{en?'Provider health, rate windows, quota and billing data are unavailable from this server. Job signals do not indicate provider availability.':'Kesehatan provider, jendela rate limit, kuota, dan data tagihan tidak tersedia dari server ini. Sinyal pekerjaan lokal juga tidak menunjukkan ketersediaan provider atau kuota.'}</small></div></div>
        <div class="mon-provider-grid"></div>
      </section>
    {:else}
      <div class="mon-kpis four">
        {#each cards as [tone,icon,label,value,detail] (icon)}
          <div class="mon-kpi panel">
            <span class={'tile-icon '+tone}><Icon name={icon} size={18}/></span>
            <div><small>{label}</small><b class="num">{value}</b><span>{detail}</span></div>
          </div>
        {/each}
      </div>
      <section class="mon-block" aria-labelledby="rc-incident-title">
        <div class="mon-section-head"><div><h2 id="rc-incident-title">{en?'Local job signals':'Sinyal pekerjaan lokal'} <span class="count neutral">{rows.length}</span></h2><small>{en?'Up to 200 recent job signals across all projects. An expired lease alone does not confirm a stalled agent.':'Hingga 200 sinyal pekerjaan terbaru dari semua proyek. Masa sewa habis belum membuktikan agen macet.'}</small></div></div>
        <div class="panel mon-pad rc-list-panel">
          {#if rows.length}
            <div class="mon-table-wrap"><table class="mon-table rc-table"><thead><tr>{#each columns as c,i (c)}<th><span class:sr={i===6}>{c}</span></th>{/each}</tr></thead>
              <tbody>{#each rows as r (r.id)}
                <tr><td data-label={columns[0]}><button type="button" class="rc-inc-link" data-action="rcDetail" data-value={r.id} on:click={()=>{selected=r;dialog.showModal();}}><strong>{r.id}</strong></button></td>
                  <td data-label={columns[1]}>—</td><td data-label={columns[2]}><span class="pill neutral">{labels[r.status]}</span></td>
                  <td data-label={columns[3]}>—</td><td data-label={columns[4]}>{r.attempts}/{r.max_attempts}</td>
                  <td data-label={columns[5]}>{new Date(r.updated_at).toLocaleString(locale)}</td><td data-label={columns[6]}><button class="btn secondary compact" disabled>{en?'Retry':'Coba lagi'}</button></td></tr>
              {/each}</tbody>
            </table></div>
          {:else}{@render empty()}{/if}
        </div>
      </section>
      <section class="mon-flow-card panel">
        <div class="od-row between g12 wrap">
          <div><h2>{lifecycle}</h2><small>{en?'Execution stalled → incident → bounded recovery':'Eksekusi tersendat → insiden → pemulihan terbatas'}</small></div>
          <span class="meta">{lifecycleMeta}</span>
        </div>
        <ol class="mon-flow" aria-label={lifecycle}>
          {#each steps as step,i (step)}
            <li class="todo"><span class="mon-flow-n">{i+1}</span><span>{step}</span></li>
          {/each}
        </ol>
      </section>
      <section class="mon-section panel mon-pad">
        <div class="od-row between g12 wrap"><div>
          <h2 id="rc-provider-title">{en?'Provider circuits & rate limits':'Circuit provider & rate limit'}</h2>
          <small>{providerDetail}</small>
        </div></div>
        <div class="mon-table-wrap">
          <table class="mon-table rc-provider-table" aria-labelledby="rc-provider-title">
            <thead><tr>{#each providerColumns as column,i (column)}<th><span class:sr={i===6}>{column}</span></th>{/each}</tr></thead>
            <tbody></tbody>
          </table>
        </div>
      </section>
    {/if}
  </div>
</div>
{#snippet empty()}
  <div class="empty"><span class="tile-icon neutral"><Icon name={health?'bot':'shield-alert'} size={22}/></span>
    <h3>{health?(hasAdapters?(en?'No matching adapters':'Tidak ada adapter yang cocok'):(en?'No agents configured':'Belum ada agent yang terkonfigurasi saat ini')):(en?'No matching jobs':'Tidak ada pekerjaan yang cocok')}</h3>
    <p>{health?(hasAdapters?(en?'Clear search to view configured adapters.':'Hapus pencarian untuk melihat adapter terkonfigurasi.'):(en?'Configure an optional agent adapter to see runtime health here.':'Konfigurasikan adapter agent opsional untuk melihat kesehatan runtime di sini.')):(en?'Clear search or filters to view all recent job signals.':'Hapus pencarian atau filter untuk melihat semua sinyal pekerjaan terbaru.')}</p>
    <button class="btn secondary" data-action={health?'mhReset':'rcReset'} on:click={()=>{query='';status='';}}><Icon name="rotate-ccw"/><span>{en?'Clear filters':'Hapus filter'}</span></button>
  </div>
{/snippet}
<dialog class="wide full-mobile" bind:this={dialog} aria-labelledby="signal-title">
  <div class="dialog-head"><h2 id="signal-title">{selected?.id}</h2><DialogClose {en} /></div>
  {#if selected}<div class="dialog-body"><dl><dt>Status</dt><dd>{labels[selected.status]}</dd><dt>{columns[4]}</dt><dd>{selected.attempts}/{selected.max_attempts}</dd><dt>{en?'Lease expiry':'Akhir masa sewa'}</dt><dd>{selected.lease_expires_at===null?'—':new Date(selected.lease_expires_at).toLocaleString(locale)}</dd></dl></div>{/if}
  <div class="dialog-foot"><button class="btn secondary" on:click={()=>dialog.close()}>{en?'Close':'Tutup'}</button></div>
</dialog>
