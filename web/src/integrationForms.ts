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
};
export type FormDef={intro?:L;fields:readonly FieldDef[]};

const LOCALHOST:L=['"localhost" and 127.0.0.1 mean the machine running the Crewbit server, not your browser or personal computer.','"localhost" dan 127.0.0.1 berarti mesin yang menjalankan server Crewbit, bukan browser atau komputer pribadi Anda.'];
const name=(required=true):FieldDef=>({key:'name',type:'text',target:'name',label:['Configuration name','Nama konfigurasi'],required});
const allowLocal:FieldDef={key:'allow_local',type:'checkbox',target:'config',label:['Allow a local or private-network endpoint (self-hosted gateway)','Izinkan endpoint lokal atau jaringan privat (gateway self-hosted)'],hint:LOCALHOST};
const noAuth:FieldDef={key:'allow_unauthenticated',type:'checkbox',target:'config',label:['This endpoint is intentionally unauthenticated','Endpoint ini sengaja tanpa autentikasi'],hint:['Only for a trusted local service. It is shown as unauthenticated and no credential is stored.','Hanya untuk layanan lokal tepercaya. Ditampilkan sebagai tanpa autentikasi dan tidak ada kredensial yang disimpan.']};
const secret=(label:L,hint?:L):FieldDef=>({key:'secret',type:'password',target:'secret',label,hint,required:true});
const url=(key:string,label:L,example:string,hint?:L):FieldDef=>({key,type:'url',target:'config',label,example,hint,required:true});
const models=(required:boolean):FieldDef=>({key:'models',type:'textarea',target:'config',rows:3,required,label:required?['Models (one per line)','Model (satu per baris)']:['Manual models (optional, one per line)','Model manual (opsional, satu per baris)'],hint:required?['This provider has no model list endpoint; name the models you use.','Provider ini tidak punya daftar model; sebutkan model yang dipakai.']:['Used when the endpoint cannot list models.','Dipakai bila endpoint tidak dapat menampilkan daftar model.']});
const cli:FormDef={intro:['Crewbit runs the command-line tool already installed on this server and uses the login you already completed with it. No API key is stored. Saving does not run anything; Connect checks installation and sign-in only.','Crewbit memakai alat baris perintah yang sudah terpasang di server ini dan login yang sudah Anda lakukan. Tidak ada kunci API yang disimpan. Menyimpan tidak menjalankan apa pun; Hubungkan hanya memeriksa pemasangan dan status login.'],fields:[]};

