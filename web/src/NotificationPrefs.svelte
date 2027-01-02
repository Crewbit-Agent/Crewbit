<script lang="ts">
  // Notification preferences (#23), following the approved prototype's dialog. They only narrow what each channel was
  // already allowed to receive; the in-app inbox always keeps everything.
  import {tick} from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import {AuthApiError,hasSessionToken,listIntegrations,sendIntegrationTest,type Integration} from './lib/api/auth';
  import {notificationSettings,saveNotificationSettings,type NotificationPreferences} from './lib/api/notifications';
  export let en=true;
  export let reauth:()=>void=()=>{};
  const CHANNELS:[string,string][]=[['telegram','Telegram'],['discord','Discord'],['email','Email'],['webhooks','Webhook']];
  const CATEGORIES:[string,string,string,boolean][]=[
    ['approval','Approvals','Persetujuan',true],['agent','Crew activity','Aktivitas Crew',true],['recovery','Recovery','Pemulihan',true],
    ['budget','Budget & tokens','Anggaran & token',true],['integration','Connectivity','Konektivitas',true],['project','Project updates','Pembaruan proyek',true],
    ['git','GitHub & CI/CD','GitHub & CI/CD',false],['resource','Resource thresholds','Ambang resource',false]];
  const zones=['UTC',...Intl.supportedValuesOf('timeZone').filter(z=>z!=='UTC')];
  let dlg:HTMLDialogElement,draft:NotificationPreferences|undefined,revision=0,held=0,busy=false,error='',note='';
  let channels:Integration[]=[],testId='';
  export async function open(){
    draft=undefined;error='';note='';
    await tick();
    if(!dlg.open)dlg.showModal();
    try{
      const [s,list]=await Promise.all([notificationSettings(),listIntegrations()]);
      revision=s.revision;held=s.held;
      // first visit: offer the browser's own time zone instead of UTC
      draft={...s.preferences,time_zone:s.revision?s.preferences.time_zone:Intl.DateTimeFormat().resolvedOptions().timeZone||'UTC'};
      channels=list.items.filter(i=>CHANNELS.some(([k])=>k===i.kind)&&i.enabled&&i.status==='connected');
      testId=channels[0]?.id??'';
    }catch{error=en?'Notification preferences could not be loaded.':'Preferensi notifikasi tidak dapat dimuat.';}
  }
  const muted=(p:NotificationPreferences,category:string,channel:string)=>!!p.muted[category]?.includes(channel);
  function toggle(category:string,channel:string){
    if(!draft)return;
    const now=draft.muted[category]??[];
    const next=now.includes(channel)?now.filter(c=>c!==channel):[...now,channel];
    const all={...draft.muted,[category]:next};
    if(!next.length)delete all[category];
    draft={...draft,muted:all};note='';
  }
  $: sameTimes=!!draft&&draft.quiet&&draft.quiet_start===draft.quiet_end;
  async function save(){
    if(busy||!draft||sameTimes)return;
    if(!hasSessionToken()){dlg.close();reauth();return;}
    busy=true;error='';note='';
    try{const s=await saveNotificationSettings(draft,revision);revision=s.revision;held=s.held;draft=s.preferences;note=en?'Preferences saved.':'Preferensi tersimpan.';}
    catch(e){
      if(e instanceof AuthApiError&&e.status===401){dlg.close();reauth();return;}
      error=e instanceof AuthApiError&&e.status===409?(en?'These preferences changed elsewhere. Reopen to load them.':'Preferensi ini berubah di tempat lain. Buka ulang untuk memuatnya.'):(en?'The preferences were not saved. Check the times and time zone.':'Preferensi tidak tersimpan. Periksa jam dan zona waktu.');
    }finally{busy=false;}
  }
  async function test(){
    if(busy||!testId)return;
    if(!hasSessionToken()){dlg.close();reauth();return;}
    busy=true;error='';note='';
    try{await sendIntegrationTest(testId);note=en?'Test message requested. The channel page shows the delivery result.':'Pesan uji diminta. Hasil pengiriman tampil di halaman kanal.';}
    catch{error=en?'The test message could not be sent.':'Pesan uji tidak dapat dikirim.';}
    finally{busy=false;}
  }
