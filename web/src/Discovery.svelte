<script lang="ts">
  // Project Discovery workspace (#226 Slice B): full-screen dialog opened from the existing Create Project action.
  // Every state comes from the real /api/v1/discovery APIs; opening or restoring a draft never launches inference.
  import { onDestroy, onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import DiscoverySetup from './DiscoverySetup.svelte';
  import DiscoveryDrafts from './DiscoveryDrafts.svelte';
  import DiscoveryConversation from './DiscoveryConversation.svelte';
  import DiscoveryBrief from './DiscoveryBrief.svelte';
  import DiscoveryReview from './DiscoveryReview.svelte';
  import { listTemplates, type Project, type TemplateItem } from './lib/api/auth';
  import {
    crewSkills, defaultSetupDraft, discoveryMessage, discoveryProblem, formatNumber, formatWhen,
    getDiscoveryBrief, getDiscoverySession, listDiscoveryCrew, listDiscoveryEvents, listDiscoveryMessages,
    listDiscoveryRevisions, listDiscoverySessions, mergeMessages, newClientId, readStored, readStoredString,
    remaining, stateLabel, stateTone, writeStored, cancelDiscoveryTurn, createDiscoverySession,
    deleteDiscoverySession, retryDiscoveryTurn, sendDiscoveryMessage,
    type DiscoveryConfig, type DiscoveryCrew, type DiscoveryEvent, type DiscoveryMessage,
    type DiscoverySessionSummary, type DiscoverySessionView, type ProjectBriefRevision, type ProjectBriefView,
    type SetupDraft,
  } from './lib/api/discovery';

  export let locale: 'en' | 'id';
  export let theme: 'dark' | 'light';
  export let toggleTheme: () => void;
  export let toggleLocale: () => void;
  export let projects: Project[] = [];
  export let navigate: (key: string) => void;
  export let close: () => void;
  export let manual: () => void;
  export let resumeLast = false;
  export let openId = '';
  export let openProject: (projectId: string) => Promise<void>;

  $: en = locale === 'en';
  let dialog: HTMLDialogElement;
  let confirm: ConfirmDialog;

  type Tab = 'setup' | 'drafts' | 'session';
  let tab: Tab = 'setup';
  let pane: 'chat' | 'brief' = 'chat';
  let reviewing = false;

  // ---- Setup / dependencies ----
  let crew: DiscoveryCrew[] = [];
  let crewLoading = false;
  let crewError = '';
  let crewReady = false;
  let templates: TemplateItem[] = [];
  let templatesLoading = false;
  let templatesError = '';
  let templatesReady = false;
  let setupDraft: SetupDraft = defaultSetupDraft();
  let setupKey = 0;
  let creating = false;
  let setupError = '';

  // ---- Drafts ----
  let drafts: DiscoverySessionSummary[] = [];
  let draftsLoading = false;
  let draftsLoaded = false;
  let draftsError = '';
  let draftsMore = false;
  let draftsLoadingMore = false;

  // ---- Current session ----
  let sessionId = '';
  let session: DiscoverySessionView | null = null;
  let sessionLoading = false;
  let sessionError = '';
  let sessionToken = 0;
  let messages: DiscoveryMessage[] = [];
  let messagesLoading = false;
  let messagesError = '';
  let olderLoading = false;
  let hasOlder = false;
  let eventsByTurn: Record<string, DiscoveryEvent[]> = {};
  let eventsLoading: Record<string, boolean> = {};
  let eventsErrors: Record<string, string> = {};
  let brief: ProjectBriefView | null = null;
  let briefLoading = false;
  let briefError = '';
  let revisions: ProjectBriefRevision[] = [];
  let revisionsMore = false;
  let revisionsLoading = false;
  let revisionsError = '';
  let sending = false;
  let cancelling = false;
  let retrying = false;
  let chatError = '';
  let chatErrorField = '';

  let pollTimer: ReturnType<typeof setTimeout> | undefined;
  let pollFails = 0;

  function oldestSeq(list: DiscoveryMessage[]): number {
    return list.length ? list[0]!.seq : 0;
  }

  $: activeCrewName = crew.find(c => c.id === session?.session.crew_id)?.name
    || session?.latest_turn?.crew_name || '';

  // ---- Setup load/sanitize/persist ----
  function coerceSetup(raw: unknown): SetupDraft {
    const d = defaultSetupDraft();
    if (!raw || typeof raw !== 'object') return d;
    const o = raw as Record<string, unknown>;
    d.crewId = typeof o.crewId === 'string' ? o.crewId : '';
    d.title = typeof o.title === 'string' ? o.title.slice(0, 120) : '';
    d.skillIds = Array.isArray(o.skillIds) ? o.skillIds.filter((x): x is string => typeof x === 'string') : [];
    d.startingKind = o.startingKind === 'template' || o.startingKind === 'project' ? o.startingKind : 'blank';
    d.templateId = typeof o.templateId === 'string' ? o.templateId : '';
    d.projectId = typeof o.projectId === 'string' ? o.projectId : '';
    d.repoKind = o.repoKind === 'existing' || o.repoKind === 'new' ? o.repoKind : 'none';
    d.repoName = typeof o.repoName === 'string' ? o.repoName : '';
    return d;
  }
  function activeProjects(): Project[] {
    return projects.filter(p => !p.archived_at && p.status !== 'archived');
  }
  function sanitizeSetup(d: SetupDraft): SetupDraft {
    let next: SetupDraft = { ...d, skillIds: [...d.skillIds] };
    if (crewReady) {
      const c = crew.find(x => x.id === next.crewId);
      if (!c) next = { ...next, crewId: '', skillIds: [] };
      else {
        const allowed = new Set(crewSkills(c).filter(k => k.enabled).map(k => k.id));
        next = { ...next, skillIds: next.skillIds.filter(id => allowed.has(id)) };
      }
    }
    if (templatesReady && next.startingKind === 'template' && !templates.some(t => t.id === next.templateId)) {
      next = { ...next, startingKind: 'blank', templateId: '' };
    }
    if (next.startingKind === 'project' && !activeProjects().some(p => p.id === next.projectId)) {
      next = { ...next, startingKind: 'blank', projectId: '' };
    }
    if (next.repoKind === 'none') next = { ...next, repoName: '' };
    return next;
  }
  function applySanitized() {
    const next = sanitizeSetup(setupDraft);
    if (JSON.stringify(next) !== JSON.stringify(setupDraft)) {
      setupDraft = next;
      setupKey++;
      writeStored('crewbit.discovery.setup', next);
    }
  }
  async function loadCrew() {
    if (crewLoading) return;
    crewLoading = true;
    crewError = '';
    try {
      const res = await listDiscoveryCrew();
      crew = res.items;
      crewReady = true;
      applySanitized();
    } catch (e) {
      crewError = discoveryProblem(e).code;
    } finally {
      crewLoading = false;
    }
  }
  async function loadTemplates() {
    if (templatesLoading) return;
    templatesLoading = true;
    templatesError = '';
    try {
      templates = await listTemplates();
      templatesReady = true;
      applySanitized();
    } catch (e) {
      templatesError = discoveryProblem(e).code;
    } finally {
      templatesLoading = false;
    }
  }
  function onSetupChange(d: SetupDraft) {
    setupDraft = d;
    writeStored('crewbit.discovery.setup', d);
  }
  async function createDraft() {
    if (creating) return;
    const d = setupDraft;
    if (!d.crewId) return;
    creating = true;
    setupError = '';
    const config: DiscoveryConfig = {
      crew_id: d.crewId,
      title: d.title.trim(),
      skill_ids: d.skillIds,
      starting_point: d.startingKind === 'template'
        ? { kind: 'template', id: d.templateId }
        : d.startingKind === 'project' ? { kind: 'project', id: d.projectId } : { kind: 'blank' },
      repository_intent: d.repoKind === 'none' ? { kind: 'none' } : { kind: d.repoKind, name: d.repoName.trim() },
    };
    try {
      const created = await createDiscoverySession(config);
      setupDraft = defaultSetupDraft();
      setupKey++;
      writeStored('crewbit.discovery.setup', null);
      creating = false;
      await openSession(created.id, created.title);
      void refreshDraftsSilent();
    } catch (e) {
      setupError = discoveryProblem(e).code;
      creating = false;
    }
  }

  // ---- Drafts ----
  async function loadDrafts(append = false) {
    if (append) {
      if (draftsLoadingMore || !draftsMore) return;
      draftsLoadingMore = true;
    } else {
      if (draftsLoading) return;
      draftsLoading = true;
    }
    draftsError = '';
    try {
      const offset = append ? drafts.length : 0;
      const res = await listDiscoverySessions(offset, 20);
      if (append) drafts = [...drafts, ...res.items];
      else {
        drafts = res.items;
        draftsLoaded = true;
      }
      draftsMore = res.items.length >= 20;
    } catch (e) {
      draftsError = discoveryProblem(e).code;
    } finally {
      draftsLoading = false;
      draftsLoadingMore = false;
    }
  }
  async function refreshDraftsSilent() {
    if (!draftsLoaded) return;
    const limit = Math.min(100, Math.max(20, drafts.length));
    try {
      const res = await listDiscoverySessions(0, limit);
      if (!draftsLoaded) return;
      drafts = res.items;
      draftsMore = res.items.length >= limit;
    } catch {
      // Silent refresh keeps the currently shown real state when the background read fails.
    }
  }
  async function removeDraft(item: DiscoverySessionSummary) {
    const title = item.title.trim() || (en ? 'Untitled discovery draft' : 'Draf discovery tanpa judul');
    const ok = await confirm.ask({
      title: en ? 'Delete discovery draft?' : 'Hapus draf discovery?',
      danger: true,
      confirm: en ? 'Delete draft' : 'Hapus draf',
      busyLabel: en ? 'Deleting…' : 'Menghapus…',
      lines: [
        en
          ? `“${title}” will be permanently deleted together with its conversation and brief revisions. This cannot be undone.`
          : `“${title}” akan dihapus permanen bersama percakapan dan revisi brief-nya. Tindakan ini tidak dapat dibatalkan.`,
        en
          ? 'Only this discovery draft is deleted. No Project, repository or Crew Member is affected.'
          : 'Hanya draf discovery ini yang dihapus. Tidak ada Proyek, repositori, atau Crew Member yang terpengaruh.',
      ],
      action: async () => {
        try {
          const latest = await getDiscoverySession(item.id);
          await deleteDiscoverySession(item.id, latest.session.row_version);
        } catch (e) {
          const code = discoveryProblem(e).code;
          throw new Error(`${discoveryMessage(code, en)} (${code})`, { cause: e });
        }
      },
    });
    if (!ok) return;
    if (sessionId === item.id) {
      clearSession();
      if (tab === 'session') tab = 'drafts';
    }
    if (readStoredString('crewbit.discovery.last') === item.id) {
      writeStored('crewbit.discovery.last', null);
      writeStored('crewbit.discovery.last.title', null);
    }
    drafts = drafts.filter(d => d.id !== item.id);
    void refreshDraftsSilent();
  }

  // ---- Session opening / refresh / polling ----
  function stopPoll() {
    if (pollTimer !== undefined) {
      clearTimeout(pollTimer);
      pollTimer = undefined;
    }
  }
  function schedulePoll(token: number) {
    if (token !== sessionToken) return;
    if (pollTimer !== undefined) clearTimeout(pollTimer);
    pollTimer = setTimeout(() => {
      pollTimer = undefined;
      void pollOnce(token);
    }, 1500);
  }
  function clearSession() {
    stopPoll();
    sessionToken++;
    reviewing = false;
    sessionId = '';
    session = null;
    sessionLoading = false;
    sessionError = '';
    messages = [];
    messagesLoading = false;
    messagesError = '';
    olderLoading = false;
    hasOlder = false;
    eventsByTurn = {};
    eventsLoading = {};
    eventsErrors = {};
    brief = null;
    briefLoading = false;
    briefError = '';
    revisions = [];
    revisionsMore = false;
    revisionsLoading = false;
    revisionsError = '';
    sending = false;
    cancelling = false;
    retrying = false;
    chatError = '';
    chatErrorField = '';
    pollFails = 0;
  }
  async function openSession(id: string, titleHint = '') {
    clearSession();
    const token = ++sessionToken;
    sessionId = id;
    tab = 'session';
    pane = 'chat';
    sessionLoading = true;
    messagesLoading = true;
    briefLoading = true;
    revisionsLoading = true;
    const sid = id;
    const [v, b, r, m] = await Promise.allSettled([
      getDiscoverySession(sid),
      getDiscoveryBrief(sid),
      listDiscoveryRevisions(sid),
      listDiscoveryMessages(sid, undefined, 100),
    ]);
    if (token !== sessionToken || sid !== sessionId) return;
    sessionLoading = false;
    briefLoading = false;
    revisionsLoading = false;
    messagesLoading = false;
    if (v.status === 'fulfilled') {
      session = v.value;
      writeStored('crewbit.discovery.last', sid);
      writeStored('crewbit.discovery.last.title', v.value.session.title || titleHint || '');
    } else {
      const p = discoveryProblem(v.reason);
      sessionError = p.code;
      if (p.status === 404 || p.code === 'NOT_FOUND') {
        if (readStoredString('crewbit.discovery.last') === sid) {
          writeStored('crewbit.discovery.last', null);
          writeStored('crewbit.discovery.last.title', null);
        }
      }
    }
    if (b.status === 'fulfilled') {
      brief = b.value;
      briefError = '';
    } else {
      briefError = discoveryProblem(b.reason).code;
    }
    if (r.status === 'fulfilled') {
      revisions = r.value.items;
      revisionsMore = r.value.items.length >= 20;
    } else {
      revisionsError = discoveryProblem(r.reason).code;
    }
    if (m.status === 'fulfilled') {
      messages = m.value.items.slice().sort((a, b) => a.seq - b.seq);
      hasOlder = oldestSeq(messages) > 1;
      messagesError = '';
    } else {
      messagesError = discoveryProblem(m.reason).code;
    }
    if (session?.state === 'processing') {
      pollFails = 0;
      schedulePoll(token);
    }
  }
  async function pollOnce(token: number) {
    if (token !== sessionToken || !sessionId) return;
    const sid = sessionId;
    try {
      const view = await getDiscoverySession(sid);
      if (token !== sessionToken || sid !== sessionId) return;
      pollFails = 0;
      session = view;
      if (view.state === 'processing') {
        schedulePoll(token);
        return;
      }
      await refreshAfterTurn(token);
    } catch (e) {
      if (token !== sessionToken || sid !== sessionId) return;
      pollFails += 1;
      if (pollFails <= 5) schedulePoll(token);
      else chatError = discoveryProblem(e).code;
    }
  }
  async function refreshAfterTurn(token: number) {
    if (token !== sessionToken || !sessionId) return;
    const sid = sessionId;
    const [v, m, b] = await Promise.allSettled([
      getDiscoverySession(sid),
      listDiscoveryMessages(sid, undefined, 100),
      getDiscoveryBrief(sid),
    ]);
    if (token !== sessionToken || sid !== sessionId) return;
    if (v.status === 'fulfilled') session = v.value;
    if (m.status === 'fulfilled') {
      messages = mergeMessages(messages, m.value.items);
      hasOlder = oldestSeq(messages) > 1;
      messagesError = '';
    } else {
      messagesError = discoveryProblem(m.reason).code;
    }
    if (b.status === 'fulfilled') {
      brief = b.value;
      briefError = '';
      void reloadRevisions();
    } else {
      briefError = discoveryProblem(b.reason).code;
    }
    if (session?.state === 'processing') schedulePoll(token);
    else pollFails = 0;
    void refreshDraftsSilent();
  }
  async function refreshAfterAction(token: number) {
    if (token !== sessionToken || !sessionId) return;
    const sid = sessionId;
    try {
      const [v, m] = await Promise.all([
        getDiscoverySession(sid),
        listDiscoveryMessages(sid, undefined, 100),
      ]);
      if (token !== sessionToken || sid !== sessionId) return;
      pollFails = 0;
      session = v;
      messages = mergeMessages(messages, m.items);
      hasOlder = oldestSeq(messages) > 1;
      messagesError = '';
      if (v.state === 'processing') schedulePoll(token);
      else await refreshAfterTurn(token);
      void refreshDraftsSilent();
    } catch {
      if (token !== sessionToken || sid !== sessionId) return;
      // The server accepted the action; keep reading real state shortly instead of guessing.
      schedulePoll(token);
    }
  }
  async function refreshSession(): Promise<DiscoverySessionView | null> {
    if (!sessionId) return null;
    const sid = sessionId;
    const token = sessionToken;
    try {
      const view = await getDiscoverySession(sid);
      if (sid !== sessionId || token !== sessionToken) return null;
      session = view;
      return view;
    } catch {
      return null;
    }
  }
  function applyBrief(view: ProjectBriefView) {
    brief = view;
    briefError = '';
    void reloadRevisions();
    void refreshSession();
    void refreshDraftsSilent();
  }
  function applySession(view: DiscoverySessionView) {
    session = view;
    void refreshDraftsSilent();
  }
  async function retryBrief() {
    if (!sessionId) return;
    const sid = sessionId;
    const token = sessionToken;
    briefLoading = true;
    briefError = '';
    try {
      const view = await getDiscoveryBrief(sid);
      if (sid !== sessionId || token !== sessionToken) return;
      briefLoading = false;
      brief = view;
      briefError = '';
      void reloadRevisions();
      void refreshDraftsSilent();
    } catch (e) {
      if (sid !== sessionId || token !== sessionToken) return;
      briefLoading = false;
      briefError = discoveryProblem(e).code;
    }
  }
  async function reloadRevisions() {
    if (!sessionId) return;
    const sid = sessionId;
    const token = sessionToken;
    revisionsLoading = true;
    revisionsError = '';
    try {
      const res = await listDiscoveryRevisions(sid);
      if (sid !== sessionId || token !== sessionToken) return;
      revisions = res.items;
      revisionsMore = res.items.length >= 20;
      revisionsLoading = false;
    } catch (e) {
      if (sid !== sessionId || token !== sessionToken) return;
      revisionsError = discoveryProblem(e).code;
      revisionsLoading = false;
    }
  }
  async function loadMoreRevisions() {
    if (!sessionId || revisionsLoading || !revisionsMore || !revisions.length) return;
    const sid = sessionId;
    const token = sessionToken;
    const before = revisions[revisions.length - 1]!.revision;
    revisionsLoading = true;
    revisionsError = '';
    try {
      const res = await listDiscoveryRevisions(sid, before);
      if (sid !== sessionId || token !== sessionToken) return;
      const known = new Set(revisions.map(r => r.revision));
      revisions = [...revisions, ...res.items.filter(r => !known.has(r.revision))];
      revisionsMore = res.items.length >= 20;
      revisionsLoading = false;
    } catch (e) {
      if (sid !== sessionId || token !== sessionToken) return;
      revisionsError = discoveryProblem(e).code;
      revisionsLoading = false;
    }
  }

  // ---- Conversation actions ----
  async function send(content: string, intent: 'chat' | 'brief'): Promise<boolean> {
    if (!session || sending || cancelling || retrying || session.state === 'processing') return false;
    const sid = sessionId;
    const token = sessionToken;
    sending = true;
    chatError = '';
    chatErrorField = '';
    try {
      await sendDiscoveryMessage(sid, {
        content,
        client_id: newClientId(),
        conversation_revision: session.session.conversation_revision,
        intent,
      });
    } catch (e) {
      if (sid === sessionId && token === sessionToken) {
        const p = discoveryProblem(e);
        chatError = p.code;
        chatErrorField = p.field;
        if (p.code === 'CONVERSATION_CHANGED') void refreshAfterTurn(token);
        sending = false;
      }
      return false;
    }
    await refreshAfterAction(token);
    if (sid === sessionId && token === sessionToken) sending = false;
    return true;
  }
  async function retryTurn(turnId: string) {
    if (!session || retrying || sending || session.state === 'processing') return;
    const sid = sessionId;
    const token = sessionToken;
    retrying = true;
    chatError = '';
    chatErrorField = '';
    try {
      await retryDiscoveryTurn(sid, turnId);
    } catch (e) {
      if (sid === sessionId && token === sessionToken) {
        const p = discoveryProblem(e);
        chatError = p.code;
        chatErrorField = p.field;
        if (p.code === 'CONVERSATION_CHANGED' || p.code === 'RETRY_NOT_ELIGIBLE' || p.code === 'REVISION_CONFLICT') {
          void refreshAfterTurn(token);
        }
        retrying = false;
      }
      return;
    }
    await refreshAfterAction(token);
    if (sid === sessionId && token === sessionToken) retrying = false;
  }
  async function cancelTurn() {
    if (!session || cancelling) return;
    const sid = sessionId;
    const token = sessionToken;
    cancelling = true;
    chatError = '';
    try {
      await cancelDiscoveryTurn(sid);
      await refreshAfterAction(token);
    } catch (e) {
      if (sid === sessionId && token === sessionToken) {
        const p = discoveryProblem(e);
        chatError = p.code;
        chatErrorField = p.field;
      }
    } finally {
      if (sid === sessionId && token === sessionToken) cancelling = false;
    }
  }
  async function loadOlder() {
    if (!sessionId || olderLoading || !hasOlder || !messages.length) return;
    const sid = sessionId;
    const token = sessionToken;
    const before = messages[0]!.seq;
    olderLoading = true;
    messagesError = '';
    try {
      const res = await listDiscoveryMessages(sid, before, 100);
      if (sid !== sessionId || token !== sessionToken) return;
      messages = mergeMessages(messages, res.items);
      hasOlder = oldestSeq(messages) > 1;
      olderLoading = false;
    } catch (e) {
      if (sid !== sessionId || token !== sessionToken) return;
      messagesError = discoveryProblem(e).code;
      olderLoading = false;
    }
  }
  async function reloadMessages() {
    if (!sessionId) return;
    const sid = sessionId;
    const token = sessionToken;
    messagesLoading = true;
    messagesError = '';
    try {
      const res = await listDiscoveryMessages(sid, undefined, 100);
      if (sid !== sessionId || token !== sessionToken) return;
      messages = messages.length ? mergeMessages(messages, res.items) : res.items.slice().sort((a, b) => a.seq - b.seq);
      hasOlder = oldestSeq(messages) > 1;
      messagesLoading = false;
    } catch (e) {
      if (sid !== sessionId || token !== sessionToken) return;
      messagesError = discoveryProblem(e).code;
      messagesLoading = false;
    }
  }
  async function loadEvents(turnId: string) {
    if (!sessionId || eventsLoading[turnId] || eventsByTurn[turnId]) return;
    const sid = sessionId;
    const token = sessionToken;
    eventsLoading = { ...eventsLoading, [turnId]: true };
    eventsErrors = { ...eventsErrors, [turnId]: '' };
    try {
      const res = await listDiscoveryEvents(sid, turnId);
      if (sid !== sessionId || token !== sessionToken) return;
      eventsByTurn = { ...eventsByTurn, [turnId]: res.items };
      eventsLoading = { ...eventsLoading, [turnId]: false };
    } catch (e) {
      if (sid !== sessionId || token !== sessionToken) return;
      eventsErrors = { ...eventsErrors, [turnId]: discoveryProblem(e).code };
      eventsLoading = { ...eventsLoading, [turnId]: false };
    }
  }

  // ---- Dialog lifecycle / navigation ----
  function shutdown() {
    stopPoll();
    sessionToken++;
    if (dialog?.open) dialog.close();
  }
  function closeDialog() {
    shutdown();
    close();
  }
  function openConfig(key: 'agents' | 'integrations') {
    shutdown();
    close();
    navigate(key);
  }
  function openManual() {
    shutdown();
    close();
    manual();
  }
  function goTab(next: Tab) {
    if (next === 'session' && !sessionId) return;
    tab = next;
    if (next === 'setup') {
      if (!crewReady && !crewLoading && !crewError) void loadCrew();
      if (!templatesReady && !templatesLoading && !templatesError) void loadTemplates();
    }
    if (next === 'drafts') {
      if (!draftsLoaded && !draftsLoading) void loadDrafts(false);
    }
  }
  function startNewDraftFromSession() {
    clearSession();
    tab = 'setup';
  }
  onMount(() => {
    dialog.showModal();
    const last = readStoredString('crewbit.discovery.last');
    setupDraft = sanitizeSetup(coerceSetup(readStored<unknown>('crewbit.discovery.setup', null)));
    setupKey++;
    void loadCrew();
    void loadTemplates();
    if (openId) {
      void openSession(openId);
    } else if (resumeLast && last) {
      void openSession(last);
    } else {
      tab = 'setup';
    }
    // No inference is launched here: only read-only lists (Crew, Templates, and the restored draft) are fetched.
  });
  onDestroy(() => {
    stopPoll();
    sessionToken++;
  });
</script>

<dialog class="dod" bind:this={dialog} aria-labelledby="dod-title" data-discovery
  on:cancel|preventDefault={closeDialog}>
  <header class="dod-head">
    <div class="dod-brand">
      <span class="tile-icon mint"><Icon name="sparkles" size={20} /></span>
      <div class="dod-brand-text">
        <h2 id="dod-title">{en ? 'Project Discovery' : 'Discovery Proyek'}</h2>
        <small class="dod-muted dod-truncate">{en
          ? 'Shape a Project Brief with a Crew Member before the Project exists'
          : 'Susun Project Brief dengan Crew Member sebelum Proyek ada'}</small>
      </div>
    </div>
    <div class="dod-tabs" role="tablist" aria-label={en ? 'Discovery sections' : 'Bagian discovery'}>
      <button type="button" role="tab" class="dod-tab" id="dod-tab-setup" aria-selected={tab === 'setup'} aria-controls="dod-panel-setup"
        data-tab="setup" on:click={() => goTab('setup')}>
        <Icon name="plus" size={15} /><span>{en ? 'New draft' : 'Draf baru'}</span>
      </button>
      <button type="button" role="tab" class="dod-tab" id="dod-tab-drafts" aria-selected={tab === 'drafts'} aria-controls="dod-panel-drafts"
        data-tab="drafts" on:click={() => goTab('drafts')}>
        <Icon name="history" size={15} /><span>{en ? 'Saved drafts' : 'Draf tersimpan'}</span>
        {#if draftsLoaded}<span class="pill neutral count">{drafts.length}</span>{/if}
      </button>
      {#if sessionId}
        <button type="button" role="tab" class="dod-tab" id="dod-tab-session" aria-selected={tab === 'session'} aria-controls="dod-panel-session"
          data-tab="session" on:click={() => goTab('session')}>
          <Icon name="message-square" size={15} /><span>{en ? 'Current draft' : 'Draf saat ini'}</span>
          {#if session?.state === 'processing'}<span class="dod-dot" aria-label={en ? 'Processing' : 'Sedang diproses'}></span>{/if}
        </button>
      {/if}
    </div>
    <div class="dod-head-actions">
      <button type="button" class="ib" data-action="dodTheme" aria-label={theme === 'dark' ? (en ? 'Light theme' : 'Tema terang') : (en ? 'Dark theme' : 'Tema gelap')}
        title={theme === 'dark' ? (en ? 'Light theme' : 'Tema terang') : (en ? 'Dark theme' : 'Tema gelap')} on:click={toggleTheme}>
        <Icon name={theme === 'dark' ? 'sun' : 'moon'} size={19} />
      </button>
      <button type="button" class="lang-direct" data-action="dodLocale" aria-label={en ? `Switch to Bahasa Indonesia · ${locale.toUpperCase()}` : `Ganti ke English · ${locale.toUpperCase()}`}
        title={en ? 'Switch to Bahasa Indonesia' : 'Ganti ke English'} on:click={toggleLocale}>
        <Icon name="globe" size={16} /><span>{locale.toUpperCase()}</span>
      </button>
      <DialogClose {en} />
    </div>
  </header>

  <div class="dod-body">
    {#if tab === 'setup'}
      <div class="dod-body" id="dod-panel-setup" role="tabpanel" aria-labelledby="dod-tab-setup" data-discovery-setup-pane>
        {#key setupKey}
          <DiscoverySetup {locale} {crew} {crewLoading} {crewError} {templates} {templatesLoading} {templatesError}
            {projects} initial={setupDraft} change={onSetupChange} {creating} error={setupError}
            retryCrew={() => { crewReady = false; crewError = ''; void loadCrew(); }}
            retryTemplates={() => { templatesReady = false; templatesError = ''; void loadTemplates(); }}
            openCrew={() => openConfig('agents')} openIntegrations={() => openConfig('integrations')}
            manual={openManual} submit={createDraft} />
        {/key}
      </div>
    {:else if tab === 'drafts'}
      <div class="dod-body" id="dod-panel-drafts" role="tabpanel" aria-labelledby="dod-tab-drafts" data-discovery-drafts-pane>
        <DiscoveryDrafts {locale} items={drafts} loading={draftsLoading} loaded={draftsLoaded} error={draftsError}
          loadingMore={draftsLoadingMore} more={draftsMore}
          open={item => { void openSession(item.id); }} remove={removeDraft}
          retry={() => void loadDrafts(false)} loadMore={() => void loadDrafts(true)}
          newDraft={() => goTab('setup')} refresh={() => void loadDrafts(false)} />
      </div>
    {/if}

    {#if sessionId}
      <div class="dod-body" class:dod-hidden={tab !== 'session'} id="dod-panel-session" role="tabpanel" aria-labelledby="dod-tab-session" data-discovery-session-pane>
        {#if sessionLoading && !session}
          <div class="dod-scroll">
            <p class="dod-loading" role="status"><Icon name="loader-circle" size={17} tone="dod-spin" /><span>{en ? 'Opening saved draft (read only; no inference starts)…' : 'Membuka draf tersimpan (hanya baca; tidak ada inferensi)…'}</span></p>
          </div>
        {:else if sessionError && !session}
          <div class="dod-scroll">
            <div class="dod-wrap">
              <div class="dod-banner tone-danger" role="alert" data-session-error>
                <Icon name="circle-alert" size={17} /><div>
                  <strong>{en ? 'This draft could not be opened.' : 'Draf ini tidak dapat dibuka.'}</strong>
                  <span>{discoveryMessage(sessionError, en)} <code class="dod-code">{sessionError}</code></span>
                  <div class="dod-actions">
                    <button type="button" class="btn secondary compact" data-action="dodRetrySession" on:click={() => void openSession(sessionId)}>{en ? 'Retry' : 'Coba lagi'}</button>
                    <button type="button" class="btn primary compact" data-action="dodSessionNewDraft" on:click={startNewDraftFromSession}>{en ? 'Start a new draft' : 'Mulai draf baru'}</button>
                  </div>
                </div>
              </div>
            </div>
          </div>
        {:else if session}
          {#if reviewing}
            <DiscoveryReview {locale} {sessionId} {session} {brief} {openProject}
              back={() => { reviewing = false; }} refresh={() => { void retryBrief(); void refreshSession(); }} />
          {/if}
          <div class="dod-session" class:dod-hidden={reviewing} data-discovery-session>
            <div class="dod-session-head">
              <div class="dod-session-title">
                <h3 data-session-title>{session.session.title.trim() || (en ? 'Untitled discovery draft' : 'Draf discovery tanpa judul')}</h3>
                <span class={'pill ' + stateTone(session.state)} data-session-state={session.state}>{stateLabel(session.state, en)}</span>
                {#if session.session.review_ready}<span class="pill success" data-session-review-ready>{en ? 'Ready for review' : 'Siap ditinjau'}</span>{/if}
              </div>
              <div class="dod-usage">
                <span class="pill neutral" data-session-crew><Icon name="bot" size={13} /> {activeCrewName || (en ? 'Crew Member' : 'Crew Member')}</span>
                <span class="pill neutral" data-session-brief-rev>{en ? 'Brief' : 'Brief'} v{session.session.brief_revision}</span>
                <span class="pill neutral" data-session-usage>{en ? 'Turns' : 'Giliran'} {formatNumber(session.budget.used_turns, locale)}/{formatNumber(session.budget.max_turns, locale)} · {formatNumber(session.budget.used_tokens, locale)}/{formatNumber(session.budget.max_tokens, locale)} {en ? 'tokens' : 'token'} · {formatNumber(remaining(session.budget.max_turns, session.budget.used_turns), locale)} {en ? 'left' : 'tersisa'}</span>
                <small class="dod-muted">{en ? 'Updated' : 'Diperbarui'} {formatWhen(session.session.updated_at, locale)}</small>
              </div>
            </div>
            {#if session.state === 'provisioned'}
              <div class="dod-banner tone-success" data-session-provisioned role="status">
                <Icon name="check-check" size={17} /><div>
                  <span>{en ? 'This draft created a Project. Its conversation and brief are kept as read-only history.' : 'Draf ini sudah membuat Proyek. Percakapan dan brief-nya disimpan sebagai riwayat hanya baca.'}</span>
                  <div class="dod-actions"><button type="button" class="btn primary compact" data-action="dodProjectStatus" on:click={() => reviewing = true}><Icon name="arrow-right" size={15} /><span>{en ? 'Project status' : 'Status Proyek'}</span></button></div>
                </div>
              </div>
            {/if}
            <div class="dod-pane-switch" role="group" aria-label={en ? 'Switch pane' : 'Ganti panel'}>
              <button type="button" class="dod-seg" data-action="dodPaneChat" aria-pressed={pane === 'chat'} on:click={() => pane = 'chat'}>
                <Icon name="message-square" size={15} /><span>{en ? 'Conversation' : 'Percakapan'}</span>
              </button>
              <button type="button" class="dod-seg" data-action="dodPaneBrief" aria-pressed={pane === 'brief'} on:click={() => pane = 'brief'}>
                <Icon name="file-text" size={15} /><span>{en ? 'Project Brief' : 'Project Brief'}</span>
              </button>
            </div>
            <div class="dod-split">
              <section class="dod-pane" data-pane="chat" data-active={pane === 'chat'} aria-label={en ? 'Conversation' : 'Percakapan'}>
                <div class="dod-pane-head">
                  <h3 class="dod-pane-title"><Icon name="message-square" size={16} /><span>{en ? 'Conversation' : 'Percakapan'}</span></h3>
                  <small class="dod-muted">{en ? 'Real Crew turns only; nothing is simulated' : 'Hanya giliran Crew nyata; tidak ada simulasi'}</small>
                </div>
                <DiscoveryConversation {locale} {session} crewName={activeCrewName} {messages} {messagesLoading} {messagesError}
                  {olderLoading} {hasOlder} events={eventsByTurn} eventLoading={eventsLoading} eventErrors={eventsErrors}
                  errorCode={chatError} errorField={chatErrorField} {sending} {cancelling} {retrying}
                  send={send} cancel={cancelTurn} retry={retryTurn} loadOlder={loadOlder} loadEvents={loadEvents}
                  retryMessages={reloadMessages} clearError={() => { chatError = ''; chatErrorField = ''; }} />
              </section>
              <section class="dod-pane" data-pane="brief" data-active={pane === 'brief'} aria-label={en ? 'Project Brief' : 'Project Brief'}>
                <div class="dod-pane-head">
                  <h3 class="dod-pane-title"><Icon name="file-text" size={16} /><span>{en ? 'Project Brief' : 'Project Brief'}</span></h3>
                  <small class="dod-muted">{session.state === 'provisioned' ? (en ? 'Read only; kept with the Project' : 'Hanya baca; disimpan bersama Proyek') : (en ? 'Editable; owner edits are never overwritten silently' : 'Dapat disunting; suntingan pemilik tidak pernah ditimpa diam-diam')}</small>
                </div>
                {#key sessionId}
                  <DiscoveryBrief {locale} {sessionId} {session} crewName={activeCrewName} {brief} {briefLoading} {briefError}
                    {revisions} {revisionsMore} {revisionsLoading} {revisionsError}
                    {applyBrief} {applySession} retryBrief={retryBrief} reloadRevisions={reloadRevisions}
                    loadMoreRevisions={loadMoreRevisions} refreshSession={refreshSession} review={() => { reviewing = true; }} />
                {/key}
              </section>
            </div>
          </div>
        {/if}
      </div>
    {/if}
  </div>
  <ConfirmDialog {en} bind:this={confirm} />
</dialog>
