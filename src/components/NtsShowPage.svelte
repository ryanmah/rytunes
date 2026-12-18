<script lang="ts">
  import { Play, Pin, PinOff, ExternalLink, RotateCw, AudioLines } from 'lucide-svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { api, type NtsEpisode, type NtsShow } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';

  let { alias }: { alias: string } = $props();
  let show = $state<NtsShow | null>(null);
  let episodes = $state<NtsEpisode[]>([]);
  let total = $state(0);
  let error = $state<string | null>(null);
  let loadingMore = $state(false);

  $effect(() => { app.resetTint(); });
  async function load() {
    const a = alias;
    error = null;
    try {
      const [s, p] = await Promise.all([api.ntsShow(a), api.ntsEpisodes(a, 0)]);
      if (a !== alias) return;
      show = s; episodes = p.episodes; total = p.total;
    } catch (e) { error = String(e); }
  }
  $effect(() => { alias; load(); });
  async function loadMore() {
    loadingMore = true;
    try { const p = await api.ntsEpisodes(alias, episodes.length); episodes = [...episodes, ...p.episodes]; total = p.total; }
    catch (e) { app.notify(String(e)); }
    finally { loadingMore = false; }
  }
  const date = (iso: string) => iso ? new Date(iso).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' }) : '';
  const playingAlias = $derived(app.current?.albumId.startsWith('nts:') ? app.current.albumId.slice(4) : null);
  const playable = $derived(episodes.filter((e) => e.audioUrl).length);
</script>

{#if error}
  <div class="page"><div class="error"><p>{error}</p><button class="pill" onclick={load}><RotateCw size={14} /> Retry</button></div></div>
{:else if !show}
  <div class="page"><p class="muted">Loading show…</p></div>
{:else}
  {@const s = show}
  <div class="page">
    <div class="hero">
      <div class="art"><Cover url={s.image} radius={10} /></div>
      <div class="info">
        <div class="overline">NTS show{s.frequency ? ` · ${s.frequency.toLowerCase()}` : ''}</div>
        <h1>{s.name}</h1>
        <div class="meta">{[s.location, `${total} episodes`].filter(Boolean).join(' · ')}</div>
        {#if s.genres.length}<div class="genres">{#each s.genres as g}<span>{g}</span>{/each}</div>{/if}
        {#if s.description}<p class="desc">{s.description}</p>{/if}
        <div class="buttons">
          <button class="btn-primary" disabled={!playable} onclick={() => api.radioPlayEpisodes(episodes, 0, s.name)}><Play size={16} fill="#000" /> Play latest</button>
          <button class="btn-secondary" onclick={() => app.togglePin(s)}>
            {#if app.isPinned(s.alias)}<PinOff size={16} /> Unpin{:else}<Pin size={16} /> Pin to Your shows{/if}
          </button>
          <button class="btn-round" title="Open on nts.live" onclick={() => openUrl(`https://www.nts.live/shows/${s.alias}`)}><ExternalLink size={17} /></button>
        </div>
      </div>
    </div>

    <h2>Episodes</h2>
    <div class="eps">
      {#each episodes as e, i (e.alias)}
        {@const on = playingAlias === e.alias}
        <div class="ep" class:on class:off={!e.audioUrl} role="row" tabindex="-1" ondblclick={() => e.audioUrl && api.radioPlayEpisodes(episodes, i, s.name)}>
          <button class="eimg" disabled={!e.audioUrl} title={e.audioUrl ? 'Play' : 'No audio for this episode'} onclick={() => api.radioPlayEpisodes(episodes, i, s.name)}>
            <Cover url={e.image} radius={4} />
            {#if e.audioUrl}<span class="hover">{#if on && app.player.playing}<AudioLines size={16} />{:else}<Play size={14} fill="#fff" />{/if}</span>{/if}
          </button>
          <div class="etext">
            <div class="et">{e.name}</div>
            <div class="em">{date(e.broadcast)}{e.genres.length ? ` · ${e.genres.slice(0, 3).join(', ')}` : ''}</div>
          </div>
          <span class="src">{e.audioUrl ? e.source : 'No audio'}</span>
          <button class="icon-btn" title="Open on nts.live" onclick={() => openUrl(`https://www.nts.live/shows/${s.alias}/episodes/${e.alias}`)}><ExternalLink size={14} /></button>
        </div>
      {/each}
    </div>
    {#if episodes.length < total}
      <button class="pill loadmore" disabled={loadingMore} onclick={loadMore}>{loadingMore ? 'Loading…' : `Load more (${total - episodes.length} left)`}</button>
    {/if}
    <p class="note">Episodes play from NTS's archive on SoundCloud or Mixcloud through yt-dlp. Each one downloads to the cache before it starts.</p>
  </div>
{/if}

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .hero { display: flex; gap: 28px; align-items: flex-end; margin-bottom: 10px; }
  .art { width: 220px; flex-shrink: 0; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55); border-radius: 10px; }
  .info { min-width: 0; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; line-height: 1.05; margin: 10px 0 8px; }
  .meta { color: var(--text-secondary); font-size: 13px; }
  .genres { display: flex; gap: 6px; flex-wrap: wrap; margin-top: 10px; }
  .genres span { font-size: 11px; padding: 2px 8px; border-radius: 999px; background: var(--bg-control); }
  .desc { color: var(--text-secondary); font-size: 13px; line-height: 1.5; max-width: 720px; margin: 12px 0 0; }
  .buttons { display: flex; gap: 12px; margin-top: 18px; flex-wrap: wrap; }
  h2 { font-size: 22px; font-weight: 800; margin: 32px 0 12px; }
  .ep { display: flex; align-items: center; gap: 14px; padding: 8px 10px; border-radius: 8px; border-bottom: 1px solid var(--border-table-row); }
  .ep:hover { background: rgba(255, 255, 255, 0.04); }
  .ep.on { background: var(--bg-row-playing); }
  .ep.on .et { color: var(--accent); }
  .ep.off { opacity: 0.55; }
  .eimg { width: 52px; flex-shrink: 0; position: relative; }
  .eimg:disabled { opacity: 1; }
  .hover { position: absolute; inset: 0; display: none; align-items: center; justify-content: center; background: rgba(0, 0, 0, 0.55); border-radius: 4px; }
  .eimg:hover .hover, .ep.on .hover { display: flex; }
  .etext { flex: 1; min-width: 0; }
  .et { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .em { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; }
  .src { font-size: 11px; color: var(--text-tertiary); text-transform: capitalize; }
  .loadmore { margin-top: 16px; }
  .note { font-size: 12px; color: var(--text-tertiary); margin-top: 18px; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--accent-badge-text); }
  .error p { white-space: pre-wrap; margin: 0 0 12px; }
</style>
