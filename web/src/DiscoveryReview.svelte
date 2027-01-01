<script lang="ts">
  // Final review, confirmation and recovery for Crew-assisted Project creation (#226 Slice C). The preview is the
  // server's own plan of what will be written; the owner confirms its digest. Every state shown is a stored state.
  import { onMount, tick } from 'svelte';
  import Icon from './Icon.svelte';
  import PrdMarkdown from './PrdMarkdown.svelte';
  import Combobox from './Combobox.svelte';
  import { listIntegrations, type Integration } from './lib/api/auth';
  import {
    decisionLabel, discoveryProblem, sectionLabel, normalizeBrief, briefSectionText, BRIEF_SECTIONS,
    type DiscoverySessionView, type ProjectBriefView,
  } from './lib/api/discovery';
  import {
    getProvisioning, previewProvisioning, provision, provisioningMessage, repositoryStep, slugFrom,
    type Provisioning, type ProvisioningConfig, type ProvisioningPreview, type RepositoryStep,
  } from './lib/api/provisioning';

  export let locale: 'en' | 'id';
  export let sessionId: string;
  export let session: DiscoverySessionView;
  export let brief: ProjectBriefView | null;
  export let back: () => void;
  export let refresh: () => void;
  export let openProject: (projectId: string) => Promise<void>;

  const SECTIONS: [string, string, string][] = [
    ['overview', 'Overview', 'Ringkasan'], ['requirements', 'Requirements', 'Persyaratan'],
    ['core_features', 'Core features', 'Fitur utama'], ['user_flow', 'User flow', 'Alur pengguna'],
    ['architecture', 'Architecture', 'Arsitektur'], ['database_schema', 'Database schema', 'Skema basis data'],
    ['tech_stack', 'Tech stack', 'Teknologi'], ['acceptance_criteria', 'Acceptance criteria', 'Kriteria penerimaan'],
    ['security_requirements', 'Security requirements', 'Persyaratan keamanan'],
    ['performance_budget', 'Performance budget', 'Batas performa'], ['testing_strategy', 'Testing strategy', 'Strategi pengujian'],
  ];
  const DECISIONS = ['confirmed', 'recommended', 'unresolved'] as const;

  $: en = locale === 'en';
  $: current = brief?.current ?? null;

  let loading = true;
  let record: Provisioning | null = null;
  let preview: ProvisioningPreview | null = null;
  let integrations: Integration[] = [];
  let integrationsError = false;
  let busy: '' | 'review' | 'create' | 'repository' | 'open' = '';
  let error = '';
  let confirmed = false;
  let authorized = false;
  let adoptName = '';

  let name = '';
  let slug = '';
  let slugEdited = false;
  let description = '';
  let outputLocale: 'en' | 'id' = locale;
  let repoAction: 'none' | 'existing' | 'new' = 'none';
  let integrationId = '';
  let fullName = '';
  let isPrivate = true;
  let heading: HTMLHeadingElement;

  $: if (!slugEdited) slug = slugFrom(name);
  // A confirmation belongs to one exact brief revision and configuration: any change withdraws it.
  $: fingerprint = JSON.stringify([current?.revision, name, slug, description, outputLocale, repoAction, integrationId, fullName, isPrivate]);
  let reviewed = '';
  $: if (preview && reviewed !== fingerprint) {
    preview = null;
    confirmed = false;
    authorized = false;
  }
  $: integrationName = integrations.find(i => i.id === integrationId)?.name ?? '';
  $: canReview = !!current && !!name.trim() && !!slug && (repoAction === 'none' || (!!integrationId && fullName.trim().includes('/')));
  $: canCreate = !!preview && confirmed && (repoAction !== 'new' || authorized) && !busy;

  onMount(async () => {
    const doc = current?.brief;
    name = doc?.overview?.name ?? '';
    description = doc?.overview?.description ?? '';
    const intent = session.session.repository_intent as { kind?: string; name?: string };
    if (intent.kind === 'existing' || intent.kind === 'new') {
      repoAction = intent.kind;
      fullName = intent.name ?? '';
    }
    try {
      record = (await getProvisioning(sessionId)).provisioning;
    } catch (e) {
      error = discoveryProblem(e).code;
    }
    loading = false;
    try {
      integrations = (await listIntegrations()).items.filter(i => i.kind === 'github' && i.enabled);
    } catch {
      integrationsError = true;
    }
    await tick();
    heading?.focus();
  });

  function config(): ProvisioningConfig {
    return {
      brief_revision: current!.revision,
      name: name.trim(),
      slug,
      description: description.trim(),
      output_locale: outputLocale,
      repository: repoAction === 'none'
        ? { action: 'none' }
        : repoAction === 'existing'
          ? { action: 'existing', integration_id: integrationId, full_name: fullName.trim() }
          : { action: 'new', integration_id: integrationId, full_name: fullName.trim(), private: isPrivate },
    };
  }
  async function review() {
    if (busy || !canReview) return;
    busy = 'review';
    error = '';
    const wanted = fingerprint;
    try {
      const result = await previewProvisioning(sessionId, config());
      if (wanted === fingerprint) {
        reviewed = wanted;
        preview = result;
        await tick();
        document.getElementById('dod-review-plan')?.focus();
      }
    } catch (e) {
      error = discoveryProblem(e).code;
      if (error === 'BRIEF_REVISION_CONFLICT') refresh();
    } finally {
      busy = '';
    }
  }
  async function create() {
    if (!canCreate || !preview) return;
    busy = 'create';
    error = '';
    try {
      record = (await provision(sessionId, config(), preview.plan_digest, authorized)).provisioning;
    } catch (e) {
      error = discoveryProblem(e).code;
      // The answer may have been lost after the Project was saved: ask before offering another attempt.
      try {
        record = (await getProvisioning(sessionId)).provisioning;
      } catch { /* still unreachable; the error stays visible */ }
      if (!record && (error === 'BRIEF_REVISION_CONFLICT' || error === 'REVIEW_STALE')) {
        preview = null;
        confirmed = false;
        authorized = false;
        refresh();
      }
    }
    if (!record) {
      busy = '';
      return;
    }
    refresh();
    if (record.repo_state === 'pending') await step('run');
    busy = '';
    if (record.status === 'completed') await open();
    else {
      await tick();
      heading?.focus();
    }
  }
  async function step(kind: RepositoryStep, target?: string) {
    const outer = busy;
    busy = 'repository';
    error = '';
    try {
      record = (await repositoryStep(sessionId, kind, target)).provisioning;
    } catch (e) {
      error = discoveryProblem(e).code;
      try {
        record = (await getProvisioning(sessionId)).provisioning;
      } catch { /* keep the last stored state on screen */ }
    }
    busy = outer === 'create' ? 'create' : '';
  }
  async function open() {
    if (!record) return;
    busy = 'open';
    error = '';
    try {
      await openProject(record.project_id);
    } catch (e) {
      error = discoveryProblem(e).code;
      busy = '';
    }
  }

  function statusLabel(status: string): string {
    const labels: Record<string, [string, string]> = {
      completed: ['Completed', 'Selesai'],
      repository_pending: ['Project created; repository not configured yet', 'Proyek dibuat; repositori belum dikonfigurasi'],
      configuring_repository: ['Configuring repository', 'Mengonfigurasi repositori'],
      failed: ['Repository step failed', 'Langkah repositori gagal'],
      interrupted: ['Repository step interrupted', 'Langkah repositori terputus'],
      owner_review_required: ['Owner review required', 'Perlu tinjauan pemilik'],
    };
    return labels[status]?.[en ? 0 : 1] ?? status;
  }
  function originLabel(key: string): string {
    const origins = preview?.provenance[key] ?? [];
    const names = new Set(origins.map(o => o.origin === 'owner'
      ? (en ? 'Owner-written' : 'Ditulis pemilik')
      : o.origin === 'crew_accepted'
        ? (en ? 'Crew proposal you accepted' : 'Proposal Crew yang Anda terima')
        : o.source === 'template' ? (en ? 'Reused from Template' : 'Dipakai ulang dari Templat') : (en ? 'Reused from Project' : 'Dipakai ulang dari Proyek')));
    return [...names].join(' · ');
  }
  function skipLabel(reason: string): string {
    if (reason === 'BRIEF_TAKES_PRECEDENCE') return en ? 'not imported: your brief already covers it' : 'tidak diimpor: brief Anda sudah mencakupnya';
    if (reason === 'SOURCE_CONTENT_WITHHELD_SECRET') return en ? 'withheld: looks like a credential' : 'ditahan: tampak seperti kredensial';
    return en ? 'shortened' : 'dipersingkat';
  }
  const sectionName = (key: string) => SECTIONS.find(s => s[0] === key)?.[en ? 1 : 2] ?? key;
  $: reviewedBrief = preview ? normalizeBrief(preview.brief) : null;
  $: empty = preview ? SECTIONS.filter(([key]) => !preview!.sections[key]) : [];
