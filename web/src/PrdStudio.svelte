<script lang="ts">
  import {onMount,onDestroy,tick} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import PrdMarkdown from './PrdMarkdown.svelte';
  import {AuthApiError,apiRequest,writePrd,type Project,type PrdVersion} from './lib/api/auth';

  export let project:Project;
  export let locale:'en'|'id';
  export let versions:PrdVersion[];
  export let drafts: Map<string,{base:string;fields:Record<string,string>}>;
  export let tasks:number|undefined;
  export let navigate:(key:string)=>void;
  export let saved:(v:PrdVersion)=>void;
  export let pending:{project:string;base:string;fields:Record<string,string>}|undefined;
  export let resumePrd:(project:string,base:string,fields?:Record<string,string>)=>void;
  export let consume:()=>void;
  export let openDiscovery:(sessionId:string)=>void;

  // Context from the discovery this Project was created from, if any.
  let discoveryId = '';

  const sections = [
    ['overview','Overview','Ringkasan'],['requirements','Requirements','Persyaratan'],
    ['core_features','Core features','Fitur utama'],['user_flow','User flow','Alur pengguna'],
    ['architecture','Architecture','Arsitektur'],['database_schema','Database schema','Skema basis data'],
    ['tech_stack','Tech stack','Teknologi'],['acceptance_criteria','Acceptance criteria','Kriteria penerimaan'],
    ['security_requirements','Security requirements','Persyaratan keamanan'],
    ['performance_budget','Performance budget','Batas performa'],['testing_strategy','Testing strategy','Strategi pengujian']
  ] as const;
  const links = [['prototype','monitor','Prototype Studio','Studio Prototipe'],['roadmap','route','Roadmap','Peta jalan'],['wiki','book-open','Wiki Codebase','Wiki Codebase'],['kanban','kanban','Kanban','Kanban']] as const;
  let current:PrdVersion|undefined = versions[0];
  let fields:Record<string,string> = {...current?.sections};
  let editing = current?.schema_version === 2 && !current.approved_at;
  let tab = 'documents', mode = 'write', index = 0, closed = false, focus = false;
  let busy = false, dirty = false, error = '', alive = true;
  let dialog:HTMLDialogElement;
  let editor:HTMLTextAreaElement;
  let operation:'approve'|'convert'|'create' = 'create';
  let goal = project.description || '', constraints = '';
  $: en = locale === 'en';
  $: lang = en ? 1 : 2;
  $: approved = versions.find(v => v.approved_at);
  $: legacy = current?.schema_version === 1;
  $: latest = current?.id === versions[0]?.id;
  $: active = sections[index] ?? sections[0];
  $: count = sections.filter(([key]) => fields[key]?.trim()).length;
  $: view = editing ? mode : 'preview';
  $: historyLabel = en ? 'Version history' : 'Riwayat versi';
  $: approveLabel = en ? 'Approve PRD' : 'Setujui PRD';
  $: createLabel = en ? 'Create PRD' : 'Buat PRD';
  $: convertLabel = en ? 'Convert to new draft' : 'Konversi ke draf baru';
  $: actionLabel = operation === 'convert' ? convertLabel : operation === 'approve' ? approveLabel : createLabel;
  $: document.body.classList.toggle('studio-focus',focus);

  onMount(() => {
    void apiRequest<{provisioning:{session_id:string}|null}>('/api/v1/projects/'+encodeURIComponent(project.id)+'/provisioning')
      .then(r => { discoveryId = r.provisioning?.session_id ?? ''; })
      .catch(() => { /* the link is optional context; the document stays usable */ });
    const buffered = drafts.get(project.id);
    const recovery = pending?.project === project.id ? pending : buffered;
    if (recovery) {
      if (recovery.base === (current?.id ?? '') && !legacy) {
        fields = recovery.fields;
        editing = true;
        dirty = true;
      } else if (recovery.base !== (current?.id ?? '')) {
        error = en ? 'Version changed. Review version history.' : 'Versi berubah. Tinjau riwayat versi.';
      }
      if (pending?.project === project.id) consume();
    }
  });
  onDestroy(() => {
    alive = false;
    document.body.classList.remove('studio-focus');
  });
  $: if (dirty && !legacy) drafts.set(project.id,{base:current?.id ?? '',fields});
  function unload(event:BeforeUnloadEvent) {
    if (dirty || busy) event.preventDefault();
  }
  function select(version:PrdVersion) {
    current = version;
    fields = {...version.sections};
    editing = version.schema_version === 2 && !version.approved_at && version.id === versions[0]?.id;
    index = 0; tab = 'documents'; dirty = false; error = '';
  }
  async function confirmAction(kind:typeof operation) {
    operation = kind;
    error = '';
    await tick();
    dialog.showModal();
  }
  async function submit(action:'versions'|'convert'|'approve') {
    if (busy || !latest) return;
    if (action === 'versions' && Object.values(fields).some(text => new TextEncoder().encode(text).length > 100000)) {
      error = en ? 'A section exceeds 100,000 bytes.' : 'Satu bagian melebihi 100.000 byte.';
      return;
    }
    if (action === 'approve' && (dirty || count !== 11)) {
      error = en ? 'Complete and save all 11 sections before approval.' : 'Lengkapi dan simpan 11 bagian sebelum persetujuan.';
      dialog.close();
      return;
    }
    busy = true; error = '';
    const previousIndex = index;
    const base = current?.id;
    try {
      const result = await writePrd(project.id,action === 'versions'
        ? {action,body:{sections:fields,base_version_id:base,source:base ? 'revision' : 'manual'}}
        : action === 'convert' ? {action,body:{base_version_id:base!,confirmed:true}}
        : {action,body:{version_id:base!}});
      if (drafts.get(project.id)?.fields === fields) drafts.delete(project.id);
      if (!alive) return;
      saved(result);
      await tick();
      if (alive) {
        select(result);
        if (action === 'versions') index = previousIndex;
      }
    } catch (cause) {
      if (!alive) return;
      if (cause instanceof AuthApiError && ['UNAUTHENTICATED','CSRF_FAILURE'].includes(cause.problem?.code ?? '')) {
        resumePrd(project.id,base ?? '',action === 'versions' ? fields : undefined);
      } else error = en ? 'Change not confirmed. Review the current version before retrying.' : 'Perubahan belum terkonfirmasi. Tinjau versi saat ini sebelum mencoba lagi.';
    } finally { busy = false; }
  }
  function confirm() {
    if (busy) return;
    if (operation === 'create') {
      if (!goal.trim()) return;
      fields = {overview:goal,requirements:constraints};
      editing = true; dirty = true;
    }
    dialog.close();
    void submit(operation === 'create' ? 'versions' : operation);
  }
  function insert(prefix:string,suffix:string) {
    const a = editor.selectionStart, b = editor.selectionEnd;
    editor.setRangeText(prefix+editor.value.slice(a,b)+suffix,a,b,'end');
    fields[active[0]] = editor.value; dirty = true;
    editor.focus(); editor.setSelectionRange(a+prefix.length,b+prefix.length);
  }
  function download() {
    const parts = legacy ? Object.entries(fields) : sections.map(([key,enLabel,idLabel]) => [en ? enLabel : idLabel,fields[key] ?? '']);
    const text = [...parts,...Object.entries(current?.preserved ?? {})].map(([name,body]) => '# '+name+'\n'+body).join('\n\n');
    const link = document.createElement('a');
    link.href = URL.createObjectURL(new Blob([text],{type:'text/markdown'}));
    link.download = 'PRD-v'+(current?.version_no ?? 'draft')+'.md';
    link.click(); URL.revokeObjectURL(link.href);
  }
