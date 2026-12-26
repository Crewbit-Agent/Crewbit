<script lang="ts">
  // Setup / edit dialogs for Integrations (T20). The chooser is only used by the global "Set up integration"
  // button; a card opens its own dedicated dialog directly, so the integration type is never editable inside a form.
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import {tick} from 'svelte';
  import {forms,initialValues,validate,payload,secretRequired,visible,type FieldDef,type Values} from './integrationForms';
  import {probeError,unsupportedReason} from './integrationCatalog';
  import {AuthApiError,createIntegration,updateIntegration,rotateIntegrationSecret,type Integration} from './lib/api/auth';
  type Card={id:string;name:string;glyph:string;logo?:{file:string;kind:string};setup:boolean;unsupported?:string};
  export let en=true;
  export let cards:readonly Card[]=[];
  export let saved:(i:Integration)=>void;
  export let reload:()=>Promise<void>;
  export let signedIn:()=>boolean;
  export let reauth:()=>void;
  let chooser:HTMLDialogElement, dialog:HTMLDialogElement;
  let kind='', existing:Integration|undefined, values:Values={}, errors:Record<string,string>={}, formError='', busy=false;
  let reveal:Record<string,boolean>={};
  $: card=cards.find(c=>c.id===kind);
  $: def=forms[kind];
  $: hasSecret=!!existing?.has_secret;
  $: editing=!!existing;
  $: needsSecret=secretRequired(kind,values);
  // Unauthenticated access is only ever offered together with the private-endpoint option.
  $: if(values.allow_unauthenticated===true&&values.allow_local!==true)values.allow_unauthenticated=false;
  // `en` is an explicit argument, so every use re-renders when the language changes while a dialog stays mounted.
  const tr=(pair:readonly [string,string],english:boolean)=>pair[english?0:1];
  export function choose(){
    if(!signedIn()){reauth();return;}
    chooser.showModal();
  }
  export function open(id:string,inst?:Integration){
    if(!signedIn()){reauth();return;}
    // Always start from this integration's own values; nothing from a previous dialog survives.
    kind=id;existing=inst;values=initialValues(id,inst);errors={};formError='';errorSource='';reveal={};busy=false;
    chooser?.close();
    dialog.showModal();
  }
  let errorSource:'client'|'server'|''='';
  /** Move focus to the first field flagged invalid so keyboard and screen-reader users land on the problem. */
  async function focusFirstInvalid(){
    await tick();
    dialog?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }
  function wipe(){values={};reveal={};}
  function message(e:unknown){
    if(e instanceof AuthApiError){
      const fe=e.problem?.field_errors??[];
      errors=Object.fromEntries(fe.map(f=>[f.field==='base_url'||f.field==='url'?f.field:f.field,
        probeError(f.code,en)||(f.code==='REQUIRED'?(en?'This field is required.':'Kolom ini wajib diisi.'):f.code)]));
      if(fe.some(f=>f.code==='SECRET_STORE_UNAVAILABLE'))return probeError('SECRET_STORE_UNAVAILABLE',en);
      if(e.status===409)return probeError('STALE_REVISION',en);
      if(e.status===401||e.status===403)return en?'Sign in again to save.':'Masuk kembali untuk menyimpan.';
      if(fe.length){
        // Fields this form does not render would otherwise fail silently: name them in the banner.
        const shown=new Set((def?.fields??[]).map(x=>x.key));
        const extra=fe.filter(f=>!shown.has(f.field)).map(f=>f.field+' — '+(probeError(f.code,en)||f.code));
        errorSource='server';
        return (en?'The server rejected some fields.':'Server menolak beberapa kolom.')+(extra.length?' '+extra.join('; ')+'.':'');
      }
    }
    return en?'Request failed. Reload to check the current state.':'Permintaan gagal. Muat ulang untuk memeriksa status.';
  }
  async function submit(){
    if(busy)return;
    if(!signedIn()){dialog.close();reauth();return;}
    errors=validate(kind,values,en,hasSecret);
    if(Object.keys(errors).length){errorSource='client';formError=en?'Check the highlighted fields.':'Periksa kolom yang ditandai.';focusFirstInvalid();return;}
    busy=true;formError='';errorSource='';
    try{
      const p=payload(kind,values);
      let next:Integration;
      if(existing){
        next=await updateIntegration(existing.id,{name:p.name,config:p.config,config_revision:existing.config_revision});
        if(p.secret)next=await rotateIntegrationSecret(existing.id,p.secret,next.secret_version??undefined);
      }else next=await createIntegration({kind,name:p.name,config:p.config,secret:p.secret});
      saved(next);
      wipe();dialog.close();
    }catch(e){formError=message(e);await reload();focusFirstInvalid();}
    finally{for(const f of def?.fields??[])if(f.target==='secret'&&values[f.key])values[f.key]='';busy=false;}
  }
  function onClose(){wipe();errors={};formError='';errorSource='';existing=undefined;}
  const id=(f:FieldDef)=>'ig-form-'+f.key.replace(/_/g,'-');
