<script lang="ts">
  // Saved discovery drafts (#226): real stored state only, bounded pagination, explicit owner delete. No Project action.
  import Icon from './Icon.svelte';
  import {
    discoveryMessage, formatNumber, formatWhen, remaining, stateLabel, stateTone,
    type DiscoverySessionSummary,
  } from './lib/api/discovery';

  export let locale: 'en' | 'id';
  export let items: DiscoverySessionSummary[] = [];
  export let loading = false;
  export let loaded = false;
  export let error = '';
  export let loadingMore = false;
  export let more = false;
  export let open: (item: DiscoverySessionSummary) => void;
  export let remove: (item: DiscoverySessionSummary) => void;
  export let retry: () => void;
  export let loadMore: () => void;
  export let newDraft: () => void;
  export let refresh: () => void;

  $: en = locale === 'en';
  function titleOf(item: DiscoverySessionSummary): string {
    return item.title.trim() || (en ? 'Untitled discovery draft' : 'Draf discovery tanpa judul');
  }
</script>

<div class="dod-scroll" data-discovery-drafts>
  <div class="dod-wrap dod-wrap-wide">
    <div class="dod-intro">
      <h3>{en ? 'Saved discovery drafts' : 'Draf discovery tersimpan'}</h3>
      <p>{en
        ? 'Drafts are stored on this server and survive refresh, navigation and restart. Opening one only reads stored state; no inference starts until you send a message. Drafts never create Projects automatically.'
        : 'Draf disimpan di server ini dan bertahan setelah muat ulang, navigasi, dan mulai ulang. Membuka draf hanya membaca keadaan tersimpan; tidak ada inferensi sampai Anda mengirim pesan. Draf tidak pernah membuat Proyek otomatis.'}</p>
    </div>

    <div class="dod-toolbar">
      <button type="button" class="btn primary" data-action="dodNewDraft" on:click={newDraft}>
        <Icon name="plus" size={16} /><span>{en ? 'New draft' : 'Draf baru'}</span>
      </button>
      <button type="button" class="btn secondary" data-action="dodRefreshDrafts" disabled={loading} aria-busy={loading} on:click={refresh}>
        <Icon name={loading ? 'loader-circle' : 'refresh-cw'} size={16} tone={loading ? 'dod-spin' : ''} /><span>{en ? 'Refresh' : 'Muat ulang'}</span>
      </button>
    </div>

    {#if error}
      <div class="dod-banner tone-danger" role="alert" data-drafts-error>
        <Icon name="circle-alert" size={17} />
        <div>
          <span>{discoveryMessage(error, en)} <code class="dod-code">{error}</code></span>
          <div class="dod-actions"><button type="button" class="btn secondary compact" data-action="dodRetryDrafts" on:click={retry}>{en ? 'Retry' : 'Coba lagi'}</button></div>
        </div>
      </div>
    {/if}

    {#if loading && !loaded}
      <p class="dod-loading" role="status"><Icon name="loader-circle" size={17} tone="dod-spin" /><span>{en ? 'Loading saved drafts…' : 'Memuat draf tersimpan…'}</span></p>
    {:else if loaded && !items.length}
      <div class="dod-empty" data-drafts-empty>
        <span class="tile-icon neutral"><Icon name="history" size={22} /></span>
        <h4>{en ? 'No saved discovery drafts yet' : 'Belum ada draf discovery tersimpan'}</h4>
        <p>{en
          ? 'Start a draft with an available Crew Member. Nothing is sent to a model until you write the first message.'
          : 'Mulai draf dengan Crew Member yang tersedia. Tidak ada yang dikirim ke model sampai Anda menulis pesan pertama.'}</p>
        <button type="button" class="btn primary" data-action="dodEmptyNewDraft" on:click={newDraft}>
          <Icon name="plus" size={16} /><span>{en ? 'Start a draft' : 'Mulai draf'}</span>
        </button>
      </div>
    {:else if items.length}
      <div class="dod-draft-grid">
        {#each items as item (item.id)}
          <article class="dod-draft" data-draft={item.id} data-draft-state={item.state}>
            <header class="dod-draft-head">
              <div class="dod-draft-title">
                <h3>{titleOf(item)}</h3>
                <small class="dod-muted">{en ? 'Updated' : 'Diperbarui'} {formatWhen(item.updated_at, locale)}</small>
              </div>
              <span class={'pill ' + stateTone(item.state)} data-draft-state-pill>{stateLabel(item.state, en)}</span>
            </header>
            <dl class="dod-draft-facts">
              <dt>{en ? 'Crew' : 'Crew'}</dt>
              <dd>{item.crew_name || (en ? 'Crew Member no longer available' : 'Crew Member sudah tidak tersedia')}</dd>
              <dt>{en ? 'Activity' : 'Aktivitas'}</dt>
              <dd>{item.message_count} {en ? (item.message_count === 1 ? 'message' : 'messages') : 'pesan'} · {item.turn_count} {en ? (item.turn_count === 1 ? 'turn' : 'turns') : 'giliran'}</dd>
              <dt>{en ? 'Brief' : 'Brief'}</dt>
              <dd>{item.brief_revision > 0 ? `v${item.brief_revision}` : (en ? 'No saved brief yet' : 'Belum ada brief tersimpan')}{item.review_ready ? (en ? ' · ready for review' : ' · siap ditinjau') : ''}</dd>
              <dt>{en ? 'Budget' : 'Anggaran'}</dt>
              <dd>
                {formatNumber(item.budget.used_turns, locale)} / {formatNumber(item.budget.max_turns, locale)} {en ? 'turns' : 'giliran'} ·
                {formatNumber(item.budget.used_tokens, locale)} / {formatNumber(item.budget.max_tokens, locale)} {en ? 'tokens' : 'token'} ·
                {formatNumber(remaining(item.budget.max_turns, item.budget.used_turns), locale)} {en ? 'turns left' : 'giliran tersisa'}
              </dd>
              {#if item.latest_turn?.outcome_code}
                <dt>{en ? 'Last outcome' : 'Hasil terakhir'}</dt>
                <dd>{discoveryMessage(item.latest_turn.outcome_code, en)} <code class="dod-code">{item.latest_turn.outcome_code}</code></dd>
              {/if}
            </dl>
            <div class="dod-actions">
              <button type="button" class="btn primary compact" data-action="dodOpenDraft" data-id={item.id} on:click={() => open(item)}>
                <Icon name="message-square" size={15} /><span>{en ? 'Open draft' : 'Buka draf'}</span>
              </button>
              {#if item.state !== 'provisioned'}
                <button type="button" class="btn secondary compact danger" data-action="dodDeleteDraft" data-id={item.id} on:click={() => remove(item)}>
                  <Icon name="trash-2" size={15} /><span>{en ? 'Delete' : 'Hapus'}</span>
                </button>
              {/if}
            </div>
          </article>
        {/each}
      </div>
      {#if more}
        <div class="dod-more">
          <button type="button" class="btn secondary" data-action="dodLoadMoreDrafts" disabled={loadingMore} aria-busy={loadingMore} on:click={loadMore}>
            <Icon name={loadingMore ? 'loader-circle' : 'chevron-down'} size={16} tone={loadingMore ? 'dod-spin' : ''} />
            <span>{loadingMore ? (en ? 'Loading…' : 'Memuat…') : (en ? 'Load more drafts' : 'Muat draf lainnya')}</span>
          </button>
        </div>
      {/if}
    {:else if !loading && !loaded}
      <p class="dod-loading" role="status">{en ? 'Preparing saved drafts…' : 'Menyiapkan draf tersimpan…'}</p>
    {/if}
  </div>
</div>
