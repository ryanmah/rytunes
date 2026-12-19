<script lang="ts">
  import { Play, Shuffle, LayoutGrid, List, ChevronDown, FolderOpen } from 'lucide-svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, fmtLong, type Album, type Track } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';
  import AlbumGrid from './AlbumGrid.svelte';
  import TrackTable from './TrackTable.svelte';
  import { albumMenu } from '../lib/menus';
  import FilterField from './FilterField.svelte';
  import { untrack } from 'svelte';

  let { q = '' }: { q?: string } = $props();
  let text = $state(untrack(() => q));
  // Coming from search ("See all albums") shows all of them, not the last category.
  let filter = $state<Filter>(untrack(() => q) ? 'all' : (localStorage.getItem('albums.filter') as Filter) || 'all');

  type Filter = 'all' | 'recent' | 'lossless' | 'youtube';
  type Sort = 'artist' | 'title' | 'year' | 'added';
  const sortLabels: Record<Sort, string> = { artist: 'Artist A–Z', title: 'Title A–Z', year: 'Year (newest)', added: 'Recently added' };


  let sort = $state<Sort>((localStorage.getItem('albums.sort') as Sort) || 'artist');
  let view = $state<'grid' | 'list'>((localStorage.getItem('albums.view') as 'grid' | 'list') || 'grid');
  let sortOpen = $state(false);
  $effect(() => { localStorage.setItem('albums.filter', filter); localStorage.setItem('albums.sort', sort); localStorage.setItem('albums.view', view); });
  $effect(() => { app.resetTint(); });

  const cmp = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: 'base', numeric: true });

  const shown = $derived.by(() => {
    let list = app.albums.slice();
    const words = text.toLowerCase().split(/\s+/).filter(Boolean);
    if (words.length) list = list.filter((a) => { const hay = `${a.title} ${a.artist} ${a.year ?? ''}`.toLowerCase(); return words.every((w) => hay.includes(w)); });
    if (filter === 'lossless') list = list.filter((a) => a.lossless);
    if (filter === 'youtube') list = list.filter((a) => a.fromYoutube);
    if (filter === 'recent') {
      const newest = Math.max(0, ...list.map((a) => a.addedAt));
      list = list.filter((a) => a.addedAt >= newest - 30 * 86400);
    }
    const sorters: Record<Sort, (a: Album, b: Album) => number> = {
      artist: (a, b) => cmp(a.artist, b.artist) || (a.year ?? 0) - (b.year ?? 0) || cmp(a.title, b.title),
      title: (a, b) => cmp(a.title, b.title),
      year: (a, b) => (b.year ?? 0) - (a.year ?? 0) || cmp(a.title, b.title),
      added: (a, b) => b.addedAt - a.addedAt || cmp(a.title, b.title),
    };
    return list.sort(sorters[sort]);
  });

  const stats = $derived(app.info?.stats);

  // List view loads each visible album's tracks on demand.
  let tracks = $state<Record<string, Track[]>>({});
  $effect(() => {
    if (view !== 'list') return;
    for (const a of shown) {
      if (!tracks[a.id]) api.album(a.id).then((d) => (tracks[a.id] = d.tracks));
    }
  });

  async function chooseFolder() {
    const dir = await open({ directory: true, title: 'Choose your music folder' });
    if (typeof dir === 'string') await api.setLibraryFolder(dir);
  }
</script>

<svelte:window onclick={() => (sortOpen = false)} />

