import type {AgentRegistry,Integration} from './lib/api/auth';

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

export function integrationCatalog(registry:AgentRegistry|undefined,en:boolean,states:readonly Integration[]=[]){
  const entries:ReadonlyArray<readonly [string,string,string,string,string,string]>=catalog;
  const custom=[...(registry?.configured??[]),...(registry?.supported??[])].some(a=>a.kind==='custom');
  const items=custom?[...entries,['custom','runtime','Custom agent','bot','Custom runtime adapter.','Adapter runtime kustom.'] as const]:entries;
  return items.map(([id,group,name,glyph,description,local])=>{
    const connection=group==='runtime'?registry?.configured.find(a=>a.kind===id):undefined;
    const adapter=connection??(group==='runtime'?registry?.supported.find(a=>a.kind===id):undefined);
    const state=states.find(x=>x.kind===id&&x.supported);
    const live=state&&state.status!=='not_configured'?state:undefined;
    const attention=live?live.enabled&&live.status==='unavailable':!!connection?.enabled&&(connection.health==='degraded'||connection.health==='unavailable');
    const healthy=live?live.enabled&&live.status==='connected':!!connection?.enabled&&connection.health==='healthy';
    const status=live?stateLabel(live.status,en):!adapter?(en?'Status unavailable':'Status tidak tersedia'):
      !connection?(en?'Not configured':'Belum dikonfigurasi'):
      !connection.enabled?(en?'Disabled':'Nonaktif'):
      healthy?(en?'Healthy':'Sehat'):attention?(en?'Needs attention':'Perlu perhatian'):(en?'Unverified':'Belum diverifikasi');
    const unsupported=states.find(x=>x.kind===id&&!x.supported)?.unsupported_reason??undefined;
    return {id,group,name,glyph,logo:brandLogos[id],description:en?description:local,connection,adapter,attention,healthy,status,state,configured:!!connection||!!live,unsupported};
  });
}

function stateLabel(status:Integration['status'],en:boolean){
  return status==='connected'?(en?'Healthy':'Sehat'):status==='unavailable'?(en?'Needs attention':'Perlu perhatian'):
    status==='disabled'?(en?'Disabled':'Nonaktif'):status==='unknown'?(en?'Unverified':'Belum diverifikasi'):(en?'Not configured':'Belum dikonfigurasi');
}
export function probeError(code:string|null|undefined,en:boolean){
  return code==='BINARY_NOT_FOUND'?(en?'The command was not found on the server.':'Perintah tidak ditemukan di server.'):
    code==='PROBE_TIMEOUT'?(en?'The command did not answer within 3 seconds.':'Perintah tidak menjawab dalam 3 detik.'):
    code?(en?'The command could not be verified.':'Perintah tidak dapat diverifikasi.'):'';
}
export function unsupportedReason(code:string|undefined,en:boolean){
  return code==='SECRET_STORE_REQUIRED'?(en?'Needs the protected credential store, which is not available in this release.':'Membutuhkan penyimpanan kredensial terlindungi yang belum tersedia di rilis ini.'):
    code?(en?'Not available in this release.':'Belum tersedia di rilis ini.'):'';
}
