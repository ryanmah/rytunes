<script lang="ts">
  import { Play, Shuffle, PanelLeft, Search, User } from 'lucide-svelte';
  import { api, fmtLong, type Album, type ArtistSummary, type Track } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import { albumMenu, artistMenu } from '../lib/menus';
  import { artistTracks } from '../lib/artist';
  import Cover from './Cover.svelte';
  import AlbumGrid from './AlbumGrid.svelte';
  import TrackTable from './TrackTable.svelte';

  let { name }: { name?: string } = $props();
  let artists = $state<ArtistSummary[]>(pre.peek('artists') ?? []);
  let filter = $state('');
  let listOpen = $state(localStorage.getItem('artists.listOpen') !== '0');
  let albums = $state<Album[]>([]);
  let appearsOn = $state<Album[]>([]);
  let tracks = $state<Record<string, Track[]>>({});
  let right: HTMLDivElement;

  $effect(() => { app.resetTint(); });
  $effect(() => { app.version; pageData.artists().then((a) => (artists = a)); });
  $effect(() => { localStorage.setItem('artists.listOpen', listOpen ? '1' : '0'); });

  const shownArtists = $derived(filter ? artists.filter((a) => a.name.toLowerCase().includes(filter.toLowerCase())) : artists);
  const current = $derived(name ? artists.find((a) => a.name === name) ?? null : null);
  const totals = $derived({
    albums: artists.reduce((n, a) => n + a.albumCount, 0),
    tracks: artists.reduce((n, a) => n + a.trackCount, 0),
  });

  $effect(() => {
    const n = name;
    app.version;
    right?.scrollTo(0, 0);
    if (!n) { albums = []; appearsOn = []; tracks = {}; return; }
    api.artist(n).then(async (d) => {
      if (n !== name) return;
      albums = d.albums;
      appearsOn = d.appearsOn;
      const all = await Promise.all([...d.albums, ...d.appearsOn].map((a) => api.album(a.id)));
      if (n === name) tracks = Object.fromEntries(all.map((x) => [x.album.id, x.tracks]));
    });
  });

  async function playArtist(shuffle = false) {
    const t = albums.flatMap((a) => tracks[a.id] ?? []);
    const ids = (t.length ? t : await artistTracks(albums)).map((x) => x.id);
    if (ids.length) api.playTracks(ids, undefined, shuffle || undefined);
  }
  const select = (n?: string) => app.replace({ page: 'artists', name: n });
</script>

