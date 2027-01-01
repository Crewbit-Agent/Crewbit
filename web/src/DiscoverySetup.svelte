<script lang="ts">
  // New Discovery draft (#226 Slice B): actual configured Crew, eligibility, authorized Skills, starting point,
  // repository intent and budget defaults. Never preselects a Crew Member or a Skill; nothing is inferred on open.
  import Icon from './Icon.svelte';
  import CrewAvatar from './CrewAvatar.svelte';
  import Combobox from './Combobox.svelte';
  import type { Choice } from './lib/choices';
  import type { Project, TemplateItem } from './lib/api/auth';
  import { readinessLabel, readinessTone, reasonText } from './lib/api/crew';
  import {
    crewSkills, crewReadinessState, discoveryMessage, integrationKind, integrationName, planningBoundary,
    relevantSkillNames, repoNameValid, DEFAULT_MAX_REQUESTS, DEFAULT_MAX_TOKENS, DEFAULT_MAX_TURNS,
    type DiscoveryCrew, type SetupDraft,
  } from './lib/api/discovery';

  export let locale: 'en' | 'id';
  export let crew: DiscoveryCrew[] = [];
  export let crewLoading = false;
  export let crewError = '';
  export let templates: TemplateItem[] = [];
  export let templatesLoading = false;
  export let templatesError = '';
  export let projects: Project[] = [];
  export let initial: SetupDraft;
  export let change: (draft: SetupDraft) => void;
  export let creating = false;
  export let error = '';
  export let retryCrew: () => void;
  export let retryTemplates: () => void;
  export let openCrew: () => void;
  export let openIntegrations: () => void;
  export let manual: () => void;
  export let submit: () => void;

  $: en = locale === 'en';
  let s: SetupDraft = { ...initial, skillIds: [...initial.skillIds] };
  let query = '';

  function update(patch: Partial<SetupDraft>) {
    s = { ...s, ...patch };
    change(s);
  }
  $: selectedCrew = crew.find(c => c.id === s.crewId);
  $: selectedSkills = selectedCrew ? crewSkills(selectedCrew).filter(k => k.enabled) : [];
  function rank(c: DiscoveryCrew): number { return c.recommended ? 0 : c.eligible ? 1 : 2; }
  $: sortedCrew = [...crew].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name, locale));
  $: filteredCrew = sortedCrew.filter(c => {
    const q = query.trim().toLowerCase();
    if (!q) return true;
    return [c.name, c.role, c.description, c.model ?? '', integrationKind(c.engine), integrationKind(c.brain),
      ...relevantSkillNames(c), ...crewSkills(c).filter(k => k.enabled).map(k => k.name)].join(' ').toLowerCase().includes(q);
  });
  $: templateOptions = templates.map<Choice>(t => ({
    value: t.id, label: t.title, detail: `${en ? 'v' : 'v'}${t.version_no}${t.category ? ' · ' + t.category : ''}`, glyph: 'file-text',
  }));
  $: activeProjects = projects.filter(p => !p.archived_at && p.status !== 'archived');
  $: projectOptions = activeProjects.map<Choice>(p => ({
    value: p.id, label: p.name, detail: p.description ? p.description.slice(0, 90) : p.slug, glyph: 'boxes',
  }));
  $: repoInvalid = s.repoKind !== 'none' && !repoNameValid(s.repoName);
  $: startMissing = (s.startingKind === 'template' && (templatesLoading || !templates.some(t => t.id === s.templateId)))
    || (s.startingKind === 'project' && !activeProjects.some(p => p.id === s.projectId));
  $: selectedEligible = !!selectedCrew && selectedCrew.eligible;
  $: canCreate = selectedEligible && !startMissing && !repoInvalid && !creating && !crewLoading && !templatesLoading;

  function reasonLabel(code: string | null | undefined): string {
    if (!code) return '';
    const r = reasonText(code, en);
    if (r !== code) return r;
    return discoveryMessage(code, en);
  }
  function boundaryNote(c: DiscoveryCrew): string {
    const pb = planningBoundary(c);
    if (!integrationKind(c.engine)) {
      return en
        ? 'The planning boundary is checked once an Engine is assigned.'
        : 'Batas perencanaan diperiksa setelah Engine ditetapkan.';
    }
    if (pb.static_blocked_by) {
      return en
        ? `This Engine is not supported for Discovery (${pb.static_blocked_by}). Only an Engine with a verified planning-only boundary can run discovery.`
        : `Engine ini tidak didukung untuk Discovery (${pb.static_blocked_by}). Hanya Engine dengan batas khusus perencanaan terverifikasi yang dapat menjalankan discovery.`;
    }
    if (!pb.enforced) {
      return en
        ? 'This host does not enforce the OS-level planning boundary for this Engine, so Discovery fails closed and cannot start a turn.'
        : 'Host ini tidak menegakkan batas perencanaan tingkat OS untuk Engine ini, jadi Discovery gagal tertutup dan tidak dapat memulai giliran.';
    }
    return en ? 'OS-level planning boundary verified on this host.' : 'Batas perencanaan tingkat OS terverifikasi di host ini.';
  }
  function selectCrew(c: DiscoveryCrew) {
    if (!c.eligible) return;
    const allowed = new Set(crewSkills(c).filter(k => k.enabled).map(k => k.id));
    update({ crewId: c.id, skillIds: s.skillIds.filter(id => allowed.has(id)) });
  }
  function toggleSkill(id: string, checked: boolean) {
    const next = checked ? (s.skillIds.includes(id) ? s.skillIds : [...s.skillIds, id]) : s.skillIds.filter(x => x !== id);
    update({ skillIds: next.slice(0, 10) });
  }
  function startKind(kind: SetupDraft['startingKind']) {
    if (kind === 'template' && (templatesLoading || !templates.length)) return;
    if (kind === 'project' && !activeProjects.length) return;
    update({ startingKind: kind });
  }
