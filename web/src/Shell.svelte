<script lang="ts">
  import { tick } from 'svelte';
  import { groups, primaryGroups, overflowGroups } from './navigation';
  import Icon from './Icon.svelte';
  import type { Project } from './lib/api/auth';

  export let route: string;
  export let locale: 'en' | 'id';
  export let theme: 'dark' | 'light';
  export let toggleTheme: () => void;
  export let toggleLocale: () => void;
  export let projects: Project[];
  export let startProject: () => void;
  export let selectedProject: Project | undefined;
  export let switchProject: (p?: Project) => void;
  export let navigate: (key: string, p?: Project) => void;
  export let signOut: () => Promise<void>;

  let menu = '';
  let query = '';
  let pop: HTMLDivElement;
  let dialog: HTMLDialogElement;
  let trigger: HTMLElement | undefined;
  let modal = '';
  let rail: HTMLElement;
  let hiddenGroups: string[] = [];
  $: moreActive = overflowGroups.includes(group as typeof overflowGroups[number]);
  $: en = locale === 'en';
  let lang: 0 | 1;
  $: lang = en ? 0 : 1;
  $: group = groups.find(g => g.items.some(i => i.route === route)) ?? groups[0];
  $: all = en ? 'All projects' : 'Semua proyek';
  $: projectName = selectedProject?.name ?? all;
  $: preferences = en ? 'Preferences' : 'Preferensi';
  $: commands = en ? 'Search or run a command' : 'Cari atau jalankan perintah';
  $: themeLabel = theme === 'dark' ? (en ? 'Switch to light theme' : 'Tema terang') : (en ? 'Switch to dark theme' : 'Tema gelap');
  $: if (rail && route) void reveal(route);

  async function reveal(key: string) {
    closeMenu();
    await tick();
    const active = rail.querySelector('[aria-current]');
    if (active && key === route) rail.scrollTo(Math.max(0,active.getBoundingClientRect().right - rail.getBoundingClientRect().right + 16),0);
  }
  function closeMenu(restore = false) {
    menu = '';
    if (restore) trigger?.focus();
    trigger = undefined;
  }
  async function openMenu(key: string, button: HTMLElement) {
    if (menu === key && trigger === button) return closeMenu(true);
    trigger = button;
    query = '';
    hiddenGroups = primaryGroups.filter(g => !document.querySelector<HTMLElement>('.primary-nav [data-nav=primary][data-value='+g.key+']')?.offsetWidth).map(g => g.key);
    menu = key;
    await tick();
    const r = button.getBoundingClientRect(), w = pop.offsetWidth, h = pop.offsetHeight;
    pop.style.left = Math.max(12,Math.min(innerWidth-w-12,r.left<innerWidth/2?r.left:r.right-w))+'px';
    pop.style.top = (r.bottom+8+h<innerHeight-12?r.bottom+8:Math.max(10,r.top-8-h))+'px';
    pop.querySelector<HTMLElement>('input,button')?.focus({preventScroll:true});
  }
  async function show(key: string) {
    closeMenu();
    query = '';
    modal = key;
    await tick();
    if (!dialog.open) dialog.showModal();
    dialog.querySelector('input')?.focus();
  }
  function go(key: string) {
    closeMenu();
    dialog.close();
    navigate(key);
    void tick().then(() => document.querySelector('h1')?.focus());
  }
  function choose(project?: Project) {
    closeMenu();
    dialog.close();
    switchProject(project);
  }
  function keyboard(e: KeyboardEvent) {
    if (e.key === 'Escape' && menu) closeMenu(true);
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      void show('command');
    }
    if (modal === 'command' && dialog.open && ['ArrowDown','ArrowUp','Enter'].includes(e.key)) {
      const rows = [...dialog.querySelectorAll<HTMLButtonElement>('.cmd-results button')];
      if (!rows.length) return;
      const i = rows.findIndex(b => b === document.activeElement);
      if (i < 0 && !(e.target instanceof HTMLInputElement)) return;
      e.preventDefault();
      if (e.key === 'Enter') rows[Math.max(i,0)]?.click();
      else rows[(i + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length]?.focus();
    }
  }
</script>

<svelte:window on:keydown={keyboard} on:resize={() => closeMenu()} on:scroll={() => closeMenu()}
  on:pointerdown={e => { if (menu && e.target instanceof Node && !pop.contains(e.target) && !trigger?.contains(e.target)) closeMenu(); }} />
