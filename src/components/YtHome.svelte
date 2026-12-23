<script lang="ts">
  import { untrack } from 'svelte';
  import { RotateCw, Download, Search } from 'lucide-svelte';
  import { api, joinArtists, type YtAlbum, type YtHome } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import { downloadAlbum, ytAlbumMenu } from '../lib/menus';
  import Cover from './Cover.svelte';
  import YtLibrary from './YtLibrary.svelte';

  // Loaded in the background at start-up; kept for an hour unless refreshed.
  let home = $state<YtHome | null>(pre.peek('ytHome') ?? null);
  let error = $state<string | null>(null);
  let loading = $state(false);

  async function load(refresh = false) {
    loading = refresh || !home; error = null;
    try { home = await pageData.ytHome(refresh); }
    catch (e) { if (refresh || !home) error = String(e); }
    finally { loading = false; }
  }
  $effect(() => { untrack(() => load()); });

  const meta = (a: YtAlbum) => [a.kind !== 'Album' ? a.kind : '', a.year, joinArtists(a.artists)].filter(Boolean).join(' · ');
  const updated = $derived(home ? new Date(home.generatedAt * 1000).toLocaleString(undefined, { weekday: 'short', hour: 'numeric', minute: '2-digit' }) : '');
</script>


{#snippet albums(list: YtAlbum[])}
  <div class="rowscroll">
    {#each list as a (a.browseId)}
      <div class="card" role="button" tabindex="0" onclick={() => app.navigate({ page: 'ytAlbum', id: a.browseId })}
           onkeydown={(e) => e.key === 'Enter' && app.navigate({ page: 'ytAlbum', id: a.browseId })}
           oncontextmenu={(e) => app.openMenu(e, ytAlbumMenu(a))}>
        <div class="art">
          <Cover url={a.thumbnail} />
          <button class="fab" title="Download" onclick={(e) => { e.stopPropagation(); downloadAlbum(a.browseId, a.title); }}><Download size={16} /></button>
        </div>
        <div class="t">{a.title}</div>
        <div class="m">{meta(a)}</div>
      </div>
    {/each}
  </div>
{/snippet}

<div class="head">
  <div>
    <div class="overline">YouTube Music</div>
    <h1>Picked for you</h1>
    <p class="lead">
      {#if home?.seeds.length}From what you listen to: {home.seeds.slice(0, 4).join(', ')}{home.seeds.length > 4 ? ' and more' : ''}. Updated {updated}.
      {:else}New releases and artists, chosen from the artists you play most.{/if}
    </p>
  </div>
  <button class="pill" disabled={loading} onclick={() => load(true)}><RotateCw size={14} /> {loading ? 'Picking…' : 'Refresh'}</button>
</div>

<p class="tip"><Search size={13} /> Search YouTube Music and your library together from the bar at the top.</p>

<YtLibrary />

{#if error}
  <div class="error"><p>{error}</p><button class="pill" onclick={() => load(true)}><RotateCw size={14} /> Retry</button></div>
{:else if !home}
  <p class="muted">Picking music for you… this takes a few seconds the first time each day.</p>
{:else}
  {#if home.newFromYourArtists.length}
    <h2>New from artists you listen to</h2>
    {@render albums(home.newFromYourArtists)}
  {/if}
  {#if home.artistsForYou.length}
    <h2>Artists you might like</h2>
    <div class="rowscroll">
      {#each home.artistsForYou as r (r.artist.browseId)}
        <button class="artist" onclick={() => app.navigate({ page: 'ytArtist', id: r.artist.browseId })}>
          <Cover url={r.artist.thumbnail} radius={999} />
          <span class="t">{r.artist.name}</span>
          <span class="m">Because you listen to {r.because}</span>
        </button>
      {/each}
    </div>
  {/if}
  {#if home.newForYou.length}
    <h2>New releases you might like</h2>
    {@render albums(home.newForYou)}
  {/if}
  {#if home.newReleases.length}
    <h2>New on YouTube Music</h2>
    {@render albums(home.newReleases)}
  {/if}
  {#if !home.newFromYourArtists.length && !home.artistsForYou.length && !home.newForYou.length && !home.newReleases.length}
    <p class="muted">Nothing to suggest yet. Play some music from your library and come back, or search above.</p>
  {/if}
{/if}

<style>
  .head { display: flex; justify-content: space-between; align-items: flex-end; gap: 20px; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 8px 0 8px; }
  .lead { color: var(--text-secondary); margin: 0; max-width: 680px; line-height: 1.5; }
  .tip { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-tertiary); margin: 14px 0 0; }
  h2 { font-size: 22px; font-weight: 800; margin: 34px 0 14px; }
  .muted { color: var(--text-secondary); margin-top: 24px; }
  .error { color: var(--accent-badge-text); margin-top: 24px; }
  .error p { white-space: pre-wrap; margin: 0 0 12px; }
  .rowscroll { display: grid; grid-auto-flow: column; grid-auto-columns: 168px; gap: 20px; overflow-x: auto; padding-bottom: 10px; }
  .card { cursor: pointer; min-width: 0; outline: none; }
  .art { position: relative; }
  .fab {
    position: absolute; right: 10px; bottom: 10px; width: 36px; height: 36px; border-radius: 50%; background: #fff; color: #000;
    display: flex; align-items: center; justify-content: center; opacity: 0; transition: opacity 0.15s;
  }
  .card:hover .fab { opacity: 1; }
  .t { font-size: 14px; font-weight: 600; margin-top: 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 100%; }
  .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 100%; }
  .artist { display: flex; flex-direction: column; align-items: center; text-align: center; min-width: 0; }
</style>
