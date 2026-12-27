<script lang="ts">
  import {glyphFor} from './lib/skills/glyphs';
  export let slug='';
  export let category='general';
  export let size=36;
</script>
<svg class="sk-glyph" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d={glyphFor(slug,category)}/></svg>
