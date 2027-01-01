// Project Discovery client (#226 Slice B). Types come from the OpenAPI contract; every route is the real owner API.
// Nothing here starts inference: opening a draft only reads stored state.
import { AuthApiError, apiRequest } from './auth';
import type { components } from './generated';

type S = components['schemas'];
export type DiscoveryCrew = S['DiscoveryCrew'];
export type DiscoverySession = S['DiscoverySession'];
export type DiscoverySessionSummary = S['DiscoverySessionSummary'];
export type DiscoverySessionView = S['DiscoverySessionView'];
export type DiscoveryTurn = S['DiscoveryTurn'];
export type DiscoveryMessage = S['DiscoveryMessage'];
export type DiscoveryBudget = S['DiscoveryBudget'];
export type DiscoveryConfig = S['DiscoveryConfig'];
export type DiscoveryStartingPoint = S['DiscoveryStartingPoint'];
export type DiscoveryRepositoryIntent = S['DiscoveryRepositoryIntent'];
export type ProjectBriefDto = S['ProjectBrief'];
export type ProjectBriefRevision = S['ProjectBriefRevision'];
export type ProjectBriefView = S['ProjectBriefView'];
export type DiscoveryEvent = { sequence: number; execution_id: string; crew_id: string; kind: string; detail: string; occurred_at: number };

const base = '/api/v1/discovery';
const id = encodeURIComponent;
const json = (method: string, body: unknown): RequestInit => ({ method, body: JSON.stringify(body) });

// ---- Crew (read-only list for the owner's setup screen; nothing is preselected) ----
export const listDiscoveryCrew = () => apiRequest<{ items: DiscoveryCrew[] }>(base + '/crew');

// ---- Drafts ----
export const listDiscoverySessions = (offset = 0, limit = 20) =>
  apiRequest<{ items: DiscoverySessionSummary[] }>(`${base}/sessions?offset=${offset}&limit=${limit}`);
export const createDiscoverySession = (config: DiscoveryConfig) =>
  apiRequest<DiscoverySession>(base + '/sessions', json('POST', config));
export const getDiscoverySession = (session: string) =>
  apiRequest<DiscoverySessionView>(`${base}/sessions/${id(session)}`);
export interface DiscoveryUpdateBody {
  row_version: number;
  review_ready?: boolean;
  config: DiscoveryConfig;
}
export const updateDiscoverySession = (session: string, body: DiscoveryUpdateBody) =>
  apiRequest<DiscoverySessionView>(`${base}/sessions/${id(session)}`, json('PATCH', body));
export const deleteDiscoverySession = (session: string, rowVersion: number) =>
  apiRequest<void>(`${base}/sessions/${id(session)}?row_version=${rowVersion}`, { method: 'DELETE' });
export interface DiscoveryBudgetBody {
  row_version: number;
  max_turns: number;
  max_requests: number;
  max_tokens: number;
}
export const setDiscoveryBudget = (session: string, body: DiscoveryBudgetBody) =>
  apiRequest<DiscoverySessionView>(`${base}/sessions/${id(session)}/budget`, json('PUT', body));

// ---- Conversation ----
export const listDiscoveryMessages = (session: string, before?: number, limit = 100) => {
  const q = new URLSearchParams({ limit: String(limit) });
  if (before !== undefined) q.set('before', String(before));
  return apiRequest<{ items: DiscoveryMessage[] }>(`${base}/sessions/${id(session)}/messages?${q.toString()}`);
};
export interface DiscoverySendBody {
  content: string;
  client_id: string;
  conversation_revision: number;
  intent: 'chat' | 'brief';
}
export const sendDiscoveryMessage = (session: string, body: DiscoverySendBody) =>
  apiRequest<{ turn: DiscoveryTurn; duplicate: boolean }>(`${base}/sessions/${id(session)}/messages`, json('POST', body));
export const cancelDiscoveryTurn = (session: string) =>
  apiRequest<{ turn_id: string }>(`${base}/sessions/${id(session)}/cancel`, { method: 'POST' });
export const retryDiscoveryTurn = (session: string, turn: string) =>
  apiRequest<{ turn: DiscoveryTurn; duplicate: boolean }>(`${base}/sessions/${id(session)}/turns/${id(turn)}/retry`, { method: 'POST' });
export const listDiscoveryEvents = (session: string, turn: string) =>
  apiRequest<{ items: DiscoveryEvent[] }>(`${base}/sessions/${id(session)}/turns/${id(turn)}/events`);

// ---- Structured Project Brief ----
export const getDiscoveryBrief = (session: string) =>
  apiRequest<ProjectBriefView>(`${base}/sessions/${id(session)}/brief`);
export interface DiscoverySaveBriefBody {
  expected_revision: number;
  brief: ProjectBriefDto;
}
export const saveDiscoveryBrief = (session: string, body: DiscoverySaveBriefBody) =>
  apiRequest<ProjectBriefView>(`${base}/sessions/${id(session)}/brief`, json('PUT', body));
