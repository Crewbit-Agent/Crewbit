// Task Continuity client and presentation rules (#207 Slice 3c). Everything here reads the persisted backend model from
// Slice 3b; no state, percentage or verification claim is invented on the client. Mutations (verify, review, budget,
// Continue Task) are owner-only on the server and need the owner's write session.
import { apiRequest } from './auth';

export type StepState = 'pending' | 'claimed' | 'verified' | 'stale' | 'invalidated';
export type Continuation = 'continuable' | 'awaiting_verification' | 'blocked' | 'recovery_required' | 'review_required' | 'complete' | 'unknown';
export interface Evidence { kind: string; reference: string; digest: string | null; verified: boolean }
export interface Step { id: string; title: string; kind: 'criterion' | 'step'; state: StepState; evidence: Evidence[]; execution_id: string | null; at: number }
export interface ArtifactRef { path: string; digest: string | null; size: number | null; step_id: string | null; recorded_at: number }
export interface WorktreeRecord {
  identity: string; root_commit: string | null; branch: string | null; commit: string | null; detached: boolean;
  staged: number; unstaged: number; untracked: number; conflicts: number; fingerprint: string; truncated: boolean; captured_at?: number;
}
export interface Progress {
  task_id: string; project_id: string; crew_id: string | null; revision: number; checkpoint_revision: number;
  continuation: Continuation; end_reason: string | null; steps: Step[];
  counts: { total: number; verified: number; claimed: number; pending: number; stale?: number; invalidated?: number };
  percent: number | null; percent_basis: string; current_step: string | null; last_completed_step: string | null; next_action: string | null;
  blockers: string[]; decisions: string[]; artifacts: ArtifactRef[];
  repo: { branch?: string; last_commit?: string; worktree?: WorktreeRecord } & Record<string, unknown>;
  executions: string[]; last_execution_id: string | null; created_at: number; updated_at: number; native_engine_checkpoint: false;
}
export interface ArtifactCheck { path: string; state: string; step_id?: string | null }
export interface Inspect {
  checked: boolean; artifacts: ArtifactCheck[];
  repository: null | { branch: string | null; commit: string | null; recorded_branch: string | null; recorded_commit: string | null; uncommitted_changes: string };
}
export interface Eligibility { eligible: boolean; code: string | null; assignee: string | null; revision: number }
export interface Continuity { manual: Eligibility; automatic: Eligibility; evidence: Inspect | null; note: string }
export interface Totals { executions: number; requests: number; tokens: number; duration_s: number; fallbacks: number }
export interface Budget {
  budget: { limits: Totals; explicit: boolean; row_version: number; set_by: string | null; updated_at: number | null; default_rule: string };
  usage: { charged: Totals; unmeasured_executions: number; in_flight: number; measured_input_tokens: number; measured_output_tokens: number };
  next_execution_would_exceed: string | null; cost: { tracked: boolean; reason: string }; unknown_usage_rule: string;
}
export interface RevisionRow { revision: number; boundary: string; actor: string; execution_id: string | null; at: number; continuation: Continuation | null; steps: number }
export interface Revision { revision: number; boundary: string; actor: string; execution_id: string | null; at: number; snapshot: Partial<Progress>; native_engine_checkpoint: false }
export interface AssignedTask {
  id: string; project_id: string; title: string; lane: string; status: string; priority: string; assignee_crew_id: string | null;
  row_version: number; continuation: Continuation | null; end_reason: string | null; claimed: boolean;
}

const e = encodeURIComponent;
const base = (t: string) => `/api/v1/crew-scheduler/tasks/${e(t)}`;
export const getProgress = (t: string) => apiRequest<{ progress: Progress | null; evidence: Inspect | null }>(`${base(t)}/progress`);
export const getContinuity = (t: string) => apiRequest<Continuity>(`${base(t)}/continuation`);
export const getBudget = (t: string) => apiRequest<Budget>(`${base(t)}/budget`);
export const getCheckpoint = (t: string) => apiRequest<{ checkpoint: { revision: number; boundary: string; actor: string; at: number; snapshot: Partial<Progress> } }>(`${base(t)}/progress/checkpoint`);
export const listRevisions = (t: string, o: { before?: number; limit?: number; execution_id?: string } = {}) => {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(o)) if (v !== undefined) q.set(k, String(v));
  const s = q.toString();
  return apiRequest<{ items: RevisionRow[]; next_before: number | null }>(`${base(t)}/progress/revisions${s ? '?' + s : ''}`);
};
export const getRevision = (t: string, r: number) => apiRequest<{ revision: Revision }>(`${base(t)}/progress/revisions/${r}`);
export const listAssigned = (crew_id?: string) =>
  apiRequest<{ assigned: AssignedTask[] }>('/api/v1/crew-scheduler/tasks' + (crew_id ? `?crew_id=${e(crew_id)}` : ''));
