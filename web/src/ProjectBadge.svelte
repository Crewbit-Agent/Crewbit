<script lang="ts">
  import Icon from './Icon.svelte';
  import { stages } from './projects';
  import type { Project } from './lib/api/auth';
  export let status: Project['status'];
  export let en: boolean;
</script>
  {#each stages as [key,tone,icon,english,indonesian] (key)}
    {#if key === status}
      <span class="pill {tone}">{#if icon}<Icon name={icon} size={14} />{:else}<i class="dot"></i>{/if}{en ? english : indonesian}</span>
    {/if}
  {/each}
