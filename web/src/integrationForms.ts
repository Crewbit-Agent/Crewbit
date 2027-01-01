import type {Integration,IntegrationConfig} from './lib/api/auth';

// Integration-specific configuration forms. Each kind lists only the fields its protocol really needs; the
// dialog renders them, the same schema validates them before submit, and the server validates again.
type L=readonly [string,string];
export type FieldDef={
  key:string;
  type:'text'|'url'|'password'|'select'|'checkbox'|'textarea';
  target:'name'|'config'|'secret';
  label:L;
  hint?:L;
  example?:string;
  options?:ReadonlyArray<readonly [string,L]>;
  required?:boolean;
  rows?:number;
  /** Shown only while another field has one of these values (e.g. GitHub mode). */
  when?:{key:string;in:readonly string[]};
  /** Checkbox that stays disabled (and cleared) until another checkbox is ticked. */
  enabledBy?:string;
};
export type FormDef={intro?:L;fields:readonly FieldDef[]};

const LOCALHOST:L=['"localhost" and 127.0.0.1 mean the machine running the Crewbit server, not your browser or personal computer.','"localhost" dan 127.0.0.1 berarti mesin yang menjalankan server Crewbit, bukan browser atau komputer pribadi Anda.'];
const name=(required=true):FieldDef=>({key:'name',type:'text',target:'name',label:['Configuration name','Nama konfigurasi'],required});
const allowLocal:FieldDef={key:'allow_local',type:'checkbox',target:'config',label:['Allow a local or private-network endpoint (self-hosted gateway)','Izinkan endpoint lokal atau jaringan privat (gateway self-hosted)'],hint:LOCALHOST};
const noAuth:FieldDef={key:'allow_unauthenticated',type:'checkbox',target:'config',enabledBy:'allow_local',label:['This private endpoint is intentionally unauthenticated','Endpoint privat ini sengaja tanpa autentikasi'],hint:['Needs the local/private option above. Only for a service you run on a private network: it is shown as unauthenticated, no credential is stored, and public addresses are refused.','Membutuhkan opsi lokal/privat di atas. Hanya untuk layanan yang Anda jalankan di jaringan privat: ditampilkan sebagai tanpa autentikasi, tidak ada kredensial disimpan, dan alamat publik ditolak.']};
const secret=(label:L,hint?:L):FieldDef=>({key:'secret',type:'password',target:'secret',label,hint,required:true});
const url=(key:string,label:L,example:string,hint?:L):FieldDef=>({key,type:'url',target:'config',label,example,hint,required:true});
const models=(required:boolean):FieldDef=>({key:'models',type:'textarea',target:'config',rows:3,required,label:required?['Models (one per line)','Model (satu per baris)']:['Manual models (optional, one per line)','Model manual (opsional, satu per baris)'],hint:required?['This provider has no model list endpoint; name the models you use.','Provider ini tidak punya daftar model; sebutkan model yang dipakai.']:['Used when the endpoint cannot list models.','Dipakai bila endpoint tidak dapat menampilkan daftar model.']});
const defaultModel:FieldDef={key:'default_model',type:'text',target:'config',label:['Default model (optional)','Model default (opsional)'],example:'model-name',hint:['Used by "Verify inference" when no other model is chosen. Otherwise the first discovered or manual model is used.','Dipakai "Verifikasi inferensi" bila tidak ada model lain. Jika kosong, model pertama yang ditemukan atau manual dipakai.']};
const crewAlerts:FieldDef={key:'notify_crew_alerts',type:'checkbox',target:'config',label:['Send Crew alerts through this channel','Kirim peringatan Crew lewat kanal ini'],hint:['Off by default. When on, Crew warnings that need you (failed or blocked work, recovery, budget, authorization, recruitment approval) are delivered here once, with up to 3 attempts.','Nonaktif secara default. Bila aktif, peringatan Crew yang perlu perhatian Anda (pekerjaan gagal atau terblokir, pemulihan, anggaran, otorisasi, persetujuan rekrutmen) dikirim ke sini satu kali, dengan maksimal 3 percobaan.']};
const alerts:FieldDef={key:'notify_alerts',type:'checkbox',target:'config',label:['Send Crewbit alerts through this channel','Kirim peringatan Crewbit lewat kanal ini'],hint:['Off by default. When on, short alerts (an integration became unavailable or recovered) are delivered here with up to 3 attempts. Nothing is sent otherwise.','Nonaktif secara default. Bila aktif, peringatan singkat (integrasi menjadi tidak tersedia atau pulih) dikirim ke sini dengan maksimal 3 percobaan. Selain itu tidak ada yang dikirim.']};
const cli:FormDef={intro:['This Engine is the command-line tool already installed on this server and uses the login you already completed with it. No API key is stored here. That login is only used by “Test Engine login”; Crew runs use the Brain and Model you select on the Crew Member (supported for OpenCode and Codex). Saving does not run anything; Connect checks installation and sign-in only.','Engine ini adalah alat baris perintah yang sudah terpasang di server ini dan login yang sudah Anda lakukan. Tidak ada kunci API yang disimpan di sini. Login itu hanya dipakai “Uji login Engine”; saat Crew bekerja, yang dipakai adalah Brain dan Model yang Anda pilih pada Crew Member (didukung untuk OpenCode dan Codex). Menyimpan tidak menjalankan apa pun; Hubungkan hanya memeriksa pemasangan dan status login.'],fields:[]};