export const listDiscoveryRevisions = (session: string, before?: number) => {
  const q = before === undefined ? '' : `?before=${before}`;
  return apiRequest<{ items: ProjectBriefRevision[] }>(`${base}/sessions/${id(session)}/brief/revisions${q}`);
};
export interface DiscoveryAcceptBody {
  proposal_revision: number;
  expected_revision: number;
  sections: BriefSectionKey[];
  overwrite_owner_edits?: boolean;
}
export const acceptDiscoveryProposal = (session: string, body: DiscoveryAcceptBody) =>
  apiRequest<ProjectBriefView>(`${base}/sessions/${id(session)}/brief/accept`, json('POST', body));
export const rejectDiscoveryProposal = (session: string, proposalRevision: number) =>
  apiRequest<ProjectBriefView>(`${base}/sessions/${id(session)}/brief/reject`, json('POST', { proposal_revision: proposalRevision }));

// ---- Problem codes ----
export interface DiscoveryProblem {
  code: string;
  field: string;
  status: number;
  requestId: string;
}
export function discoveryProblem(e: unknown): DiscoveryProblem {
  if (e instanceof AuthApiError) {
    const field = e.problem?.field_errors?.[0];
    // Auth failures keep their HTTP problem code rather than a discovery field code.
    const code = field?.code ?? e.problem?.code ?? 'REQUEST_FAILED';
    return { code, field: field?.field ?? '', status: e.status, requestId: e.problem?.request_id ?? '' };
  }
  return { code: 'NETWORK', field: '', status: 0, requestId: '' };
}

