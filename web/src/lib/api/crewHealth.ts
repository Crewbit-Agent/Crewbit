// Crew Health & Recovery client (#205). Health is derived by the backend from persisted state; nothing here probes a provider.
import { apiRequest } from './auth';
import type { components } from './generated';
import type { Scheduling } from './crewSchedule';

export type HealthItem = components['schemas']['CrewHealthItem'] & {
  /** A fourth, independent dimension (#207): Off duty and Paused are schedule facts, never failures. */
  scheduling: Scheduling;
  /** Task continuity (#207 Slice 3c): a fifth, independent dimension. It never changes `attention`; no Task simply means idle. */
  work: { unfinished: number; needs_owner: boolean; blocked?: number; review_required?: number; recovery_required?: number; awaiting_verification?: number; budget_exhausted?: number; repository_changed?: number; evidence_changed?: number };
  engine: Integ | null; brain: Integ | null;
  fallback: { enabled: boolean; state: string; code: string | null; brain_integration_id: string | null; model: string | null };
  configuration: { state: string; readiness: string; reasons: { code: string; fix: string }[] };
  availability: { state: string; basis: string };
  activity: { state: string; kind?: 'none' | 'execution' | 'discovery'; execution: null | { id: string; state: string; project_id: string; task_ref: string | null; started_at: number | null; created_at: number; elapsed_ms: number | null }; discovery?: null | { turn_id: string; session_id: string; state: string; started_at: number | null; created_at: number; elapsed_ms: number | null } };
  latest_execution: null | { id: string; state: string; outcome_code: string | null; at: number };
  incidents: { unresolved: number; latest_at: number | null };
  history: { total: number; completed: number; failed: number; cancelled: number; interrupted: number; success_rate: number | null };
  usage: { basis: string; provider_requests: number | null; input_tokens: number | null; output_tokens: number | null; cost: { state: string } };
  /** Project Discovery (#226): usage attributed to discovery sessions, never to a Project or Task. */
  discovery?: {
    active: boolean;
    attribution: 'discovery_session';
    history: { total: number; completed: number; failed: number; cancelled: number; interrupted: number };
    usage: { basis: string; provider_requests: number | null; input_tokens: number | null; output_tokens: number | null; cost: { state: string } };
    sessions: { session_id: string; title: string; turns: number; completed: number; failed: number; cancelled: number; interrupted: number; active: number; last_at: number; attribution: string; usage: { basis: string; provider_requests: number | null; input_tokens: number | null; output_tokens: number | null; cost: { state: string } } }[];
  };
};
export interface Integ { id: string; kind: string; enabled: boolean; status: string; version: string | null; error_code: string | null; verified_at: number | null; verification: string; stale: boolean }
export type HealthOverview = components['schemas']['CrewHealthOverview'];
export type HealthList = Omit<components['schemas']['CrewHealthList'], 'items'> & { items: HealthItem[] };
export interface HealthDetail {
  item: HealthItem; skills: { skill_id: string; title: string; enabled: boolean }[]; tools: string[];
  grants: { recruit: boolean; knowledge_write: boolean; skill_write: boolean; report: boolean };
  runner: null | { kind: string; can_execute: boolean; blocked_by: string | null; checkpoint: string; resume: string; session_continuation: string; streaming: string; planning_boundary?: string; planning_boundary_enforced?: boolean; discovery_blocked_by?: string | null };
  recent_incidents: Incident[]; observed_at: number;
}
export type Incident = components['schemas']['RecoveryIncident'];
export type IncidentDetail = components['schemas']['RecoveryIncidentDetail'] & {
  limits: { max_duration_s: number; max_requests: number; max_tokens: number; max_fallbacks: number };
  consumed: { provider_requests: number; input_tokens: number; output_tokens: number; usage_basis: string };
};
export type IncidentPage = components['schemas']['RecoveryIncidentPage'];

const qs = (o: Record<string, string | number | boolean | undefined>) => {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(o)) if (v !== undefined && v !== '' && v !== false) p.set(k, String(v));
  const s = p.toString();
  return s ? '?' + s : '';
};
const id = encodeURIComponent;
export const listHealth = (q: { q?: string; config?: string; availability?: string; activity?: string; attention?: boolean; scheduling?: string; offset?: number; limit?: number } = {}) =>
  apiRequest<HealthList>('/api/v1/crew-health' + qs(q));
