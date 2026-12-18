<script lang="ts">
  import { RotateCw, Download } from 'lucide-svelte';
  import { api, joinArtists, type LibrarySearch, type YtAlbum } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { downloadAlbum, ytAlbumMenu } from '../lib/menus';
  import Cover from './Cover.svelte';
  import AlbumGrid from './AlbumGrid.svelte';
  import TrackTable from './TrackTable.svelte';
  import YtSongTable from './YtSongTable.svelte';

  let { q }: { q: string } = $props();
  let lib = $state<LibrarySearch | null>(null);
  let ytError = $state<string | null>(null);
  let ytLoading = $state(false);
  let ytTimer = 0;

  $effect(() => { app.resetTint(); });
  // Library results come straight back; YouTube waits until typing pauses.
  $effect(() => {
    const query = q;
    app.version;
    api.searchLibrary(query).then((r) => { if (q === query) lib = r; });
  });
  async function loadYt(force = false) {
    const query = q;
    if (app.ytResults[query] && !force) return;
    ytLoading = true; ytError = null;
    try { app.ytResults[query] = await api.ytSearch(query); }
    catch (e) { if (q === query) ytError = String(e); }
    finally { if (q === query) ytLoading = false; }
  }
  $effect(() => {
    q;
    clearTimeout(ytTimer);
    ytError = null;
    ytTimer = window.setTimeout(() => loadYt(), 450);
    return () => clearTimeout(ytTimer);
  });

  const yt = $derived(app.ytResults[q]);
  const libEmpty = $derived(!!lib && !lib.albums.length && !lib.artists.length && !lib.tracks.length);
  const meta = (a: YtAlbum) => [a.kind, a.year, joinArtists(a.artists)].filter(Boolean).join(' · ');
</script>

<div class="page">
  <div class="overline">Search</div>
  <h1>“{q}”</h1>

  <section>
    <div class="sechead"><h2>In your library</h2></div>
    {#if !lib}
      <p class="muted">Searching your library…</p>
    {:else if libEmpty}
      <p class="muted">Nothing in your library matches. YouTube Music results are below.</p>
    {:else}
      {#if lib.artists.length}
        <div class="artists">
          {#each lib.artists as a (a.name)}
            <button class="artist" onclick={() => app.navigate({ page: 'artist', name: a.name })}>
              <Cover albumId={a.coverAlbumId} radius={999} />
              <span class="t">{a.name}</span>
              <span class="m">{a.albumCount} {a.albumCount === 1 ? 'album' : 'albums'}</span>
            </button>
          {/each}
        </div>
      {/if}
      {#if lib.albums.length}
        <h3>Albums</h3>
        <AlbumGrid albums={lib.albums} min={150} />
      {/if}
      {#if lib.tracks.length}
        <h3>Songs</h3>
        <TrackTable tracks={lib.tracks} thumbs numbering="position" columns={['index', 'title', 'artist', 'album', 'heart', 'time']}
                    onplay={(list, i) => api.playTracks(list.map((t) => t.id), i)} />
      {/if}
    {/if}
  </section>

  <section>
    <div class="sechead">
      <h2>YouTube Music</h2>
      <button class="pill" onclick={() => app.navigate({ page: 'yt', q })}>Open in YouTube Music</button>
    </div>
    {#if ytError}
      <div class="error"><p>{ytError}</p><button class="pill" onclick={() => loadYt(true)}><RotateCw size={14} /> Retry</button></div>
    {:else if !yt}
      <p class="muted">{ytLoading ? 'Searching YouTube Music…' : ''}</p>
    {:else}
      {#if yt.songs.length}<YtSongTable tracks={yt.songs.slice(0, 10)} />{/if}
      {#if yt.albums.length}
        <h3>Albums</h3>
        <div class="grid">
          {#each yt.albums.slice(0, 12) as a (a.browseId)}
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
      {/if}
      {#if yt.artists.length}
        <h3>Artists</h3>
        <div class="artists">
          {#each yt.artists.slice(0, 10) as a (a.browseId)}
            <button class="artist" onclick={() => app.navigate({ page: 'ytArtist', id: a.browseId })}>
              <Cover url={a.thumbnail} radius={999} />
              <span class="t">{a.name}</span>
              <span class="m">YouTube Music</span>
            </button>
          {/each}
        </div>
      {/if}
      {#if !yt.songs.length && !yt.albums.length && !yt.artists.length}<p class="muted">No results on YouTube Music.</p>{/if}
    {/if}
  </section>
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  h1 { font-size: 40px; font-weight: 800; letter-spacing: -1px; margin: 8px 0 22px; overflow-wrap: anywhere; }
  section { margin-bottom: 40px; }
  .sechead { display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px; border-bottom: 1px solid var(--border-subtle); padding-bottom: 10px; }
  h2 { font-size: 22px; font-weight: 800; margin: 0; }
  h3 { font-size: 15px; font-weight: 700; margin: 24px 0 12px; color: var(--text-secondary); }
  .muted { color: var(--text-secondary); }
  .error { color: var(--accent-badge-text); }
  .error p { white-space: pre-wrap; margin: 0 0 12px; }
  .artists { display: grid; grid-template-columns: repeat(auto-fill, minmax(130px, 1fr)); gap: 20px; margin-bottom: 8px; }
  .artist { display: flex; flex-direction: column; align-items: center; gap: 4px; text-align: center; min-width: 0; }
  .artist .t { font-size: 14px; font-weight: 600; margin-top: 8px; max-width: 100%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .artist .m { font-size: 12px; color: var(--text-tertiary); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 24px 20px; }
  .card { cursor: pointer; min-width: 0; outline: none; }
  .art { position: relative; }
  .fab {
    position: absolute; right: 10px; bottom: 10px; width: 38px; height: 38px; border-radius: 50%; background: #fff; color: #000;
    display: flex; align-items: center; justify-content: center; opacity: 0; transition: opacity 0.15s;
  }
  .card:hover .fab { opacity: 1; }
  .card .t { font-size: 14px; font-weight: 600; margin-top: 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .card .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
</style>