type Msg = [string, string];
const MESSAGES: Record<string, Msg> = {
  TURN_ACTIVE: ['This draft is still processing a turn. Wait for it to finish or cancel it first.', 'Draf ini masih memproses giliran. Tunggu hingga selesai atau batalkan dulu.'],
  CREW_BUSY: ['This Crew Member is already running another turn or execution. Try again when it finishes.', 'Crew Member ini sedang menjalankan giliran atau eksekusi lain. Coba lagi setelah selesai.'],
  EXECUTION_LIMIT: ['The workspace is already running the maximum number of turns. Wait for one to finish.', 'Ruang kerja sudah menjalankan jumlah giliran maksimum. Tunggu salah satunya selesai.'],
  DUPLICATE_MESSAGE: ['This message was already sent.', 'Pesan ini sudah terkirim.'],
  CONVERSATION_CHANGED: ['The conversation changed in another window. It was refreshed; review it and send again.', 'Percakapan berubah di jendela lain. Sudah dimuat ulang; tinjau lalu kirim lagi.'],
  REVISION_CONFLICT: ['This draft changed somewhere else. Reload it and try again.', 'Draf ini berubah di tempat lain. Muat ulang lalu coba lagi.'],
  BRIEF_REVISION_CONFLICT: ['A newer brief revision exists. Choose whether to reload it or keep your edits.', 'Revisi brief yang lebih baru sudah ada. Pilih memuat ulang atau mempertahankan suntingan Anda.'],
  PROPOSAL_NOT_PENDING: ['That Crew proposal is no longer pending.', 'Proposal Crew itu sudah tidak tertunda.'],
  OWNER_EDIT_CONFLICT: ['A section you edited would be replaced. Confirm explicitly or choose other sections.', 'Bagian yang Anda sunting akan diganti. Konfirmasi secara eksplisit atau pilih bagian lain.'],
  RETRY_NOT_ELIGIBLE: ['Only the latest unanswered turn that did not complete can be retried.', 'Hanya giliran terbaru yang belum dijawab dan belum selesai yang dapat dicoba lagi.'],
  RETRY_LIMIT: ['This message already reached its retry limit.', 'Pesan ini sudah mencapai batas percobaan ulang.'],
  DISCOVERY_BUDGET_EXHAUSTED: ['The draft budget is used up. Raise the budget limits, then try again.', 'Anggaran draf sudah habis. Naikkan batas anggaran, lalu coba lagi.'],
  ENGINE_PLANNING_BOUNDARY_UNVERIFIED: ['This host cannot enforce the Discovery planning boundary for this Engine, so the turn was refused.', 'Host ini tidak dapat menegakkan batas perencanaan Discovery untuk Engine ini, jadi giliran ditolak.'],
  ENGINE_RUNNER_UNAVAILABLE: ['No Engine runner is available for this Crew Member.', 'Tidak ada runner Engine untuk Crew Member ini.'],
  ENGINE_CANNOT_ENFORCE_BRAIN: ['This Engine cannot use the assigned Brain for Discovery.', 'Engine ini tidak dapat memakai Brain yang ditetapkan untuk Discovery.'],
  ENGINE_CANNOT_START: ['The Engine could not start for this turn.', 'Engine tidak dapat dimulai untuk giliran ini.'],
  ENGINE_BINARY_NOT_FOUND: ['The Engine binary was not found on this server. Check the Engine installation, then retry.', 'Biner Engine tidak ditemukan di server ini. Periksa pemasangan Engine, lalu coba lagi.'],
  ENGINE_START_FAILED: ['The Engine failed to start.', 'Engine gagal dimulai.'],
  ENGINE_EXIT_NONZERO: ['The Engine exited with an error before replying.', 'Engine berhenti dengan galat sebelum membalas.'],
  ENGINE_NO_REPLY: ['The Engine finished without a reply.', 'Engine selesai tanpa balasan.'],
  ENGINE_BRAIN_PROTOCOL_UNSUPPORTED: ['This Engine cannot speak the protocol of the assigned Brain.', 'Engine ini tidak dapat memakai protokol Brain yang ditetapkan.'],
  CREW_ENGINE_BRAIN_INCOMPATIBLE: ['This Engine and Brain are not compatible.', 'Engine dan Brain ini tidak kompatibel.'],
  CREW_ENGINE_UNAVAILABLE: ['The assigned Engine is not enabled or available.', 'Engine yang ditetapkan tidak aktif atau tidak tersedia.'],
  CREW_BRAIN_UNAVAILABLE: ['The assigned Brain is not enabled or available.', 'Brain yang ditetapkan tidak aktif atau tidak tersedia.'],
  CREW_BRAIN_NOT_VERIFIED: ['The Brain connection has not been verified.', 'Koneksi Brain belum diverifikasi.'],
  CREW_ENGINE_NOT_VERIFIED: ['The Engine execution has not been verified.', 'Eksekusi Engine belum diverifikasi.'],
  CREW_NOT_CONFIGURED: ['This Crew Member still needs an Engine, Brain and Model.', 'Crew Member ini masih membutuhkan Engine, Brain, dan Model.'],
  CREW_DISABLED: ['This Crew Member is disabled or archived.', 'Crew Member ini dinonaktifkan atau diarsipkan.'],
  CREW_NOT_FOUND: ['The selected Crew Member no longer exists.', 'Crew Member yang dipilih sudah tidak ada.'],
  CREW_MODEL_UNKNOWN: ['The selected Model is not available from the Brain.', 'Model yang dipilih tidak tersedia di Brain.'],
  CONTEXT_UNAVAILABLE: ['Confirmed requirements, owner edits or the current message do not fit in the bounded context. Shorten owner content, then retry.', 'Persyaratan terkonfirmasi, suntingan pemilik, atau pesan saat ini tidak muat dalam konteks terbatas. Persingkat konten pemilik, lalu coba lagi.'],
  MESSAGE_INVALID: ['Write a message first (up to 8,000 characters).', 'Tulis pesan terlebih dahulu (maksimal 8.000 karakter).'],
  SECRET_IN_CONTENT: ['Content that looks like a credential was refused. Never paste keys or tokens here.', 'Konten yang tampak seperti kredensial ditolak. Jangan pernah menempelkan kunci atau token di sini.'],
  TITLE_INVALID: ['The draft title is too long or looks like a credential.', 'Judul draf terlalu panjang atau tampak seperti kredensial.'],
  SKILL_NOT_ASSIGNED: ['A selected Skill is not assigned and enabled for this Crew Member. Refresh and choose again.', 'Skill yang dipilih tidak ditetapkan dan aktif untuk Crew Member ini. Muat ulang lalu pilih lagi.'],
  STARTING_POINT_NOT_FOUND: ['The selected Template or Project is no longer available. Choose another starting point.', 'Template atau Proyek yang dipilih sudah tidak tersedia. Pilih titik awal lain.'],
  REPOSITORY_NAME_INVALID: ['Enter a repository name or owner/name using letters, digits, dot, dash and underscore.', 'Isi nama repositori atau owner/name dengan huruf, angka, titik, tanda hubung, dan garis bawah.'],
  SOURCE_NOT_IMPORTED: ['The source content was not imported.', 'Konten sumber tidak diimpor.'],
  BRIEF_NAME_REQUIRED: ['Add a project name in Overview before marking the brief ready for review.', 'Isi nama proyek di Ringkasan sebelum menandai brief siap ditinjau.'],
  BRIEF_TOO_LARGE: ['The brief is too large to save. Shorten it.', 'Brief terlalu besar untuk disimpan. Persingkat isinya.'],
  BRIEF_LIST_TOO_LONG: ['A list is too long (maximum 40 items). Remove some items.', 'Ada daftar yang terlalu panjang (maksimal 40 item). Hapus beberapa item.'],
  BRIEF_TEXT_TOO_LONG: ['A field is too long. Shorten it and save again.', 'Ada kolom yang terlalu panjang. Persingkat lalu simpan lagi.'],
  BRIEF_MALFORMED: ['The brief has an invalid value. Review features and decisions, then save again.', 'Brief memiliki nilai yang tidak valid. Tinjau fitur dan keputusan, lalu simpan lagi.'],
  TOOL_NOT_ALLOWED: ['The Crew Member tried to use a tool that Discovery does not allow. The turn was stopped.', 'Crew Member mencoba memakai tool yang tidak diizinkan Discovery. Giliran dihentikan.'],
  TOOL_LIMIT: ['The Crew Member exceeded the allowed tool calls. The turn was stopped.', 'Crew Member melampaui batas panggilan tool. Giliran dihentikan.'],
  PROPOSAL_NOT_STORED: ['The Crew proposal could not be stored.', 'Proposal Crew tidak dapat disimpan.'],
  TURN_NOT_RUNNING: ['That turn is no longer running.', 'Giliran itu sudah tidak berjalan.'],
  TIMEOUT: ['The turn reached its time limit.', 'Giliran mencapai batas waktu.'],
  CANCELLED: ['The turn was cancelled.', 'Giliran dibatalkan.'],
  SERVER_RESTARTED: ['The server restarted before the turn finished. Resume the interrupted turn.', 'Server dimulai ulang sebelum giliran selesai. Lanjutkan giliran yang terputus.'],
  VAULT_UNAVAILABLE: ['The credential vault is unavailable, so the Brain could not be used.', 'Brankas kredensial tidak tersedia, jadi Brain tidak dapat dipakai.'],
  INTERNAL: ['The server could not complete this. Try again.', 'Server tidak dapat menyelesaikan ini. Coba lagi.'],
  INVALID: ['Some values are not valid. Check the form and try again.', 'Ada nilai yang tidak valid. Periksa formulir lalu coba lagi.'],
  SESSION_PROVISIONED: ['This draft already created its Project and is now read-only history.', 'Draf ini sudah membuat Proyek dan kini menjadi riwayat hanya baca.'],
  NOT_FOUND: ['That draft or turn was not found. It may have been deleted.', 'Draf atau giliran itu tidak ditemukan. Mungkin sudah dihapus.'],
  UNAUTHENTICATED: ['Your session expired. Sign in again.', 'Sesi Anda berakhir. Silakan masuk kembali.'],
  FORBIDDEN: ['You are not allowed to do that.', 'Anda tidak diizinkan melakukan itu.'],
  CSRF_FAILURE: ['Your session expired. Sign in again.', 'Sesi Anda berakhir. Silakan masuk kembali.'],
  TOO_MANY_REQUESTS: ['Too many attempts. Wait a moment and try again.', 'Terlalu banyak percobaan. Tunggu sebentar lalu coba lagi.'],
  NETWORK: ['Could not reach Crewbit. Check the connection and try again.', 'Tidak dapat menjangkau Crewbit. Periksa koneksi lalu coba lagi.'],
  REQUEST_FAILED: ['The request could not be completed. Try again.', 'Permintaan tidak dapat diselesaikan. Coba lagi.'],
};

