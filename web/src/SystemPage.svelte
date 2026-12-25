<script lang="ts">
  import {onMount} from 'svelte';
  import {groups,integrationCatalog,providerProtocol,probeError,unsupportedReason,backoffText,tierSummary,instanceLine,securityState,deliveryLine,attributionLine,inferenceLine,implementationLine,probeError as errText} from './integrationCatalog';
  import IntegrationDialogs from './IntegrationDialogs.svelte';
  import {policyFields} from './settingsPolicy';
  import AccessPanels from './AccessPanels.svelte';
  export let signOut:()=>Promise<void>;
  export let passwordChanged:()=>void;
  import Icon from './Icon.svelte';
  import {AuthApiError,hasSessionToken,changeNotice,getAppearance,getInbox,saveAppearance,listIntegrations,integrationAction,deleteIntegration,deleteIntegrationSecret,verifyIntegrationExecution,sendIntegrationTest,verifyIntegrationInference,callIntegrationTool,syncIntegrationVault,searchIntegrationVault,readGithubResource,writeGithubResource,listAlerts,markAlertsRead,type Alert,subscribeIntegrationEvents,
    type AgentRegistry,type Integration,type IntegrationKind,type IntegrationAction,type Appearance,type Notice,type NoticeChange,type Project} from './lib/api/auth';
  export let navigate:(key:string)=>void;
  export let route:string;
  export let reauth:()=>void;
  export let registry:AgentRegistry|undefined;
  export let projects:Project[];
  export let theme:Appearance['theme'];
  export let locale:Appearance['locale'];
  export let applyAppearance:(value:Appearance)=>void;
  const inbox=route==='notifications', integrations=route==='integrations';
  let tab=inbox?'inbox':integrations?'all':'general';
  const generalFields=[
    ["name", "Workspace name", "Nama ruang kerja"],
    ["branding", "Brand display", "Tampilan merek"],
    ["language", "Interface language", "Bahasa antarmuka"],
    ["timezone", "Workspace timezone", "Zona waktu ruang kerja"],
    ["dateFormat", "Date format", "Format tanggal"],
    ["output", "Default project output language", "Bahasa keluaran default proyek"],
    ["projectStart", "New project starting point", "Titik awal proyek baru"],
    ["visibility", "Repository visibility", "Visibilitas repositori"],
  ] as const;
  const appearanceFields=[
    ["performance", "Performance mode", "Mode performa"],
    ["motion", "Motion preference", "Preferensi gerak"],
    ["density", "Interface density", "Kepadatan antarmuka"],
    ["effects", "Background effects", "Efek latar"],
    ["contrast", "Control and divider contrast", "Kontras kontrol dan pemisah"],
  ] as const;
  let category='';
  let query='', project='', severity='', selected='', error='', busy=false, ready=false;
  let notices:Notice[]=[];
  let states:Integration[]=[], kinds:IntegrationKind[]=[];
  let saved:Appearance={theme,locale,revision:0};
  // The live theme/locale props are the single source of truth. A draft is only the user's pending pick;
  // it is dropped whenever the live value changes (header toggle, avatar menu, save), so a stale draft can never overwrite it.
  let pickTheme:Appearance['theme']|undefined, pickLocale:Appearance['locale']|undefined;
  const noPick=(live:string)=>live&&undefined;
  $: pickTheme=noPick(theme) as undefined;
  $: pickLocale=noPick(locale) as undefined;
  $: shownTheme=pickTheme??theme;
  $: shownLocale=pickLocale??locale;
  let mounted=false;
  $: en=locale==='en';
  $: title=inbox?(en?'Notifications':'Notifikasi'):integrations?(en?'Integrations':'Integrasi'):(en?'Settings':'Pengaturan');
  $: description=inbox?(en?'Latest 200 failed or paused job events across projects.':'200 peristiwa pekerjaan gagal atau dijeda terbaru di semua proyek.'):
    integrations?(en?'Connect Engines, Brains, Tools, Knowledge and services. Credentials are stored encrypted on this server; unsupported items say why.':'Hubungkan Engine, Brain, Tools, Knowledge, dan layanan. Kredensial disimpan terenkripsi di server ini; item yang belum didukung menjelaskan alasannya.'):
    (en?'Set workspace defaults and review access, storage and system information.':'Atur default ruang kerja dan tinjau akses, penyimpanan, serta informasi sistem.');
  $: tabs=inbox?[['inbox',en?'Inbox':'Kotak masuk','inbox'],['unread',en?'Unread':'Belum dibaca','circle-dot'],['archived',en?'Archived':'Arsip','archive']]:
    integrations?[['all',en?'Catalog':'Katalog','layout-grid'],['active',en?'Configured':'Terkonfigurasi','link'],['available',en?'Available':'Tersedia','plus']]:
    [['general',en?'General':'Umum','settings'],['appearance',en?'Appearance':'Tampilan','sun'],['execution',en?'Crew & Execution':'Crew & Eksekusi','bot'],
    ['development',en?'Development':'Pengembangan','git-branch'],['knowledge',en?'Knowledge & Memory':'Pengetahuan & Memori','book-open'],
    ['security',en?'Security & Access':'Keamanan & Akses','shield-check'],['storage',en?'Data & Storage':'Data & Penyimpanan','database'],['about',en?'About & System':'Tentang & Sistem','info']];
  $: policies=policyFields[tab];
  $: current=tabs.find(t=>t[0]===tab);
  $: unread=notices.filter(n=>!n.is_read&&!n.archived).length;
  $: q=query.trim().toLowerCase();
  $: filtered=!!(q||category||project||severity);
  $: emptyTitle=filtered?(en?'No notifications match':'Tidak ada notifikasi yang cocok'):
    tab==='archived'?(en?'Nothing archived yet':'Belum ada yang diarsipkan'):(en?'No new notifications':'Tidak ada notifikasi baru');
  $: emptyHint=filtered?(en?'Change the filters or search by project or job ID.':'Ubah filter atau cari berdasarkan proyek atau ID pekerjaan.'):
    tab==='archived'?(en?'Archive an item to hide it from the inbox while keeping its history.':'Arsipkan item untuk menyembunyikannya dari kotak masuk sambil menyimpan riwayatnya.'):
    (en?'New updates will appear here.':'Pembaruan baru akan muncul di sini.');
  $: visible=notices.filter(n=>n.archived===(tab==='archived')&&(tab!=='unread'||!n.is_read)&&
    (!project||project===n.project_id)&&(!severity||severity===n.status)&&
    [n.job_id,n.project_id,n.status,projectName(n.project_id,projects)].join(' ').toLowerCase().includes(q));
  $: items=integrations?integrationCatalog(registry,en,states,kinds):[];
  $: summary=[
    [en?'Healthy adapters':'Adapter sehat',registry?items.filter(m=>m.healthy).length:'—','circle-check','success'],
    [en?'Needs attention':'Perlu perhatian',registry?items.filter(m=>m.attention).length:'—','triangle-alert','warning'],
    [en?'Catalog':'Katalog',items.length,'plug','neutral']
  ] as const;
  $: results=groups.map(([id,label,local])=>{
    const name=en?label:local;
    const cards=items.filter(m=>m.group===id&&(!category||category===id)&&
      (tab==='all'||(tab==='active'?m.configured:m.setup||(!!m.adapter&&!m.configured)))&&
      [name,m.name,m.description,m.adapter?.kind,m.adapter?.transport].join(' ').toLowerCase().includes(q));
    return {id,name,cards};
  }).filter(group=>group.cards.length);
  $: searchLabel=integrations?(en?'Search integrations':'Cari integrasi'):(en?'Search notifications':'Cari notifikasi');
  $: changed=tab==='appearance'?shownTheme!==theme:shownLocale!==locale;
  $: dirty=changed||saved.revision===0;
  function projectName(id:string,list:Project[]){return list.find(p=>p.id===id)?.name??id;}
  function unavailable(e:Event){e.preventDefault();}
  function unavailableKey(e:KeyboardEvent){if(e.key!=='Tab')e.preventDefault();}
  $: supported=registry?.supported.map(a=>a.kind==='open_code'?'OpenCode':a.kind).join(', ');
  async function run(operation:()=>Promise<void>){
    if(busy)return;
    busy=true;error='';
    try{await operation();}
    catch(e){
      error=e instanceof AuthApiError&&(e.status===403||e.status===401)?(en?'Sign in again to save.':'Masuk kembali untuk menyimpan.'):
        e instanceof AuthApiError&&e.status===409?(en?'Settings changed. Reload before saving.':'Pengaturan berubah. Muat ulang sebelum menyimpan.'):
        (en?'Request failed. Reload to check the current state.':'Permintaan gagal. Muat ulang untuk memeriksa status.');
    }finally{busy=false;}
  }
  let live:()=>void=()=>{};
  let refresh:ReturnType<typeof setTimeout>|undefined;
  onMount(()=>{
    mounted=true;
    // Status changes arrive over SSE (no polling); bursts are coalesced into one list refresh.
    if(integrations)live=subscribeIntegrationEvents(()=>{
      if(refresh)clearTimeout(refresh);
      refresh=setTimeout(()=>{if(mounted&&!busy)void reload().then(loadAlerts);},150);
    });
    void run(async()=>{
      if(inbox)notices=await getInbox();
      else if(integrations){await reload();await loadAlerts();}
      else if(!integrations){saved=await getAppearance()??saved;}
      ready=true;
    });
    return ()=>{mounted=false;live();if(refresh)clearTimeout(refresh);};
  });
  async function reload(){
    const list=await listIntegrations().catch(()=>({kinds:[],items:[]}));
    states=list.items;kinds=list.kinds;
  }
  function act(id:string,action:IntegrationAction){
    if(!hasSessionToken()){reauth();return;}
    void run(async()=>{
      const next=await integrationAction(id,action).catch(async e=>{await reload();throw e;});
      states=states.map(x=>x.id===id?next:x);
    });
  }
  let dlg:IntegrationDialogs;
  $: setupKinds=kinds.filter(k=>k.supported&&(k.multiple||!states.some(x=>x.kind===k.kind)));
  function swap(next:Integration){states=states.some(x=>x.id===next.id)?states.map(x=>x.id===next.id?next:x):[...states,next];}
  function verifyExecution(i:Integration){
    if(!hasSessionToken()){reauth();return;}
    if(!confirm(en?'This sends one short test prompt to the Engine. It may use your subscription or API quota. Continue?':'Ini mengirim satu prompt uji singkat ke Engine dan dapat memakai kuota langganan atau API Anda. Lanjutkan?'))return;
    void run(async()=>{
      const next=await verifyIntegrationExecution(i.id).catch(async e=>{await reload();throw e;});
      swap(next);
    });
  }
  function sendTest(i:Integration){
    if(!hasSessionToken()){reauth();return;}
    if(!confirm(en?'This sends one fixed test message through this channel. Continue?':'Ini mengirim satu pesan uji tetap melalui kanal ini. Lanjutkan?'))return;
    void run(async()=>{
      const next=await sendIntegrationTest(i.id).catch(async e=>{await reload();throw e;});
      swap(next);
    });
  }
  // Results of owner-confirmed actions (tool calls, vault, GitHub); text only, never credentials.
  let outText:Record<string,string>={}, vq:Record<string,string>={}, args:Record<string,string>={};
  let alerts:Alert[]=[], unreadAlerts=0;
  const failure=(e:unknown)=>e instanceof AuthApiError?errText((e as AuthApiError&{problem?:{field_errors?:Array<{code:string}>}}).problem?.field_errors?.[0]?.code??null,en)||(en?'Request failed.':'Permintaan gagal.'):(en?'Request failed.':'Permintaan gagal.');
  function say(id:string,text:string){outText={...outText,[id]:text};}
  async function loadAlerts(){const r=await listAlerts().catch(()=>({notifications:[],unread:0}));alerts=r.notifications;unreadAlerts=r.unread;}
  function readAlerts(){
    if(!hasSessionToken()){reauth();return;}
    void run(async()=>{await markAlertsRead({all:true});await loadAlerts();});
  }
  let inferModel:Record<string,string>={};
  const modelsOf=(i:Integration):string[]=>{const m=(i.details as Record<string,unknown>|undefined)?.models;return Array.isArray(m)?m.filter((x):x is string=>typeof x==='string'):[];};
  function verifyInference(i:Integration){
    if(!hasSessionToken()){reauth();return;}
    if(!confirm(en?'This sends one tiny inference request to the provider and may be billed to your account. Continue?':'Ini mengirim satu permintaan inferensi kecil ke provider dan dapat ditagihkan ke akun Anda. Lanjutkan?'))return;
    void run(async()=>{swap(await verifyIntegrationInference(i.id,inferModel[i.id]?{model:inferModel[i.id]}:{}).catch(async e=>{await reload();throw e;}));});
  }
  function callTool(i:Integration,tool:string){
    if(!hasSessionToken()){reauth();return;}
    let parsed:Record<string,unknown>={};
    try{const t=(args[i.id]??'').trim();if(t)parsed=JSON.parse(t) as Record<string,unknown>;}catch{say(i.id,en?'Arguments must be a JSON object.':'Argumen harus berupa objek JSON.');return;}
    if(!confirm(en?`Call the tool "${tool}" on this MCP server? It runs with the server's own permissions.`:`Panggil tool "${tool}" di server MCP ini? Tool berjalan dengan izin server itu sendiri.`))return;
    void run(async()=>{
      try{
        const r=await callIntegrationTool(i.id,tool,parsed);
        say(i.id,`${tool}${r.result.is_error?' (error)':''}: ${r.result.content.map(c=>c.text??`[${c.type}]`).join(' ').slice(0,400)}`);
      }catch(e){say(i.id,failure(e));}
    });
  }
  function syncVault(i:Integration){
    if(!hasSessionToken()){reauth();return;}
    void run(async()=>{
      try{
        const r=await syncIntegrationVault(i.id);
        say(i.id,en?`Synced ${r.scanned} notes: ${r.added} new, ${r.updated} changed, ${r.unchanged} unchanged, ${r.removed} removed${r.truncated?' (truncated)':''}.`:`${r.scanned} catatan disinkronkan: ${r.added} baru, ${r.updated} berubah, ${r.unchanged} tetap, ${r.removed} dihapus${r.truncated?' (terpotong)':''}.`);
      }catch(e){say(i.id,failure(e));}
    });
  }
  function searchVault(i:Integration){
    void run(async()=>{
      try{
        const r=await searchIntegrationVault(i.id,vq[i.id]??'');
        say(i.id,r.notes.length?r.notes.map(n=>`${n.title} (${n.path})`).join(' · '):(en?'No matching notes. Sync the vault first.':'Tidak ada catatan yang cocok. Sinkronkan vault terlebih dahulu.'));
      }catch(e){say(i.id,failure(e));}
    });
  }
  function browseGithub(i:Integration,resource:string){
    void run(async()=>{
      try{
        const r=await readGithubResource(i.id,resource);
        const rows=(Object.values(r)[0]??[]) as Array<Record<string,unknown>>;
        say(i.id,rows.length?`${resource}: `+rows.slice(0,8).map(x=>String(x.full_name??x.title??x.name??x.number??x.id)).join(' · '):`${resource}: ${en?'none':'tidak ada'}`);
      }catch(e){say(i.id,failure(e));}
    });
  }
  // Owner-confirmed GitHub writes (always one explicit action; pull requests are created as drafts).
  const ghForms:Record<string,Array<[string,string,boolean]>>={
    issues:[['title','Title',true],['body','Body',false]],
    branches:[['name','New branch',true],['from','From branch (default branch if empty)',false]],
    files:[['path','File path',true],['branch','Branch',true],['content','Content',true],['message','Commit message',true]],
    pulls:[['title','Title',true],['head','Head branch',true],['base','Base branch',true],['body','Body',false]]
  };
  let ghAction:Record<string,string>={}, ghVals:Record<string,Record<string,string>>={};
  function setGh(id:string,k:string,v:string){ghVals={...ghVals,[id]:{...(ghVals[id]??{}),[k]:v}};}
  function writeGithub(i:Integration){
    if(!hasSessionToken()){reauth();return;}
    const action=ghAction[i.id]??'issues';
    const vals=ghVals[i.id]??{};
    const fields:Record<string,string>={};
    for(const [k,,req] of ghForms[action]??[]){const v=(vals[k]??'').trim();if(v)fields[k]=v;else if(req){say(i.id,en?'Complete the required fields first.':'Lengkapi kolom wajib terlebih dahulu.');return;}}
    if(!confirm(en?`This creates one ${action==='pulls'?'draft pull request':action==='files'?'file commit':action.slice(0,-1)} in the configured repository on GitHub. Continue?`:`Ini membuat satu ${action==='pulls'?'draft pull request':action==='files'?'commit file':action==='issues'?'issue':'branch'} di repositori yang dikonfigurasi di GitHub. Lanjutkan?`))return;
    void run(async()=>{
      try{
        const r=await writeGithubResource(i.id,action,action==='pulls'?{...fields,draft:true}:fields);
        say(i.id,`${action}: `+Object.entries(r).map(([k,v])=>`${k}=${String(v)}`).join(' · '));
      }catch(e){say(i.id,failure(e));}
    });
  }
  function removeInstance(i:Integration){
    if(!hasSessionToken()){reauth();return;}
    void run(async()=>{await deleteIntegration(i.id);states=states.filter(x=>x.id!==i.id);});
  }
  function dropSecret(i:Integration){
    if(!hasSessionToken()){reauth();return;}
    void run(async()=>{swap(await deleteIntegrationSecret(i.id));});
  }
  function change(n:Notice,action:NoticeChange['action']){
    if(!hasSessionToken()){reauth();return;}
    void run(async()=>{
      await changeNotice({sequence:n.sequence,action});
      notices=await getInbox();
    });
  }
  function markAllRead(){
    if(!hasSessionToken()){reauth();return;}
    const pending=notices.filter(n=>!n.archived&&!n.is_read);
    void run(async()=>{
      try{
        for(const n of pending){
          if(!mounted)return;
          await changeNotice({sequence:n.sequence,action:'read'});
        }
      }finally{
        if(mounted)notices=await getInbox();
      }
    });
  }
  function save(){
    if(!hasSessionToken()){reauth();return;}
    void run(async()=>{
      // Each tab saves only its own preference; the other one is the current live value.
      saved=await saveAppearance({theme:tab==='appearance'?shownTheme:theme,locale:tab==='general'?shownLocale:locale,revision:saved.revision});
      if(mounted)applyAppearance(saved);
    });
  }
