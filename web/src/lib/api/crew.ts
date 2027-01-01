// Crew Management client (#186). Types come from the OpenAPI contract; errors keep the server's stable codes.
import { AuthApiError, apiRequest } from './auth';
import type { components } from './generated';

export type CrewMember = components['schemas']['CrewMember'];
export type CrewDetail = components['schemas']['CrewDetail'];
export type CrewFields = components['schemas']['CrewFields'];
export type CrewReadiness = components['schemas']['CrewReadiness'];
export type CrewActivity = components['schemas']['CrewActivityList']['items'][number];

export type CrewCompat = components['schemas']['CrewCompatibilityList']['items'][number];
export const crewCompatibility = () => apiRequest<components['schemas']['CrewCompatibilityList']>(base + '/compatibility');

export interface CrewQuery { q?: string; role?: string; engine_kind?: string; enabled?: boolean; archived?: boolean }

const base = '/api/v1/crew';
const id = encodeURIComponent;
const post = (path: string, body: unknown) => ({ method: 'POST', body: JSON.stringify(body) });

export function listCrew(q: CrewQuery = {}) {
  const p = new URLSearchParams();
  if (q.q?.trim()) p.set('q', q.q.trim());
  if (q.role) p.set('role', q.role);
  if (q.engine_kind) p.set('engine_kind', q.engine_kind);
  if (q.enabled !== undefined) p.set('enabled', String(q.enabled));
  if (q.archived) p.set('archived', 'true');
  const qs = p.toString();
  return apiRequest<{ items: CrewDetail[] }>(base + (qs ? '?' + qs : ''));
}
export const getCrew = (m: string) => apiRequest<CrewDetail>(`${base}/${id(m)}`);
export const createCrew = (f: CrewFields) => apiRequest<CrewMember>(base, post('', f));
export const editCrew = (m: string, f: CrewFields, row_version: number) => apiRequest<CrewMember>(`${base}/${id(m)}`, { method: 'PATCH', body: JSON.stringify({ ...f, row_version }) });
export const removeCrew = (m: string) => apiRequest<void>(`${base}/${id(m)}`, { method: 'DELETE' });
export const setCrewEnabled = (m: string, enabled: boolean) => apiRequest<CrewMember>(`${base}/${id(m)}/enabled`, post('', { enabled }));
export const setCrewArchived = (m: string, archived: boolean) => apiRequest<CrewMember>(`${base}/${id(m)}/archived`, post('', { archived }));
export const duplicateCrew = (m: string) => apiRequest<CrewMember>(`${base}/${id(m)}/duplicate`, post('', {}));
export const crewActivity = (m: string) => apiRequest<{ items: CrewActivity[] }>(`${base}/${id(m)}/activity`);
export const assignCrewSkill = (m: string, skill: string) => apiRequest<CrewDetail>(`${base}/${id(m)}/skills/${id(skill)}`, { method: 'PUT' });
export const unassignCrewSkill = (m: string, skill: string) => apiRequest<void>(`${base}/${id(m)}/skills/${id(skill)}`, { method: 'DELETE' });

export function crewProblem(e: unknown): { code: string; field: string; status: number } {
  if (e instanceof AuthApiError) {
    const f = e.problem?.field_errors?.[0];
    return { code: f?.code ?? e.problem?.code ?? 'REQUEST_FAILED', field: f?.field ?? '', status: e.status };
  }
  return { code: 'NETWORK', field: '', status: 0 };
}

