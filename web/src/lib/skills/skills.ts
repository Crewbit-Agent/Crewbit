// Pure helpers for the Skills page: display metadata, localisation of server codes, upload encoding.
export const CATEGORY_ICON: Record<string, string> = {
  planning: 'route', design: 'layers', engineering: 'code-xml', data: 'database', quality: 'circle-check',
  security: 'shield-check', operations: 'git-branch', knowledge: 'book-open', workforce: 'users', writing: 'file-text', general: 'sparkles',
};
const CATEGORY_ID: Record<string, string> = {
  planning: 'Perencanaan', design: 'Desain', engineering: 'Rekayasa', data: 'Data', quality: 'Kualitas', security: 'Keamanan',
  operations: 'Operasi', knowledge: 'Pengetahuan', workforce: 'Manajemen Tenaga Kerja', writing: 'Penulisan', general: 'Umum',
};
const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
export const categoryLabel = (c: string, en: boolean) => (en ? (c === 'workforce' ? 'Workforce Management' : cap(c)) : CATEGORY_ID[c] ?? cap(c));
export const originLabel = (o: string, en: boolean) =>
  ({ builtin: en ? 'Built-in' : 'Bawaan', imported: en ? 'Imported' : 'Impor', custom: en ? 'Custom' : 'Kustom' })[o] ?? o;

