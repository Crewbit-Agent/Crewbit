<script lang="ts">
  import { tick } from 'svelte';
  import Icon from './Icon.svelte';
  import ProjectBadge from './ProjectBadge.svelte';
  import { stages } from './projects';
  import type { Project } from './lib/api/auth';

  export let projects: Project[];
  export let locale: 'en' | 'id';
  export let navigate: (key:string, project?:Project) => void;
  export let switchProject: (project:Project) => void;
  export let startProject: () => void;

  export let stage: Project['status'] | '' = '';
  let query = '', sort = 'recent', list = false, page = 1;
  let menu: Project | undefined;
  let trigger: HTMLButtonElement;
  let pop: HTMLDivElement;
  $: en = locale === 'en';
  $: search = en ? 'Search projects' : 'Cari proyek';
  $: create = en ? 'New project' : 'Proyek baru';
  $: verified = en ? 'Verified tasks' : 'Tugas terverifikasi';
  $: filtered = projects.filter(p => (!stage || p.status === stage) &&
    [p.name,p.slug,p.description].join(' ').toLowerCase().includes(query.trim().toLowerCase()))
    .sort((a,b) => sort === 'name' ? a.name.localeCompare(b.name,locale) : b.updated_at-a.updated_at);
  $: pages = Math.ceil(filtered.length/12);
  $: current = Math.min(page,pages);
  $: date = new Intl.DateTimeFormat(locale,{day:'numeric',month:'short',year:'numeric'});

  async function show(item:Project, button:HTMLButtonElement) {
    if (item === menu) { menu = undefined; return; }
    trigger = button;
    menu = item;
    await tick();
    const r = button.getBoundingClientRect();
    pop.style.left = Math.max(12,Math.min(innerWidth-pop.offsetWidth-12,r.left<innerWidth/2?r.left:r.right-pop.offsetWidth))+'px';
    pop.style.top = (r.bottom+8+pop.offsetHeight<innerHeight-12?r.bottom+8:Math.max(10,r.top-8-pop.offsetHeight))+'px';
    pop.querySelector('button')?.focus({preventScroll:true});
  }
</script>
<svelte:window on:keydown={e => { if (menu && e.key === 'Escape') { menu = undefined; trigger.focus(); } }}
  on:pointerdown={e => { if (menu && e.target instanceof Node && !pop.contains(e.target) && !trigger.contains(e.target)) menu = undefined; }}
  on:scroll={() => menu = undefined} on:resize={() => menu = undefined} />