type Msg = [string, string];
const MESSAGES: Record<string, Msg> = {
  CREW_FIELD_LENGTH: ['A field is empty or too long.', 'Ada kolom yang kosong atau terlalu panjang.'],
  CREW_FIELD_CONTROL_CHARACTER: ['A field contains control characters.', 'Ada kolom yang berisi karakter kontrol.'],
  CREW_NAME_REQUIRED: ['Enter a name.', 'Isi nama.'],
  CREW_RESPONSIBILITIES_REQUIRED: ['Describe the responsibilities.', 'Isi tanggung jawab.'],
  CREW_BRAIN_PROVIDER_REQUIRED: ['Select a Brain provider.', 'Pilih penyedia Brain.'],
  CREW_MODEL_REQUIRED: ['Enter a model.', 'Isi model.'],
  CREW_REPORT_CHANNEL_INVALID: ['That notification channel is not valid.', 'Kanal notifikasi itu tidak valid.'],
  CREW_REPORT_CHANNEL_UNAVAILABLE: ['That notification channel is not enabled for alerts.', 'Kanal notifikasi itu tidak diaktifkan untuk alert.'],
  CREW_ENGINE_UNAVAILABLE: ['That Engine is not enabled.', 'Engine itu tidak diaktifkan.'],
  CREW_BRAIN_UNAVAILABLE: ['That Brain is not enabled and connected.', 'Brain itu tidak aktif dan terhubung.'],
  CREW_ENGINE_BRAIN_INCOMPATIBLE: ['This Engine cannot use that Brain.', 'Engine ini tidak dapat memakai Brain itu.'],
  CREW_FALLBACK_BRAIN_REQUIRED: ['Select a fallback Brain.', 'Pilih Brain cadangan.'],
  CREW_FALLBACK_MODEL_REQUIRED: ['Select a fallback Model.', 'Pilih Model cadangan.'],
  CREW_FALLBACK_NEEDS_PRIMARY: ['Select a Brain and Model before enabling fallback.', 'Pilih Brain dan Model sebelum mengaktifkan fallback.'],
  CREW_FALLBACK_IDENTICAL: ['The fallback must differ from the primary Brain and Model.', 'Fallback harus berbeda dari Brain dan Model utama.'],
  CREW_MANAGER_SELF: ['A Crew Member cannot report to themselves.', 'Crew Member tidak dapat melapor ke dirinya sendiri.'],
  CREW_MANAGER_CYCLE: ['That manager would create a reporting loop.', 'Manajer itu akan membuat siklus pelaporan.'],
  CREW_MANAGER_INVALID: ['The selected manager does not exist or is archived.', 'Manajer yang dipilih tidak ada atau diarsipkan.'],
  CREW_ENGINE_INVALID: ['The selected Engine integration is not valid.', 'Integrasi Engine yang dipilih tidak valid.'],
  CREW_BRAIN_INVALID: ['The selected Brain integration is not valid.', 'Integrasi Brain yang dipilih tidak valid.'],
  CREW_MODEL_UNKNOWN: ['That model identifier is not known to the selected Brain.', 'Pengenal model itu tidak dikenal oleh Brain yang dipilih.'],
  CREW_VERSION_CONFLICT: ['This Crew Member changed. Reopen it and try again.', 'Crew Member ini berubah. Buka kembali lalu coba lagi.'],
  CREW_IN_USE: ['Other Crew Members still depend on this one. Reassign them first.', 'Crew Member lain masih bergantung pada ini. Tetapkan ulang terlebih dahulu.'],
  CREW_ARCHIVED: ['Archived Crew Members cannot be changed. Restore it first.', 'Crew Member yang diarsipkan tidak dapat diubah. Pulihkan terlebih dahulu.'],
  CREW_SKILL_DUPLICATE: ['That Skill is already assigned.', 'Skill itu sudah ditetapkan.'],
  CREW_SKILL_NOT_FOUND: ['That Skill no longer exists.', 'Skill itu sudah tidak ada.'],
  CREW_SKILL_LIMIT: ['The Skill limit for one Crew Member was reached.', 'Batas Skill untuk satu Crew Member tercapai.'],
  CREW_NOT_FOUND: ['This Crew Member no longer exists.', 'Crew Member ini sudah tidak ada.'],
  CREW_ACTOR_NOT_AUTHORISED: ['This action is reserved for the workspace owner.', 'Tindakan ini hanya untuk pemilik workspace.']
};
export function crewMessage(code: string, en: boolean): string {
  const m = MESSAGES[code];
  return m ? m[en ? 0 : 1] : en ? 'The request could not be completed.' : 'Permintaan tidak dapat diselesaikan.';
}
const REASONS: Record<string, Msg> = {
  ENGINE_NOT_ASSIGNED: ['No Engine assigned', 'Belum ada Engine'],
  ENGINE_INTEGRATION_MISSING: ['The assigned Engine integration was removed', 'Integrasi Engine yang ditetapkan sudah dihapus'],
  ENGINE_DISABLED: ['The Engine integration is disabled', 'Integrasi Engine dinonaktifkan'],
  ENGINE_UNAVAILABLE: ['The Engine is unavailable', 'Engine tidak tersedia'],
  ENGINE_EXECUTION_UNVERIFIED: ['The Engine login has not been tested: use “Test Engine login” in Integrations (detection alone is not enough)', 'Login Engine belum diuji: pakai “Uji login Engine” di Integrasi (deteksi saja tidak cukup)'],
  BRAIN_NOT_ASSIGNED: ['No Brain configured', 'Belum ada Brain'],
  BRAIN_INTEGRATION_MISSING: ['The Brain integration was removed', 'Integrasi Brain sudah dihapus'],
  BRAIN_MODEL_NOT_SELECTED: ['No model selected', 'Belum ada model dipilih'],
  BRAIN_DISABLED: ['The Brain integration is disabled', 'Integrasi Brain dinonaktifkan'],
  BRAIN_UNAVAILABLE: ['The Brain is unavailable', 'Brain tidak tersedia'],
  BRAIN_NOT_VERIFIED: ['The Brain connection is not verified', 'Koneksi Brain belum diverifikasi'],
  BRAIN_LEGACY_ENGINE_MANAGED: ['Engine-managed intelligence is no longer supported: select a Brain and Model', 'Kecerdasan yang dikelola Engine tidak lagi didukung: pilih Brain dan Model'],
  BRAIN_MODEL_REMOVED: ['The selected model is no longer in the Brain catalog', 'Model yang dipilih tidak lagi ada di katalog Brain'],
  ENGINE_BRAIN_INCOMPATIBLE: ['This Engine cannot use the selected Brain', 'Engine ini tidak dapat memakai Brain yang dipilih'],
  SKILL_DISABLED: ['An assigned Skill is disabled', 'Ada Skill yang ditetapkan dinonaktifkan']
};
export const reasonText = (code: string, en: boolean) => (REASONS[code] ? REASONS[code]![en ? 0 : 1] : code);
export const readinessLabel = (s: string, en: boolean) =>
  ({ draft: ['Draft', 'Draf'], incomplete: ['Incomplete', 'Belum lengkap'], ready: ['Ready', 'Siap'], unavailable: ['Unavailable', 'Tidak tersedia'], disabled: ['Disabled', 'Nonaktif'] } as Record<string, Msg>)[s]?.[en ? 0 : 1] ?? s;