type Msg = [string, string];
const MESSAGES: Record<string, Msg> = {
  NAME_INVALID: ['Use a name with letters or digits (up to 100 characters).', 'Gunakan nama dengan huruf atau angka (maksimal 100 karakter).'],
  DESCRIPTION_REQUIRED: ['Add a short description of what the skill does and when to use it.', 'Tambahkan deskripsi singkat tentang fungsi skill dan kapan digunakan.'],
  DESCRIPTION_INVALID: ['The description must be 1–1024 characters without control characters.', 'Deskripsi harus 1–1024 karakter tanpa karakter kontrol.'],
  INSTRUCTIONS_REQUIRED: ['Write the instructions for this skill.', 'Tulis instruksi untuk skill ini.'],
  CATEGORY_INVALID: ['Choose a category.', 'Pilih kategori.'],
  SKILL_NAME_TAKEN: ['A skill with this name already exists.', 'Skill dengan nama ini sudah ada.'],
  SKILL_NAME_RESERVED: ['This name belongs to a Built-in skill. Duplicate the Built-in skill and rename the copy instead.', 'Nama ini milik skill bawaan. Duplikat skill bawaan lalu ganti nama salinannya.'],
  SKILL_PROTECTED: ['Built-in skills cannot be removed. You can disable them.', 'Skill bawaan tidak dapat dihapus. Anda dapat menonaktifkannya.'],
  SKILL_READ_ONLY: ['Built-in and imported skills are read-only. Duplicate it to make an editable copy.', 'Skill bawaan dan impor bersifat hanya-baca. Duplikat untuk membuat salinan yang dapat disunting.'],
  SKILL_REVISION_CONFLICT: ['This skill changed since you opened it. Reload and try again.', 'Skill ini berubah sejak Anda membukanya. Muat ulang lalu coba lagi.'],
  SKILL_NOT_FOUND: ['This skill no longer exists.', 'Skill ini sudah tidak ada.'],
  SKILL_MD_MISSING: ['No SKILL.md was found at this location.', 'SKILL.md tidak ditemukan di lokasi ini.'],
  SKILL_MD_INVALID: ['SKILL.md is not valid UTF-8 text.', 'SKILL.md bukan teks UTF-8 yang valid.'],
  SKILL_MD_TOO_LARGE: ['SKILL.md is larger than 100 KiB.', 'SKILL.md lebih besar dari 100 KiB.'],
  FRONTMATTER_MISSING: ['SKILL.md must start with YAML frontmatter containing name and description.', 'SKILL.md harus diawali frontmatter YAML berisi name dan description.'],
  FRONTMATTER_UNCLOSED: ['The SKILL.md frontmatter is not closed with ---.', 'Frontmatter SKILL.md tidak ditutup dengan ---.'],
  FRONTMATTER_INVALID: ['The SKILL.md frontmatter is malformed.', 'Frontmatter SKILL.md tidak valid.'],
  NAME_REQUIRED: ['The frontmatter needs a name.', 'Frontmatter memerlukan name.'],
  UNSAFE_PATH: ['The package contains an unsafe file path and was rejected.', 'Paket berisi path file yang tidak aman dan ditolak.'],
  UNSAFE_ENTRY: ['The package contains a symbolic link or special file and was rejected.', 'Paket berisi symbolic link atau file khusus dan ditolak.'],
  FILE_TOO_LARGE: ['A file in the package is larger than 256 KiB.', 'Ada file dalam paket yang lebih besar dari 256 KiB.'],
  PACKAGE_TOO_LARGE: ['The package is larger than 2 MiB.', 'Paket lebih besar dari 2 MiB.'],
  TOO_MANY_FILES: ['The package has more than 64 supporting files.', 'Paket memiliki lebih dari 64 file pendukung.'],
  TOO_DEEP: ['The package folders are nested too deeply.', 'Folder paket terlalu dalam.'],
  DUPLICATE_PATH: ['The package contains the same path twice.', 'Paket berisi path yang sama dua kali.'],
  FILE_INVALID: ['A selected file could not be read.', 'File yang dipilih tidak dapat dibaca.'],
  SOURCE_URL_INVALID: ['Use a GitHub URL such as https://github.com/owner/repo/tree/main/skills/name.', 'Gunakan URL GitHub seperti https://github.com/owner/repo/tree/main/skills/nama.'],
  SOURCE_NOT_FOUND: ['The source was not found or is not public.', 'Sumber tidak ditemukan atau tidak bersifat publik.'],
  SOURCE_RATE_LIMITED: ['The source is rate limiting requests. Try again in a minute.', 'Sumber membatasi permintaan. Coba lagi sebentar lagi.'],
  SOURCE_REJECTED: ['The source answered with an error.', 'Sumber mengembalikan kesalahan.'],
  SOURCE_NOT_A_DIRECTORY: ['This location is not a skill folder.', 'Lokasi ini bukan folder skill.'],
  SOURCE_UNSUPPORTED: ['This import source is not available on this server.', 'Sumber impor ini tidak tersedia di server ini.'],
  PATH_NOT_ALLOWED: ['This folder is outside the server folders you authorised for skill import.', 'Folder ini berada di luar folder server yang Anda izinkan untuk impor skill.'],
  INVALID_URL: ['Enter a valid https:// URL.', 'Masukkan URL https:// yang valid.'],
  ENDPOINT_BLOCKED: ['This address is not allowed (private or reserved network).', 'Alamat ini tidak diizinkan (jaringan privat atau khusus).'],
  LOCAL_ENDPOINT_NOT_ALLOWED: ['This address is not allowed (private or reserved network).', 'Alamat ini tidak diizinkan (jaringan privat atau khusus).'],
  CLEARTEXT_PUBLIC_ENDPOINT: ['Only https:// sources are allowed.', 'Hanya sumber https:// yang diizinkan.'],
  REDIRECT_NOT_FOLLOWED: ['The URL redirects elsewhere. Use the final https:// address.', 'URL mengarah ke tempat lain. Gunakan alamat https:// akhirnya.'],
  RESPONSE_TOO_LARGE: ['The document is too large.', 'Dokumen terlalu besar.'],
  ENDPOINT_UNREACHABLE: ['The source could not be reached.', 'Sumber tidak dapat dijangkau.'],
  IMPORT_EXPIRED: ['The review expired. Start the import again.', 'Tinjauan kedaluwarsa. Mulai impor lagi.'],
  NETWORK: ['Network error. Check the connection and try again.', 'Kesalahan jaringan. Periksa koneksi lalu coba lagi.'],
};
export function skillMessage(code: string, en: boolean): string {
  const m = MESSAGES[code];
  if (m) return en ? m[0] : m[1];
  if (code.startsWith('ENDPOINT_') || code.startsWith('TLS_')) return en ? 'The source could not be reached securely.' : 'Sumber tidak dapat dijangkau dengan aman.';
  return en ? 'The request could not be completed.' : 'Permintaan tidak dapat diselesaikan.';
}
const WARNINGS: Record<string, Msg> = {
  contains_scripts: ['Contains script or executable files. Crewbit never runs them automatically; execution stays subject to Engine, tool and approval policies.', 'Berisi file skrip atau yang dapat dieksekusi. Crewbit tidak pernah menjalankannya otomatis; eksekusi tetap tunduk pada kebijakan Engine, tool, dan persetujuan.'],
  contains_binary_files: ['Contains binary (non-text) files.', 'Berisi file biner (bukan teks).'],
  declares_allowed_tools: ['Declares allowed-tools. Crewbit ignores it: a skill grants no tool access or permissions.', 'Mendeklarasikan allowed-tools. Crewbit mengabaikannya: skill tidak memberikan akses tool atau izin.'],
  single_document: ['Only the SKILL.md document was imported; supporting files at the source were not fetched.', 'Hanya dokumen SKILL.md yang diimpor; file pendukung di sumber tidak diambil.'],
};
export const warningText = (w: string, en: boolean) => (WARNINGS[w] ? WARNINGS[w]![en ? 0 : 1] : w);

/** Mirrors the server's name → identifier rule for the live hint in the editor (the server is authoritative). */
export function slugify(title: string): string {
  const s = title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 64).replace(/-+$/g, '');
  return s;
}
export function formatBytes(n: number): string {
  return n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KiB` : `${(n / 1024 / 1024).toFixed(1)} MiB`;
}
export function toBase64(bytes: Uint8Array): string {
  let bin = '';
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}
export interface PickedFile { path: string; file: File }
/** Browser files → upload entries with package-relative paths (a common top folder is kept; the server strips it). */
export async function encodeFiles(files: PickedFile[]): Promise<{ path: string; content_base64: string }[]> {
  return Promise.all(files.map(async f => ({ path: f.path, content_base64: toBase64(new Uint8Array(await f.file.arrayBuffer())) })));
}
export const relativePath = (f: File) => (f as File & { webkitRelativePath?: string }).webkitRelativePath || f.name;
