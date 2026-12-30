<script lang="ts">
  // Contextual entry to a Task's reports (#216 Slice C); the dialog is loaded on first use.
  import {tick} from 'svelte';
  export let taskId:string;
  export let en=true;
  export let locale:'en'|'id'='en';
  let Dialog:typeof import('./ReportsDialog.svelte').default|undefined,dialog:{open:(o:{taskId:string})=>Promise<void>}|undefined;
  async function open(){if(!Dialog){Dialog=(await import('./ReportsDialog.svelte')).default;await tick();}await dialog?.open({taskId});}
</script>
<div><button type="button" class="btn secondary compact" data-action="taskReports" on:click={()=>void open()}>{en?'Reports':'Laporan'}</button></div>
{#if Dialog}<svelte:component this={Dialog} bind:this={dialog} {en} {locale}/>{/if}