<svelte:head><title>{group.items.find(i => i.route === route)?.label[lang]} · {projectName} · Crewbit</title></svelte:head>
<header id="shell">
  <a class="skip" href="#work" data-action="skipContent" on:click|preventDefault={() => document.getElementById('work')?.focus()}>{en ? 'Skip to content' : 'Lewati ke konten'}</a>
  <div class="frame top-line">
    <div class="od-row brand-group">
      <button type="button" class="logo-btn" aria-label="Crewbit" data-action="route" data-value="overview" on:click={() => go('overview')}>
        <span class="brand" role="img" aria-label="Crewbit">
          <img class="od-media" width="2172" height="724" alt="" src="/Crewbit-Logo.png" />
          <img class="od-media inverse" width="2172" height="724" alt="" src="/Crewbit-Logo.png" />
        </span>
      </button>
      <i class="divider"></i>
      <button type="button" class="project-picker" aria-label={(en ? 'Switch project: ' : 'Ganti proyek: ')+projectName}
        data-action="menu" data-value="projects" aria-haspopup="true" aria-expanded={menu === 'projects'} on:click={e => openMenu('projects',e.currentTarget)}>
        <span class="project-glyph"><Icon name="boxes" /></span><span class="od-truncate">{projectName}</span><Icon name="chevron-down" size={15} />
      </button>
    </div>
    <nav class="primary-nav" aria-label="Menu">
      {#each primaryGroups as g (g.key)}
        <button type="button" class="category" data-action="group" data-value={g.key} data-nav="primary" aria-current={group === g ? 'true' : undefined} on:click={() => go(g.home)}>{g.label[lang]}</button>
      {/each}
      <button type="button" class="category more" data-action="menu" data-value="more" data-nav="more" aria-current={moreActive ? 'true' : undefined} aria-expanded={menu === 'more'} on:click={e => openMenu('more',e.currentTarget)}>{en ? 'More' : 'Lainnya'}<Icon name="chevron-down" size={14} /></button>
    </nav>
    <div class="od-row tools">
      <button type="button" class="cmd-btn" data-action="command" aria-label={commands+' · ⌘ K'} title={(en ? 'Search' : 'Cari')+' (Ctrl / ⌘ K)'} on:click={() => show('command')}><Icon name="search" size={20} /><kbd>⌘ K</kbd></button>
      <button type="button" class="ib bell" aria-label={en ? 'Notifications' : 'Notifikasi'} title={en ? 'Notifications' : 'Notifikasi'} data-action="menu" data-value="bell" aria-expanded={menu === 'bell'} on:click={e => openMenu('bell',e.currentTarget)}><Icon name="bell" size={20} /></button>
      <i class="divider"></i>
      <div class="od-row quick">
        <button type="button" class="ib" data-action="theme" title={themeLabel} aria-label={themeLabel} on:click={toggleTheme}><Icon name={theme === 'dark' ? 'sun' : 'moon'} size={19} /></button>
        <button type="button" data-action="menu" data-value="language" class="lang-direct" aria-label={en ? 'EN · Language' : 'ID · Bahasa'} title={en ? 'Language' : 'Bahasa'} aria-expanded={menu === 'language'} on:click={e => openMenu('language',e.currentTarget)}><Icon name="globe" />{locale.toUpperCase()}<Icon name="chevron-down" size={13} /></button>
      </div>
      <button type="button" class="user" data-action="menu" data-value="prefs" aria-label={preferences} title={preferences} aria-expanded={menu === 'prefs'} on:click={e => openMenu('prefs',e.currentTarget)}><span>{en ? 'O' : 'P'}</span></button>
      <button type="button" class="ib hamburger" data-action="mobileNav" aria-label="Menu" title="Menu" on:click={() => show('nav')}><Icon name="menu" size={22} /></button>
    </div>
  </div>
  <div class="frame under-line od-row between">
    <nav class="context-tabs" bind:this={rail} aria-label={en ? 'View' : 'Tampilan'}>
      {#each group.items as item (item.route)}
        <button type="button" data-action="route" data-value={item.route} aria-current={route === item.route ? 'page' : undefined} on:click={() => go(item.route)}><Icon name={item.icon} /><span>{item.label[lang]}</span></button>
      {/each}
    </nav>
    <button type="button" class="demo-label" data-action="menu" data-value="prefs" on:click={e => openMenu('prefs',e.currentTarget)}><Icon name="boxes" size={15} />{en ? 'Local workspace' : 'Ruang kerja lokal'}</button>
  </div>
</header>

{#snippet row(title: string, icon: string, click: () => void, chosen = false)}
  <button type="button" class="menu-item" class:chosen on:click={click}><Icon name={icon} /><span class="od-fill">{title}</span>{#if chosen}<Icon name="check" size={16} />{/if}</button>
{/snippet}
{#snippet prefs()}
    <div class="pref-stack od-stack g12">
      <div class="od-field g8">
        <h3>{en ? 'Theme' : 'Tema'}</h3>
        <div class="segments" role="group" aria-label={en ? 'Theme' : 'Tema'}>
          {#each ['dark','light'] as mode (mode)}
            <button type="button" aria-pressed={theme === mode} on:click={() => theme !== mode && toggleTheme()}><Icon name={mode === 'dark' ? 'moon' : 'sun'} /><span>{mode === 'dark' ? (en ? 'Dark' : 'Gelap') : (en ? 'Light' : 'Terang')}</span></button>
          {/each}
        </div>
      </div>
      <div class="od-field g8">
        <h3>{en ? 'Language' : 'Bahasa'}</h3>
        <div class="segments" role="group" aria-label={en ? 'Language' : 'Bahasa'}>
          <button type="button" aria-pressed={en} on:click={() => !en && toggleLocale()}><span>English</span></button>
          <button type="button" aria-pressed={!en} on:click={() => en && toggleLocale()}><span>Bahasa Indonesia</span></button>
        </div>
      </div>
      <hr />
      {@render row(en ? 'Settings' : 'Pengaturan','settings',() => go('settings'))}
      <hr />
      {@render row(en ? 'Logout' : 'Keluar','log-out',() => { closeMenu(); dialog.close(); void signOut(); })}
    </div>
{/snippet}
{#snippet search(id: string, title: string)}
  <label class="search"><Icon name="search" /><span class="sr">{title}</span><input {id} type="search" placeholder={title} bind:value={query} autocomplete="off" /></label>
{/snippet}
<div id="menu" class={'popover pop-'+menu} tabindex="-1" bind:this={pop} hidden={!menu}>
  {#if menu === 'projects'}
    <div class="menu-label break">Crewbit</div>
    <div class="pop-search">{@render search('switch-search',en ? 'Search projects' : 'Cari proyek')}</div>
    {@render row(all,'layers',() => choose(),!selectedProject)}
    <hr />
    <div class="menu-label">{en ? 'Recent projects' : 'Proyek terbaru'}</div>
    <div id="switch-results">
      {#each projects.filter(p => p.name.toLowerCase().includes(query.toLowerCase())).slice(0,16) as p (p.id)}
        {@render row(p.name,'folder',() => choose(p),p.id === selectedProject?.id)}
      {:else}
        <div class="menu-label">{en ? 'No results' : 'Tidak ada hasil'}</div>
      {/each}
    </div>
    <hr />
    {@render row(en ? 'Create project' : 'Buat proyek','plus',() => { closeMenu(); dialog.close(); startProject(); })}
  {:else if menu === 'more'}
    {#each groups.filter(g => overflowGroups.includes(g) || hiddenGroups.includes(g.key)) as g (g.key)}
      {@render row(g.label[lang],g.icon,() => go(g.home),group === g)}
    {/each}
  {:else if menu === 'language'}
    {@render row('English (EN)','globe',() => { if (!en) toggleLocale(); closeMenu(true); },en)}
    {@render row('Bahasa Indonesia (ID)','globe',() => { if (en) toggleLocale(); closeMenu(true); },!en)}
  {:else if menu === 'bell'}
    {@render row(en ? 'Notifications' : 'Notifikasi','bell',() => go('notifications'))}
  {:else if menu === 'prefs'}
    {@render prefs()}
  {/if}
</div>
<dialog id="dialog" aria-labelledby="dialog-title" bind:this={dialog} on:close={() => { if (!dialog.open) modal = ''; }}>
  <div class="dialog-head">
    <h2 id="dialog-title">{modal === 'command' ? commands : modal === 'prefs' ? preferences : 'Menu'}</h2>
    <button type="button" class="ib" aria-label={en ? 'Close' : 'Tutup'} on:click={() => dialog.close()}><Icon name="x" size={19} /></button>
  </div>
  <div class="dialog-body">
    {#if modal === 'command'}
      {@render search('cmd-input',en ? 'Search' : 'Cari')}
      <div class="cmd-results" id="cmd-results">
        {#each groups as g (g.key)}
          {#each g.items.filter(i => i.label[lang].toLowerCase().includes(query.toLowerCase())) as item (item.route)}
            {@render row(item.label[lang],item.icon,() => go(item.route))}
          {/each}
        {/each}
        {#each projects.filter(p => p.name.toLowerCase().includes(query.toLowerCase())).slice(0,10) as p (p.id)}
          {@render row(p.name,'folder',() => choose(p))}
        {/each}
      </div>
    {:else if modal === 'prefs'}
      {@render prefs()}
    {:else if modal === 'nav'}
      <div class="od-stack g8">
        {@render row(en ? 'Search' : 'Cari','search',() => show('command'))}
        {@render row(preferences,'sliders-horizontal',() => show('prefs'))}
        <hr />
        {#each groups as g (g.key)}
          <div class="menu-label">{g.label[lang]}</div>
          {#each g.items as item (item.route)}
            {@render row(item.label[lang],item.icon,() => go(item.route),route === item.route)}
          {/each}
        {/each}
      </div>
    {/if}
  </div>
  {#if modal === 'command'}<div class="dialog-foot"><small>{en ? '↑ ↓ Navigate · Enter Open · Esc Close' : '↑ ↓ Navigasi · Enter Buka · Esc Tutup'}</small></div>{/if}
</dialog>
