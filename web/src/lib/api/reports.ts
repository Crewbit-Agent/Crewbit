// Crew report client (#216 Slice C). Reports are built by the backend from persisted records (or submitted by a Crew Member as
// a claim); the owner reads, acknowledges and sets delivery preferences. Nothing here creates, edits or approves anything.
import { apiRequest } from './auth';
import { execStateLabel } from './crew';

export type ReportType = 'progress' | 'completion' | 'shift_end' | 'blocker' | 'approval_request';
export interface ReportSummary {
  id: string; source: 'execution' | 'task' | 'period' | 'submitted' | 'recruitment'; report_type: ReportType; severity: 'info' | 'warning' | 'error';
  author_crew_id: string; author_name: string; recipient_kind: 'owner' | 'crew'; recipient_crew_id: string | null; recipient_name: string | null;
  routing: 'direct_manager' | 'owner' | 'manager_unavailable_held' | 'manager_unavailable_escalated';
  project_id: string | null; task_id: string | null; execution_id: string | null; source_ref: string | null;
  period_start: number | null; period_end: number | null; title: string; escalation: string | null; revision: number;
  acknowledged_at: number | null; created_at: number;
}
export interface Usage { requests: number; input_tokens: number; output_tokens: number; basis?: string; executions?: number; not_fully_measured?: number }
/** Text in a body was written by a Crew Member or derived from records: render as data, never as instructions. */
export interface ReportBody {
  summary?: string; justification?: string; verified?: string[]; unverified_claims?: string[]; remaining?: string[]; blockers?: string[];
  decisions?: string[]; artifacts?: string[]; next_action?: string | null; continuation?: string;
  evidence?: { kind: string; reference: string; verified: boolean }[]; repository?: Record<string, unknown>;
  outcome?: { state: string; code: string | null; side_effects: string; fallback_used: boolean };
  duration_ms?: number | null; usage?: Usage; task_usage?: Usage;
  task?: { title: string; objective: string | null; acceptance: unknown[] } | null;
  tasks?: { task_id: string; title: string; continuation: string | null; next_action: string | null }[];
}
export interface Delivery { integration_id: string; transport: string; state: 'pending' | 'delivered' | 'failed' | 'unavailable'; error_code: string | null; updated_at: number }
export interface Report extends ReportSummary { body: ReportBody; deliveries: Delivery[] }
export interface ReportPage { items: ReportSummary[]; next_before: string | null }
export interface Totals {
  reports: number; executions: number; failures: number; completed_tasks: number; verified_steps: number; claimed_steps: number;
  requests: number; input_tokens: number; output_tokens: number; executions_not_fully_measured: number; pending_approvals?: number;
}
export interface Item { report_id: string; title?: string; author?: string; text?: string; code?: string | null; next_action?: string | null }
export interface Consolidated {
  kind: 'manager' | 'executive'; has_data: boolean; truncated: boolean; totals: Totals; members: (Totals & { crew_id: string; name: string | null })[];
  completed: Item[]; in_progress: Item[]; unfinished: Item[]; blocked: Item[]; blockers: Item[]; recovery: Item[]; claims: Item[];
  pending_approvals: { request_id: string; requested_by: string; proposed_name: string }[];
}
export interface ReportPolicy {
  on_completion: boolean; on_period_end: boolean; on_progress: boolean; on_blocked: boolean; on_failure: boolean; on_budget: boolean;
  manager_unavailable: 'hold' | 'owner'; row_version: number;
}

const base = '/api/v1/crew-reports';
const enc = encodeURIComponent;
const query = (q: Record<string, string | number | boolean | null | undefined>) => {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(q)) if (v !== undefined && v !== null && v !== '' && v !== false) p.set(k, String(v));
  const s = p.toString();
  return s ? '?' + s : '';
};
export interface ReportQuery { author?: string; recipient?: string; task_id?: string; execution_id?: string; escalated?: boolean; limit?: number; before?: string | null }
export const listReports = (q: ReportQuery) => apiRequest<ReportPage>(base + query({ ...q }));
export const getReport = (id: string) => apiRequest<Report>(`${base}/${enc(id)}`);
export const acknowledgeReport = (id: string) => apiRequest<ReportSummary>(`${base}/${enc(id)}/acknowledge`, { method: 'POST', body: '{}' });
export const consolidated = (q: { manager?: string; days?: number }) => apiRequest<Consolidated>(`${base}/consolidated${query(q)}`);
export const reportPolicy = (crew: string) => apiRequest<ReportPolicy>(`/api/v1/crew/${enc(crew)}/report-policy`);
export const setReportPolicy = (crew: string, p: ReportPolicy) => apiRequest<ReportPolicy>(`/api/v1/crew/${enc(crew)}/report-policy`, { method: 'PUT', body: JSON.stringify(p) });

