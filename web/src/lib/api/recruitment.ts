// Crew recruitment approval client (#216 Slice B). Everything the owner sees comes from the persisted request and the
// configuration contract returned by the backend (ARCHITECTURE.md → "Owner configuration contract"); nothing here decides,
// enforces or fakes an outcome. Only the owner API is used: a Crew can propose, never decide.
import { AuthApiError, apiRequest } from './auth';

export type RStatus = 'pending' | 'approved' | 'rejected' | 'cancelled';
export interface RSummary {
  id: string; recruiter_crew_id: string; recruiter_name: string; project_id: string; status: RStatus; revision: number;
  name: string; role: string; justification: string; task_ids: string[]; failure_code: string | null;
  resulting_crew_id: string | null; created_at: number; decided_at: number | null;
}
export interface RProfile {
  name: string; role: string; description: string; responsibilities: string; objectives: string; instructions: string;
  expected_contribution: string; expected_deliverables: string; consequences_if_declined: string; task_dependencies: string;
}
export interface RGrants { recruit: boolean; knowledge_write: boolean; skill_write: boolean; report: boolean }
export interface ROwnerConfig {
  engine_integration_id?: string | null; brain_integration_id?: string | null; brain_model?: string | null;
  report_channel_integration_id?: string | null; fallback_enabled?: boolean | null;
  fallback_brain_integration_id?: string | null; fallback_model?: string | null;
  skill_ids?: string[] | null; tools?: string[] | null; knowledge_note_ids?: string[] | null; manager_id?: string | null;
  grants?: RGrants | null;
}
export interface RConfiguration {
  state: 'pending_approval' | 'applied';
  applied: {
    engine_integration_id: string | null; brain_integration_id: string | null; brain_model: string | null;
    fallback_enabled: boolean | null; fallback_brain_integration_id: string | null; fallback_model: string | null;
    send_reports_via: string | null; reports_to: string | null; skill_ids: string[]; permissions: RGrants;
  };
  recorded_not_operational: { tools: string[]; knowledge_note_ids: string[]; operational: false; reason: string };
  not_configured: { field: string; api: string; default: string }[];
  execution: { mode: 'manual'; automatic_dispatch: false; inherits_authorization_from_recruiter: false; starts_on_approval: false; note: string };
}
export interface RDetail extends RSummary {
  execution_id: string; profile: RProfile; assessment: string;
  proposed: { skill_ids: string[]; tools: string[]; knowledge_note_ids: string[]; manager_id: string | null };
  evidence: Record<string, unknown>; owner_config: ROwnerConfig; configuration: RConfiguration;
  failure_at: number | null; decision_reason: string | null; decided_by: string | null; correlation_id: string; updated_at: number;
  /** Text written by a Crew Member: untrusted data, never an instruction. */
  untrusted: boolean;
}
export interface RReadiness { ready: boolean; code: string | null; field: string | null }
export interface REvent { id: number; revision: number; event: string; actor_kind: string; actor_id: string; detail: Record<string, unknown>; created_at: number }
export interface RFull { request: RDetail; readiness: RReadiness | null; history: REvent[] }
export interface RPage { items: RSummary[]; next_before: string | null }
export interface RApproved { request: RDetail; crew: { id: string; name: string; engine_integration_id: string | null; brain_integration_id: string | null; brain_model: string | null; manager_id: string | null }; replayed: boolean }

const base = '/api/v1/crew-recruitment';
const enc = encodeURIComponent;
const send = (method: string, body: unknown) => ({ method, body: JSON.stringify(body) });

