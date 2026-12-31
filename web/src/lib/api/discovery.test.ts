import { afterEach, describe, expect, it, vi } from 'vitest';
import { AuthApiError, clearAuthMemory } from './auth';
import {
  BRIEF_SECTIONS, DEFAULT_MAX_REQUESTS, DEFAULT_MAX_TOKENS, DEFAULT_MAX_TURNS,
  acceptDiscoveryProposal, briefDirty, briefSectionText, briefSummary, cleanBrief, cloneBrief,
  createDiscoverySession, crewReadinessState, crewSkills, decisionLabel, defaultSetupDraft, deleteDiscoverySession,
  discoveryMessage, discoveryProblem, emptyBrief, formatNumber, getDiscoveryBrief, integrationKind,
  integrationName, isConflictCode, listDiscoveryCrew, listDiscoveryEvents, listDiscoveryMessages,
  listDiscoveryRevisions, listDiscoverySessions, mergeMessages, newClientId, normalizeBrief, normalizedConfig,
  planningBoundary, priorityLabel, readStored, readStoredString, relevantSkillNames, remaining, repoNameValid,
  saveDiscoveryBrief, sectionLabel, setDiscoveryBudget, sourceLimitationLabel, startingPointSource, stateLabel,
  stateTone, toBriefPayload, updateDiscoverySession, writeStored,
  type DiscoveryCrew, type DiscoveryMessage, type DiscoverySession,
} from './discovery';

afterEach(() => { vi.restoreAllMocks(); clearAuthMemory(); vi.unstubAllGlobals(); });

function jsonResponse(body: unknown, status = 200) {
  return new Response(status === 204 ? null : JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
}

function installStorage() {
  const map = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => map.get(k) ?? null,
    setItem: (k: string, v: string) => { map.set(k, v); },
    removeItem: (k: string) => { map.delete(k); },
  });
  return map;
}

