<script lang="ts">
  // Crew reports (#216 Slice C): one lazy dialog for the executive view, a manager's consolidated view, a Task's reports and a
  // single report with its source evidence. Read-only apart from acknowledging, which decides nothing. Report text is data.
  import {tick} from 'svelte';
  import './recruitment.css';
  import './notification-modal.css';
  import DialogClose from './DialogClose.svelte';
  import {AuthApiError} from './lib/api/auth';
  import {requestOpen} from './lib/deeplink';
  import {execStateLabel,outcomeText} from './lib/api/crew';
  import {contLabel} from './lib/api/taskContinuity';
  import {acknowledgeReport,consolidated,deliveryError,getReport,listReports,reportTitle,DELIVERY,ESCALATION,EVIDENCE,ROUTING,TYPE,
    type Consolidated,type Item,type Report,type ReportSummary} from './lib/api/reports';
  export let en=true;
  export let locale:'en'|'id'='en';
  export let reauth:()=>void=()=>{};
  type Scope={manager?:{id:string;name:string};taskId?:string;executionId?:string};
  type Tab='overview'|'reports'|'own'|'escalations';
  let dlg:HTMLDialogElement,opener:HTMLElement|null=null,scope:Scope={},tab:Tab='overview',days=7,
    view:Consolidated|undefined,items:ReportSummary[]=[],next:string|null=null,report:Report|undefined,
    loading=false,error='',busy=false,seq=0;
  const t=(a:string,b:string)=>en?a:b;
  const pair=(p:[string,string]|undefined,other:string)=>p?p[en?0:1]:other;
  const when=(v?:number|null)=>v?new Intl.DateTimeFormat(locale,{dateStyle:'medium',timeStyle:'short'}).format(v):'—';
  const num=(v:number)=>new Intl.NumberFormat(locale).format(v);
  const cause=(code:string,en:boolean)=>{const s=outcomeText(code,en);return s===code?(en?'The execution ended with an error':'Eksekusi berakhir dengan galat'):s;};
  const count=(n:number,one:string,many:string,id:string)=>`${num(n)} ${en?(n===1?one:many):id}`;
  const tone=(s:string)=>s==='error'?'danger':s==='warning'?'warning':'neutral';

  export async function open(options:Scope&{reportId?:string}={}){
    opener=document.activeElement instanceof HTMLElement?document.activeElement:null;
    scope={manager:options.manager,taskId:options.taskId,executionId:options.executionId};report=undefined;view=undefined;items=[];error='';
    tab=options.taskId||options.executionId?'reports':'overview';
    if(!dlg.open)dlg.showModal();
    if(options.reportId)await show(options.reportId);else await load();
  }
  function fail(e:unknown){
    if(e instanceof AuthApiError&&e.status===401){reauth();return;}
    error=e instanceof AuthApiError&&e.status===404?t('This report no longer exists.','Laporan ini sudah tidak ada.'):t('Reports could not be loaded.','Laporan tidak dapat dimuat.');
  }
  const query=(before:string|null)=>({
    task_id:scope.taskId,execution_id:scope.executionId,escalated:tab==='escalations',before,
    recipient:scope.manager&&tab==='reports'?scope.manager.id:undefined,
    author:scope.manager&&tab==='own'?scope.manager.id:undefined,
  });
  async function load(){
    const mine=++seq;loading=true;error='';items=[];next=null;view=undefined;
    try{
      if(tab==='overview'){const v=await consolidated({manager:scope.manager?.id,days});if(mine===seq)view=v;}
      else{const p=await listReports(query(null));if(mine===seq){items=p.items;next=p.next_before;}}
    }catch(e){if(mine===seq)fail(e);}finally{if(mine===seq)loading=false;}
  }
  async function more(){
    if(busy||!next)return;busy=true;const mine=seq;
    try{const p=await listReports(query(next));if(mine===seq){items=[...items,...p.items];next=p.next_before;}}catch(e){fail(e);}finally{busy=false;}
  }
  async function show(id:string){
    const mine=++seq;loading=true;error='';
    try{const r=await getReport(id);if(mine===seq){report=r;await tick();dlg.querySelector<HTMLElement>('[data-rp-back]')?.focus();}}
    catch(e){if(mine===seq)fail(e);}finally{if(mine===seq)loading=false;}
  }
  function back(){report=undefined;error='';void load();}
  async function acknowledge(){
    if(busy||!report)return;busy=true;
    try{const r=await acknowledgeReport(report.id);report={...report,acknowledged_at:r.acknowledged_at};}catch(e){fail(e);}finally{busy=false;}
  }
  const pick=(v:Tab)=>{tab=v;report=undefined;void load();};
  function goto(kind:'execution'|'recruitment',id:string){dlg.close();requestOpen(kind,id);location.hash='#/agents';}
  $: tabs=(scope.taskId||scope.executionId?[]:scope.manager
    ?[['overview','Overview','Ringkasan'],['reports','From direct reports','Dari bawahan'],['own','Own reports','Laporan sendiri']]
    :[['overview','Overview','Ringkasan'],['reports','All reports','Semua laporan'],['escalations','Escalations','Eskalasi']]) as [Tab,string,string][];
  $: heading=report?reportTitle(report.title,en,report.source):scope.executionId?t('Execution reports','Laporan eksekusi'):scope.taskId?t('Task reports','Laporan Task'):scope.manager?t(`Reports: ${scope.manager.name}`,`Laporan: ${scope.manager.name}`):t('Crew reports','Laporan Crew');
  let sections:[string,Item[]][];
  $: sections=view?[[t('Blocked','Terblokir'),view.blocked],[t('Blockers','Hambatan'),view.blockers],[t('Recovery and failures','Pemulihan dan kegagalan'),view.recovery],
    [t('In progress','Sedang berjalan'),view.in_progress],[t('Unfinished','Belum selesai'),view.unfinished],[t('Completed','Selesai'),view.completed],[t('Unverified claims','Klaim belum diverifikasi'),view.claims]]:[];
  let lists:[string,string[]|undefined][];
  $: lists=report?[[t('Verified','Terverifikasi'),report.body.verified],[t('Claimed, not verified','Diklaim, belum diverifikasi'),report.body.unverified_claims],
    [t('Remaining','Tersisa'),report.body.remaining],[t('Blockers','Hambatan'),report.body.blockers],[t('Decisions','Keputusan'),report.body.decisions],[t('Artifacts','Artefak'),report.body.artifacts]]:[];