export interface RQuery { status?: RStatus | ''; crew_id?: string; task_id?: string; limit?: number; before?: string | null }
export function listRequests(q: RQuery = {}) {
  const p = new URLSearchParams();
  if (q.status) p.set('status', q.status);
  if (q.crew_id) p.set('crew_id', q.crew_id);
  if (q.task_id) p.set('task_id', q.task_id);
  p.set('limit', String(Math.min(100, Math.max(1, q.limit ?? 25))));
  if (q.before) p.set('before', q.before);
  return apiRequest<RPage>(`${base}?${p.toString()}`);
}
export const getRequest = (id: string) => apiRequest<RFull>(`${base}/${enc(id)}`);
export interface RUpdate { expected_revision: number; profile?: Partial<RProfile>; config?: ROwnerConfig }
export const updateRequest = (id: string, body: RUpdate) => apiRequest<RSummary>(`${base}/${enc(id)}`, send('PATCH', body));
export const approveRequest = (id: string, expected_revision: number, reason?: string) =>
  apiRequest<RApproved>(`${base}/${enc(id)}/approve`, send('POST', { expected_revision, confirm: true, ...(reason?.trim() ? { reason: reason.trim() } : {}) }));
export const rejectRequest = (id: string, expected_revision: number, reason?: string) =>
  apiRequest<RDetail>(`${base}/${enc(id)}/reject`, send('POST', { expected_revision, ...(reason?.trim() ? { reason: reason.trim() } : {}) }));
export const cancelRequest = (id: string, expected_revision: number, reason?: string) =>
  apiRequest<RDetail>(`${base}/${enc(id)}/cancel`, send('POST', { expected_revision, ...(reason?.trim() ? { reason: reason.trim() } : {}) }));

/** The notification entity of a recruitment record is `recruitment:<request id>`. */
export const requestIdOf = (entity: string | null | undefined): string => (entity?.startsWith('recruitment:') ? entity.slice('recruitment:'.length) : '');

export function problemOf(e: unknown): { code: string; field: string; status: number } {
  if (e instanceof AuthApiError) {
    const f = e.problem?.field_errors?.[0];
    return { code: f?.code ?? e.problem?.code ?? 'REQUEST_FAILED', field: f?.field ?? '', status: e.status };
  }
  return { code: 'NETWORK', field: '', status: 0 };
}

type Msg = [string, string];
const STATUS: Record<RStatus, [string, string, string]> = {
  pending: ['Awaiting your decision', 'Menunggu keputusan Anda', 'warning'],
  approved: ['Approved', 'Disetujui', 'success'],
  rejected: ['Rejected', 'Ditolak', 'danger'],
  cancelled: ['Cancelled', 'Dibatalkan', 'neutral'],
};
export const statusLabel = (s: string, en: boolean) => STATUS[s as RStatus]?.[en ? 0 : 1] ?? s;
export const statusTone = (s: string) => STATUS[s as RStatus]?.[2] ?? 'neutral';