export const forms:Readonly<Record<string,FormDef>>={
  hermes:{intro:['Hermes Agent is optional. Connect its API server (enable it with API_SERVER_ENABLED, default http://127.0.0.1:8642). The key is the server\'s API_SERVER_KEY. Hermes is an Engine (agent harness), not just an inference endpoint.','Hermes Agent bersifat opsional. Hubungkan API server-nya (aktifkan dengan API_SERVER_ENABLED, default http://127.0.0.1:8642). Kuncinya adalah API_SERVER_KEY milik server. Hermes adalah Engine (harness agen), bukan sekadar endpoint inferensi.'],fields:[
    url('url',['Hermes API server URL','URL API server Hermes'],'http://127.0.0.1:8642',['Server root without /v1 (the adapter adds /v1/... itself).','Root server tanpa /v1 (adapter menambahkan /v1/... sendiri).']),
    allowLocal,secret(['API server key','Kunci API server']),noAuth]},
  open_code:cli,codex:cli,claude_code:cli,
  adapter:{intro:['Remote Engine that implements the Crewbit HTTP Agent Adapter contract (GET /crewbit/v1/capabilities). Only the capabilities it reports are used.','Engine jarak jauh yang mengimplementasikan kontrak Crewbit HTTP Agent Adapter (GET /crewbit/v1/capabilities). Hanya kapabilitas yang dilaporkannya yang dipakai.'],fields:[
    name(),url('url',['Adapter URL','URL adapter'],'https://agents.example.com'),allowLocal,secret(['Access token','Token akses']),noAuth]},
  mcp:{intro:['MCP gives Crew Members extra Tools. Connecting lists the server\'s tools and never calls one. Only tools you allow-list below can be called, one at a time, after you confirm.','MCP memberi Crew Member Tools tambahan. Menghubungkan hanya menampilkan tool server dan tidak pernah memanggilnya. Hanya tool dalam daftar izin di bawah yang dapat dipanggil, satu per satu, setelah Anda konfirmasi.'],fields:[
    name(),url('url',['MCP endpoint URL','URL endpoint MCP'],'https://mcp.example.com/mcp'),allowLocal,secret(['Bearer token','Token bearer']),{key:'allowed_tools',type:'textarea',target:'config',rows:3,label:['Allowed tools (one per line, optional)','Tool yang diizinkan (satu per baris, opsional)'],hint:['Default deny: a tool that is not listed here can never be called from Crewbit.','Default tolak: tool yang tidak tercantum di sini tidak pernah dapat dipanggil dari Crewbit.']},noAuth]},
  anthropic:{intro:['A Brain: any endpoint that implements the Anthropic Messages API format (a gateway or router works). Connecting lists models; "Verify inference" sends one tiny billable request after you confirm.','Brain: endpoint apa pun yang mengimplementasikan format Anthropic Messages API (gateway atau router bisa dipakai). Menghubungkan menampilkan model; "Verifikasi inferensi" mengirim satu permintaan kecil berbayar setelah Anda konfirmasi.'],fields:[
    name(),url('base_url',['Base URL','Base URL'],'https://llm.example.com',['Server root or ending in /v1 — both work. Crewbit appends /v1/models and /v1/messages and never doubles /v1. Models and Default model are optional.','Root server atau berakhiran /v1 — keduanya bisa. Crewbit menambahkan /v1/models dan /v1/messages dan tidak pernah menggandakan /v1. Model dan Model default bersifat opsional.']),allowLocal,secret(['API key (sent as x-api-key)','Kunci API (dikirim sebagai x-api-key)']),models(false),defaultModel,noAuth]},
  openai:{intro:['A Brain: any endpoint that implements the OpenAI API format (for example a self-hosted gateway or router). Connecting lists models; "Verify inference" sends one tiny billable request after you confirm.','Brain: endpoint apa pun yang mengimplementasikan format API OpenAI (misalnya gateway atau router self-hosted). Menghubungkan menampilkan model; "Verifikasi inferensi" mengirim satu permintaan kecil berbayar setelah Anda konfirmasi.'],fields:[
    name(),url('base_url',['Base URL','Base URL'],'https://llm.example.com/v1',['Include the version path your endpoint uses (usually /v1).','Sertakan path versi yang dipakai endpoint (biasanya /v1).']),allowLocal,secret(['API key (sent as a Bearer token)','Kunci API (dikirim sebagai token Bearer)']),models(false),defaultModel,noAuth]},
  'custom-model':{intro:['A Brain configured manually (provider and model) for endpoints that cannot list their models.','Brain yang dikonfigurasi manual (provider dan model) untuk endpoint yang tidak dapat menampilkan daftar model.'],fields:[
    name(),{key:'protocol',type:'select',target:'config',required:true,label:['API protocol','Protokol API'],options:[['openai',['OpenAI','OpenAI']],['anthropic',['Anthropic','Anthropic']]]},
    url('base_url',['Base URL','Base URL'],'https://llm.example.com/v1'),allowLocal,secret(['API key','Kunci API']),models(true),defaultModel,noAuth]},
  telegram:{intro:['Create a bot with @BotFather, copy its token here and enter the chat the bot may write to. Connecting verifies the token and the chat; it sends no message. "Send test notification" sends one fixed message after you confirm.','Buat bot lewat @BotFather, salin tokennya ke sini, dan isi chat tujuan bot. Menghubungkan hanya memverifikasi token dan chat; tidak ada pesan terkirim. "Kirim notifikasi uji" mengirim satu pesan tetap setelah Anda konfirmasi.'],fields:[
    name(),secret(['Bot token','Token bot']),{key:'chat_id',type:'text',target:'config',required:true,label:['Chat ID','ID chat'],example:'-1001234567890',hint:['Numeric chat id or @channelusername the bot can post to.','ID chat numerik atau @namakanal tempat bot dapat mengirim.']},
    {key:'api_base',type:'url',target:'config',label:['Bot API address (optional)','Alamat Bot API (opsional)'],example:'https://api.telegram.org',hint:['Leave empty for Telegram. Set only for a self-hosted Bot API server.','Kosongkan untuk Telegram. Isi hanya untuk server Bot API self-hosted.']},allowLocal,alerts,crewAlerts]},
  discord:{intro:['Paste a channel webhook URL (Channel settings → Integrations → Webhooks). The URL is the credential and is stored encrypted. Connecting only reads the webhook; "Send test notification" posts one fixed message after you confirm.','Tempel URL webhook kanal (Pengaturan kanal → Integrasi → Webhook). URL ini adalah kredensial dan disimpan terenkripsi. Menghubungkan hanya membaca webhook; "Kirim notifikasi uji" mengirim satu pesan tetap setelah Anda konfirmasi.'],fields:[
    name(),secret(['Webhook URL','URL webhook'],['https://discord.com/api/webhooks/<id>/<token>','https://discord.com/api/webhooks/<id>/<token>']),allowLocal,alerts,crewAlerts]},
  email:{intro:['Outgoing mail through your SMTP server. Certificates and host names are always verified; the password is only sent after the connection is encrypted. Connecting signs in without sending mail.','Surel keluar lewat server SMTP Anda. Sertifikat dan nama host selalu diverifikasi; kata sandi hanya dikirim setelah koneksi terenkripsi. Menghubungkan hanya masuk tanpa mengirim surel.'],fields:[
    name(),{key:'host',type:'text',target:'config',required:true,label:['SMTP host','Host SMTP'],example:'smtp.example.com'},
    {key:'port',type:'text',target:'config',required:true,label:['Port','Port'],example:'587',hint:['587 with STARTTLS, 465 with implicit TLS.','587 dengan STARTTLS, 465 dengan TLS implisit.']},
    {key:'security',type:'select',target:'config',required:true,label:['Encryption','Enkripsi'],options:[['starttls',['STARTTLS (upgrade after connecting)','STARTTLS (ditingkatkan setelah terhubung)']],['tls',['TLS (implicit)','TLS (implisit)']],['none',['None (private network only)','Tanpa (hanya jaringan privat)']]],hint:['"None" is only accepted for a local or private server you approved below.','"Tanpa" hanya diterima untuk server lokal atau privat yang Anda izinkan di bawah.']},
    {key:'username',type:'text',target:'config',required:true,label:['Username','Nama pengguna']},secret(['Password','Kata sandi']),
    {key:'from',type:'text',target:'config',required:true,label:['Sender address','Alamat pengirim'],example:'crewbit@example.com'},
    {key:'to',type:'text',target:'config',required:true,label:['Recipient address','Alamat penerima'],example:'owner@example.com'},allowLocal,alerts,crewAlerts]},
  github:{intro:['Supervised uses the GitHub CLI session already signed in on this server; no token is stored. A scoped token or your own GitHub App is verified over HTTPS with certificate checks. The co-author option only records your choice: Crewbit never claims an official identity until a maintainer-verified manifest exists.','Terawasi memakai sesi GitHub CLI yang sudah masuk di server ini; tidak ada token disimpan. Token terbatas atau GitHub App milik Anda diverifikasi lewat HTTPS dengan pemeriksaan sertifikat. Opsi co-author hanya mencatat pilihan Anda: Crewbit tidak pernah mengklaim identitas resmi sebelum manifes terverifikasi maintainer tersedia.'],fields:[
    {key:'mode',type:'select',target:'config',required:true,label:['Connection mode','Mode koneksi'],options:[['supervised',['Supervised GitHub CLI session','Sesi GitHub CLI terawasi']],['scoped_token',['Scoped access token','Token akses terbatas']],['own_app',['My own GitHub App','GitHub App milik saya']]]},
    {key:'token',type:'password',target:'secret',required:true,label:['Access token (fine-grained, repository scoped)','Token akses (fine-grained, terbatas repositori)'],hint:['Minimum: Contents and Pull requests read/write on the one repository. Never a classic all-repo token.','Minimum: Contents dan Pull requests baca/tulis pada satu repositori. Bukan token klasik semua repo.'],when:{key:'mode',in:['scoped_token']}},
    {key:'app_id',type:'text',target:'config',required:true,label:['App ID','App ID'],when:{key:'mode',in:['own_app']}},
    {key:'installation_id',type:'text',target:'config',required:true,label:['Installation ID','Installation ID'],when:{key:'mode',in:['own_app']}},
    {key:'private_key',type:'textarea',target:'secret',rows:5,required:true,label:['App private key (PEM)','Kunci privat App (PEM)'],hint:['Paste the whole PEM file. It is stored encrypted and never shown again.','Tempel seluruh berkas PEM. Disimpan terenkripsi dan tidak pernah ditampilkan lagi.'],when:{key:'mode',in:['own_app']}},
    {key:'repository',type:'text',target:'config',label:['Repository (optional)','Repositori (opsional)'],example:'owner/name',hint:['Needed for repository actions (issues, branches, pull requests, commits). When set, push permission on this repository is verified.','Diperlukan untuk aksi repositori (issue, branch, pull request, commit). Bila diisi, izin push pada repositori ini diverifikasi.']},
    {key:'api_base',type:'url',target:'config',label:['API address (optional)','Alamat API (opsional)'],example:'https://api.github.com',hint:['Leave empty for github.com; set for GitHub Enterprise.','Kosongkan untuk github.com; isi untuk GitHub Enterprise.'],when:{key:'mode',in:['scoped_token','own_app']}},
    {...allowLocal,when:{key:'mode',in:['scoped_token','own_app']}},
    {key:'coauthor_opt_in',type:'checkbox',target:'config',label:['Allow Crewbit co-author attribution for this repository','Izinkan atribusi co-author Crewbit untuk repositori ini'],hint:['Off by default. The trailer stays pending until the official identity is verified.','Nonaktif secara default. Trailer tetap tertunda sampai identitas resmi terverifikasi.']}]},
  obsidian:{intro:['Optional. Pick a vault folder that exists on this server. Read only is the default; Crewbit never writes to a read-only vault. No credential is involved.','Opsional. Pilih folder vault yang ada di server ini. Hanya-baca adalah default; Crewbit tidak pernah menulis ke vault hanya-baca. Tidak ada kredensial.'],fields:[
    {key:'path',type:'text',target:'config',required:true,label:['Vault folder on the server','Folder vault di server'],example:'/home/user/Notes',hint:['Absolute path on the Crewbit server, not on your own computer.','Path absolut di server Crewbit, bukan di komputer Anda.']},
    {key:'access',type:'select',target:'config',required:true,label:['Access','Akses'],options:[['read_only',['Read only','Hanya baca']],['read_write',['Read and write','Baca dan tulis']]]}]},
  webhooks:{intro:['Outbound events are posted to this receiver. Testing sends exactly one clearly labelled crewbit.test event.','Peristiwa keluar dikirim ke penerima ini. Pengujian mengirim tepat satu peristiwa crewbit.test yang berlabel jelas.'],fields:[
    name(),url('url',['Receiver URL','URL penerima'],'https://hooks.example.com/crewbit'),allowLocal,secret(['Bearer token','Token bearer']),alerts,crewAlerts]}
};