export function discoveryMessage(code: string | null | undefined, en: boolean): string {
  if (!code) return en ? 'The request could not be completed. Try again.' : 'Permintaan tidak dapat diselesaikan. Coba lagi.';
  const m = MESSAGES[code];
  if (m) return m[en ? 0 : 1];
  return en ? 'The request could not be completed. Try again.' : 'Permintaan tidak dapat diselesaikan. Coba lagi.';
}

/** True when the server refused because the turn/message cannot be retried or a state changed. */
export const isConflictCode = (code: string): boolean =>
  ['TURN_ACTIVE', 'CONVERSATION_CHANGED', 'REVISION_CONFLICT', 'BRIEF_REVISION_CONFLICT', 'OWNER_EDIT_CONFLICT', 'PROPOSAL_NOT_PENDING', 'RETRY_NOT_ELIGIBLE', 'RETRY_LIMIT', 'CREW_BUSY', 'EXECUTION_LIMIT', 'DISCOVERY_BUDGET_EXHAUSTED'].includes(code);

// ---- Structured Project Brief (fully populated editor model) ----
export const BRIEF_SECTIONS = ['overview', 'objectives', 'requirements', 'features', 'technical', 'planning', 'decisions'] as const;
export type BriefSectionKey = (typeof BRIEF_SECTIONS)[number];
export interface BriefFeature { title: string; priority: '' | 'must' | 'should' | 'could'; behaviour: string }
export interface BriefDecision { text: string; status: 'confirmed' | 'recommended' | 'unresolved' }
export interface Brief {
  overview: { name: string; description: string; problem: string; vision: string; target_users: string[] };
  objectives: { business: string[]; user: string[]; success_criteria: string[] };
  requirements: { functional: string[]; non_functional: string[]; constraints: string[]; exclusions: string[] };
  features: BriefFeature[];
  technical: { architecture: string; technology: string[]; platforms: string[]; deployment: string; integrations: string[] };
  planning: { milestones: string[]; risks: string[]; assumptions: string[]; dependencies: string[]; open_questions: string[]; next_steps: string[] };
  decisions: BriefDecision[];
}