</script>
<dialog class="wide full-mobile sk-dialog rr-dialog" bind:this={dlg} aria-labelledby="rp-title" data-reports on:close={()=>queueMicrotask(()=>opener?.isConnected&&opener.focus())}>
  <div class="dialog-head"><h2 id="rp-title">{heading}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g12">
    {#if report}
      <button type="button" class="btn quiet compact rr-back" data-rp-back on:click={back}>{t('Back','Kembali')}</button>
    {:else if tabs.length}
      <div class="nt-tabs"><div class="nt-tablist" role="tablist" aria-label={t('Report view','Tampilan laporan')}>
        {#each tabs as [k,a,b] (k)}<button type="button" role="tab" aria-selected={tab===k} data-rp-tab={k} on:click={()=>pick(k)}>{en?a:b}</button>{/each}</div></div>
    {/if}
    {#if loading}<p role="status">{t('Loading…','Memuat…')}</p>
    {:else if error}<div class="empty" role="alert"><p>{error}</p><button type="button" class="btn secondary compact" on:click={back}>{t('Try again','Coba lagi')}</button></div>
    {:else if report}
      {@const b=report.body}
      <div class="od-stack g12" data-rp-detail={report.id}>
        <div class="od-cluster g8 rr-status"><span class={'pill '+tone(report.severity)}>{pair(TYPE[report.report_type],report.report_type)}</span>{#if report.escalation}<span class="pill warning" data-rp-escalation={report.escalation}>{pair(ESCALATION[report.escalation],report.escalation)}</span>{/if}</div>
        <dl class="rr-facts">
          <dt>{t('From','Dari')}</dt><dd>{report.author_name}</dd>
          <dt>{t('To','Kepada')}</dt><dd data-rp-recipient>{report.recipient_name??t('Owner','Pemilik')} · {pair(ROUTING[report.routing],report.routing)}</dd>
          <dt>{t('Created','Dibuat')}</dt><dd>{when(report.created_at)}</dd>
          {#if report.period_start}<dt>{t('Period','Periode')}</dt><dd>{when(report.period_start)} – {when(report.period_end)}</dd>{/if}
          {#if b.outcome}<dt>{t('Execution outcome','Hasil eksekusi')}</dt><dd>{execStateLabel(b.outcome.state,en)}{b.outcome.code?` · ${cause(b.outcome.code,en)}`:''}{b.outcome.side_effects==='possible'?' · '+t('external side effects possible','efek samping eksternal mungkin'):''}{#if b.outcome.code}<details class="rr-tech"><summary>{t('Technical details','Detail teknis')}</summary><code>{b.outcome.code}</code></details>{/if}</dd>{/if}
          {#if b.usage??b.task_usage}{@const u=b.usage??b.task_usage}{#if u}<dt>{t('Tokens (in / out)','Token (masuk / keluar)')}</dt><dd data-rp-usage>{b.usage?.basis==='unavailable'?t('Not measured','Tidak terukur'):`${num(u.input_tokens)} / ${num(u.output_tokens)}`}{b.usage?.basis==='partial'||u.not_fully_measured?' · '+t('partly measured','sebagian terukur'):''}</dd>
            <dt>{t('Cost','Biaya')}</dt><dd>{t('Unknown','Tidak diketahui')}</dd>{/if}{/if}
          {#if b.next_action}<dt>{t('Next action','Tindakan berikutnya')}</dt><dd>{b.next_action}</dd>{/if}
        </dl>
        {#if b.summary||b.justification}<div><b>{report.source==='submitted'?t('Crew claim (not verified)','Klaim Crew (belum diverifikasi)'):t('Justification','Alasan')}</b><p class="rr-text">{b.summary??b.justification}</p></div>{/if}
        {#each lists as [label,values] (label)}{#if values?.length}<div><b>{label}</b><ul class="rr-list">{#each values as v,i (i)}<li>{v}</li>{/each}</ul></div>{/if}{/each}
        {#if b.evidence?.length}<div><b>{t('Evidence','Bukti')}</b><ul class="rr-list">{#each b.evidence as v,i (i)}<li>{pair(EVIDENCE[v.kind],v.kind)}: {v.reference} · {v.verified?t('verified','terverifikasi'):t('not verified','belum diverifikasi')}</li>{/each}</ul></div>{/if}
        {#if b.tasks?.length}<div><b>Task</b><ul class="rr-list">{#each b.tasks as v (v.task_id)}<li>{v.title} · {v.continuation?contLabel(v.continuation,en):'—'}{v.next_action?` · ${v.next_action}`:''}</li>{/each}</ul></div>{/if}
        <div data-rp-deliveries><b>{t('Delivery','Pengiriman')}</b>
          <p class="muted">{t('Saved in Crewbit. External delivery is shown only when the channel reported it.','Tersimpan di Crewbit. Pengiriman eksternal hanya ditampilkan bila saluran melaporkannya.')}</p>
          {#if report.deliveries.length}<ul class="rr-list">{#each report.deliveries as d (d.integration_id)}<li data-rp-delivery={d.state}>{d.transport}: {pair(DELIVERY[d.state],d.state)}{d.error_code?` · ${deliveryError(d.error_code,en)}`:''} · {when(d.updated_at)}{#if d.error_code}<details class="rr-tech"><summary>{t('Technical details','Detail teknis')}</summary><code>{d.error_code}</code></details>{/if}</li>{/each}</ul>{/if}</div>
        <div class="od-cluster g8">
          {#if report.execution_id}<button type="button" class="btn secondary compact" data-action="rpExecution" on:click={()=>goto('execution',report?.execution_id??'')}>{t('View execution','Lihat eksekusi')}</button>{/if}
          {#if report.source==='recruitment'&&report.source_ref}<button type="button" class="btn secondary compact" data-action="rpRequest" on:click={()=>goto('recruitment',report?.source_ref??'')}>{t('Open recruitment request','Buka permintaan rekrutmen')}</button>{/if}
          {#if report.acknowledged_at}<span class="muted" data-rp-ack>{t('Acknowledged','Sudah diketahui')} {when(report.acknowledged_at)}</span>
          {:else}<button type="button" class="btn primary compact" data-action="rpAcknowledge" disabled={busy} on:click={()=>void acknowledge()}>{t('Acknowledge','Tandai diketahui')}</button><small class="muted">{t('This approves nothing.','Tindakan ini tidak menyetujui apa pun.')}</small>{/if}
        </div>
      </div>
    {:else if tab==='overview'&&view}
      <label class="od-field g4"><span>{t('Period','Periode')}</span><select bind:value={days} data-rp-days on:change={()=>void load()}><option value={1}>{t('Last 24 hours','24 jam terakhir')}</option><option value={7}>{t('Last 7 days','7 hari terakhir')}</option><option value={30}>{t('Last 30 days','30 hari terakhir')}</option></select></label>
      {#if !view.has_data}<p class="empty muted" data-rp-empty>{t('No report data in this period.','Belum ada data laporan pada periode ini.')}</p>
      {:else}
        {@const s=view.totals}
        <dl class="rr-facts" data-rp-totals>
          <dt>{t('Executions','Eksekusi')}</dt><dd data-rp-executions>{num(s.executions)} · {num(s.failures)} {t('failed','gagal')}</dd>
          <dt>{t('Completed Tasks','Task selesai')}</dt><dd>{num(s.completed_tasks)}</dd>
          <dt>{t('Steps','Langkah')}</dt><dd>{num(s.verified_steps)} {t('verified','terverifikasi')} · {num(s.claimed_steps)} {t('claimed','diklaim')}</dd>
          <dt>{t('Tokens (in / out)','Token (masuk / keluar)')}</dt><dd data-rp-tokens>{num(s.input_tokens)} / {num(s.output_tokens)}{s.executions_not_fully_measured?' · '+t(`${s.executions_not_fully_measured} not fully measured`,`${s.executions_not_fully_measured} tidak terukur penuh`):''}</dd>
          <dt>{t('Cost','Biaya')}</dt><dd>{t('Unknown','Tidak diketahui')}</dd>
        </dl>
        {#if view.truncated}<p class="notice warning">{t('Only the newest reports are counted.','Hanya laporan terbaru yang dihitung.')}</p>{/if}
        {#if view.pending_approvals.length}<div><b>{t('Waiting for your approval (staffing)','Menunggu persetujuan Anda (penambahan Crew)')}</b><ul class="cr-hist">{#each view.pending_approvals as p (p.request_id)}<li class="rr-row menu-item"><span>{p.proposed_name} <span class="muted">· {p.requested_by}</span></span><button type="button" class="btn secondary compact rr-open" on:click={()=>goto('recruitment',p.request_id)}>{t('Review request','Tinjau permintaan')}</button></li>{/each}</ul></div>{/if}
        <div><b>{t('By Crew Member','Per Crew Member')}</b><ul class="rr-list" data-rp-members>{#each view.members as m (m.crew_id)}<li>{m.name??m.crew_id}: {count(m.executions,'execution','executions','eksekusi')} · {num(m.completed_tasks)} {t('completed','selesai')} · {num(m.input_tokens+m.output_tokens)} token</li>{/each}</ul></div>
        {#each sections as [label,values] (label)}
          {#if values.length}<div><b>{label}</b><ul class="cr-hist">{#each values as v,i (i)}<li class="rr-row menu-item"><span class="od-stack g4"><span>{v.title?reportTitle(v.title,en,view?.claims.includes(v)?'submitted':undefined):v.text??(v.code?cause(v.code,en):'—')}</span><small class="muted">{v.author??''}{v.next_action?` · ${v.next_action}`:''}</small></span><button type="button" class="btn secondary compact rr-open" data-action="rpOpen" on:click={()=>void show(v.report_id)}>{t('View','Lihat')}</button></li>{/each}</ul></div>{/if}
        {/each}
      {/if}
    {:else if !items.length}<p class="empty muted" data-rp-empty>{t('No reports here yet.','Belum ada laporan di sini.')}</p>
    {:else}
      <ul class="cr-hist" data-rp-list>
        {#each items as r (r.id)}
          <li class="rr-row menu-item" data-rp-id={r.id} data-rp-type={r.report_type}>
            <span class="od-stack g4"><b>{reportTitle(r.title,en,r.source)}</b><span class="muted">{pair(TYPE[r.report_type],r.report_type)} · {r.author_name} → {r.recipient_name??t('Owner','Pemilik')} · {when(r.created_at)}</span></span>
            <span class="od-cluster g8">{#if r.escalation}<span class="pill warning">{pair(ESCALATION[r.escalation],r.escalation)}</span>{/if}<button type="button" class="btn secondary compact rr-open" data-action="rpOpen" on:click={()=>void show(r.id)}>{t('View','Lihat')}</button></span>
          </li>
        {/each}
      </ul>
      {#if next}<button type="button" class="btn quiet compact" data-action="rpMore" disabled={busy} on:click={()=>void more()}>{t('Load more','Muat lebih banyak')}</button>{/if}
    {/if}
  </div></div>
  <div class="dialog-foot"><button type="button" class="btn quiet" on:click={()=>dlg.close()}>{t('Close','Tutup')}</button></div>
</dialog>
