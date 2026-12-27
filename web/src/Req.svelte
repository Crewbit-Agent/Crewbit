<script lang="ts">
  // Mandatory-field indicator (#186): a red asterisk right after the label text; the label keeps its own colour.
  // Render it only where validation actually rejects an empty value; assistive technology gets the localized word.
  export let en=true;
</script>
<span class="required" aria-hidden="true">&nbsp;*</span><span class="sr">{en?' (required)':' (wajib)'}</span>
