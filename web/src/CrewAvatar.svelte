<script lang="ts">
  // Shared Crew Member avatar (#186): the first two characters of the name, upper-cased; the neutral bot glyph while the name is empty.
  import Icon from './Icon.svelte';
  import {crewInitials} from './lib/crewAvatar';
  export let name='';
  export let size=36;
  $: text=crewInitials(name);
</script>
<span class="cr-avatar" style:--cr-av={size+'px'} data-crew-avatar={text||undefined} aria-hidden="true">{#if text}{text}{:else}<Icon name="bot" size={Math.round(size*0.55)}/>{/if}</span>
