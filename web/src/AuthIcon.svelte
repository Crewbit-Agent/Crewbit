<script lang="ts">
  // Auth screens share the application icon table (#190) instead of a second icon definition.
  import Icon from './Icon.svelte';
  export let name: string;
  export let size = 17;
</script>
<Icon {name} {size} />
