<script lang="ts">
  // Data & Storage › Backup & restore (#23). Configuration here is appearance and notification preferences; database and
  // project files are backed up with the owner command, which the server never runs on its own.
  import {onMount} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import {AuthApiError,hasSessionToken} from './lib/api/auth';
  import {applyConfiguration,configurationBackup,createConfigurationBackup,exportConfiguration,type ConfigurationBackup,type ConfigurationDocument} from './lib/api/configuration';
  export let en=true;
  export let reauth:()=>void=()=>{};
  /** Reloads what the applied document changed (theme and language). */
  export let applied:()=>Promise<void>=async()=>{};
  export let databaseBytes:number|undefined=undefined;
  const MAX_BYTES=32768;
  let state:ConfigurationBackup|undefined, busy=false, error='', note='';
  let confirmDlg:ConfirmDialog, importDlg:HTMLDialogElement, chosen:ConfigurationDocument|undefined, fileError='';
  function use(next:ConfigurationBackup){state=next;databaseBytes=next.database_bytes;}
  onMount(()=>{void configurationBackup().then(use).catch(()=>{error=en?'Backup status could not be loaded.':'Status cadangan tidak dapat dimuat.';});});
  function signedIn(){if(hasSessionToken())return true;importDlg?.close();reauth();return false;}
  function describe(e:unknown){
    if(e instanceof AuthApiError&&(e.status===401||e.status===403))return en?'Sign in again to continue.':'Masuk kembali untuk melanjutkan.';
    if(e instanceof AuthApiError&&(e.status===400||e.status===422))return en?'That is not a supported Crewbit configuration. Nothing was changed.':'Itu bukan konfigurasi Crewbit yang didukung. Tidak ada yang diubah.';
    return en?'The request failed. Reload to check the current state.':'Permintaan gagal. Muat ulang untuk memeriksa status.';
  }
  async function run(work:()=>Promise<void>){
    if(busy)return;
    busy=true;error='';note='';
    try{await work();}catch(e){error=describe(e);}finally{busy=false;}
  }
  function makeBackup(){
    if(!signedIn())return;
    void run(async()=>{use(await createConfigurationBackup());note=en?'Configuration backup saved on this server.':'Cadangan konfigurasi tersimpan di server ini.';});
  }
  function download(){
    void run(async()=>{
      const url=URL.createObjectURL(new Blob([JSON.stringify(await exportConfiguration(),null,2)],{type:'application/json'}));
      const a=document.createElement('a');a.href=url;a.download='crewbit-configuration.json';a.click();
      URL.revokeObjectURL(url);
    });
  }
  async function apply(doc:unknown){
    await applyConfiguration(doc);
    await applied();
    note=en?'Configuration applied.':'Konfigurasi diterapkan.';
  }
  const replaces=()=>en?'Replaces saved appearance and notification preferences. Projects, integrations, credentials and autonomy settings stay as they are.':'Mengganti tampilan dan preferensi notifikasi tersimpan. Proyek, integrasi, kredensial, dan pengaturan otonomi tetap.';
  async function restore(){
    const saved=state?.backup;
    if(!saved||!signedIn())return;
    error='';note='';
    await confirmDlg.ask({title:en?'Restore backup':'Pulihkan cadangan',lines:[replaces()],confirm:en?'Restore':'Pulihkan',action:async()=>{
      try{await apply(saved);}catch(e){throw new Error(describe(e),{cause:e});}
    }});
  }
  function openImport(){chosen=undefined;fileError='';error='';note='';importDlg.showModal();}
  async function pick(event:Event){
    const file=(event.currentTarget as HTMLInputElement).files?.[0];
    chosen=undefined;fileError='';
    if(!file)return;
    try{
      if(file.size>MAX_BYTES)throw new Error('size');
      const doc=JSON.parse(await file.text());
      // a quick shape check for the review step; the server validates every field before it stores anything
      if(doc?.format!=='crewbit.configuration'||typeof doc.settings!=='object'||!doc.settings)throw new Error('format');
      chosen=doc;
    }catch{fileError=en?'Select a Crewbit configuration JSON file under 32 KB.':'Pilih berkas JSON konfigurasi Crewbit berukuran di bawah 32 KB.';}
  }
  function confirmImport(){
    const doc=chosen;
    if(!doc||!signedIn())return;
    importDlg.close();
    void run(()=>apply(doc));
  }
  const sectionName=(key:string)=>key==='appearance'?(en?'Appearance':'Tampilan'):key==='notifications'?(en?'Notifications':'Notifikasi'):key;
