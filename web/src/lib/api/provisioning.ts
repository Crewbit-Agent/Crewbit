// Crew-assisted Project provisioning client (#226 Slice C). Types come from the OpenAPI contract. Reviewing and
// creating never start inference.
import { apiRequest } from './auth';
import type { components } from './generated';

type S = components['schemas'];
export type Provisioning = S['Provisioning'];
export type ProvisioningPreview = S['ProvisioningPreview'];
export type ProvisioningConfig = S['ProvisioningConfig'];
export type RepositoryStep = 'run' | 'reconcile' | 'adopt' | 'skip';

const session = (id: string) => `/api/v1/discovery/sessions/${encodeURIComponent(id)}/provisioning`;
const post = (body: unknown): RequestInit => ({ method: 'POST', body: JSON.stringify(body) });
type State = { provisioning: Provisioning | null };

export const getProvisioning = (id: string) => apiRequest<State>(session(id));
export const previewProvisioning = (id: string, config: ProvisioningConfig) =>
  apiRequest<ProvisioningPreview>(session(id) + '/preview', post(config));
export const provision = (id: string, config: ProvisioningConfig, digest: string, external: boolean) =>
  apiRequest<State>(session(id), post({ config, plan_digest: digest, confirm: true, authorize_external: external }));
export const repositoryStep = (id: string, step: RepositoryStep, fullName?: string) =>
  apiRequest<State>(session(id) + '/repository', post({ step, full_name: fullName ?? null, confirm: true }));

