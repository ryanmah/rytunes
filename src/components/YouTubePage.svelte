<script lang="ts">
  import { Search, RotateCw, Download } from 'lucide-svelte';
  import { api, joinArtists, type YtAlbum } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { downloadAlbum, ytAlbumMenu } from '../lib/menus';
  import Cover from './Cover.svelte';
  import YtSongTable from './YtSongTable.svelte';
  import DownloadsPanel from './DownloadsPanel.svelte';
  import YtSetupBanner from './YtSetupBanner.svelte';

  let { q, tab = 'songs' }: { q?: string; tab?: 'songs' | 'albums' | 'artists' } = $props();
  let loading = $state(false);
  let error = $state<string | null>(null);
  let query = $state('');
  $effect(() => { app.resetTint(); });
  $effect(() => { query = q ?? ''; });

  const results = $derived(q ? app.ytResults[q] : undefined);
  async function load(force = false) {
    if (!q) return;
    if (app.ytResults[q] && !force) return;
    const cur = q;
    loading = true; error = null;
    try { app.ytResults[cur] = await api.ytSearch(cur); }
    catch (e) { if (cur === q) error = String(e); }
    finally { if (cur === q) loading = false; }
  }
  $effect(() => { q; load(); });

  function submit(e: Event) {
    e.preventDefault();
    const v = query.trim();
    if (v) app.navigate({ page: 'yt', q: v, tab });
  }
  const setTab = (t: typeof tab) => app.replace({ page: 'yt', q, tab: t });
  const meta = (a: YtAlbum) => [a.kind, a.year, joinArtists(a.artists)].filter(Boolean).join(' · ');
</script>

