import type {AgentRegistry,Integration,IntegrationKind} from './lib/api/auth';

// Display metadata only. Connection state comes exclusively from the registry.
export const groups=[
  ["runtime", "AI & Agent Runtime", "AI & Runtime Agent"],
  ["models", "LLM Providers", "Provider LLM"],
  ["source", "Source Control", "Kontrol Versi"],
  ["memory", "Knowledge & Memory", "Pengetahuan & Memori"],
  ["channels", "Notifications", "Notifikasi"]
] as const;

export const catalog=[
  ["hermes", "runtime", "Hermes Agent", "bot", "Optional runtime for dispatch, checkpoints and recovery.", "Runtime opsional untuk pengiriman tugas, checkpoint, dan pemulihan."],
  ["open_code", "runtime", "OpenCode", "server", "Use the OpenCode command-line adapter for agent tasks.", "Gunakan adapter baris perintah OpenCode untuk tugas agen."],
  ["codex", "runtime", "Codex", "code-xml", "Use the Codex command-line adapter for agent tasks.", "Gunakan adapter baris perintah Codex untuk tugas agen."],
  ["claude_code", "runtime", "Claude Code", "terminal", "Use the Claude Code command-line adapter for agent tasks.", "Gunakan adapter baris perintah Claude Code untuk tugas agen."],
  ["adapter", "runtime", "HTTP Agent Adapter", "server", "Optional adapter for agent runtimes with a compatible interface.", "Adapter opsional untuk runtime agent dengan antarmuka yang kompatibel."],
  ["mcp", "runtime", "MCP Server", "plug", "Inspect exposed tools and limit their scope before enabling access.", "Periksa tool dan batasi cakupannya sebelum mengaktifkan akses."],
  ["anthropic", "models", "Anthropic-compatible API", "code-xml", "Configure an endpoint that implements the Anthropic Messages API format.", "Konfigurasikan endpoint dengan format Anthropic Messages API."],
  ["openai", "models", "OpenAI-compatible API", "code-xml", "Configure an endpoint that implements the OpenAI API format.", "Konfigurasikan endpoint dengan format API OpenAI."],
  ["custom-model", "models", "Custom LLM Provider", "cpu", "Use a manually configured model if discovery is not supported.", "Gunakan model yang dikonfigurasi manual jika penemuan tidak didukung."],
  ["github", "source", "GitHub App", "git-branch", "Repository access, webhooks and GitHub Actions for project work.", "Akses repositori, webhook, dan GitHub Actions untuk pekerjaan proyek."],
  ["obsidian", "memory", "Obsidian Vault", "book-open", "Index Markdown and reconcile conflicts without overwriting notes.", "Indeks Markdown dan selesaikan konflik tanpa menimpa catatan."],
  ["markdown", "memory", "Local Markdown", "file-text", "Keep a local, scoped store for project and global knowledge.", "Simpan pengetahuan global dan proyek dalam ruang lokal masing-masing."],
  ["in-app", "channels", "In-app", "bell", "Show alerts and approvals in the Crewbit notification center.", "Tampilkan alert dan persetujuan di pusat notifikasi Crewbit."],
  ["telegram", "channels", "Telegram", "send", "Route selected alerts to a configured Telegram chat.", "Arahkan alert terpilih ke chat Telegram yang dikonfigurasi."],
  ["discord", "channels", "Discord", "message-square", "Route selected alerts to a configured Discord channel.", "Arahkan alert terpilih ke kanal Discord yang dikonfigurasi."],
  ["email", "channels", "Email", "mail", "Configure a destination for status reports and critical alerts.", "Konfigurasikan tujuan untuk laporan status dan alert kritis."],
  ["webhooks", "channels", "Webhooks", "radio", "Deliver outbound events to a configured receiver.", "Kirim peristiwa keluar ke penerima yang dikonfigurasi."]
] as const;

// Providers are matched by API protocol, never by vendor brand (routers and gateways such as
// 9Router, OpenRouter or LiteLLM use whichever protocol their endpoint actually implements).
export const providerProtocol:Readonly<Record<string,readonly [string,string]>>={
  anthropic:['Anthropic Messages API','Anthropic Messages API'],
  openai:['OpenAI API','OpenAI API'],
  'custom-model':['Manual model configuration','Konfigurasi model manual']
};

// Single source of truth for integration marks. Only verified official assets (see
// public/assets/integrations/ATTRIBUTION.md) are listed; every other integration keeps its generic glyph from `catalog`.
// kind: 'color' paints the artwork as shipped; 'mono' paints the official one-colour mark in the theme's black/white;
// 'discord' paints the official mark in Discord's blurple. Files live in public/assets/integrations/<file>.svg.
export const brandLogos:Readonly<Record<string,{file:string;kind:'color'|'mono'|'discord'}>>={
  open_code:{file:'opencode',kind:'color'},
  mcp:{file:'mcp',kind:'color'},
  anthropic:{file:'anthropic',kind:'mono'},
  openai:{file:'openai',kind:'mono'},
  github:{file:'github',kind:'mono'},
  obsidian:{file:'obsidian',kind:'color'},
  telegram:{file:'telegram',kind:'color'},
  discord:{file:'discord',kind:'discord'}
};

