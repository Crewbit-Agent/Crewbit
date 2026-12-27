<script lang="ts">
  import Req from './Req.svelte';
  import Icon from './Icon.svelte';
  import AuthIcon from './AuthIcon.svelte';
  import {changePassword,hasSessionToken} from './lib/api/auth';
  export let en:boolean;
  export let navigate:(key:string)=>void;
  export let signOut:()=>Promise<void>;
  export let passwordChanged:()=>void;
  export let reauth:()=>void;
  let authorized=hasSessionToken();
  const slots=['current','next','confirm'];
  let values:Record<string,string>={}, visible:Record<string,boolean>={};
  let busy=false, mismatch=false, help=false, error='';
  async function send(){
    if(busy)return;
    error='';
    mismatch=values.next!==values.confirm;
    if(mismatch){
      document.getElementById('auth-change-confirm')?.focus();
      return;
    }
    if(!hasSessionToken()){reauth();return;}
    busy=true;
    visible={};
    try{
      const result=changePassword(values.current??'',values.next??'');
      values={};
      await result;
      passwordChanged();
    }catch{
      authorized=hasSessionToken();
      error=en?'Could not confirm the change. Check your password and session.':'Perubahan tidak dapat dikonfirmasi. Periksa password dan sesi Anda.';
    }finally{busy=false;}
  }
</script>
<section class="panel box sys-section od-stack g16">
  <div class="od-cluster between"><h2 class="od-row g8"><Icon name="key-round"/><span>{en?'Change password':'Ubah password'}</span></h2></div>
  <p class="muted">{en?'Saving a new password ends all user sessions.':'Menyimpan password baru mengakhiri semua sesi pengguna.'}</p>
  {#if !authorized}
    <button class="btn secondary" on:click={reauth}>{en?'Sign in again to change password or sign out':'Masuk kembali untuk mengubah password atau keluar'}</button>
  {:else}
    <div id="auth-settings-form" class="cb-auth-settings">
        <form class="cb-auth-form" method="post" on:submit|preventDefault={send}>
          <p class="notice danger cb-auth-feedback" data-auth-feedback role="alert" hidden={!error}>{error}</p>
          {#each slots as slot (slot)}
            {@const id = 'auth-change-' + slot}
            {@const invalid = mismatch && slot === 'confirm'}
            {@const title = slot === 'next' ? (en ? 'New password' : 'Password baru') : slot === 'confirm' ? (en ? 'Confirm new password' : 'Konfirmasi password baru') : (en?'Current password':'Password saat ini')}
            <div class="field od-field">
              <label for={id}>{title}<Req {en}/></label>
              <div class="cb-auth-input">
                <input type={visible[slot] ? 'text' : 'password'} {id} data-auth-field={slot}
                  autocomplete={slot!=='current' ? 'new-password' : 'current-password'} autocapitalize="none" spellcheck="false"
                  required minlength={slot!=='current' ? 15 : undefined} aria-invalid={invalid}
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
            <AuthIcon name={busy ? 'loader-circle' : 'check'} />
            <span>{busy ? (en ? 'Processing…' : 'Memproses…') : (en ? 'Save password' : 'Simpan password')}</span>
          </button>
        </form>
    </div>
  {/if}
  <div class="od-cluster"><button class="btn text-link" data-action="authRecoveryHelp" aria-expanded={help} on:click={()=>help=!help}><Icon name="life-buoy"/><span>{en?'Password recovery':'Pemulihan password'}</span></button></div>
  {#if help}<p>{en?'Run this command in the local server terminal:':'Jalankan perintah ini di terminal server lokal:'} <code>crewbit admin reset-password</code></p>{/if}
</section>
<section class="panel box sys-section od-stack g16">
  <div class="od-cluster between"><h2 class="od-row g8"><Icon name="users"/><span>{en?'Sessions':'Sesi'}</span></h2></div>
  <div class="od-cluster between"><div class="od-field g4"><strong>{en?'This browser · Workspace owner':'Browser ini · Pemilik ruang kerja'}</strong></div></div>
  <div class="od-cluster"><button class="btn secondary" data-action="authSignOut" disabled={busy||!authorized} on:click={signOut}><Icon name="log-out"/><span>{en?'Sign out':'Keluar'}</span></button></div>
</section>
<section class="panel box sys-section od-stack g16">
  <div class="od-cluster between"><h2 class="od-row g8"><Icon name="lock"/><span>{en?'Credentials & permissions':'Kredensial & izin'}</span></h2></div>
  <p>{en?'Credential management unavailable.':'Pengelolaan kredensial belum tersedia.'}</p>
  <button class="btn secondary" data-action="route" data-value="integrations" on:click={()=>navigate('integrations')}><Icon name="plug"/><span>{en?'Integrations':'Integrasi'}</span></button>
</section>
<section class="panel box sys-section od-stack g16">
  <div class="od-cluster between"><h2 class="od-row g8"><Icon name="history"/><span>{en?'Audit history':'Riwayat audit'}</span></h2></div>
  <p>{en?'Unavailable':'Belum tersedia'}</p>
</section>