export function emptyBrief(): Brief {
  return {
    overview: { name: '', description: '', problem: '', vision: '', target_users: [] },
    objectives: { business: [], user: [], success_criteria: [] },
    requirements: { functional: [], non_functional: [], constraints: [], exclusions: [] },
    features: [],
    technical: { architecture: '', technology: [], platforms: [], deployment: '', integrations: [] },
    planning: { milestones: [], risks: [], assumptions: [], dependencies: [], open_questions: [], next_steps: [] },
    decisions: [],
  };
}

export function normalizeBrief(raw: ProjectBriefDto | null | undefined): Brief {
  const b = emptyBrief();
  if (!raw) return b;
  const o = raw.overview ?? {};
  b.overview = {
    name: o.name ?? '', description: o.description ?? '', problem: o.problem ?? '', vision: o.vision ?? '',
    target_users: [...(o.target_users ?? [])],
  };
  const ob = raw.objectives ?? {};
  b.objectives = { business: [...(ob.business ?? [])], user: [...(ob.user ?? [])], success_criteria: [...(ob.success_criteria ?? [])] };
  const rq = raw.requirements ?? {};
  b.requirements = {
    functional: [...(rq.functional ?? [])], non_functional: [...(rq.non_functional ?? [])],
    constraints: [...(rq.constraints ?? [])], exclusions: [...(rq.exclusions ?? [])],
  };
  b.features = (raw.features ?? []).map(f => ({
    title: f.title ?? '',
    priority: f.priority === 'must' || f.priority === 'should' || f.priority === 'could' ? f.priority : '',
    behaviour: f.behaviour ?? '',
  }));
  const t = raw.technical ?? {};
  b.technical = {
    architecture: t.architecture ?? '', technology: [...(t.technology ?? [])], platforms: [...(t.platforms ?? [])],
    deployment: t.deployment ?? '', integrations: [...(t.integrations ?? [])],
  };
  const p = raw.planning ?? {};
  b.planning = {
    milestones: [...(p.milestones ?? [])], risks: [...(p.risks ?? [])], assumptions: [...(p.assumptions ?? [])],
    dependencies: [...(p.dependencies ?? [])], open_questions: [...(p.open_questions ?? [])], next_steps: [...(p.next_steps ?? [])],
  };
  b.decisions = (raw.decisions ?? []).map(d => ({
    text: d.text ?? '',
    status: d.status === 'confirmed' || d.status === 'recommended' || d.status === 'unresolved' ? d.status : 'unresolved',
  }));
  return b;
}

export function cloneBrief(b: Brief): Brief {
  return JSON.parse(JSON.stringify(b)) as Brief;
}

/** Clean a brief before saving: drop empty feature/decision rows and blank list items, trim list items and decisions. */
export function cleanBrief(b: Brief): Brief {
  const c = cloneBrief(b);
  const lists = (items: string[]) => items.map(s => s.trim()).filter(Boolean);
  c.overview.target_users = lists(c.overview.target_users);
  c.objectives.business = lists(c.objectives.business);
  c.objectives.user = lists(c.objectives.user);
  c.objectives.success_criteria = lists(c.objectives.success_criteria);
  c.requirements.functional = lists(c.requirements.functional);
  c.requirements.non_functional = lists(c.requirements.non_functional);
  c.requirements.constraints = lists(c.requirements.constraints);
  c.requirements.exclusions = lists(c.requirements.exclusions);
  c.technical.technology = lists(c.technical.technology);
  c.technical.platforms = lists(c.technical.platforms);
  c.technical.integrations = lists(c.technical.integrations);
  c.planning.milestones = lists(c.planning.milestones);
  c.planning.risks = lists(c.planning.risks);
  c.planning.assumptions = lists(c.planning.assumptions);
  c.planning.dependencies = lists(c.planning.dependencies);
  c.planning.open_questions = lists(c.planning.open_questions);
  c.planning.next_steps = lists(c.planning.next_steps);
  c.features = c.features.filter(f => f.title.trim() || f.behaviour.trim() || f.priority).map(f => ({
    title: f.title.trim(), priority: f.priority, behaviour: f.behaviour.trim(),
  }));
  c.decisions = c.decisions.filter(d => d.text.trim()).map(d => ({ text: d.text.trim(), status: d.status }));
  return c;
}

export function toBriefPayload(b: Brief): ProjectBriefDto {
  const c = cloneBrief(b);
  return {
    overview: c.overview,
    objectives: c.objectives,
    requirements: c.requirements,
    features: c.features,
    technical: c.technical,
    planning: c.planning,
    decisions: c.decisions,
  };
}

