<script lang="ts">
  // Editable structured Project Brief (#226 Slice B). Real stored revisions and proposals only; owner edits are
  // never silently overwritten. All brief text renders as plain text, never as HTML.
  import Icon from './Icon.svelte';
  import DiscoveryList from './DiscoveryList.svelte';
  import {
    BRIEF_SECTIONS, acceptDiscoveryProposal, cleanBrief, cloneBrief, decisionLabel, discoveryMessage,
    discoveryProblem, emptyBrief, formatNumber, formatWhen, getDiscoveryBrief, isConflictCode, normalizeBrief,
    normalizedConfig, priorityLabel, rejectDiscoveryProposal, remaining, saveDiscoveryBrief, sectionLabel,
    setDiscoveryBudget, sourceLimitationLabel, startingPointSource, briefDirty, briefSectionText, briefSummary,
    toBriefPayload, updateDiscoverySession,
    type Brief, type BriefFeature, type BriefSectionKey, type DiscoveryBudget, type DiscoverySessionView,
    type ProjectBriefRevision, type ProjectBriefView,
  } from './lib/api/discovery';

  export let locale: 'en' | 'id';
  export let sessionId: string;
  export let session: DiscoverySessionView;
  export let crewName = '';
  export let brief: ProjectBriefView | null = null;
  export let briefLoading = false;
  export let briefError = '';
  export let revisions: ProjectBriefRevision[] = [];
  export let revisionsMore = false;
  export let revisionsLoading = false;
  export let revisionsError = '';
  export let applyBrief: (view: ProjectBriefView) => void;
  export let applySession: (view: DiscoverySessionView) => void;
  export let retryBrief: () => void;
  export let reloadRevisions: () => void;
  export let loadMoreRevisions: () => void;
  export let refreshSession: () => Promise<DiscoverySessionView | null>;
  export let review: () => void;

  $: en = locale === 'en';
  $: s = session.session;
  $: current = brief?.current ?? null;
  $: proposal = brief?.proposal ?? null;
  $: changedSections = brief?.changed_sections ?? [];
  $: conflictSections = brief?.owner_edit_conflicts ?? [];
  $: ownerSections = current?.owner_sections ?? [];
  $: processing = session.state === 'processing';

  // ---- Editor state ----
  let editor: Brief = emptyBrief();
  let baseline: Brief = emptyBrief();
  let baseRev = 0;
  let loadedRev = -1;
  let externalRev: number | null = null;
  let lastBrief: ProjectBriefView | null = null;
  let lastProposalSig = '';
  let selection: Record<string, boolean> = {};
  let overwriteOwner = false;
  let saving = false;
  let reloading = false;
  let accepting = false;
  let rejecting = false;
  let saveError = '';
  let saveOk = false;
  let saveConflict = '';
  let actionError = '';
  let reviewBusy = false;
  let reviewError = '';

  // Must run before the values derived from `editor`, `baseline` and `selection`: Svelte does not re-run an earlier
  // reactive statement when a later one changes its inputs in the same update (a fresh proposal could not be accepted).
  $: if (brief !== lastBrief) syncServer(brief);
  $: dirty = briefDirty(editor, baseline);
  $: provisioned = session.state === 'provisioned';
  $: editingLocked = provisioned || saving || reloading || accepting || rejecting;
  $: selectedChanged = changedSections.filter(k => selection[k] === true);
  $: selectedHasConflict = selectedChanged.some(k => conflictSections.includes(k));

  function adopt(view: ProjectBriefView) {
    const cur = view.current;
    const next = normalizeBrief(cur?.brief ?? null);
    editor = cloneBrief(next);
    baseline = cloneBrief(next);
    loadedRev = cur?.revision ?? 0;
    baseRev = loadedRev;
    externalRev = null;
    saveConflict = '';
    saveOk = false;
  }
  function resetSelection(view: ProjectBriefView) {
    const conflicts = view.owner_edit_conflicts ?? [];
    const next: Record<string, boolean> = {};
    for (const k of view.changed_sections ?? []) next[k] = !conflicts.includes(k);
    selection = next;
    overwriteOwner = false;
    lastProposalSig = `${view.proposal?.revision ?? 0}|${(view.changed_sections ?? []).join(',')}|${conflicts.join(',')}`;
  }
  function syncServer(view: ProjectBriefView | null) {
    lastBrief = view;
    if (!view) return;
    const rev = view.current?.revision ?? 0;
    if (loadedRev < 0) {
      adopt(view);
      resetSelection(view);
      return;
    }
    if (rev > loadedRev) {
      if (!briefDirty(editor, baseline) && !saving && !accepting) adopt(view);
      else externalRev = rev;
    } else if (rev < loadedRev && !saving && !accepting && !reloading) {
      // A replaced/deleted revision (should be rare): only adopt when clean.
      if (!briefDirty(editor, baseline)) adopt(view);
    }
    if (view.current && baseRev < (view.current.revision ?? 0) && !briefDirty(editor, baseline) && !saving && !accepting) {
      baseRev = view.current.revision;
    }
    const sig = `${view.proposal?.revision ?? 0}|${(view.changed_sections ?? []).join(',')}|${(view.owner_edit_conflicts ?? []).join(',')}`;
    if (sig !== lastProposalSig && !accepting) resetSelection(view);
  }

  // ---- Save / conflict handling ----
  async function save() {
    if (editingLocked || !dirty) return;
    saving = true;
    saveError = '';
    saveConflict = '';
    saveOk = false;
    try {
      const payload = cleanBrief(editor);
      const view = await saveDiscoveryBrief(sessionId, { expected_revision: baseRev, brief: toBriefPayload(payload) });
      adopt(view);
      saveOk = true;
      applyBrief(view);
    } catch (e) {
      const code = discoveryProblem(e).code;
      if (code === 'BRIEF_REVISION_CONFLICT' || code === 'OWNER_EDIT_CONFLICT' || code === 'REVISION_CONFLICT') saveConflict = code;
      else saveError = code;
    } finally {
      saving = false;
    }
  }
  async function reloadLatest() {
    if (reloading || saving || accepting) return;
    reloading = true;
    saveError = '';
    saveConflict = '';
    actionError = '';
    try {
      const view = await getDiscoveryBrief(sessionId);
      adopt(view);
      resetSelection(view);
      applyBrief(view);
    } catch (e) {
      saveError = discoveryProblem(e).code;
    } finally {
      reloading = false;
    }
  }
  async function keepAndReplace() {
    if (reloading || saving || accepting) return;
    saving = true;
    saveError = '';
    saveConflict = '';
    try {
      const latest = await getDiscoveryBrief(sessionId);
      const latestRev = latest.current?.revision ?? 0;
      const view = await saveDiscoveryBrief(sessionId, {
        expected_revision: latestRev,
        brief: toBriefPayload(cleanBrief(editor)),
      });
      adopt(view);
      saveOk = true;
      applyBrief(view);
    } catch (e) {
      const code = discoveryProblem(e).code;
      if (code === 'BRIEF_REVISION_CONFLICT' || code === 'OWNER_EDIT_CONFLICT' || code === 'REVISION_CONFLICT') saveConflict = code;
      else saveError = code;
    } finally {
      saving = false;
    }
  }
  function discard() {
    if (editingLocked || !dirty) return;
    saveError = '';
    saveConflict = '';
    saveOk = false;
    if (externalRev !== null) {
      void reloadLatest();
      return;
    }
    editor = cloneBrief(baseline);
  }
  function dismissStale() {
    externalRev = null;
  }

  // ---- Proposal actions ----
  function toggleSection(key: string, checked: boolean) {
    selection = { ...selection, [key]: checked };
    if (!checked) overwriteOwner = false;
  }
  async function acceptProposal() {
    if (!proposal || editingLocked || dirty) return;
    const chosen = selectedChanged;
    if (!chosen.length) return;
    const overwrite = selectedHasConflict;
    if (overwrite && !overwriteOwner) return;
    accepting = true;
    actionError = '';
    saveError = '';
    try {
      const view = await acceptDiscoveryProposal(sessionId, {
        proposal_revision: proposal.revision,
        expected_revision: baseRev,
        sections: chosen as BriefSectionKey[],
        ...(overwrite ? { overwrite_owner_edits: true } : {}),
      });
      adopt(view);
      resetSelection(view);
      applyBrief(view);
    } catch (e) {
      actionError = discoveryProblem(e).code;
    } finally {
      accepting = false;
    }
  }
  async function rejectProposal() {
    if (!proposal || accepting || rejecting) return;
    rejecting = true;
    actionError = '';
    try {
      const view = await rejectDiscoveryProposal(sessionId, proposal.revision);
      resetSelection(view);
      applyBrief(view);
    } catch (e) {
      actionError = discoveryProblem(e).code;
    } finally {
      rejecting = false;
    }
  }
  async function reloadProposal() {
    actionError = '';
    await reloadLatest();
  }

  // ---- Review ready ----
  async function toggleReviewReady() {
    if (reviewBusy || processing || dirty || saving || accepting) return;
    reviewBusy = true;
    reviewError = '';
    try {
      const view = await updateDiscoverySession(sessionId, {
        row_version: s.row_version,
        review_ready: !s.review_ready,
        config: normalizedConfig(s),
      });
      applySession(view);
    } catch (e) {
      reviewError = discoveryProblem(e).code;
    } finally {
      reviewBusy = false;
    }
  }

  // ---- Budget ----
  let bTurns = '';
  let bRequests = '';
  let bTokens = '';
  let bInitRow = -1;
  let budgetSaving = false;
  let budgetError = '';
  let budgetOk = false;
  $: budgetDirty = bTurns !== String(session.budget.max_turns)
    || bRequests !== String(session.budget.max_requests)
    || bTokens !== String(session.budget.max_tokens);
  $: syncBudgetRow(session.session.row_version, session.budget);
  function syncBudgetRow(row: number, b: DiscoveryBudget) {
    if (row === bInitRow) return;
    const keepDirty = bInitRow >= 0 && budgetDirty && !budgetOk;
    if (!keepDirty) applyBudgetFields(b);
    bInitRow = row;
  }
  function applyBudgetFields(b: DiscoveryBudget) {
    bTurns = String(b.max_turns);
    bRequests = String(b.max_requests);
    bTokens = String(b.max_tokens);
  }
  function intIn(v: string, min: number, max: number): number | null {
    const t = v.trim();
    if (!/^\d+$/.test(t)) return null;
    const n = Number(t);
    return Number.isInteger(n) && n >= min && n <= max ? n : null;
  }
  $: bTurnsN = intIn(bTurns, 1, 500);
  $: bRequestsN = intIn(bRequests, 1, 10000);
  $: bTokensN = intIn(bTokens, 1, 100000000);
  $: budgetInvalid = bTurnsN === null || bRequestsN === null || bTokensN === null;
  function resetBudgetFields() {
    applyBudgetFields(session.budget);
    budgetError = '';
    budgetOk = false;
  }
  async function saveBudget() {
    if (budgetSaving || budgetInvalid || !budgetDirty) return;
    budgetSaving = true;
    budgetError = '';
    budgetOk = false;
    try {
      const view = await setDiscoveryBudget(sessionId, {
        row_version: s.row_version,
        max_turns: bTurnsN!, max_requests: bRequestsN!, max_tokens: bTokensN!,
      });
      applyBudgetFields(view.budget);
      bInitRow = view.session.row_version;
      budgetOk = true;
      applySession(view);
    } catch (e) {
      budgetError = discoveryProblem(e).code;
    } finally {
      budgetSaving = false;
    }
  }
  async function reloadBudget() {
    budgetError = '';
    const view = await refreshSession();
    if (view) {
      applyBudgetFields(view.budget);
      bInitRow = view.session.row_version;
      budgetOk = false;
    }
  }

  // ---- Editor helpers ----
  function setList(group: 'overview' | 'objectives' | 'requirements' | 'technical' | 'planning', key: string, next: string[]) {
    editor = {
      ...editor,
      [group]: { ...(editor[group] as unknown as Record<string, unknown>), [key]: next },
    } as Brief;
  }
  function addFeature() {
    if (editingLocked || editor.features.length >= 40) return;
    editor = { ...editor, features: [...editor.features, { title: '', priority: '', behaviour: '' }] };
  }
  function updateFeature(i: number, patch: Partial<BriefFeature>) {
    editor = { ...editor, features: editor.features.map((f, j) => (j === i ? { ...f, ...patch } : f)) };
  }
  function removeFeature(i: number) {
    editor = { ...editor, features: editor.features.filter((_, j) => j !== i) };
  }
  function addDecision() {
    if (editingLocked || editor.decisions.length >= 40) return;
    editor = { ...editor, decisions: [...editor.decisions, { text: '', status: 'unresolved' }] };
  }
  function updateDecision(i: number, patch: Partial<Brief['decisions'][number]>) {
    editor = { ...editor, decisions: editor.decisions.map((d, j) => (j === i ? { ...d, ...patch } : d)) };
  }
  function removeDecision(i: number) {
    editor = { ...editor, decisions: editor.decisions.filter((_, j) => j !== i) };
  }

  // ---- Labels ----
  const SOURCE_LABEL: Record<string, [string, string]> = {
    owner: ['Owner', 'Pemilik'],
    crew: ['Crew', 'Crew'],
  };
  const STATUS_LABEL: Record<string, [string, string]> = {
    current: ['Current', 'Saat ini'],
    superseded: ['Superseded', 'Tergantikan'],
    proposed: ['Proposed', 'Diusulkan'],
    accepted: ['Accepted', 'Diterima'],
    rejected: ['Rejected', 'Ditolak'],
  };
  function pair(map: Record<string, [string, string]>, key: string): string {
    const m = map[key];
    return m ? m[en ? 0 : 1] : key;
  }
  function sectionPills(key: string): string[] {
    const out: string[] = [];
    if (ownerSections.includes(key)) out.push(en ? 'Owner-edited' : 'Disunting pemilik');
    if (changedSections.includes(key)) out.push(en ? 'Crew proposal' : 'Proposal Crew');
    if (conflictSections.includes(key)) out.push(en ? 'Owner edit conflict' : 'Konflik suntingan pemilik');
    return out;
  }
  function sourceInfo(): string {
    const sp = s.starting_point;
    if (sp.kind === 'blank') return en ? 'Blank — clean conversation. Nothing was imported.' : 'Kosong — percakapan bersih. Tidak ada yang diimpor.';
    const src = startingPointSource(sp);
    if (!src) {
      return en
        ? 'Source content was not recorded for this draft. Treat it as not imported; the source name alone is not content import.'
        : 'Konten sumber tidak tercatat untuk draf ini. Anggap tidak diimpor; nama sumber saja bukan impor konten.';
    }
    if (src.limitation || !src.imported) {
      return `${sourceLimitationLabel(src.limitation, en)}${src.limitation ? ` (${src.limitation})` : ''}`;
    }
    return en ? 'Reused read-only excerpt (not generated):' : 'Kutipan baca-saja yang digunakan ulang (bukan dihasilkan):';
  }
