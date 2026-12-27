<script lang="ts">
  // Searchable multi-select for Crew Member Skills (#186). Selection is by stable Skill id; the registry is never changed
  // here. Disabled Skills are not offered, but an existing assignment stays visible (and removable) with its real state.
  import Icon from './Icon.svelte';
  import SkillIcon from './SkillIcon.svelte';
  import {categoryLabel,originLabel} from './lib/skills/skills';
  import type {SkillSummary} from './lib/api/skills';
  export let catalog:SkillSummary[]=[];
  export let picked:Set<string>=new Set();
  export let en=true;
  export let disabled=false;
  let q='',origin='',category='';
  const ORIGINS:[string,string,string][]=[['','All','Semua'],['builtin','Built-in','Bawaan'],['imported','Imported','Impor'],['custom','Custom','Kustom']];
  const toggle=(id:string)=>{const s=new Set(picked);if(s.has(id))s.delete(id);else s.add(id);picked=s;};
  $: offered=catalog.filter(s=>s.enabled||picked.has(s.id));
  $: twins=(()=>{const n:Record<string,number>={};for(const s of catalog)n[s.name.toLowerCase()]=(n[s.name.toLowerCase()]??0)+1;return n;})();
  const dupOf=(t:Record<string,number>,s:SkillSummary)=>(t[s.name.toLowerCase()]??0)>1;
  $: counts=Object.fromEntries(ORIGINS.map(([k])=>[k,offered.filter(s=>!k||s.origin===k).length]));
  $: categories=[...new Set(offered.map(s=>s.category))].sort();
  $: needle=q.trim().toLowerCase();
  $: shown=offered.filter(s=>(!origin||s.origin===origin)&&(!category||s.category===category)
    &&(!needle||[s.name,s.description,s.category,categoryLabel(s.category,en),originLabel(s.origin,en),s.slug].join(' ').toLowerCase().includes(needle)));
  $: chosen=catalog.filter(s=>picked.has(s.id));
  const sub=(s:SkillSummary)=>categoryLabel(s.category,en)+' · '+originLabel(s.origin,en);
</script>
<div class="cr-skills" data-field="skills">
  <div class="cr-skill-head"><span id="cr-skill-label"><b>Skills</b></span><span class="small muted" role="status" aria-live="polite" data-crew-skill-count>{picked.size} {en?'selected':'dipilih'}</span></div>
  {#if chosen.length}
    <ul class="cr-chips" aria-label={en?'Selected Skills':'Skill terpilih'} data-crew-selected>
      {#each chosen as s (s.id)}
        <li class="cr-chip" class:cr-off={!s.enabled}><span>{s.name}{#if dupOf(twins,s)} <small>· {originLabel(s.origin,en)}</small>{/if}{#if !s.enabled} <small>· {en?'Disabled':'Nonaktif'}</small>{/if}</span>
          <button type="button" class="cr-chip-x" {disabled} data-action="crSkillRemove" data-skill={s.slug} aria-label={(en?'Remove from this Crew Member: ':'Lepas dari Crew Member ini: ')+s.name} on:click={()=>toggle(s.id)}><Icon name="x" size={13}/></button></li>
      {/each}
    </ul>
  {/if}
  <div class="aw-status-strip cr-origins" role="group" aria-label={en?'Skill origin':'Asal Skill'}>
    {#each ORIGINS as [key,enL,idL] (key)}<button type="button" class="aw-stat-chip" class:on={origin===key} aria-pressed={origin===key} data-action="crSkillOrigin" data-value={key||'all'} on:click={()=>origin=key}><span>{en?enL:idL}</span><b class="num">{counts[key]}</b></button>{/each}
  </div>
  <div class="cr-skill-tools">
    <label class="search"><Icon name="search" size={16}/><span class="sr">{en?'Search Skills':'Cari Skill'}</span><input type="search" id="cr-skill-query" placeholder={en?'Search Skills':'Cari Skill'} autocomplete="off" bind:value={q}/>
      {#if q}<button type="button" class="ib compact cr-clear" aria-label={en?'Clear search':'Hapus pencarian'} on:click={()=>q=''}><Icon name="x" size={14}/></button>{/if}</label>
    <label class="drop"><Icon name="layers" size={16}/><span class="sr">{en?'Category':'Kategori'}</span><select id="cr-skill-category" bind:value={category}><option value="">{en?'All categories':'Semua kategori'}</option>{#each categories as c (c)}<option value={c}>{categoryLabel(c,en)}</option>{/each}</select></label>
  </div>
  <div class="cr-skill-list" role="group" aria-labelledby="cr-skill-label" data-crew-skill-list>
    {#each shown as s (s.id)}
      <label class="cr-skill" class:on={picked.has(s.id)} class:cr-off={!s.enabled} data-skill-row={s.slug}>
        <span class="cr-skill-icon"><SkillIcon slug={s.slug} category={s.category} size={22}/></span>
        <span class="cr-skill-text"><b>{s.name}</b><small>{sub(s)}{#if dupOf(twins,s)} · <code>{s.slug}</code>{/if}{#if !s.enabled} · {en?'Disabled — remove to unassign':'Nonaktif — lepas untuk membatalkan'}{/if}</small></span>
        <input type="checkbox" data-crew-skill={s.slug} data-skill-id={s.id} checked={picked.has(s.id)} {disabled} on:change={()=>toggle(s.id)}/>
      </label>
    {:else}
      <p class="muted cr-skill-empty" role="status">{en?'No Skills match.':'Tidak ada Skill yang cocok.'}</p>
    {/each}
  </div>
</div>