describe('discovery client endpoints', () => {
  it('uses the real owner routes, encodes ids and bounds queries', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => jsonResponse({ items: [] }));
    await listDiscoveryCrew();
    await listDiscoverySessions(20, 10);
    await getDiscoveryBrief('a/b');
    await listDiscoveryMessages('s 1', 5, 100);
    await listDiscoveryMessages('s 1');
    await listDiscoveryEvents('s1', 't/1');
    await listDiscoveryRevisions('s1');
    await listDiscoveryRevisions('s1', 7);
    const calls = fetchMock.mock.calls.map(c => `${(c[1] as RequestInit)?.method ?? 'GET'} ${String(c[0])}`);
    expect(calls).toEqual([
      'GET /api/v1/discovery/crew',
      'GET /api/v1/discovery/sessions?offset=20&limit=10',
      'GET /api/v1/discovery/sessions/a%2Fb/brief',
      'GET /api/v1/discovery/sessions/s%201/messages?limit=100&before=5',
      'GET /api/v1/discovery/sessions/s%201/messages?limit=100',
      'GET /api/v1/discovery/sessions/s1/turns/t%2F1/events',
      'GET /api/v1/discovery/sessions/s1/brief/revisions',
      'GET /api/v1/discovery/sessions/s1/brief/revisions?before=7',
    ]);
  });

  it('sends typed write payloads without inventing results', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(jsonResponse({ id: 's1' }, 201));
    const cfg = {
      crew_id: 'c1', title: 'T', skill_ids: ['builtin-project-discovery'],
      starting_point: { kind: 'blank' as const }, repository_intent: { kind: 'none' as const },
    };
    expect((await createDiscoverySession(cfg)).id).toBe('s1');
    let [url, init] = fetchMock.mock.calls[0]!;
    expect([String(url), init?.method, JSON.parse(String(init?.body))]).toEqual(['/api/v1/discovery/sessions', 'POST', cfg]);

    fetchMock.mockResolvedValueOnce(jsonResponse({ state: 'draft' }));
    await updateDiscoverySession('s1', { row_version: 2, review_ready: true, config: cfg });
    [url, init] = fetchMock.mock.calls[1]!;
    expect([String(url), init?.method, JSON.parse(String(init?.body)).row_version, JSON.parse(String(init?.body)).review_ready])
      .toEqual(['/api/v1/discovery/sessions/s1', 'PATCH', 2, true]);

    fetchMock.mockResolvedValueOnce(jsonResponse({ state: 'draft' }));
    await setDiscoveryBudget('s1', { row_version: 3, max_turns: 20, max_requests: 100, max_tokens: 200000 });
    [url, init] = fetchMock.mock.calls[2]!;
    expect([String(url), init?.method, JSON.parse(String(init?.body))])
      .toEqual(['/api/v1/discovery/sessions/s1/budget', 'PUT', { row_version: 3, max_turns: 20, max_requests: 100, max_tokens: 200000 }]);

    fetchMock.mockResolvedValueOnce(jsonResponse({ current: null, proposal: null, changed_sections: [], owner_edit_conflicts: [] }));
    await saveDiscoveryBrief('s1', { expected_revision: 4, brief: toBriefPayload(emptyBrief()) });
    [url, init] = fetchMock.mock.calls[3]!;
    expect([String(url), init?.method, JSON.parse(String(init?.body)).expected_revision]).toEqual(['/api/v1/discovery/sessions/s1/brief', 'PUT', 4]);

    fetchMock.mockResolvedValueOnce(jsonResponse({}));
    await acceptDiscoveryProposal('s1', { proposal_revision: 5, expected_revision: 4, sections: ['overview'] });
    [url, init] = fetchMock.mock.calls[4]!;
    expect([String(url), init?.method, JSON.parse(String(init?.body))])
      .toEqual(['/api/v1/discovery/sessions/s1/brief/accept', 'POST', { proposal_revision: 5, expected_revision: 4, sections: ['overview'] }]);

    fetchMock.mockResolvedValueOnce(new Response(null, { status: 204 }));
    await deleteDiscoverySession('s1', 8);
    [url, init] = fetchMock.mock.calls[5]!;
    expect([String(url), init?.method]).toEqual(['/api/v1/discovery/sessions/s1?row_version=8', 'DELETE']);
  });

  it('maps problems to stable codes and localized readable messages', () => {
    expect(discoveryProblem(new Error('x'))).toEqual({ code: 'NETWORK', field: '', status: 0, requestId: '' });
    const conflict = new AuthApiError(409, { code: 'CONFLICT', request_id: 'r1', field_errors: [{ field: 'brief', code: 'BRIEF_REVISION_CONFLICT', message: 'x' }] } as never);
    expect(discoveryProblem(conflict)).toEqual({ code: 'BRIEF_REVISION_CONFLICT', field: 'brief', status: 409, requestId: 'r1' });
    const plain = new AuthApiError(404, { code: 'NOT_FOUND', request_id: 'r2' } as never);
    expect(discoveryProblem(plain)).toEqual({ code: 'NOT_FOUND', field: '', status: 404, requestId: 'r2' });
    expect(discoveryMessage('ENGINE_BINARY_NOT_FOUND', true)).toContain('Engine binary');
    expect(discoveryMessage('ENGINE_BINARY_NOT_FOUND', false)).toContain('Biner Engine');
    expect(discoveryMessage('UNKNOWN_CODE', true)).toContain('could not be completed');
    expect(discoveryMessage(undefined, false)).toContain('tidak dapat diselesaikan');
    for (const c of ['TURN_ACTIVE', 'CONVERSATION_CHANGED', 'BRIEF_REVISION_CONFLICT', 'OWNER_EDIT_CONFLICT', 'RETRY_NOT_ELIGIBLE', 'DISCOVERY_BUDGET_EXHAUSTED']) {
      expect(isConflictCode(c), c).toBe(true);
    }
    expect(isConflictCode('ENGINE_BINARY_NOT_FOUND')).toBe(false);
  });
});