</script>

<div class="dod-scroll">
  <div class="dod-wrap" data-discovery-setup>
    <div class="dod-intro">
      <h3>{en ? 'Start a discovery draft' : 'Mulai draf discovery'}</h3>
      <p>{en
        ? 'Pick an available Crew Member and what to start from. Nothing is sent to a model until you write the first message after creating the draft.'
        : 'Pilih Crew Member yang tersedia dan titik awalnya. Tidak ada yang dikirim ke model sampai Anda menulis pesan pertama setelah draf dibuat.'}</p>
    </div>

    {#if error}
      <p class="dod-error" role="alert" data-setup-error>{discoveryMessage(error, en)} <code class="dod-code">{error}</code></p>
    {/if}

    <section class="dod-card" aria-labelledby="dod-setup-crew">
      <div class="dod-card-head">
        <h3 id="dod-setup-crew">{en ? '1. Choose a Crew Member' : '1. Pilih Crew Member'}</h3>
        <div class="dod-row">
          <button type="button" class="btn quiet compact" data-action="dodOpenCrew" on:click={openCrew}><Icon name="users" size={15} /><span>{en ? 'Crew configuration' : 'Konfigurasi Crew'}</span></button>
          <button type="button" class="btn quiet compact" data-action="dodOpenIntegrations" on:click={openIntegrations}><Icon name="plug" size={15} /><span>{en ? 'Integrations' : 'Integrasi'}</span></button>
        </div>
      </div>
      <p class="dod-hint">{en
        ? 'Only configured Crew Members appear here. Eligibility comes from verified capabilities and this host’s real runtime boundary check; unavailable reasons are shown. No Crew Member is selected for you, and creating a draft never recruits or changes anyone.'
        : 'Hanya Crew Member yang terkonfigurasi yang muncul. Kelayakan berasal dari kapabilitas terverifikasi dan pemeriksaan batas runtime nyata host ini; alasan tidak tersedia ditampilkan. Tidak ada Crew Member yang dipilih otomatis, dan membuat draf tidak merekrut atau mengubah siapa pun.'}</p>
      {#if crewError}
        <div class="dod-banner tone-danger" role="alert"><Icon name="circle-alert" size={17} /><div>
          <span>{en ? 'Crew list could not be loaded.' : 'Daftar Crew tidak dapat dimuat.'} <code class="dod-code">{crewError}</code></span>
          <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodRetryCrew" on:click={retryCrew}>{en ? 'Retry' : 'Coba lagi'}</button></div>
        </div></div>
      {:else if crewLoading}
        <p class="dod-loading" role="status"><Icon name="loader-circle" size={17} tone="dod-spin" /><span>{en ? 'Loading Crew Members…' : 'Memuat Crew Member…'}</span></p>
      {:else if !crew.length}
        <div class="dod-empty">
          <span class="tile-icon neutral"><Icon name="users" size={21} /></span>
          <h4>{en ? 'No Crew Members are configured yet' : 'Belum ada Crew Member yang terkonfigurasi'}</h4>
          <p>{en
            ? 'Create with Crew needs at least one configured Crew Member with an Engine, Brain, Model and a verified planning boundary. You can create the project manually without any of that.'
            : 'Buat dengan Crew membutuhkan setidaknya satu Crew Member terkonfigurasi dengan Engine, Brain, Model, dan batas perencanaan terverifikasi. Anda dapat membuat proyek secara manual tanpa semua itu.'}</p>
          <div class="dod-actions">
            <button type="button" class="btn secondary" data-action="dodEmptyOpenCrew" on:click={openCrew}><Icon name="users" size={16} /><span>{en ? 'Open Crew' : 'Buka Crew'}</span></button>
            <button type="button" class="btn quiet" data-action="dodEmptyManual" on:click={manual}><span>{en ? 'Create Manually instead' : 'Buat Secara Manual saja'}</span></button>
          </div>
        </div>
      {:else}
        <div class="dod-toolbar">
          <label class="search">
            <Icon name="search" size={16} /><span class="sr">{en ? 'Search Crew' : 'Cari Crew'}</span>
            <input id="dod-crew-search" type="search" placeholder={en ? 'Search by name, Skill, Engine, Brain or Model' : 'Cari nama, Skill, Engine, Brain, atau Model'}
              autocomplete="off" value={query} on:input={e => query = e.currentTarget.value} />
          </label>
          <small class="dod-muted" data-crew-count>{filteredCrew.length} / {crew.length}</small>
        </div>
        {#if selectedCrew && !selectedEligible}
          <div class="dod-banner tone-warning" role="alert" data-setup-crew-ineligible><Icon name="shield-alert" size={17} /><div>
            <strong>{en ? 'The selected Crew Member is not available for Discovery' : 'Crew Member yang dipilih tidak tersedia untuk Discovery'}</strong>
            <span>{reasonLabel(selectedCrew.reason)}</span>
          </div></div>
        {/if}
        {#if !filteredCrew.length}
          <p class="dod-hint" role="status">{en ? 'No Crew Members match this search.' : 'Tidak ada Crew Member yang cocok dengan pencarian ini.'}</p>
        {:else}
          <div class="dod-crew-grid" role="radiogroup" aria-label={en ? 'Crew Member' : 'Crew Member'}>
            {#each filteredCrew as c (c.id)}
              {@const pb = planningBoundary(c)}
              {@const state = crewReadinessState(c)}
              <label class="dod-crew" class:dod-crew-on={s.crewId === c.id} class:dod-crew-off={!c.eligible} data-crew={c.id} data-eligible={c.eligible} data-recommended={c.recommended}>
                <span class="dod-crew-top">
                  <input type="radio" name="dod-crew" value={c.id} checked={s.crewId === c.id} disabled={!c.eligible} on:change={() => selectCrew(c)} aria-label={c.name} />
                  <CrewAvatar name={c.name} size={38} />
                  <span class="dod-crew-id">
                    <b>{c.name}</b>
                    <small>{c.role}{c.description ? ` · ${c.description}` : ''}</small>
                  </span>
                </span>
                <span class="dod-pill-row">
                  {#if c.recommended}<span class="pill success" data-crew-recommended>{en ? 'Recommended · planning Skills' : 'Disarankan · Skill perencanaan'}</span>{/if}
                  {#if c.eligible}<span class="pill mint" data-crew-eligible>{en ? 'Available' : 'Tersedia'}</span>{:else}<span class="pill danger" data-crew-reason={c.reason ?? ''}>{en ? 'Unavailable' : 'Tidak tersedia'}</span>{/if}
                  {#if c.busy}<span class="pill info">{en ? 'Busy with another run' : 'Sedang menjalankan tugas lain'}</span>{/if}
                  <span class={'pill ' + readinessTone(state)}>{en ? 'Readiness: ' : 'Kesiapan: '}{readinessLabel(state, en)}</span>
                </span>
                {#if c.description}<p class="dod-crew-desc">{c.description}</p>{/if}
                <dl>
                  <dt>Engine</dt><dd>{integrationKind(c.engine) || (en ? 'Not assigned' : 'Belum ditetapkan')}{#if integrationName(c.engine)} · {integrationName(c.engine)}{/if}</dd>
                  <dt>Brain</dt><dd>{integrationKind(c.brain) || (en ? 'Not assigned' : 'Belum ditetapkan')}{#if integrationName(c.brain)} · {integrationName(c.brain)}{/if}</dd>
                  <dt>Model</dt><dd>{c.model || (en ? 'Not selected' : 'Belum dipilih')}</dd>
                </dl>
                <div class="dod-stack-tight">
                  <small>{en ? 'Relevant planning Skills' : 'Skill perencanaan relevan'}</small>
                  {#if relevantSkillNames(c).length}
                    <ul class="dod-skill-chips">{#each relevantSkillNames(c) as name (name)}<li class="dod-skill-chip dod-skill-rel">{name}</li>{/each}</ul>
                  {:else}
                    <small class="dod-muted">{en ? 'No relevant planning Skill assigned and enabled.' : 'Tidak ada Skill perencanaan relevan yang ditetapkan dan aktif.'}</small>
                  {/if}
                </div>
                {#if !c.eligible}
                  <p class="dod-error" data-crew-unavailable>{reasonLabel(c.reason)}</p>
                {/if}
                <p class="dod-hint" class:dod-ok={c.eligible && !pb.static_blocked_by}>
                  <Icon name={c.eligible && !pb.static_blocked_by ? 'shield-check' : 'shield-alert'} size={14} /> {boundaryNote(c)}
                </p>
              </label>
            {/each}
          </div>
        {/if}
      {/if}
    </section>

    {#if selectedCrew}
      <section class="dod-card" aria-labelledby="dod-setup-skills">
        <div class="dod-card-head"><h3 id="dod-setup-skills">{en ? '2. Skills for this draft' : '2. Skill untuk draf ini'}</h3><small>{s.skillIds.length} / 10</small></div>
        <p class="dod-hint">{en
          ? 'Only Skills already assigned and enabled for this Crew Member are listed. Selecting one here chooses what this draft may use; it never grants a Skill or changes the Crew Member. None is selected by default.'
          : 'Hanya Skill yang sudah ditetapkan dan aktif untuk Crew Member ini yang ditampilkan. Memilih di sini menentukan apa yang boleh dipakai draf ini; ini tidak pernah memberi Skill atau mengubah Crew Member. Tidak ada yang dipilih secara default.'}</p>
        {#if !selectedSkills.length}
          <p class="dod-hint" data-setup-no-skills>{en ? 'This Crew Member has no enabled Skills. Discovery can still run without Skills.' : 'Crew Member ini tidak memiliki Skill aktif. Discovery tetap dapat berjalan tanpa Skill.'}</p>
        {:else}
          <div class="dod-stack-tight" data-setup-skills>
            {#each selectedSkills as sk (sk.id)}
              {@const checked = s.skillIds.includes(sk.id)}
              {@const limit = !checked && s.skillIds.length >= 10}
              <label class="dod-check" class:dod-check-on={checked} aria-disabled={limit ? 'true' : undefined}>
                <input type="checkbox" checked={checked} disabled={limit} value={sk.id} on:change={e => toggleSkill(sk.id, e.currentTarget.checked)} aria-label={sk.name} />
                <span>
                  <strong>{sk.name}{#if sk.relevant} <span class="pill success">{en ? 'Planning Skill' : 'Skill perencanaan'}</span>{/if}</strong>
                  <small><code class="dod-code">{sk.slug}</code>{sk.origin ? ` · ${sk.origin}` : ''}{sk.stale ? (en ? ' · newer revision available' : ' · revisi baru tersedia') : ''}</small>
                </span>
              </label>
            {/each}
          </div>
        {/if}
      </section>
    {/if}

    <section class="dod-card" aria-labelledby="dod-setup-start">
      <h3 id="dod-setup-start">{en ? '3. Starting point' : '3. Titik awal'}</h3>
      <p class="dod-hint">{en
        ? 'Reused reference material is read-only and bounded. It is labeled as reused, never generated, and source Templates or Projects are never modified. Secret-looking content is withheld; when retrieval is unsupported the limitation is recorded honestly instead of importing the name alone.'
        : 'Materi referensi yang digunakan ulang bersifat baca-saja dan dibatasi. Materi itu ditandai sebagai digunakan ulang, bukan dihasilkan, dan Template atau Proyek sumber tidak pernah diubah. Konten yang tampak seperti kredensial ditahan; bila pengambilan tidak didukung, batasannya dicatat jujur alih-alih mengimpor nama saja.'}</p>
      {#if templatesError}
        <div class="dod-banner tone-danger" role="alert" data-setup-templates-error><Icon name="circle-alert" size={17} /><div>
          <span>{en ? 'Templates could not be loaded.' : 'Template tidak dapat dimuat.'} <code class="dod-code">{templatesError}</code></span>
          <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodRetryTemplates" on:click={retryTemplates}>{en ? 'Retry' : 'Coba lagi'}</button></div>
        </div></div>
      {/if}
      <fieldset class="dod-stack-tight" style="border:0;padding:0;margin:0;min-inline-size:0">
        <legend class="dod-label" style="padding:0">{en ? 'Start from' : 'Mulai dari'}</legend>
        <label class="dod-check" class:dod-check-on={s.startingKind === 'blank'} aria-disabled={creating ? 'true' : undefined}>
          <input type="radio" name="dod-start" value="blank" checked={s.startingKind === 'blank'} disabled={creating} on:change={() => startKind('blank')} />
          <span><strong>{en ? 'Blank' : 'Kosong'}</strong><small>{en ? 'Start from a clean conversation. Nothing is imported.' : 'Mulai dari percakapan bersih. Tidak ada yang diimpor.'}</small></span>
        </label>
        <label class="dod-check" class:dod-check-on={s.startingKind === 'template'} aria-disabled={templatesLoading || !templates.length || creating ? 'true' : undefined}>
          <input type="radio" name="dod-start" value="template" checked={s.startingKind === 'template'} disabled={templatesLoading || !templates.length || creating} on:change={() => startKind('template')} />
          <span><strong>{en ? 'Existing Template' : 'Template yang ada'}</strong><small>{templatesLoading ? (en ? 'Loading Templates…' : 'Memuat Template…') : templates.length ? (en ? 'Reuse a bounded excerpt of the latest Template version as reference.' : 'Gunakan ulang kutipan terbatas dari versi Template terbaru sebagai referensi.') : (en ? 'No Templates are available in the Template Library yet.' : 'Belum ada Template di Pustaka Template.')}</small></span>
        </label>
        {#if s.startingKind === 'template' && templates.length}
          <div class="dod-field">
            <label for="dod-template">{en ? 'Template' : 'Template'} <span class="required">*</span></label>
            <Combobox id="dod-template" label={en ? 'Template' : 'Template'} options={templateOptions} value={s.templateId} placeholder={en ? 'Select a Template' : 'Pilih Template'} emptyText={en ? 'No matching Template' : 'Tidak ada Template yang cocok'} searchable clearable={false} disabled={creating} {en}
              on:change={e => update({ templateId: e.detail })} />
            {#if !templatesLoading && !templateOptions.some(o => o.value === s.templateId)}
              <small class="dod-error">{en ? 'Select a Template to continue.' : 'Pilih Template untuk melanjutkan.'}</small>
            {/if}
          </div>
        {/if}
        <label class="dod-check" class:dod-check-on={s.startingKind === 'project'} aria-disabled={!activeProjects.length || creating ? 'true' : undefined}>
          <input type="radio" name="dod-start" value="project" checked={s.startingKind === 'project'} disabled={!activeProjects.length || creating} on:change={() => startKind('project')} />
          <span><strong>{en ? 'Previous Project' : 'Proyek sebelumnya'}</strong><small>{activeProjects.length ? (en ? 'Reuse the Project description and latest PRD sections as bounded reference. Credentials and connection secrets are never copied.' : 'Gunakan ulang deskripsi Proyek dan bagian PRD terbaru sebagai referensi terbatas. Kredensial dan rahasia koneksi tidak pernah disalin.') : (en ? 'No existing Project is available to reference.' : 'Tidak ada Proyek yang dapat dijadikan referensi.')}</small></span>
        </label>
        {#if s.startingKind === 'project' && activeProjects.length}
          <div class="dod-field">
            <label for="dod-project">{en ? 'Project' : 'Proyek'} <span class="required">*</span></label>
            <Combobox id="dod-project" label={en ? 'Project' : 'Proyek'} options={projectOptions} value={s.projectId} placeholder={en ? 'Select a Project' : 'Pilih Proyek'} emptyText={en ? 'No matching Project' : 'Tidak ada Proyek yang cocok'} searchable clearable={false} disabled={creating} {en}
              on:change={e => update({ projectId: e.detail })} />
            {#if !projectOptions.some(o => o.value === s.projectId)}
              <small class="dod-error">{en ? 'Select a Project to continue.' : 'Pilih Proyek untuk melanjutkan.'}</small>
            {/if}
          </div>
        {/if}
      </fieldset>
    </section>

    <section class="dod-card" aria-labelledby="dod-setup-repo">
      <h3 id="dod-setup-repo">{en ? '4. Repository intent' : '4. Rencana repositori'}</h3>
      <p class="dod-hint">{en
        ? 'This records intent only. During discovery no repository, Issue, branch or pull request is created and no credential is copied. Repository provisioning happens in a later step after the Project exists.'
        : 'Ini hanya mencatat rencana. Selama discovery tidak ada repositori, Issue, cabang, atau pull request yang dibuat dan tidak ada kredensial yang disalin. Penyiapan repositori dilakukan pada langkah berikutnya setelah Proyek ada.'}</p>
      <fieldset class="dod-stack-tight" style="border:0;padding:0;margin:0;min-inline-size:0">
        <legend class="dod-label" style="padding:0">{en ? 'Intent' : 'Rencana'}</legend>
        {#each [['none', en ? 'No repository' : 'Tanpa repositori', en ? 'Plan without connecting or creating a repository.' : 'Rencanakan tanpa menghubungkan atau membuat repositori.'],
          ['existing', en ? 'Existing repository' : 'Repositori yang ada', en ? 'Note an existing repository to use later.' : 'Catat repositori yang ada untuk dipakai nanti.'],
          ['new', en ? 'New repository' : 'Repositori baru', en ? 'Note a name for a repository to create later, if supported.' : 'Catat nama repositori yang akan dibuat nanti, bila didukung.']] as [key, label, detail] (key)}
          <label class="dod-check" class:dod-check-on={s.repoKind === key} aria-disabled={creating ? 'true' : undefined}>
            <input type="radio" name="dod-repo" value={key} checked={s.repoKind === key} disabled={creating} on:change={() => update({ repoKind: key as SetupDraft['repoKind'], repoName: key === 'none' ? '' : s.repoName })} />
            <span><strong>{label}</strong><small>{detail}</small></span>
          </label>
        {/each}
      </fieldset>
      {#if s.repoKind !== 'none'}
        <div class="dod-field">
          <label for="dod-repo-name">{en ? 'Repository name or owner/name' : 'Nama repositori atau owner/name'} <span class="required">*</span></label>
          <input id="dod-repo-name" name="repo-name" type="text" maxlength="140" autocomplete="off" spellcheck="false"
            placeholder={s.repoKind === 'existing' ? 'owner/repository' : 'owner/new-repository'}
            value={s.repoName} disabled={creating} aria-invalid={repoInvalid ? 'true' : undefined}
            on:input={e => update({ repoName: e.currentTarget.value })} />
          {#if repoInvalid}
            <small class="dod-error" data-repo-invalid>{en ? 'Use a name or owner/name with letters, digits, dot, dash and underscore (max 140 characters).' : 'Gunakan nama atau owner/name dengan huruf, angka, titik, tanda hubung, dan garis bawah (maks 140 karakter).'}</small>
          {:else}
            <small class="dod-hint">{en ? 'Intent only — nothing is created now.' : 'Hanya rencana — tidak ada yang dibuat sekarang.'}</small>
          {/if}
        </div>
      {/if}
    </section>

    <section class="dod-card" aria-labelledby="dod-setup-defaults">
      <h3 id="dod-setup-defaults">{en ? '5. Defaults and limits' : '5. Default dan batas'}</h3>
      <div class="dod-stack-tight">
        <small>{en ? 'Discovery budget for this new draft (owner-configurable later without resetting usage):' : 'Anggaran discovery untuk draf baru ini (dapat diatur pemilik nanti tanpa mereset penggunaan):'}</small>
        <ul class="dod-budget-defaults" data-setup-budget>
          <li class="pill neutral">{DEFAULT_MAX_TURNS} {en ? 'turns' : 'giliran'}</li>
          <li class="pill neutral">{DEFAULT_MAX_REQUESTS} {en ? 'provider requests' : 'permintaan provider'}</li>
          <li class="pill neutral">{DEFAULT_MAX_TOKENS.toLocaleString(locale)} {en ? 'tokens' : 'token'}</li>
        </ul>
        <small>{en ? 'Usage is attributed to the discovery session, never to a fake Project or Task. Cost stays unknown, not zero, when no pricing is recorded.' : 'Penggunaan diatribusikan ke sesi discovery, bukan ke Proyek atau Task palsu. Biaya tetap tidak diketahui, bukan nol, bila harga tidak tercatat.'}</small>
      </div>
      <div class="dod-banner tone-info" data-setup-knowledge><Icon name="book-open" size={17} /><div>
        <strong>{en ? 'Project Knowledge is unavailable during Discovery' : 'Pengetahuan Proyek tidak tersedia selama Discovery'}</strong>
        <span>{en
          ? 'No Project exists yet, so there is no Project-scoped Knowledge and no dummy Project is created. Existing Markdown and Obsidian vault boundaries stay unchanged and human-only deletion is unaffected.'
          : 'Belum ada Proyek, jadi tidak ada Pengetahuan lingkup Proyek dan tidak ada Proyek palsu yang dibuat. Batas Markdown dan vault Obsidian yang ada tetap tidak berubah dan penghapusan khusus manusia tidak terpengaruh.'}</span>
      </div></div>
    </section>

    <div class="dod-card">
      <div class="dod-field">
        <label for="dod-title-input">{en ? 'Draft title (optional)' : 'Judul draf (opsional)'}</label>
        <input id="dod-title-input" name="draft-title" type="text" maxlength="120" autocomplete="off"
          placeholder={en ? 'Untitled discovery draft' : 'Draf discovery tanpa judul'}
          value={s.title} disabled={creating} aria-describedby="dod-title-hint"
          on:input={e => update({ title: e.currentTarget.value })} />
        <small class="dod-hint" id="dod-title-hint">{en ? 'Draft titles can be empty and are never content in the Project Knowledge base.' : 'Judul draf boleh kosong dan bukan konten di basis Pengetahuan Proyek.'}</small>
      </div>
      {#if error}
        <p class="dod-error" role="alert">{discoveryMessage(error, en)} <code class="dod-code">{error}</code></p>
      {/if}
      {#if !selectedEligible && crew.length && !crewLoading}
        <p class="dod-hint">{en ? 'Select an available Crew Member to start a draft.' : 'Pilih Crew Member yang tersedia untuk memulai draf.'}</p>
      {/if}
      <div class="dod-actions">
        <button type="button" class="btn primary" data-action="dodCreate" disabled={!canCreate} aria-busy={creating} on:click={submit}>
          <Icon name={creating ? 'loader-circle' : 'sparkles'} size={17} tone={creating ? 'dod-spin' : ''} />
          <span>{creating ? (en ? 'Creating draft…' : 'Membuat draf…') : (en ? 'Create discovery draft' : 'Buat draf discovery')}</span>
        </button>
        <button type="button" class="btn quiet" data-action="dodManual" disabled={creating} on:click={manual}>
          <span>{en ? 'Create Manually instead' : 'Buat Secara Manual saja'}</span>
        </button>
      </div>
      <p class="dod-hint">{en ? 'Creating a draft creates no Project, repository, Issue, branch, PR, or inference request. No model is contacted until you send a message.' : 'Membuat draf tidak membuat Proyek, repositori, Issue, cabang, PR, atau permintaan inferensi. Tidak ada model yang dihubungi sampai Anda mengirim pesan.'}</p>
    </div>
  </div>
</div>
