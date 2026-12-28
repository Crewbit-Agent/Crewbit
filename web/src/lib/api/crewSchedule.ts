// Crew working schedule client (#207, Slice 1). Configuration and derived duty state only: no scheduler dispatches work yet.
import { apiRequest } from './auth';
import type { components } from './generated';

export type Mode = 'manual' | 'scheduled' | 'autonomous';
export type Duty = 'on_duty' | 'off_duty' | 'paused' | 'disabled' | 'not_scheduled';
export const DAYS = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'] as const;
export type Day = (typeof DAYS)[number];
export interface ScheduleConfig {
  mode: Mode; persisted: boolean; enabled: boolean; paused: boolean; paused_at: number | null; time_zone: string; all_day: boolean;
  days: Day[]; start: string; end: string; overnight: boolean; outside_behavior: string;
  heartbeat: { enabled: boolean; interval_s: number; last_at: number | null; next_at: number | null; last_outcome: string | null };
  row_version: number; updated_at: number | null;
}
export interface Scheduling {
  schedule: ScheduleConfig;
  availability: { state: Duty; reason: string | null; crew_disabled: boolean; window_start: number | null; window_end: number | null; next_change: number | null };
  dispatch: { active: boolean; reason: string };
}
export type ScheduleItem = Scheduling & { crew: { id: string; name: string; role: string; avatar: string | null; enabled: boolean } };
export interface ScheduleOverview {
  total: number; scheduled: number; autonomous: number; on_duty: number; off_duty: number; paused: number;
  next_event: null | { at: number; crew_id: string; crew_name: string; kind: 'shift_start' | 'shift_end' };
  dispatch: { active: boolean; reason: string };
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