export const readinessTone = (s: string) => (s === 'ready' ? 'success' : s === 'unavailable' ? 'warning' : 'neutral');
/** Internal title the backend assigns when none is given; the form no longer asks for one. */
export const DEFAULT_ROLE = 'Crew Member';
/** Integration kinds that can deliver reports; Notification In-app is the implicit default and has no instance. */
export const NOTIFY_KINDS = ['telegram', 'discord', 'email', 'webhooks'];
export const ENGINE_KINDS = ['hermes', 'open_code', 'codex', 'claude_code', 'adapter', 'custom'];
export const BRAIN_KINDS = ['anthropic', 'openai', 'custom-model'];

const FALLBACK: Record<string, Msg> = {
  FALLBACK_INCOMPLETE: ['Fallback is incomplete', 'Fallback belum lengkap'],
  FALLBACK_BRAIN_MISSING: ['The fallback Brain was removed', 'Brain cadangan sudah dihapus'],
  FALLBACK_BRAIN_UNAVAILABLE: ['The fallback Brain is not enabled and connected', 'Brain cadangan tidak aktif dan terhubung'],
  FALLBACK_MODEL_REMOVED: ['The fallback model is no longer in its catalog', 'Model cadangan tidak lagi ada di katalognya'],
  FALLBACK_INCOMPATIBLE: ['The Engine cannot use the fallback Brain', 'Engine tidak dapat memakai Brain cadangan']
};
export const fallbackText = (code: string | null | undefined, en: boolean) => (code && FALLBACK[code] ? FALLBACK[code]![en ? 0 : 1] : '');
export const compatLabel = (s: string, en: boolean) =>
  ({ compatible: ['Compatible', 'Kompatibel'], incompatible: ['Incompatible', 'Tidak kompatibel'], unverified: ['Unverified', 'Belum diverifikasi'], unavailable: ['Unavailable', 'Tidak tersedia'] } as Record<string, Msg>)[s]?.[en ? 0 : 1] ?? s;

