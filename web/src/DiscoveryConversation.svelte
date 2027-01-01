<script lang="ts">
  // Discovery conversation (#226): real stored messages and turn state only. No simulated typing, streaming or progress.
  // All Crew text renders as plain text interpolation, never as HTML.
  import { onMount, tick } from 'svelte';
  import Icon from './Icon.svelte';
  import {
    discoveryMessage, formatWhen,
    type DiscoveryEvent, type DiscoveryMessage, type DiscoverySessionView,
  } from './lib/api/discovery';

  export let locale: 'en' | 'id';
  export let session: DiscoverySessionView;
  export let crewName = '';
  export let messages: DiscoveryMessage[] = [];
  export let messagesLoading = false;
  export let messagesError = '';
  export let olderLoading = false;
  export let hasOlder = false;
  export let events: Record<string, DiscoveryEvent[]> = {};
  export let eventLoading: Record<string, boolean> = {};
  export let eventErrors: Record<string, string> = {};
  export let errorCode = '';
  export let errorField = '';
  export let sending = false;
  export let cancelling = false;
  export let retrying = false;
  export let send: (content: string, intent: 'chat' | 'brief') => Promise<boolean>;
  export let cancel: () => void;
  export let retry: (turnId: string) => void;
  export let loadOlder: () => void;
  export let loadEvents: (turnId: string) => void;
  export let retryMessages: () => void;
  export let clearError: () => void;

  $: en = locale === 'en';
  let draft = '';
  let listEl: HTMLDivElement | undefined;
  let mounted = false;
  let firstSeq = 0;
  let lastSeq = 0;

  $: latest = session.latest_turn;
  $: processing = session.state === 'processing';
  $: retryable = !!latest && (latest.state === 'failed' || latest.state === 'cancelled' || latest.state === 'interrupted')
    && !processing && !retrying && !sending;
  $: latestEvents = latest ? events[latest.id] : undefined;
  $: latestEventLoading = latest ? !!eventLoading[latest.id] : false;
  $: latestEventError = latest ? (eventErrors[latest.id] ?? '') : '';

  function syncScroll(list: DiscoveryMessage[]) {
    if (!listEl) return;
    const first = list.length ? list[0]!.seq : 0;
    const last = list.length ? list[list.length - 1]!.seq : 0;
    if (firstSeq !== 0 && first < firstSeq && last === lastSeq) {
      // Older page prepended: keep the reader's place instead of jumping to the bottom.
      const prevHeight = listEl.scrollHeight;
      const prevTop = listEl.scrollTop;
      firstSeq = first; lastSeq = last;
      void tick().then(() => { if (listEl) listEl.scrollTop = prevTop + (listEl.scrollHeight - prevHeight); });
      return;
    }
    const prevLast = lastSeq;
    firstSeq = first; lastSeq = last;
    if (last !== prevLast) void tick().then(() => { if (listEl) listEl.scrollTop = listEl.scrollHeight; });
  }
  $: if (mounted) syncScroll(messages);

  onMount(() => { mounted = true; });

  function defaultBriefPrompt(): string {
    return en
      ? 'Please draft the Project Brief from our conversation so far. Keep decisions I confirmed as confirmed and mark anything uncertain as unresolved.'
      : 'Tolong susun Project Brief dari percakapan kita sejauh ini. Pertahankan keputusan yang sudah saya konfirmasi dan tandai hal yang belum pasti sebagai belum diputuskan.';
  }
  async function submit(intent: 'chat' | 'brief') {
    if (sending || processing) return;
    const content = intent === 'brief' ? (draft.trim() || defaultBriefPrompt()) : draft.trim();
    if (!content) return;
    const ok = await send(content, intent);
    if (ok) draft = '';
  }
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void submit('chat');
    }
  }
  function retryLabel(state: string): string {
    if (state === 'interrupted') return en ? 'Resume turn' : 'Lanjutkan giliran';
    return en ? 'Retry turn' : 'Coba giliran lagi';
  }
  function stateBannerText(state: string, code: string | null): string {
    if (code) return discoveryMessage(code, en);
    if (state === 'cancelled') return en ? 'The last turn was cancelled before a reply arrived.' : 'Giliran terakhir dibatalkan sebelum balasan datang.';
    if (state === 'interrupted') return en ? 'The last turn was interrupted before it finished. Resume it to continue.' : 'Giliran terakhir terputus sebelum selesai. Lanjutkan untuk meneruskannya.';
    if (state === 'failed') return en ? 'The last turn failed.' : 'Giliran terakhir gagal.';
    return '';
  }
