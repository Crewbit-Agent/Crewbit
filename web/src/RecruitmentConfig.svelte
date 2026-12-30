<script lang="ts">
  // The backend's persisted configuration contract (#216): what was applied, what is only recorded, what is still to be
  // configured. Rendered verbatim from the response; nothing here is computed from the owner's selections.
  import Icon from './Icon.svelte';
  import {advisoryNote,postFieldLabel,type RConfiguration} from './lib/api/recruitment';
  export let c:RConfiguration;
  export let en=true;
  /** Display names for ids (integrations, Crew Members, Skills); the id itself is shown when a name is unknown. */
  export let intName:(id:string|null|undefined)=>string=x=>x??'—';
  export let crewName:(id:string|null|undefined)=>string=x=>x??'—';
  export let skillName:(id:string)=>string=x=>x;
  export let onSetup:(()=>void)|undefined=undefined;
  $: a=c.applied;
  $: perms=Object.entries(a.permissions).filter(([,v])=>v).map(([k])=>({recruit:en?'Submit recruitment proposals':'Mengajukan usulan rekrutmen',knowledge_write:en?'Write Knowledge':'Menulis Knowledge',skill_write:en?'Write Skills':'Menulis Skill',report:en?'Submit reports':'Mengirim laporan'} as Record<string,string>)[k]??k);
</script>
<section class="rr-config od-stack g12" data-rr-contract-view={c.state}>
  <div><b>{c.state==='applied'?(en?'Applied configuration':'Konfigurasi yang diterapkan'):(en?'Configuration that will be applied':'Konfigurasi yang akan diterapkan')}</b>
    <dl class="rr-facts" data-rr-applied>
      <dt>Engine</dt><dd>{a.engine_integration_id?intName(a.engine_integration_id):'—'}</dd>
      <dt>Brain</dt><dd>{a.brain_integration_id?intName(a.brain_integration_id):(en?'None':'Tidak ada')}</dd>
      <dt>Model</dt><dd>{a.brain_model??'—'}</dd>
      <dt>{en?'Fallback':'Fallback'}</dt><dd>{a.fallback_enabled?`${intName(a.fallback_brain_integration_id)} · ${a.fallback_model??'—'}`:(en?'Off':'Nonaktif')}</dd>
      <dt>{en?'Reports to':'Melapor ke'}</dt><dd>{crewName(a.reports_to)}</dd>
      <dt>{en?'Send reports via':'Kirim laporan melalui'}</dt><dd>{a.send_reports_via?intName(a.send_reports_via):(en?'Notification In-app':'Notifikasi In-app')}</dd>
      <dt>Skills</dt><dd>{a.skill_ids.length?a.skill_ids.map(skillName).join(', '):(en?'None':'Tidak ada')}</dd>
      <dt>{en?'Permissions':'Izin'}</dt><dd>{perms.length?perms.join(', '):(en?'None (default deny)':'Tidak ada (tolak default)')}</dd>
    </dl></div>
  {#if c.recorded_not_operational.tools.length||c.recorded_not_operational.knowledge_note_ids.length}
    <div data-rr-recorded><b>{en?'Recorded, not enforced':'Dicatat, tidak ditegakkan'}</b>
      <p class="muted">{advisoryNote(c.recorded_not_operational.reason,en)}</p>
      <ul class="rr-list">{#if c.recorded_not_operational.tools.length}<li>Tools: {c.recorded_not_operational.tools.join(', ')}</li>{/if}{#if c.recorded_not_operational.knowledge_note_ids.length}<li>Knowledge: {c.recorded_not_operational.knowledge_note_ids.join(', ')}</li>{/if}</ul></div>
  {/if}
  <div data-rr-remaining><b>{en?'Still to configure':'Masih perlu diatur'}</b>
    <ul class="rr-list">{#each c.not_configured as n (n.field)}<li><span>{postFieldLabel(n.field,en)}</span> <small class="muted">— {en?'currently':'saat ini'}: {n.default}</small></li>{/each}</ul>
    {#if onSetup&&c.state==='applied'}<button type="button" class="btn secondary compact" data-action="rrSetup" on:click={onSetup}><Icon name="calendar-days" size={15}/><span>{en?'Configure schedule & authorization':'Atur jadwal & otorisasi'}</span></button>{/if}</div>
</section>