export function integrationCatalog(registry:AgentRegistry|undefined,en:boolean,states:readonly Integration[]=[],kinds:readonly IntegrationKind[]=[]){
  const entries:ReadonlyArray<readonly [string,string,string,string,string,string]>=catalog;
  const custom=[...(registry?.configured??[]),...(registry?.supported??[])].some(a=>a.kind==='custom');
  const items=custom?[...entries,['custom','runtime','Custom agent','bot','Custom runtime adapter.','Adapter runtime kustom.'] as const]:entries;
  return items.map(([id,group,name,glyph,description,local])=>{
    const connection=group==='runtime'?registry?.configured.find(a=>a.kind===id):undefined;
    const adapter=connection??(group==='runtime'?registry?.supported.find(a=>a.kind===id):undefined);
    const def=kinds.find(k=>k.kind===id);
    const instances=states.filter(x=>x.kind===id);
    const live=instances.length>0;
    const enabled=instances.filter(x=>x.enabled);
    const attention=live?enabled.some(x=>x.status==='unavailable'):!!connection?.enabled&&(connection.health==='degraded'||connection.health==='unavailable');
    // Healthy is reserved for network or vault verification; a CLI that merely answers --version is only "Detected".
    const healthy=live?!attention&&enabled.some(x=>x.status==='connected'):!!connection?.enabled&&connection.health==='healthy';
    const detected=live&&!healthy&&!attention&&enabled.some(x=>x.status==='detected');
    const ready=live&&!attention&&enabled.some(x=>(x.details as Record<string,unknown>).execution_ready===true);
    const builtIn=id==='markdown'||id==='in-app';
    const status=builtIn?(en?'Built in':'Bawaan'):live?(ready?(en?'Execution ready':'Siap dieksekusi'):healthy?(en?'Healthy':'Sehat'):attention?(en?'Needs attention':'Perlu perhatian'):detected?(en?'Detected':'Terdeteksi'):
        enabled.length===0?(instances.every(x=>!x.last_probe_at)?(en?'Configured':'Terkonfigurasi'):(en?'Disabled':'Nonaktif')):(en?'Unverified':'Belum diverifikasi')):
      def?.supported?(en?'Not configured':'Belum dikonfigurasi'):
      !adapter?(en?'Status unavailable':'Status tidak tersedia'):
      !connection?(en?'Not configured':'Belum dikonfigurasi'):
      !connection.enabled?(en?'Disabled':'Nonaktif'):
      healthy?(en?'Healthy':'Sehat'):attention?(en?'Needs attention':'Perlu perhatian'):(en?'Unverified':'Belum diverifikasi');
    const unsupported=def&&!def.supported?(def.unsupported_reason??'UNSUPPORTED'):undefined;
    const setup=!!def?.supported&&(def.multiple||!live);
    return {id,group,name,glyph,logo:brandLogos[id],description:en?description:local,connection,adapter,attention,healthy,status,instances,def,setup,configured:!!connection||live,unsupported};
  });
}