export const BRIEF_SECTION_LABEL: Record<BriefSectionKey, Msg> = {
  overview: ['Overview', 'Ringkasan'],
  objectives: ['Objectives', 'Tujuan'],
  requirements: ['Requirements', 'Persyaratan'],
  features: ['Core Features', 'Fitur Inti'],
  technical: ['Technical Direction', 'Arah Teknis'],
  planning: ['Project Planning', 'Perencanaan Proyek'],
  decisions: ['Decisions', 'Keputusan'],
};
export const sectionLabel = (key: string, en: boolean): string => {
  const m = BRIEF_SECTION_LABEL[key as BriefSectionKey];
  return m ? m[en ? 0 : 1] : key;
};

export const BRIEF_PRIORITY_LABEL: Record<BriefFeature['priority'], Msg> = {
  '': ['No priority', 'Tanpa prioritas'],
  must: ['Must have', 'Wajib ada'],
  should: ['Should have', 'Sebaiknya ada'],
  could: ['Could have', 'Bisa ada'],
};
export const BRIEF_DECISION_LABEL: Record<BriefDecision['status'], Msg> = {
  confirmed: ['Confirmed by owner', 'Dikonfirmasi pemilik'],
  recommended: ['Crew recommendation', 'Rekomendasi Crew'],
  unresolved: ['Unresolved', 'Belum diputuskan'],
};
export const briefChoice = (map: Record<string, Msg>, key: string, en: boolean): string => {
  const m = map[key];
  return m ? m[en ? 0 : 1] : key;
};
export const priorityLabel = (key: string, en: boolean): string =>
  briefChoice(BRIEF_PRIORITY_LABEL as Record<string, [string, string]>, key, en);
export const decisionLabel = (key: string, en: boolean): string =>
  briefChoice(BRIEF_DECISION_LABEL as Record<string, [string, string]>, key, en);

/** Plain-text preview of one brief section; rendered as text only, never as HTML. */
export function briefSectionText(b: Brief, key: BriefSectionKey, en: boolean): string {
  const line = (label: string, value: string | string[]) => {
    const items = Array.isArray(value) ? value.filter(Boolean) : value.trim() ? [value] : [];
    if (!items.length) return '';
    return `${label}:\n${items.map(v => `  - ${v}`).join('\n')}`;
  };
  const parts: string[] = [];
  if (key === 'overview') {
    parts.push(line(en ? 'Name' : 'Nama', b.overview.name), line(en ? 'Description' : 'Deskripsi', b.overview.description),
      line(en ? 'Problem' : 'Masalah', b.overview.problem), line(en ? 'Vision' : 'Visi', b.overview.vision),
      line(en ? 'Target users' : 'Pengguna sasaran', b.overview.target_users));
  } else if (key === 'objectives') {
    parts.push(line(en ? 'Business' : 'Bisnis', b.objectives.business), line(en ? 'User' : 'Pengguna', b.objectives.user),
      line(en ? 'Success criteria' : 'Kriteria keberhasilan', b.objectives.success_criteria));
  } else if (key === 'requirements') {
    parts.push(line(en ? 'Functional' : 'Fungsional', b.requirements.functional),
      line(en ? 'Non-functional' : 'Non-fungsional', b.requirements.non_functional),
      line(en ? 'Constraints' : 'Batasan', b.requirements.constraints), line(en ? 'Exclusions' : 'Pengecualian', b.requirements.exclusions));
  } else if (key === 'features') {
    parts.push(...b.features.filter(f => f.title.trim() || f.behaviour.trim()).map(f =>
      `- ${f.title || (en ? 'Untitled feature' : 'Fitur tanpa judul')}${f.priority ? ` (${briefChoice(BRIEF_PRIORITY_LABEL as Record<string, Msg>, f.priority, en)})` : ''}${f.behaviour.trim() ? `\n  ${f.behaviour}` : ''}`));
  } else if (key === 'technical') {
    parts.push(line(en ? 'Architecture' : 'Arsitektur', b.technical.architecture), line(en ? 'Technology' : 'Teknologi', b.technical.technology),
      line(en ? 'Platforms' : 'Platform', b.technical.platforms), line(en ? 'Deployment' : 'Deployment', b.technical.deployment),
      line(en ? 'Integrations' : 'Integrasi', b.technical.integrations));
  } else if (key === 'planning') {
    parts.push(line(en ? 'Milestones' : 'Milestone', b.planning.milestones), line(en ? 'Risks' : 'Risiko', b.planning.risks),
      line(en ? 'Assumptions' : 'Asumsi', b.planning.assumptions), line(en ? 'Dependencies' : 'Dependensi', b.planning.dependencies),
      line(en ? 'Open questions' : 'Pertanyaan terbuka', b.planning.open_questions), line(en ? 'Next steps' : 'Langkah berikutnya', b.planning.next_steps));
  } else if (key === 'decisions') {
    parts.push(...b.decisions.filter(d => d.text.trim()).map(d =>
      `- ${d.text} (${briefChoice(BRIEF_DECISION_LABEL as Record<string, Msg>, d.status, en)})`));
  }
  return parts.filter(Boolean).join('\n\n') || (en ? 'Empty section.' : 'Bagian kosong.');
}

