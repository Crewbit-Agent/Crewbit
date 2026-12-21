<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Icon from './Icon.svelte';
  import type { Project } from './lib/api/auth';
  import type { Draft } from './projects';

  export let draft: Draft;
  export let projects: Project[];
  export let locale: 'en' | 'id';
  export let theme: 'light' | 'dark';
  export let toggleLocale: () => void;
  export let toggleTheme: () => void;
  export let busy: boolean;
  export let error: string;
  export let submit: () => Promise<void>;
  export let cancel: () => void;
  let dialog: HTMLDialogElement;
  let warning = '';
  $: en = locale === 'en';
  $: steps = en ? ['Project brief','Starting point','Repository','Review setup'] : ['Ringkasan proyek','Titik awal','Repositori','Tinjau penyiapan'];
  $: output = en ? 'Default output language' : 'Bahasa keluaran default';
  $: name = en ? 'Project name' : 'Nama proyek';
  $: goal = en ? 'Objective' : 'Tujuan';
  $: blank = en ? 'Blank project' : 'Proyek kosong';
  $: defer = en ? 'Configure the repository after planning' : 'Konfigurasikan repositori setelah perencanaan';
  $: local = en ? 'Saved locally. No GitHub repository will be created.' : 'Disimpan secara lokal. Repositori GitHub tidak akan dibuat.';

  onMount(() => {
    dialog.showModal();
    focusStep();
  });
  function focusStep() {
    const body = dialog.querySelector('.dialog-body')!;
    body.scrollTop = 0;
    (body.querySelector<HTMLElement>('input:not(:disabled)') ?? dialog.querySelector<HTMLElement>('h2'))?.focus();
  }
  async function move(delta:number) {
    if (busy) return;
    warning = '';
    if (delta > 0) {
      for (const field of dialog.querySelectorAll<HTMLInputElement|HTMLTextAreaElement>('input,textarea')) {
        if (!field.reportValidity()) return;
      }
      if (draft.step === 0) {
        if (!draft.name.trim() || !draft.goal.trim() || new TextEncoder().encode(draft.name.trim()).length > 200) {
          warning = en ? 'Check the project name and objective.' : 'Periksa nama dan tujuan proyek.';
          return;
        }
        if (projects.some(p => p.name.toLowerCase() === draft.name.trim().toLowerCase())) {
          warning = en ? 'Choose a different name. This project already exists.' : 'Pilih nama lain. Proyek ini sudah ada.';
          return;
        }
      }
      if (draft.step === 1 && !draft.slug) {
        draft.slug = draft.name.normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase()
          .replace(/[^a-z0-9]+/g,'-').slice(0,64).replace(/^-+|-+$/g,'');
        if (draft.slug.length < 3) draft.slug = draft.slug ? draft.slug+'-project' : 'new-project';
      }
      if (draft.step === 2 && projects.some(p => p.slug === draft.slug)) {
        warning = en ? 'This slug is already in use.' : 'Slug ini sudah digunakan.';
        return;
      }
      if (draft.step === 3) return submit();
    }
    draft.step += delta;
    await tick();
    focusStep();
  }
</script>

