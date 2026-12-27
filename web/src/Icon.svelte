<script lang="ts">
  // Shared SVG icon (#190): one static path table (lib/icons/paths.ts), SF-Symbols-inspired outline language.
  import {ICONS} from './lib/icons/paths';
  export let name: string;
  export let tone = '';
  export let size = 17;
  $: def = ICONS[name];
  $: outline = typeof def === 'string' ? def : def?.[0] ?? '';
  $: solid = Array.isArray(def) ? def[1] : '';
</script>
<svg class={tone ? "od-icon "+tone : "od-icon"} style:--od-icon-size={size+'px'} viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
  {#if outline}<path d={outline} />{/if}{#if solid}<path d={solid} fill="currentColor" />{/if}
</svg>
