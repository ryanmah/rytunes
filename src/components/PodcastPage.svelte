<script lang="ts">
  import { Play, RotateCw, Trash2, ExternalLink } from 'lucide-svelte';
  import { ask } from '@tauri-apps/plugin-dialog';
  import { api, type Podcast, type PodcastEpisode } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';
  import EpisodeRow from './EpisodeRow.svelte';

  let { id }: { id: number } = $props();
  let pod = $state<Podcast | null>(null);
  let eps = $state<PodcastEpisode[]>([]);
  let more = $state(true);
  let refreshing = $state(false);

  $effect(() => { app.resetTint(); });
  async function load() {
    const [all, list] = await Promise.all([api.podcasts(), api.podcastEpisodes(id, 0)]);
    pod = all.find((p) => p.id === id) ?? null;
    eps = list;
    more = list.length >= 30;
  }
  $effect(() => { id; app.version; load(); });
  async function loadMore() {
    const list = await api.podcastEpisodes(id, eps.length);
    eps = [...eps, ...list];
    more = list.length >= 30;
  }
  async function refresh() {
    refreshing = true;
    try { await api.podcastRefresh(id); await load(); } finally { refreshing = false; }
  }
  async function unsubscribe() {
    if (!pod) return;
    if (!(await ask(`Unsubscribe from “${pod.title}”? Your places in its episodes are forgotten.`, { title: 'Unsubscribe', kind: 'warning', okLabel: 'Unsubscribe' }))) return;
    await api.podcastUnsubscribe(id);
    app.navigate({ page: 'podcasts' });
  }
  const firstUnplayed = $derived(eps.findIndex((e) => !e.played));
</script>

{#if pod}
  {@const p = pod}
  <div class="page">
    <div class="hero">
      <div class="art"><Cover url={p.image} radius={12} /></div>
      <div class="info">
        <div class="overline">Podcast</div>
        <h1>{p.title}</h1>
        <div class="meta">{[p.author, `${p.episodeCount} episodes`, p.unplayed ? `${p.unplayed} unplayed` : ''].filter(Boolean).join(' · ')}</div>
        {#if p.description}<p class="desc">{p.description}</p>{/if}
        <div class="buttons">
          <button class="btn-primary" disabled={firstUnplayed < 0} onclick={() => api.podcastPlay(eps.map((e) => e.id), Math.max(0, firstUnplayed))}><Play size={16} fill="#000" /> Play latest</button>
          <button class="btn-secondary" disabled={refreshing} onclick={refresh}><RotateCw size={16} /> {refreshing ? 'Checking…' : 'Refresh'}</button>
          <button class="btn-round" title="Copy feed address" onclick={() => { navigator.clipboard.writeText(p.feedUrl); app.notify('Feed address copied'); }}><ExternalLink size={17} /></button>
          <button class="btn-round" title="Unsubscribe" onclick={unsubscribe}><Trash2 size={17} /></button>
        </div>
      </div>
    </div>
    <h2>Episodes</h2>
    {#each eps as e, i (e.id)}<EpisodeRow ep={e} list={eps} index={i} onchange={load} />{/each}
    {#if more}<button class="pill loadmore" onclick={loadMore}>Load more</button>{/if}
  </div>
{/if}

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .hero { display: flex; gap: 28px; align-items: flex-end; }
  .art { width: 220px; flex-shrink: 0; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55); border-radius: 12px; }
  .info { min-width: 0; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; line-height: 1.05; margin: 10px 0 8px; }
  .meta { color: var(--text-secondary); font-size: 13px; }
  .desc { color: var(--text-secondary); font-size: 13px; line-height: 1.5; max-width: 760px; margin: 12px 0 0; display: -webkit-box; -webkit-line-clamp: 4; line-clamp: 4; -webkit-box-orient: vertical; overflow: hidden; }
  .buttons { display: flex; gap: 12px; margin-top: 18px; flex-wrap: wrap; }
  h2 { font-size: 22px; font-weight: 800; margin: 32px 0 8px; }
  .loadmore { margin-top: 16px; }
</style>
