// Crew working schedule and scheduler client (#207). Slice 1: configuration and derived duty state. Slice 2: the shared
// scheduler's state, per-Crew authorization policy, Heartbeat history and task assignment. Nothing here starts work itself.
import { apiRequest } from './auth';
import type { components } from './generated';

export type Mode = 'manual' | 'scheduled' | 'autonomous';
export type Duty = 'on_duty' | 'off_duty' | 'paused' | 'disabled' | 'not_scheduled';
export const DAYS = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'] as const;
export type Day = (typeof DAYS)[number];
export interface ScheduleConfig {
  mode: Mode; persisted: boolean; enabled: boolean; paused: boolean; paused_at: number | null; time_zone: string; all_day: boolean;
  days: Day[]; start: string; end: string; overnight: boolean; outside_behavior: string;
  heartbeat: {
    enabled: boolean; interval_s: number; last_at: number | null; next_at: number | null; last_outcome: string | null;
    last_signal: string | null; evaluations: number; consecutive_failures: number; backoff_until: number | null;
    blocked_code: string | null; last_execution_id: string | null;
  };
  row_version: number; updated_at: number | null;
}
export interface Dispatch { active: boolean; reason: string | null; global_paused: boolean; global_paused_at?: number | null }
export interface Scheduling {
  schedule: ScheduleConfig;
  availability: { state: Duty; reason: string | null; crew_disabled: boolean; window_start: number | null; window_end: number | null; next_change: number | null };
  authorization: { authorized: boolean; configured: boolean; revision: number | null; revoked_at: number | null };
  dispatch: Dispatch & { reason: string | null };
}
export type ScheduleItem = Scheduling & { crew: { id: string; name: string; role: string; avatar: string | null; enabled: boolean } };
export interface ScheduleOverview {
  total: number; scheduled: number; autonomous: number; on_duty: number; off_duty: number; paused: number;
  next_event: null | { at: number; crew_id: string; crew_name: string; kind: 'shift_start' | 'shift_end' };
  dispatch: Dispatch;
}
export type ScheduleList = Omit<components['schemas']['CrewScheduleList'], 'items' | 'overview'> & { items: ScheduleItem[]; overview: ScheduleOverview };
export interface ScheduleEvent { id: number; kind: 'configured' | 'paused' | 'resumed'; detail: Record<string, unknown>; occurred_at: number }
export interface ScheduleDetail { item: ScheduleItem; history: { items: ScheduleEvent[]; total: number }; heartbeat_presets: number[]; heartbeat_default_s: number }
export type SaveBody = components['schemas']['CrewScheduleSave'];

const qs = (o: Record<string, string | number | undefined>) => {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(o)) if (v !== undefined && v !== '') p.set(k, String(v));
  const s = p.toString();
  return s ? '?' + s : '';
};
const id = encodeURIComponent;
export const listSchedules = (q: { q?: string; mode?: string; state?: string; offset?: number; limit?: number } = {}) =>
  apiRequest<ScheduleList>('/api/v1/crew-schedule' + qs(q));
export const getSchedule = (m: string, q: { offset?: number; limit?: number } = {}) => apiRequest<ScheduleDetail>(`/api/v1/crew-schedule/${id(m)}` + qs(q));
export const saveSchedule = (m: string, body: SaveBody) =>
  apiRequest<{ item: ScheduleItem }>(`/api/v1/crew-schedule/${id(m)}`, { method: 'PUT', body: JSON.stringify(body) });
export const pauseSchedule = (m: string, row_version: number) =>
  apiRequest<{ item: ScheduleItem }>(`/api/v1/crew-schedule/${id(m)}/pause`, { method: 'POST', body: JSON.stringify({ row_version }) });
export const resumeSchedule = (m: string, row_version: number) =>
  apiRequest<{ item: ScheduleItem }>(`/api/v1/crew-schedule/${id(m)}/resume`, { method: 'POST', body: JSON.stringify({ row_version }) });