export const verifySteps = (t: string, step_ids: string[], expected_revision: number) =>
  apiRequest<{ progress: Progress }>(`${base(t)}/progress/verify`, { method: 'POST', body: JSON.stringify({ step_ids, expected_revision }) });
export const reviewTask = (t: string, continuation: 'continuable' | 'blocked', expected_revision: number, accept_repository?: boolean) =>
  apiRequest<{ progress: Progress }>(`${base(t)}/progress/review`, { method: 'POST', body: JSON.stringify({ continuation, expected_revision, accept_repository }) });
export const continueTask = (t: string, body: { crew_id: string; expected_revision: number; acknowledge_side_effects?: boolean }) =>
  apiRequest<{ execution_id: string; task_id: string; progress_revision: number; mode: string }>(`${base(t)}/continue`, { method: 'POST', body: JSON.stringify(body) });

// ---- presentation rules -------------------------------------------------------------------------------------------

/** Verification vocabulary. Exactly the backend's evidence: nothing is "verified" because an Engine said so. */
export type Verification = 'crew_reported' | 'pending' | 'backend_verified' | 'owner_verified' | 'stale' | 'invalidated' | 'unavailable';
export function verificationOf(s: Pick<Step, 'state' | 'evidence'>): Verification {
  if (s.state === 'stale') return 'stale';
  if (s.state === 'invalidated') return 'invalidated';
  if (s.state === 'pending') return 'pending';
  if (s.state === 'claimed') return 'crew_reported';
  if (s.state === 'verified') {
    if (s.evidence.some((x) => x.kind === 'owner' && x.verified)) return 'owner_verified';
    if (s.evidence.some((x) => x.verified)) return 'backend_verified';
    return 'unavailable';
  }
  return 'unavailable';
}
const V: Record<Verification, [string, string, string, string]> = {
  crew_reported: ['Crew-reported', 'Dilaporkan Crew', 'warning', 'The Crew Member says this is done. Nothing has confirmed it yet; an Engine exiting cleanly is not proof.'],
  pending: ['Pending verification', 'Menunggu verifikasi', 'neutral', 'No completion has been reported for this step.'],
  backend_verified: ['Backend-verified', 'Terverifikasi backend', 'success', 'Crewbit checked the recorded file artifact itself (its digest). Commits, test results and URLs are never verified this way.'],
  owner_verified: ['Owner-verified', 'Terverifikasi pemilik', 'success', 'You confirmed this step.'],
  stale: ['Stale', 'Kedaluwarsa', 'warning', 'The evidence changed after this step was verified. Review it again.'],
  invalidated: ['Invalidated', 'Dibatalkan', 'danger', 'The requirement changed or the evidence was withdrawn. This step no longer counts.'],
  unavailable: ['Unavailable', 'Tidak tersedia', 'neutral', 'Verification evidence could not be read.'],
};
export const verificationLabel = (v: Verification, en: boolean) => V[v][en ? 0 : 1];
export const verificationTone = (v: Verification) => V[v][2];
export const verificationHelp = (v: Verification, en: boolean) => (en ? V[v][3] : INDONESIAN_HELP[v]);
const INDONESIAN_HELP: Record<Verification, string> = {
  crew_reported: 'Crew Member menyatakan ini selesai. Belum ada yang mengonfirmasi; Engine yang keluar normal bukan bukti.',
  pending: 'Belum ada laporan penyelesaian untuk langkah ini.',
  backend_verified: 'Crewbit memeriksa sendiri artefak file yang tercatat (digest-nya). Commit, hasil pengujian, dan URL tidak pernah diverifikasi dengan cara ini.',
  owner_verified: 'Anda mengonfirmasi langkah ini.',
  stale: 'Bukti berubah setelah langkah ini diverifikasi. Tinjau kembali.',
  invalidated: 'Persyaratan berubah atau bukti ditarik. Langkah ini tidak lagi dihitung.',
  unavailable: 'Bukti verifikasi tidak dapat dibaca.',
};

/** A percentage exists only when steps are defined, and it is the share of VERIFIED steps, never reported ones. */
export function percentText(p: Pick<Progress, 'percent' | 'counts'>, en: boolean): string {
  if (p.percent === null || p.percent === undefined || !p.counts.total) return en ? 'Progress cannot be measured yet' : 'Progres belum dapat diukur';
  return `${p.counts.verified}/${p.counts.total} ${en ? 'verified' : 'terverifikasi'} · ${Math.round(p.percent)}%`;
}

