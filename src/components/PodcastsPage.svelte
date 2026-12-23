<script lang="ts">
  import { Search, RotateCw, Upload, Download, Plus, Check } from 'lucide-svelte';
  import { open, save } from '@tauri-apps/plugin-dialog';
  import { api, type Podcast, type PodcastEpisode, type PodcastResult } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import Cover from './Cover.svelte';
  import EpisodeRow from './EpisodeRow.svelte';

  const cached = pre.peek<[Podcast[], PodcastEpisode[]]>('podcasts');
  let pods = $state<Podcast[]>(cached?.[0] ?? []);
  let latest = $state<PodcastEpisode[]>(cached?.[1] ?? []);
  let query = $state('');
  let results = $state<PodcastResult[] | null>(null);
  let searching = $state(false);
  let busy = $state<string | null>(null);
  let adding = $state<Set<string>>(new Set());

  $effect(() => { app.resetTint(); });
  async function load() {
    [pods, latest] = await pageData.podcasts();
  }
  $effect(() => { app.version; load(); });

  async function search(e: Event) {
    e.preventDefault();
    const q = query.trim();
    if (!q) { results = null; return; }
    // A pasted feed address subscribes directly.
    if (/^https?:\/\//i.test(q)) { await subscribe(q); query = ''; return; }
    searching = true;
    try { results = await api.podcastSearch(q); }
    catch (err) { app.notify(String(err)); }
    finally { searching = false; }
  }
  const subscribed = (feed: string) => pods.some((p) => p.feedUrl === feed);
  async function subscribe(feed: string) {
    adding = new Set([...adding, feed]);
    try { await api.podcastSubscribe(feed); await load(); app.notify('Subscribed'); }
    catch (err) { app.notify(String(err)); }
    finally { const s = new Set(adding); s.delete(feed); adding = s; }
  }
  async function importOpml() {
    const path = await open({ title: 'Import podcasts (OPML from Pocket Casts or another app)', filters: [{ name: 'OPML', extensions: ['opml', 'xml'] }] });
    if (typeof path !== 'string') return;
    busy = 'Importing your podcasts…';
    try {
      const r = await api.podcastImportOpml(path);
      await load();
      app.notify(`Imported ${r.added} podcasts${r.failed.length ? `, ${r.failed.length} couldn't be read` : ''}`);
      if (r.failed.length) console.warn(r.failed);
    } catch (err) { app.notify(String(err)); }
    finally { busy = null; }
  }
  async function exportOpml() {
    const path = await save({ title: 'Export podcasts as OPML', defaultPath: 'rytunes-podcasts.opml', filters: [{ name: 'OPML', extensions: ['opml'] }] });
    if (!path) return;
    try { const n = await api.podcastExportOpml(path); app.notify(`Exported ${n} podcasts`); }
    catch (err) { app.notify(String(err)); }
  }
  async function refreshAll() {
    busy = 'Checking for new episodes…';
    try { await api.podcastRefresh(); await load(); }
    finally { busy = null; }
  }
</script>

<div class="page">
  <div class="head">
    <div>
      <div class="overline">Podcasts</div>
      <h1>Podcasts</h1>
    </div>
    <div class="actions">
      <button class="pill" disabled={!!busy || !pods.length} onclick={refreshAll}><RotateCw size={14} /> Refresh</button>
      <button class="pill" disabled={!!busy} onclick={importOpml}><Upload size={14} /> Import from Pocket Casts</button>
      <button class="pill" disabled={!pods.length} onclick={exportOpml}><Download size={14} /> Export</button>
    </div>
  </div>
  {#if busy}<p class="muted">{busy}</p>{/if}

  <form class="search" onsubmit={search}>
    <Search size={16} color="#8a8a92" />
    <input placeholder="Find a podcast, or paste its feed address" bind:value={query} />
    <button class="pill selected" type="submit" disabled={!query.trim() || searching}>{searching ? 'Searching…' : 'Search'}</button>
  </form>

  {#if results}
    <h2>Results <button class="clear" onclick={() => (results = null)}>Clear</button></h2>
    {#if !results.length}<p class="muted">No podcasts found.</p>{/if}
    <div class="results">
      {#each results as r (r.feedUrl)}
        <div class="result">
          <div class="rimg"><Cover url={r.image} radius={8} /></div>
          <div class="rtext"><div class="t">{r.title}</div><div class="m">{[r.author, r.genre].filter(Boolean).join(' · ')}</div></div>
          {#if subscribed(r.feedUrl)}
            <button class="pill" onclick={() => app.navigate({ page: 'podcast', id: pods.find((p) => p.feedUrl === r.feedUrl)!.id })}><Check size={13} /> Subscribed</button>
          {:else}
            <button class="pill selected" disabled={adding.has(r.feedUrl)} onclick={() => subscribe(r.feedUrl)}><Plus size={13} /> {adding.has(r.feedUrl) ? 'Adding…' : 'Subscribe'}</button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  {#if !pods.length && !results}
    <div class="empty">
      <h2>Bring your podcasts</h2>
      <p>Search above to subscribe, or move your subscriptions over from Pocket Casts: export them as an OPML file from Pocket Casts' settings, then choose <b>Import from Pocket Casts</b> here. Episodes stream straight away and remember where you stopped.</p>
    </div>
  {/if}

  {#if pods.length}
    <h2>Your podcasts</h2>
    <div class="grid">
      {#each pods as p (p.id)}
        <button class="pod" onclick={() => app.navigate({ page: 'podcast', id: p.id })}>
          <div class="pimg"><Cover url={p.image} radius={10} />{#if p.unplayed}<span class="badge-n">{p.unplayed > 99 ? '99+' : p.unplayed}</span>{/if}</div>
          <div class="t">{p.title}</div>
          <div class="m">{p.author}</div>
        </button>
      {/each}
    </div>
  {/if}

  {#if latest.length}
    <h2>Up next</h2>
    <p class="sub">Episodes you've started, then the newest from your podcasts.</p>
    <div class="eps">
      {#each latest as e, i (e.id)}<EpisodeRow ep={e} list={latest} index={i} showPodcast onchange={load} />{/each}
    </div>
  {/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .head { display: flex; align-items: flex-end; justify-content: space-between; gap: 20px; flex-wrap: wrap; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 8px 0 18px; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 18px; }
  h2 { font-size: 22px; font-weight: 800; margin: 32px 0 12px; display: flex; align-items: center; gap: 12px; }
  .sub { color: var(--text-tertiary); font-size: 12px; margin: -6px 0 8px; }
  .clear { font-size: 12px; font-weight: 600; color: var(--text-tertiary); }
  .clear:hover { color: #fff; }
  .muted { color: var(--text-secondary); }
  .search { display: flex; align-items: center; gap: 10px; max-width: 640px; height: 46px; padding: 0 6px 0 16px; border-radius: 999px; background: var(--bg-input); }
  .search input { flex: 1; min-width: 0; background: none; border: 0; outline: none; font-size: 14px; }
  .results { display: grid; grid-template-columns: repeat(auto-fill, minmax(380px, 1fr)); gap: 10px; }
  .result { display: flex; align-items: center; gap: 14px; padding: 10px; border-radius: 10px; background: var(--bg-card); }
  .rimg { width: 64px; flex-shrink: 0; }
  .rtext { flex: 1; min-width: 0; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 22px 18px; }
  .pod { text-align: left; min-width: 0; display: flex; flex-direction: column; }
  .pimg { position: relative; }
  .badge-n { position: absolute; top: 8px; right: 8px; min-width: 22px; height: 22px; padding: 0 6px; border-radius: 999px; background: var(--accent); color: #fff; font-size: 11px; font-weight: 700; display: flex; align-items: center; justify-content: center; }
  .t { font-size: 14px; font-weight: 600; margin-top: 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .result .t { margin-top: 0; }
  .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .empty { margin-top: 36px; max-width: 620px; }
  .empty p { color: var(--text-secondary); line-height: 1.55; }
</style>
