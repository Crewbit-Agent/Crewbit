<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { groups, primaryGroups, overflowGroups } from './navigation';
  import Icon from './Icon.svelte';
  import DialogClose from './DialogClose.svelte';
  import BottomNav from './BottomNav.svelte';
  import type NotificationModal from './NotificationModal.svelte';
  import { listAlertsPage, subscribeIntegrationEvents, type Project } from './lib/api/auth';
  import { requestOpen, takeOpen } from './lib/deeplink';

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
  let quick: HTMLElement;
  // Single source of truth: the shell stylesheet decides when the standalone Theme/Language
  // controls are shown; the avatar menu mirrors that by measuring them instead of re-declaring a breakpoint.
  let quickHidden = false;
  function measureQuick() { quickHidden = !!quick && !quick.offsetWidth; }
  onMount(measureQuick);
  // Notification modal + bell badge (#203). The count comes from the backend; it is refreshed when the page loads,
  // when an integration event arrives, when the tab becomes visible again, and once a minute while visible.
  // Loaded on first use: the modal is not part of the initial bundle (#203).
  let notes: NotificationModal;
  let NotesComponent: typeof NotificationModal | undefined;
  let unread = 0;
  async function refreshUnread() {
    try { unread = (await listAlertsPage({ state: 'unread', limit: 1 })).unread; } catch { /* keep the last known count */ }
  }
  async function openNotifications() {
    closeMenu(); dialog?.close();
    NotesComponent ??= (await import('./NotificationModal.svelte')).default;
    await tick();
    void notes?.open();
  }
  function legacyOpen() { if (takeOpen('notifications') !== undefined) void openNotifications(); }
  onMount(() => {
    void refreshUnread();
    legacyOpen();
    const stop = subscribeIntegrationEvents(() => void refreshUnread());
    const timer = setInterval(() => { if (document.visibilityState === 'visible') void refreshUnread(); }, 60_000);
    const visible = () => { if (document.visibilityState === 'visible') void refreshUnread(); };
    const onOpen = (e: Event) => { if ((e as CustomEvent<string>).detail === 'notifications') legacyOpen(); };
    document.addEventListener('visibilitychange', visible);
    window.addEventListener('crewbit-open', onOpen);
    return () => { stop(); clearInterval(timer); document.removeEventListener('visibilitychange', visible); window.removeEventListener('crewbit-open', onOpen); };
  });
  function noteGo(e: CustomEvent<{ route: string; open?: { kind: 'execution' | 'crew' | 'incident' | 'task' | 'recruitment' | 'report'; id: string } }>) {
    if (e.detail.open) requestOpen(e.detail.open.kind, e.detail.open.id);
    go(e.detail.route);
  }
  // Workspace selector placement, decided from the width the header actually has (see fit()):
  //   full    icon + name + chevron next to the logo
  //   compact icon + chevron next to the logo
  //   menu    not in the header at all: a "Workspace" row at the top of the avatar menu (mobile, or when even
  //           the compact form cannot sit beside the logo without crowding it)
  let place: 'full' | 'compact' | 'menu' = 'full';
  let brandGroup: HTMLElement, picker: HTMLButtonElement, pickerName: HTMLElement, measure: HTMLElement, navEl: HTMLElement, userBtn: HTMLButtonElement;
  let fixedW = 0;           // everything in the picker except the name text
  let fitting = false;
  async function fit() {
    if (!brandGroup || !picker || fitting) return;
    fitting = true;
    try {
      if (!navEl.offsetWidth) { place = 'menu'; return; }           // compact navigation layout: bottom bar, selector lives in the avatar menu
      if (place !== 'full') { place = 'full'; await tick(); }       // measure the real full form, then decide
      // Intrinsic widths from the parts (never from the picker's own, possibly squeezed, width).
      const cs = getComputedStyle(picker), px = (v: string) => parseFloat(v) || 0;
      const gap = px(cs.columnGap);
      const parts = [...picker.children].filter(c => c !== pickerName && c !== measure) as HTMLElement[];
      const chrome = px(cs.paddingLeft) + px(cs.paddingRight) + px(cs.borderLeftWidth) + px(cs.borderRightWidth) + parts.reduce((n, c) => n + c.getBoundingClientRect().width, 0);
      fixedW = chrome + gap * parts.length;               // icon + chevron + padding + the two gaps around the name
      const cap = parseFloat(getComputedStyle(picker).maxWidth);
      const fullW = Math.min(Number.isFinite(cap) ? cap : Infinity, fixedW + measure.offsetWidth);
      const compactW = chrome + gap * (parts.length - 1);
      const others = [...brandGroup.children].filter(c => c !== picker && (c as HTMLElement).offsetWidth > 0) as HTMLElement[];
      const groupGap = parseFloat(getComputedStyle(brandGroup).columnGap) || 0;
      const avail = brandGroup.clientWidth - others.reduce((n, c) => n + c.offsetWidth, 0) - groupGap * others.length;
      place = avail >= fullW ? 'full' : avail >= compactW ? 'compact' : 'menu';
    } finally { fitting = false; }
  }
  onMount(() => {
    const ro = new ResizeObserver(() => void fit());
    ro.observe(brandGroup);
    void document.fonts?.ready.then(() => fit());
    void tick().then(fit);
    return () => ro.disconnect();
  });
  $: if (brandGroup && (projectName || locale)) void tick().then(fit);
  $: selectorInMenu = place === 'menu';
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
    measureQuick();
    hiddenGroups = primaryGroups.filter(g => ![...document.querySelectorAll<HTMLElement>('[data-nav=primary][data-value='+g.key+']')].some(b => b.offsetWidth)).map(g => g.key); // top bar or bottom bar
    menu = key;
    await tick();
    const r = button.getBoundingClientRect(), w = pop.offsetWidth, h = pop.offsetHeight;
    pop.style.left = Math.max(12,Math.min(innerWidth-w-12,r.left<innerWidth/2?r.left:r.right-w))+'px';
    const up = !!button.closest('.bottom-nav'); // the floating bottom bar always opens its popup upward
    pop.style.top = (!up && r.bottom+8+h<innerHeight-12?r.bottom+8:Math.max(10,r.top-8-h))+'px';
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