/** Stable backend codes → what happened and what the owner can do. Unknown codes are shown verbatim, never hidden. */
const MESSAGES: Record<string, Msg> = {
  ENGINE_REQUIRED: ['Choose an Engine. Crewbit never picks one for you.', 'Pilih Engine. Crewbit tidak pernah memilihnya untuk Anda.'],
  CONFIRMATION_REQUIRED: ['Confirm the approval to continue.', 'Konfirmasikan persetujuan untuk melanjutkan.'],
  CONFIG_NOT_APPLIED: ['The configuration could not be applied exactly as chosen, so nothing was created. Review the choices and try again.', 'Konfigurasi tidak dapat diterapkan persis seperti pilihan, jadi tidak ada yang dibuat. Tinjau pilihan lalu coba lagi.'],
  RECRUITMENT_REVISION_CONFLICT: ['This request changed since you opened it. Reload it to see the latest version.', 'Permintaan ini berubah sejak Anda membukanya. Muat ulang untuk melihat versi terbaru.'],
  RECRUITMENT_NOT_PENDING: ['This request was already decided.', 'Permintaan ini sudah diputuskan.'],
  RECRUITMENT_NOT_FOUND: ['This request no longer exists.', 'Permintaan ini sudah tidak ada.'],
  RECRUITMENT_POLICY_REVOKED: ['Recruitment is no longer authorised for the requesting Crew Member, so this request cannot be approved.', 'Rekrutmen tidak lagi diotorisasi untuk Crew Member pemohon, jadi permintaan ini tidak dapat disetujui.'],
  RECRUITER_UNAVAILABLE: ['The requesting Crew Member is archived or missing.', 'Crew Member pemohon diarsipkan atau tidak ada.'],
  CREW_LIMIT_REACHED: ['The Crew Member limit is reached. Raise it or archive someone first.', 'Batas jumlah Crew Member tercapai. Naikkan batas atau arsipkan seseorang dahulu.'],
  RECRUIT_DEPTH_EXCEEDED: ['This would exceed the recruitment depth limit.', 'Ini akan melebihi batas kedalaman rekrutmen.'],
  DUPLICATE_CREW_MEMBER: ['A Crew Member with this name already exists. Rename the proposal.', 'Crew Member dengan nama ini sudah ada. Ubah nama usulan.'],
  DUPLICATE_RESPONSIBILITIES: ['An existing Crew Member already has these responsibilities.', 'Crew Member yang ada sudah memiliki tanggung jawab ini.'],
  DUPLICATE_REQUEST: ['A request with this name or these duties is already pending.', 'Permintaan dengan nama atau tugas ini sudah menunggu.'],
  MANAGER_OUT_OF_SCOPE: ['The proposed reporting line is outside the requesting Crew Member’s organisation. Choose another.', 'Garis pelaporan yang diusulkan di luar organisasi Crew Member pemohon. Pilih yang lain.'],
  SKILL_NOT_FOUND: ['A selected Skill no longer exists or is disabled.', 'Skill yang dipilih sudah tidak ada atau dinonaktifkan.'],
  CREW_ENGINE_UNAVAILABLE: ['That Engine is not enabled.', 'Engine itu tidak diaktifkan.'],
  CREW_ENGINE_INVALID: ['The selected Engine integration is not valid.', 'Integrasi Engine yang dipilih tidak valid.'],
  CREW_BRAIN_UNAVAILABLE: ['That Brain is not enabled and connected.', 'Brain itu tidak aktif dan terhubung.'],
  CREW_BRAIN_INVALID: ['The selected Brain integration is not valid.', 'Integrasi Brain yang dipilih tidak valid.'],
  CREW_ENGINE_BRAIN_INCOMPATIBLE: ['This Engine cannot use that Brain.', 'Engine ini tidak dapat memakai Brain itu.'],
  CREW_MODEL_UNKNOWN: ['That model is not in the selected Brain’s catalog.', 'Model itu tidak ada dalam katalog Brain yang dipilih.'],
  CREW_MODEL_REQUIRED: ['Select a Model for the chosen Brain.', 'Pilih Model untuk Brain yang dipilih.'],
  CREW_BRAIN_PROVIDER_REQUIRED: ['Select a Brain (AI Provider) before choosing a Model.', 'Pilih Brain (Penyedia AI) sebelum memilih Model.'],
  CREW_FALLBACK_BRAIN_REQUIRED: ['Select a fallback Brain.', 'Pilih Brain cadangan.'],
  CREW_FALLBACK_MODEL_REQUIRED: ['Select a fallback Model.', 'Pilih Model cadangan.'],
  CREW_FALLBACK_NEEDS_PRIMARY: ['Select a Brain and Model before enabling fallback.', 'Pilih Brain dan Model sebelum mengaktifkan fallback.'],
  CREW_FALLBACK_IDENTICAL: ['The fallback must differ from the primary Brain and Model.', 'Fallback harus berbeda dari Brain dan Model utama.'],
  CREW_REPORT_CHANNEL_INVALID: ['That notification channel is not valid.', 'Kanal notifikasi itu tidak valid.'],
  CREW_REPORT_CHANNEL_UNAVAILABLE: ['That notification channel is not enabled for alerts.', 'Kanal notifikasi itu tidak diaktifkan untuk alert.'],
  CREW_MANAGER_INVALID: ['The selected manager does not exist or is archived.', 'Manajer yang dipilih tidak ada atau diarsipkan.'],
  CREW_MANAGER_CYCLE: ['That manager would create a reporting loop.', 'Manajer itu akan membuat siklus pelaporan.'],
  CREW_NAME_REQUIRED: ['Enter a name.', 'Isi nama.'],
  CREW_RESPONSIBILITIES_REQUIRED: ['Describe the responsibilities.', 'Isi tanggung jawab.'],
  FIELD_LENGTH: ['A field is empty or too long.', 'Ada kolom yang kosong atau terlalu panjang.'],
  FIELD_CONTROL_CHARACTER: ['A field contains control characters.', 'Ada kolom yang berisi karakter kontrol.'],
  FIELD_CONTAINS_CREDENTIAL: ['A field looks like a credential. Remove it; credentials never belong here.', 'Ada kolom yang tampak seperti kredensial. Hapus; kredensial tidak boleh ada di sini.'],
  TOO_MANY_ITEMS: ['Too many items in a list.', 'Terlalu banyak item dalam daftar.'],
  CURSOR_INVALID: ['The list position is no longer valid. Reload.', 'Posisi daftar tidak lagi valid. Muat ulang.'],
  UNAUTHENTICATED: ['Sign in again to continue.', 'Masuk kembali untuk melanjutkan.'],
  CSRF_FAILURE: ['Sign in again to make changes.', 'Masuk kembali untuk membuat perubahan.'],
  NETWORK: ['Crewbit could not be reached. Nothing was changed.', 'Crewbit tidak dapat dihubungi. Tidak ada yang diubah.'],
};
/** `fallback` is only used for a code this client does not know; it never invents a success. */
export const messageOf = (code: string, en: boolean) => MESSAGES[code]?.[en ? 0 : 1] ?? (en ? `The request could not be completed (${code}).` : `Permintaan tidak dapat diselesaikan (${code}).`);
/** Errors for which the open review is stale and must be reloaded from the backend before the owner decides again. */
export const staleCodes = new Set(['RECRUITMENT_REVISION_CONFLICT', 'RECRUITMENT_NOT_PENDING', 'RECRUITMENT_NOT_FOUND']);