/** Whole brief as bounded plain text for read-only revision preview. */
export function briefSummary(b: Brief, en: boolean): string {
  return BRIEF_SECTIONS.map(k => `${sectionLabel(k, en)}\n${briefSectionText(b, k, en)}`).join('\n\n');
}

export function briefDirty(editor: Brief, baseline: Brief): boolean {
  return JSON.stringify(editor) !== JSON.stringify(baseline);
}

// ---- Labels & state helpers ----
export const DISCOVERY_STATE_LABEL: Record<string, [string, string]> = {
  draft: ['Draft', 'Draf'],
  processing: ['Processing', 'Sedang diproses'],
  ready: ['Ready to continue', 'Siap dilanjutkan'],
  failed: ['Last turn failed', 'Giliran terakhir gagal'],
  cancelled: ['Last turn cancelled', 'Giliran terakhir dibatalkan'],
  interrupted: ['Interrupted', 'Terputus'],
  ready_for_review: ['Ready for review', 'Siap ditinjau'],
  provisioned: ['Project created', 'Proyek dibuat'],
};
export const stateLabel = (state: string, en: boolean): string => {
  const m = DISCOVERY_STATE_LABEL[state];
  return m ? m[en ? 0 : 1] : state;
};
export const stateTone = (state: string): string => {
  if (state === 'failed') return 'danger';
  if (state === 'processing') return 'info';
  if (state === 'cancelled' || state === 'interrupted') return 'warning';
  if (state === 'ready_for_review' || state === 'provisioned') return 'success';
  if (state === 'ready') return 'mint';
  return 'neutral';
};

export interface CrewSkill { id: string; slug: string; name: string; origin?: string; enabled: boolean; relevant: boolean; stale: boolean; pinned_revision?: number }
export function crewSkills(c: DiscoveryCrew): CrewSkill[] {
  const out: CrewSkill[] = [];
  for (const raw of c.skills ?? []) {
    if (!raw || typeof raw !== 'object') continue;
    const r = raw as Record<string, unknown>;
    if (typeof r.id !== 'string' || typeof r.slug !== 'string') continue;
    out.push({
      id: r.id, slug: r.slug, name: typeof r.name === 'string' ? r.name : r.slug,
      origin: typeof r.origin === 'string' ? r.origin : undefined,
      enabled: r.enabled === true, relevant: r.relevant === true, stale: r.stale === true,
      pinned_revision: typeof r.pinned_revision === 'number' ? r.pinned_revision : undefined,
    });
  }
  return out;
}

export function integrationKind(raw: unknown): string {
  if (!raw || typeof raw !== 'object') return '';
  const o = raw as Record<string, unknown>;
  return typeof o.kind === 'string' ? o.kind : '';
}
export function integrationName(raw: unknown): string {
  if (!raw || typeof raw !== 'object') return '';
  const o = raw as Record<string, unknown>;
  return typeof o.name === 'string' ? o.name : '';
}
export function crewReadinessState(c: DiscoveryCrew): string {
  const raw = c.readiness;
  if (!raw || typeof raw !== 'object') return 'incomplete';
  const s = (raw as Record<string, unknown>).state;
  return typeof s === 'string' ? s : 'incomplete';
}
export interface PlanningBoundary { static_blocked_by: string | null; enforced: boolean }
export function planningBoundary(c: DiscoveryCrew): PlanningBoundary {
  const raw = c.planning_boundary;
  if (!raw || typeof raw !== 'object') return { static_blocked_by: null, enforced: false };
  const o = raw as Record<string, unknown>;
  return { static_blocked_by: typeof o.static_blocked_by === 'string' ? o.static_blocked_by : null, enforced: o.enforced === true };
}

/** Friendly planning skill names; unknown slugs fall back to the assigned Skill name. */
export function relevantSkillNames(c: DiscoveryCrew): string[] {
  const skills = crewSkills(c).filter(s => s.enabled && s.relevant);
  return [...new Set(skills.map(s => s.name || s.slug))];
}

export const DEFAULT_MAX_TURNS = 20;
export const DEFAULT_MAX_REQUESTS = 100;
export const DEFAULT_MAX_TOKENS = 200000;