export const getHealth = (m: string) => apiRequest<HealthDetail>(`/api/v1/crew-health/${id(m)}`);
export interface IncidentQuery { q?: string; crew_id?: string; project_id?: string; category?: string; eligibility?: string; review?: string; range?: string; offset?: number; limit?: number }
export const listIncidents = (q: IncidentQuery = {}) => apiRequest<IncidentPage>('/api/v1/crew-recovery/incidents' + qs({ ...q }));
export const getIncident = (e: string) => apiRequest<IncidentDetail>(`/api/v1/crew-recovery/incidents/${id(e)}`);
export const acknowledgeIncident = (e: string) => apiRequest<IncidentDetail>(`/api/v1/crew-recovery/incidents/${id(e)}/acknowledge`, { method: 'POST' });
export const resolveIncident = (e: string, reason: string) =>
  apiRequest<IncidentDetail>(`/api/v1/crew-recovery/incidents/${id(e)}/resolve`, { method: 'POST', body: JSON.stringify(reason.trim() ? { reason: reason.trim() } : {}) });
export interface RetryBody { task: string; confirm_cost: boolean; max_duration_s?: number; max_requests?: number; max_tokens?: number; max_fallbacks?: number }
export const retryIncident = (e: string, body: RetryBody, key: string) =>
  apiRequest<components['schemas']['CrewExecution']>(`/api/v1/crew-recovery/incidents/${id(e)}/retry`, { method: 'POST', body: JSON.stringify(body), headers: { 'Idempotency-Key': key } });

type Msg = [string, string];
const pick = (m: Msg, en: boolean) => m[en ? 0 : 1];