</script>

<div class="dod-chat">
  {#if messagesError && messages.length}
    <div class="dod-banner tone-danger" role="alert" data-messages-inline-error style="margin:10px 12px 0">
      <Icon name="circle-alert" size={17} /><div>
        <span>{discoveryMessage(messagesError, en)} <code class="dod-code">{messagesError}</code></span>
        <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodRetryMessagesInline" on:click={retryMessages}>{en ? 'Retry' : 'Coba lagi'}</button></div>
      </div>
    </div>
  {/if}

  {#if messagesLoading && !messages.length}
    <div class="dod-msgs" bind:this={listEl}>
      <p class="dod-loading" role="status"><Icon name="loader-circle" size={17} tone="dod-spin" /><span>{en ? 'Loading conversation…' : 'Memuat percakapan…'}</span></p>
    </div>
  {:else if messagesError && !messages.length}
    <div class="dod-msgs" bind:this={listEl}>
      <div class="dod-banner tone-danger" role="alert" data-messages-error>
        <Icon name="circle-alert" size={17} /><div>
          <span>{discoveryMessage(messagesError, en)} <code class="dod-code">{messagesError}</code></span>
          <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodRetryMessages" on:click={retryMessages}>{en ? 'Retry' : 'Coba lagi'}</button></div>
        </div>
      </div>
    </div>
  {:else if !messages.length}
    <!-- svelte-ignore a11y-no-noninteractive-tabindex (scrollable region must be reachable by keyboard) -->
    <div class="dod-msgs" bind:this={listEl} role="log" tabindex="0" aria-label={en ? 'Conversation' : 'Percakapan'}>
      <div class="dod-empty" data-chat-empty>
        <span class="tile-icon neutral"><Icon name="message-square" size={21} /></span>
        <h4>{en ? 'No messages yet' : 'Belum ada pesan'}</h4>
        <p>{session.state === 'provisioned'
          ? (en ? 'This Project was created from the brief without a Crew conversation.' : 'Proyek ini dibuat dari brief tanpa percakapan Crew.')
          : en
          ? 'Write the first message below to start the conversation. Nothing is sent to a model automatically, and opening or restoring this draft never starts inference.'
          : 'Tulis pesan pertama di bawah untuk memulai percakapan. Tidak ada yang dikirim ke model secara otomatis, dan membuka atau melanjutkan draf ini tidak pernah memulai inferensi.'}</p>
      </div>
    </div>
  {:else}
    <!-- svelte-ignore a11y-no-noninteractive-tabindex (scrollable region must be reachable by keyboard) -->
    <div class="dod-msgs" bind:this={listEl} role="log" tabindex="0" aria-label={en ? 'Conversation' : 'Percakapan'}>
      {#if hasOlder}
        <div class="dod-more">
          <button type="button" class="btn quiet compact" data-action="dodLoadOlder" disabled={olderLoading} aria-busy={olderLoading} on:click={loadOlder}>
            <Icon name={olderLoading ? 'loader-circle' : 'arrow-up'} size={15} tone={olderLoading ? 'dod-spin' : ''} />
            <span>{olderLoading ? (en ? 'Loading earlier messages…' : 'Memuat pesan sebelumnya…') : (en ? 'Load earlier messages' : 'Muat pesan sebelumnya')}</span>
          </button>
        </div>
      {/if}
      {#each messages as m (m.seq)}
        <div class={'dod-msg ' + (m.role === 'owner' ? 'dod-msg-owner' : 'dod-msg-crew')} data-msg-seq={m.seq} data-msg-role={m.role}>
          <div class="dod-msg-meta">
            <b>{m.role === 'owner' ? (en ? 'You' : 'Anda') : (crewName || (en ? 'Crew Member' : 'Crew Member'))}</b>
            <span>{formatWhen(m.created_at, locale)}</span>
          </div>
          <div class="dod-msg-body">{m.content}</div>
        </div>
      {/each}
    </div>
  {/if}

  {#if latest && (latest.state !== 'completed')}
    {#if processing}
      <div class="dod-banner tone-info" role="status" data-turn-processing style="margin:8px 12px 0">
        <Icon name="loader-circle" size={17} tone="dod-spin" />
        <div>
          <strong>{en ? 'Crew is working on this turn…' : 'Crew sedang mengerjakan giliran ini…'}</strong>
          <span>{en
            ? `No progress is estimated; the reply appears when the Engine finishes.${latest.model ? ` Model: ${latest.model}.` : ''}`
            : `Tidak ada estimasi kemajuan; balasan muncul setelah Engine selesai.${latest.model ? ` Model: ${latest.model}.` : ''}`}</span>
        </div>
        <button type="button" class="btn secondary compact" data-action="dodCancel" disabled={cancelling} aria-busy={cancelling} on:click={cancel}>
          <Icon name={cancelling ? 'loader-circle' : 'circle-x'} size={15} tone={cancelling ? 'dod-spin' : ''} />
          <span>{cancelling ? (en ? 'Cancelling…' : 'Membatalkan…') : (en ? 'Cancel turn' : 'Batalkan giliran')}</span>
        </button>
      </div>
    {:else if latest.state === 'failed' || latest.state === 'cancelled' || latest.state === 'interrupted'}
      <div class={'dod-turn-banner tone-' + (latest.state === 'failed' ? 'danger' : 'warning')} role="alert" data-turn-banner={latest.state} style="margin:8px 12px 0">
        <Icon name={latest.state === 'failed' ? 'circle-alert' : 'triangle-alert'} size={17} />
        <div>
          <strong>{stateBannerText(latest.state, latest.outcome_code)}</strong>
          {#if latest.outcome_code}<span><code class="dod-code">{latest.outcome_code}</code></span>{/if}
          {#if latest.state === 'interrupted'}<span class="dod-hint">{en ? 'The saved conversation is unchanged; resuming starts a new turn from the stored history.' : 'Percakapan tersimpan tidak berubah; melanjutkan memulai giliran baru dari riwayat tersimpan.'}</span>{/if}
        </div>
        {#if retryable}
          <button type="button" class="btn secondary compact" data-action="dodRetryTurn" disabled={retrying} aria-busy={retrying} on:click={() => retry(latest.id)}>
            <Icon name={retrying ? 'loader-circle' : 'refresh-cw'} size={15} tone={retrying ? 'dod-spin' : ''} />
            <span>{retrying ? (en ? 'Starting…' : 'Memulai…') : retryLabel(latest.state)}</span>
          </button>
        {/if}
      </div>
    {/if}
  {/if}

  {#if latest}
    <details class="dod-events" data-turn-events on:toggle={e => { if (e.currentTarget.open) loadEvents(latest.id); }}>
      <summary>
        <Icon name="activity" size={15} />
        <span>{en ? 'Turn details and events' : 'Detail dan peristiwa giliran'}</span>
        {#if latestEventLoading}<span class="dod-working"><Icon name="loader-circle" size={14} tone="dod-spin" /><span>{en ? 'Loading…' : 'Memuat…'}</span></span>{/if}
      </summary>
      <div class="dod-events-body">
        <dl class="dod-facts">
          <dt>{en ? 'State' : 'Status'}</dt>
          <dd>{latest.state}{latest.outcome_code ? ` · ${latest.outcome_code}` : ''}</dd>
          <dt>{en ? 'Engine and Model' : 'Engine dan Model'}</dt>
          <dd>{latest.engine_kind || '—'} · {latest.model || '—'}</dd>
          <dt>{en ? 'Usage basis' : 'Dasar penggunaan'}</dt>
          <dd>{latest.provider_requests} {en ? 'provider requests' : 'permintaan provider'} · {latest.input_tokens + latest.output_tokens} {en ? 'tokens' : 'token'} ({latest.usage_basis})</dd>
        </dl>
        {#if latestEventError}
          <div class="dod-banner tone-danger" role="alert" data-events-error>
            <Icon name="circle-alert" size={16} /><div>
              <span>{discoveryMessage(latestEventError, en)} <code class="dod-code">{latestEventError}</code></span>
              <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodRetryEvents" on:click={() => loadEvents(latest.id)}>{en ? 'Retry events' : 'Coba lagi peristiwa'}</button></div>
            </div>
          </div>
        {:else if latestEventLoading && !latestEvents?.length}
          <p class="dod-loading" role="status"><Icon name="loader-circle" size={15} tone="dod-spin" /><span>{en ? 'Loading events…' : 'Memuat peristiwa…'}</span></p>
        {:else if latestEvents?.length}
          <ol class="dod-ev-list">
            {#each latestEvents as ev (ev.sequence)}
              <li data-event-seq={ev.sequence}>
                <span class="dod-ev-kind">{ev.kind}</span>
                <span class="dod-ev-detail">{ev.detail}</span>
                <span class="dod-ev-at">{formatWhen(ev.occurred_at, locale)}</span>
              </li>
            {/each}
          </ol>
        {:else}
          <p class="dod-hint">{en ? 'No events are recorded for this turn yet.' : 'Belum ada peristiwa yang tercatat untuk giliran ini.'}</p>
        {/if}
      </div>
    </details>
  {/if}

  {#if errorCode}
    <div class="dod-banner tone-danger" role="alert" data-chat-error style="margin:8px 12px 0">
      <Icon name="circle-alert" size={17} /><div>
        <span>{discoveryMessage(errorCode, en)}{#if errorField} <code class="dod-code">{errorField}</code>{/if} <code class="dod-code">{errorCode}</code></span>
        <div class="dod-actions"><button type="button" class="btn quiet compact" data-action="dodDismissError" on:click={clearError}>{en ? 'Dismiss' : 'Tutup'}</button></div>
      </div>
    </div>
  {/if}

  {#if session.state === 'provisioned'}
    <div class="dod-composer"><p class="dod-hint" data-composer-closed>{en ? 'This conversation is closed: the Project was created from it.' : 'Percakapan ini ditutup: Proyek sudah dibuat darinya.'}</p></div>
  {:else}
  <div class="dod-composer">
    <label class="sr" for="dod-message-input">{en ? 'Message to Crew' : 'Pesan untuk Crew'}</label>
    <textarea id="dod-message-input" data-composer rows="3" maxlength="8000" disabled={sending} bind:value={draft}
      placeholder={en ? 'Describe the idea, answer a question, or ask for changes…' : 'Jelaskan idenya, jawab pertanyaan, atau minta perubahan…'}
      aria-describedby="dod-composer-hint" on:keydown={onKey}></textarea>
    <div class="dod-composer-row">
      <small class="dod-hint" id="dod-composer-hint">{processing
        ? (en ? 'Wait for the current turn or cancel it before sending another message.' : 'Tunggu giliran saat ini atau batalkan sebelum mengirim pesan lain.')
        : (en ? 'Ctrl/⌘ + Enter sends. Each message starts a real Crew turn; nothing is simulated.' : 'Ctrl/⌘ + Enter mengirim. Setiap pesan memulai giliran Crew nyata; tidak ada yang disimulasikan.')}</small>
      <span class="dod-counter">{draft.length} / 8000</span>
    </div>
    <div class="dod-composer-row">
      <button type="button" class="btn primary" data-action="dodSend" disabled={sending || processing || !draft.trim()} aria-busy={sending} on:click={() => submit('chat')}>
        <Icon name={sending ? 'loader-circle' : 'send'} size={16} tone={sending ? 'dod-spin' : ''} />
        <span>{sending ? (en ? 'Sending…' : 'Mengirim…') : (en ? 'Send message' : 'Kirim pesan')}</span>
      </button>
      <button type="button" class="btn secondary" data-action="dodAskBrief" disabled={sending || processing} aria-busy={sending} on:click={() => submit('brief')}>
        <Icon name="file-text" size={16} /><span>{en ? 'Ask Crew to draft brief' : 'Minta Crew menyusun brief'}</span>
      </button>
    </div>
  </div>
  {/if}
</div>