const CONT: Record<Continuation, [string, string, string]> = {
  continuable: ['Can continue', 'Dapat dilanjutkan', 'info'], awaiting_verification: ['Awaiting verification', 'Menunggu verifikasi', 'warning'],
  blocked: ['Blocked', 'Terblokir', 'danger'], recovery_required: ['Recovery required', 'Perlu pemulihan', 'danger'],
  review_required: ['Owner review required', 'Perlu tinjauan pemilik', 'warning'], complete: ['Complete', 'Selesai', 'success'], unknown: ['Unknown', 'Tidak diketahui', 'neutral'],
};
export const contLabel = (c: string | null | undefined, en: boolean) => (c && CONT[c as Continuation] ? CONT[c as Continuation][en ? 0 : 1] : en ? 'Not started' : 'Belum dimulai');
export const contTone = (c: string | null | undefined) => (c && CONT[c as Continuation] ? CONT[c as Continuation][2] : 'neutral');

/** Stable backend codes → what happened and what the owner can do. Unknown codes are shown verbatim, never hidden. */
const CODES: Record<string, [string, string]> = {
  TASK_NOT_ASSIGNED: ['Assign this Task to a Crew Member first.', 'Tugaskan Task ini ke Crew Member terlebih dahulu.'],
  TASK_CLAIMED: ['An execution is already working on this Task.', 'Sebuah eksekusi sedang mengerjakan Task ini.'],
  TASK_BLOCKED: ['The Task is blocked. Resolve the blocker, then review it.', 'Task terblokir. Selesaikan hambatannya, lalu tinjau.'],
  RECOVERY_REQUIRED: ['The last execution failed or was interrupted. Review it in Crew → Recovery first.', 'Eksekusi terakhir gagal atau terhenti. Tinjau dulu di Crew → Recovery.'],
  SIDE_EFFECTS_UNRESOLVED: ['The last execution may have had external side effects. Review it in Crew → Recovery before continuing.', 'Eksekusi terakhir mungkin memiliki efek samping eksternal. Tinjau di Crew → Recovery sebelum melanjutkan.'],
  OWNER_REVIEW_REQUIRED: ['The evidence changed. Review it and accept to continue.', 'Bukti berubah. Tinjau dan setujui untuk melanjutkan.'],
  AWAITING_VERIFICATION: ['The Crew Member asked for completion. Verify the steps or send it back.', 'Crew Member meminta penyelesaian. Verifikasi langkahnya atau kembalikan.'],
  CONTINUATION_LIMIT: ['The automatic continuation limit was reached.', 'Batas kelanjutan otomatis tercapai.'],
  TASK_COMPLETE: ['Every step is verified. Nothing is left to continue.', 'Semua langkah terverifikasi. Tidak ada yang tersisa.'],
  TASK_COMPLETED: ['The Task is completed.', 'Task sudah selesai.'],
  TASK_NOT_CONTINUABLE: ['The Task is not in a state that can be continued.', 'Task tidak berada dalam status yang dapat dilanjutkan.'],
  RECRUITMENT_PENDING: ['Waiting for the owner to decide a Crew recruitment proposal. Nothing runs and no tokens are used meanwhile.', 'Menunggu keputusan owner atas usulan rekrutmen Crew. Tidak ada yang berjalan dan tidak ada token terpakai.'],
  TASK_NOT_READY: ['Automatic work needs the Task marked ready. You can still continue it manually.', 'Pekerjaan otomatis memerlukan Task berstatus siap. Anda tetap dapat melanjutkannya secara manual.'],
  TASK_PROGRESS_STALE: ['The progress changed while you were looking. Reload and try again.', 'Progres berubah saat Anda melihatnya. Muat ulang dan coba lagi.'],
  CREW_NOT_ASSIGNED: ['This Crew Member is not the assignee.', 'Crew Member ini bukan penerima tugas.'],
  ARTIFACT_MISSING: ['A recorded file is missing. Review before continuing.', 'Sebuah file yang tercatat hilang. Tinjau sebelum melanjutkan.'],
  ARTIFACT_MODIFIED: ['A recorded file was changed. Review before continuing.', 'Sebuah file yang tercatat berubah. Tinjau sebelum melanjutkan.'],
  REPO_BRANCH_CHANGED: ['The repository is on a different branch than the checkpoint.', 'Repositori berada di branch yang berbeda dari checkpoint.'],
  REPO_CHANGED: ['The repository changed since the checkpoint.', 'Repositori berubah sejak checkpoint.'],
  REPO_CONFLICTS: ['The working tree has unresolved merge conflicts.', 'Working tree memiliki konflik merge yang belum diselesaikan.'],
  REPO_IDENTITY_CHANGED: ['The repository was replaced since the checkpoint.', 'Repositori diganti sejak checkpoint.'],
  REPO_DETACHED_HEAD: ['The repository is on a detached HEAD.', 'Repositori berada pada detached HEAD.'],
  WORKTREE_CHANGED: ['Files in the working tree changed outside this Task.', 'File di working tree berubah di luar Task ini.'],
  WORKTREE_MISSING: ['The recorded working tree no longer exists.', 'Working tree yang tercatat tidak ada lagi.'],
  WORKTREE_UNVERIFIABLE: ['The working tree could not be verified (is git available?).', 'Working tree tidak dapat diverifikasi (apakah git tersedia?).'],
  TASK_BUDGET_EXHAUSTED: ['The Task budget is used up. Only you can raise it.', 'Anggaran Task habis. Hanya Anda yang dapat menaikkannya.'],
  TASK_BUDGET_EXECUTIONS: ['Another execution would exceed the Task budget (executions).', 'Eksekusi lagi akan melebihi anggaran Task (jumlah eksekusi).'],
  TASK_BUDGET_REQUESTS: ['Another execution would exceed the Task budget (provider requests).', 'Eksekusi lagi akan melebihi anggaran Task (permintaan provider).'],
  TASK_BUDGET_TOKENS: ['Another execution would exceed the Task budget (tokens).', 'Eksekusi lagi akan melebihi anggaran Task (token).'],
  TASK_BUDGET_DURATION: ['Another execution would exceed the Task budget (time).', 'Eksekusi lagi akan melebihi anggaran Task (waktu).'],
  TASK_BUDGET_FALLBACKS: ['Another execution would exceed the Task budget (fallbacks).', 'Eksekusi lagi akan melebihi anggaran Task (fallback).'],
  RESUME_UNSUPPORTED: ['Native Engine Resume is not supported. Continue Task starts a new execution from the saved checkpoint.', 'Resume Engine native tidak didukung. Continue Task memulai eksekusi baru dari checkpoint tersimpan.'],
  VERSION_CONFLICT: ['Changed elsewhere. Reload and try again.', 'Berubah di tempat lain. Muat ulang dan coba lagi.'],
};
export const codeText = (c: string | null | undefined, en: boolean) => (c ? (CODES[c]?.[en ? 0 : 1] ?? c) : '');
export const isBudgetCode = (c: string | null | undefined) => !!c && c.startsWith('TASK_BUDGET_');
export const isRepoCode = (c: string | null | undefined) => !!c && (c.startsWith('REPO_') || c.startsWith('WORKTREE_') || c.startsWith('ARTIFACT_'));