export const forms:Readonly<Record<string,FormDef>>={
  hermes:{intro:['Hermes Agent is optional. Connect its API server (enable it with API_SERVER_ENABLED, default http://127.0.0.1:8642). The key is the server\'s API_SERVER_KEY. This is an agent runtime API, not just an inference endpoint.','Hermes Agent bersifat opsional. Hubungkan API server-nya (aktifkan dengan API_SERVER_ENABLED, default http://127.0.0.1:8642). Kuncinya adalah API_SERVER_KEY milik server. Ini API runtime agen, bukan sekadar endpoint inferensi.'],fields:[
    url('url',['Hermes API server URL','URL API server Hermes'],'http://127.0.0.1:8642',['Server root without /v1 (the adapter adds /v1/... itself).','Root server tanpa /v1 (adapter menambahkan /v1/... sendiri).']),
    allowLocal,secret(['API server key','Kunci API server']),noAuth]},
  open_code:cli,codex:cli,claude_code:cli,
  adapter:{intro:['Remote runtime that implements the Crewbit HTTP Agent Adapter contract (GET /crewbit/v1/capabilities). Only the capabilities it reports are used.','Runtime jarak jauh yang mengimplementasikan kontrak Crewbit HTTP Agent Adapter (GET /crewbit/v1/capabilities). Hanya kapabilitas yang dilaporkannya yang dipakai.'],fields:[
    name(),url('url',['Adapter URL','URL adapter'],'https://agents.example.com'),allowLocal,secret(['Access token','Token akses']),noAuth]},
  mcp:{intro:['MCP is a tool and capability protocol. Connecting lists the server\'s tools; it does not make the server an agent runtime and never calls a tool.','MCP adalah protokol tool dan kapabilitas. Menghubungkan hanya menampilkan tool server; ini tidak menjadikannya runtime agen dan tidak pernah memanggil tool.'],fields:[
    name(),url('url',['MCP endpoint URL','URL endpoint MCP'],'https://mcp.example.com/mcp'),allowLocal,secret(['Bearer token','Token bearer']),noAuth]},
  anthropic:{intro:['Any endpoint that implements the Anthropic Messages API format (a gateway or router works). Connecting lists models only; it does not run inference.','Endpoint apa pun yang mengimplementasikan format Anthropic Messages API (gateway atau router bisa dipakai). Menghubungkan hanya menampilkan model; tidak menjalankan inferensi.'],fields:[
    name(),url('base_url',['Base URL','Base URL'],'https://llm.example.com'),allowLocal,secret(['API key (sent as x-api-key)','Kunci API (dikirim sebagai x-api-key)']),models(false),noAuth]},
  openai:{intro:['Any endpoint that implements the OpenAI API format (for example a self-hosted gateway or router). Connecting lists models only; it does not run inference.','Endpoint apa pun yang mengimplementasikan format API OpenAI (misalnya gateway atau router self-hosted). Menghubungkan hanya menampilkan model; tidak menjalankan inferensi.'],fields:[
    name(),url('base_url',['Base URL','Base URL'],'https://llm.example.com/v1',['Include the version path your endpoint uses (usually /v1).','Sertakan path versi yang dipakai endpoint (biasanya /v1).']),allowLocal,secret(['API key (sent as a Bearer token)','Kunci API (dikirim sebagai token Bearer)']),models(false),noAuth]},
  'custom-model':{intro:['A manually configured provider for endpoints that cannot list their models.','Provider yang dikonfigurasi manual untuk endpoint yang tidak dapat menampilkan daftar model.'],fields:[
    name(),{key:'protocol',type:'select',target:'config',required:true,label:['API protocol','Protokol API'],options:[['openai',['OpenAI','OpenAI']],['anthropic',['Anthropic','Anthropic']]]},
    url('base_url',['Base URL','Base URL'],'https://llm.example.com/v1'),allowLocal,secret(['API key','Kunci API']),models(true),noAuth]},
  github:{intro:['Supervised mode uses the GitHub CLI session already signed in on this server; no token is stored. GitHub App and scoped-token modes need the HTTPS client dependency, which is pending owner approval. Official Crewbit identity stays pending until the maintainer manifest exists.','Mode terawasi memakai sesi GitHub CLI yang sudah masuk di server ini; tidak ada token yang disimpan. Mode GitHub App dan token terbatas membutuhkan dependensi klien HTTPS yang menunggu persetujuan owner. Identitas resmi Crewbit tetap tertunda sampai manifes maintainer tersedia.'],fields:[]},
  obsidian:{intro:['Optional. Pick a vault folder that exists on this server. Read only is the default; Crewbit never writes to a read-only vault. No credential is involved.','Opsional. Pilih folder vault yang ada di server ini. Hanya-baca adalah default; Crewbit tidak pernah menulis ke vault hanya-baca. Tidak ada kredensial.'],fields:[
    {key:'path',type:'text',target:'config',required:true,label:['Vault folder on the server','Folder vault di server'],example:'/home/user/Notes',hint:['Absolute path on the Crewbit server, not on your own computer.','Path absolut di server Crewbit, bukan di komputer Anda.']},
    {key:'access',type:'select',target:'config',required:true,label:['Access','Akses'],options:[['read_only',['Read only','Hanya baca']],['read_write',['Read and write','Baca dan tulis']]]}]},
  webhooks:{intro:['Outbound events are posted to this receiver. Testing sends exactly one clearly labelled crewbit.test event.','Peristiwa keluar dikirim ke penerima ini. Pengujian mengirim tepat satu peristiwa crewbit.test yang berlabel jelas.'],fields:[
    name(),url('url',['Receiver URL','URL penerima'],'https://hooks.example.com/crewbit'),allowLocal,secret(['Bearer token','Token bearer']),noAuth]}
};