const CATEGORY: Record<string, { label: Msg; why: Msg; fix: Msg; open?: 'integrations' }> = {
  engine_unavailable: { label: ['Engine unavailable', 'Engine tidak tersedia'], why: ['The Engine could not be found or started for this run.', 'Engine tidak ditemukan atau tidak dapat dimulai untuk eksekusi ini.'], fix: ['Check the Engine in Integration, then retry.', 'Periksa Engine di Integrasi, lalu coba lagi.'], open: 'integrations' },
  engine_process_failure: { label: ['Engine process failure', 'Proses Engine gagal'], why: ['The Engine process failed or exited with an error.', 'Proses Engine gagal atau berhenti dengan galat.'], fix: ['Inspect the execution events, then retry.', 'Periksa peristiwa eksekusi, lalu coba lagi.'] },
  brain_unavailable: { label: ['Brain unavailable', 'Brain tidak tersedia'], why: ['The assigned Brain could not serve the request.', 'Brain yang ditetapkan tidak dapat melayani permintaan.'], fix: ['Verify the Brain in Integration, then retry.', 'Verifikasi Brain di Integrasi, lalu coba lagi.'], open: 'integrations' },
  model_unavailable: { label: ['Model unavailable', 'Model tidak tersedia'], why: ['The assigned Model is not available from the Brain.', 'Model yang ditetapkan tidak tersedia dari Brain.'], fix: ['Choose an available Model for this Crew Member.', 'Pilih Model yang tersedia untuk Crew Member ini.'], open: 'integrations' },
  provider_timeout: { label: ['Provider timeout', 'Provider melewati batas waktu'], why: ['The provider did not answer in time.', 'Provider tidak menjawab tepat waktu.'], fix: ['Retry when the provider is reachable.', 'Coba lagi saat provider dapat dijangkau.'] },
  provider_rate_limit: { label: ['Provider rate limit', 'Batas laju provider'], why: ['The provider limited the request rate or quota.', 'Provider membatasi laju permintaan atau kuota.'], fix: ['Wait for the limit to reset, then retry.', 'Tunggu batas diatur ulang, lalu coba lagi.'] },
  provider_authentication: { label: ['Provider authentication failure', 'Autentikasi provider gagal'], why: ['The provider rejected the credentials.', 'Provider menolak kredensial.'], fix: ['Update the credential in Integration (never in chat or logs), then retry.', 'Perbarui kredensial di Integrasi (jangan lewat chat atau log), lalu coba lagi.'], open: 'integrations' },
  fallback_failure: { label: ['Fallback failure', 'Fallback gagal'], why: ['The primary and the configured fallback both failed.', 'Brain utama dan fallback yang dikonfigurasi sama-sama gagal.'], fix: ['Verify both Brains in Integration, then retry.', 'Verifikasi kedua Brain di Integrasi, lalu coba lagi.'], open: 'integrations' },
  budget_exceeded: { label: ['Execution budget exceeded', 'Anggaran eksekusi terlampaui'], why: ['A request, token or tool limit approved for this run was reached.', 'Batas permintaan, token, atau tool yang disetujui untuk eksekusi ini tercapai.'], fix: ['Retry only with a higher limit you explicitly approve.', 'Coba lagi hanya dengan batas lebih tinggi yang Anda setujui secara eksplisit.'] },
  execution_timeout: { label: ['Execution time limit', 'Batas waktu eksekusi'], why: ['The duration limit approved for this run was reached.', 'Batas durasi yang disetujui untuk eksekusi ini tercapai.'], fix: ['Retry with a longer duration if the task needs it.', 'Coba lagi dengan durasi lebih panjang bila tugas membutuhkannya.'] },
  execution_interrupted: { label: ['Execution interrupted', 'Eksekusi terputus'], why: ['The runner was lost (restart or crash) and its lease expired. Nothing was retried.', 'Runner hilang (restart atau crash) dan lease-nya kedaluwarsa. Tidak ada yang diulang.'], fix: ['Check the execution events, then retry if no side effects are possible.', 'Periksa peristiwa eksekusi, lalu coba lagi bila tidak ada kemungkinan efek samping.'] },
  tool_authorization: { label: ['Tool authorization failure', 'Otorisasi tool gagal'], why: ['A tool call was refused by the execution’s authorization.', 'Panggilan tool ditolak oleh otorisasi eksekusi.'], fix: ['Review the Crew Member’s authorized tools. This is never retried automatically.', 'Tinjau tool yang diotorisasi untuk Crew Member. Ini tidak pernah diulang otomatis.'] },
  incompatible_configuration: { label: ['Incompatible configuration', 'Konfigurasi tidak kompatibel'], why: ['The Engine cannot work with this Brain or autonomy setting.', 'Engine tidak dapat bekerja dengan Brain atau pengaturan otonomi ini.'], fix: ['Change the Engine or Brain of the Crew Member.', 'Ubah Engine atau Brain Crew Member.'] },
  safe_continuation_unavailable: { label: ['Safe continuation unavailable', 'Kelanjutan aman tidak tersedia'], why: ['The run stopped where safe continuation could not be guaranteed.', 'Eksekusi berhenti di titik yang kelanjutannya tidak dapat dijamin aman.'], fix: ['Review what the run did; start a new run manually if appropriate.', 'Tinjau apa yang dilakukan eksekusi; mulai eksekusi baru secara manual bila sesuai.'] },
  other: { label: ['Unclassified failure', 'Kegagalan tak terklasifikasi'], why: ['The failure does not match a known category.', 'Kegagalan tidak cocok dengan kategori yang dikenal.'], fix: ['Inspect the execution events before deciding.', 'Periksa peristiwa eksekusi sebelum memutuskan.'] },
};
export const CATEGORIES = Object.keys(CATEGORY);
export const categoryLabel = (c: string, en: boolean) => (CATEGORY[c] ?? CATEGORY.other!).label[en ? 0 : 1];
export const categoryWhy = (c: string, en: boolean) => pick((CATEGORY[c] ?? CATEGORY.other!).why, en);
export const categoryFix = (c: string, en: boolean) => pick((CATEGORY[c] ?? CATEGORY.other!).fix, en);
export const categoryOpensIntegration = (c: string) => CATEGORY[c]?.open === 'integrations';