export const MODES: Record<Mode, [string, string]> = { manual: ['Manual', 'Manual'], scheduled: ['Scheduled', 'Terjadwal'], autonomous: ['Autonomous', 'Otonom'] };
export const MODE_HELP: Record<Mode, [string, string]> = {
  manual: ['Work starts only when you start it. No automatic work, no Heartbeat. This is the default.', 'Pekerjaan hanya dimulai saat Anda memulainya. Tanpa pekerjaan otomatis, tanpa Heartbeat. Ini adalah default.'],
  scheduled: ['May process work explicitly assigned to it during working hours. It never invents new work and never recruits.', 'Dapat memproses pekerjaan yang secara eksplisit ditugaskan kepadanya selama jam kerja. Tidak membuat pekerjaan baru dan tidak merekrut.'],
  autonomous: ['May evaluate actionable work during working hours and start eligible work within limits you authorize. Operating mode grants no extra permissions.', 'Dapat menilai pekerjaan yang dapat ditindaklanjuti selama jam kerja dan memulai pekerjaan yang memenuhi syarat dalam batas yang Anda izinkan. Mode operasi tidak memberi izin tambahan.'],
};
export const DUTY: Record<Duty, [string, string, string]> = {
  on_duty: ['On duty', 'Bertugas', 'success'], off_duty: ['Off duty', 'Di luar jam kerja', 'neutral'], paused: ['Paused', 'Dijeda', 'warning'],
  disabled: ['Schedule disabled', 'Jadwal nonaktif', 'neutral'], not_scheduled: ['Not scheduled', 'Tidak dijadwalkan', 'neutral'],
};
export const DAY_NAMES: Record<Day, [string, string]> = { mon: ['Mon', 'Sen'], tue: ['Tue', 'Sel'], wed: ['Wed', 'Rab'], thu: ['Thu', 'Kam'], fri: ['Fri', 'Jum'], sat: ['Sat', 'Sab'], sun: ['Sun', 'Min'] };
export const HEARTBEAT_LABEL: Record<number, [string, string]> = {
  300: ['Every 5 minutes', 'Setiap 5 menit'], 900: ['Every 15 minutes', 'Setiap 15 menit'], 1800: ['Every 30 minutes', 'Setiap 30 menit'], 3600: ['Every hour', 'Setiap jam'],
  7200: ['Every 2 hours', 'Setiap 2 jam'], 21600: ['Every 6 hours', 'Setiap 6 jam'], 43200: ['Every 12 hours', 'Setiap 12 jam'], 86400: ['Every 24 hours', 'Setiap 24 jam'],
};
const REASONS: Record<string, [string, string]> = {
  OUTSIDE_WORKING_HOURS: ['Outside working hours', 'Di luar jam kerja'], SCHEDULE_PAUSED: ['Paused by the owner', 'Dijeda oleh pemilik'],
  SCHEDULE_DISABLED: ['Schedule disabled', 'Jadwal dinonaktifkan'], SCHEDULE_INVALID: ['The stored schedule is not valid; treated as not available', 'Jadwal tersimpan tidak valid; dianggap tidak tersedia'],
};
export const reasonLabel = (c: string | null, en: boolean) => (c ? (REASONS[c]?.[en ? 0 : 1] ?? c) : '');
export const dutyLabel = (d: Duty, en: boolean) => DUTY[d]?.[en ? 0 : 1] ?? d;
export const dutyTone = (d: Duty) => DUTY[d]?.[2] ?? 'neutral';
export const modeLabel = (m: Mode, en: boolean) => MODES[m]?.[en ? 0 : 1] ?? m;