describe('discovery brief model', () => {
  it('normalizes missing and malformed values without inventing content', () => {
    expect(normalizeBrief(null)).toEqual(emptyBrief());
    const b = normalizeBrief({
      overview: { name: 'X', target_users: ['u'] },
      features: [{ title: 'F', priority: 'urgent' as never, behaviour: 'B' }, { title: '' }],
      decisions: [{ text: 'D', status: 'approved' as never }],
    } as never);
    expect(b.overview.name).toBe('X');
    expect(b.overview.target_users).toEqual(['u']);
    expect(b.objectives.business).toEqual([]);
    expect(b.features[0]).toEqual({ title: 'F', priority: '', behaviour: 'B' });
    expect(b.decisions[0]).toEqual({ text: 'D', status: 'unresolved' });
    expect(briefDirty(b, cloneBrief(b))).toBe(false);
    b.overview.name = 'Y';
    expect(briefDirty(b, normalizeBrief({ overview: { name: 'X' } } as never))).toBe(true);
  });

  it('cleans blank rows and list items before saving, and preserves content', () => {
    const b = emptyBrief();
    b.overview.name = '  Barberly ';
    b.overview.target_users = [' shops ', '', '  '];
    b.features = [
      { title: ' Booking ', priority: 'must', behaviour: ' Works ' },
      { title: '', priority: '', behaviour: '   ' },
      { title: '', priority: 'should', behaviour: '' },
    ];
    b.decisions = [{ text: ' Use SQLite ', status: 'confirmed' }, { text: '  ', status: 'unresolved' }];
    const c = cleanBrief(b);
    expect(c.overview.name).toBe('  Barberly ');
    expect(c.overview.target_users).toEqual(['shops']);
    expect(c.features).toEqual([
      { title: 'Booking', priority: 'must', behaviour: 'Works' },
      { title: '', priority: 'should', behaviour: '' },
    ]);
    expect(c.decisions).toEqual([{ text: 'Use SQLite', status: 'confirmed' }]);
    // cleanBrief never mutates the editor
    expect(b.features).toHaveLength(3);
  });

  it('renders structured sections as plain text for every section, in both locales', () => {
    const b = emptyBrief();
    b.overview = { name: 'Barberly', description: 'Bookings', problem: 'Phone tag', vision: 'Calm', target_users: ['Shops'] };
    b.objectives = { business: ['Revenue'], user: ['Fast'], success_criteria: ['Less no-shows'] };
    b.requirements = { functional: ['Book'], non_functional: ['Fast'], constraints: ['Local'], exclusions: ['Payments'] };
    b.features = [{ title: 'Booking', priority: 'must', behaviour: 'One tap' }];
    b.technical = { architecture: 'Modular', technology: ['Svelte'], platforms: ['Web'], deployment: 'Local', integrations: ['None'] };
    b.planning = { milestones: ['M1'], risks: ['R1'], assumptions: ['A1'], dependencies: ['D1'], open_questions: ['Q1'], next_steps: ['N1'] };
    b.decisions = [{ text: 'Use SQLite', status: 'confirmed' }, { text: 'Maybe PWA', status: 'recommended' }, { text: 'Hosting?', status: 'unresolved' }];
    expect(BRIEF_SECTIONS).toEqual(['overview', 'objectives', 'requirements', 'features', 'technical', 'planning', 'decisions']);
    for (const en of [true, false]) {
      for (const k of BRIEF_SECTIONS) expect(briefSectionText(b, k, en).length).toBeGreaterThan(0);
      expect(briefSummary(b, en)).toContain('Barberly');
      expect(briefSummary(b, en)).toContain('Use SQLite');
    }
    expect(briefSectionText(b, 'overview', true)).toContain('Name:\n  - Barberly');
    expect(briefSectionText(b, 'features', true)).toContain('- Booking (Must have)');
    expect(briefSectionText(b, 'decisions', false)).toContain('Dikonfirmasi pemilik');
    expect(briefSectionText(emptyBrief(), 'features', false)).toBe('Bagian kosong.');
    expect(sectionLabel('overview', true)).toBe('Overview');
    expect(sectionLabel('features', false)).toBe('Fitur Inti');
    expect(sectionLabel('unknown', true)).toBe('unknown');
    expect(priorityLabel('must', false)).toBe('Wajib ada');
    expect(decisionLabel('confirmed', true)).toBe('Confirmed by owner');
    expect(decisionLabel('recommended', false)).toBe('Rekomendasi Crew');
    // HTML-like content stays plain text in previews
    const xss = emptyBrief();
    xss.overview.description = '<img src=x onerror=alert(1)>';
    expect(briefSectionText(xss, 'overview', true)).toContain('<img src=x onerror=alert(1)>');
  });

  it('exposes defaults and starting-point source handling honestly', () => {
    expect([DEFAULT_MAX_TURNS, DEFAULT_MAX_REQUESTS, DEFAULT_MAX_TOKENS]).toEqual([20, 100, 200000]);
    expect(defaultSetupDraft()).toEqual({
      crewId: '', title: '', skillIds: [], startingKind: 'blank', templateId: '', projectId: '', repoKind: 'none', repoName: '',
    });
    expect(startingPointSource({ kind: 'blank' } as never)).toBeNull();
    expect(startingPointSource({
      kind: 'template', source: { kind: 'template_version', imported: true, chars: 12, truncated: true, digest: 'abc', excerpt: 'hello' },
    } as never)).toEqual({ kind: 'template_version', imported: true, chars: 12, truncated: true, digest: 'abc', excerpt: 'hello', limitation: undefined });
    expect(startingPointSource({
      kind: 'template', source: { kind: 'template_version', imported: false, limitation: 'SOURCE_CONTENT_WITHHELD_SECRET' },
    } as never)).toEqual({ kind: 'template_version', imported: false, chars: undefined, truncated: false, digest: undefined, excerpt: undefined, limitation: 'SOURCE_CONTENT_WITHHELD_SECRET' });
    for (const code of ['SOURCE_CONTENT_WITHHELD_SECRET', 'SOURCE_CONTENT_EMPTY', 'SOURCE_CONTENT_UNAVAILABLE', 'SOMETHING']) {
      expect(sourceLimitationLabel(code, true)).not.toBe(sourceLimitationLabel(code, false));
    }
    expect(sourceLimitationLabel('SOURCE_CONTENT_WITHHELD_SECRET', true)).toContain('credential');
    expect(sourceLimitationLabel('SOURCE_CONTENT_EMPTY', false)).toContain('Tidak ada yang diimpor');
  });
});