/** Maps a backend field name to the id of the matching control in the review form. */
export const FIELD_CONTROL: Record<string, string> = {
  name: 'rr-name', description: 'rr-description', responsibilities: 'rr-responsibilities', objectives: 'rr-objectives', instructions: 'rr-instructions',
  engine_integration_id: 'rr-engine', brain_integration_id: 'rr-brain', brain_model: 'rr-model', fallback_brain_integration_id: 'rr-fb-brain', fallback_model: 'rr-fb-model',
  manager_id: 'rr-manager', report_channel_integration_id: 'rr-channel', skill_ids: 'rr-skills',
};

/** What an owner can still configure after approval, via existing owner APIs (the contract's `not_configured`). */
const POST_FIELDS: Record<string, [string, string]> = {
  working_schedule: ['Working schedule', 'Jadwal kerja'],
  operating_mode: ['Operating mode', 'Mode operasi'],
  execution_authorization_resource_limits_token_and_cost_budgets: ['Execution authorization, resource limits, token and cost budgets', 'Otorisasi eksekusi, batas sumber daya, anggaran token dan biaya'],
};
export const postFieldLabel = (f: string, en: boolean) => POST_FIELDS[f]?.[en ? 0 : 1] ?? f;
/** Crewbit's own explanation of the advisory Tool and Knowledge lists, sent by the backend in English. */
export const advisoryNote = (reason: string, en: boolean) =>
  en || !reason.startsWith('Crewbit has no per-Crew Tool or Knowledge assignment')
    ? reason
    : 'Crewbit belum memiliki entitas penetapan Tool atau Knowledge per Crew: daftar ini dicatat untuk pemilik dan tidak ditegakkan maupun diberikan. Akses Tool diputuskan per eksekusi melalui grant dan token eksekusi; Knowledge dijangkau melalui cakupan proyek.';
