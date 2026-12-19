<script lang="ts">
  import { Play, RotateCw, Trash2, ExternalLink, Settings2, ArrowDownToLine } from 'lucide-svelte';
  import { ask } from '@tauri-apps/plugin-dialog';
  import { api, type Podcast, type PodcastEpisode, type PodcastSettings, type ShowSettings } from '../lib/api';
  import { podcastDl } from '../lib/podcastDl.svelte';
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
  $effect(() => { id; app.version; podcastDl.version; load(); });

  // This show's own settings; empty choices follow Settings → Podcasts.
  let showSettings = $state(false);
  let global = $state<PodcastSettings | null>(null);
  api.podcastSettings().then((g) => (global = g));
  async function setShow(change: Partial<ShowSettings>) {
    if (!pod) return;
    pod.settings = { ...pod.settings, ...change };
    await api.podcastSetShowSettings(id, $state.snapshot(pod.settings));
  }
  const keepName = (n: number) => (n === 0 ? 'All episodes' : n === 1 ? 'Latest episode' : `Latest ${n} episodes`);
  const playedName: Record<string, string> = { now: 'Right away', day: 'After 24 hours', week: 'After a week', never: 'Never' };
  const optVal = (v: unknown) => (v === null || v === undefined ? '' : String(v));
  const sel = (e: Event) => (e.currentTarget as HTMLSelectElement).value;
  const unplayedNotSaved = $derived(eps.filter((e) => !e.played && !e.downloadPath && podcastDl.status(e) === 'none'));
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
          <button class="btn-secondary" disabled={!unplayedNotSaved.length} title="Download the unplayed episodes shown below" onclick={() => podcastDl.download(unplayedNotSaved.map((e) => e.id))}><ArrowDownToLine size={16} /> Download unplayed</button>
          <button class="btn-round" class:on={showSettings} title="Settings for this show" onclick={() => (showSettings = !showSettings)}><Settings2 size={17} /></button>
          <button class="btn-round" title="Copy feed address" onclick={() => { navigator.clipboard.writeText(p.feedUrl); app.notify('Feed address copied'); }}><ExternalLink size={17} /></button>
          <button class="btn-round" title="Unsubscribe" onclick={unsubscribe}><Trash2 size={17} /></button>
        </div>
      </div>
    </div>
    {#if showSettings && global}
      {@const g = global}
      <div class="settings">
        <label>
          <span>Download new episodes</span>
          <select value={optVal(p.settings.autoDownload)} onchange={(e) => setShow({ autoDownload: sel(e) === '' ? null : sel(e) === 'true' })}>
            <option value="">Default ({g.autoDownload ? 'on' : 'off'})</option>
            <option value="true">On</option>
            <option value="false">Off</option>
          </select>
        </label>
        <label>
          <span>Keep downloaded</span>
          <select value={optVal(p.settings.keep)} onchange={(e) => setShow({ keep: sel(e) === '' ? null : Number(sel(e)) })}>
            <option value="">Default ({keepName(g.keep).toLowerCase()})</option>
            {#each [1, 2, 3, 5, 10, 0] as n}<option value={String(n)}>{keepName(n)}</option>{/each}
          </select>
        </label>
        <label>
          <span>Remove played downloads</span>
          <select value={optVal(p.settings.deletePlayed)} onchange={(e) => setShow({ deletePlayed: sel(e) || null })}>
            <option value="">Default ({playedName[g.deletePlayed].toLowerCase()})</option>
            {#each Object.entries(playedName) as [v, n]}<option value={v}>{n}</option>{/each}
          </select>
        </label>
        <label>
          <span>Skip intro</span>
          <select value={String(p.settings.skipIntroSec)} onchange={(e) => setShow({ skipIntroSec: Number(sel(e)) })}>
            {#each [0, 5, 10, 15, 20, 30, 45, 60, 90, 120] as n}<option value={String(n)}>{n ? `${n} seconds` : 'Off'}</option>{/each}
          </select>
        </label>
        <label class="row">
          <input type="checkbox" checked={p.settings.sync ?? true} onchange={(e) => setShow({ sync: (e.currentTarget as HTMLInputElement).checked })} />
          <span>Copy downloads to devices when syncing</span>
        </label>
        <p class="hint">Skip intro starts new episodes that far in. Episodes you download yourself are always kept until played.</p>
      </div>
    {/if}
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
  .btn-round.on { background: var(--bg-control-active); color: #fff; }
  .settings { margin-top: 22px; padding: 16px 18px; border-radius: 10px; background: var(--bg-card); border: 1px solid var(--border-subtle); display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 14px 20px; max-width: 980px; }
  .settings label { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--text-secondary); font-weight: 600; }
  .settings label.row { flex-direction: row; align-items: center; gap: 8px; color: var(--text-primary, #fff); font-weight: 500; font-size: 13px; }
  .settings input { accent-color: var(--accent); width: 16px; height: 16px; }
  .settings select { height: 34px; color-scheme: dark; border-radius: 8px; background: var(--bg-control); color: #fff; border: 1px solid var(--border-strong); padding: 0 10px; font: inherit; font-size: 13px; }
  .hint { grid-column: 1 / -1; margin: 0; font-size: 12px; color: var(--text-tertiary); }
</style>
