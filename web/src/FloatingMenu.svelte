<script context="module" lang="ts">
  // Only one floating menu is open at a time: opening a new one closes the previous.
  let active: (() => void) | undefined;
</script>
<script lang="ts">
  // Shared floating context menu (#184). Rendered through a portal into <body>, outside every card, grid and scroll
  // container, so ancestor `overflow:hidden` (for example `.aw-card` in the source stylesheets) can never clip it.
  // Positioned with `position:fixed` from the trigger's rect: below and right-aligned by default, flipped upward when
  // the space below is too small, shifted into the viewport horizontally, and capped (internal scroll) when neither
  // side fits. Listeners exist only while the menu is mounted; there is no polling or animation-frame loop.
  import {onMount, onDestroy, createEventDispatcher} from 'svelte';
  /** The three-dot trigger the menu is anchored to. */
  export let anchor: HTMLElement;
  export let label = '';
  /** Extra class for per-page look (the base look comes from floating-menu.css). */
  export let cls = '';
  /** Listbox use (searchable select): option role, container role, optional initial focus target and trigger-width match. */
  export let itemRole = 'menuitem';
  export let menuRole = 'menu';
  export let focusSelector = '';
  export let matchWidth = false;
  const dispatch = createEventDispatcher<{close: {restore: boolean}}>();
  let el: HTMLDivElement;
  let frame = 0, io: IntersectionObserver | undefined;
  const GAP = 6, EDGE = 12, MIN = 120;

  // A modal <dialog> lives in the top layer, above anything in <body>; a menu anchored inside one must live inside it.
  function portal(node: HTMLElement) {
    (anchor?.closest('dialog') ?? document.body).appendChild(node);
    return {destroy() { node.remove(); }};
  }
  function close(restore: boolean) { dispatch('close', {restore}); }

  export function place() {
    if (!el) return;
    if (!anchor?.isConnected) { close(false); return; }
    const a = anchor.getBoundingClientRect(), vw = document.documentElement.clientWidth, vh = window.innerHeight;
    el.style.maxHeight = '';
    if (matchWidth) el.style.minInlineSize = Math.round(a.width) + 'px';
    const w = el.offsetWidth, h = el.offsetHeight;
    const below = vh - a.bottom - GAP - EDGE, above = a.top - GAP - EDGE;
    let top: number, cap = 0, side: 'below' | 'above';
    if (h <= below) { top = a.bottom + GAP; side = 'below'; }
    else if (h <= above) { top = a.top - GAP - h; side = 'above'; }
    else if (below >= above) { cap = Math.max(MIN, below); top = a.bottom + GAP; side = 'below'; }
    else { cap = Math.max(MIN, above); top = a.top - GAP - Math.min(h, cap); side = 'above'; }
    if (cap) el.style.maxHeight = cap + 'px';
    const left = Math.max(EDGE, Math.min(vw - w - EDGE, matchWidth ? a.left : a.right - w));
    el.style.left = Math.round(left) + 'px';
    el.style.top = Math.round(Math.max(EDGE / 2, top)) + 'px';
    el.dataset.placement = side;
  }
  const schedule = () => { if (!frame) frame = requestAnimationFrame(() => { frame = 0; place(); }); };
  const items = () => [...el.querySelectorAll<HTMLElement>(`[role=${itemRole}]:not([disabled])${itemRole === 'menuitem' ? '' : ':not([aria-disabled=true])'}`)];

  function onPointer(e: Event) {
    const t = e.target as Node | null;
    if (t && !el.contains(t) && !anchor.contains(t)) close(false);
  }
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.preventDefault(); close(true); return; }
    if (e.key === 'Tab') { close(false); return; }
    if ((e.key === 'Home' || e.key === 'End') && (e.target as HTMLElement).tagName === 'INPUT') return;
    const list = items(); if (!list.length) return;
    const i = list.indexOf(document.activeElement as HTMLElement);
    const to = e.key === 'ArrowDown' ? list[(i + 1) % list.length] : e.key === 'ArrowUp' ? list[(i <= 0 ? list.length : i) - 1]
      : e.key === 'Home' ? list[0] : e.key === 'End' ? list[list.length - 1] : undefined;
    if (to) { e.preventDefault(); to.focus(); }
  }
  // Capture phase: focus returns to the trigger before the chosen action runs, so a dialog that the action opens
  // remembers the trigger (not the soon-removed menu item) as the element to restore focus to.
  function onSelect(e: MouseEvent) {
    const item = (e.target as Element).closest(`[role=${itemRole}]`);
    if (item && !item.hasAttribute('disabled') && item.getAttribute('aria-disabled') !== 'true') anchor.focus({preventScroll: true});
  }

  onMount(() => {
    active?.(); active = () => close(false);
    el.addEventListener('click', onSelect, true);
    place();
    (focusSelector ? el.querySelector<HTMLElement>(focusSelector) : items()[0])?.focus({preventScroll: true});
    addEventListener('resize', schedule);
    addEventListener('scroll', schedule, true); // capture: any scroll container, not only the window
    addEventListener('pointerdown', onPointer, true);
    addEventListener('keydown', onKey, true);
    visualViewport?.addEventListener('resize', schedule);
    // A trigger that is removed or scrolled out of view cannot own a menu any more.
    io = new IntersectionObserver(r => { if (r.some(x => !x.isIntersecting)) close(false); });
    io.observe(anchor);
  });
  onDestroy(() => {
    if (typeof window === 'undefined') return;
    removeEventListener('resize', schedule);
    removeEventListener('scroll', schedule, true);
    removeEventListener('pointerdown', onPointer, true);
    removeEventListener('keydown', onKey, true);
    visualViewport?.removeEventListener('resize', schedule);
    io?.disconnect();
    if (frame) cancelAnimationFrame(frame);
    active = undefined;
  });
</script>
<div class={'fm-menu '+cls} role={menuRole} tabindex="-1" aria-label={label} bind:this={el} use:portal><slot/></div>