{#snippet pick(group:string,value:string,label:string,help:string,active=false)}
  <label class="pick-row">
    <input type="radio" name={group} {value} checked={active} disabled={!active} />
    <span class="od-field od-fill"><strong>{label}</strong><small>{help}</small></span>
  </label>
{/snippet}
{#snippet note()}
  <div class="notice neutral od-row-top"><Icon name="lock" size={18} /><div class="od-fill">{local}</div></div>
{/snippet}
<dialog class="wide full-mobile" aria-labelledby="wizard-title" bind:this={dialog}
  on:cancel|preventDefault={() => { if (!busy) cancel(); }}
  on:keydown={e => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.stopPropagation(); e.preventDefault(); }
    if (e.key === 'Enter' && e.target instanceof HTMLInputElement && !e.isComposing) { e.preventDefault(); void move(1); }
  }}>
  <div class="dialog-head">
    <h2 id="wizard-title" tabindex="-1">{en ? 'New project' : 'Proyek baru'}</h2>
    <button type="button" class="ib" aria-label={en ? 'Switch theme' : 'Ganti tema'} on:click={toggleTheme}><Icon name={theme === 'dark' ? 'sun' : 'moon'} size={19} /></button>
    <button type="button" class="lang-direct" aria-label={en ? 'EN · Switch to Bahasa Indonesia' : 'ID · Ganti ke English'} on:click={toggleLocale}><Icon name="globe" size={16} />{locale.toUpperCase()}</button>
    <button type="button" class="ib" aria-label={en ? 'Close' : 'Tutup'} disabled={busy} on:click={cancel}><Icon name="x" size={19} /></button>
  </div>
  <div class="dialog-body">
    <div class="form-error" role="alert" hidden={!warning && !(draft.step === 3 && error)}>{warning || error}</div>
    <div class="od-stack g20">
      <div class="od-stack g8">
        <div class="od-row between"><h3>{steps[draft.step]}</h3><small>{draft.step+1} / 4</small></div>
        <div class="progress split" role="progressbar" aria-label={en ? 'Project setup' : 'Penyiapan proyek'} aria-valuemin="0" aria-valuemax="4" aria-valuenow={draft.step+1}>
          {#each [0,1,2,3] as i (i)}<i class:done={i <= draft.step}></i>{/each}
        </div>
      </div>
      <div class="od-stack {draft.step === 1 ? 'g12' : 'g16'}">
        {#if draft.step === 0}
          <div class="od-field field">
            <label for="field-name">{name} <span class="required">*</span></label>
            <input name="name" id="field-name" required maxlength="80" data-initial placeholder="AI Router" bind:value={draft.name} on:input={() => draft.slug = ''} />
          </div>
          {#each ['description','goal','constraints'] as key (key)}
            <div class="od-field field">
              <label for={'field-'+key}>{key === 'goal' ? goal : key === 'description' ? (en ? 'Description' : 'Deskripsi') : (en ? 'Constraints' : 'Batasan')}{#if key === 'goal'} <span class="required">*</span>{/if}</label>
              <textarea name={key} id={'field-'+key} required={key === 'goal'} rows="2" maxlength={key === 'description' ? 400 : 360} bind:value={draft[key as 'description'|'goal'|'constraints']}></textarea>
            </div>
          {/each}
          <div class="od-field field">
            <label for="field-output">{output}</label>
            <select id="field-output" name="output" aria-describedby="hint-output" bind:value={draft.output}><option value="en">English</option><option value="id">Bahasa Indonesia</option></select>
            <small id="hint-output">{en ? 'Applies to new generated content only.' : 'Hanya berlaku untuk konten baru yang dihasilkan.'}</small>
          </div>
        {:else if draft.step === 1}
          {@render pick('origin','blank',blank,en ? 'Start with a clean workspace.' : 'Mulai dengan ruang kerja kosong.',true)}
          {@render pick('origin','template','Template',en ? 'Unavailable' : 'Tidak tersedia')}
          {@render pick('origin','history',en ? 'Previous project' : 'Proyek terdahulu',en ? 'Source project' : 'Proyek sumber')}
          <div class="od-field field">
            <label for="field-knowledgeId">{en ? 'Validated global note' : 'Catatan global tervalidasi'}</label>
            <select id="field-knowledgeId" name="knowledgeId" disabled><option value="">{en ? 'None' : 'Tidak ada'}</option></select>
          </div>
        {:else if draft.step === 2}
          {@render pick('mode','new',en ? 'New private repository' : 'Repositori privat baru','main · development')}
          {@render pick('mode','existing',en ? 'Connect an existing repository' : 'Hubungkan repositori yang ada',en ? 'Unavailable' : 'Tidak tersedia')}
          {@render pick('mode','defer',defer,en ? 'Draft the PRD, prototype and task plan first; provision the repository from Repository.' : 'Susun PRD, prototipe, dan rencana tugas dahulu; siapkan repo dari halaman Repositori.',true)}
          <div class="od-field field"><label for="field-owner">{en ? 'GitHub owner' : 'Pemilik GitHub'}</label><select disabled id="field-owner"><option>—</option></select></div>
          <div class="od-field field">
            <label for="field-repo">{en ? 'Local project slug' : 'Slug proyek lokal'} <span class="required">*</span></label>
            <input name="repo" id="field-repo" required maxlength="64" pattern={/^[a-z0-9](?:[a-z0-9]|-){1,62}[a-z0-9]$/.source} bind:value={draft.slug} />
          </div>
          {@render note()}
        {:else}
          <dl>
            <div class="pair"><dt>{name}</dt><dd>{draft.name}</dd></div>
            <div class="pair"><dt>{goal}</dt><dd>{draft.goal}</dd></div>
            <div class="pair"><dt>{steps[1]}</dt><dd>{blank}</dd></div>
            <div class="pair"><dt>{steps[2]}</dt><dd>{defer}</dd></div>
            <div class="pair"><dt>Slug</dt><dd><code>{draft.slug}</code></dd></div>
            <div class="pair"><dt>{output}</dt><dd>{draft.output === 'id' ? 'Bahasa Indonesia' : 'English'}</dd></div>
          </dl>
          {@render note()}
        {/if}
      </div>
    </div>
  </div>
  <div class="dialog-foot">
    <button type="button" class="btn quiet" disabled={busy} on:click={() => draft.step ? move(-1) : cancel()}>
      {#if draft.step}<Icon name="arrow-left" />{/if}<span>{draft.step ? (en ? 'Back' : 'Kembali') : (en ? 'Cancel' : 'Batal')}</span>
    </button>
    <button type="button" class="btn primary" disabled={busy} on:click={() => move(1)}>
      <Icon name={busy ? 'loader-circle' : draft.step === 3 ? 'plus' : 'arrow-right'} /><span>{draft.step === 3 ? (en ? 'Create project' : 'Buat proyek') : (en ? 'Next' : 'Berikutnya')}</span>
    </button>
  </div>
</dialog>
