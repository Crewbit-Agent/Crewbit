<script lang="ts">
  import AuthIcon from './AuthIcon.svelte';
  export let kind: 'setup' | 'login';
  export let locale: 'en' | 'id';
  export let theme: 'dark' | 'light';
  export let toggleLocale: () => void;
  export let toggleTheme: () => void;
  export let submit: (value: string) => Promise<void>;
  export let busy: boolean;
  export let notice: string;
  export let error: string;

  let values: Record<string,string> = {};
  let visible: Record<string,boolean> = {};
  let mismatch = false;
  $: en = locale === 'en';
  $: setup = kind === 'setup';
  $: slots = setup ? ['next','confirm'] : ['password'];

  async function send() {
    if (busy) return;
    mismatch = setup && values.next !== values.confirm;
    if (mismatch) {
      document.getElementById('auth-setup-confirm')?.focus();
      return;
    }
    visible = {};
    const value = values[slots[0]!] ?? '';
    values = {};
    await submit(value);
  }
</script>

<main id="auth-view" class="cb-auth-page">
  <div class="cb-auth-wrap">
    <section class="panel cb-auth-card" aria-labelledby="auth-heading">
      <span class="brand" role="img" aria-label="Crewbit">
        <img class="od-media" width="2172" height="724" alt="" src="/Crewbit-Logo.png" />
        <img class="od-media inverse" width="2172" height="724" alt="" src="/Crewbit-Logo.png" />
      </span>
      <div class="cb-auth-intro">
        <h1 id="auth-heading" tabindex="-1">{setup ? (en ? 'Set a new password' : 'Atur password baru') : (en ? 'Sign in to Crewbit' : 'Masuk ke Crewbit')}</h1>
        <p>{setup ? (en ? 'Create the workspace owner password.' : 'Buat password pemilik ruang kerja.') : (en ? 'Enter the workspace owner password to continue.' : 'Masukkan password pemilik ruang kerja untuk melanjutkan.')}</p>
      </div>
      {#if notice}<div role="status">{notice}</div>{/if}
      <div data-auth-mount>
        <form class="cb-auth-form" method="post" on:submit|preventDefault={send}>
          <p class="notice danger cb-auth-feedback" data-auth-feedback role="alert" hidden={!error}>{error}</p>
          {#each slots as slot (slot)}
            {@const id = 'auth-' + kind + '-' + slot}
            {@const invalid = mismatch && slot === 'confirm'}
            {@const title = slot === 'next' ? (en ? 'New password' : 'Password baru') : slot === 'confirm' ? (en ? 'Confirm new password' : 'Konfirmasi password baru') : 'Password'}
            <div class="field od-field">
              <label for={id}>{title}</label>
              <div class="cb-auth-input">
                <input type={visible[slot] ? 'text' : 'password'} {id} data-auth-field={slot}
                  autocomplete={setup ? 'new-password' : 'current-password'} autocapitalize="none" spellcheck="false"
                  required minlength={setup ? 15 : undefined} aria-invalid={invalid}
                  aria-describedby={id+'-error'+(slot === 'next' ? ' '+id+'-hint' : '')}
                  bind:value={values[slot]} on:input={() => mismatch = false} disabled={busy} />
                <button type="button" class="ib" data-auth-visibility={slot} aria-controls={id}
                  aria-label={(visible[slot] ? (en ? 'Hide' : 'Sembunyikan') : (en ? 'Show' : 'Tampilkan'))+' '+title}
                  on:click={() => visible[slot] = !visible[slot]}>
                  <AuthIcon name={visible[slot] ? 'eye-off' : 'eye'} size={19} />
                </button>
              </div>
              {#if slot === 'next'}<small id={id+'-hint'} data-auth-policy>{en ? 'Use 15–128 characters. Spaces and long passphrases are welcome.' : 'Gunakan 15–128 karakter. Spasi dan frasa sandi panjang boleh digunakan.'}</small>{/if}
              <small id={id+'-error'} data-auth-error={slot} class="field-error" hidden={!invalid}>{invalid ? (en ? 'Passwords do not match.' : 'Password tidak cocok.') : ''}</small>
            </div>
          {/each}
          <button type="submit" class="btn primary cb-auth-submit" data-auth-submit disabled={busy}>
            <AuthIcon name={busy ? 'loader-circle' : setup ? 'check' : 'arrow-right'} />
            <span>{busy ? (en ? 'Processing…' : 'Memproses…') : setup ? (en ? 'Save password' : 'Simpan password') : (en ? 'Sign in' : 'Masuk')}</span>
          </button>
        </form>
      </div>
    </section>
    <div class="cb-auth-prefs">
      <div class="segments" role="group" aria-label={en ? 'Theme' : 'Tema'}>
        {#each ['dark','light'] as mode (mode)}
          {@const name = mode === 'dark' ? (en ? 'Dark' : 'Gelap') : (en ? 'Light' : 'Terang')}
          <button type="button" data-action="authTheme" data-value={mode} title={name} aria-pressed={theme === mode} on:click={() => theme !== mode && toggleTheme()}>
            <AuthIcon name={mode === 'dark' ? 'moon' : 'sun'} /><span>{name}</span>
          </button>
        {/each}
      </div>
      <div class="segments" role="group" aria-label={en ? 'Language' : 'Bahasa'}>
        {#each ['en','id'] as lang (lang)}
          <button type="button" data-action="authLocale" data-value={lang} title={lang === 'en' ? 'English' : 'Bahasa Indonesia'} aria-pressed={locale === lang} on:click={() => locale !== lang && toggleLocale()}><span>{lang.toUpperCase()}</span></button>
        {/each}
      </div>
    </div>
  </div>
</main>