</script>
<section class="panel box sys-section od-stack g16" data-config-backup>
  <div class="od-cluster between"><h2 class="od-row g8"><Icon name="archive"/><span>{en?'Backup & restore':'Cadangan & pemulihan'}</span></h2></div>
  <dl><div class="pair"><dt>{en?'Latest local backup':'Cadangan lokal terakhir'}</dt><dd data-config-latest>{state?.backup?new Date(state.backup.at).toLocaleString(en?'en-GB':'id-ID',{dateStyle:'medium',timeStyle:'short'}):state?(en?'No local backup yet':'Belum ada cadangan lokal'):'—'}</dd></div></dl>
  <div class="notice neutral od-row-top"><Icon name="lock"/><div class="od-fill">{en?'No databases, project files, credential references, or plaintext secrets are included.':'Basis data, berkas proyek, referensi kredensial, dan rahasia asli tidak disertakan.'} {en?'To back up the database and project files, run':'Untuk mencadangkan basis data dan berkas proyek, jalankan'} <code>crewbit admin backup --out &lt;dir&gt;</code>.</div></div>
  <div class="od-cluster g8">
    <button class="btn secondary" data-action="stMakeBackup" disabled={busy||!state} on:click={makeBackup}><Icon name="archive"/><span>{en?'Create configuration backup':'Buat cadangan konfigurasi'}</span></button>
    <button class="btn secondary" data-action="stRestore" disabled={busy||!state?.backup} on:click={()=>void restore()}><Icon name="archive-restore"/><span>{en?'Restore backup':'Pulihkan cadangan'}</span></button>
  </div>
  <hr/><div class="od-cluster g8">
    <button class="btn secondary" data-action="stExport" disabled={busy} on:click={download}><Icon name="download"/><span>{en?'Export configuration':'Ekspor konfigurasi'}</span></button>
    <button class="btn secondary" data-action="stImport" disabled={busy} on:click={openImport}><Icon name="upload"/><span>{en?'Import configuration':'Impor konfigurasi'}</span></button>
    <button class="btn quiet" data-action="stMigrate" disabled><Icon name="arrow-right"/><span>{en?'Review workspace migration':'Tinjau migrasi ruang kerja'}</span></button>
  </div>
  {#if error}<p class="sk-error" role="alert">{error}</p>{/if}
  {#if note}<p class="small" role="status">{note}</p>{/if}
</section>
<ConfirmDialog bind:this={confirmDlg} {en}/>
<dialog class="confirm-dialog" bind:this={importDlg} aria-labelledby="cfg-import-title" data-config-import>
  <div class="dialog-head od-row g12"><h2 id="cfg-import-title">{en?'Import configuration':'Impor konfigurasi'}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g12">
    <p class="muted">{replaces()}</p>
    <div class="od-field field"><label for="cfg-file">{en?'Select a Crewbit configuration JSON file':'Pilih berkas konfigurasi JSON Crewbit'}</label>
      <input type="file" id="cfg-file" accept=".json,application/json" on:change={(e)=>void pick(e)}/></div>
    {#if fileError}<p class="confirm-error" role="alert">{fileError}</p>{/if}
    {#if chosen}<div class="od-cluster g8" data-config-sections>{#each Object.keys(chosen.settings) as key (key)}<span class="pill neutral">{sectionName(key)}</span>{/each}</div>{/if}
  </div></div>
  <div class="dialog-foot">
    <button type="button" class="btn secondary" on:click={()=>importDlg.close()}>{en?'Cancel':'Batal'}</button>
    <button type="button" class="btn primary" data-action="stReviewImport" disabled={!chosen||busy} on:click={confirmImport}>{en?'Apply':'Terapkan'}</button>
  </div>
</dialog>