</script>

<div class="dod-scroll" data-discovery-review>
  <div class="dod-wrap">
    <div class="dod-intro">
      <h3 tabindex="-1" bind:this={heading}>{record ? (en ? 'Project created' : 'Proyek dibuat') : (en ? 'Review and create Project' : 'Tinjau dan buat Proyek')}</h3>
      <p>{record
        ? (en ? 'The discovery conversation and every brief revision stay with this draft, read only.' : 'Percakapan discovery dan setiap revisi brief tetap ada pada draf ini, hanya baca.')
        : (en ? 'Nothing is created until you confirm. No Crew turn or model request is needed.' : 'Belum ada yang dibuat sampai Anda mengonfirmasi. Tidak perlu giliran Crew atau permintaan model.')}</p>
    </div>

    {#if error}
      <div class="dod-banner tone-danger" role="alert" data-review-error={error}>
        <Icon name="circle-alert" size={17} /><div><span>{provisioningMessage(error, en)} <code class="dod-code">{error}</code></span></div>
      </div>
    {/if}

    {#if loading}
      <p class="dod-loading" role="status"><Icon name="loader-circle" size={17} tone="dod-spin" /><span>{en ? 'Reading stored state…' : 'Membaca keadaan tersimpan…'}</span></p>
    {:else if record}
      <section class="dod-card" data-provisioning-status={record.status}>
        <div class="dod-card-head">
          <h3>{statusLabel(record.status)}</h3>
          <span class={'pill ' + (record.status === 'completed' ? 'success' : record.status === 'failed' ? 'danger' : 'warning')}>{record.repo_state === 'skipped' ? (en ? 'Local only' : 'Lokal saja') : record.repo_state === 'linked' ? (en ? 'Repository linked' : 'Repositori tertaut') : record.repo_state === 'none' ? (en ? 'No repository' : 'Tanpa repositori') : statusLabel(record.status)}</span>
        </div>
        <ul class="dod-hint">
          <li>{en ? 'Project and PRD Studio sections saved.' : 'Proyek dan bagian PRD Studio tersimpan.'}</li>
          {#if record.repo_state === 'linked'}
            <li>{en ? 'Linked' : 'Tertaut'}: <code class="dod-code">{record.repo_full_name}</code>. {en ? 'Branch protection is not verified; nothing was pushed.' : 'Proteksi branch belum diverifikasi; tidak ada yang di-push.'}</li>
          {:else if record.repo_state !== 'none'}
            <li>{en ? 'Repository' : 'Repositori'}: <code class="dod-code">{record.repo_full_name}</code> — {en ? 'not linked' : 'belum tertaut'}</li>
          {/if}
        </ul>
        {#if record.repo_error}
          <p class="dod-error" data-repository-error={record.repo_error}>{provisioningMessage(record.repo_error, en)} <code class="dod-code">{record.repo_error}</code></p>
        {/if}
        {#if busy === 'repository'}
          <p class="dod-working" role="status"><Icon name="loader-circle" size={16} tone="dod-spin" />{en ? 'Configuring repository…' : 'Mengonfigurasi repositori…'}</p>
        {/if}
        {#if ['pending', 'failed', 'unknown', 'review'].includes(record.repo_state)}
          {#if record.repo_state !== 'pending'}
            <div class="dod-field">
              <label for="dod-adopt">{en ? 'Link an existing repository instead (owner/name)' : 'Tautkan repositori yang sudah ada (owner/name)'}</label>
              <input id="dod-adopt" type="text" maxlength="140" autocomplete="off" spellcheck="false" placeholder={record.repo_full_name ?? ''} bind:value={adoptName} />
            </div>
          {/if}
          <div class="dod-actions">
            {#if record.repo_state === 'pending' || record.repo_state === 'failed' || (record.repo_state === 'unknown' && record.repo_action === 'existing')}
              <button type="button" class="btn primary compact" data-action="dodRepoRun" disabled={!!busy} on:click={() => step('run')}><Icon name="rotate-ccw" size={15} /><span>{record.repo_state === 'pending' ? (en ? 'Configure repository' : 'Konfigurasikan repositori') : (en ? 'Retry' : 'Coba lagi')}</span></button>
            {/if}
            {#if record.repo_state === 'unknown' || record.repo_state === 'review'}
              <button type="button" class="btn secondary compact" data-action="dodRepoReconcile" disabled={!!busy} on:click={() => step('reconcile')}><Icon name="eye" size={15} /><span>{en ? 'Check GitHub' : 'Periksa GitHub'}</span></button>
            {/if}
            {#if record.repo_state !== 'pending'}
              <button type="button" class="btn secondary compact" data-action="dodRepoAdopt" disabled={!!busy} on:click={() => step('adopt', adoptName.trim() || record!.repo_full_name || '')}><Icon name="git-branch" size={15} /><span>{en ? 'Link existing repository' : 'Tautkan repositori yang ada'}</span></button>
            {/if}
            <button type="button" class="btn secondary compact" data-action="dodRepoSkip" disabled={!!busy} on:click={() => step('skip')}><span>{en ? 'Keep Project local' : 'Biarkan Proyek lokal'}</span></button>
          </div>
        {/if}
      </section>
      <div class="dod-actions dod-actions-end">
        <button type="button" class="btn secondary" data-action="dodReviewBack" on:click={back}><Icon name="message-square" size={15} /><span>{en ? 'Discovery conversation' : 'Percakapan discovery'}</span></button>
        <button type="button" class="btn primary" data-action="dodOpenProject" disabled={!!busy} aria-busy={busy === 'open'} on:click={open}><Icon name="arrow-right" size={16} /><span>{en ? 'Open in PRD Studio' : 'Buka di Studio PRD'}</span></button>
      </div>
    {:else if !current}
      <p class="dod-hint">{en ? 'Save a Project Brief first.' : 'Simpan Project Brief terlebih dahulu.'}</p>
      <div class="dod-actions"><button type="button" class="btn secondary" data-action="dodReviewBack" on:click={back}>{en ? 'Back to draft' : 'Kembali ke draf'}</button></div>
    {:else}
      <section class="dod-card" aria-labelledby="dod-config-title">
        <div class="dod-card-head"><h3 id="dod-config-title">{en ? 'Project configuration' : 'Konfigurasi Proyek'}</h3><span class="pill neutral">{en ? 'Brief' : 'Brief'} v{current.revision}</span></div>
        <div class="dod-grid2">
          <div class="dod-field"><label for="dod-name">{en ? 'Project name' : 'Nama proyek'}</label><input id="dod-name" type="text" maxlength="80" disabled={!!busy} bind:value={name} /></div>
          <div class="dod-field"><label for="dod-slug">{en ? 'Local project slug' : 'Slug proyek lokal'}</label><input id="dod-slug" type="text" maxlength="64" autocomplete="off" spellcheck="false" disabled={!!busy} value={slug} on:input={e => { slugEdited = true; slug = e.currentTarget.value; }} /></div>
        </div>
        <div class="dod-field"><label for="dod-description">{en ? 'Description' : 'Deskripsi'}</label><textarea id="dod-description" rows="3" maxlength="2000" disabled={!!busy} bind:value={description}></textarea></div>
        <fieldset class="dod-section">
          <legend>{en ? 'Project language' : 'Bahasa proyek'}</legend>
          <div class="dod-row">
            <label class="dod-check"><input type="radio" name="dod-output" value="en" checked={outputLocale === 'en'} disabled={!!busy} on:change={() => outputLocale = 'en'} /><span>English</span></label>
            <label class="dod-check"><input type="radio" name="dod-output" value="id" checked={outputLocale === 'id'} disabled={!!busy} on:change={() => outputLocale = 'id'} /><span>Bahasa Indonesia</span></label>
          </div>
        </fieldset>
        <fieldset class="dod-section">
          <legend>{en ? 'Repository' : 'Repositori'}</legend>
          <div class="dod-row">
            {#each [['none', 'No repository', 'Tanpa repositori'], ['existing', 'Existing repository', 'Repositori yang ada'], ['new', 'New repository', 'Repositori baru']] as [key, labelEn, labelId] (key)}
              <label class="dod-check"><input type="radio" name="dod-review-repo" value={key} checked={repoAction === key} disabled={!!busy} on:change={() => repoAction = key as typeof repoAction} /><span>{en ? labelEn : labelId}</span></label>
            {/each}
          </div>
          {#if repoAction !== 'none'}
            {#if integrationsError || !integrations.length}
              <p class="dod-error">{integrationsError ? (en ? 'Integrations could not be loaded.' : 'Integrasi tidak dapat dimuat.') : (en ? 'No enabled GitHub integration. Add one in Integrations, or choose No repository.' : 'Tidak ada integrasi GitHub yang aktif. Tambahkan di Integrasi, atau pilih Tanpa repositori.')}</p>
            {/if}
            <div class="dod-field">
              <label for="dod-integration">{en ? 'GitHub integration' : 'Integrasi GitHub'}</label>
              <Combobox id="dod-integration" label={en ? 'GitHub integration' : 'Integrasi GitHub'} options={integrations.map(i => ({ value: i.id, label: i.name, glyph: 'git-branch' }))} value={integrationId}
                placeholder={en ? 'Select an integration' : 'Pilih integrasi'} emptyText={en ? 'No GitHub integration' : 'Tidak ada integrasi GitHub'} clearable={false} disabled={!!busy} {en}
                on:change={e => integrationId = e.detail} />
            </div>
            <div class="dod-field"><label for="dod-full-name">{en ? 'Repository (owner/name)' : 'Repositori (owner/name)'}</label><input id="dod-full-name" type="text" maxlength="140" autocomplete="off" spellcheck="false" placeholder="owner/name" disabled={!!busy} bind:value={fullName} /></div>
            {#if repoAction === 'new'}
              <label class="dod-check"><input type="checkbox" disabled={!!busy} bind:checked={isPrivate} /><span>{en ? 'Private repository' : 'Repositori privat'}</span></label>
            {/if}
          {/if}
        </fieldset>
        <div class="dod-actions dod-actions-end">
          <button type="button" class="btn secondary" data-action="dodReviewBack" disabled={!!busy} on:click={back}><Icon name="pencil" size={15} /><span>{en ? 'Edit brief or draft' : 'Sunting brief atau draf'}</span></button>
          <button type="button" class={'btn ' + (preview ? 'secondary' : 'primary')} data-action="dodReview" disabled={!canReview || !!busy} aria-busy={busy === 'review'} on:click={review}><Icon name="list-checks" size={16} /><span>{busy === 'review' ? (en ? 'Preparing review…' : 'Menyiapkan tinjauan…') : (en ? 'Review what will be created' : 'Tinjau yang akan dibuat')}</span></button>
        </div>
      </section>

      {#if preview && reviewedBrief}
        <section class="dod-card" aria-labelledby="dod-review-plan" data-review-plan={preview.brief_revision}>
          <div class="dod-card-head"><h3 id="dod-review-plan" tabindex="-1">{en ? 'Approved brief' : 'Brief yang disetujui'} · v{preview.brief_revision}</h3></div>
          <dl class="dod-facts">
            <dt>{en ? 'Crew Member' : 'Crew Member'}</dt><dd data-review-crew>{preview.crew.name}</dd>
            <dt>{en ? 'Selected Skills' : 'Skill dipilih'}</dt><dd>{preview.skills.map(s => s.name).join(', ') || (en ? 'None' : 'Tidak ada')}</dd>
            <dt>{en ? 'Starting point' : 'Titik awal'}</dt><dd>{preview.starting_point.kind === 'blank' ? (en ? 'Blank' : 'Kosong') : `${preview.starting_point.kind === 'template' ? 'Template' : (en ? 'Project' : 'Proyek')}: ${preview.starting_point.name}`}</dd>
          </dl>
          <p class="dod-hint">{en ? 'Crew membership is not a Project feature yet: the Crew Member and Skills are recorded with the Project. Nothing is granted, scheduled or made autonomous.' : 'Keanggotaan Crew belum menjadi fitur Proyek: Crew Member dan Skill dicatat bersama Proyek. Tidak ada izin, jadwal, atau otonomi yang diberikan.'}</p>
          {#each DECISIONS as status (status)}
            {@const items = reviewedBrief.decisions.filter(d => d.status === status)}
            {#if items.length}
              <div class="dod-stack-tight" data-review-decisions={status}>
                <strong>{decisionLabel(status, en)}</strong>
                <ul class="dod-hint">{#each items as d, i (i)}<li>{d.text}</li>{/each}</ul>
              </div>
            {/if}
          {/each}
          {#each BRIEF_SECTIONS.filter(k => k !== 'decisions') as key (key)}
            {@const text = briefSectionText(reviewedBrief, key, en)}
            {#if text.trim()}
              <details class="dod-details" data-review-brief={key}>
                <summary>{sectionLabel(key, en)}<span class="pill neutral">{preview.owner_sections.includes(key) ? (en ? 'Owner-written' : 'Ditulis pemilik') : (en ? 'Crew proposal you accepted' : 'Proposal Crew yang Anda terima')}</span></summary>
                <!-- svelte-ignore a11y_no_noninteractive_tabindex (a scrollable region must be keyboard reachable) -->
                <div class="dod-details-body"><div class="dod-preview" tabindex="0" role="region" aria-label={sectionLabel(key, en)}>{text}</div></div>
              </details>
            {/if}
          {/each}
        </section>

        <section class="dod-card" aria-labelledby="dod-prd-plan">
          <div class="dod-card-head"><h3 id="dod-prd-plan">{en ? 'PRD Studio content' : 'Isi Studio PRD'}</h3><span class="pill neutral">{SECTIONS.length - empty.length}/{SECTIONS.length}</span></div>
          {#each SECTIONS.filter(([key]) => preview!.sections[key]) as [key, labelEn, labelId] (key)}
            <details class="dod-details" data-review-prd={key}>
              <summary>{en ? labelEn : labelId}<span class="pill neutral">{originLabel(key)}</span></summary>
              <div class="dod-details-body"><PrdMarkdown outputId={'dod-prd-' + key} source={preview.sections[key] ?? ''} {en} /></div>
            </details>
          {/each}
          {#if empty.length}
            <p class="dod-hint" data-review-empty>{en ? 'Left empty for further planning' : 'Dibiarkan kosong untuk perencanaan lanjutan'}: {empty.map(s => s[en ? 1 : 2]).join(', ')}.</p>
          {/if}
          {#if preview.skipped.length}
            <ul class="dod-hint" data-review-skipped>{#each preview.skipped as s, i (i)}<li>{sectionName(s.section)}: {skipLabel(s.reason)}</li>{/each}</ul>
          {/if}
        </section>

        <section class="dod-card" aria-labelledby="dod-confirm-title">
          <div class="dod-card-head"><h3 id="dod-confirm-title">{en ? 'Confirm' : 'Konfirmasi'}</h3></div>
          <div class="dod-stack-tight" data-review-operations>
            <p class="dod-hint">{en ? 'Creates the local Project' : 'Membuat Proyek lokal'} <code class="dod-code">{slug}</code> {en ? 'and its PRD draft.' : 'beserta draf PRD-nya.'}</p>
            {#if repoAction === 'existing'}
              <p class="dod-hint">{en ? 'Then reads' : 'Lalu membaca'} <code class="dod-code">{fullName.trim()}</code> {en ? 'through' : 'melalui'} “{integrationName}” {en ? 'and links it. Nothing is written to GitHub.' : 'dan menautkannya. Tidak ada yang ditulis ke GitHub.'}</p>
            {:else if repoAction === 'new'}
              <p class="dod-hint">{en ? 'Then creates one empty repository on GitHub:' : 'Lalu membuat satu repositori kosong di GitHub:'} <code class="dod-code">{fullName.trim()}</code>, {isPrivate ? (en ? 'private' : 'privat') : (en ? 'public' : 'publik')}, {en ? 'through' : 'melalui'} “{integrationName}”. {en ? 'No commit, branch, issue or protection rule is created.' : 'Tidak ada commit, branch, issue, atau aturan proteksi yang dibuat.'}</p>
              <label class="dod-check"><input type="checkbox" data-authorize disabled={!!busy} bind:checked={authorized} /><span>{en ? 'I authorize creating this repository on GitHub.' : 'Saya mengotorisasi pembuatan repositori ini di GitHub.'}</span></label>
            {/if}
            <label class="dod-check"><input type="checkbox" data-confirm disabled={!!busy} bind:checked={confirmed} /><span>{en ? `I confirm brief revision v${preview.brief_revision} and this configuration.` : `Saya mengonfirmasi revisi brief v${preview.brief_revision} dan konfigurasi ini.`}</span></label>
          </div>
          {#if busy === 'create' || busy === 'repository'}
            <p class="dod-working" role="status" data-creating><Icon name="loader-circle" size={16} tone="dod-spin" />{busy === 'create' ? (en ? 'Creating Project and initializing PRD Studio…' : 'Membuat Proyek dan menyiapkan Studio PRD…') : (en ? 'Configuring repository…' : 'Mengonfigurasi repositori…')}</p>
          {/if}
          <div class="dod-actions dod-actions-end">
            <button type="button" class="btn primary" data-action="dodCreateProject" disabled={!canCreate} aria-busy={busy === 'create'} on:click={create}><Icon name="check" size={16} /><span>{en ? 'Create Project' : 'Buat Proyek'}</span></button>
          </div>
        </section>
      {/if}
    {/if}
  </div>
</div>