export type Values=Record<string,string|boolean>;
/** A field is shown only when its `when` condition holds. */
export const visible=(f:FieldDef,v:Values)=>!f.when||f.when.in.includes(String(v[f.when.key]??''));
export function initialValues(kind:string,existing?:Integration):Values{
  const cfg=(existing?.config??{}) as Record<string,unknown>;
  const v:Values={};
  for(const f of forms[kind]?.fields??[]){
    if(f.target==='secret')v[f.key]='';
    else if(f.target==='name')v[f.key]=existing?.name??'';
    else if(f.type==='checkbox')v[f.key]=cfg[f.key]===true;
    else if(f.key==='models'||f.key==='allowed_tools')v[f.key]=Array.isArray(cfg[f.key])?(cfg[f.key] as string[]).join('\n'):'';
    else if(f.type==='select')v[f.key]=String(cfg[f.key]??f.options?.[0]?.[0]??'');
    else v[f.key]=f.key==='path'?'':cfg[f.key]==null?'':String(cfg[f.key]);
  }
  return v;
}
const messages={
  required:['This field is required.','Kolom ini wajib diisi.'],
  url:['Enter a full http:// or https:// address without a username, query or fragment.','Masukkan alamat http:// atau https:// lengkap tanpa nama pengguna, query, atau fragment.'],
  v1:['Use the server root without /v1.','Gunakan root server tanpa /v1.'],
  path:['Enter an absolute path without "..".','Masukkan path absolut tanpa "..".'],
  models:['At most 50 models of up to 120 characters.','Maksimal 50 model dengan panjang hingga 120 karakter.'],
  tools:['At most 50 tool names (letters, digits, _ - . /).','Maksimal 50 nama tool (huruf, angka, _ - . /).'],
  digits:['Digits only.','Hanya angka.'],
  port:['Enter a port from 1 to 65535.','Masukkan port 1 sampai 65535.'],
  repo:['Use owner/name.','Gunakan pemilik/nama.'],
  mailbox:['Enter a valid e-mail address.','Masukkan alamat surel yang valid.'],
  host:['Enter a host name or IP address only.','Masukkan hanya nama host atau alamat IP.'],
  unauth:['Tick the local/private option first: unauthenticated access is only allowed for a private endpoint.','Centang opsi lokal/privat dahulu: akses tanpa autentikasi hanya diizinkan untuk endpoint privat.'],
  unauthSecret:['A credential is stored or entered, so this endpoint cannot be marked unauthenticated. Untick this option, or remove the credential.','Kredensial tersimpan atau diisi, jadi endpoint ini tidak dapat ditandai tanpa autentikasi. Hilangkan centang ini, atau hapus kredensial.'],
  key:['Paste the complete PEM private key.','Tempel kunci privat PEM lengkap.'],
  webhook:['Enter the full webhook URL from Discord.','Masukkan URL webhook lengkap dari Discord.']
} as const;
/** Whether the visible form needs a credential: it has a visible secret field and is not an approved unauthenticated endpoint. */
export const secretRequired=(kind:string,v:Values)=>(forms[kind]?.fields??[]).some(f=>f.target==='secret'&&visible(f,v))&&v.allow_unauthenticated!==true;
/** Frontend validation; the server stays authoritative. `hasSecret` = a credential is already stored (editing). */
export function validate(kind:string,v:Values,en:boolean,hasSecret:boolean):Record<string,string>{
  const err:Record<string,string>={};
  const i=en?0:1;
  for(const f of forms[kind]?.fields??[]){
    if(!visible(f,v))continue;
    const raw=v[f.key];
    const text=typeof raw==='string'?raw.trim():'';
    if(f.target==='secret'){
      if(secretRequired(kind,v)&&!hasSecret&&!text)err[f.key]=messages.required[i];
      else if(raw&&!text)err[f.key]=messages.required[i];
      else if(text&&f.key==='private_key'&&!/-----BEGIN [A-Z ]*PRIVATE KEY-----/.test(text))err[f.key]=messages.key[i];
      else if(text&&kind==='discord'&&!/^https?:\/\/[^\s/?#@]+\/api\/webhooks\/\d+\/[\w-]+$/.test(text))err[f.key]=messages.webhook[i];
      continue;
    }
    if(f.type==='checkbox'){
      if(f.key==='allow_unauthenticated'&&raw===true&&v.allow_local!==true)err[f.key]=messages.unauth[i];
      else if(f.key==='allow_unauthenticated'&&raw===true&&(hasSecret||(forms[kind]?.fields??[]).some(s=>s.target==='secret'&&typeof v[s.key]==='string'&&(v[s.key] as string).trim())))err[f.key]=messages.unauthSecret[i];
      continue;
    }
    if(f.required&&!text){err[f.key]=messages.required[i];continue;}
    if(f.type==='url'&&text){
      const ok=/^https?:\/\/[^\s/?#@]+(\/[^\s?#]*)?$/.test(text);
      if(!ok)err[f.key]=messages.url[i];
      else if(kind==='hermes'&&/\/v1\/?$/.test(text))err[f.key]=messages.v1[i];
    }
    if(f.key==='path'&&text&&(!text.startsWith('/')||text.split('/').includes('..')))err[f.key]=messages.path[i];
    if(f.key==='allowed_tools'&&text){
      const list=text.split(/[\n,]/).map(m=>m.trim()).filter(Boolean);
      if(list.length>50||list.some(m=>!/^[\w./-]{1,80}$/.test(m)))err[f.key]=messages.tools[i];
    }
    if(f.key==='models'&&text){
      const list=text.split(/[\n,]/).map(m=>m.trim()).filter(Boolean);
      if(list.length>50||list.some(m=>m.length>120))err[f.key]=messages.models[i];
    }
    if((f.key==='app_id'||f.key==='installation_id')&&text&&!/^\d{1,20}$/.test(text))err[f.key]=messages.digits[i];
    if(f.key==='port'&&text&&(!/^\d{1,5}$/.test(text)||Number(text)<1||Number(text)>65535))err[f.key]=messages.port[i];
    if(f.key==='repository'&&text&&!/^[\w.-]{1,100}\/[\w.-]{1,100}$/.test(text))err[f.key]=messages.repo[i];
    if((f.key==='from'||f.key==='to')&&text&&!/^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/.test(text))err[f.key]=messages.mailbox[i];
    if(f.key==='host'&&text&&!/^[A-Za-z0-9.:-]{1,253}$/.test(text))err[f.key]=messages.host[i];
  }
  return err;
}
export function payload(kind:string,v:Values):{name?:string;config:IntegrationConfig;secret?:string}{
  const config:IntegrationConfig={};
  let name:string|undefined,secretValue:string|undefined;
  for(const f of forms[kind]?.fields??[]){
    if(!visible(f,v))continue;
    const raw=v[f.key];
    if(f.target==='name')name=String(raw).trim()||undefined;
    else if(f.target==='secret')secretValue=String(raw).trim()||undefined;
    else if(f.type==='checkbox')config[f.key]=raw===true&&(!f.enabledBy||v[f.enabledBy]===true);
    else if(f.key==='models'||f.key==='allowed_tools'){const list=String(raw).split(/[\n,]/).map(m=>m.trim()).filter(Boolean);if(f.key==='models'||list.length)config[f.key]=list;}
    else if(f.key==='port')config.port=Number(String(raw).trim());
    else{
      const text=String(raw).trim();
      // Optional empty fields are omitted so the server applies its documented default.
      if(text||f.required)config[f.key]=text;
    }
  }
  return {name,config,secret:secretValue};
}