const ERR: Record<string, [string, string]> = {
  SCHEDULE_TIMEZONE_INVALID: ['Choose a valid time zone.', 'Pilih zona waktu yang valid.'],
  SCHEDULE_DAYS_EMPTY: ['Select at least one working day, or turn on 24/7.', 'Pilih minimal satu hari kerja, atau aktifkan 24/7.'],
  SCHEDULE_TIME_INVALID: ['Enter a valid time (HH:MM).', 'Masukkan waktu yang valid (JJ:MM).'],
  SCHEDULE_WINDOW_EMPTY: ['Start and end must be different. Use 24/7 for all-day availability.', 'Mulai dan selesai harus berbeda. Gunakan 24/7 untuk ketersediaan sepanjang hari.'],
  SCHEDULE_HEARTBEAT_INVALID: ['Choose one of the supported Heartbeat intervals.', 'Pilih salah satu interval Heartbeat yang didukung.'],
  SCHEDULE_MODE_INVALID: ['Choose a valid operating mode.', 'Pilih mode operasi yang valid.'],
  SCHEDULE_DAYS_INVALID: ['Select valid working days.', 'Pilih hari kerja yang valid.'],
  SCHEDULE_STALE: ['This schedule was changed elsewhere. Reload it and try again.', 'Jadwal ini diubah di tempat lain. Muat ulang lalu coba lagi.'],
  SCHEDULE_NOT_AUTOMATIC: ['Only Scheduled or Autonomous Crew Members can be paused.', 'Hanya Crew Member Terjadwal atau Otonom yang dapat dijeda.'],
  AUTONOMOUS_CONFIRMATION_REQUIRED: ['Confirm that you authorize Autonomous operation.', 'Konfirmasikan bahwa Anda mengizinkan operasi Otonom.'],
  POLICY_PROJECTS_INVALID: ['Choose valid projects.', 'Pilih proyek yang valid.'], POLICY_PROJECT_UNKNOWN: ['A selected project no longer exists.', 'Proyek yang dipilih sudah tidak ada.'],
  POLICY_PRIORITIES_INVALID: ['Select at least one task priority.', 'Pilih minimal satu prioritas tugas.'],
  POLICY_LIMIT_INVALID: ['A limit is outside its allowed range.', 'Ada batas di luar rentang yang diizinkan.'],
  POLICY_PERIOD_TOO_SMALL: ['A period limit must be at least as large as the per-execution limit, or nothing could ever start.', 'Batas per periode harus minimal sebesar batas per eksekusi, jika tidak tidak ada yang bisa dimulai.'],
  VERSION_CONFLICT: ['This was changed elsewhere. Reload it and try again.', 'Ini diubah di tempat lain. Muat ulang lalu coba lagi.'],
  TASK_NOT_ASSIGNABLE: ['This task can no longer be assigned (it is running or already claimed).', 'Tugas ini tidak dapat ditugaskan lagi (sedang berjalan atau sudah diklaim).'],
};
export const scheduleError = (code: string | undefined, en: boolean) => (code && ERR[code]?.[en ? 0 : 1]) || (en ? 'The schedule could not be saved.' : 'Jadwal tidak dapat disimpan.');

/** Time zones the browser knows; the server validates the identifier against its own bundled IANA database. */
export function timeZones(current?: string): string[] {
  const fn = (Intl as unknown as { supportedValuesOf?: (k: string) => string[] }).supportedValuesOf;
  const base = fn ? fn('timeZone') : [];
  const set = new Set<string>(['UTC', ...base]);
  if (current) set.add(current);
  return [...set].sort((a, b) => (a === 'UTC' ? -1 : b === 'UTC' ? 1 : a.localeCompare(b)));
}
/** Format an instant in the schedule's own zone, never the browser's. */
export function inZone(t: number | null | undefined, zone: string, locale: string, withDate = true): string {
  if (!t) return '—';
  try {
    return new Intl.DateTimeFormat(locale, { timeZone: zone, ...(withDate ? { dateStyle: 'medium' } : {}), timeStyle: 'short' }).format(t);
  } catch { return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(t); }
}
export const daysSummary = (days: Day[], en: boolean) => {
  if (days.length === 7) return en ? 'Every day' : 'Setiap hari';
  if (days.length === 5 && !days.includes('sat') && !days.includes('sun')) return en ? 'Mon–Fri' : 'Sen–Jum';
  return days.map(d => DAY_NAMES[d][en ? 0 : 1]).join(', ');
};