export type Values=Record<string,string|boolean>;
export function initialValues(kind:string,existing?:Integration):Values{
  const cfg=(existing?.config??{}) as Record<string,unknown>;
  const v:Values={};
  for(const f of forms[kind]?.fields??[]){
    if(f.target==='secret')v[f.key]='';
    else if(f.target==='name')v[f.key]=existing?.name??'';
    else if(f.type==='checkbox')v[f.key]=cfg[f.key]===true;
    else if(f.key==='models')v[f.key]=Array.isArray(cfg.models)?(cfg.models as string[]).join('\n'):'';
    else if(f.type==='select')v[f.key]=String(cfg[f.key]??f.options?.[0]?.[0]??'');
    else v[f.key]=f.key==='path'?'':String(cfg[f.key]??'');
  }
  return v;
}
const messages={
  required:['This field is required.','Kolom ini wajib diisi.'],
  url:['Enter a full http:// or https:// address without a username, query or fragment.','Masukkan alamat http:// atau https:// lengkap tanpa nama pengguna, query, atau fragment.'],
  v1:['Use the server root without /v1.','Gunakan root server tanpa /v1.'],
  path:['Enter an absolute path without "..".','Masukkan path absolut tanpa "..".'],
  models:['At most 50 models of up to 120 characters.','Maksimal 50 model dengan panjang hingga 120 karakter.']
} as const;
export const secretRequired=(kind:string,v:Values)=>(forms[kind]?.fields??[]).some(f=>f.target==='secret')&&v.allow_unauthenticated!==true;
/** Frontend validation; the server stays authoritative. `hasSecret` = a credential is already stored (editing). */
export function validate(kind:string,v:Values,en:boolean,hasSecret:boolean):Record<string,string>{
  const err:Record<string,string>={};
  const i=en?0:1;
  for(const f of forms[kind]?.fields??[]){
    const raw=v[f.key];
    const text=typeof raw==='string'?raw.trim():'';
    if(f.target==='secret'){
      if(secretRequired(kind,v)&&!hasSecret&&!text)err[f.key]=messages.required[i];
      else if(raw&&!text)err[f.key]=messages.required[i];
      continue;
    }
    if(f.required&&f.type!=='checkbox'&&!text){err[f.key]=messages.required[i];continue;}
    if(f.type==='url'&&text){
      const ok=/^https?:\/\/[^\s/?#@]+(\/[^\s?#]*)?$/.test(text);
      if(!ok)err[f.key]=messages.url[i];
      else if(kind==='hermes'&&/\/v1\/?$/.test(text))err[f.key]=messages.v1[i];
    }
    if(f.key==='path'&&text&&(!text.startsWith('/')||text.split('/').includes('..')))err[f.key]=messages.path[i];
    if(f.key==='models'&&text){
      const list=text.split(/[\n,]/).map(m=>m.trim()).filter(Boolean);
      if(list.length>50||list.some(m=>m.length>120))err[f.key]=messages.models[i];
    }
  }
  return err;
}
export function payload(kind:string,v:Values):{name?:string;config:IntegrationConfig;secret?:string}{
  const config:IntegrationConfig={};
  let name:string|undefined,secretValue:string|undefined;
  for(const f of forms[kind]?.fields??[]){
    const raw=v[f.key];
    if(f.target==='name')name=String(raw).trim()||undefined;
    else if(f.target==='secret')secretValue=String(raw).trim()||undefined;
    else if(f.type==='checkbox')config[f.key]=raw===true;
    else if(f.key==='models')config.models=String(raw).split(/[\n,]/).map(m=>m.trim()).filter(Boolean);
    else config[f.key]=String(raw).trim();
  }
  if(kind==='github')config.mode='supervised';
  return {name,config,secret:secretValue};
}
