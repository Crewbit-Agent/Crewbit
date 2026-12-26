<script lang="ts">
  // Crewbit-native confirmation modal (replaces window.confirm in integration flows). Promise based: `ask()` resolves
  // true only on the explicit confirm button; Cancel, the close X, Escape and backdrop-less dismissal resolve false.
  import DialogClose from './DialogClose.svelte';
  export let en=true;
  let dialog:HTMLDialogElement, cancelBtn:HTMLButtonElement;
  let title='', lines:string[]=[], rows:Array<[string,string]>=[], confirmLabel='', danger=false;
  let pending:((v:boolean)=>void)|undefined;
  let action:(()=>Promise<void>)|undefined, busyLabel='', running=false, err='';
  export function ask(o:{title:string;lines?:string[];rows?:Array<[string,string]>;confirm:string;danger?:boolean;action?:()=>Promise<void>;busyLabel?:string}):Promise<boolean>{
    action=o.action;busyLabel=o.busyLabel??'';running=false;err='';
    title=o.title;lines=o.lines??[];rows=o.rows??[];confirmLabel=o.confirm;danger=!!o.danger;
    pending?.(false);
    return new Promise(resolve=>{
      pending=resolve;
      dialog.showModal();
      queueMicrotask(()=>cancelBtn?.focus()); // the safe choice is focused first
    });
  }
  function submit(){
    if(running)return;
    if(!action){settle(true);return;}
    running=true;err='';
    action().then(()=>{running=false;settle(true);},(e:unknown)=>{running=false;err=e instanceof Error?e.message:String(e);});
  }
  function settle(v:boolean){const p=pending;pending=undefined;if(dialog.open)dialog.close();p?.(v);}
</script>
<dialog class="confirm-dialog" bind:this={dialog} aria-labelledby="confirm-title" on:close={()=>settle(false)} on:cancel={e=>{if(running)e.preventDefault();}}>
  <div class="dialog-head od-row g12"><h2 id="confirm-title">{title}</h2><DialogClose {en}/></div>
  <div class="dialog-body"><div class="od-stack g12">
    {#each lines as l (l)}<p class="muted">{l}</p>{/each}
    {#if err}<p role="alert" class="confirm-error" data-confirm-error>{err}</p>{/if}
    {#if rows.length}<dl class="ig-confirm-rows">{#each rows as [k,v] (k)}<dt>{k}</dt><dd data-confirm-row={k}>{v}</dd>{/each}</dl>{/if}
  </div></div>
  <div class="dialog-foot">
    <button type="button" class="btn secondary" data-action="confirmCancel" bind:this={cancelBtn} disabled={running} on:click={()=>settle(false)}>{en?'Cancel':'Batal'}</button>
    <button type="button" class={'btn '+(danger?'secondary danger':'primary')} data-action="confirmOk" disabled={running} aria-busy={running} on:click={submit}>{running&&busyLabel?busyLabel:confirmLabel}</button>
  </div>
</dialog>
