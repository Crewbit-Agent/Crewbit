<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import { bottomNav, primaryGroups } from './navigation';

  export let active: string;            // primary group key, or "more" while an overflow section is active
  export let en: boolean;
  export let route: string;             // current route: a change resets the bar to expanded
  export let menuOpen = false;          // the More popup keeps the bar expanded
  export let go: (home: string) => void;
  export let openMore: (e: MouseEvent & { currentTarget: HTMLElement }) => void;

  const MOVE_THRESHOLD = 8;   // px of vertical travel before the direction counts
  const IDLE_DELAY = 300;     // ms without scrolling before the bar expands again

  let nav: HTMLElement;
  let shown = false;          // the stylesheet decides when the bar exists; measured, not re-declared
  let collapsed = false;
  let typing = false;         // a text field has focus (virtual keyboard): get out of its way
  let inside = false;         // pointer/keyboard focus is on the bar
  let idle = 0;
  let frame = 0;
  let pending = 0;
  let observer: ResizeObserver | undefined;
  let detach: (() => void) | undefined;
  let last = new WeakMap<EventTarget, number>();

  $: if (menuOpen) expand();
  $: if (route !== undefined) reset();
  // full accessible names, recomputed when the locale changes
  $: names = Object.fromEntries(bottomNav.map(i => [i.key, i.key === 'more' ? (en ? 'More' : 'Lainnya') : (primaryGroups.find(g => g.key === i.key)?.label[en ? 0 : 1] ?? i.key)]));

  function expand() { collapsed = false; window.clearTimeout(idle); }
  function reset() { expand(); pending = 0; last = new WeakMap(); baseline(); }
  function baseline() { const root = document.scrollingElement ?? document.documentElement; last.set(document, root.scrollTop); }

  function verticalPosition(target: EventTarget): number | undefined {
    if (target === document || target === document.documentElement || target === document.body) {
      const root = document.scrollingElement ?? document.documentElement;
      return Math.min(Math.max(0, root.scrollTop), Math.max(0, root.scrollHeight - root.clientHeight)); // ignore rubber-band overscroll
    }
    if (!(target instanceof Element)) return undefined;
    if (target.closest('dialog, .popover, .bottom-nav')) return undefined; // modal layers and the bar itself never drive it
    return Math.min(Math.max(0, target.scrollTop), Math.max(0, target.scrollHeight - target.clientHeight));
  }

  function onScroll(event: Event) {
    const target = event.target;
    if (!target) return;
    const top = verticalPosition(target);
    if (top === undefined) return;
    const previous = last.get(target);
    if (previous === undefined) { last.set(target, top); return; } // first sighting of a container: just record it
    const delta = top - previous;
    if (Math.abs(delta) < MOVE_THRESHOLD) return;      // horizontal scroll or jitter: ignore
    last.set(target, top);
    pending = delta;
    if (!frame) frame = requestAnimationFrame(apply); // at most one state decision per frame
  }

  function apply() {
    frame = 0;
    if (menuOpen || inside || typing) return expand();
    collapsed = pending > 0;
    window.clearTimeout(idle);
    if (collapsed) idle = window.setTimeout(expand, IDLE_DELAY); // restarted by every qualifying scroll
  }

  function onFocusIn(event: FocusEvent) {
    const el = event.target;
    if (el instanceof HTMLElement && !el.closest('.bottom-nav') && el.matches('input:not([type=checkbox]):not([type=radio]):not([type=button]):not([type=submit]),textarea,select,[contenteditable=""],[contenteditable=true]')) { window.clearTimeout(typingTimer); typing = true; }
  }
  // Leave the keyboard state a beat after blur: the click that caused the blur must finish
  // on the control the pointer went down on, not on the bar sliding back into place.
  let typingTimer = 0;
  const onFocusOut = () => { window.clearTimeout(typingTimer); typingTimer = window.setTimeout(() => { typing = false; }, 350); };

  function listen() {
    document.addEventListener('scroll', onScroll, { capture: true, passive: true });
    document.addEventListener('focusin', onFocusIn);
    document.addEventListener('focusout', onFocusOut);
    detach = () => {
      document.removeEventListener('scroll', onScroll, { capture: true });
      document.removeEventListener('focusin', onFocusIn);
      document.removeEventListener('focusout', onFocusOut);
      detach = undefined;
    };
  }
  function measure() {
    const now = !!nav && nav.offsetWidth > 0;
    if (now === shown) return;
    shown = now;
    if (shown) { reset(); listen(); } else { detach?.(); window.clearTimeout(idle); window.clearTimeout(typingTimer); cancelAnimationFrame(frame); frame = 0; collapsed = false; typing = false; }
  }
  onMount(() => { observer = new ResizeObserver(measure); observer.observe(nav); measure(); });
  onDestroy(() => { observer?.disconnect(); detach?.(); window.clearTimeout(idle); window.clearTimeout(typingTimer); cancelAnimationFrame(frame); });
</script>

<nav class="bottom-nav" bind:this={nav} aria-label="Menu" data-state={collapsed ? 'collapsed' : 'expanded'} data-keyboard={typing ? 'true' : 'false'}
  on:pointerenter={() => { inside = true; expand(); }} on:pointerleave={() => { inside = false; }}
  on:focusin={() => { inside = true; expand(); }} on:focusout={() => { inside = false; }}
  on:pointerdown={expand}>
  <div class="bn-track">
    {#each bottomNav as item (item.key)}
      {#if item.key === 'more'}
        <button type="button" class="bn-item" data-action="menu" data-value="more" data-nav="more" aria-label={names.more} aria-current={active === 'more' ? 'true' : undefined}
          aria-haspopup="true" aria-expanded={menuOpen} on:click={openMore}>
          <Icon name={item.icon} size={22} /><span class="bn-label" aria-hidden="true"><span>{item.short[en ? 0 : 1]}</span></span>
        </button>
      {:else}
        <button type="button" class="bn-item" data-action="group" data-value={item.key} data-nav="primary" aria-label={names[item.key]} aria-current={active === item.key ? 'true' : undefined}
          on:click={() => go(primaryGroups.find(g => g.key === item.key)!.home)}>
          <Icon name={item.icon} size={22} /><span class="bn-label" aria-hidden="true"><span>{item.short[en ? 0 : 1]}</span></span>
        </button>
      {/if}
    {/each}
  </div>
</nav>