describe('discovery state, crew and setup helpers', () => {
  const crew = (over: Record<string, unknown> = {}): DiscoveryCrew => ({
    id: 'c1', name: 'Mira', role: 'Planner', avatar: '', description: 'Plans.', model: 'm1',
    engine_integration_id: 'e1', brain_integration_id: 'b1',
    engine: { id: 'e1', kind: 'open_code', name: 'OpenCode' },
    brain: { id: 'b1', kind: 'openai', name: 'Brain' },
    readiness: { state: 'ready' },
    skills: [
      { id: 'builtin-project-discovery', slug: 'project-discovery', name: 'Project Discovery', enabled: true, relevant: true },
      { id: 'builtin-unrelated', slug: 'debugging', name: 'Debugging', enabled: true, relevant: false },
      { id: 'disabled', slug: 'prd-generation', name: 'PRD Generation', enabled: false, relevant: false },
      { id: 'bad' },
    ],
    relevant_skills: ['project-discovery'],
    eligible: true, reason: null, recommended: true, busy: false,
    planning_boundary: { static_blocked_by: null, enforced: true },
    ...over,
  } as unknown as DiscoveryCrew);

  it('reads crew, eligibility, boundary and relevant Skills from actual values only', () => {
    const c = crew();
    expect(crewSkills(c).map(s => s.id)).toEqual(['builtin-project-discovery', 'builtin-unrelated', 'disabled']);
    expect(relevantSkillNames(c)).toEqual(['Project Discovery']);
    expect(relevantSkillNames(crew({ skills: [
      { id: 'a', slug: 'a', name: 'Same', enabled: true, relevant: true },
      { id: 'b', slug: 'b', name: 'Same', enabled: true, relevant: true },
      { id: 'c', slug: 'c', name: 'Off', enabled: false, relevant: true },
    ] }))).toEqual(['Same']);
    expect(integrationKind(c.engine)).toBe('open_code');
    expect(integrationName(c.engine)).toBe('OpenCode');
    expect(integrationKind(null)).toBe('');
    expect(crewReadinessState(c)).toBe('ready');
    expect(crewReadinessState(crew({ readiness: undefined }))).toBe('incomplete');
    expect(planningBoundary(c)).toEqual({ static_blocked_by: null, enforced: true });
    expect(planningBoundary(crew({ planning_boundary: { static_blocked_by: 'ENGINE_PLANNING_BOUNDARY_UNVERIFIED', enforced: false } })))
      .toEqual({ static_blocked_by: 'ENGINE_PLANNING_BOUNDARY_UNVERIFIED', enforced: false });
    expect(planningBoundary(crew({ planning_boundary: undefined }))).toEqual({ static_blocked_by: null, enforced: false });
  });

  it('labels every discovery state, tone and localized language pair', () => {
    for (const [state, tone] of [['draft', 'neutral'], ['processing', 'info'], ['ready', 'mint'], ['failed', 'danger'], ['cancelled', 'warning'], ['interrupted', 'warning'], ['ready_for_review', 'success']] as const) {
      expect(stateLabel(state, true)).not.toBe(stateLabel(state, false));
      expect(stateTone(state)).toBe(tone);
    }
    expect(stateLabel('mystery', true)).toBe('mystery');
    expect(stateTone('mystery')).toBe('neutral');
    expect(remaining(20, 4)).toBe(16);
    expect(remaining(20, 30)).toBe(0);
    expect(formatNumber(200000, 'en')).toBe('200,000');
  });

  it('validates repository intent boundedly and reduces config to accepted keys', () => {
    for (const ok of ['repo', 'owner/repo', 'a.b_c-d', 'x'.repeat(140)]) expect(repoNameValid(ok), ok).toBe(true);
    for (const bad of ['', '   ', 'a/b/c', 'owner/', '/repo', 'https://github.com/a/b', 'a b', 'a?b', 'x'.repeat(141)]) expect(repoNameValid(bad), bad).toBe(false);
    const session = {
      id: 's1', crew_id: 'c1', title: 'T', skill_ids: ['k1'],
      starting_point: { kind: 'template', id: 't1', name: 'Template', source: { kind: 'template_version', imported: true, excerpt: 'secret excerpt' } },
      repository_intent: { kind: 'new', name: 'owner/repo' },
    } as unknown as DiscoverySession;
    expect(normalizedConfig(session)).toEqual({
      crew_id: 'c1', title: 'T', skill_ids: ['k1'],
      starting_point: { kind: 'template', id: 't1' },
      repository_intent: { kind: 'new', name: 'owner/repo' },
    });
    const blank = { ...session, starting_point: { kind: 'blank', name: 'ignored', source: { excerpt: 'x' } }, repository_intent: { kind: 'none', name: 'ignored' } } as unknown as DiscoverySession;
    expect(normalizedConfig(blank)).toEqual({ crew_id: 'c1', title: 'T', skill_ids: ['k1'], starting_point: { kind: 'blank' }, repository_intent: { kind: 'none' } });
  });

  it('merges message pages by sequence and creates safe client ids', () => {
    const m = (seq: number, content: string): DiscoveryMessage => ({ seq, role: 'owner', content, turn_id: null, created_at: seq });
    expect(mergeMessages([m(3, 'c'), m(1, 'a')], [m(2, 'b'), m(3, 'updated')])).toEqual([m(1, 'a'), m(2, 'b'), m(3, 'updated')]);
    const a = newClientId();
    const b = newClientId();
    expect(a).toMatch(/^msg-[A-Za-z0-9_-]{8,60}$/);
    expect(a).not.toBe(b);
  });

  it('never lets unavailable storage break the workspace', () => {
    installStorage();
    writeStored('crewbit.discovery.setup', { crewId: 'c1' });
    expect(readStored('crewbit.discovery.setup', defaultSetupDraft())).toEqual({ ...defaultSetupDraft(), crewId: 'c1' });
    expect(readStoredString('crewbit.discovery.setup')).toBe('{"crewId":"c1"}');
    writeStored('crewbit.discovery.last', 's1');
    expect(readStoredString('crewbit.discovery.last')).toBe('s1');
    writeStored('crewbit.discovery.last', null);
    expect(readStoredString('crewbit.discovery.last')).toBe('');
    vi.stubGlobal('localStorage', {
      getItem: () => { throw new Error('blocked'); }, setItem: () => { throw new Error('blocked'); }, removeItem: () => { throw new Error('blocked'); },
    });
    expect(readStored('crewbit.discovery.setup', defaultSetupDraft())).toEqual(defaultSetupDraft());
    expect(readStoredString('crewbit.discovery.last')).toBe('');
    expect(() => writeStored('crewbit.discovery.last', 'x')).not.toThrow();
  });
});