export interface StartingPointSource {
  kind: string; imported: boolean; chars?: number; truncated?: boolean; digest?: string; excerpt?: string; limitation?: string;
}
export function startingPointSource(sp: DiscoveryStartingPoint | null | undefined): StartingPointSource | null {
  if (!sp || !sp.source || typeof sp.source !== 'object') return null;
  const o = sp.source as Record<string, unknown>;
  return {
    kind: typeof o.kind === 'string' ? o.kind : '',
    imported: o.imported === true,
    chars: typeof o.chars === 'number' ? o.chars : undefined,
    truncated: o.truncated === true,
    digest: typeof o.digest === 'string' ? o.digest : undefined,
    excerpt: typeof o.excerpt === 'string' ? o.excerpt : undefined,
    limitation: typeof o.limitation === 'string' ? o.limitation : undefined,
  };
}

export function sourceLimitationLabel(code: string | undefined, en: boolean): string {
  if (code === 'SOURCE_CONTENT_WITHHELD_SECRET') {
    return en ? 'Content was not imported because it looks like it may contain a credential.' : 'Konten tidak diimpor karena tampak mengandung kredensial.';
  }
  if (code === 'SOURCE_CONTENT_EMPTY') {
    return en ? 'The source has no content to reuse; only the name is recorded. Nothing was imported.' : 'Sumber tidak memiliki konten untuk digunakan ulang; hanya nama yang tercatat. Tidak ada yang diimpor.';
  }
  if (code === 'SOURCE_CONTENT_UNAVAILABLE') {
    return en ? 'No supported source content could be retrieved; only the name is recorded. Nothing was imported.' : 'Konten sumber yang didukung tidak dapat diambil; hanya nama yang tercatat. Tidak ada yang diimpor.';
  }
  return en ? 'Source content was not imported.' : 'Konten sumber tidak diimpor.';
}

export function repoNameValid(name: string): boolean {
  const n = name.trim();
  if (!n || n.length > 140) return false;
  const parts = n.split('/');
  if (parts.length > 2) return false;
  return parts.every(p => p.length > 0 && /^[A-Za-z0-9._-]+$/.test(p));
}

/** Config payload accepted by POST/PATCH: reduce the stored starting point to its accepted keys. */
export function normalizedConfig(session: DiscoverySession): DiscoveryConfig {
  const kind = session.starting_point.kind;
  const starting_point: DiscoveryStartingPoint = kind === 'blank' ? { kind } : { kind, id: session.starting_point.id ?? '' };
  const repo = session.repository_intent;
  const repository_intent: DiscoveryRepositoryIntent = repo.kind === 'none' ? { kind: 'none' } : { kind: repo.kind, name: repo.name ?? '' };
  return {
    crew_id: session.crew_id,
    title: session.title,
    skill_ids: [...session.skill_ids],
    starting_point,
    repository_intent,
  };
}

export interface SetupDraft {
  crewId: string;
  title: string;
  skillIds: string[];
  startingKind: 'blank' | 'template' | 'project';
  templateId: string;
  projectId: string;
  repoKind: 'none' | 'existing' | 'new';
  repoName: string;
}
export function defaultSetupDraft(): SetupDraft {
  return { crewId: '', title: '', skillIds: [], startingKind: 'blank', templateId: '', projectId: '', repoKind: 'none', repoName: '' };
}

/** Storage helpers: private/blocked storage never breaks the workspace. */
export function readStored<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? { ...fallback, ...(JSON.parse(raw) as Partial<T>) } : fallback;
  } catch {
    return fallback;
  }
}
export function readStoredString(key: string): string {
  try {
    return localStorage.getItem(key) ?? '';
  } catch {
    return '';
  }
}
export function writeStored(key: string, value: unknown): void {
  try {
    if (value === null || value === undefined || value === '') localStorage.removeItem(key);
    else localStorage.setItem(key, typeof value === 'string' ? value : JSON.stringify(value));
  } catch {
    // Storage unavailable: state still lives in memory and on the server.
  }
}

export function newClientId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return 'msg-' + crypto.randomUUID().replace(/-/g, '');
  }
  return 'msg-' + Date.now().toString(36) + Math.random().toString(36).slice(2, 12);
}

export function mergeMessages(existing: DiscoveryMessage[], incoming: DiscoveryMessage[]): DiscoveryMessage[] {
  const bySeq = new Map<number, DiscoveryMessage>();
  for (const m of existing) bySeq.set(m.seq, m);
  for (const m of incoming) bySeq.set(m.seq, m);
  return [...bySeq.values()].sort((a, b) => a.seq - b.seq);
}

export function remaining(max: number, used: number): number {
  return Math.max(0, max - used);
}

export function formatWhen(ts: number, locale: string): string {
  if (!Number.isFinite(ts) || ts <= 0) return '';
  try {
    return new Intl.DateTimeFormat(locale, { year: 'numeric', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' }).format(new Date(ts));
  } catch {
    return '';
  }
}
export function formatNumber(n: number, locale: string): string {
  try { return new Intl.NumberFormat(locale).format(n); } catch { return String(n); }
}