<div class="page">
  <div class="main">
    <YtSetupBanner />
    {#if !q}
      <div class="overline">YouTube Music</div>
      <h1>Find music to play or keep</h1>
      <p class="lead">Search YouTube Music, play anything straight away, and download songs or whole albums into your library, tagged and with cover art.</p>
      <form class="bigsearch" onsubmit={submit}>
        <Search size={18} color="#8a8a92" />
        <!-- svelte-ignore a11y_autofocus -->
        <input bind:value={query} placeholder="Artists, albums, songs" autofocus />
        <button class="pill selected" type="submit" disabled={!query.trim()}>Search</button>
      </form>
    {:else}
      <div class="head">
        <div>
          <div class="overline">YouTube Music</div>
          <h1>Results for “{q}”</h1>
        </div>
      </div>
      <div class="tabs">
        {#each [['songs', 'Songs'], ['albums', 'Albums'], ['artists', 'Artists']] as [k, label]}
          <button class="pill" class:selected={tab === k} onclick={() => setTab(k as typeof tab)}>{label}</button>
        {/each}
        <span class="spacer"></span>
        <button class="pill" onclick={() => app.toggleDownloads()}>{app.showDownloads ? 'Hide downloads' : `Show downloads${app.activeDownloads ? ` (${app.activeDownloads})` : ''}`}</button>
      </div>

      {#if loading && !results}
        <p class="muted">Searching YouTube Music…</p>
      {:else if error}
        <div class="error">
          <p>{error}</p>
          <button class="pill" onclick={() => load(true)}><RotateCw size={14} /> Retry</button>
        </div>
      {:else if results}
        {#if tab === 'songs'}
          {#if results.albums.length}
            <div class="cards">
              {#each results.albums.slice(0, 2) as a (a.browseId)}
                <div class="acard" role="button" tabindex="0" onclick={() => app.navigate({ page: 'ytAlbum', id: a.browseId })}
                     onkeydown={(e) => e.key === 'Enter' && app.navigate({ page: 'ytAlbum', id: a.browseId })}
                     oncontextmenu={(e) => app.openMenu(e, ytAlbumMenu(a))}>
                  <div class="acover"><Cover url={a.thumbnail} /></div>
                  <div class="atext"><div class="at">{a.title}</div><div class="am">{meta(a)}</div></div>
                  <button class="pill selected" onclick={(e) => { e.stopPropagation(); downloadAlbum(a.browseId, a.title); }}><Download size={13} /> Download album</button>
                </div>
              {/each}
            </div>
          {/if}
          {#if results.songs.length}<YtSongTable tracks={results.songs} />{:else}<p class="muted">No songs found.</p>{/if}
        {:else if tab === 'albums'}
          {#if !results.albums.length}<p class="muted">No albums found.</p>{/if}
          <div class="grid">
            {#each results.albums as a (a.browseId)}
              <div class="card" role="button" tabindex="0" onclick={() => app.navigate({ page: 'ytAlbum', id: a.browseId })}
                   onkeydown={(e) => e.key === 'Enter' && app.navigate({ page: 'ytAlbum', id: a.browseId })}
                   oncontextmenu={(e) => app.openMenu(e, ytAlbumMenu(a))}>
                <div class="art">
                  <Cover url={a.thumbnail} />
                  <button class="fab" title="Download album" onclick={(e) => { e.stopPropagation(); downloadAlbum(a.browseId, a.title); }}><Download size={17} /></button>
                </div>
                <div class="t">{a.title}</div>
                <div class="m">{meta(a)}</div>
              </div>
            {/each}
          </div>
        {:else}
          {#if !results.artists.length}<p class="muted">No artists found.</p>{/if}
          <div class="grid">
            {#each results.artists as a (a.browseId)}
              <button class="card artist" onclick={() => app.navigate({ page: 'ytArtist', id: a.browseId })}>
                <Cover url={a.thumbnail} radius={999} />
                <div class="t">{a.name}</div>
                <div class="m">Artist</div>
              </button>
            {/each}
          </div>
        {/if}
      {/if}
    {/if}
  </div>
  {#if app.showDownloads && q}<DownloadsPanel />{/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; display: flex; gap: 28px; align-items: flex-start; }
  .main { flex: 1; min-width: 0; }
  h1 { font-size: 36px; font-weight: 800; letter-spacing: -1px; line-height: 1.05; margin: 8px 0 18px; overflow-wrap: anywhere; }
  .lead { color: var(--text-secondary); max-width: 560px; line-height: 1.55; margin: -6px 0 24px; }
  .bigsearch { display: flex; align-items: center; gap: 12px; max-width: 620px; height: 52px; padding: 0 8px 0 18px; border-radius: 999px; background: var(--bg-input); }
  .bigsearch input { flex: 1; background: none; border: 0; outline: none; font-size: 16px; min-width: 0; }
  .tabs { display: flex; gap: 8px; margin-bottom: 20px; align-items: center; }
  .spacer { flex: 1; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--accent-badge-text); }
  .error p { white-space: pre-wrap; margin: 0 0 12px; }
  .cards { display: grid; grid-template-columns: repeat(auto-fit, minmax(340px, 1fr)); gap: 12px; margin-bottom: 18px; }
  .acard { display: flex; align-items: center; gap: 14px; padding: 10px; border-radius: 10px; background: var(--bg-card); cursor: pointer; min-width: 0; }
  .acard:hover { background: #141417; }
  .acover { width: 64px; flex-shrink: 0; }
  .atext { flex: 1; min-width: 0; }
  .at { font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .am { font-size: 12px; color: var(--text-secondary); margin-top: 4px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 26px 20px; }
  .card { cursor: pointer; min-width: 0; text-align: left; outline: none; }
  .art { position: relative; }
  .fab {
    position: absolute; right: 10px; bottom: 10px; width: 40px; height: 40px; border-radius: 50%; background: #fff; color: #000;
    display: flex; align-items: center; justify-content: center; opacity: 0; transition: opacity 0.15s; box-shadow: 0 6px 16px rgba(0, 0, 0, 0.45);
  }
  .card:hover .fab { opacity: 1; }
  .t { font-size: 14px; font-weight: 600; margin-top: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .artist { text-align: center; }
</style>