const AUTH_CODES=['AUTH_FAILED','AUTH_REQUIRED'];
/** Instance-level lifecycle label. Healthy needs network/vault verification; execution readiness needs a smoke task. */
export function stateLabel(i:Pick<Integration,'status'|'error_code'|'last_probe_at'|'details'>,en:boolean){
  const ready=(i.details as Record<string,unknown>|undefined)?.execution_ready===true;
  if(i.status==='unavailable')return AUTH_CODES.includes(i.error_code??'')?(en?'Authentication failed':'Autentikasi gagal'):(en?'Connection failed':'Koneksi gagal');
  if(i.status==='disabled')return i.last_probe_at?(en?'Disabled':'Nonaktif'):(en?'Configured':'Terkonfigurasi');
  if(i.status==='connected')return ready?(en?'Execution ready':'Siap dieksekusi'):(en?'Healthy':'Sehat');
  if(i.status==='detected')return ready?(en?'Execution ready':'Siap dieksekusi'):(en?'Detected':'Terdeteksi');
  return en?'Unverified':'Belum diverifikasi';
}
const errors:Readonly<Record<string,readonly [string,string]>>={
  BINARY_NOT_FOUND:['The command was not found on the server.','Perintah tidak ditemukan di server.'],
  PROBE_TIMEOUT:['The command did not answer within 3 seconds.','Perintah tidak menjawab dalam 3 detik.'],
  SECRET_STORE_UNAVAILABLE:['The credential store is unavailable (key missing or unreadable). Nothing was changed.','Penyimpanan kredensial tidak tersedia (kunci hilang atau tidak terbaca). Tidak ada yang diubah.'],
  AUTH_FAILED:['The endpoint rejected the credential.','Endpoint menolak kredensial.'],
  DISCOVERY_UNSUPPORTED:['The endpoint does not list models. Add models manually.','Endpoint tidak menampilkan daftar model. Tambahkan model secara manual.'],
  TLS_UNAVAILABLE:['HTTPS endpoints need the TLS client, which is not available in this release. Use a local HTTP endpoint.','Endpoint HTTPS membutuhkan klien TLS yang belum tersedia di rilis ini. Gunakan endpoint HTTP lokal.'],
  TLS_CLIENT_REQUIRED:['Needs the TLS client, which is not available in this release.','Membutuhkan klien TLS yang belum tersedia di rilis ini.'],
  SMTP_CLIENT_REQUIRED:['Needs the SMTP client, which is not available in this release.','Membutuhkan klien SMTP yang belum tersedia di rilis ini.'],
  ENDPOINT_BLOCKED:['This address is never allowed (metadata, link-local or unspecified).','Alamat ini tidak pernah diizinkan (metadata, link-local, atau tidak ditentukan).'],
  LOCAL_ENDPOINT_NOT_ALLOWED:['Local and private addresses need "Allow local endpoint".','Alamat lokal dan privat membutuhkan "Izinkan endpoint lokal".'],
  CLEARTEXT_PUBLIC_ENDPOINT:['Public endpoints cannot use plain HTTP.','Endpoint publik tidak boleh memakai HTTP biasa.'],
  ENDPOINT_UNREACHABLE:['The endpoint could not be reached.','Endpoint tidak dapat dijangkau.'],
  ENDPOINT_TIMEOUT:['The endpoint did not answer in time.','Endpoint tidak menjawab tepat waktu.'],
  RESPONSE_TOO_LARGE:['The response was larger than the allowed limit.','Respons melebihi batas yang diizinkan.'],
  BAD_RESPONSE:['The endpoint returned an unexpected response.','Endpoint mengembalikan respons yang tidak terduga.'],
  REDIRECT_NOT_FOLLOWED:['The endpoint redirected; redirects are not followed.','Endpoint mengalihkan; pengalihan tidak diikuti.'],
  INVALID_URL:['The address is not a valid http(s) URL.','Alamat bukan URL http(s) yang valid.'],
  VAULT_UNAVAILABLE:['The vault folder is not readable on the server.','Folder vault tidak terbaca di server.'],
  NOT_AUTHENTICATED:['The GitHub CLI is not signed in on the server.','GitHub CLI belum masuk di server.'],
  AUTH_REQUIRED:['The command-line tool is installed but not signed in. Sign in with it on the server, then reconnect.','Alat baris perintah terpasang tetapi belum masuk. Masuk dengan alat itu di server, lalu hubungkan ulang.'],
  PROTOCOL_MISMATCH:['The endpoint does not implement the expected protocol.','Endpoint tidak mengimplementasikan protokol yang diharapkan.'],
  HTTP_ERROR:['The endpoint answered with a server error.','Endpoint menjawab dengan kesalahan server.'],
  EXECUTION_FAILED:['The smoke task did not return the expected answer.','Tugas uji tidak mengembalikan jawaban yang diharapkan.'],
  EXECUTION_TIMEOUT:['The smoke task did not finish in time.','Tugas uji tidak selesai tepat waktu.'],
  EXECUTION_UNSUPPORTED:['Execution cannot be verified for this runtime in this release.','Eksekusi tidak dapat diverifikasi untuk runtime ini di rilis ini.'],
  EXECUTION_CHECK_UNAVAILABLE:['Connect and sign in first; this runtime must be enabled and verified.','Hubungkan dan masuk dahulu; runtime ini harus aktif dan terverifikasi.'],
  BASE_URL_WITHOUT_V1:['Use the server root without /v1.','Gunakan root server tanpa /v1.'],
  REQUIRED:['This field is required.','Kolom ini wajib diisi.'],
  STALE_REVISION:['This item changed elsewhere. Reload and try again.','Item ini berubah di tempat lain. Muat ulang lalu coba lagi.']
};
export function probeError(code:string|null|undefined,en:boolean){
  return code?(errors[code]?.[en?0:1]??(en?'The integration could not be verified.':'Integrasi tidak dapat diverifikasi.')):'';
}
export function unsupportedReason(code:string|undefined,en:boolean){
  return code?(errors[code]?.[en?0:1]??(en?'Not available in this release.':'Belum tersedia di rilis ini.')):'';
}
export function backoffText(ms:number|null|undefined,en:boolean){
  if(!ms||ms<=0)return '';
  const s=Math.max(1,Math.ceil(ms/1000));
  return en?`Retry available in ${s}s.`:`Coba lagi dalam ${s} dtk.`;
}
export const tierOrder=['installed','authentication','connectivity','capability','execution_ready'] as const;
export function tierSummary(details:object|undefined){
  const d=(details??{}) as Record<string,unknown>;
  return tierOrder.filter(t=>t in d).map(t=>`${t.replace('_',' ')}: ${String(d[t])}`).join(' · ');
}
export function instanceLine(i:Integration,en:boolean){
  return [stateLabel(i,en),i.observed_version,i.has_secret?(en?'credential stored (write-only)':'kredensial tersimpan (hanya tulis)'):''].filter(Boolean).join(' · ');
}