const ELIG: Record<string, [Msg, string]> = {
  recoverable: [['Recoverable', 'Dapat dipulihkan'], 'success'],
  conditional: [['Conditionally recoverable', 'Dapat dipulihkan bersyarat'], 'info'],
  not_recoverable: [['Not recoverable', 'Tidak dapat dipulihkan'], 'danger'],
  owner_action: [['Requires owner action', 'Perlu tindakan pemilik'], 'warning'],
  unavailable: [['Recovery unavailable', 'Pemulihan tidak tersedia'], 'neutral'],
};
export const ELIGIBILITIES = Object.keys(ELIG);
export const eligibilityLabel = (e: string, en: boolean) => pick((ELIG[e] ?? ELIG.owner_action!)[0], en);
export const eligibilityTone = (e: string) => (ELIG[e] ?? ELIG.owner_action!)[1];
export const REVIEW_STATES = ['unacknowledged', 'acknowledged', 'resolved'];
export const reviewLabel = (s: string, en: boolean) => pick(({ unacknowledged: ['Unacknowledged', 'Belum diakui'], acknowledged: ['Acknowledged', 'Diakui'], resolved: ['Resolved', 'Selesai'] } as Record<string, Msg>)[s] ?? [s, s], en);

const REFUSAL: Record<string, Msg> = {
  COST_CONFIRMATION_REQUIRED: ['Confirm that the retry may use the provider and incur cost.', 'Konfirmasikan bahwa percobaan ulang boleh memakai provider dan menimbulkan biaya.'],
  RETRY_NOT_RECOVERABLE: ['This failure is never retried: it is a security or compatibility failure.', 'Kegagalan ini tidak pernah diulang: ini kegagalan keamanan atau kompatibilitas.'],
  RETRY_SIDE_EFFECTS: ['External side effects are possible, so recovery is stopped for owner review.', 'Efek samping eksternal mungkin terjadi, sehingga pemulihan dihentikan untuk ditinjau pemilik.'],
  SAFE_CONTINUATION_UNAVAILABLE: ['Safe continuation cannot be guaranteed, so this run is not replayed.', 'Kelanjutan aman tidak dapat dijamin, sehingga eksekusi ini tidak diulang.'],
  INCIDENT_RESOLVED: ['This incident is resolved; start a new run from the Members tab instead.', 'Insiden ini sudah selesai; mulai eksekusi baru dari tab Members.'],
  ACKNOWLEDGEMENT_REQUIRED: ['Acknowledge the incident first: it needs your review before a retry.', 'Akui insiden terlebih dahulu: perlu ditinjau sebelum dicoba ulang.'],
  NEW_LIMITS_REQUIRED: ['Set a higher limit that you approve for this retry.', 'Tetapkan batas lebih tinggi yang Anda setujui untuk percobaan ulang ini.'],
  RETRY_EXISTS: ['A retry of this incident already exists.', 'Percobaan ulang untuk insiden ini sudah ada.'],
  RETRY_LIMIT: ['The retry limit for this incident was reached.', 'Batas percobaan ulang untuk insiden ini tercapai.'],
  RETRY_NOT_ELIGIBLE: ['This execution cannot be retried.', 'Eksekusi ini tidak dapat dicoba ulang.'],
  RESUME_UNSUPPORTED: ['Resume is not supported by any production runner.', 'Resume tidak didukung runner produksi mana pun.'],
  CREW_BUSY: ['This Crew Member is already working on an execution.', 'Crew Member ini sedang menjalankan eksekusi.'],
  CREW_DISABLED: ['This Crew Member is disabled.', 'Crew Member ini nonaktif.'],
  CREW_NOT_CONFIGURED: ['This Crew Member is not fully configured.', 'Crew Member ini belum dikonfigurasi lengkap.'],
  CREW_ENGINE_UNAVAILABLE: ['The assigned Engine is not enabled.', 'Engine yang ditetapkan tidak aktif.'],
  CREW_BRAIN_UNAVAILABLE: ['The assigned Brain is not enabled and connected.', 'Brain yang ditetapkan tidak aktif dan terhubung.'],
  CREW_MODEL_UNKNOWN: ['The assigned Model is not available.', 'Model yang ditetapkan tidak tersedia.'],
  ENGINE_RUNNER_UNAVAILABLE: ['No production runner exists for this Engine.', 'Belum ada runner produksi untuk Engine ini.'],
  ENGINE_CANNOT_ENFORCE_BRAIN: ['This Engine cannot be forced to use the assigned Brain.', 'Engine ini tidak dapat dipaksa memakai Brain yang ditetapkan.'],
  CREW_ENGINE_BRAIN_INCOMPATIBLE: ['The Engine and the Brain are not compatible.', 'Engine dan Brain tidak kompatibel.'],
  EXECUTION_LIMIT: ['The maximum number of simultaneous executions is reached.', 'Batas eksekusi bersamaan tercapai.'],
  TASK_INVALID: ['Enter the task (1–8000 characters).', 'Isi tugas (1–8000 karakter).'],
  LIMIT_INVALID: ['A limit is outside the allowed range.', 'Ada batas di luar rentang yang diizinkan.'],
  PROJECT_NOT_FOUND: ['The project no longer exists.', 'Proyek sudah tidak ada.'],
};
export const refusalMessage = (code: string, en: boolean) => (REFUSAL[code] ? pick(REFUSAL[code]!, en) : en ? `The request was refused (${code || 'error'}).` : `Permintaan ditolak (${code || 'galat'}).`);
/** Why Resume is unavailable, from the backend's stable reason. */
export const resumeReason = (code: string, en: boolean) =>
  pick(({
    ENGINE_CHECKPOINT_UNSUPPORTED: ['This Engine’s runner does not persist checkpoints, so a run cannot be resumed.', 'Runner Engine ini tidak menyimpan checkpoint, sehingga eksekusi tidak dapat dilanjutkan.'],
    NO_CHECKPOINT: ['No checkpoint was recorded for this run.', 'Tidak ada checkpoint yang tercatat untuk eksekusi ini.'],
    RESUME_NOT_IMPLEMENTED: ['Resume is not implemented for this Engine.', 'Resume belum diimplementasikan untuk Engine ini.'],
    RUNNER_CANNOT_RESUME: ['No production runner can resume a run.', 'Tidak ada runner produksi yang dapat melanjutkan eksekusi.'],
  } as Record<string, Msg>)[code] ?? ['Resume is unavailable.', 'Resume tidak tersedia.'], en);