{#snippet add()}
  <button type="button" class="btn primary" data-action="createProject" on:click={startProject}><Icon name="plus" /><span>{create}</span></button>
{/snippet}
<div class="page-heading od-row between wrap g16">
  <h1 tabindex="-1">{en ? 'Projects' : 'Proyek'}</h1>
  <div class="od-cluster g12">{@render add()}</div>
</div>
<div class="toolbar od-cluster g12">
  <label class="search">
    <Icon name="search" /><span class="sr">{search}</span>
    <input id="projects-q" type="search" placeholder={search} bind:value={query} autocomplete="off" on:input={() => page = 1} />
  </label>
  <label class="drop">
    <Icon name="list-filter" size={16} /><span class="sr">{en ? 'Project status' : 'Status proyek'}</span>
    <select id="projects-stage" bind:value={stage} on:change={() => page = 1} aria-label={en ? 'Project status' : 'Status proyek'}>
      <option value="">{en ? 'All statuses' : 'Semua status'}</option>
      {#each stages as entry (entry[0])}<option value={entry[0]}>{entry[en ? 3 : 4]}</option>{/each}
    </select><Icon name="chevron-down" size={14} />
  </label>
  <label class="drop">
    <Icon name="arrow-down-up" size={16} /><span class="sr">{en ? 'Sort' : 'Urutkan'}</span>
    <select id="projects-sort" bind:value={sort} on:change={() => page = 1} aria-label={en ? 'Sort' : 'Urutkan'}>
      <option value="recent">{en ? 'Last activity' : 'Aktivitas terakhir'}</option>
      <option value="name">{en ? 'Name A–Z' : 'Nama A–Z'}</option>
      <option value="progress" disabled>{en ? 'Most completed' : 'Paling banyak selesai'}</option>
    </select><Icon name="chevron-down" size={14} />
  </label>
  <span class="od-fill"></span>
  <div class="segments" role="group" aria-label={en ? 'Project view' : 'Tampilan proyek'}>
    {#each [false,true] as mode (mode)}
      {@const label = mode ? (en ? 'List' : 'Daftar') : (en ? 'Cards' : 'Kartu')}
      <button type="button" aria-label={label} title={label} aria-pressed={list === mode} on:click={() => list = mode}>
        <Icon name={mode ? 'list' : 'layout-grid'} /><span>{label}</span>
      </button>
    {/each}
  </div>
</div>
<div id="project-results" aria-live="polite">
  {#if !filtered.length}
    <div class="empty">
      <span class="tile-icon neutral"><Icon name="folder" size={22} /></span>
      {#if projects.length}
        <h3 aria-level="2">{en ? 'No results' : 'Tidak ada hasil'}</h3>
        <p>{en ? 'Try another search or clear the filters.' : 'Coba pencarian lain atau hapus filter.'}</p>
        <button class="btn secondary" type="button" on:click={() => { query = stage = ''; page = 1; }}>
          <Icon name="rotate-ccw" /><span>{en ? 'Clear filters' : 'Hapus filter'}</span>
        </button>
      {:else}
        <h3 aria-level="2">{en ? 'Create your first project' : 'Buat proyek pertama Anda'}</h3>
        <p>{en ? 'Start with a clean workspace.' : 'Mulai dengan ruang kerja kosong.'}</p>
        {@render add()}
      {/if}
    </div>
  {:else}
    <div class="project-grid" class:list-mode={list}>
      {#each filtered.slice((current-1)*12,current*12) as p (p.id)}
        <article class="panel project-card" class:as-list={list}>
          <div class="od-row g12">
            <span class="tile-icon {p.status === 'active' ? 'mint' : p.status === 'planned' ? 'planned' : 'neutral'}"><Icon name={p.status === 'archived' ? 'archive' : 'boxes'} size={21} /></span>
            <div class="od-field od-fill">
              <button type="button" class="project-title" on:click={() => switchProject(p)}><span class="od-truncate">{p.name}</span></button>
              <ProjectBadge status={p.status} {en} />
            </div>
            <button type="button" class="ib compact" aria-label={(en ? 'Actions' : 'Aksi')+' · '+p.name} aria-expanded={menu === p} on:click={e => show(p,e.currentTarget)}><Icon name="ellipsis" size={19} /></button>
          </div>
          <p class="od-clamp-2 secondary-text">{p.description || p.name}</p>
          <div class="od-stack g8 project-progress">
            <div class="od-row between small"><span>{verified}</span><strong>—</strong></div>
            <div class="progress" role="progressbar" aria-label={verified}><i class="done" style:width="0%"></i></div>
          </div>
          <div class="od-stack g8 proj-meta">
            <button type="button" class="repo-link muted" on:click={() => navigate('repository',p)}><Icon name="git-branch" size={15} /><span class="od-truncate">{p.slug} · {p.scm_state}</span></button>
            <span class="meta">{date.format(p.updated_at)}</span>
          </div>
          {#if p.template_origin}<small class="meta origin">{p.template_origin}</small>{/if}
        </article>
      {/each}
    </div>
    {#if pages > 1}
      <div class="od-row center">
        <button type="button" class="ib" disabled={current === 1} aria-label={en ? 'Back' : 'Kembali'} on:click={() => page = current-1}><Icon name="chevron-left" size={18} /></button>
        <span class="num small">{current} / {pages}</span>
        <button type="button" class="ib" disabled={current === pages} aria-label={en ? 'Next' : 'Berikutnya'} on:click={() => page = current+1}><Icon name="chevron-right" size={18} /></button>
      </div>
    {/if}
  {/if}
</div>
{#if menu}
  {@const item = menu}
  <div class="popover pop-project" bind:this={pop}>
    <div class="menu-label break">{item.name}</div>
    <button type="button" class="menu-item" on:click={() => switchProject(item)}><Icon name="arrow-up-right" /><span class="od-fill">{en ? 'Open project' : 'Buka proyek'}</span></button>
    <button type="button" class="menu-item" on:click={() => navigate('repository',item)}><Icon name="refresh-cw" /><span class="od-fill">{en ? 'Continue setup' : 'Lanjutkan penyiapan'}</span></button>
    {#if item.status !== 'archived'}<button type="button" class="menu-item" disabled><Icon name="pencil" /><span class="od-fill">{en ? 'Edit project' : 'Edit proyek'}</span></button>{/if}
    <button type="button" class="menu-item" disabled><Icon name="copy" /><span class="od-fill">{en ? 'Clone from template' : 'Salin dari template'}</span></button>
    <hr />
    <button type="button" class="menu-item" disabled><Icon name={item.status === 'archived' ? 'archive-restore' : 'archive'} /><span class="od-fill">{item.status === 'archived' ? (en ? 'Restore' : 'Pulihkan') : (en ? 'Archive' : 'Arsipkan')}</span></button>
  </div>
{/if}