// ---- scheduler (Slice 2) ----
export interface SchedulerState { dispatch: Dispatch; automatic_crew: number; authorized_crew: number; open_dispatches: number; automatic_concurrency_limit: number; observed_at: number }
export interface PolicyBody {
  authorized: boolean; projects: string[]; priorities: string[]; allow_unassigned: boolean; allow_events: boolean;
  per_execution: { max_duration_s: number; max_requests: number; max_tokens: number; max_fallbacks: number };
  per_period: { executions: number; requests: number; tokens: number; fallbacks: number };
  row_version: number;
}
export interface Policy extends Omit<PolicyBody, 'row_version'> { revision: number; row_version: number; revoked_at: number | null; updated_at: number }
export interface PolicyDetail {
  policy: Policy | null; defaults: { max_duration_s: number; max_requests: number; max_tokens: number; max_fallbacks: number; period: { executions: number; requests: number; tokens: number; fallbacks: number } };
  period: { start: number; end: number } | null; usage: { executions: number; requests: number; tokens: number; fallbacks: number } | null; limits_note: string;
}
export interface HeartbeatEntry { id: number; eval_id: string; trigger: string; outcome: string; task_id: string | null; execution_id: string | null; detail: Record<string, unknown>; occurred_at: number }
export interface HeartbeatPage { state: Scheduling['schedule']['heartbeat'] | Record<string, unknown> | null; items: HeartbeatEntry[]; next_before: number | null }
export interface TaskRow { id: string; project_id: string; title: string; lane: string; status: string; priority: string; assignee_crew_id: string | null; row_version: number; continuation?: string | null; end_reason?: string | null; claimed?: boolean }
export const getSchedulerState = () => apiRequest<SchedulerState>('/api/v1/crew-scheduler');
export const pauseScheduler = () => apiRequest<{ dispatch: Dispatch; changed: boolean }>('/api/v1/crew-scheduler/pause', { method: 'POST', body: '{}' });
export const resumeScheduler = () => apiRequest<{ dispatch: Dispatch; changed: boolean }>('/api/v1/crew-scheduler/resume', { method: 'POST', body: '{}' });
export const getPolicy = (m: string) => apiRequest<PolicyDetail>(`/api/v1/crew-scheduler/policy/${id(m)}`);
export const savePolicy = (m: string, body: PolicyBody) =>
  apiRequest<{ policy: Policy }>(`/api/v1/crew-scheduler/policy/${id(m)}`, { method: 'PUT', body: JSON.stringify(body) });
export const revokePolicy = (m: string) =>
  apiRequest<{ revoked: boolean; policy: Policy | null }>(`/api/v1/crew-scheduler/policy/${id(m)}/revoke`, { method: 'POST', body: '{}' });
export const getHeartbeat = (m: string, q: { before?: number; limit?: number } = {}) => apiRequest<HeartbeatPage>(`/api/v1/crew-scheduler/heartbeat/${id(m)}` + qs(q));
export const getSchedulerTasks = (crew_id?: string) => apiRequest<{ assigned: TaskRow[]; assignable: TaskRow[] }>('/api/v1/crew-scheduler/tasks' + qs({ crew_id }));
export const assignTask = (taskId: string, crew_id: string | null, ready: boolean, row_version: number) =>
  apiRequest<{ ok: boolean }>(`/api/v1/crew-scheduler/tasks/${id(taskId)}/assignee`, { method: 'PUT', body: JSON.stringify({ crew_id, ready, row_version }) });