<div class="page">
  <div class="head">
    <div>
      <div class="overline">My collection</div>
      <h1>Albums</h1>
      {#if stats}
        <div class="count">{#if text}{shown.length} of {stats.albums} albums{:else}{stats.albums} albums · {stats.tracks} tracks · {fmtLong(stats.durationMs)}{/if}</div>
      {/if}
    </div>
    <div class="controls">
      <FilterField bind:value={text} placeholder="Filter albums" />
      {#each [['all', 'All'], ['recent', 'Recently added'], ['lossless', 'Lossless'], ['youtube', 'From YouTube']] as [k, label]}
        <button class="pill" class:selected={filter === k} onclick={() => (filter = k as Filter)}>{label}</button>
      {/each}
      <div class="sort">
        <button class="pill" onclick={(e) => { e.stopPropagation(); sortOpen = !sortOpen; }}>
          Sort: {sortLabels[sort]} <ChevronDown size={14} />
        </button>
        {#if sortOpen}
          <div class="menu">
            {#each Object.entries(sortLabels) as [k, label]}
              <button class:on={sort === k} onclick={() => (sort = k as Sort)}>{label}</button>
            {/each}
          </div>
        {/if}
      </div>
      <div class="toggle">
        <button class:on={view === 'grid'} onclick={() => (view = 'grid')} title="Grid"><LayoutGrid size={15} /></button>
        <button class:on={view === 'list'} onclick={() => (view = 'list')} title="List"><List size={15} /></button>
      </div>
    </div>
  </div>

  {#if app.info && !app.info.folder}
    <div class="empty">
      <h2>Point ryTunes at your music</h2>
      <p>Pick the folder that holds your music files. ryTunes reads the tags and covers and keeps the library up to date each time it starts.</p>
      <button class="btn-primary" onclick={chooseFolder}><FolderOpen size={18} /> Choose music folder</button>
    </div>
  {:else if shown.length === 0}
    <div class="empty">
      {#if app.scan}
        <p>Scanning your music… {app.scan.done} of {app.scan.total} files</p>
      {:else if text}
        <p>No albums match “{text}”.</p>
        <button class="pill" onclick={() => (text = '')}>Clear filter</button>
      {:else if filter === 'youtube'}
        <p>Albums you download from YouTube Music show up here.</p>
        <button class="pill" onclick={() => app.navigate({ page: 'yt' })}>Go to YouTube Music</button>
      {:else}
        <p>No albums found in {app.info?.folder}.</p>
      {/if}
    </div>
  {:else if view === 'grid'}
    <AlbumGrid albums={shown} />
  {:else}
    <div class="list">
      {#each shown as a (a.id)}
        <section role="group" oncontextmenu={(e) => app.openMenu(e, albumMenu(a))}>
          <button class="lcover" onclick={() => app.navigate({ page: 'album', id: a.id })}><Cover albumId={a.id} /></button>
          <div class="lbody">
            <div class="lhead">
              <div>
                <button class="ltitle" onclick={() => app.navigate({ page: 'album', id: a.id })}>{a.title}</button>
                <button class="lartist" onclick={() => app.navigate({ page: 'artist', name: a.artist })}>{a.artist}</button>
                <div class="lmeta">{[a.year, `${a.trackCount} songs`, fmtLong(a.durationMs), a.format].filter(Boolean).join(' · ')}</div>
              </div>
              <div class="lbtns">
                <button class="pill selected" onclick={() => api.playAlbum(a.id)}><Play size={14} fill="#000" /> Play</button>
                <button class="pill" onclick={() => api.playAlbum(a.id, undefined, true)}><Shuffle size={14} /> Shuffle</button>
              </div>
            </div>
            <TrackTable tracks={tracks[a.id] ?? []} header={false} columns={['index', 'title', 'heart', 'time']}
                        onplay={(_, i) => api.playAlbum(a.id, i)} />
          </div>
        </section>
      {/each}
    </div>
  {/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .head { display: flex; align-items: flex-end; justify-content: space-between; gap: 24px; margin-bottom: 26px; flex-wrap: wrap; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; line-height: 1; margin: 8px 0 10px; }
  .count { color: var(--text-secondary); font-size: 14px; }
  .controls { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .sort { position: relative; }
  .menu {
    position: absolute; right: 0; top: 40px; z-index: 20; background: var(--bg-popover); backdrop-filter: var(--blur); border: 1px solid var(--border-strong);
    border-radius: 10px; padding: 6px; min-width: 180px; box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
  }
  .menu button { display: block; width: 100%; text-align: left; padding: 8px 10px; border-radius: 6px; font-size: 13px; color: var(--text-secondary); }
  .menu button:hover { background: var(--bg-control-active); color: #fff; }
  .menu button.on { color: #fff; font-weight: 600; }
  .toggle { display: flex; background: var(--bg-control); border-radius: 999px; padding: 3px; margin-left: 4px; }
  .toggle button { width: 30px; height: 28px; border-radius: 999px; display: inline-flex; align-items: center; justify-content: center; color: var(--text-secondary); }
  .toggle button.on { background: #fff; color: #000; }


  .list section { display: flex; gap: 32px; padding: 28px 0; border-top: 1px solid var(--border-subtle); }
  .list section:first-child { border-top: 0; padding-top: 0; }
  .lcover { width: 240px; flex-shrink: 0; align-self: flex-start; }
  .lbody { flex: 1; min-width: 0; }
  .lhead { display: flex; justify-content: space-between; gap: 16px; margin-bottom: 14px; }
  .ltitle { font-size: 24px; font-weight: 800; letter-spacing: -0.4px; text-align: left; }
  .lartist { color: var(--accent); font-size: 15px; font-weight: 600; margin-top: 4px; display: block; }
  .lartist:hover { text-decoration: underline; }
  .lmeta { color: var(--text-tertiary); font-size: 12px; margin-top: 6px; }
  .lbtns { display: flex; gap: 8px; align-items: flex-start; }

  .empty { padding: 80px 0; max-width: 520px; color: var(--text-secondary); line-height: 1.55; }
  .empty h2 { color: #fff; font-size: 24px; font-weight: 800; margin: 0 0 8px; }
  .empty p { margin: 0 0 22px; }
</style>
