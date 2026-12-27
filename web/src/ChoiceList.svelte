<script lang="ts">
  // Compact single-choice list with integration marks (#186). Native radios keep keyboard and screen-reader behaviour.
  import Icon from './Icon.svelte';
  import {integrationMark} from './integrationCatalog';
  import type {Choice} from './lib/choices';
  export let name:string;
  export let label:string;
  export let options:Choice[]=[];
  export let value='';
  export let disabled=false;
  export let invalid=false;
  export let describedby:string|undefined=undefined;
</script>
<div class="cr-choices" role="radiogroup" aria-label={label} aria-invalid={invalid} aria-describedby={describedby} data-field={name}>
  {#each options as o (o.value)}
    {@const mark=o.kind?integrationMark(o.kind):undefined}
    <label class="cr-choice" class:on={value===o.value} data-choice={o.value}>
      <input type="radio" {name} value={o.value} checked={value===o.value} {disabled} on:change={()=>value=o.value}/>
      {#if mark||o.glyph}<span class="cr-mark" aria-hidden="true">{#if mark?.logo}<span class={'brand-logo '+mark.logo.kind+' brand-'+mark.logo.file}></span>{:else}<Icon name={o.glyph??mark?.glyph??'plug'} size={22}/>{/if}</span>{/if}
      <span class="cr-choice-text"><b>{o.label}</b>{#if o.detail}<small>{o.detail}</small>{/if}{#if o.note}<small class="cr-note">{o.note}</small>{/if}</span>
    </label>
  {/each}
</div>