</script>
<dialog class="wide full-mobile sys-modal" bind:this={dlg} aria-labelledby="nf-prefs-title" data-notification-prefs>
  <div class="dialog-head"><h2 id="nf-prefs-title">{en?'Notification preferences':'Preferensi notifikasi'}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g16">
    <div class="notice neutral od-row-top"><Icon name="shield-check"/><div class="od-fill">{en?'Everything is always kept in the inbox. These rules only apply to external channels; quiet hours and digests never delay errors.':'Semua selalu tersimpan di kotak masuk. Aturan ini hanya berlaku untuk kanal eksternal; jam tenang dan ringkasan tidak pernah menunda galat.'}</div></div>
    {#if draft}
      <div class="sys-fields">
        <div class="od-field field"><label for="nf-frequency">{en?'Frequency':'Frekuensi'}</label>
          <select id="nf-frequency" bind:value={draft.frequency}><option value="instant">{en?'Immediately':'Segera'}</option><option value="hourly">{en?'Hourly digest':'Ringkasan per jam'}</option><option value="daily">{en?'Daily digest (08:00)':'Ringkasan harian (08:00)'}</option></select></div>
        <div class="od-field field"><label for="nf-severity">{en?'Severity':'Tingkat'}</label>
          <select id="nf-severity" bind:value={draft.severity}><option value="all">{en?'All severities':'Semua tingkat'}</option><option value="urgent">{en?'Warnings and errors':'Peringatan dan galat'}</option></select></div>
        <div class="od-field field"><label for="nf-quiet">{en?'Quiet hours':'Jam tenang'}</label>
          <select id="nf-quiet" value={draft.quiet?'on':'off'} on:change={(e)=>{if(draft)draft={...draft,quiet:e.currentTarget.value==='on'};}}><option value="off">{en?'Off':'Mati'}</option><option value="on">{en?'On':'Aktif'}</option></select></div>
        <div class="od-field field"><label for="nf-from">{en?'From':'Mulai'}</label><input id="nf-from" type="time" required bind:value={draft.quiet_start} disabled={!draft.quiet}/></div>
        <div class="od-field field"><label for="nf-to">{en?'To':'Sampai'}</label><input id="nf-to" type="time" required bind:value={draft.quiet_end} disabled={!draft.quiet} aria-invalid={sameTimes}/>
          {#if sameTimes}<small class="cr-err" role="alert">{en?'Start and end must differ.':'Mulai dan sampai harus berbeda.'}</small>{/if}</div>
        <div class="od-field field"><label for="nf-zone">{en?'Time zone':'Zona waktu'}</label>
          <select id="nf-zone" bind:value={draft.time_zone}>{#if !zones.includes(draft.time_zone)}<option value={draft.time_zone}>{draft.time_zone}</option>{/if}{#each zones as z (z)}<option value={z}>{z}</option>{/each}</select></div>
      </div>
      <details class="nf-rules"><summary>{en?'Delivery by category':'Pengiriman per kategori'}</summary>
        <div class="sys-prefs-grid">
          {#each CATEGORIES as [key,a,b,live] (key)}
            <fieldset><legend>{en?a:b}</legend>
              {#if live}<div class="sys-choices">
                <label><input type="checkbox" checked disabled/><span>{en?'In app':'Dalam aplikasi'}</span></label>
                {#each CHANNELS as [channel,label] (channel)}<label><input type="checkbox" data-nf-rule={key+'-'+channel} checked={!muted(draft,key,channel)} on:change={()=>toggle(key,channel)}/><span>{label}</span></label>{/each}
              </div>{:else}<small class="muted">{en?'Crewbit does not raise these notifications yet.':'Crewbit belum membuat notifikasi jenis ini.'}</small>{/if}
            </fieldset>
          {/each}
        </div>
      </details>
      <small class="muted">{en?'Repeats of the same event are grouped and sent once. A channel receives a category only if you also allowed it on that channel.':'Peristiwa berulang digabung dan dikirim sekali. Kanal hanya menerima suatu kategori jika Anda juga mengizinkannya pada kanal itu.'}{#if held} · <span data-nf-held>{en?`${held} waiting to be sent`:`${held} menunggu dikirim`}</span>{/if}</small>
      <hr/><h3>{en?'Test channel':'Uji kanal'}</h3>
      {#if channels.length}
        <div class="od-cluster g8"><div class="od-field field"><label for="nf-test">{en?'Channel':'Kanal'}</label><select id="nf-test" bind:value={testId}>{#each channels as c (c.id)}<option value={c.id}>{c.name||c.kind}</option>{/each}</select></div>
          <button type="button" class="btn secondary" data-action="nfTest" disabled={busy} on:click={()=>void test()}><Icon name="send"/><span>{en?'Send test message':'Kirim pesan uji'}</span></button></div>
      {:else}<p class="muted">{en?'No notification channel is connected.':'Belum ada kanal notifikasi yang terhubung.'}</p>{/if}
    {:else if !error}<p role="status" class="muted">{en?'Loading…':'Memuat…'}</p>{/if}
    {#if error}<p class="sk-error" role="alert">{error}</p>{/if}
    {#if note}<p class="small" role="status">{note}</p>{/if}
  </div></div>
  <div class="dialog-foot"><button type="button" class="btn quiet" on:click={()=>dlg.close()}>{en?'Close':'Tutup'}</button>
    <button type="button" class="btn primary" data-action="nfSave" disabled={!draft||busy||sameTimes} on:click={()=>void save()}><span>{en?'Save':'Simpan'}</span></button></div>
</dialog>
