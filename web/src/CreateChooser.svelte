<script lang="ts">
  // Create Project entry point (#226 Slice B): choose Crew-assisted discovery (primary) or the unchanged manual wizard.
  import { onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  export let locale: 'en' | 'id';
  export let lastDraftId = '';
  export let lastDraftTitle = '';
  export let close: () => void;
  export let withCrew: () => void;
  export let resumeLast: () => void;
  export let manual: () => void;
  let dialog: HTMLDialogElement;
  let primary: HTMLButtonElement;
  $: en = locale === 'en';
  onMount(() => {
    dialog.showModal();
    queueMicrotask(() => primary?.focus());
  });
</script>

<dialog class="wide" bind:this={dialog} aria-labelledby="create-choice-title" data-create-chooser
  on:cancel|preventDefault={close}>
  <div class="dialog-head">
    <h2 id="create-choice-title">{en ? 'Create a project' : 'Buat proyek'}</h2>
    <DialogClose {en} />
  </div>
  <div class="dialog-body">
    <div class="od-stack g16">
      <p class="muted">{en
        ? 'Choose how to shape the project before it exists. Nothing is created until you create the Project itself; repository provisioning stays separate.'
        : 'Pilih cara menyusun proyek sebelum proyek itu ada. Belum ada yang dibuat sampai Anda membuat Proyeknya; penyiapan repositori tetap terpisah.'}</p>
      <div class="dod-stack">
        <button type="button" class="dod-card dod-crew" data-action="createWithCrew" bind:this={primary} on:click={withCrew} style="text-align:start">
          <span class="dod-row-between" style="width:100%">
            <span class="od-row g8">
              <span class="tile-icon mint"><Icon name="sparkles" size={20} /></span>
              <strong>{en ? 'Create with Crew' : 'Buat dengan Crew'}</strong>
            </span>
            <span class="pill success">{en ? 'Recommended' : 'Disarankan'}</span>
          </span>
          <span class="dod-hint">{en
            ? 'Discuss the idea with a configured Crew Member. An editable Project Brief is built section by section; you confirm what goes in.'
            : 'Diskusikan ide dengan Crew Member yang terkonfigurasi. Project Brief yang dapat disunting disusun per bagian; Anda mengonfirmasi isinya.'}</span>
        </button>
        {#if lastDraftId}
          <button type="button" class="dod-card" data-action="resumeDraft" on:click={resumeLast} style="text-align:start">
            <span class="od-row g8">
              <span class="tile-icon info"><Icon name="history" size={19} /></span>
              <strong>{en ? 'Resume last discovery draft' : 'Lanjutkan draf discovery terakhir'}</strong>
            </span>
            <span class="dod-hint">{lastDraftTitle || (en ? 'Saved draft' : 'Draf tersimpan')} · {en ? 'stored locally; no inference starts on open.' : 'tersimpan lokal; tidak ada inferensi saat dibuka.'}</span>
          </button>
        {/if}
        <button type="button" class="dod-card" data-action="createManual" on:click={manual} style="text-align:start">
          <span class="od-row g8">
            <span class="tile-icon neutral"><Icon name="file-text" size={19} /></span>
            <strong>{en ? 'Create Manually' : 'Buat Secara Manual'}</strong>
          </span>
          <span class="dod-hint">{en
            ? 'Fill in the existing project form yourself. Works without an Engine or Brain.'
            : 'Isi formulir proyek yang sudah ada sendiri. Berfungsi tanpa Engine atau Brain.'}</span>
        </button>
      </div>
      <div class="notice neutral od-row-top"><Icon name="lock" size={17} /><div class="od-fill">{en
        ? 'Manual and Crew-assisted creation both keep Projects local-first. Discovery never creates a repository, Issue, branch or PR.'
        : 'Pembuatan manual dan dengan Crew sama-sama lokal-utama. Discovery tidak pernah membuat repositori, Issue, cabang, atau PR.'}</div></div>
    </div>
  </div>
  <div class="dialog-foot">
    <button type="button" class="btn secondary" on:click={close}>{en ? 'Cancel' : 'Batal'}</button>
  </div>
</dialog>