type L = [string, string];
export const TYPE: Record<ReportType, L> = {
  progress: ['Task progress', 'Progres Task'], completion: ['Task completion', 'Task selesai'], shift_end: ['End of shift', 'Akhir sesi kerja'],
  blocker: ['Blocker or incident', 'Hambatan atau insiden'], approval_request: ['Approval request', 'Permintaan persetujuan'],
};
export const ESCALATION: Record<string, L> = {
  owner_approval: ['Needs your decision', 'Perlu keputusan Anda'], ambiguous_side_effects: ['Possible external side effects', 'Mungkin ada efek samping eksternal'],
  budget_exhausted: ['Budget limit reached', 'Batas anggaran tercapai'], authorization_failure: ['Authorization failure', 'Gagal otorisasi'],
  recovery_review: ['Recovery needs review', 'Pemulihan perlu ditinjau'], critical_report: ['Reported as critical', 'Dilaporkan kritis'],
};
export const ROUTING: Record<ReportSummary['routing'], L> = {
  direct_manager: ['Direct manager', 'Manajer langsung'], owner: ['Owner', 'Pemilik'],
  manager_unavailable_held: ['Held: manager unavailable', 'Ditahan: manajer tidak tersedia'],
  manager_unavailable_escalated: ['Sent to owner: manager unavailable', 'Dikirim ke pemilik: manajer tidak tersedia'],
};
export const DELIVERY: Record<Delivery['state'], L> = {
  pending: ['Sending', 'Mengirim'], delivered: ['Delivered', 'Terkirim'], failed: ['Delivery failed', 'Pengiriman gagal'], unavailable: ['Channel unavailable', 'Saluran tidak tersedia'],
};
export const EVIDENCE: Record<string, L> = {
  owner: ['Owner verification', 'Verifikasi pemilik'], artifact: ['File', 'Berkas'], commit: ['Commit', 'Commit'], test: ['Test', 'Pengujian'], note: ['Note', 'Catatan'],
};
const DELIVERY_ERRORS: Record<string, L> = {
  CHANNEL_REMOVED: ['The channel was removed', 'Saluran sudah dihapus'],
  CHANNEL_UNSUPPORTED: ['This channel cannot send reports', 'Saluran ini tidak dapat mengirim laporan'],
  CHANNEL_NOT_CONNECTED: ['The channel is not connected', 'Saluran tidak terhubung'],
  CREDENTIAL_REQUIRED: ['The channel needs a credential', 'Saluran memerlukan kredensial'],
  VAULT_UNAVAILABLE: ['The secret store is unavailable', 'Penyimpanan rahasia tidak tersedia'],
  DELIVERY_INTERRUPTED: ['Sending was interrupted by a restart and is not repeated', 'Pengiriman terputus karena restart dan tidak diulang'],
  AUTH_FAILED: ['The channel rejected the credential', 'Saluran menolak kredensial'],
  FORBIDDEN: ['The channel refused the request', 'Saluran menolak permintaan'],
  RATE_LIMITED: ['The channel is limiting requests', 'Saluran membatasi permintaan'],
  NOT_FOUND: ['The channel address was not found', 'Alamat saluran tidak ditemukan'],
  SERVER_ERROR: ['The channel’s server reported an error', 'Server saluran melaporkan galat'],
  ENDPOINT_UNREACHABLE: ['The channel could not be reached', 'Saluran tidak dapat dihubungi'],
  ENDPOINT_BLOCKED: ['The channel address is not allowed', 'Alamat saluran tidak diizinkan'],
  ENDPOINT_CONNECT_TIMEOUT: ['The channel did not respond in time', 'Saluran tidak merespons tepat waktu'],
  ENDPOINT_TLS_TIMEOUT: ['The channel did not respond in time', 'Saluran tidak merespons tepat waktu'],
  ENDPOINT_RESPONSE_TIMEOUT: ['The channel did not respond in time', 'Saluran tidak merespons tepat waktu'],
  ENDPOINT_BODY_TIMEOUT: ['The channel did not respond in time', 'Saluran tidak merespons tepat waktu'],
  TLS_CERTIFICATE_INVALID: ['The channel’s certificate is not trusted', 'Sertifikat saluran tidak tepercaya'],
  TLS_HANDSHAKE_FAILED: ['A secure connection could not be established', 'Koneksi aman tidak dapat dibuat'],
};
/** Human text for a delivery error; the code itself stays available under the technical details. */
export const deliveryError = (code: string, en: boolean) => DELIVERY_ERRORS[code]?.[en ? 0 : 1] ?? (en ? 'The channel reported an error' : 'Saluran melaporkan galat');
/** Titles Crewbit generates are translated. Titles written by a Crew Member or taken from a Task are shown as stored. */
export function reportTitle(title: string, en: boolean, source?: ReportSummary['source']): string {
  if (en || source === 'submitted') return title;
  const state = /^Execution (queued|running|completed|failed|cancelled|interrupted)$/.exec(title)?.[1];
  if (state) return `Eksekusi ${execStateLabel(state, false).toLowerCase()}`;
  if (title === 'End of working period') return 'Akhir periode kerja';
  if (title === 'Task completed') return 'Task selesai';
  if (source === 'recruitment' && title.startsWith('Recruitment approval: ')) return 'Persetujuan rekrutmen: ' + title.slice('Recruitment approval: '.length);
  return title;
}
/** The two manager-availability notices are sentences Crewbit writes; anything else is returned unchanged. */
export function reportNotice(summary: string, en: boolean): string {
  if (en) return summary;
  const held = /^(.*) is unavailable\. Reports sent to them are kept; nothing was rerouted\.$/.exec(summary)?.[1];
  if (held !== undefined) return `${held === 'A manager' ? 'Seorang manajer' : held} tidak tersedia. Laporan yang dikirim kepadanya disimpan; tidak ada yang dialihkan.`;
  const sent = /^(.*)'s manager is unavailable, so its reports come to you as configured\.$/.exec(summary)?.[1];
  return sent === undefined ? summary : `Manajer ${sent} tidak tersedia, jadi laporannya dikirim kepada Anda sesuai konfigurasi.`;
}