export const PRIORITIES = ['low', 'medium', 'high', 'critical'] as const;
export const PRIORITY_NAMES: Record<string, [string, string]> = { low: ['Low', 'Rendah'], medium: ['Medium', 'Sedang'], high: ['High', 'Tinggi'], critical: ['Critical', 'Kritis'] };
const OUTCOMES: Record<string, [string, string, string]> = {
  no_work: ['No work to do', 'Tidak ada pekerjaan', 'neutral'], outside_hours: ['Outside working hours', 'Di luar jam kerja', 'neutral'],
  schedule_paused: ['Schedule paused', 'Jadwal dijeda', 'warning'], global_paused: ['Dispatch paused for the workspace', 'Pengiriman dijeda untuk workspace', 'warning'],
  crew_unavailable: ['Crew Member unavailable', 'Crew Member tidak tersedia', 'warning'], authorization_required: ['Authorization required', 'Perlu otorisasi', 'warning'],
  budget_exhausted: ['Budget used for this period', 'Anggaran periode ini habis', 'warning'], concurrency_limit: ['Concurrency limit', 'Batas konkurensi', 'neutral'],
  dispatched: ['Started work', 'Memulai pekerjaan', 'success'], dispatch_failed: ['Could not start', 'Gagal memulai', 'error'], backoff_active: ['Waiting after a failure', 'Menunggu setelah kegagalan', 'warning'],
};
export const outcomeLabel = (o: string | null, en: boolean) => (o ? (OUTCOMES[o]?.[en ? 0 : 1] ?? o) : '');
export const outcomeTone = (o: string | null) => (o ? (OUTCOMES[o]?.[2] ?? 'neutral') : 'neutral');
const DISPATCH: Record<string, [string, string]> = {
  MANUAL_MODE: ['Manual: starts only when you start it', 'Manual: hanya dimulai saat Anda memulainya'],
  SCHEDULER_NOT_RUNNING: ['The scheduler is not running', 'Scheduler tidak berjalan'], GLOBAL_PAUSED: ['Automatic dispatch is paused for the workspace', 'Pengiriman otomatis dijeda untuk workspace'],
  CREW_DISABLED: ['Crew Member disabled', 'Crew Member dinonaktifkan'], AUTHORIZATION_REQUIRED: ['Needs your authorization for automatic execution', 'Perlu otorisasi Anda untuk eksekusi otomatis'],
  BACKOFF_ACTIVE: ['Waiting before the next attempt', 'Menunggu sebelum percobaan berikutnya'],
};
/** Why dispatch is blocked, in words the owner can act on. Unknown codes are shown as they are. */
const BLOCKS: Record<string, [string, string]> = {
  BRAIN_AUTHENTICATION_FAILED: ['the Brain rejected the credential. Fix the credential in Integrations', 'Brain menolak kredensial. Perbaiki kredensial di Integrasi'],
  BRAIN_ACCESS_DENIED: ['the Brain denied access. Check the account permissions in Integrations', 'Brain menolak akses. Periksa izin akun di Integrasi'],
  ENGINE_SANDBOX_UNAVAILABLE: ['this server cannot isolate the Engine, so work runs only when you start it yourself', 'server ini tidak dapat mengisolasi Engine, jadi pekerjaan hanya berjalan saat Anda memulainya sendiri'],
  BRAIN_MODEL_UNAVAILABLE: ['the Model is not available from the Brain. Choose another Model for this Crew Member', 'Model tidak tersedia di Brain. Pilih Model lain untuk Crew Member ini'],
};
export const dispatchReason = (c: string | null, en: boolean) => {
  if (!c) return '';
  if (c.startsWith('BLOCKED:')) {
    const code = c.slice(8), why = BLOCKS[code]?.[en ? 0 : 1] ?? (en ? `fix the configuration (${code})` : `perbaiki konfigurasi (${code})`);
    return en ? `Blocked: ${why}, then select “I fixed it, unblock”.` : `Terblokir: ${why}, lalu pilih “Sudah diperbaiki, buka blokir”.`;
  }
  return DISPATCH[c]?.[en ? 0 : 1] ?? reasonLabel(c, en);
};