type Msg = [string, string];
const MESSAGES: Record<string, Msg> = {
  BRIEF_REVISION_CONFLICT: ['The brief changed after you reviewed it. Review the new revision before creating the Project.', 'Brief berubah setelah Anda meninjaunya. Tinjau revisi baru sebelum membuat Proyek.'],
  REVIEW_STALE: ['Something changed after you reviewed (configuration, Skills or starting point). Review again.', 'Ada yang berubah setelah Anda meninjau (konfigurasi, Skill, atau titik awal). Tinjau ulang.'],
  ALREADY_PROVISIONED: ['This draft already created its Project.', 'Draf ini sudah membuat Proyeknya.'],
  SLUG_TAKEN: ['This project slug is already in use. Choose another.', 'Slug proyek ini sudah digunakan. Pilih yang lain.'],
  SLUG_INVALID: ['Use a slug of 3–64 lowercase letters, digits and hyphens.', 'Gunakan slug 3–64 huruf kecil, angka, dan tanda hubung.'],
  NAME_INVALID: ['Enter a project name.', 'Isi nama proyek.'],
  CONFIGURATION_INVALID: ['The description is too long or the language is not supported.', 'Deskripsi terlalu panjang atau bahasa tidak didukung.'],
  SECRET_IN_CONTENT: ['Content that looks like a credential was refused.', 'Konten yang tampak seperti kredensial ditolak.'],
  BRIEF_NAME_REQUIRED: ['Add a project name in the brief Overview and save it first.', 'Isi nama proyek di Ringkasan brief dan simpan dahulu.'],
  SKILL_NOT_ASSIGNED: ['A selected Skill is no longer assigned and enabled for this Crew Member.', 'Skill yang dipilih tidak lagi ditetapkan dan aktif untuk Crew Member ini.'],
  CREW_NOT_FOUND: ['The Crew Member of this draft no longer exists.', 'Crew Member draf ini sudah tidak ada.'],
  STARTING_POINT_NOT_FOUND: ['The selected Template or Project is no longer available.', 'Template atau Proyek yang dipilih sudah tidak tersedia.'],
  REPOSITORY_NAME_INVALID: ['Enter the repository as owner/name.', 'Isi repositori dalam bentuk owner/name.'],
  REPOSITORY_INTEGRATION_UNAVAILABLE: ['That GitHub integration is not available. No other account is used instead.', 'Integrasi GitHub itu tidak tersedia. Tidak ada akun lain yang dipakai sebagai gantinya.'],
  EXTERNAL_AUTHORIZATION_REQUIRED: ['Authorize the repository creation first.', 'Otorisasi pembuatan repositori terlebih dahulu.'],
  TURN_ACTIVE: ['A Crew turn is still running. Wait for it to finish or cancel it.', 'Giliran Crew masih berjalan. Tunggu selesai atau batalkan.'],
  REPOSITORY_STATE_CHANGED: ['The repository step changed in another window. The current state is shown.', 'Langkah repositori berubah di jendela lain. Keadaan terkini ditampilkan.'],
  REPOSITORY_ACTION_UNAVAILABLE: ['That action is not available for the current repository state.', 'Aksi itu tidak tersedia untuk keadaan repositori saat ini.'],
  UNAUTHENTICATED: ['Your session expired. Sign in again.', 'Sesi Anda berakhir. Silakan masuk kembali.'],
  CSRF_FAILURE: ['Sign in again to make changes. Your draft is saved.', 'Masuk kembali untuk melakukan perubahan. Draf Anda tersimpan.'],
  NETWORK: ['Could not reach Crewbit. Check the connection and try again.', 'Tidak dapat menjangkau Crewbit. Periksa koneksi lalu coba lagi.'],
  // recorded repository outcomes
  NOT_FOUND: ['GitHub reports no such repository, or this integration cannot see it.', 'GitHub melaporkan repositori tidak ada, atau integrasi ini tidak dapat melihatnya.'],
  NOT_CREATED: ['Reading GitHub shows the repository was not created. It is safe to retry.', 'Pembacaan GitHub menunjukkan repositori tidak dibuat. Aman untuk mencoba lagi.'],
  AUTH_FAILED: ['GitHub rejected the credential.', 'GitHub menolak kredensial.'],
  FORBIDDEN: ['The GitHub actor is not permitted to do this.', 'Aktor GitHub tidak diizinkan melakukan ini.'],
  VALIDATION_FAILED: ['GitHub refused the request. The name may already be taken.', 'GitHub menolak permintaan. Namanya mungkin sudah dipakai.'],
  CONFLICT: ['GitHub reports a conflict for this repository.', 'GitHub melaporkan konflik untuk repositori ini.'],
  RATE_LIMITED: ['GitHub rate limit reached. Try again later.', 'Batas laju GitHub tercapai. Coba lagi nanti.'],
  INTERRUPTED: ['Crewbit stopped during this step, so its outcome is unknown. Read GitHub before doing anything else.', 'Crewbit berhenti di tengah langkah ini sehingga hasilnya tidak diketahui. Baca GitHub sebelum melakukan hal lain.'],
  OUTCOME_UNKNOWN_REPOSITORY_EXISTS: ['A repository with this name exists, but Crewbit cannot prove it created it. Check it on GitHub, then link it or keep the Project local.', 'Repositori dengan nama ini ada, tetapi Crewbit tidak dapat membuktikan bahwa ia yang membuatnya. Periksa di GitHub, lalu tautkan atau biarkan Proyek lokal.'],
  LOCAL_RECORD_FAILED: ['The repository exists but the link could not be saved. Read GitHub again to link it.', 'Repositori ada tetapi tautannya tidak dapat disimpan. Baca GitHub lagi untuk menautkannya.'],
};
export function provisioningMessage(code: string, en: boolean): string {
  const m = MESSAGES[code];
  if (m) return m[en ? 0 : 1];
  return en ? 'The request could not be completed. The current state is unchanged unless shown otherwise.' : 'Permintaan tidak dapat diselesaikan. Keadaan tidak berubah kecuali ditampilkan lain.';
}

export function slugFrom(name: string): string {
  const slug = name.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase()
    .replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 64).replace(/-+$/, '');
  return slug.length >= 3 ? slug : slug ? slug + '-project' : 'new-project';
}