// ---- Crew executions (#186, slice 4): thin client over the existing Execution Manager API ----
export type CrewExecution = components['schemas']['CrewExecution'];
export type CrewExecutionEvent = components['schemas']['CrewExecutionEvent'];
export type CrewGrants = components['schemas']['CrewGrants'];
export type CrewPolicy = components['schemas']['CrewPolicy'];
export interface ExecutionQuery { crew_id?: string; project_id?: string; state?: string; engine_kind?: string; offset?: number; limit?: number }
export const EXEC_DEFAULTS = { max_duration_s: 600, max_requests: 60, max_tokens: 200000, max_fallbacks: 1 };
export const EXEC_ACTIVE = ['queued', 'running'];

export function listExecutions(q: ExecutionQuery = {}) {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(q)) if (v !== undefined && v !== '') p.set(k, String(v));
  const qs = p.toString();
  return apiRequest<{ items: CrewExecution[] }>('/api/v1/crew-executions' + (qs ? '?' + qs : ''));
}
export const getExecution = (e: string) => apiRequest<CrewExecution>(`/api/v1/crew-executions/${id(e)}`);
export const executionEvents = (e: string) => apiRequest<{ items: CrewExecutionEvent[] }>(`/api/v1/crew-executions/${id(e)}/events`);
export const cancelExecution = (e: string) => apiRequest<{ state?: string }>(`/api/v1/crew-executions/${id(e)}/cancel`, { method: 'POST' });
export const crewGrants = (m: string) => apiRequest<CrewGrants>(`${base}/${id(m)}/grants`);
export const setCrewGrants = (m: string, g: CrewGrants) => apiRequest<CrewGrants>(`${base}/${id(m)}/grants`, { method: 'PUT', body: JSON.stringify(g) });
export const crewPolicy = () => apiRequest<CrewPolicy>('/api/v1/crew-policy');
/** Optimistic update: the stored allow-lists are sent back unchanged (they are legacy fields and gate nothing). */
export function setCrewPolicy(p: CrewPolicy) {
  const { row_version, updated_at, ...values } = p;
  void updated_at;
  return apiRequest<CrewPolicy>('/api/v1/crew-policy', { method: 'PUT', body: JSON.stringify({ ...values, expected_version: row_version }) });
}
export function startExecution(m: string, body: { project_id: string; task: string; task_ref?: string | null; max_duration_s: number; max_requests: number; max_tokens: number; max_fallbacks: number }, key: string) {
  return apiRequest<CrewExecution>(`${base}/${id(m)}/executions`, { method: 'POST', body: JSON.stringify(body), headers: { 'Idempotency-Key': key } });
}

