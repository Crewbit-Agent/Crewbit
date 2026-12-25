<script lang="ts">
  // Shared modal Close button (#151). Routes through the dialog's own `cancel`
  // path (same as Escape) so busy/unsaved-change guards are never bypassed.
  import Icon from './Icon.svelte';
  export let en = true;
  export let disabled = false;
  let button: HTMLButtonElement;
  function close() {
    const dialog = button.closest('dialog');
    if (!dialog) return;
    if (typeof dialog.requestClose === 'function') dialog.requestClose();
    else if (dialog.dispatchEvent(new Event('cancel', { cancelable: true }))) dialog.close();
  }
</script>
<button bind:this={button} type="button" class="ib dialog-close" aria-label={en ? 'Close' : 'Tutup'} title={en ? 'Close' : 'Tutup'} {disabled} on:click={close}><Icon name="x" size={19} /></button>
