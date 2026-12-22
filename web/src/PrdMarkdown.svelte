<script lang="ts">
  export let outputId = "md-output";
  import Icon from './Icon.svelte';
  export let source:string;
  export let en:boolean;

  function parse(text:string) {
    const rows:{kind:string;text:string}[] = [];
    let buffer:string[] | undefined;
    for (const line of text.split('\n')) {
      if (line.startsWith('```')) {
        if (buffer) { rows.push({kind:'code',text:buffer.join('\n')}); buffer = undefined; }
        else buffer = [];
      } else if (buffer) buffer.push(line);
      else if (/^#{1,4} /.test(line)) rows.push({kind:'heading',text:line.replace(/^#+ /,'')});
      else if (line.startsWith('- ')) rows.push({kind:'point',text:line.slice(2)});
      else if (line.trim()) rows.push({kind:line.split(' → ').length > 2 ? 'flow' : 'text',text:line});
    }
    if (buffer) rows.push({kind:'code',text:buffer.join('\n')});
    return rows;
  }
</script>
{#snippet inline(text:string)}
  {#each text.split(/(\*\*.+?\*\*|`[^`]+`)/g) as part,i (i)}
    {#if i%2 === 0}{part}{:else if part.startsWith('**')}<strong>{part.slice(2,-2)}</strong>{:else}<code>{part.slice(1,-1)}</code>{/if}
  {/each}
{/snippet}
<div class="markdown" id={outputId}>
  {#each parse(source) as row,i (i)}
    {#if row.kind === 'code'}<pre>{row.text}</pre>
    {:else if row.kind === 'heading'}<h3>{@render inline(row.text)}</h3>
    {:else if row.kind === 'point'}<div class="md-point">{@render inline(row.text)}</div>
    {:else if row.kind === 'flow'}<div class="flow-diagram od-cluster">{#each row.text.split(' → ') as item,j (j)}{#if j}<Icon name="arrow-right" size={15} />{/if}<span>{@render inline(item)}</span>{/each}</div>
    {:else}<p>{@render inline(row.text)}</p>{/if}
  {:else}<p class="muted">{en ? 'No document yet' : 'Belum ada dokumen'}</p>{/each}
</div>