<svelte:window on:keydown={keyboard} on:resize={() => { closeMenu(); measureQuick(); void fit(); }} on:scroll={() => closeMenu()}
  on:pointerdown={e => { if (menu && e.target instanceof Node && !pop.contains(e.target) && !trigger?.contains(e.target)) closeMenu(); }} />
<svelte:head><title>{group.items.find(i => i.route === route)?.label[lang]} · {projectName} · Crewbit</title></svelte:head>
<header id="shell">
  <a class="skip" href="#work" data-action="skipContent" on:click|preventDefault={() => document.getElementById('work')?.focus()}>{en ? 'Skip to content' : 'Lewati ke konten'}</a>
  <div class="frame top-line">
    <div class="od-row brand-group" bind:this={brandGroup}>
      <button type="button" class="logo-btn" aria-label="Crewbit" data-action="route" data-value="overview" on:click={() => go('overview')}>
        <span class="brand" role="img" aria-label="Crewbit">
          <img class="od-media" width="2172" height="724" alt="" src="/Crewbit-Logo.png" />
          <img class="od-media inverse" width="2172" height="724" alt="" src="/Crewbit-Logo.png" />
        </span>
      </button>
      <i class="divider"></i>
      <button type="button" class="project-picker" class:compact={place === 'compact'} hidden={selectorInMenu} bind:this={picker} aria-label={(en ? 'Switch project: ' : 'Ganti proyek: ')+projectName}
        data-action="menu" data-value="projects" data-mode={place} aria-haspopup="true" aria-expanded={menu === 'projects'} on:click={e => openMenu('projects',e.currentTarget)}>
        <span class="project-glyph"><Icon name="boxes" /></span><span class="od-truncate pp-name" bind:this={pickerName}>{projectName}</span><Icon name="chevron-down" size={15} />
        <span class="pp-measure" aria-hidden="true" bind:this={measure}>{projectName}</span>
      </button>
    </div>
    <nav class="primary-nav" aria-label="Menu" bind:this={navEl}>
      {#each primaryGroups as g (g.key)}
        <button type="button" class="category" data-action="group" data-value={g.key} data-nav="primary" aria-current={group === g ? 'true' : undefined} on:click={() => go(g.home)}>{g.label[lang]}</button>
      {/each}
      <button type="button" class="category more" data-action="menu" data-value="more" data-nav="more" aria-current={moreActive ? 'true' : undefined} aria-expanded={menu === 'more'} on:click={e => openMenu('more',e.currentTarget)}>{en ? 'More' : 'Lainnya'}<Icon name="chevron-down" size={14} /></button>
    </nav>
    <div class="od-row tools">
      <button type="button" class="cmd-btn" data-action="command" aria-label={commands} aria-keyshortcuts="Control+K Meta+K" title={(en ? 'Search' : 'Cari')+' (Ctrl / ⌘ K)'} on:click={() => show('command')}><Icon name="search" size={20} /></button>
      <button type="button" class="ib bell" aria-label={(en ? 'Notifications' : 'Notifikasi') + (unread ? (en ? `, ${unread > 99 ? '99+' : unread} unread` : `, ${unread > 99 ? '99+' : unread} belum dibaca`) : '')} title={en ? 'Notifications' : 'Notifikasi'} data-action="notifications" aria-haspopup="dialog" on:click={() => void openNotifications()}><Icon name="bell" size={20} />{#if unread}<span class="bell-badge" data-bell-badge aria-hidden="true">{unread > 99 ? '99+' : unread}</span>{/if}</button>
      <i class="divider"></i>
      <div class="od-row quick" bind:this={quick}>
        <button type="button" class="ib" data-action="theme" title={themeLabel} aria-label={themeLabel} on:click={toggleTheme}><Icon name={theme === 'dark' ? 'sun' : 'moon'} size={19} /></button>
        <button type="button" data-action="menu" data-value="language" class="lang-direct" aria-label={en ? 'EN · Language' : 'ID · Bahasa'} title={en ? 'Language' : 'Bahasa'} aria-expanded={menu === 'language'} on:click={e => openMenu('language',e.currentTarget)}><Icon name="globe" />{locale.toUpperCase()}<Icon name="chevron-down" size={13} /></button>
      </div>
      <button type="button" class="user" bind:this={userBtn} data-action="menu" data-value="prefs" aria-label={preferences} title={preferences} aria-expanded={menu === 'prefs'} on:click={e => openMenu('prefs',e.currentTarget)}><span>{en ? 'O' : 'P'}</span></button>
    </div>
  </div>
  <div class="frame under-line od-row between">
    <nav class="context-tabs" bind:this={rail} aria-label={en ? 'View' : 'Tampilan'}>
      {#each group.items as item (item.route)}
        <button type="button" data-action="route" data-value={item.route} aria-current={route === item.route ? 'page' : undefined} on:click={() => go(item.route)}><Icon name={item.icon} /><span>{item.label[lang]}</span></button>
      {/each}
    </nav>
  </div>
</header>
<BottomNav active={moreActive ? 'more' : group.key} {en} {route} menuOpen={menu === 'more'} {go} openMore={e => openMenu('more',e.currentTarget)} />

{#snippet row(title: string, icon: string, click: () => void, chosen = false)}
  <button type="button" class="menu-item" class:chosen on:click={click}><Icon name={icon} /><span class="od-fill">{title}</span>{#if chosen}<Icon name="check" size={16} />{/if}</button>
{/snippet}
{#snippet prefs()}
    <div class="pref-stack od-stack g12">
      {#if selectorInMenu}
        <div class="od-field g8">
          <h3>{en ? 'Workspace' : 'Ruang kerja'}</h3>
          <button type="button" class="menu-item ws-row" data-action="menu" data-value="projects" aria-haspopup="true" aria-label={(en ? 'Switch project: ' : 'Ganti proyek: ')+projectName} on:click={() => openMenu('projects', userBtn)}><Icon name="boxes" /><span class="od-fill od-truncate">{projectName}</span><Icon name="chevron-right" size={16} /></button>
        </div>
        <hr />
      {/if}
      {#if quickHidden}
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
      {/if}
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
  {:else if menu === 'prefs'}
    {@render prefs()}
  {/if}
</div>
<dialog id="dialog" aria-labelledby="dialog-title" bind:this={dialog} on:close={() => { if (!dialog.open) modal = ''; }}>
  <div class="dialog-head">
    <h2 id="dialog-title">{commands}</h2>
    <DialogClose {en} />
  </div>
  <div class="dialog-body">
    {#if modal === 'command'}
      {@render search('cmd-input',en ? 'Search' : 'Cari')}
      <div class="cmd-results" id="cmd-results">
        {#each groups as g (g.key)}
          {@const found = g.items.filter(i => i.label[lang].toLowerCase().includes(query.toLowerCase()))}
          {#if found.length}
            <div class="menu-label">{g.label[lang]}</div>
            {#each found as item (item.route)}
              {@render row(item.label[lang],item.icon,() => go(item.route),route === item.route)}
            {/each}
          {/if}
        {/each}
        {#each projects.filter(p => p.name.toLowerCase().includes(query.toLowerCase())).slice(0,10) as p (p.id)}
          {@render row(p.name,'folder',() => choose(p))}
        {/each}
      </div>
    {/if}
  </div>
  {#if modal === 'command'}<div class="dialog-foot"><small>{en ? '↑ ↓ Navigate · Enter Open · Esc Close' : '↑ ↓ Navigasi · Enter Buka · Esc Tutup'}</small></div>{/if}
</dialog>
{#if NotesComponent}<NotesComponent {en} {locale} bind:unread bind:this={notes} on:unread={(e: CustomEvent<number>) => (unread = e.detail)} on:go={noteGo} on:reauth={() => void signOut()} />{/if}