<div class="split">
  {#if listOpen}
    <aside>
      <label class="filter">
        <Search size={14} color="#8a8a92" />
        <input placeholder="Filter artists" bind:value={filter} />
      </label>
      <div class="list">
        <button class="artist" class:sel={!name} onclick={() => select()}>
          <span class="avatar all"><User size={18} /></span>
          <span class="text"><span class="n">All artists</span><span class="c">{artists.length} artists</span></span>
        </button>
        {#each shownArtists as a (a.name)}
          <button class="artist" class:sel={name === a.name} onclick={() => select(a.name)}
                  ondblclick={() => app.navigate({ page: 'artist', name: a.name })}
                  oncontextmenu={(e) => app.openMenu(e, artistMenu(a.name, 'library', () => app.navigate({ page: 'artist', name: a.name })))}>
            <span class="avatar"><Cover albumId={a.coverAlbumId} radius={20} /></span>
            <span class="text"><span class="n">{a.name}</span><span class="c">{a.albumCount} {a.albumCount === 1 ? 'album' : 'albums'}</span></span>
          </button>
        {/each}
      </div>
    </aside>
  {/if}

  <div class="right" bind:this={right}>
    <div class="head">
      <button class="icon-btn panel" title={listOpen ? 'Hide artist list' : 'Show artist list'} onclick={() => (listOpen = !listOpen)}><PanelLeft size={18} /></button>
      <div class="title">
        <h1 oncontextmenu={(e) => current && app.openMenu(e, artistMenu(current.name, 'library'))}>{current?.name ?? 'All artists'}</h1>
        <div class="count">
          {#if current}{current.albumCount} {current.albumCount === 1 ? 'album' : 'albums'} · {current.trackCount} songs · {fmtLong(current.durationMs)}
          {:else}{artists.length} artists · {totals.albums} albums · {totals.tracks} songs{/if}
        </div>
      </div>
      {#if current}
        <button class="pill selected" onclick={() => playArtist()}><Play size={13} fill="#000" /> Play</button>
        <button class="pill" onclick={() => playArtist(true)}><Shuffle size={13} /> Shuffle</button>
        <button class="pill" onclick={() => app.navigate({ page: 'artist', name: current.name })}>Artist page</button>
      {/if}
    </div>

    {#if !current}
      <div class="all"><AlbumGrid albums={app.albums.slice().sort((a, b) => a.artist.localeCompare(b.artist) || (a.year ?? 0) - (b.year ?? 0))} min={150} /></div>
    {:else}
      {#each albums as a (a.id)}
        <section role="group" oncontextmenu={(e) => app.openMenu(e, albumMenu(a))}>
          <button class="cover" onclick={() => app.navigate({ page: 'album', id: a.id })}><Cover albumId={a.id} /></button>
          <div class="body">
            <div class="ahead">
              <button class="atitle" onclick={() => app.navigate({ page: 'album', id: a.id })}>{a.title}</button>
              <span class="year">{a.year ?? ''}</span>
            </div>
            <TrackTable tracks={tracks[a.id] ?? []} header={false} columns={['index', 'title', 'heart', 'time']}
                        onplay={(_, i) => api.playAlbum(a.id, i)} />
          </div>
        </section>
      {/each}
      {#if appearsOn.length}
        <div class="overline appears">Appears on</div>
      {#each appearsOn as a (a.id)}
        <section role="group" oncontextmenu={(e) => app.openMenu(e, albumMenu(a))}>
          <button class="cover" onclick={() => app.navigate({ page: 'album', id: a.id })}><Cover albumId={a.id} /></button>
          <div class="body">
            <div class="ahead">
              <button class="atitle" onclick={() => app.navigate({ page: 'album', id: a.id })}>{a.title}</button>
              <span class="year">{a.artist}{a.year ? ` · ${a.year}` : ''}</span>
            </div>
            <TrackTable tracks={tracks[a.id] ?? []} header={false} columns={['index', 'title', 'heart', 'time']}
                        onplay={(_, i) => api.playAlbum(a.id, i)} />
          </div>
        </section>
      {/each}
      {/if}
    {/if}
  </div>
</div>

<style>
  .split { display: flex; height: 100%; min-height: 0; }
  aside { width: 270px; flex-shrink: 0; background: var(--bg-panel); display: flex; flex-direction: column; min-height: 0; border-radius: 0 10px 0 0; }
  .filter { margin: 12px; height: 34px; border-radius: 999px; background: var(--bg-input); display: flex; align-items: center; gap: 8px; padding: 0 12px; }
  .filter input { flex: 1; background: none; border: 0; outline: none; font-size: 13px; min-width: 0; }
  .filter input::placeholder { color: var(--text-tertiary); }
  .list { overflow-y: auto; padding: 0 8px 12px; flex: 1; }
  .artist { display: flex; align-items: center; gap: 12px; width: 100%; padding: 7px 8px; border-radius: 8px; text-align: left; }
  .artist:hover { background: rgba(255, 255, 255, 0.04); }
  .artist.sel { background: var(--bg-control); }
  .avatar { width: 40px; height: 40px; border-radius: 50%; overflow: hidden; flex-shrink: 0; }
  .avatar.all { background: var(--bg-control-active); display: flex; align-items: center; justify-content: center; color: var(--text-secondary); }
  .text { display: flex; flex-direction: column; min-width: 0; }
  .n { font-size: 14px; font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sel .n { font-weight: 600; }
  .c { font-size: 12px; color: var(--text-tertiary); margin-top: 2px; }

  .right { flex: 1; min-width: 0; overflow-y: auto; padding: 0 var(--pad-x) 48px 28px; }
  .head {
    position: sticky; top: 0; z-index: 5; display: flex; align-items: center; gap: 10px; padding: 8px 0 16px;
    background: rgba(0, 0, 0, 0.45); backdrop-filter: blur(24px); -webkit-backdrop-filter: blur(24px);
    border-bottom: 1px solid var(--border-subtle); margin: 0 calc(var(--pad-x) * -1) 20px -28px; padding-left: 28px; padding-right: var(--pad-x);
  }
  .panel { background: var(--bg-input); }
  .title { flex: 1; min-width: 0; margin-left: 6px; }
  h1 { font-size: 28px; font-weight: 800; letter-spacing: -0.6px; margin: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .count { font-size: 12px; color: var(--text-secondary); margin-top: 4px; }
  section { display: flex; gap: 28px; padding: 0 0 28px; margin-bottom: 28px; border-bottom: 1px solid var(--border-subtle); }
  .cover { width: 200px; flex-shrink: 0; align-self: flex-start; }
  .body { flex: 1; min-width: 0; }
  .ahead { display: flex; justify-content: space-between; align-items: baseline; padding: 4px 10px 10px; }
  .atitle { font-size: 20px; font-weight: 700; text-align: left; }
  .atitle:hover { text-decoration: underline; }
  .year { color: var(--text-tertiary); font-size: 13px; }
  .appears { margin: 0 0 18px; }
</style>
