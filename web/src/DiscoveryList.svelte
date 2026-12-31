<script lang="ts">
  // Bounded list editor for Project Brief sections (#226). Rows are plain values; no HTML is rendered from content.
  import Icon from './Icon.svelte';

  export let label: string;
  export let items: string[] = [];
  export let max = 40;
  export let maxlength = 500;
  export let placeholder = '';
  export let addLabel = '';
  export let en = true;
  export let disabled = false;
  export let change: (items: string[]) => void;

  function emit(next: string[]) {
    change(next);
  }
  function update(index: number, value: string) {
    const next = [...items];
    next[index] = value;
    emit(next);
  }
  function add() {
    if (disabled || items.length >= max) return;
    emit([...items, '']);
  }
  function remove(index: number) {
    if (disabled) return;
    emit(items.filter((_, i) => i !== index));
  }
  $: full = items.length >= max;
</script>

<div class="dod-list" role="group" aria-label={label} data-list>
  {#each items as item, i (i)}
    <div class="dod-list-row" data-list-item>
      <input type="text" value={item} {maxlength} {placeholder} {disabled} autocomplete="off"
        aria-label={`${label} ${i + 1}`} on:input={e => update(i, e.currentTarget.value)} />
      <button type="button" class="ib danger" data-list-remove disabled={disabled} aria-label={en ? `Remove ${label} item ${i + 1}` : `Hapus ${label} item ${i + 1}`} on:click={() => remove(i)}>
        <Icon name="trash-2" size={16} />
      </button>
    </div>
  {/each}
  <div class="dod-row">
    <button type="button" class="btn quiet compact dod-add" data-list-add disabled={disabled || full} on:click={add}>
      <Icon name="plus" size={15} /><span>{addLabel || (en ? 'Add item' : 'Tambah item')}</span>
    </button>
    <small class="dod-muted">{items.length} / {max}</small>
  </div>
</div>