export const AVAIL: Record<string, [Msg, string]> = {
  available: [['Available', 'Tersedia'], 'success'], unavailable: [['Unavailable', 'Tidak tersedia'], 'danger'],
  degraded: [['Degraded', 'Menurun'], 'warning'], unknown: [['Unknown', 'Tidak diketahui'], 'neutral'],
};
export const CONFIG: Record<string, [Msg, string]> = {
  ready: [['Ready', 'Siap'], 'success'], incomplete: [['Incomplete', 'Belum lengkap'], 'warning'],
  disabled: [['Disabled', 'Nonaktif'], 'neutral'], incompatible: [['Incompatible', 'Tidak kompatibel'], 'danger'],
};
export const ACTIVITY: Record<string, [Msg, string]> = {
  idle: [['Idle', 'Menganggur'], 'neutral'], queued: [['Queued', 'Antre'], 'info'], working: [['Working', 'Bekerja'], 'warning'], cancelling: [['Cancelling', 'Membatalkan'], 'warning'],
};
export const label = (t: Record<string, [Msg, string]>, k: string, en: boolean) => pick((t[k] ?? [[k, k], 'neutral'])[0], en);
export const tone = (t: Record<string, [Msg, string]>, k: string) => (t[k] ?? [[k, k], 'neutral'])[1];
export const outcomeLabel = (s: string | undefined | null, en: boolean) =>
  s ? pick(({ completed: ['Completed', 'Selesai'], failed: ['Failed', 'Gagal'], cancelled: ['Cancelled', 'Dibatalkan'], interrupted: ['Interrupted', 'Terputus'], running: ['Running', 'Berjalan'], queued: ['Queued', 'Antre'] } as Record<string, Msg>)[s] ?? [s, s], en) : en ? 'None yet' : 'Belum ada';
