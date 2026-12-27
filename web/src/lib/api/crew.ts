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
  ENGINE_EXECUTION_UNVERIFIED: ['Engine execution has not been verified (detection alone is not enough)', 'Eksekusi Engine belum diverifikasi (deteksi saja tidak cukup)'],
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
