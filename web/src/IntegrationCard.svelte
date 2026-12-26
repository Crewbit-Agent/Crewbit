<script lang="ts">
  // Compact Integration Card (T20, #22): type, aggregate state, one description and one row per configured
  // instance. Diagnostics, editing and verification actions live in Inspect.
  import Icon from './Icon.svelte';
  import {compactState,unsupportedReason,type Tone} from './integrationCatalog';
  import type {Integration} from './lib/api/auth';
  type Item={id:string;name:string;description:string;glyph:string;logo?:{kind:string;file:string};status:string;tone:Tone;instances:Integration[];setup:boolean;unsupported?:string};
  export let item:Item;
  export let en:boolean;
  export let busy:boolean;
  export let testing:Record<string,boolean>;
  export let results:Record<string,{ok:boolean;rev:number}>;
  export let toggling:Record<string,boolean>;
  /** Whole seconds left of each instance's backend retry cooldown (0 = none). */
  export let cooldown:Record<string,number>={};
  export let onSetup:(id:string)=>void;
  export let onInspect:(id:string)=>void;
  export let onTest:(i:Integration)=>void;
  export let onToggle:(i:Integration)=>void;
  export let onRemove:(i:Integration)=>void;
  const pillTone=(t:Tone)=>t==='success'?'success':t==='danger'?'danger':'neutral';
  const pillIcon=(t:Tone)=>t==='success'?'circle-check':t==='danger'?'triangle-alert':'circle-dashed';
  // A verification mark only counts for the configuration it was run against.
  const verdict=(i:Integration,r:Record<string,{ok:boolean;rev:number}>)=>r[i.id]&&r[i.id]!.rev===i.config_revision?r[i.id]!.ok:undefined;
</script>
<article class="panel sys-card ig-card" data-integration-card={item.id}>
  <div class="od-cluster between">
    <span class={'tile-icon sys-card-glyph '+(item.tone==='success'?'mint':item.tone==='danger'?'warning':'neutral')}>{#if item.logo}<span class={'brand-logo '+item.logo.kind+' brand-'+item.logo.file} aria-hidden="true"></span>{:else}<Icon name={item.glyph} size={22}/>{/if}</span>
    <span class={'pill '+pillTone(item.tone)} data-integration-aggregate><Icon name={pillIcon(item.tone)} size={14}/>{item.status}</span>
  </div>
  <h3>{item.name}</h3>
  <p>{item.description}</p>
  {#each item.instances as inst (inst.id)}
    {@const st=compactState(inst,en,!!testing[inst.id])}
    {@const mark=verdict(inst,results)}
    <div class="ig-inst" data-integration-instance={inst.id} data-integration-state={inst.status}>
      <div class="ig-row">
        <span class="ig-line"><b>{inst.name||item.name}</b> · <span class={'ig-state '+st.tone} data-integration-status={st.key}>{#if st.key==='connecting'}<Icon name="loader-circle" size={14}/> {/if}{st.label}</span>{#if inst.has_secret}<span class="muted"> · {en?'credential stored (write-only)':'kredensial tersimpan (hanya tulis)'}</span>{/if}</span>
        <button type="button" role="switch" class="ig-switch" aria-checked={inst.enabled} aria-label={(en?'Enabled: ':'Aktif: ')+(inst.name||item.name)} data-action="igToggle" data-value={inst.id} disabled={busy||!!toggling[inst.id]} on:click={()=>onToggle(inst)}><span class="switch"></span></button>
      </div>
      <div class="od-cluster g8">
        <button class="btn secondary compact" data-action="igTest" data-value={inst.id} disabled={busy||!inst.enabled||!!testing[inst.id]||(cooldown[inst.id]??0)>0} on:click={()=>onTest(inst)}>
          {#if testing[inst.id]}<Icon name="loader-circle" size={14}/><span>{en?'Testing...':'Menguji...'}</span>
          {:else}{#if mark===true}<span class="ig-ok" data-integration-test="ok"><Icon name="circle-check" size={14}/></span>{:else if mark===false}<span class="ig-bad" data-integration-test="fail"><Icon name="circle-x" size={14}/></span>{/if}<span data-integration-cooldown={(cooldown[inst.id]??0)>0?cooldown[inst.id]:undefined}>{(en?'Test':'Uji')+((cooldown[inst.id]??0)>0?` (${cooldown[inst.id]})`:'')}</span>{/if}
        </button>
        <button class="btn quiet compact" data-action="igRemove" data-value={inst.id} disabled={busy} on:click={()=>onRemove(inst)}><span>{en?'Remove':'Hapus'}</span></button>
      </div>
    </div>
  {/each}
  {#if item.unsupported}<p class="muted" data-integration-unsupported={item.unsupported}>{unsupportedReason(item.unsupported,en)}</p>{/if}
  <footer>
    {#if item.setup}<button class="btn primary compact" data-action="igSetup" data-value={item.id} disabled={busy} on:click={()=>onSetup(item.id)}><Icon name="plus"/><span>{en?'Set up':'Siapkan'}</span></button>{:else}<span></span>{/if}
    <button class="btn secondary compact" data-action="igInspect" data-value={item.id} on:click={()=>onInspect(item.id)}><Icon name="arrow-right"/><span>{en?'Inspect':'Periksa'}</span></button>
  </footer>
</article>
