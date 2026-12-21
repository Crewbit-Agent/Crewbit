<script lang="ts">
  import { onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import type { Project, RoadmapTask } from './lib/api/auth';

  export let theme: 'dark' | 'light';
  export let locale: 'en' | 'id';
  export let toggleTheme: () => void;
  export let toggleLocale: () => void;
  export let project: Project;
  export let tasks: RoadmapTask[];
  export let draft: {original?:RoadmapTask; dependencies:string[]; title:string; description:string; criteria:string; level:string};
  export let taskState: 'loading' | 'ready' | 'error';
  export let busy: boolean;
  export let error: string;
  export let cancel: () => void;
  export let submit: () => Promise<void>;

  let dialog: HTMLDialogElement;
  let warning = '';
  $: en = locale === 'en';
  onMount(() => {
    dialog.showModal();
    dialog.querySelector('input')?.focus();
  });
  function close() {
    if (busy) return;
    dialog.close();
    cancel();
  }
  function save() {
    if (busy || taskState !== 'ready') return;
    for (const key of ['title','description','criteria'] as const) {
      if (!draft[key].trim() || (key === 'title' && new TextEncoder().encode(draft.title.trim()).length > 300)) {
        warning = !draft[key].trim() ? (en ? 'Required field.' : 'Wajib diisi.') :
          (en ? 'Title exceeds 300 bytes.' : 'Judul melebihi 300 byte.');
        dialog.querySelector<HTMLElement>('#field-'+key)?.focus();
        return;
      }
    }
    warning = '';
    void submit();
  }
</script>

{#snippet unavailable(key:string,label:string,kind='select')}
  <div class="od-field field">
    <label for={'field-'+key}>{label}</label>
    {#if kind === 'select'}
      <select name={key} id={'field-'+key} disabled><option>—</option></select>
    {:else}
      <input name={key} id={'field-'+key} type={kind} disabled placeholder={key === 'req' ? 'REQ-ROUTE-001' : ''} />
    {/if}
    <small id={'hint-'+key} hidden></small><small class="field-error" role="alert" id={'err-'+key} hidden></small>
  </div>
{/snippet}

<dialog class="drawer" bind:this={dialog} aria-labelledby="create-title" on:cancel|preventDefault={close}
  on:keydown={e => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.stopPropagation(); e.preventDefault(); }
    if (e.key === 'Enter' && e.target instanceof HTMLInputElement && !e.isComposing) { e.preventDefault(); save(); }
  }}>
  <div class="dialog-head">
    <h2 id="create-title" tabindex="-1">{draft.original ? (en ? 'Edit task' : 'Edit tugas') : en ? 'New task' : 'Tugas baru'}</h2>
    <button type="button" class="ib" aria-label={en ? 'Switch theme' : 'Ganti tema'} on:click={toggleTheme}><Icon name={theme === 'dark' ? 'sun' : 'moon'} size={19} /></button>
    <button type="button" class="lang-direct" aria-label={en ? 'EN · Switch to Bahasa Indonesia' : 'ID · Ganti ke English'} on:click={toggleLocale}><Icon name="globe" size={16} />{locale.toUpperCase()}</button>
    <button type="button" class="ib" aria-label={en ? 'Close' : 'Tutup'} disabled={busy} on:click={close}><Icon name="x" size={19} /></button>
  </div>
  <div class="dialog-body">
    <div class="form-error" role="alert" hidden={!warning && !error && taskState !== 'error'}>{warning || error || (en ? 'Tasks unavailable' : 'Tugas tidak tersedia')}</div>
    <div class="od-stack g16">
      <small>{project.name} · {en ? 'Local data' : 'Data lokal'}</small>
      {#each ['title','description','criteria'] as key (key)}
        <div class="od-field field">
          <label for={'field-'+key}>{key === 'title' ? (en ? 'Task title' : 'Judul tugas') : key === 'description' ? (en ? 'Description' : 'Deskripsi') : (en ? 'Acceptance criteria' : 'Kriteria penerimaan')} <span class="required">*</span></label>
          {#if key === 'title'}
            <input name="title" id="field-title" required maxlength="160" data-initial disabled={busy} bind:value={draft.title} />
          {:else}
            <textarea name={key} id={'field-'+key} rows="3" required disabled={busy} aria-describedby={'hint-'+key} bind:value={draft[key as 'description'|'criteria']}></textarea>
          {/if}
          <small id={'hint-'+key} hidden={key !== 'criteria'}>{key === 'criteria' ? (en ? 'One verifiable outcome per line.' : 'Satu hasil yang dapat diverifikasi per baris.') : ''}</small>
          <small class="field-error" role="alert" id={'err-'+key} hidden></small>
        </div>
      {/each}
      <div class="od-grid two g12">
        <div class="od-field field">
          <label for="field-level">{en ? 'Priority' : 'Prioritas'}</label>
          <select id="field-level" name="level" disabled={busy} bind:value={draft.level}>
            {#each [['critical','Critical','Kritis'],['high','High','Tinggi'],['medium','Medium','Sedang'],['low','Low','Rendah']] as [key,a,b] (key)}
              <option value={key}>{en ? a : b}</option>
            {/each}
          </select>
        </div>
        {@render unavailable('type',en ? 'Type' : 'Jenis')}
        {@render unavailable('req',en ? 'Requirement' : 'Persyaratan','text')}
        {@render unavailable('proto',en ? 'Prototype version' : 'Versi prototipe')}
      </div>
      <details id="dep-list"><summary>{en ? 'Dependencies' : 'Dependensi'}</summary>
        <div class="od-stack g12">
          {#each tasks.filter(item => item.id !== draft.original?.id) as task (task.id)}
            <label><input type="checkbox" name={'dep'+task.id} disabled={busy || !!draft.original} value={task.id} bind:group={draft.dependencies} /><span>#{task.external_issue_key || task.id.slice(-8)} · {task.title}</span></label>
          {:else}{en ? 'No dependencies' : 'Tanpa dependensi'}{/each}
        </div>
      </details>
      <hr /><h3>{en ? 'Assignment' : 'Penugasan'}</h3>
      <div class="od-grid two g12">{@render unavailable('agent','Agent')}{@render unavailable('model','Model')}</div>
      {@render unavailable('skill','Skill','text')}
      <div class="od-grid two g12">
        {@render unavailable('budget',en ? 'Budget (USD)' : 'Anggaran (USD)','number')}
        {@render unavailable('effort',en ? 'Estimated hours' : 'Estimasi jam','number')}
      </div>
      <div class="notice neutral od-row-top"><Icon name="info" size={18} /><div class="od-fill">{en ? 'Local draft only. No GitHub issue or agent run will be created.' : 'Hanya draf lokal. Tidak membuat issue GitHub atau menjalankan agent.'}</div></div>
    </div>
  </div>
  <div class="dialog-foot">
    <button type="button" class="btn secondary" disabled={busy} on:click={close}><span>{en ? 'Cancel' : 'Batal'}</span></button>
    <button type="button" class="btn primary" disabled={busy || taskState !== 'ready'} on:click={save}><Icon name={draft.original ? 'check' : 'plus'} /><span>{draft.original ? (en ? 'Save' : 'Simpan') : en ? 'Create task' : 'Buat tugas'}</span></button>
  </div>
</dialog>