</script>

<dialog class="wide full-mobile" bind:this={chooser} aria-labelledby="ig-choose-title">
  <div class="dialog-head"><h2 id="ig-choose-title">{en?'Set up integration':'Siapkan integrasi'}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g12">
    <p class="muted">{en?'Choose the integration to configure.':'Pilih integrasi yang akan dikonfigurasi.'}</p>
    {#each cards.filter(c=>c.setup) as c (c.id)}
      <button type="button" class="btn secondary od-row g12 ig-choice" data-action="igChoose" data-value={c.id} on:click={()=>open(c.id)}>
        <span class="tile-icon sys-card-glyph neutral">{#if c.logo}<span class={'brand-logo '+c.logo.kind+' brand-'+c.logo.file} aria-hidden="true"></span>{:else}<Icon name={c.glyph} size={20}/>{/if}</span>
        <span>{c.name}</span>
      </button>
    {/each}
    {#each cards.filter(c=>!c.setup&&c.unsupported) as c (c.id)}
      <p class="muted od-row g12" data-integration-unsupported={c.unsupported}><b>{c.name}</b> · {unsupportedReason(c.unsupported,en)}</p>
    {/each}
  </div></div>
  <div class="dialog-foot"><button type="button" class="btn secondary" on:click={()=>chooser.close()}>{en?'Cancel':'Batal'}</button></div>
</dialog>

<dialog class="wide full-mobile" bind:this={dialog} aria-labelledby="ig-form-title" on:close={onClose} on:cancel={e=>{if(busy)e.preventDefault();}}>
  <div class="dialog-head od-row g12">
    {#if card}<span class="tile-icon sys-card-glyph neutral" data-ig-form-logo>{#if card.logo}<span class={'brand-logo '+card.logo.kind+' brand-'+card.logo.file} aria-hidden="true"></span>{:else}<Icon name={card.glyph} size={22}/>{/if}</span>{/if}
    <h2 id="ig-form-title" data-ig-form-kind={kind}>{editing?(en?'Edit ':'Sunting '):(en?'Set up ':'Siapkan ')}{card?.name??''}</h2>
    <DialogClose {en} disabled={busy}/>
  </div>
  <form on:submit|preventDefault={submit} autocomplete="off" novalidate>
    <div class="dialog-body"><div class="od-stack g16">
      {#if formError}<p class="notice danger" role="alert" data-ig-form-error data-ig-error-source={errorSource}>{formError}</p>{/if}
      {#if def?.intro}<p class="muted">{tr(def.intro,en)}</p>{/if}
      {#each (def?.fields??[]).filter(x=>visible(x,values)) as f (kind+':'+f.key)}
        {@const bad=errors[f.key]}
        {@const mandatory=f.target==='secret'?needsSecret&&!hasSecret:!!f.required}
        {#if f.type==='checkbox'}
          <div class="od-field field ig-check">
            <label class="od-row g8"><input id={id(f)} type="checkbox" disabled={busy||(!!f.enabledBy&&values[f.enabledBy]!==true)} bind:checked={values[f.key] as boolean} aria-invalid={!!bad} aria-describedby={bad?id(f)+'-err':undefined}/><span>{tr(f.label,en)}</span></label>
            {#if f.hint}<small>{tr(f.hint,en)}</small>{/if}
            {#if bad}<small class="err" id={id(f)+'-err'} role="alert" data-ig-field-error={f.key}>{bad}</small>{/if}
          </div>
        {:else}
          <div class="od-field field">
            <label for={id(f)}>{tr(f.label,en)}{#if mandatory}<span class="req" aria-hidden="true">&nbsp;*</span><span class="sr">{en?' (required)':' (wajib)'}</span>{/if}</label>
            {#if f.type==='select'}
              <select id={id(f)} disabled={busy} bind:value={values[f.key]} aria-invalid={!!bad}>{#each f.options??[] as o (o[0])}<option value={o[0]}>{tr(o[1],en)}</option>{/each}</select>
            {:else if f.type==='textarea'}
              <textarea id={id(f)} rows={f.rows??3} disabled={busy} bind:value={values[f.key]} aria-invalid={!!bad} aria-required={mandatory} autocomplete="off" spellcheck="false" aria-describedby={id(f)+'-hint'} placeholder={f.target==='secret'&&hasSecret?(en?'Stored — leave empty to keep':'Tersimpan — kosongkan untuk mempertahankan'):''}></textarea>
            {:else if f.type==='password'}
              <div class="od-row g8 ig-secret">
                <input id={id(f)} type={reveal[f.key]?'text':'password'} autocomplete="new-password" spellcheck="false" maxlength="4096" disabled={busy} bind:value={values[f.key]} aria-invalid={!!bad} aria-required={mandatory} aria-describedby={id(f)+'-hint'} placeholder={hasSecret?(en?'Stored — leave empty to keep':'Tersimpan — kosongkan untuk mempertahankan'):''}/>
                <button type="button" class="ib" data-action="igReveal" aria-pressed={!!reveal[f.key]} aria-label={reveal[f.key]?(en?'Hide credential':'Sembunyikan kredensial'):(en?'Show credential':'Tampilkan kredensial')} on:click={()=>reveal={...reveal,[f.key]:!reveal[f.key]}}><Icon name={reveal[f.key]?'eye-off':'eye'}/></button>
              </div>
            {:else}
              <input id={id(f)} type={f.type==='url'?'text':'text'} inputmode={f.type==='url'?'url':undefined} autocapitalize="off" spellcheck="false" maxlength="512" disabled={busy} bind:value={values[f.key]} aria-invalid={!!bad} aria-required={mandatory} aria-describedby={id(f)+'-hint'}/>
            {/if}
            <small id={id(f)+'-hint'}>{#if f.example}{en?'Example':'Contoh'}: <code>{f.example}</code>.&nbsp;{/if}{#if f.hint}{tr(f.hint,en)}{:else if f.target==='secret'}{en?'Stored encrypted on this server and never shown again.':'Disimpan terenkripsi di server ini dan tidak pernah ditampilkan lagi.'}{/if}</small>
            {#if bad}<small class="err" role="alert" data-ig-field-error={f.key}>{bad}</small>{/if}
          </div>
        {/if}
      {/each}
    </div></div>
    <div class="dialog-foot"><button type="button" class="btn secondary" disabled={busy} on:click={()=>dialog.close()}>{en?'Cancel':'Batal'}</button>
      <button class="btn primary" data-action="igSave" disabled={busy||!kind} aria-busy={busy}>{busy?(en?'Saving…':'Menyimpan…'):(en?'Save':'Simpan')}</button></div>
  </form>
</dialog>