</script>

<div class="dod-brief">
  {#if briefError && brief}
    <div class="dod-banner tone-danger" role="alert" data-brief-inline-error style="margin:10px 12px 0">
      <Icon name="circle-alert" size={17} /><div>
        <span>{discoveryMessage(briefError, en)} <code class="dod-code">{briefError}</code></span>
        <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodRetryBriefInline" on:click={retryBrief}>{en ? 'Retry' : 'Coba lagi'}</button></div>
      </div>
    </div>
  {/if}

  {#if briefLoading && !brief}
    <div class="dod-brief-scroll">
      <p class="dod-loading" role="status"><Icon name="loader-circle" size={17} tone="dod-spin" /><span>{en ? 'Loading Project Brief…' : 'Memuat Project Brief…'}</span></p>
    </div>
  {:else if briefError && !brief}
    <div class="dod-brief-scroll">
      <div class="dod-banner tone-danger" role="alert" data-brief-error>
        <Icon name="circle-alert" size={17} /><div>
          <span>{discoveryMessage(briefError, en)} <code class="dod-code">{briefError}</code></span>
          <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodRetryBrief" on:click={retryBrief}>{en ? 'Retry' : 'Coba lagi'}</button></div>
        </div>
      </div>
    </div>
  {:else}
    <div class="dod-brief-scroll">
      {#if externalRev !== null}
        <div class="dod-banner tone-warning" role="alert" data-brief-stale>
          <Icon name="triangle-alert" size={17} /><div>
            <strong>{en ? `A newer brief revision (v${externalRev}) is available` : `Revisi brief yang lebih baru (v${externalRev}) tersedia`}</strong>
            <span>{en
              ? 'Your unsaved edits were kept and were not overwritten. Reload the newer revision to discard your edits, or keep editing; saving will ask you how to resolve the newer revision.'
              : 'Suntingan Anda yang belum disimpan dipertahankan dan tidak ditimpa. Muat ulang revisi yang lebih baru untuk membuang suntingan Anda, atau lanjut menyunting; saat menyimpan Anda akan ditanya cara menyelesaikan revisi baru itu.'}</span>
            <div class="dod-actions">
              <button type="button" class="btn secondary compact" data-action="dodReloadLatest" disabled={reloading} aria-busy={reloading} on:click={reloadLatest}>
                <Icon name={reloading ? 'loader-circle' : 'refresh-cw'} size={15} tone={reloading ? 'dod-spin' : ''} /><span>{en ? 'Reload latest (discard my edits)' : 'Muat ulang terbaru (buang suntingan saya)'}</span>
              </button>
              <button type="button" class="btn quiet compact" data-action="dodDismissStale" on:click={dismissStale}>{en ? 'Keep editing' : 'Lanjut menyunting'}</button>
            </div>
          </div>
        </div>
      {/if}

      {#if saveConflict}
        <div class="dod-banner tone-warning dod-conflict-card" role="alert" data-brief-conflict>
          <Icon name="triangle-alert" size={17} /><div>
            <strong>{discoveryMessage(saveConflict, en)} <code class="dod-code">{saveConflict}</code></strong>
            <span>{en
              ? 'Your edits are still here. Reload the latest saved brief, or explicitly keep your edits and replace the newer revision.'
              : 'Suntingan Anda masih ada. Muat ulang brief terbaru yang tersimpan, atau secara eksplisit pertahankan suntingan Anda dan ganti revisi yang lebih baru.'}</span>
            <div class="dod-actions">
              <button type="button" class="btn secondary compact" data-action="dodConflictReload" disabled={reloading} on:click={reloadLatest}>{en ? 'Reload latest brief' : 'Muat ulang brief terbaru'}</button>
              <button type="button" class="btn primary compact" data-action="dodConflictKeepSave" disabled={saving} aria-busy={saving} on:click={keepAndReplace}>
                <Icon name={saving ? 'loader-circle' : 'check'} size={15} tone={saving ? 'dod-spin' : ''} /><span>{en ? 'Keep my edits and replace newer revision' : 'Pertahankan suntingan saya dan ganti revisi baru'}</span>
              </button>
            </div>
          </div>
        </div>
      {/if}

      {#if saveError}
        <p class="dod-error" role="alert" data-brief-save-error>{discoveryMessage(saveError, en)} <code class="dod-code">{saveError}</code></p>
      {/if}
      {#if saveOk}
        <p class="dod-ok" role="status" data-brief-saved><Icon name="check" size={14} /> {en ? `Saved as revision v${loadedRev}.` : `Tersimpan sebagai revisi v${loadedRev}.`}</p>
      {/if}

      {#if proposal}
        <section class="dod-brief-sec dod-proposal" aria-labelledby="dod-proposal-title" data-brief-proposal>
          <header>
            <h3 id="dod-proposal-title"><Icon name="sparkles" size={16} /> {en ? `Crew proposal · revision v${proposal.revision}` : `Proposal Crew · revisi v${proposal.revision}`}</h3>
            <small class="dod-muted">{formatWhen(proposal.created_at, locale)}</small>
          </header>
          <p class="dod-hint">{en
            ? 'This is a recommendation from the Crew Member and is not applied until you accept it. Nothing is overwritten silently; owner-edited sections need explicit confirmation.'
            : 'Ini rekomendasi dari Crew Member dan tidak diterapkan sampai Anda menerimanya. Tidak ada yang ditimpa diam-diam; bagian yang disunting pemilik memerlukan konfirmasi eksplisit.'}</p>
          {#if dirty}
            <p class="dod-hint" data-proposal-dirty-hint><Icon name="info" size={14} /> {en
              ? 'Save or discard your unsaved edits before accepting this proposal.'
              : 'Simpan atau buang suntingan Anda yang belum disimpan sebelum menerima proposal ini.'}</p>
          {/if}
          {#if actionError}
            <div class="dod-banner tone-danger" role="alert" data-proposal-error>
              <Icon name="circle-alert" size={16} /><div>
                <span>{discoveryMessage(actionError, en)} <code class="dod-code">{actionError}</code></span>
                {#if isConflictCode(actionError)}
                  <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodProposalReload" on:click={reloadProposal}>{en ? 'Reload brief' : 'Muat ulang brief'}</button></div>
                {/if}
              </div>
            </div>
          {/if}
          {#if !changedSections.length}
            <p class="dod-hint">{en ? 'This proposal has no section changes to review.' : 'Proposal ini tidak memiliki perubahan bagian untuk ditinjau.'}</p>
          {:else}
            <div class="dod-stack-tight">
              <small class="dod-label">{en ? 'Sections to apply' : 'Bagian yang akan diterapkan'}</small>
              <ul class="dod-proposal-list">
                {#each changedSections as key (key)}
                  {@const conflict = conflictSections.includes(key)}
                  {@const checked = selection[key] === true}
                  <li class="dod-proposal-item dod-proposal-row" data-proposal-section={key} data-proposal-conflict={conflict}>
                    <label class="dod-check" class:dod-check-on={checked} aria-disabled={editingLocked || dirty ? 'true' : undefined}>
                      <input type="checkbox" checked={checked} disabled={editingLocked || dirty} data-action="dodProposalToggle" on:change={e => toggleSection(key, e.currentTarget.checked)} />
                      <span>
                        <strong>{sectionLabel(key, en)}</strong>
                        {#if conflict}
                          <small class="dod-error">{en ? 'You edited this section. It is unchecked by default and needs explicit confirmation.' : 'Anda menyunting bagian ini. Secara default tidak dicentang dan memerlukan konfirmasi eksplisit.'}</small>
                        {:else}
                          <small class="dod-hint">{en ? 'Recommended change from the Crew Member.' : 'Perubahan yang direkomendasikan Crew Member.'}</small>
                        {/if}
                      </span>
                    </label>
                    <!-- svelte-ignore a11y-no-noninteractive-tabindex (scrollable region must be reachable by keyboard) -->
                    <pre class="dod-preview" role="group" tabindex="0" aria-label={sectionLabel(key, en)}>{briefSectionText(normalizeBrief(proposal.brief), key as BriefSectionKey, en)}</pre>
                  </li>
                {/each}
              </ul>
            </div>
            {#if selectedHasConflict}
              <label class="dod-check" class:dod-check-on={overwriteOwner} data-overwrite-owner>
                <input type="checkbox" checked={overwriteOwner} disabled={editingLocked || dirty} data-action="dodOverwriteOwner" on:change={e => overwriteOwner = e.currentTarget.checked} />
                <span>
                  <strong>{en ? 'I confirm replacing my owner-edited sections' : 'Saya mengonfirmasi mengganti bagian yang saya sunting'}</strong>
                  <small>{en
                    ? `Selected sections that will replace owner edits: ${selectedChanged.filter(k => conflictSections.includes(k)).map(k => sectionLabel(k, en)).join(', ')}.`
                    : `Bagian terpilih yang akan mengganti suntingan pemilik: ${selectedChanged.filter(k => conflictSections.includes(k)).map(k => sectionLabel(k, en)).join(', ')}.`}</small>
                </span>
              </label>
            {/if}
            <div class="dod-actions">
              <button type="button" class="btn primary compact" data-action="dodAcceptProposal" disabled={editingLocked || dirty || !selectedChanged.length || (selectedHasConflict && !overwriteOwner)} aria-busy={accepting} on:click={acceptProposal}>
                <Icon name={accepting ? 'loader-circle' : 'check'} size={15} tone={accepting ? 'dod-spin' : ''} /><span>{accepting ? (en ? 'Applying…' : 'Menerapkan…') : (en ? 'Accept selected sections' : 'Terima bagian terpilih')}</span>
              </button>
              <button type="button" class="btn secondary compact danger" data-action="dodRejectProposal" disabled={editingLocked} aria-busy={rejecting} on:click={rejectProposal}>
                <Icon name={rejecting ? 'loader-circle' : 'x'} size={15} tone={rejecting ? 'dod-spin' : ''} /><span>{rejecting ? (en ? 'Rejecting…' : 'Menolak…') : (en ? 'Reject proposal' : 'Tolak proposal')}</span>
              </button>
            </div>
          {/if}
        </section>
      {/if}

      <fieldset class="dod-fieldset" disabled={editingLocked}>
        {#each BRIEF_SECTIONS as key (key)}
          {@const pills = sectionPills(key)}
          <section class="dod-brief-sec" data-brief-section={key} aria-labelledby={`dod-sec-${key}`}>
            <header>
              <h4 id={`dod-sec-${key}`}>{sectionLabel(key, en)}</h4>
              {#if pills.length}
                <span class="dod-pill-row">
                  {#each pills as p (p)}
                    <span class={'pill ' + (p.includes('conflict') || p.includes('Konflik') ? 'warning' : p.includes('proposal') || p.includes('Proposal') ? 'info' : 'neutral')}>{p}</span>
                  {/each}
                </span>
              {/if}
            </header>

            {#if key === 'overview'}
              <div class="dod-field">
                <label for="dod-brief-name">{en ? 'Project name' : 'Nama proyek'}</label>
                <input id="dod-brief-name" type="text" maxlength="200" autocomplete="off" bind:value={editor.overview.name} data-brief-field="overview.name" />
              </div>
              <div class="dod-field">
                <label for="dod-brief-description">{en ? 'Description' : 'Deskripsi'}</label>
                <textarea id="dod-brief-description" rows="3" maxlength="2000" bind:value={editor.overview.description} data-brief-field="overview.description"></textarea>
              </div>
              <div class="dod-field">
                <label for="dod-brief-problem">{en ? 'Problem' : 'Masalah'}</label>
                <textarea id="dod-brief-problem" rows="3" maxlength="2000" bind:value={editor.overview.problem} data-brief-field="overview.problem"></textarea>
              </div>
              <div class="dod-field">
                <label for="dod-brief-vision">{en ? 'Vision' : 'Visi'}</label>
                <textarea id="dod-brief-vision" rows="2" maxlength="2000" bind:value={editor.overview.vision} data-brief-field="overview.vision"></textarea>
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Target users' : 'Pengguna sasaran'}</span>
                <DiscoveryList label={en ? 'Target user' : 'Pengguna sasaran'} items={editor.overview.target_users} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add target user' : 'Tambah pengguna sasaran'} change={next => setList('overview', 'target_users', next)} />
              </div>
            {:else if key === 'objectives'}
              <div class="dod-field">
                <span class="dod-label">{en ? 'Business objectives' : 'Tujuan bisnis'}</span>
                <DiscoveryList label={en ? 'Business objective' : 'Tujuan bisnis'} items={editor.objectives.business} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add business objective' : 'Tambah tujuan bisnis'} change={next => setList('objectives', 'business', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'User objectives' : 'Tujuan pengguna'}</span>
                <DiscoveryList label={en ? 'User objective' : 'Tujuan pengguna'} items={editor.objectives.user} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add user objective' : 'Tambah tujuan pengguna'} change={next => setList('objectives', 'user', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Success criteria' : 'Kriteria keberhasilan'}</span>
                <DiscoveryList label={en ? 'Success criterion' : 'Kriteria keberhasilan'} items={editor.objectives.success_criteria} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add success criterion' : 'Tambah kriteria keberhasilan'} change={next => setList('objectives', 'success_criteria', next)} />
              </div>
            {:else if key === 'requirements'}
              <div class="dod-field">
                <span class="dod-label">{en ? 'Functional requirements' : 'Persyaratan fungsional'}</span>
                <DiscoveryList label={en ? 'Functional requirement' : 'Persyaratan fungsional'} items={editor.requirements.functional} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add functional requirement' : 'Tambah persyaratan fungsional'} change={next => setList('requirements', 'functional', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Non-functional requirements' : 'Persyaratan non-fungsional'}</span>
                <DiscoveryList label={en ? 'Non-functional requirement' : 'Persyaratan non-fungsional'} items={editor.requirements.non_functional} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add non-functional requirement' : 'Tambah persyaratan non-fungsional'} change={next => setList('requirements', 'non_functional', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Constraints' : 'Batasan'}</span>
                <DiscoveryList label={en ? 'Constraint' : 'Batasan'} items={editor.requirements.constraints} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add constraint' : 'Tambah batasan'} change={next => setList('requirements', 'constraints', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Exclusions' : 'Pengecualian'}</span>
                <DiscoveryList label={en ? 'Exclusion' : 'Pengecualian'} items={editor.requirements.exclusions} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add exclusion' : 'Tambah pengecualian'} change={next => setList('requirements', 'exclusions', next)} />
              </div>
            {:else if key === 'features'}
              {#if !editor.features.length}
                <p class="dod-hint">{en ? 'No core features recorded yet.' : 'Belum ada fitur inti yang tercatat.'}</p>
              {/if}
              {#each editor.features as f, i (i)}
                <div class="dod-feature" data-brief-feature={i}>
                  <div class="dod-feature-head">
                    <strong>{en ? `Feature ${i + 1}` : `Fitur ${i + 1}`}</strong>
                    <button type="button" class="ib compact danger" data-action="dodRemoveFeature" disabled={editingLocked} aria-label={en ? `Remove feature ${i + 1}` : `Hapus fitur ${i + 1}`} on:click={() => removeFeature(i)}>
                      <Icon name="trash-2" size={15} />
                    </button>
                  </div>
                  <div class="dod-field">
                    <label for={`dod-feature-title-${i}`}>{en ? 'Title' : 'Judul'}</label>
                    <input id={`dod-feature-title-${i}`} type="text" maxlength="500" autocomplete="off" value={f.title} on:input={e => updateFeature(i, { title: e.currentTarget.value })} />
                  </div>
                  <div class="dod-field">
                    <label for={`dod-feature-priority-${i}`}>{en ? 'Priority' : 'Prioritas'}</label>
                    <select id={`dod-feature-priority-${i}`} value={f.priority} on:change={e => updateFeature(i, { priority: e.currentTarget.value as BriefFeature['priority'] })}>
                      <option value="">{priorityLabel('', en)}</option>
                      <option value="must">{priorityLabel('must', en)}</option>
                      <option value="should">{priorityLabel('should', en)}</option>
                      <option value="could">{priorityLabel('could', en)}</option>
                    </select>
                  </div>
                  <div class="dod-field">
                    <label for={`dod-feature-behaviour-${i}`}>{en ? 'Behaviour' : 'Perilaku'}</label>
                    <textarea id={`dod-feature-behaviour-${i}`} rows="2" maxlength="2000" value={f.behaviour} on:input={e => updateFeature(i, { behaviour: e.currentTarget.value })}></textarea>
                  </div>
                </div>
              {/each}
              <div class="dod-row">
                <button type="button" class="btn quiet compact dod-add" data-action="dodAddFeature" disabled={editingLocked || editor.features.length >= 40} on:click={addFeature}>
                  <Icon name="plus" size={15} /><span>{en ? 'Add feature' : 'Tambah fitur'}</span>
                </button>
                <small class="dod-muted">{editor.features.length} / 40</small>
              </div>
            {:else if key === 'technical'}
              <div class="dod-field">
                <label for="dod-brief-architecture">{en ? 'Architecture' : 'Arsitektur'}</label>
                <textarea id="dod-brief-architecture" rows="3" maxlength="2000" bind:value={editor.technical.architecture} data-brief-field="technical.architecture"></textarea>
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Technology' : 'Teknologi'}</span>
                <DiscoveryList label={en ? 'Technology' : 'Teknologi'} items={editor.technical.technology} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add technology' : 'Tambah teknologi'} change={next => setList('technical', 'technology', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Platforms' : 'Platform'}</span>
                <DiscoveryList label={en ? 'Platform' : 'Platform'} items={editor.technical.platforms} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add platform' : 'Tambah platform'} change={next => setList('technical', 'platforms', next)} />
              </div>
              <div class="dod-field">
                <label for="dod-brief-deployment">{en ? 'Deployment' : 'Deployment'}</label>
                <textarea id="dod-brief-deployment" rows="2" maxlength="2000" bind:value={editor.technical.deployment} data-brief-field="technical.deployment"></textarea>
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Integrations' : 'Integrasi'}</span>
                <DiscoveryList label={en ? 'Integration' : 'Integrasi'} items={editor.technical.integrations} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add integration' : 'Tambah integrasi'} change={next => setList('technical', 'integrations', next)} />
              </div>
            {:else if key === 'planning'}
              <div class="dod-field">
                <span class="dod-label">{en ? 'Milestones' : 'Milestone'}</span>
                <DiscoveryList label={en ? 'Milestone' : 'Milestone'} items={editor.planning.milestones} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add milestone' : 'Tambah milestone'} change={next => setList('planning', 'milestones', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Risks' : 'Risiko'}</span>
                <DiscoveryList label={en ? 'Risk' : 'Risiko'} items={editor.planning.risks} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add risk' : 'Tambah risiko'} change={next => setList('planning', 'risks', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Assumptions' : 'Asumsi'}</span>
                <DiscoveryList label={en ? 'Assumption' : 'Asumsi'} items={editor.planning.assumptions} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add assumption' : 'Tambah asumsi'} change={next => setList('planning', 'assumptions', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Dependencies' : 'Dependensi'}</span>
                <DiscoveryList label={en ? 'Dependency' : 'Dependensi'} items={editor.planning.dependencies} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add dependency' : 'Tambah dependensi'} change={next => setList('planning', 'dependencies', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Open questions' : 'Pertanyaan terbuka'}</span>
                <DiscoveryList label={en ? 'Open question' : 'Pertanyaan terbuka'} items={editor.planning.open_questions} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add open question' : 'Tambah pertanyaan terbuka'} change={next => setList('planning', 'open_questions', next)} />
              </div>
              <div class="dod-field">
                <span class="dod-label">{en ? 'Next steps' : 'Langkah berikutnya'}</span>
                <DiscoveryList label={en ? 'Next step' : 'Langkah berikutnya'} items={editor.planning.next_steps} en={en} disabled={editingLocked}
                  addLabel={en ? 'Add next step' : 'Tambah langkah berikutnya'} change={next => setList('planning', 'next_steps', next)} />
              </div>
            {:else if key === 'decisions'}
              {#if !editor.decisions.length}
                <p class="dod-hint">{en ? 'No decisions recorded yet. Owner-confirmed, Crew recommendations and unresolved decisions are distinguished here.' : 'Belum ada keputusan yang tercatat. Keputusan yang dikonfirmasi pemilik, rekomendasi Crew, dan keputusan belum diputuskan dibedakan di sini.'}</p>
              {/if}
              {#each editor.decisions as d, i (i)}
                <div class="dod-feature" data-brief-decision={i}>
                  <div class="dod-feature-head">
                    <strong>{en ? `Decision ${i + 1}` : `Keputusan ${i + 1}`}</strong>
                    <button type="button" class="ib compact danger" data-action="dodRemoveDecision" disabled={editingLocked} aria-label={en ? `Remove decision ${i + 1}` : `Hapus keputusan ${i + 1}`} on:click={() => removeDecision(i)}>
                      <Icon name="trash-2" size={15} />
                    </button>
                  </div>
                  <div class="dod-field">
                    <label for={`dod-decision-text-${i}`}>{en ? 'Decision' : 'Keputusan'}</label>
                    <textarea id={`dod-decision-text-${i}`} rows="2" maxlength="2000" value={d.text} on:input={e => updateDecision(i, { text: e.currentTarget.value })}></textarea>
                  </div>
                  <div class="dod-field">
                    <label for={`dod-decision-status-${i}`}>{en ? 'Status' : 'Status'}</label>
                    <select id={`dod-decision-status-${i}`} value={d.status} on:change={e => updateDecision(i, { status: e.currentTarget.value as Brief['decisions'][number]['status'] })}>
                      <option value="confirmed">{decisionLabel('confirmed', en)}</option>
                      <option value="recommended">{decisionLabel('recommended', en)}</option>
                      <option value="unresolved">{decisionLabel('unresolved', en)}</option>
                    </select>
                  </div>
                </div>
              {/each}
              <div class="dod-row">
                <button type="button" class="btn quiet compact dod-add" data-action="dodAddDecision" disabled={editingLocked || editor.decisions.length >= 40} on:click={addDecision}>
                  <Icon name="plus" size={15} /><span>{en ? 'Add decision' : 'Tambah keputusan'}</span>
                </button>
                <small class="dod-muted">{editor.decisions.length} / 40</small>
              </div>
            {/if}
          </section>
        {/each}
      </fieldset>

      <section class="dod-card" data-budget aria-labelledby="dod-budget-title">
        <div class="dod-card-head">
          <h3 id="dod-budget-title"><Icon name="chart-column" size={16} /> {en ? 'Discovery budget' : 'Anggaran discovery'}</h3>
          <div class="dod-row">
            <span class="pill neutral">{en ? `Revision v${s.brief_revision}` : `Revisi v${s.brief_revision}`}</span>
            {#if s.review_ready}<span class="pill success" data-review-ready-pill>{en ? 'Ready for review' : 'Siap ditinjau'}</span>{/if}
          </div>
        </div>
        <div class="dod-progress">
          <div><span>{en ? 'Turns' : 'Giliran'}</span><b>{formatNumber(session.budget.used_turns, locale)} / {formatNumber(session.budget.max_turns, locale)}</b></div>
          <progress value={session.budget.used_turns} max={session.budget.max_turns} aria-label={en ? 'Turns used' : 'Giliran terpakai'}></progress>
        </div>
        <div class="dod-progress">
          <div><span>{en ? 'Provider requests' : 'Permintaan provider'}</span><b>{formatNumber(session.budget.used_requests, locale)} / {formatNumber(session.budget.max_requests, locale)}</b></div>
          <progress value={session.budget.used_requests} max={session.budget.max_requests} aria-label={en ? 'Provider requests used' : 'Permintaan provider terpakai'}></progress>
        </div>
        <div class="dod-progress">
          <div><span>{en ? 'Tokens' : 'Token'}</span><b>{formatNumber(session.budget.used_tokens, locale)} / {formatNumber(session.budget.max_tokens, locale)}</b></div>
          <progress value={session.budget.used_tokens} max={session.budget.max_tokens} aria-label={en ? 'Tokens used' : 'Token terpakai'}></progress>
        </div>
        <dl class="dod-facts">
          <dt>{en ? 'Remaining' : 'Tersisa'}</dt>
          <dd>{formatNumber(remaining(session.budget.max_turns, session.budget.used_turns), locale)} {en ? 'turns' : 'giliran'} · {formatNumber(remaining(session.budget.max_requests, session.budget.used_requests), locale)} {en ? 'requests' : 'permintaan'} · {formatNumber(remaining(session.budget.max_tokens, session.budget.used_tokens), locale)} {en ? 'tokens' : 'token'}</dd>
          <dt>{en ? 'Cost' : 'Biaya'}</dt>
          <dd>{en ? 'Unknown — usage is not priced here, so cost is unknown rather than zero.' : 'Tidak diketahui — penggunaan tidak diberi harga di sini, jadi biaya tidak diketahui, bukan nol.'}</dd>
          <dt>{en ? 'Attribution' : 'Atribusi'}</dt>
          <dd>{en ? 'Attributed to this discovery session, not to any Project or Task.' : 'Diatribusikan ke sesi discovery ini, bukan ke Proyek atau Task apa pun.'}</dd>
        </dl>
        <hr class="dod-divider" />
        <div class="dod-stack-tight">
          <small class="dod-label">{en ? 'Adjust limits (usage is never reset)' : 'Atur batas (penggunaan tidak pernah direset)'}</small>
          {#if budgetError}
            <div class="dod-banner tone-danger" role="alert" data-budget-error>
              <Icon name="circle-alert" size={16} /><div>
                <span>{discoveryMessage(budgetError, en)} <code class="dod-code">{budgetError}</code></span>
                {#if isConflictCode(budgetError)}
                  <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodReloadBudget" on:click={reloadBudget}>{en ? 'Reload draft values' : 'Muat ulang nilai draf'}</button></div>
                {/if}
              </div>
            </div>
          {/if}
          {#if budgetOk}<p class="dod-ok" role="status"><Icon name="check" size={14} /> {en ? 'Budget limits updated; usage kept.' : 'Batas anggaran diperbarui; penggunaan dipertahankan.'}</p>{/if}
          <div class="dod-budget-grid">
            <div class="dod-field">
              <label for="dod-budget-turns">{en ? 'Max turns (1–500)' : 'Maks giliran (1–500)'}</label>
              <input id="dod-budget-turns" type="number" inputmode="numeric" min="1" max="500" step="1" value={bTurns} disabled={budgetSaving}
                aria-invalid={bTurnsN === null ? 'true' : undefined} on:input={e => { bTurns = e.currentTarget.value; budgetOk = false; }} />
            </div>
            <div class="dod-field">
              <label for="dod-budget-requests">{en ? 'Max requests (1–10000)' : 'Maks permintaan (1–10000)'}</label>
              <input id="dod-budget-requests" type="number" inputmode="numeric" min="1" max="10000" step="1" value={bRequests} disabled={budgetSaving}
                aria-invalid={bRequestsN === null ? 'true' : undefined} on:input={e => { bRequests = e.currentTarget.value; budgetOk = false; }} />
            </div>
            <div class="dod-field">
              <label for="dod-budget-tokens">{en ? 'Max tokens (1–100000000)' : 'Maks token (1–100000000)'}</label>
              <input id="dod-budget-tokens" type="number" inputmode="numeric" min="1" max="100000000" step="1" value={bTokens} disabled={budgetSaving}
                aria-invalid={bTokensN === null ? 'true' : undefined} on:input={e => { bTokens = e.currentTarget.value; budgetOk = false; }} />
            </div>
          </div>
          {#if budgetInvalid}
            <small class="dod-error" data-budget-invalid>{en ? 'Enter whole numbers within the allowed ranges.' : 'Masukkan bilangan bulat dalam rentang yang diizinkan.'}</small>
          {/if}
          <div class="dod-actions">
            <button type="button" class="btn primary compact" data-action="dodSaveBudget" disabled={provisioned || budgetSaving || budgetInvalid || !budgetDirty} aria-busy={budgetSaving} on:click={saveBudget}>
              <Icon name={budgetSaving ? 'loader-circle' : 'check'} size={15} tone={budgetSaving ? 'dod-spin' : ''} /><span>{budgetSaving ? (en ? 'Saving…' : 'Menyimpan…') : (en ? 'Save budget limits' : 'Simpan batas anggaran')}</span>
            </button>
            <button type="button" class="btn quiet compact" data-action="dodResetBudget" disabled={budgetSaving || !budgetDirty} on:click={resetBudgetFields}>{en ? 'Reset fields' : 'Atur ulang kolom'}</button>
          </div>
        </div>
      </section>

      <details class="dod-details" data-brief-config>
        <summary><Icon name="settings" size={15} /><span>{en ? 'Draft and source details' : 'Detail draf dan sumber'}</span></summary>
        <div class="dod-details-body">
          <dl class="dod-facts">
            <dt>{en ? 'Crew Member' : 'Crew Member'}</dt><dd>{crewName || (en ? 'Unavailable' : 'Tidak tersedia')}</dd>
            <dt>{en ? 'Status' : 'Status'}</dt><dd>{session.state}</dd>
            <dt>{en ? 'Created' : 'Dibuat'}</dt><dd>{formatWhen(s.created_at, locale)}</dd>
            <dt>{en ? 'Updated' : 'Diperbarui'}</dt><dd>{formatWhen(s.updated_at, locale)}</dd>
            <dt>{en ? 'Revisions' : 'Revisi'}</dt><dd>{en ? `Conversation v${s.conversation_revision} · Brief v${s.brief_revision}` : `Percakapan v${s.conversation_revision} · Brief v${s.brief_revision}`}</dd>
            <dt>{en ? 'Starting point' : 'Titik awal'}</dt>
            <dd>{s.starting_point.kind}{s.starting_point.name ? ` · ${s.starting_point.name}` : ''}{s.starting_point.id ? ` (${s.starting_point.id})` : ''}</dd>
            <dt>{en ? 'Source content' : 'Konten sumber'}</dt>
            <dd data-source-info>{sourceInfo()}
              {#if startingPointSource(s.starting_point)?.excerpt}
                {@const src = startingPointSource(s.starting_point)!}
                <div class="dod-pill-row" style="margin:4px 0">
                  <span class="pill neutral">{en ? 'Reused (not generated)' : 'Digunakan ulang (bukan dihasilkan)'}</span>
                  <span class="pill neutral">{formatNumber(src.chars ?? 0, locale)} {en ? 'chars' : 'karakter'}</span>
                  {#if src.truncated}<span class="pill warning" data-source-truncated>{en ? 'Truncated excerpt' : 'Kutipan dipotong'}</span>{/if}
                  {#if src.digest}<span class="dod-mono">{src.digest.slice(0, 16)}…</span>{/if}
                </div>
                <!-- svelte-ignore a11y-no-noninteractive-tabindex (scrollable region must be reachable by keyboard) -->
                <pre class="dod-source-preview" data-source-excerpt role="group" tabindex="0" aria-label={en ? 'Source content' : 'Konten sumber'}>{src.excerpt}</pre>
              {/if}
            </dd>
            <dt>{en ? 'Repository intent' : 'Rencana repositori'}</dt>
            <dd>{s.repository_intent.kind}{s.repository_intent.name ? ` · ${s.repository_intent.name}` : ''} — {en ? 'intent only; nothing is created during discovery.' : 'hanya rencana; tidak ada yang dibuat selama discovery.'}</dd>
            <dt>{en ? 'Project Knowledge' : 'Pengetahuan Proyek'}</dt>
            <dd>{en ? 'Unavailable during Discovery: no Project exists yet and no dummy Project is created. Markdown/Obsidian boundaries stay unchanged.' : 'Tidak tersedia selama Discovery: belum ada Proyek dan tidak ada Proyek palsu yang dibuat. Batas Markdown/Obsidian tetap tidak berubah.'}</dd>
          </dl>
          {#if reviewError}
            <div class="dod-banner tone-danger" role="alert" data-review-error>
              <Icon name="circle-alert" size={16} /><div>
                <span>{discoveryMessage(reviewError, en)} <code class="dod-code">{reviewError}</code></span>
              </div>
            </div>
          {/if}
          <div class="dod-actions">
            <button type="button" class="btn secondary compact" data-action="dodReviewReady" disabled={reviewBusy || processing || dirty || editingLocked} aria-busy={reviewBusy} on:click={toggleReviewReady}>
              <Icon name={reviewBusy ? 'loader-circle' : s.review_ready ? 'circle-x' : 'check-check'} size={15} tone={reviewBusy ? 'dod-spin' : ''} />
              <span>{reviewBusy
                ? (en ? 'Saving…' : 'Menyimpan…')
                : s.review_ready ? (en ? 'Mark as not ready for review' : 'Tandai belum siap ditinjau') : (en ? 'Mark brief ready for review' : 'Tandai brief siap ditinjau')}</span>
            </button>
          </div>
          {#if dirty && !s.review_ready}
            <small class="dod-hint">{en ? 'Save your brief edits before marking it ready for review.' : 'Simpan suntingan brief sebelum menandainya siap ditinjau.'}</small>
          {/if}
          {#if processing}
            <small class="dod-hint">{en ? 'Wait for the current Crew turn to finish before changing review readiness.' : 'Tunggu giliran Crew saat ini selesai sebelum mengubah kesiapan tinjauan.'}</small>
          {/if}
        </div>
      </details>

      <details class="dod-details" data-brief-revisions>
        <summary>
          <Icon name="history" size={15} /><span>{en ? 'Brief revision history' : 'Riwayat revisi brief'}</span>
          <span class="pill neutral">{revisions.length}</span>
        </summary>
        <div class="dod-details-body">
          {#if revisionsError}
            <div class="dod-banner tone-danger" role="alert" data-revisions-error>
              <Icon name="circle-alert" size={16} /><div>
                <span>{discoveryMessage(revisionsError, en)} <code class="dod-code">{revisionsError}</code></span>
                <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodRetryRevisions" on:click={reloadRevisions}>{en ? 'Retry' : 'Coba lagi'}</button></div>
              </div>
            </div>
          {/if}
          {#if revisionsLoading && !revisions.length}
            <p class="dod-loading" role="status"><Icon name="loader-circle" size={15} tone="dod-spin" /><span>{en ? 'Loading revisions…' : 'Memuat revisi…'}</span></p>
          {:else if !revisions.length}
            <p class="dod-hint">{en ? 'No saved brief revisions yet.' : 'Belum ada revisi brief tersimpan.'}</p>
          {:else}
            <ol class="dod-revlist">
              {#each revisions as r (r.revision)}
                <li class="dod-rev" data-revision={r.revision}>
                  <details>
                    <summary class="dod-rev-head">
                      <b>v{r.revision}</b>
                      <span class="pill neutral">{pair(SOURCE_LABEL, r.source)}</span>
                      <span class={'pill ' + (r.status === 'current' ? 'success' : r.status === 'proposed' ? 'info' : 'neutral')}>{pair(STATUS_LABEL, r.status)}</span>
                      {#if r.owner_sections.length}<span class="pill neutral">{en ? 'Owner sections' : 'Bagian pemilik'}: {r.owner_sections.length}</span>{/if}
                      <small class="dod-muted">{formatWhen(r.created_at, locale)}</small>
                    </summary>
                    <!-- svelte-ignore a11y-no-noninteractive-tabindex (scrollable region must be reachable by keyboard) -->
                    <pre class="dod-preview" role="group" tabindex="0" aria-label={en ? `Brief revision v${r.revision}` : `Revisi brief v${r.revision}`}>{briefSummary(normalizeBrief(r.brief), en)}</pre>
                  </details>
                </li>
              {/each}
            </ol>
          {/if}
          {#if revisionsMore}
            <div class="dod-more">
              <button type="button" class="btn secondary compact" data-action="dodLoadMoreRevisions" disabled={revisionsLoading} aria-busy={revisionsLoading} on:click={loadMoreRevisions}>
                <Icon name={revisionsLoading ? 'loader-circle' : 'chevron-down'} size={15} tone={revisionsLoading ? 'dod-spin' : ''} />
                <span>{revisionsLoading ? (en ? 'Loading…' : 'Memuat…') : (en ? 'Load older revisions' : 'Muat revisi lebih lama')}</span>
              </button>
            </div>
          {/if}
        </div>
      </details>
    </div>

    <div class="dod-brief-foot">
      <small class="dod-hint" data-brief-status>
        {dirty
          ? (en ? 'Unsaved changes — not saved yet.' : 'Ada perubahan belum disimpan.')
          : current
            ? (en ? `Saved · revision v${current.revision}` : `Tersimpan · revisi v${current.revision}`)
            : (en ? 'No brief saved yet.' : 'Belum ada brief tersimpan.')}
      </small>
      <button type="button" class="btn secondary" data-action="dodDiscardBrief" disabled={!dirty || editingLocked} on:click={discard}>
        <Icon name="rotate-ccw" size={15} /><span>{en ? 'Discard changes' : 'Buang perubahan'}</span>
      </button>
      <button type="button" class="btn primary" data-action="dodSaveBrief" disabled={!dirty || editingLocked} aria-busy={saving} on:click={save}>
        <Icon name={saving ? 'loader-circle' : 'check'} size={16} tone={saving ? 'dod-spin' : ''} />
        <span>{saving ? (en ? 'Saving…' : 'Menyimpan…') : (en ? 'Save brief' : 'Simpan brief')}</span>
      </button>
      {#if current && !provisioned}
        <button type="button" class="btn primary" data-action="dodReviewCreate" disabled={dirty || editingLocked || processing || !current.brief.overview?.name?.trim()} on:click={review}>
          <Icon name="list-checks" size={16} /><span>{en ? 'Review and create' : 'Tinjau dan buat'}</span>
        </button>
      {/if}
    </div>
  {/if}
</div>