const EXEC_MESSAGES: Record<string, Msg> = {
  CREW_NOT_CONFIGURED: ['This Crew Member is not fully configured (Engine, Brain and Model).', 'Crew Member ini belum dikonfigurasi lengkap (Engine, Brain, dan Model).'],
  CREW_DISABLED: ['This Crew Member is disabled. Enable it first.', 'Crew Member ini nonaktif. Aktifkan terlebih dahulu.'],
  CREW_ENGINE_UNAVAILABLE: ['The assigned Engine is not enabled.', 'Engine yang ditetapkan tidak aktif.'],
  ENGINE_CANNOT_ENFORCE_BRAIN: ['This Engine cannot be forced to use the assigned Brain, so it cannot run.', 'Engine ini tidak dapat dipaksa memakai Brain yang ditetapkan, sehingga tidak dapat dijalankan.'],
  ENGINE_RUNNER_UNAVAILABLE: ['No production runner exists for this Engine yet.', 'Belum ada runner produksi untuk Engine ini.'],
  CREW_ENGINE_BRAIN_INCOMPATIBLE: ['The Engine and the Brain are not compatible.', 'Engine dan Brain tidak kompatibel.'],
  CREW_BRAIN_UNAVAILABLE: ['The assigned Brain is not enabled and connected.', 'Brain yang ditetapkan tidak aktif dan terhubung.'],
  CREW_MODEL_UNKNOWN: ['The assigned Model is not known to the Brain.', 'Model yang ditetapkan tidak dikenal oleh Brain.'],
  CREW_FALLBACK_INVALID: ['The configured fallback is not usable.', 'Fallback yang dikonfigurasi tidak dapat dipakai.'],
  TASK_CLAIMED: ['An execution is already working on this Task.', 'Sebuah eksekusi sedang mengerjakan Task ini.'],
  CREW_BUSY: ['This Crew Member is already working on an execution.', 'Crew Member ini sedang menjalankan eksekusi.'],
  EXECUTION_LIMIT: ['The maximum number of simultaneous executions is reached. Try again when one finishes.', 'Batas eksekusi bersamaan tercapai. Coba lagi setelah ada yang selesai.'],
  LIMIT_INVALID: ['An execution limit is outside the allowed range.', 'Ada batas eksekusi di luar rentang yang diizinkan.'],
  TASK_INVALID: ['Enter the task (1–8000 characters).', 'Isi tugas (1–8000 karakter).'],
  PROJECT_NOT_FOUND: ['Choose an existing Project.', 'Pilih Project yang ada.'],
  NETWORK: ['The server could not be reached.', 'Server tidak dapat dihubungi.'],
};
export const execMessage = (code: string, en: boolean) => (EXEC_MESSAGES[code] ? EXEC_MESSAGES[code]![en ? 0 : 1] : en ? `The execution could not be started (${code}).` : `Eksekusi tidak dapat dimulai (${code}).`);

const OUTCOMES: Record<string, Msg> = {
  CANCELLED: ['Cancelled by the owner', 'Dibatalkan oleh pemilik'],
  TIMEOUT: ['The duration limit was reached', 'Batas durasi tercapai'],
  BUDGET_EXCEEDED: ['A request or token limit was reached', 'Batas permintaan atau token tercapai'],
  RUNNER_LOST: ['The runner was lost (restart or crash); nothing was retried', 'Runner hilang (restart atau crash); tidak ada yang diulang'],
  ENGINE_EXIT_NONZERO: ['The Engine exited with an error', 'Engine berhenti dengan galat'],
  ENGINE_START_FAILED: ['The Engine could not be started', 'Engine tidak dapat dimulai'],
  ENGINE_BRAIN_PROTOCOL_UNSUPPORTED: ['The Engine cannot speak the Brain’s API', 'Engine tidak mendukung API Brain'],
  PROVIDER_FAILED: ['The Brain reported an error', 'Brain melaporkan galat'],
};
export const outcomeText = (code: string | null | undefined, en: boolean) => (!code ? '' : OUTCOMES[code] ? OUTCOMES[code]![en ? 0 : 1] : code);
export const execStateLabel = (s: string, en: boolean) =>
  ({ queued: ['Queued', 'Antre'], running: ['Running', 'Berjalan'], completed: ['Completed', 'Selesai'], failed: ['Failed', 'Gagal'], cancelled: ['Cancelled', 'Dibatalkan'], interrupted: ['Interrupted', 'Terputus'] } as Record<string, Msg>)[s]?.[en ? 0 : 1] ?? s;
export const execTone = (s: string) => (s === 'completed' ? 'success' : s === 'failed' || s === 'interrupted' ? 'danger' : s === 'running' || s === 'queued' ? 'warning' : 'neutral');
export const usageBasisLabel = (b: string | undefined, en: boolean) =>
  ({ measured: ['Measured', 'Terukur'], partial: ['Partly measured', 'Sebagian terukur'], unavailable: ['Unavailable', 'Tidak tersedia'] } as Record<string, Msg>)[b ?? '']?.[en ? 0 : 1] ?? '';