</script>
<svelte:window on:beforeunload={unload} />

{#snippet badge(approved:boolean)}
  <span class="pill" class:success={approved} class:neutral={!approved}>{approved ? (en ? 'Approved' : 'Disetujui') : (en ? 'Draft' : 'Draf')}</span>
{/snippet}
{#snippet related()}
  <aside class="doc-meta od-stack g16">
    <section class="panel box od-stack g12"><h3>{en ? 'Related' : 'Terkait'}</h3>
      {#each links as link (link[0])}
        <button class="link-row od-row" data-action="route" data-value={link[0]} disabled={busy || dirty} on:click={() => navigate(link[0])}><Icon name={link[1]} size={16} /><span class="od-fill">{link[lang+1]}</span><small>{link[0] === 'kanban' ? tasks ?? '—' : '—'}</small><Icon name="chevron-right" size={14} /></button>
      {/each}
    </section>
    <section class="panel box od-stack g12"><h3>{en ? 'Base' : 'Dasar'}</h3>

      <div class="od-row between"><span>PRD</span><strong>{approved ? 'v'+approved.version_no : '—'}</strong></div>
      <div class="od-row between"><span>{en ? 'Prototype' : 'Prototipe'}</span><strong>—</strong></div>
      <button class="btn secondary compact" disabled data-action="taskPlan"><Icon name="list-checks" /><span>{en ? 'Review plan' : 'Tinjau rencana'}</span></button>
    </section>
  </aside>
{/snippet}
<nav class="sys-breadcrumb od-cluster" aria-label={en ? 'Breadcrumb' : 'Jejak navigasi'}>
  <button type="button" class="btn text-link" data-action="route" data-value="projects" disabled={busy || dirty} on:click={() => navigate('projects')}><span>{en ? 'Projects' : 'Proyek'}</span></button>
  <Icon name="chevron-right" size={13} /><span>{project.name}</span><Icon name="chevron-right" size={13} /><span aria-current="page">{en ? 'PRD Studio' : 'Studio PRD'}</span>
</nav>
<div class="od-row between wrap studio-head g16">
  <div class="od-cluster g12"><h1 tabindex="-1">{en ? 'PRD Studio' : 'Studio PRD'}</h1>
    {#if current}
      <button class="version-chip" data-action="versionsMenu" on:click={() => tab='versions'}>v{current.version_no}<Icon name="chevron-down" size={14} /></button>
      {@render badge(!!current.approved_at && !editing)}
    {/if}
  </div>
  <div class="od-cluster g8">
    {#if discoveryId}
      <button class="btn secondary compact" data-action="prdDiscovery" disabled={busy || dirty} on:click={() => openDiscovery(discoveryId)}><Icon name="message-square" size={15} /><span>{en ? 'Discovery conversation' : 'Percakapan discovery'}</span></button>
    {/if}
    {#if current || editing}
      <button class="ib" data-action="exportDoc" aria-label={en ? 'Export Markdown' : 'Ekspor Markdown'} on:click={download}><Icon name="download" /></button>
      <button class="ib" data-action="focusStudio" aria-label={en ? 'Focus mode' : 'Mode fokus'} aria-pressed={focus} on:click={() => focus=!focus}><Icon name={focus ? 'minimize-2' : 'maximize-2'} /></button>
      <button class="ib" data-action="versionsMenu" aria-label={historyLabel} on:click={() => tab='versions'}><Icon name="history" /></button>
      {#if latest && legacy}
        <button class="btn primary" data-action="convertPrd" disabled={busy} on:click={() => confirmAction('convert')}><Icon name="copy" /><span>{convertLabel}</span></button>
      {:else if latest && editing}
        {#if dirty}
          <button class="btn primary" data-action="saveDraft" disabled={busy} on:click={() => submit('versions')}><Icon name="check" /><span>{en ? 'Save draft' : 'Simpan draf'}</span></button>
        {:else}
          <button class="btn primary" data-action="approveVersion" disabled={busy} on:click={() => confirmAction('approve')}><Icon name="check" /><span>{approveLabel}</span></button>
        {/if}
      {:else if latest}
        <button class="btn primary" data-action="beginDraft" disabled={busy} on:click={() => {editing=true;dirty=true;}}><Icon name="pencil" /><span>{en ? 'New draft' : 'Draf baru'}</span></button>
      {/if}
    {/if}
  </div>
</div>
{#if error}<div class="form-error" role="alert">{error}</div>{/if}
{#if !current && !editing}
  <section class="panel box"><div class="empty"><span class="tile-icon neutral"><Icon name="file-text" size={22} /></span>
    <h3>{en ? 'No document yet' : 'Belum ada dokumen'}</h3><p>{en ? 'Turn your project brief into an editable requirements document.' : 'Ubah ringkasan proyek menjadi dokumen persyaratan yang bisa diedit.'}</p>
    <button class="btn primary" data-action="generatePRD" disabled={busy} on:click={() => confirmAction('create')}><Icon name="plus" /><span>{createLabel}</span></button>
  </div></section>
{:else}
  <div class="studio-bar od-row between">
    <nav class="context-tabs" aria-label={en ? 'PRD views' : 'Tampilan PRD'}>
      {#each [['documents',en ? 'Documents' : 'Dokumen'],['versions',historyLabel],['approvalsTab',en ? 'Approval' : 'Persetujuan']] as [key,title] (key)}
        <button data-action="studioTab" data-value={key} aria-current={tab===key ? 'page' : undefined} on:click={() => tab=key!}><span>{title}</span></button>
      {/each}
    </nav>
    {#if editing}<span class="od-row g4 small save-label" role="status"><Icon name="check-check" size={16} /><span id="save-label">{busy ? '…' : dirty ? (en ? 'Unsaved' : 'Belum disimpan') : (en ? 'Saved' : 'Tersimpan')}</span></span>
    {:else if current}<small class="version-time">{new Date(current.created_at).toLocaleString(locale)}</small>{/if}
  </div>
  {#if tab === 'versions'}
    <section class="panel box od-stack g16"><div class="panel-head"><h2>{historyLabel}</h2></div>
      {#each versions as v (v.id)}
        <div class="version-row od-cluster g12"><span class="tile-icon" class:mint={!!v.approved_at} class:neutral={!v.approved_at}><Icon name={v.approved_at ? 'shield-check' : 'pencil'} /></span>
          <div class="od-field od-fill"><strong>v{v.version_no} · {v.schema_version===1 ? 'Legacy' : 'OpenDesign'}</strong><small>{new Date(v.created_at).toLocaleString(locale)}</small></div>
          {@render badge(!!v.approved_at)}
          <button class="btn secondary compact" disabled={busy || dirty} on:click={() => select(v)}><Icon name="eye" /><span>{en ? 'View' : 'Lihat'}</span></button>
        </div>
      {/each}
    </section>
  {:else if legacy}
    <section class="panel box od-stack g16">{#each Object.entries(fields) as [key,text] (key)}<h2>{key}</h2><p class="multiline">{text}</p>{/each}</section>
  {:else if tab === 'approvalsTab'}
    <div class="studio-pair"><section class="panel box od-stack g16"><h2>{en ? 'Approval' : 'Persetujuan'} · PRD v{current?.version_no ?? '—'}</h2>
      {@render badge(!!current?.approved_at && !editing)}
      <div class="notice mint od-row-top"><Icon name="shield-check" size={18} /><div class="od-fill">{en ? 'Approval applies to this exact saved version.' : 'Persetujuan hanya berlaku untuk versi tersimpan ini.'}</div></div>
      <div class="progress" role="progressbar" aria-label={en ? 'Sections' : 'Bagian'} aria-valuenow={count} aria-valuemin="0" aria-valuemax="11"><i class="done" style:width={count/11*100+'%'}></i></div>
      <small>{count}/11 · {en ? 'Sections' : 'Bagian'}</small>
    </section>{@render related()}</div>
  {:else}
    <div class="document-layout" class:closed>
      {#if !closed}
        <nav class="doc-tree panel" aria-label={en ? 'Sections' : 'Bagian'}>
          <div class="tree-heading od-row between">{en ? 'Sections' : 'Bagian'}<span class="count neutral">11</span></div>
          {#each sections as section,i (section[0])}
            {#if i===7}<div class="menu-label">{en ? 'Supporting sections' : 'Bagian pendukung'}</div>{/if}
            <button class="menu-item" class:chosen={index===i} data-action="docSection" data-value={i} aria-current={index===i ? 'page' : undefined} on:click={() => index=i}>
              <span class="num index">{String(i+1).padStart(2,'0')}</span><span class="od-fill">{section[lang]}</span>
            </button>
          {/each}
        </nav>
      {/if}
      <section class="panel document-main">
        <div class="doc-toolbar od-cluster between">
          <div class="od-row"><button class="ib compact" data-action="treeToggle" aria-label={en ? 'Show sections' : 'Tampilkan bagian'} aria-expanded={!closed} on:click={() => closed=!closed}><Icon name="panel-left" /></button><small>{en ? 'Product requirements' : 'Persyaratan produk'}</small></div>
          {#if editing}
            <div class="segments icons-only" role="group" aria-label={en ? 'View' : 'Tampilan'}>
              {#each [['write','pencil','Write','Tulis'],['split','panel-left','Split','Pisah'],['preview','eye','Preview','Pratinjau']] as choice (choice[0])}
                <button data-action="docMode" data-value={choice[0]} aria-label={choice[lang+1]} title={choice[lang+1]} aria-pressed={mode===choice[0]} on:click={() => mode=choice[0]!}><Icon name={choice[1]!} /></button>
              {/each}
            </div>
          {:else}<span class="pill neutral"><Icon name="lock" size={14} />{en ? 'Read only' : 'Hanya baca'}</span>{/if}
        </div>
        <div class="doc-inner">
          <div class="od-row between wrap g12"><h2>{active[lang]}</h2>
            {#if editing}<button class="btn secondary compact" data-action="reviseDoc" disabled><Icon name="wand-sparkles" /><span>{en ? 'Suggest revision' : 'Usulkan revisi'}</span></button>{/if}
          </div>
          <div class={'editor-area '+view}>
            {#if view!=='preview'}
              <div class="od-stack g8">
                <div class="od-cluster g4 format-bar">
                  {#each [['heading','## ','','Heading','Judul'],['bold','**','**','Bold','Tebal'],['bullet','- ','','List','Daftar'],['codeBlock','```\n','\n```','Code','Kode']] as choice,i (choice[0])}
                    <button class="ib compact" disabled={busy} data-action="insertMd" data-value={choice[0]} aria-label={choice[lang+2]} title={choice[lang+2]} on:click={() => insert(choice[1]!,choice[2]!)}>
                      {#if i===0}H₂{:else if i===1}<b>B</b>{:else}<Icon name={i===2 ? 'list' : 'code-xml'} />{/if}
                    </button>
                  {/each}
                </div>
                <textarea id="md-source" spellcheck="false" aria-label={active[lang]} disabled={busy} bind:this={editor} value={fields[active[0]] ?? ''} on:input={event => {fields[active[0]]=event.currentTarget.value;dirty=true;}}></textarea>
              </div>
            {/if}
            {#if view!=='write'}
              {#if discoveryId && !fields[active[0]]?.trim()}<p class="muted" data-section-unspecified>{en ? 'Not specified during discovery. Further planning is required.' : 'Belum ditentukan saat discovery. Perlu perencanaan lanjutan.'}</p>
              {:else}<PrdMarkdown source={fields[active[0]] ?? ''} {en} />{/if}
            {/if}
          </div>
        </div>
        <div class="doc-bottom od-row between">
          <button class="ib" data-action="docSection" data-value={index-1} aria-label={en ? 'Previous section' : 'Bagian sebelumnya'} disabled={!index} on:click={() => index--}><Icon name="arrow-left" size={18} /></button>
          <span class="small num">{index+1} / 11</span>
          {#if index<10}<button class="text-link" data-action="docSection" data-value={index+1} on:click={() => index++}>{sections[index+1]?.[lang]}<Icon name="arrow-right" size={16} /></button>
          {:else}<button class="btn text-link" data-action="studioTab" data-value="approvalsTab" on:click={() => tab='approvalsTab'}><Icon name="check" /><span>{en ? 'Approval' : 'Persetujuan'}</span></button>{/if}
        </div>
      </section>
      {@render related()}
    </div>
    {#if current && Object.keys(current.preserved).length}
      <details><summary>{en ? 'Preserved legacy content' : 'Konten lama yang dipertahankan'}</summary>
        {#each Object.entries(current.preserved) as [key,text] (key)}<h3>{key}</h3><p class="multiline">{text}</p>{/each}
      </details>
    {/if}
  {/if}
{/if}
<dialog bind:this={dialog} class:wide={operation==='create'} aria-labelledby="prd-action">
  <div class="dialog-head"><h2 id="prd-action">{actionLabel}</h2><DialogClose {en} /></div>
  <div class="dialog-body"><div class="od-stack g16">
    <h3>{project.name}{current ? ' · PRD v'+current.version_no : ''}</h3>
    {#if operation==='create'}
      <div class="od-field field"><label for="field-goal">{en ? 'Goal' : 'Tujuan'} <span class="required">*</span></label><textarea id="field-goal" name="goal" rows="2" required bind:value={goal}></textarea></div>
      <div class="od-field field"><label for="field-constraints">{en ? 'Constraints' : 'Batasan'}</label><textarea id="field-constraints" name="constraints" rows="2" bind:value={constraints}></textarea></div>
      <div class="notice neutral od-row-top"><Icon name="info" size={18} /><div class="od-fill">{en ? 'Create a local draft for manual editing.' : 'Buat draf lokal untuk diedit secara manual.'}</div></div>
    {:else if operation==='convert'}
      <p>{en ? 'Create a new OpenDesign draft? The original version and its approval stay intact. Unmapped sections are preserved separately. The new draft needs fresh approval.' : 'Buat draf OpenDesign baru? Versi dan persetujuan lama tetap utuh. Bagian tanpa padanan disimpan terpisah. Draf baru memerlukan persetujuan baru.'}</p>
    {:else}<p>{en ? 'Approve this saved version?' : 'Setujui versi tersimpan ini?'}</p>{/if}
  </div></div>
  <div class="dialog-foot"><button class="btn secondary" on:click={() => dialog.close()}><span>{en ? 'Cancel' : 'Batal'}</span></button><button class="btn primary" disabled={busy || (operation==='create' && !goal.trim())} on:click={confirm}><Icon name={operation==='create' ? 'file-text' : 'check'} /><span>{actionLabel}</span></button></div>
</dialog>