</script>
<div class="sys-page">
  <div class="sys-heading">
    <p class="sys-eyebrow"><Icon name="settings" size={15}/> {en?'Workspace administration':'Administrasi ruang kerja'} <span aria-hidden="true">/</span> {title}</p>
    <div class="page-heading od-row between wrap g16"><h1 tabindex="-1">{title}</h1><div class="od-cluster g12">
      {#if integrations}<button class="btn primary" data-action="igCatalog" disabled={!ready||!setupKinds.length} title={ready&&!setupKinds.length?(en?'Every supported integration is already set up.':'Semua integrasi yang didukung sudah disiapkan.'):undefined} on:click={()=>dlg.choose()}><Icon name="plus"/><span>{en?'Set up integration':'Siapkan integrasi'}</span></button>
      {:else if inbox}
        <button class="btn secondary" data-action="nfPrefs" disabled><Icon name="sliders-horizontal"/><span>{en?'Notification preferences':'Preferensi notifikasi'}</span></button>
        <button class="btn primary" data-action="nfAllRead" disabled={busy||!unread||filtered||tab==='archived'} on:click={markAllRead}><Icon name="check"/><span>{en?'Mark all as read':'Tandai semua dibaca'}</span></button>
      {/if}
    </div></div>
    <p class="sys-deck">{description}</p>
  </div>
  {#if integrations}
    {#if unreadAlerts}
      <div class="panel od-stack g8" role="status" data-alerts aria-label={en?'Alerts':'Peringatan'}>
        <p><b>{en?'Alerts':'Peringatan'}</b> · {unreadAlerts} {en?'unread':'belum dibaca'}</p>
        {#each alerts.slice(0,5) as a (a.id)}<p class="muted" data-alert={a.kind}>{a.read?'':'● '}{a.summary}</p>{/each}
        <div class="od-cluster g8"><button class="btn secondary compact" data-action="igAlertsRead" disabled={busy} on:click={readAlerts}><span>{en?'Mark all as read':'Tandai semua dibaca'}</span></button></div>
      </div>
    {/if}
    <div class="panel sys-band" role="group" aria-label={en?'Connection status':'Status koneksi'}>
      {#each summary as [label,count,icon,tone] (icon)}
        <div class="od-row"><span class={'tile-icon '+tone}><Icon name={icon}/></span>
          <div class="od-stat"><b class="num">{count}</b><small>{label}</small></div>
        </div>
      {/each}
    </div>
  {/if}
  <nav class="context-tabs" aria-label={title}>
    {#each tabs as [id,label,glyph] (id)}
      <button type="button" data-action={inbox?'nfView':integrations?'igView':'stTab'} data-value={id} aria-current={tab===id?'page':undefined} on:click={()=>{tab=id??'';selected='';}}>
        <Icon name={glyph??'settings'} size={17}/><span>{label}</span>{#if id==='unread'&&unread}<span class="count">{unread}</span>{/if}
      </button>
    {/each}
  </nav>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if !ready&&busy}<p role="status">{en?'Loading…':'Memuat…'}</p>{/if}
  {#if integrations||inbox}
    <div class="sys-toolbar">
      <label class="search"><Icon name="search" size={17}/><span class="sr">{searchLabel}</span><input id={inbox?'nf-search':'ig-search'} type="search" placeholder={searchLabel} bind:value={query} on:input={()=>{if(integrations)selected='';}}/></label>
      {#if integrations}
        <div class="od-field field">
          <label for="field-ig-category">{en?'Type':'Jenis'}</label>
          <select id="field-ig-category" bind:value={category} on:change={()=>selected=''}>
            <option value="">{en?'All categories':'Semua kategori'}</option>
            {#each groups as [id,label,local] (id)}<option value={id}>{en?label:local}</option>{/each}
          </select>
        </div>
      {:else}
        <div class="od-field field">
          <label for="field-nf-category">{en?'Category':'Kategori'}</label>
          <select id="field-nf-category" bind:value={category}>
            <option value="">{en?'All':'Semua'}</option>
            <option value="execution">{en?'Execution':'Eksekusi'}</option>
          </select>
        </div>
        <div class="od-field field">
          <label for="field-nf-severity">{en?'Severity':'Tingkat keparahan'}</label>
          <select id="field-nf-severity" bind:value={severity}>
            <option value="">{en?'All':'Semua'}</option>
            <option value="failed">{en?'Failed':'Gagal'}</option>
            <option value="paused">{en?'Paused':'Dijeda'}</option>
          </select>
        </div>
        <div class="od-field field">
          <label for="field-nf-project">{en?'Project':'Proyek'}</label>
          <select id="field-nf-project" bind:value={project}>
            <option value="">{en?'All projects':'Semua proyek'}</option>
            {#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </div>
      {/if}
    </div>
  {/if}
  {#if integrations}
    <section id="ig-results" class="od-stack g24" aria-label={title}>
      {#if !registry}<p role="alert">{en?'Registry unavailable':'Registry tidak tersedia'}</p>{/if}
      {#each results as group (group.id)}
        <section class="od-stack g12" aria-labelledby={'ig-group-'+group.id}>
          <div class="sys-group-head"><h2 id={'ig-group-'+group.id}>{group.name}</h2><span class="count">{group.cards.length}</span></div>
          <div class="sys-grid">
            {#each group.cards as item (item.id)}
              <article class="panel sys-card">
                <div class="od-cluster between">
                  <span class={'tile-icon sys-card-glyph '+(item.healthy?'mint':item.attention?'warning':'neutral')}>{#if item.logo}<span class={'brand-logo '+item.logo.kind+' brand-'+item.logo.file} aria-hidden="true"></span>{:else}<Icon name={item.glyph} size={22}/>{/if}</span>
                  <span class={'pill '+(item.healthy?'success':item.attention?'warning':'neutral')}>
                    <Icon name={item.healthy?'circle-check':item.attention?'triangle-alert':'circle-dashed'} size={14}/>{item.status}
                  </span>
                </div>
                <h3>{item.name}</h3><p>{item.description}</p>
                {#if selected===item.id}
                  <p>{#if item.adapter}{item.adapter.transport.toUpperCase()} · {item.adapter.capabilities.join(' · ')||'—'}
                    {:else if item.group==='models'}{en?'Protocol':'Protokol'}: {providerProtocol[item.id]?.[en?0:1]}. {en?'A Brain is matched by API protocol, not vendor. Discovery lists models; "Verify inference" proves one works.':'Brain dicocokkan berdasarkan protokol API, bukan vendor. Penemuan hanya menampilkan model; "Verifikasi inferensi" membuktikan satu model berjalan.'}
                    {:else if item.instances.length===0}{en?'No connection is stored for this integration.':'Tidak ada koneksi tersimpan untuk integrasi ini.'}{/if}</p>
                  <p class="muted" data-integration-implementation>{implementationLine(item.instances[0],en)}</p>
                  {#each item.instances as inst (inst.id)}
                    <div class="od-stack g8" data-integration-instance={inst.id} data-integration-state={inst.status}>
                      <p><b>{inst.name}</b> · {instanceLine(inst,en)}</p>
                      {#if inst.error_code}<p role="status" data-integration-error={inst.error_code}>{probeError(inst.error_code,en)} {backoffText(inst.retry_after_ms,en)}</p>{/if}
                      {#if inst.status==='detected'}<p>{en?'Installed only. Authentication, capability and execution readiness are not verified.':'Hanya terpasang. Autentikasi, kapabilitas, dan kesiapan eksekusi belum diverifikasi.'}</p>{/if}
                      {#if securityState(inst,en)}<p class="muted" data-integration-security={securityState(inst,en).key}>{securityState(inst,en).text}</p>{/if}
                      {#if deliveryLine(inst,en)}<p class="muted" data-integration-delivery>{deliveryLine(inst,en)}</p>{/if}
                      {#if inferenceLine(inst,en)}<p class="muted" data-integration-inference>{inferenceLine(inst,en)}</p>{/if}
                      {#if outText[inst.id]}<p class="muted" role="status" data-integration-result>{outText[inst.id]}</p>{/if}
                      {#if attributionLine(inst,en)}<p class="muted" data-integration-attribution>{attributionLine(inst,en)}</p>{/if}
                      {#if tierSummary(inst.details)}<p class="muted" data-integration-tiers>{tierSummary(inst.details)}</p>{/if}
                      {#if inst.capabilities.length}<p class="muted" data-integration-capabilities>{inst.capabilities.slice(0,20).join(' · ')}</p>{/if}
                      {#if inst.kind==='obsidian'&&inst.enabled&&inst.status==='connected'}
                        <div class="od-cluster g8"><input class="input" data-field="igVaultQuery" aria-label={en?'Search synced notes':'Cari catatan tersinkron'} placeholder={en?'Search synced notes':'Cari catatan tersinkron'} bind:value={vq[inst.id]} on:keydown={e=>{if(e.key==='Enter')searchVault(inst);}}/><button class="btn secondary compact" data-action="igVaultSearch" data-value={inst.id} disabled={busy} on:click={()=>searchVault(inst)}><span>{en?'Search':'Cari'}</span></button></div>
                      {/if}
                      {#if inst.kind==='mcp'&&inst.enabled&&inst.status==='connected'&&Array.isArray(inst.config?.allowed_tools)&&(inst.config.allowed_tools as string[]).length}
                        <div class="od-cluster g8"><input class="input" data-field="igToolArgs" aria-label={en?'Tool arguments (JSON object)':'Argumen tool (objek JSON)'} placeholder={'{"key":"value"}'} bind:value={args[inst.id]}/>
                          {#each inst.config.allowed_tools as string[] as tool (tool)}<button class="btn secondary compact" data-action="igTool" data-value={inst.id+':'+tool} disabled={busy} on:click={()=>callTool(inst,tool)}><span>{tool}</span></button>{/each}</div>
                      {/if}
                      <div class="od-cluster g8">
                        {#if !inst.enabled}
                          <button class="btn primary compact" data-action="igConnect" data-value={inst.id} disabled={busy} on:click={()=>act(inst.id,'connect')}><span>{en?'Connect':'Hubungkan'}</span></button>
                        {:else}
                          <button class="btn secondary compact" data-action="igTest" data-value={inst.id} disabled={busy} on:click={()=>act(inst.id,'test')}><span>{en?'Test':'Uji'}</span></button>
                          {#if inst.status==='unavailable'}<button class="btn secondary compact" data-action="igReconnect" data-value={inst.id} disabled={busy} on:click={()=>act(inst.id,'reconnect')}><span>{en?'Reconnect':'Hubungkan ulang'}</span></button>{/if}
                          <button class="btn secondary compact" data-action="igDisable" data-value={inst.id} disabled={busy} on:click={()=>act(inst.id,'disable')}><span>{en?'Disable':'Nonaktifkan'}</span></button>
                        {/if}
                        {#if item.def?.execution_check&&inst.enabled&&(inst.status==='connected'||inst.status==='detected')}<button class="btn secondary compact" data-action="igVerify" data-value={inst.id} disabled={busy} on:click={()=>verifyExecution(inst)}><span>{en?'Verify execution':'Verifikasi eksekusi'}</span></button>{/if}
                        {#if item.def?.inference_check&&inst.enabled&&inst.status==='connected'&&modelsOf(inst).length}
                          <select class="input" data-field="igModel" aria-label={en?'Model for Verify inference':'Model untuk Verifikasi inferensi'} bind:value={inferModel[inst.id]}>
                            <option value="">{en?'Default model':'Model default'}</option>
                            {#each modelsOf(inst) as m (m)}<option value={m}>{m}</option>{/each}
                          </select>
                        {/if}
                        {#if item.def?.inference_check&&inst.enabled&&inst.status==='connected'}<button class="btn secondary compact" data-action="igInfer" data-value={inst.id} disabled={busy} on:click={()=>verifyInference(inst)}><span>{en?'Verify inference':'Verifikasi inferensi'}</span></button>{/if}
                        {#if inst.kind==='obsidian'&&inst.enabled&&inst.status==='connected'}<button class="btn secondary compact" data-action="igVaultSync" data-value={inst.id} disabled={busy} on:click={()=>syncVault(inst)}><span>{en?'Sync vault':'Sinkronkan vault'}</span></button>{/if}
                        {#if inst.kind==='github'&&inst.enabled&&inst.status==='connected'}
                          {#each ['repositories','issues','pulls','branches','workflows','runs','projects'] as r (r)}<button class="btn secondary compact" data-action="igGithub" data-value={inst.id+':'+r} disabled={busy} on:click={()=>browseGithub(inst,r)}><span>{r}</span></button>{/each}
                          <div class="od-stack g8" role="group" aria-label={en?'Create on GitHub':'Buat di GitHub'} data-gh-write>
                            <div class="od-cluster g8">
                              <select class="input" data-field="igGhAction" aria-label={en?'GitHub action':'Aksi GitHub'} bind:value={ghAction[inst.id]}>
                                <option value="issues">{en?'Create issue':'Buat issue'}</option><option value="branches">{en?'Create branch':'Buat branch'}</option><option value="files">{en?'Commit new file':'Commit file baru'}</option><option value="pulls">{en?'Create draft pull request':'Buat draft pull request'}</option>
                              </select>
                              <button class="btn secondary compact" data-action="igGhWrite" data-value={inst.id} disabled={busy} on:click={()=>writeGithub(inst)}><span>{en?'Create':'Buat'}</span></button>
                            </div>
                            {#each ghForms[ghAction[inst.id]??'issues']??[] as [k,label,req] (k)}
                              <input class="input" data-field={'igGh-'+k} aria-label={label} placeholder={label+(req?' *':'')} maxlength={k==='content'?20000:256} value={ghVals[inst.id]?.[k]??''} on:input={e=>setGh(inst.id,k,e.currentTarget.value)}/>
                            {/each}
                          </div>
                        {/if}
                        {#if item.def?.delivery_check&&inst.enabled&&inst.status==='connected'}<button class="btn secondary compact" data-action="igSendTest" data-value={inst.id} disabled={busy} on:click={()=>sendTest(inst)}><span>{en?'Send test notification':'Kirim notifikasi uji'}</span></button>{/if}
                        <button class="btn secondary compact" data-action="igEdit" data-value={inst.id} disabled={busy} on:click={()=>dlg.open(inst.kind,inst)}><span>{en?'Edit':'Sunting'}</span></button>
                        {#if inst.has_secret}<button class="btn secondary compact" data-action="igDropSecret" data-value={inst.id} disabled={busy} on:click={()=>dropSecret(inst)}><span>{en?'Remove credential':'Hapus kredensial'}</span></button>{/if}
                        <button class="btn quiet compact" data-action="igDelete" data-value={inst.id} disabled={busy} on:click={()=>removeInstance(inst)}><span>{en?'Delete':'Hapus'}</span></button>
                      </div>
                    </div>
                  {/each}
                  {#if item.setup}
                    <div class="od-cluster g8"><button class="btn primary compact" data-action="igSetup" data-value={item.id} disabled={busy} on:click={()=>dlg.open(item.id)}><Icon name="plus"/><span>{en?'Set up':'Siapkan'}</span></button></div>
                  {:else if item.unsupported}
                    <p data-integration-unsupported={item.unsupported}>{unsupportedReason(item.unsupported,en)}</p>
                  {/if}
                {/if}
                <footer><small>{item.instances.find(x=>x.observed_version)?.observed_version??item.connection?.version??(item.healthy?(en?'Version unknown':'Versi tidak diketahui'):(en?'Not yet verified':'Belum diverifikasi'))}</small>
                  <button class="btn secondary compact" data-action="igInspect" data-value={item.id} aria-expanded={selected===item.id}
                    on:click={()=>selected=selected===item.id?'':item.id}><Icon name="arrow-right"/><span>{en?'Inspect':'Periksa'}</span></button>
                </footer>
              </article>
            {/each}
          </div>
        </section>
      {:else}
        <section class="panel"><div class="empty">
          <span class="tile-icon neutral"><Icon name="plug" size={22}/></span>
          <h3 aria-level="2">{en?'No matching integrations':'Tidak ada integrasi yang cocok'}</h3>
          <p>{en?'Try a different category, status, or search term.':'Coba kategori, status, atau kata kunci lain.'}</p>
          <button class="btn secondary" data-action="igReset" on:click={()=>{category=query=selected='';tab='all';}}>{en?'Clear':'Hapus'}</button>
        </div></section>
      {/each}
    </section>
  {:else if inbox}
    <div class="od-stack g12" id="nf-results">
      {#if visible.length}
        <div class="panel sys-inbox"><section aria-labelledby="nf-group-jobs">
          <h3 aria-level="2" id="nf-group-jobs">{en?'Execution':'Eksekusi'} <span class="count">{visible.length}</span></h3>
          <ul class="sys-inbox">
            {#each visible as n (n.sequence)}
              {@const failed=n.status==='failed'}
              {@const readLabel=n.is_read?(en?'Mark unread':'Tandai belum dibaca'):(en?'Mark read':'Tandai dibaca')}
              {@const fileLabel=n.archived?(en?'Restore':'Pulihkan'):(en?'Archive':'Arsipkan')}
              <li class="sys-item" data-severity={failed?'warning':'info'} data-read={String(n.is_read)}>
                <span class="tile-icon neutral"><Icon name={failed?'circle-alert':'info'}/></span>
                <div class="od-stack g4">
                  <div class="od-cluster g8"><span class="pill neutral">{failed?(en?'Failed':'Gagal'):(en?'Paused':'Dijeda')}</span><small>{en?'Job':'Pekerjaan'}</small>{#if !n.is_read}<span class="pill neutral">{en?'Unread':'Belum dibaca'}</span>{/if}</div>
                  <button type="button" class="event-title" data-action="nfOpen" aria-expanded={selected===n.sequence} on:click={()=>selected=selected===n.sequence?'':n.sequence}>{n.job_id}</button>
                  <small>{projectName(n.project_id,projects)} · {new Date(n.occurred_at).toLocaleString(locale)}</small>
                  {#if selected===n.sequence}<small>{en?'Execution log':'Log eksekusi'} #{n.sequence} · {en?'Historical event, not current status':'Peristiwa historis, bukan status terkini'}</small>{/if}
                </div>
                <aside>
                  <button class="ib" title={readLabel} aria-label={readLabel} data-action="nfRead" disabled={busy} on:click={()=>change(n,n.is_read?'unread':'read')}><Icon name={n.is_read?'mail':'check'}/></button>
                  <button class="ib" title={fileLabel} aria-label={fileLabel} data-action="nfFile" disabled={busy} on:click={()=>change(n,n.archived?'restore':'archive')}><Icon name={n.archived?'archive-restore':'archive'}/></button>
                </aside>
              </li>
            {/each}
          </ul>
        </section></div>
      {:else if ready}
        <div class="panel"><div class="empty">
          <span class="tile-icon neutral"><Icon name="bell" size={22}/></span>
          <h3 aria-level="2">{emptyTitle}</h3><p>{emptyHint}</p>
          {#if filtered}
            <button class="btn secondary" data-action="nfClear" on:click={()=>{query=category=severity=project=selected='';document.getElementById('nf-search')?.focus();}}><span>{en?'Clear filters':'Hapus filter'}</span></button>
          {/if}
        </div></div>
      {/if}
    </div>
  {:else}
    <section class="sys-setting-card od-stack g16" aria-label={current?.[1]}>
      <section class="panel box sys-section od-stack g16">
        <div class="od-cluster between"><h2 class="od-row g8"><Icon name={current?.[2]??'settings'}/><span>{current?.[1]}</span></h2></div>
        {#if tab==='appearance'||tab==='general'}
          <p class="muted">{tab==='general'?(en?'Only language is saved. Theme is set under Appearance. Other settings are unavailable.':'Hanya bahasa yang disimpan. Tema diatur di Tampilan. Pengaturan lain belum tersedia.'):(en?'Appearance is shared across modules. Other settings are unavailable.':'Tampilan berlaku di semua modul. Pengaturan lain belum tersedia.')}</p>
          <div class="sys-fields">
            {#each tab==='general'?generalFields:appearanceFields as [key,label,local] (key)}
              {@const id='field-st-'+key}
              <div class="od-field field">
                <label for={id}>{en?label:local}{#if tab==='general'&&key==='name'}<span class="required">&nbsp;*</span>{/if}</label>
                {#if key==='language'}
                  <select {id} value={shownLocale} on:change={e=>pickLocale=e.currentTarget.value==='id'?'id':'en'} disabled={busy||!ready}>
                    <option value="en">English</option><option value="id">Bahasa Indonesia</option>
                  </select>
                {:else if key==='name'}
                  <input {id} disabled placeholder={en?'Unavailable':'Belum tersedia'}/>
                {:else}
                  <select {id} aria-disabled="true" tabindex="-1" on:mousedown={unavailable} on:click={unavailable} on:keydown={unavailableKey} aria-describedby={tab==='appearance'&&key==='performance'?'hint-'+id:undefined}><option>{en?'Unavailable':'Belum tersedia'}</option></select>
                {/if}
                {#if tab==='appearance'&&key==='performance'}<small id={'hint-'+id}>{en?'Reduce motion, gradients and blur.':'Kurangi animasi, gradasi, dan efek blur.'}</small>{/if}
              </div>
            {/each}
          </div>
          {#if tab==='appearance'}
            <div id="st-preview"><div class="sys-fields" role="group" aria-label={en?'Theme':'Tema'}>
              {#each ['dark','light'] as mode (mode)}
                <button type="button" class={'sys-swatch '+mode} class:current={shownTheme===mode} data-action="stTheme" data-value={mode} disabled={busy||!ready} aria-pressed={shownTheme===mode} on:click={()=>pickTheme=mode==='light'?'light':'dark'}><strong>{mode==='light'?(en?'Light':'Terang'):(en?'Dark':'Gelap')}</strong><i aria-hidden="true"></i></button>
              {/each}
            </div></div>
          {/if}
          <div class="sys-savebar"><p id="st-draft-status" class="small" role="status">{!ready?'—':changed?(en?'Unsaved changes':'Perubahan belum disimpan'):saved.revision===0?(en?'No workspace preferences saved yet':'Preferensi ruang kerja belum disimpan'):(en?'Values saved in this workspace':'Nilai tersimpan di ruang kerja ini')}</p>
            <div class="od-cluster g8"><button class="btn quiet" data-action="stCancel" disabled={!changed||busy||!ready} on:click={()=>{pickTheme=pickLocale=undefined;}}>{en?'Discard draft':'Buang draf'}</button>
            <button class="btn primary" data-action="stSave" disabled={!dirty||busy||!ready} on:click={save}><Icon name="save"/><span>{en?'Save':'Simpan'}</span></button></div>
          </div>
        {:else if policies}
          <p class="muted">
            {#if tab==='execution'&&registry}
              {registry.manual_mode?(en?'Manual mode':'Mode manual'):''}
              {registry.configured.length} {en?'configured adapters.':'adapter terkonfigurasi.'}
            {:else if tab==='development'}
              {en?'Promotion to main requires separate owner approval.':'Promosi ke main memerlukan persetujuan pemilik secara terpisah.'}
            {:else if tab==='knowledge'}
              {en?'Local knowledge works without Obsidian.':'Pengetahuan lokal berfungsi tanpa Obsidian.'}
            {/if}
            {en?'These settings are unavailable.':'Pengaturan ini belum tersedia.'}
          </p>
          <div class="sys-fields">
            {#each policies as [key,label,local,control,hint] (key)}
              {@const id='field-st-'+key}
              <div class="od-field field">
                <label for={id}>{en?label:local}{#if control!=='select'}<span class="required">&nbsp;*</span>{/if}</label>
                {#if control==='select'}
                  <select {id} aria-disabled="true" tabindex="-1" on:mousedown={unavailable} on:click={unavailable} on:keydown={unavailableKey} aria-describedby={hint?'hint-'+id:undefined}><option>{en?'Unavailable':'Belum tersedia'}</option></select>
                {:else}
                  <input {id} type={control} disabled aria-describedby={hint?'hint-'+id:undefined} placeholder={en?'Unavailable':'Belum tersedia'}/>
                {/if}
                {#if hint}<small id={'hint-'+id}>{en?hint[0]:hint[1]}</small>{/if}
              </div>
            {/each}
          </div>
          <div class="sys-savebar">
            <p id="st-draft-status" class="small" role="status">{en?'Read only':'Hanya baca'}</p>
            <div class="od-cluster g8">
              <button class="btn quiet" data-action="stCancel" disabled>{en?'Discard draft':'Buang draf'}</button>
              <button class="btn primary" data-action="stSave" disabled><Icon name="save"/><span>{en?'Save':'Simpan'}</span></button>
            </div>
          </div>
        {:else if tab==='about'}
          <p class="muted">{en?'Review this design build and the Engine compatibility it demonstrates.':'Tinjau versi desain ini dan kompatibilitas Engine yang didemonstrasikan.'}</p>
          <dl>
            {#each [[en?'Crewbit design version':'Versi desain Crewbit','1.3'],[en?'Backend version':'Versi backend',null],[en?'Engine compatibility':'Kompatibilitas Engine',supported],[en?'System information':'Informasi sistem',null],[en?'Update availability':'Ketersediaan pembaruan',en?'Not yet verified':'Belum diverifikasi']] as [label,value] (label)}
              <div class="pair"><dt>{label}</dt><dd>{value||(en?'Unavailable':'Belum tersedia')}</dd></div>
            {/each}
            <div class="pair"><dt>{en?'License information':'Informasi lisensi'}</dt><dd><span class="od-stack g4"><span>MIT</span><span><a class="text-link" href="/assets/Lucide-LICENSE.txt" download="Lucide-LICENSE.txt">Lucide</a> · <a class="text-link" href="/assets/Manrope-LICENSE.txt" download="Manrope-LICENSE.txt">Manrope</a> · <a class="text-link" href="/assets/JetBrainsMono-LICENSE.txt" download="JetBrainsMono-LICENSE.txt">JetBrains Mono</a></span></span></dd></div>
          </dl>
          <div class="od-cluster g8"><button class="btn secondary" data-action="stCheck" disabled><Icon name="refresh-cw"/><span>{en?'Check for updates':'Periksa pembaruan'}</span></button>
            <button class="btn secondary" disabled><Icon name="file-text"/><span>{en?'Design documentation':'Dokumentasi desain'}</span></button>
            <button class="btn quiet" disabled><Icon name="component"/><span>{en?'Design system':'Sistem desain'}</span></button>
          </div>
        {/if}
      </section>
      {#if tab==='execution'||tab==='knowledge'}
        {@const execution=tab==='execution'}
        {@const target=execution?'integrations':'knowledge'}
        {@const recovery=en?'Recovery Center':'Pusat Pemulihan'}
        <section class="panel box sys-section od-stack g16">
          <div class="od-cluster between"><h2 class="od-row g8"><Icon name={execution?'heart-pulse':'cloud'}/><span>{execution?recovery:'Obsidian Vault'}</span></h2></div>
          {#if execution}
            <button class="btn secondary" data-action="route" data-value="recovery" on:click={()=>navigate('recovery')}><Icon name="arrow-right"/><span>{recovery}</span></button>
          {:else}
            <button class="btn secondary" data-action="stVault" disabled><Icon name="arrow-right"/><span>{en?'Review vault sync':'Tinjau sinkronisasi vault'}</span></button>
          {/if}
          <button class="btn quiet" data-action="route" data-value={target} on:click={()=>navigate(target)}>
            <Icon name={execution?'plug':'book-open'}/><span>{execution?(en?'Integrations':'Integrasi'):(en?'Knowledge Base':'Basis Pengetahuan')}</span>
          </button>
        </section>
      {/if}
      {#if tab==='security'}
        <AccessPanels {en} {navigate} {signOut} {passwordChanged} {reauth}/>
      {:else if tab==='storage'}
        {@const unavailable=en?'Unavailable':'Belum tersedia'}
        <section class="panel box sys-section od-stack g16">
          <div class="od-cluster between"><h2 class="od-row g8"><Icon name="database"/><span>{en?'SQLite and storage':'SQLite dan penyimpanan'}</span></h2></div>
          <dl>{#each ['SQLite','Status','Cache',en?'Logs':'Log'] as label (label)}<div class="pair"><dt>{label}</dt><dd>{unavailable}</dd></div>{/each}</dl>
          <div class="od-cluster g8">
            <button class="btn text-link" data-action="route" data-value="resources" on:click={()=>navigate('resources')}><Icon name="activity"/><span>{en?'Resource Monitor':'Monitor Sumber Daya'}</span></button>
            <button class="btn secondary" data-action="rsCleanup" disabled><Icon name="trash-2"/><span>{en?'Safe cleanup':'Pembersihan aman'}</span></button>
            <button class="btn quiet danger" data-action="stPurge" disabled><Icon name="trash-2"/><span>{en?'Clear cache':'Bersihkan cache'}</span></button>
          </div>
        </section>
        <section class="panel box sys-section od-stack g16">
          <div class="od-cluster between"><h2 class="od-row g8"><Icon name="archive"/><span>{en?'Backup & restore':'Cadangan & pemulihan'}</span></h2></div>
          <dl><div class="pair"><dt>{en?'Latest local backup':'Cadangan lokal terakhir'}</dt><dd>{unavailable}</dd></div></dl>
          <div class="notice neutral od-row-top"><Icon name="lock"/><div class="od-fill">{en?'Configuration backup and transfer are unavailable.':'Pencadangan dan transfer konfigurasi belum tersedia.'}</div></div>
          <div class="od-cluster g8">
            <button class="btn secondary" data-action="stMakeBackup" disabled><Icon name="archive"/><span>{en?'Create configuration backup':'Buat cadangan konfigurasi'}</span></button>
            <button class="btn secondary" data-action="stRestore" disabled><Icon name="archive-restore"/><span>{en?'Restore backup':'Pulihkan cadangan'}</span></button>
          </div>
          <hr/><div class="od-cluster g8">
            <button class="btn secondary" data-action="stExport" disabled><Icon name="download"/><span>{en?'Export configuration':'Ekspor konfigurasi'}</span></button>
            <button class="btn secondary" data-action="stImport" disabled><Icon name="upload"/><span>{en?'Import configuration':'Impor konfigurasi'}</span></button>
            <button class="btn quiet" data-action="stMigrate" disabled><Icon name="arrow-right"/><span>{en?'Review workspace migration':'Tinjau migrasi ruang kerja'}</span></button>
          </div>
        </section>
      {/if}
    </section>
  {/if}
</div>
{#if integrations}
  <IntegrationDialogs bind:this={dlg} {en} cards={items} saved={swap} {reload} signedIn={hasSessionToken} {reauth}/>
{/if}
