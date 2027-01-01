import type {AgentRegistry,Integration,IntegrationKind} from './lib/api/auth';

// Display metadata only. Connection state comes exclusively from the registry.
export const groups=[
  ["runtime", "Engines — Agent Harness", "Engine — Harness Agen"],
  ["models", "Brains — AI Provider & Model", "Brain — Provider & Model AI"],
  ["tools", "Tools — MCP & Tool Capabilities", "Tools — MCP & Kapabilitas Tool"],
  ["memory", "Knowledge — Knowledge & Memory", "Knowledge — Pengetahuan & Memori"],
  ["source", "Source Control", "Kontrol Versi"],
  ["channels", "Notifications", "Notifikasi"]
] as const;

export const catalog=[
  ["hermes", "runtime", "Hermes Agent", "bot", "Optional Engine for dispatch, checkpoints and recovery.", "Engine opsional untuk pengiriman tugas, checkpoint, dan pemulihan."],
  ["open_code", "runtime", "OpenCode", "server", "Run Crew Member tasks with the OpenCode command-line Engine.", "Jalankan tugas Crew Member dengan Engine baris perintah OpenCode."],
  ["codex", "runtime", "Codex", "code-xml", "Run Crew Member tasks with the Codex command-line Engine.", "Jalankan tugas Crew Member dengan Engine baris perintah Codex."],
  ["claude_code", "runtime", "Claude Code", "terminal", "Run Crew Member tasks with the Claude Code command-line Engine.", "Jalankan tugas Crew Member dengan Engine baris perintah Claude Code."],
  ["adapter", "runtime", "HTTP Agent Adapter", "server", "Optional Engine adapter for any agent harness with a compatible interface.", "Adapter Engine opsional untuk harness agen apa pun dengan antarmuka yang kompatibel."],
  ["mcp", "tools", "MCP Server", "plug", "Give Crew Members extra Tools: inspect exposed tools and limit their scope before enabling access.", "Beri Crew Member Tools tambahan: periksa tool dan batasi cakupannya sebelum mengaktifkan akses."],
  ["anthropic", "models", "Anthropic-compatible API", "code-xml", "Brain: configure an endpoint that implements the Anthropic Messages API format.", "Brain: konfigurasikan endpoint dengan format Anthropic Messages API."],
  ["openai", "models", "OpenAI-compatible API", "code-xml", "Brain: configure an endpoint that implements the OpenAI API format.", "Brain: konfigurasikan endpoint dengan format API OpenAI."],
  ["custom-model", "models", "Custom Provider", "cpu", "Brain: use a manually configured provider and model if discovery is not supported.", "Brain: gunakan provider dan model yang dikonfigurasi manual jika penemuan tidak didukung."],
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
// 'discord' paints the official mark in Discord's blurple; 'themed' swaps the official dark/light raster variants (hermes-dark.png / hermes-light.png). Files live in public/assets/integrations/<file>.svg.
export const brandLogos:Readonly<Record<string,{file:string;kind:'color'|'mono'|'discord'|'themed'}>>={
  hermes:{file:'hermes',kind:'themed'},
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
  const items=custom?[...entries,['custom','runtime','Custom Engine','bot','Custom Engine adapter.','Adapter Engine kustom.'] as const]:entries;
  return items.map(([id,group,name,glyph,description,local])=>{
    const connection=group==='runtime'||id==='mcp'?registry?.configured.find(a=>a.kind===id):undefined;
    const adapter=connection??(group==='runtime'||id==='mcp'?registry?.supported.find(a=>a.kind===id):undefined);
    const def=kinds.find(k=>k.kind===id);
    const instances=states.filter(x=>x.kind===id);
    const live=instances.length>0;
    const enabled=instances.filter(x=>x.enabled);
    const attention=live?enabled.some(x=>x.status==='unavailable'):!!connection?.enabled&&(connection.health==='degraded'||connection.health==='unavailable');
    // Healthy is reserved for network or vault verification; a CLI that merely answers --version is only "Detected".
    const healthy=live?!attention&&enabled.some(x=>x.status==='connected'):!!connection?.enabled&&connection.health==='healthy';
    const builtIn=id==='markdown'||id==='in-app';
    const agg=aggregateState(instances,en);
    const status=builtIn?(en?'Built in':'Bawaan'):live?agg.label:
      def?.supported?(en?'Not configured':'Belum dikonfigurasi'):
      !adapter?(en?'Status unavailable':'Status tidak tersedia'):
      !connection?(en?'Not configured':'Belum dikonfigurasi'):
      !connection.enabled?(en?'Disabled':'Nonaktif'):
      healthy?(en?'Connected':'Terhubung'):attention?(en?'Needs attention':'Perlu perhatian'):(en?'Not verified':'Belum diverifikasi');
    const unsupported=def&&!def.supported?(def.unsupported_reason??'UNSUPPORTED'):undefined;
    const setup=!!def?.supported&&(def.multiple||!live);
    return {id,group,name,glyph,logo:brandLogos[id],description:en?description:local,connection,adapter,attention,healthy,status,tone:live?agg.tone:(attention?'danger':healthy?'success':'muted') as Tone,instances,def,setup,configured:!!connection||live,unsupported};
  });
}

const DISCOVERY_CODES=['RESPONSE_TOO_LARGE','BAD_RESPONSE','DISCOVERY_UNSUPPORTED'];
const AUTH_CODES=['AUTH_FAILED','AUTH_REQUIRED','EXECUTION_AUTH_FAILED'];
export type Tone='success'|'danger'|'neutral'|'muted';
/** Compact, honest state of one configured instance (card rows). Saved configuration alone is never "Connected". */
/** The one operation currently running on THIS instance (never shared between instances). */
export type Activity='test'|'inference'|'execution'|'';
export function compactState(i:Pick<Integration,'status'|'error_code'|'enabled'|'details'>,en:boolean,activity:Activity|boolean=''):{key:string;label:string;tone:Tone}{
  const op=activity===true?'test':activity;
  if(op==='test')return {key:'connecting',label:en?'Connecting...':'Menghubungkan...',tone:'neutral'};
  if(op==='inference')return {key:'verifying',label:en?'Verifying inference...':'Memverifikasi inferensi...',tone:'neutral'};
  if(op==='execution')return {key:'verifying',label:en?'Testing Engine login...':'Menguji login Engine...',tone:'neutral'};
  if(!i.enabled||i.status==='disabled')return {key:'disabled',label:en?'Disabled':'Nonaktif',tone:'muted'};
  if(i.status==='unavailable'){
    const rejected=(i.details as Record<string,unknown>|undefined)?.authentication==='rejected';
    if(DISCOVERY_CODES.includes(i.error_code??'')&&!rejected)return {key:'discovery-failed',label:en?'Discovery failed':'Penemuan gagal',tone:'danger'};
    return AUTH_CODES.includes(i.error_code??'')||rejected?{key:'auth-failed',label:en?'Authentication failed':'Autentikasi gagal',tone:'danger'}:{key:'failed',label:en?'Connection failed':'Koneksi gagal',tone:'danger'};
  }
  if(i.status==='connected')return {key:'connected',label:en?'Connected':'Terhubung',tone:'success'};
  if(i.status==='detected')return {key:'detected',label:en?'Detected':'Terdeteksi',tone:'neutral'};
  return {key:'unverified',label:en?'Not verified':'Belum diverifikasi',tone:'muted'};
}
/** Card-level state from the real instances: disabled instances never count as failures. */
export function aggregateState(list:ReadonlyArray<Pick<Integration,'status'|'enabled'>>,en:boolean):{key:string;label:string;tone:Tone}{
  if(!list.length)return {key:'none',label:en?'Not configured':'Belum dikonfigurasi',tone:'muted'};
  const on=list.filter(x=>x.enabled&&x.status!=='disabled');
  if(!on.length)return {key:'disabled',label:en?'Disabled':'Nonaktif',tone:'muted'};
  if(on.some(x=>x.status==='unavailable'))return {key:'attention',label:en?'Needs attention':'Perlu perhatian',tone:'danger'};
  if(on.some(x=>x.status==='connected'))return {key:'connected',label:en?'Connected':'Terhubung',tone:'success'};
  if(on.every(x=>x.status==='detected'))return {key:'detected',label:en?'Detected':'Terdeteksi',tone:'neutral'};
  return {key:'unverified',label:en?'Not verified':'Belum diverifikasi',tone:'muted'};
}
/** Instance-level lifecycle label. Healthy needs network/vault verification; a passed Engine login test needs a real smoke task. */
export function stateLabel(i:Pick<Integration,'status'|'error_code'|'last_probe_at'|'details'>,en:boolean){
  const ready=(i.details as Record<string,unknown>|undefined)?.execution_ready===true;
  if(i.status==='unavailable'&&DISCOVERY_CODES.includes(i.error_code??''))return en?'Discovery failed':'Penemuan gagal';
  if(i.status==='unavailable')return AUTH_CODES.includes(i.error_code??'')?(en?'Authentication failed':'Autentikasi gagal'):(en?'Connection failed':'Koneksi gagal');
  if(i.status==='disabled')return i.last_probe_at?(en?'Disabled':'Nonaktif'):(en?'Configured':'Terkonfigurasi');
  if(i.status==='connected')return ready?(en?'Engine login OK':'Login Engine OK'):(en?'Healthy':'Sehat');
  if(i.status==='detected')return ready?(en?'Engine login OK':'Login Engine OK'):(en?'Detected':'Terdeteksi');
  return en?'Unverified':'Belum diverifikasi';
}
const errors:Readonly<Record<string,readonly [string,string]>>={
  RATE_LIMITED:['The service is rate limiting requests. Try again later.','Layanan membatasi permintaan. Coba lagi nanti.'],
  NO_MODEL_SELECTED:['No model is available. Set a default model or add models manually.','Tidak ada model. Atur model default atau tambahkan model manual.'],
  MODEL_OR_ENDPOINT_NOT_FOUND:['The endpoint or model was not found.','Endpoint atau model tidak ditemukan.'],
  PROVIDER_REJECTED_REQUEST:['The provider rejected the request (check the model name).','Provider menolak permintaan (periksa nama model).'],
  PROVIDER_ERROR:['The provider returned a server error.','Provider mengembalikan kesalahan server.'],
  EMPTY_COMPLETION:['The provider answered without any text.','Provider menjawab tanpa teks.'],
  INFERENCE_EMPTY_CONTENT:['The provider answered without any text.','Provider menjawab tanpa teks.'],
  INFERENCE_OUTPUT_LIMIT_REACHED:['The model used its whole output budget before producing text. Try a non-reasoning model or another model.','Model menghabiskan seluruh anggaran output sebelum menghasilkan teks. Coba model non-penalaran atau model lain.'],
  INFERENCE_REASONING_ONLY:['The model returned only reasoning and no final text.','Model hanya mengembalikan penalaran tanpa teks akhir.'],
  INFERENCE_INVALID_RESPONSE:['The provider reply was not a valid completion.','Balasan provider bukan completion yang valid.'],
  INFERENCE_UNSUPPORTED_PARAMETER:['The provider rejected a request parameter.','Provider menolak sebuah parameter permintaan.'],
  INFERENCE_UNEXPECTED_STREAM:['The provider streamed a reply that was not requested.','Provider mengirim balasan stream yang tidak diminta.'],
  INFERENCE_PROVIDER_ERROR:['The provider reported an error instead of a completion.','Provider melaporkan error, bukan completion.'],
  TOOL_NOT_ALLOWED:['This tool is not on the allow-list.','Tool ini tidak ada dalam daftar izin.'],
  TOOL_NOT_ADVERTISED:['The server does not advertise this tool.','Server tidak mengiklankan tool ini.'],
  TOOL_PROTOCOL_ERROR:['The MCP server returned an error for the call.','Server MCP mengembalikan kesalahan untuk panggilan.'],
  VAULT_NOT_FOUND:['The vault folder was not found on the server.','Folder vault tidak ditemukan di server.'],
  VAULT_READ_ONLY:['This vault is read only.','Vault ini hanya-baca.'],
  CONFLICT:['The file changed since it was read. Nothing was overwritten.','Berkas berubah sejak dibaca. Tidak ada yang ditimpa.'],
  REPOSITORY_NOT_CONFIGURED:['Set a repository (owner/name) on this connection first.','Atur repositori (pemilik/nama) pada koneksi ini terlebih dahulu.'],
  UNSUPPORTED_FOR_APP:['GitHub Projects need a user token or a supervised session, not an App.','GitHub Projects membutuhkan token pengguna atau sesi terawasi, bukan App.'],
  FORBIDDEN:['GitHub denied this operation (permissions or scopes).','GitHub menolak operasi ini (izin atau scope).'],

  BINARY_NOT_FOUND:['The command was not found on the server.','Perintah tidak ditemukan di server.'],
  PROBE_TIMEOUT:['The command did not answer within 3 seconds.','Perintah tidak menjawab dalam 3 detik.'],
  SECRET_STORE_UNAVAILABLE:['The credential store is unavailable (key missing or unreadable). Nothing was changed.','Penyimpanan kredensial tidak tersedia (kunci hilang atau tidak terbaca). Tidak ada yang diubah.'],
  AUTH_FAILED:['The endpoint rejected the credential.','Endpoint menolak kredensial.'],
  DISCOVERY_UNSUPPORTED:['The endpoint does not list models. Add models manually.','Endpoint tidak menampilkan daftar model. Tambahkan model secara manual.'],
  TLS_CERTIFICATE_INVALID:['The server certificate was rejected (untrusted, expired or not valid for this host name). Verification is never disabled; for a private CA ask the server owner to set CREWBIT_EXTRA_CA_FILE.','Sertifikat server ditolak (tidak tepercaya, kedaluwarsa, atau tidak berlaku untuk nama host ini). Verifikasi tidak pernah dimatikan; untuk CA privat minta pemilik server mengatur CREWBIT_EXTRA_CA_FILE.'],
  TLS_HANDSHAKE_FAILED:['The secure connection could not be established.','Koneksi aman tidak dapat dibuat.'],
  TLS_CA_INVALID:['The private CA bundle (CREWBIT_EXTRA_CA_FILE) is missing or invalid, so HTTPS checks are refused.','Bundel CA privat (CREWBIT_EXTRA_CA_FILE) hilang atau tidak valid, sehingga pemeriksaan HTTPS ditolak.'],
  UNAUTHENTICATED_PUBLIC_ENDPOINT:['An unauthenticated endpoint must be on a private network; a public address was refused.','Endpoint tanpa autentikasi harus berada di jaringan privat; alamat publik ditolak.'],
  NOT_PERMITTED:['Not allowed for this configuration (unauthenticated access needs a private endpoint and is limited to Brain, Tools and Engine endpoints).','Tidak diizinkan untuk konfigurasi ini (akses tanpa autentikasi butuh endpoint privat dan hanya untuk endpoint Brain, Tools, dan Engine).'],
  CHAT_UNREACHABLE:['The bot token works but the chat is not reachable. Check the chat ID and that the bot was added.','Token bot berfungsi tetapi chat tidak dapat dijangkau. Periksa ID chat dan pastikan bot sudah ditambahkan.'],
  WEBHOOK_NOT_FOUND:['The webhook does not exist (deleted or wrong URL).','Webhook tidak ada (dihapus atau URL salah).'],
  INVALID_WEBHOOK_URL:['Enter the full Discord webhook URL (https://discord.com/api/webhooks/<id>/<token>).','Masukkan URL webhook Discord lengkap (https://discord.com/api/webhooks/<id>/<token>).'],
  INSTALLATION_NOT_FOUND:['The GitHub App is not installed with this installation ID.','GitHub App tidak terpasang dengan installation ID ini.'],
  REPO_NOT_ACCESSIBLE:['The credential cannot access this repository.','Kredensial tidak dapat mengakses repositori ini.'],
  INSUFFICIENT_PERMISSIONS:['The credential can read this repository but cannot push to it.','Kredensial dapat membaca repositori ini tetapi tidak dapat melakukan push.'],
  APP_ID_MISMATCH:['The private key belongs to a different GitHub App than the App ID.','Kunci privat milik GitHub App lain dibanding App ID.'],
  INVALID_PRIVATE_KEY:['The private key is not a valid RSA PEM key.','Kunci privat bukan kunci PEM RSA yang valid.'],
  SUPERVISED_USES_GH_SESSION:['Supervised mode uses the server\'s GitHub CLI session; remove the API address, or pick another mode.','Mode terawasi memakai sesi GitHub CLI server; hapus alamat API, atau pilih mode lain.'],
  STARTTLS_UNSUPPORTED:['The mail server does not offer STARTTLS, so the password was not sent. Use implicit TLS or another server.','Server surel tidak menawarkan STARTTLS, sehingga kata sandi tidak dikirim. Gunakan TLS implisit atau server lain.'],
  SMTP_PROTOCOL_ERROR:['The mail server answered unexpectedly.','Server surel menjawab secara tak terduga.'],
  DELIVERY_FAILED:['The test notification was not accepted by the service.','Notifikasi uji tidak diterima oleh layanan.'],
  OPERATION_IN_PROGRESS:['Another check for this instance is still running. Wait for it to finish.','Pemeriksaan lain untuk instance ini masih berjalan. Tunggu hingga selesai.'],
  DELIVERY_CHECK_UNAVAILABLE:['Connect successfully first; test notifications need an enabled, connected channel.','Hubungkan dengan sukses dahulu; notifikasi uji membutuhkan kanal yang aktif dan terhubung.'],
  CLEARTEXT_NOT_ALLOWED:['Plain connections are only allowed to a private server you approved.','Koneksi tanpa enkripsi hanya diizinkan ke server privat yang Anda setujui.'],
  CREDENTIAL_REQUIRED:['A credential is required for this configuration.','Kredensial diperlukan untuk konfigurasi ini.'],
  INSUFFICIENT_SCOPE:['The credential lacks a required permission.','Kredensial tidak memiliki izin yang diperlukan.'],
  ENDPOINT_BLOCKED:['This address is never allowed (metadata, link-local or unspecified).','Alamat ini tidak pernah diizinkan (metadata, link-local, atau tidak ditentukan).'],
  LOCAL_ENDPOINT_NOT_ALLOWED:['Local and private addresses need "Allow local endpoint".','Alamat lokal dan privat membutuhkan "Izinkan endpoint lokal".'],
  CLEARTEXT_PUBLIC_ENDPOINT:['Public endpoints cannot use plain HTTP.','Endpoint publik tidak boleh memakai HTTP biasa.'],
  ENDPOINT_UNREACHABLE:['The endpoint could not be reached.','Endpoint tidak dapat dijangkau.'],
  UNAUTHENTICATED_WITH_CREDENTIAL:['A credential is stored, so this endpoint cannot be marked unauthenticated. Untick that option, or remove the credential first.','Kredensial sudah tersimpan, jadi endpoint ini tidak dapat ditandai tanpa autentikasi. Hilangkan centang itu, atau hapus kredensial terlebih dahulu.'],
  ENDPOINT_CONNECT_TIMEOUT:['Could not connect to the endpoint in time. Check the address, port and network.','Tidak dapat terhubung ke endpoint tepat waktu. Periksa alamat, port, dan jaringan.'],
  ENDPOINT_TLS_TIMEOUT:['The secure (TLS) handshake did not finish in time.','Jabat tangan aman (TLS) tidak selesai tepat waktu.'],
  ENDPOINT_RESPONSE_TIMEOUT:['The endpoint connected but did not start answering in time.','Endpoint terhubung tetapi tidak mulai menjawab tepat waktu.'],
  ENDPOINT_BODY_TIMEOUT:['The endpoint started answering but did not finish in time.','Endpoint mulai menjawab tetapi tidak selesai tepat waktu.'],
  ENDPOINT_TIMEOUT:['The endpoint did not answer in time.','Endpoint tidak menjawab tepat waktu.'],
  RESPONSE_TOO_LARGE:['The response was larger than the allowed limit. The endpoint answered; this is not a connection failure.','Respons melebihi batas yang diizinkan. Endpoint menjawab; ini bukan kegagalan koneksi.'],
  BAD_RESPONSE:['The endpoint returned an unexpected response.','Endpoint mengembalikan respons yang tidak terduga.'],
  REDIRECT_NOT_FOLLOWED:['The endpoint redirected; redirects are not followed.','Endpoint mengalihkan; pengalihan tidak diikuti.'],
  INVALID_URL:['The address is not a valid http(s) URL.','Alamat bukan URL http(s) yang valid.'],
  VAULT_UNAVAILABLE:['The vault folder is not readable on the server.','Folder vault tidak terbaca di server.'],
  NOT_AUTHENTICATED:['The GitHub CLI is not signed in on the server.','GitHub CLI belum masuk di server.'],
  AUTH_REQUIRED:['The command-line tool is installed but not signed in. Sign in with it on the server, then reconnect.','Alat baris perintah terpasang tetapi belum masuk. Masuk dengan alat itu di server, lalu hubungkan ulang.'],
  PROTOCOL_MISMATCH:['The endpoint does not implement the expected protocol.','Endpoint tidak mengimplementasikan protokol yang diharapkan.'],
  HTTP_ERROR:['The endpoint answered with a server error.','Endpoint menjawab dengan kesalahan server.'],
  GITHUB_REQUEST_FAILED:['GitHub rejected the request. Check the repository, branch names and your permissions.','GitHub menolak permintaan. Periksa repositori, nama branch, dan izin Anda.'],
  VALIDATION_FAILED:['GitHub could not apply this change (for example the branch or file already exists).','GitHub tidak dapat menerapkan perubahan ini (misalnya branch atau file sudah ada).'],
  INVALID_INPUT:['One of the values is not allowed. Check names, paths and required fields.','Salah satu nilai tidak diizinkan. Periksa nama, path, dan kolom wajib.'],
  OPERATION_UNAVAILABLE:['Connect and enable this integration first.','Hubungkan dan aktifkan integrasi ini terlebih dahulu.'],
  NOT_FOUND:['The requested item was not found.','Item yang diminta tidak ditemukan.'],
  EXECUTION_FAILED:['The smoke task did not return the expected answer.','Tugas uji tidak mengembalikan jawaban yang diharapkan.'],
  EXECUTION_AUTH_FAILED:['The Engine\'s sign-in was rejected or has expired. Sign in again with its command-line tool on the server, then use Test Engine login again.','Login Engine ditolak atau kedaluwarsa. Masuk ulang dengan alat baris perintahnya di server, lalu pakai Uji login Engine lagi.'],
  EXECUTION_TIMEOUT:['The smoke task did not finish in time.','Tugas uji tidak selesai tepat waktu.'],
  EXECUTION_UNSUPPORTED:['The login of this Engine cannot be tested in this release.','Login Engine ini belum dapat diuji di rilis ini.'],
  EXECUTION_CHECK_UNAVAILABLE:['Connect and sign in first; this Engine must be enabled and verified.','Hubungkan dan masuk dahulu; Engine ini harus aktif dan terverifikasi.'],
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
/** Live retry text from whole seconds remaining: a countdown, then "Ready to retry". */
export function retryText(seconds:number,en:boolean){
  if(seconds>0)return en?`Retry available in ${seconds}s.`:`Coba lagi dalam ${seconds} dtk.`;
  return en?'Ready to retry.':'Siap dicoba lagi.';
}
export const tierOrder=['installed','authentication','connectivity','capability','execution_ready'] as const;
export function tierSummary(details:object|undefined){
  const d=(details??{}) as Record<string,unknown>;
  return tierOrder.filter(t=>t in d).map(t=>`${t.replace('_',' ')}: ${String(d[t])}`).join(' · ');
}
export function instanceLine(i:Integration,en:boolean){
  return [stateLabel(i,en),i.observed_version,i.has_secret?(en?'credential stored (write-only)':'kredensial tersimpan (hanya tulis)'):''].filter(Boolean).join(' · ');
}
/** Honest security state: an owner-approved unauthenticated endpoint is never shown as authenticated. */
export function securityState(i:Integration,en:boolean):{key:string;text:string}{
  const cfg=(i.config??{}) as Record<string,unknown>;
  const auth=(i.details as Record<string,unknown>|undefined)?.authentication;
  if(cfg.allow_unauthenticated===true&&!i.has_secret)return {key:'unauthenticated',text:en?'Unauthenticated (owner-approved, private endpoint only)':'Tanpa autentikasi (disetujui owner, hanya endpoint privat)'};
  if(auth==='verified')return {key:'authenticated',text:en?'Authentication verified':'Autentikasi terverifikasi'};
  if(auth==='rejected')return {key:'rejected',text:en?'Credential rejected':'Kredensial ditolak'};
  return {key:'',text:''};
}
export function deliveryLine(i:Integration,en:boolean){
  const d=(i.details as Record<string,unknown>|undefined)?.last_delivery as {ok?:boolean;at?:number;error?:string|null}|undefined;
  if(!d)return '';
  const when=d.at?new Date(d.at).toLocaleString(en?'en-US':'id-ID'):'';
  return d.ok?(en?`Test notification delivered ${when}`:`Notifikasi uji terkirim ${when}`):(en?`Test notification failed: ${probeError(d.error,true)}`:`Notifikasi uji gagal: ${probeError(d.error,false)}`);
}
/** Inference result recorded by the owner-confirmed request (never the prompt, answer or key). */
export function inferenceLine(i:Integration,en:boolean){
  const d=(i.details as Record<string,unknown>|undefined)?.inference as {verified?:boolean;model?:string;streamed?:boolean;input_tokens?:number|null;output_tokens?:number|null;latency_ms?:number}|undefined;
  if(!d?.verified)return '';
  const tok=d.input_tokens!=null||d.output_tokens!=null?` · ${d.input_tokens??'?'}→${d.output_tokens??'?'} ${en?'tokens':'token'}`:'';
  return `${en?'Inference verified':'Inferensi terverifikasi'} · ${d.model??''}${d.streamed?' · stream':''}${tok} · ${d.latency_ms??0} ms`;
}
/** Implementation and connection are different facts: a kind can be fully built yet not configured. */
export function implementationLine(i:{status:string}|undefined,en:boolean){
  const conn=!i?(en?'Not configured':'Belum dikonfigurasi'):i.status==='connected'?(en?'Connected':'Terhubung'):i.status==='detected'?(en?'Detected':'Terdeteksi'):i.status==='unavailable'?(en?'Unavailable':'Tidak tersedia'):i.status==='disabled'?(en?'Configured, disabled':'Terkonfigurasi, nonaktif'):(en?'Not verified':'Belum diverifikasi');
  return `${en?'Implementation: available':'Implementasi: tersedia'} · ${en?'Connection':'Koneksi'}: ${conn}`;
}
export function attributionLine(i:Integration,en:boolean){
  const a=(i.details as Record<string,unknown>|undefined)?.attribution as {state?:string;opted_in?:boolean}|undefined;
  if(!a)return '';
  const choice=a.opted_in?(en?'Co-author attribution: opted in':'Atribusi co-author: dipilih'):(en?'Co-author attribution: off':'Atribusi co-author: nonaktif');
  return `${choice} · ${a.state==='pending'?(en?'official identity pending maintainer verification':'identitas resmi menunggu verifikasi maintainer'):a.state??''}`;
}

/** Endpoint shown in Inspect (configuration only, never a credential; vault paths are already reduced to a name). */
export function endpointOf(i:Pick<Integration,'config'>):string{
  const c=(i.config??{}) as Record<string,unknown>;
  const v=c.base_url??c.url??c.vault_name??c.repository??c.chat_id??c.host;
  return typeof v==='string'?v:'';
}
export function authMethod(i:Pick<Integration,'kind'|'config'|'has_secret'>,en:boolean):string{
  const c=(i.config??{}) as Record<string,unknown>;
  if(['codex','claude_code','open_code'].includes(i.kind))return en?"The Engine's own sign-in":'Login bawaan Engine';
  if(i.kind==='obsidian')return en?'None (filesystem)':'Tidak ada (filesystem)';
  if(i.kind==='github'&&c.mode==='supervised')return en?'GitHub CLI session on the server':'Sesi GitHub CLI di server';
  if(i.has_secret)return en?'Stored credential':'Kredensial tersimpan';
  if(c.allow_unauthenticated===true)return en?'None (owner-approved private endpoint)':'Tidak ada (endpoint privat disetujui owner)';
  return en?'None':'Tidak ada';
}
const WORDS:Readonly<Record<string,readonly [string,string]>>={verified:['Verified','Terverifikasi'],rejected:['Rejected','Ditolak'],unverified:['Not verified','Belum diverifikasi'],unknown:['Not verified','Belum diverifikasi'],none:['No credential','Tanpa kredensial'],not_applicable:['Not applicable','Tidak berlaku'],failed:['Failed','Gagal'],true:['Yes','Ya'],false:['No','Tidak'],discovery_only:['Model discovery','Penemuan model'],manual_models:['Manual models','Model manual'],full:['Full','Penuh']};
/** Verification tiers as readable rows (Inspect only); no raw booleans. */
export function tierRows(i:Pick<Integration,'details'>,en:boolean,skip:readonly string[]=[]):Array<[string,string]>{
  const d=(i.details??{}) as Record<string,unknown>;
  const label:Record<string,readonly [string,string]>={installed:['Installed','Terpasang'],authentication:['Authentication','Autentikasi'],connectivity:['Connectivity','Konektivitas'],capability:['Capability','Kapabilitas'],execution_ready:['Engine login tested','Login Engine teruji']};
  return tierOrder.filter(t=>t in d&&!skip.includes(t)).map(t=>[label[t]![en?0:1],(WORDS[String(d[t])]??[String(d[t]),String(d[t])])[en?0:1]] as [string,string]);
}

/** Honest explanation for an Engine that exists but whose login cannot be checked without running a real task. */
export function engineNote(i:Pick<Integration,'kind'|'status'|'details'>,en:boolean):string{
  const d=(i.details??{}) as Record<string,unknown>;
  if(i.kind==='open_code'&&i.status==='detected'&&d.authentication==='unverified'&&d.execution_ready!==true)
    return en?'OpenCode is installed (Detected). Its login cannot be checked without running a real task, because it has no non-billable status command (stored credentials or a model list do not prove a working login). Use Test Engine login (asks for confirmation; may use your quota) to confirm it.'
      :'OpenCode terpasang (Terdeteksi). Loginnya tidak dapat diperiksa tanpa menjalankan tugas nyata karena tidak ada perintah status yang tidak berbayar (kredensial tersimpan atau daftar model tidak membuktikan login berfungsi). Gunakan Uji login Engine (meminta konfirmasi; dapat memakai kuota Anda) untuk memastikannya.';
  return '';
}

/** Product name of an integration kind (instances may carry their own name). */
export const kindTitle=(kind:string)=>catalog.find(c=>c[0]===kind)?.[2]??kind;

/** Display mark for an integration kind: the verified official logo when one exists, otherwise the generic glyph. */
export function integrationMark(kind:string):{logo?:{file:string;kind:'color'|'mono'|'discord'|'themed'};glyph:string}{
  const row=catalog.find(c=>c[0]===kind);
  return {logo:brandLogos[kind],glyph:row?row[3]:'plug'};
}

/** Brain type shown beside an instance name (never the raw kind). */
export const brainTitle=(kind:string,en=true)=>kind==='anthropic'?'Anthropic-compatible':kind==='openai'?'OpenAI-compatible':kind==='custom-model'?(en?'Custom Brain':'Brain Kustom'):kindTitle(kind);
/** Engine/Brain display name: the instance name and the product title, never repeated when they are the same. */
export function instanceLabel(i:{name:string;kind:string},title:string):string{
  const n=(i.name||'').trim();
  return !n||n.toLowerCase()===title.toLowerCase()?title:`${n} — ${title}`;
}