/** Remaining capacity is stated only as far as the accounting allows: unmeasured executions are charged at their limits. */
export function remaining(b: Budget): { key: keyof Totals; left: number; limit: number; used: number }[] {
  return (['executions', 'requests', 'tokens', 'duration_s', 'fallbacks'] as const).map((key) => {
    const limit = b.budget.limits[key], used = b.usage.charged[key];
    return { key, limit, used, left: Math.max(0, limit - used) };
  });
}
export const budgetExact = (b: Budget) => b.usage.unmeasured_executions === 0 && b.usage.in_flight === 0;

/** Plain-language summary of working-tree evidence; counts only, never file names or contents. */
export function treeSummary(w: WorktreeRecord | undefined, en: boolean): string {
  if (!w) return en ? 'No working tree recorded yet' : 'Belum ada working tree tercatat';
  const parts = [`${w.staged} ${en ? 'staged' : 'staged'}`, `${w.unstaged} ${en ? 'unstaged' : 'unstaged'}`, `${w.untracked} ${en ? 'untracked' : 'untracked'}`];
  if (w.conflicts) parts.push(`${w.conflicts} ${en ? 'conflicts' : 'konflik'}`);
  return parts.join(' · ') + (w.truncated ? (en ? ' · more changes than recorded' : ' · lebih banyak perubahan dari yang tercatat') : '');
}

/** What a Task nobody has worked on looks like. Reading progress creates nothing, so this is presentation, not a record. */
export const emptyProgress = (task_id: string): Progress => ({
  task_id, project_id: '', crew_id: null, revision: 0, checkpoint_revision: 0, continuation: 'continuable', end_reason: null, steps: [],
  counts: { total: 0, verified: 0, claimed: 0, pending: 0 }, percent: null, percent_basis: '', current_step: null, last_completed_step: null,
  next_action: null, blockers: [], decisions: [], artifacts: [], repo: {}, executions: [], last_execution_id: null, created_at: 0, updated_at: 0,
  native_engine_checkpoint: false,
});
