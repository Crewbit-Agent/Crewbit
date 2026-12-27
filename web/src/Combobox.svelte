<script lang="ts">
  // Accessible searchable single-select (#186). The list is a portalled FloatingMenu (inside the nearest <dialog>), so
  // modals and cards never clip it. Local filtering by default; `remote` hands the query to the parent instead.
  import {createEventDispatcher,tick} from 'svelte';
  import Icon from './Icon.svelte';
  import FloatingMenu from './FloatingMenu.svelte';
  import {integrationMark} from './integrationCatalog';
  import type {Choice} from './lib/choices';
  export let id:string;
  export let label:string;
  export let options:Choice[]=[];
  export let value='';
  export let placeholder='';
  export let emptyText='';
  /** Label shown when the saved value is not (or no longer) among the options. */
  export let savedLabel='';
  export let disabled=false;
  export let searchable=false;
  export let remote=false;
  export let clearable=true;
  export let invalid=false;
  export let describedby:string|undefined=undefined;
  export let en=true;
  const dispatch=createEventDispatcher<{search:string;open:void;change:string}>();
  let trigger:HTMLButtonElement,open=false,q='';
  $: current=options.find(o=>o.value===value);
  $: shown=remote||!q.trim()?options:options.filter(o=>(o.label+' '+(o.detail??'')).toLowerCase().includes(q.trim().toLowerCase()));
  $: text=current?.label??(value?savedLabel:'');
  $: none=!options.length&&!value&&!remote;
  function toggle(){if(disabled||none)return;open=!open;if(open){q='';dispatch('open');}}
  async function pick(o:Choice){if(o.disabled)return;value=o.value;open=false;trigger?.focus();await tick();dispatch('change',value);}
  function onTriggerKey(e:KeyboardEvent){if(!open&&(e.key==='ArrowDown'||e.key==='ArrowUp')){e.preventDefault();toggle();}}
  const mark=(o:Choice)=>o.kind?integrationMark(o.kind):undefined;
</script>
<button type="button" {id} class="cr-combo" class:cr-empty={!text} bind:this={trigger} {disabled} aria-haspopup="listbox" aria-expanded={open} aria-label={label+': '+(text||placeholder)} data-invalid={invalid||undefined} aria-describedby={describedby}
  on:click={toggle} on:keydown={onTriggerKey} data-combo={id}>
  {#if current?.kind||current?.glyph}{@const m=mark(current)}<span class="cr-mark" aria-hidden="true">{#if m?.logo}<span class={'brand-logo '+m.logo.kind+' brand-'+m.logo.file}></span>{:else}<Icon name={current.glyph??m?.glyph??'plug'} size={20}/>{/if}</span>{/if}
  <span class="cr-combo-text">{text||placeholder}</span>
  <Icon name="chevron-down" size={16}/>
</button>
{#if open&&trigger}
  <FloatingMenu anchor={trigger} cls="cr-listbox" label={label} menuRole="listbox" itemRole="option" matchWidth focusSelector={searchable?'.cr-combo-search':''} on:close={e=>{open=false;if(e.detail.restore)trigger.focus();}}>
    {#if searchable}
      <label class="search cr-combo-searchbox"><Icon name="search" size={15}/><span class="sr">{en?'Search':'Cari'}</span>
        <input type="search" class="cr-combo-search" autocomplete="off" placeholder={en?'Search':'Cari'} bind:value={q} on:input={()=>{if(remote)dispatch('search',q);}}/></label>
    {/if}
    {#if clearable&&value}<button type="button" role="option" aria-selected="false" class="cr-opt" data-option="" on:click={()=>pick({value:'',label:''})}><span class="cr-opt-text"><b>{placeholder||(en?'Not configured':'Belum dikonfigurasi')}</b></span></button>{/if}
    {#each shown as o (o.value)}
      {@const m=mark(o)}
      <button type="button" role="option" class="cr-opt" class:on={o.value===value} aria-selected={o.value===value} aria-disabled={o.disabled?'true':undefined} data-option={o.value} on:click={()=>pick(o)}>
        {#if m||o.glyph}<span class="cr-mark" aria-hidden="true">{#if m?.logo}<span class={'brand-logo '+m.logo.kind+' brand-'+m.logo.file}></span>{:else}<Icon name={o.glyph??m?.glyph??'plug'} size={20}/>{/if}</span>{/if}
        <span class="cr-opt-text"><b>{o.label}</b>{#if o.detail}<small>{o.detail}</small>{/if}{#if o.reason}<small class="cr-note">{o.reason}</small>{/if}</span>
        {#if o.value===value}<Icon name="check" size={16}/>{/if}
      </button>
    {:else}
      <p class="cr-opt-empty" role="status">{emptyText||(en?'No results':'Tidak ada hasil')}</p>
    {/each}
  </FloatingMenu>
{/if}
