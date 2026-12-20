<script lang="ts">
  import { link } from '../lib/links';
  import { Download, ExternalLink, RotateCw } from 'lucide-svelte';
  import { api, ytBrowseUrl, type YtAlbum, type YtArtistPage } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { downloadAlbum, ytAlbumMenu, artistMenu } from '../lib/menus';
  import Cover from './Cover.svelte';
  import DownloadsPanel from './DownloadsPanel.svelte';

  let { id }: { id: string } = $props();
  let page = $state<YtArtistPage | null>(null);
  let error = $state<string | null>(null);

  async function load() {
    const cur = id;
    error = null; page = null;
    try { const p = await api.ytArtist(cur); if (cur === id) page = p; }
    catch (e) { if (cur === id) error = String(e); }
  }
  $effect(() => { id; load(); app.resetTint(); });

  // Albums first, then singles and EPs, newest first within each.
  const groups = $derived.by(() => {
    if (!page) return [];
    const albums = page.albums.filter((a) => a.kind === 'Album');
    const rest = page.albums.filter((a) => a.kind !== 'Album');
    const byYear = (x: YtAlbum, y: YtAlbum) => (y.year ?? 0) - (x.year ?? 0);
    return [
      { title: 'Albums', items: albums.sort(byYear) },
      { title: 'Singles & EPs', items: rest.sort(byYear) },
    ].filter((g) => g.items.length);
  });
  const local = $derived(page ? app.albums.filter((a) => a.artist.toLowerCase() === page!.name.toLowerCase()) : []);
</script>

<div class="page">
  <div class="main">
    {#if error}
      <div class="error"><p>{error}</p><button class="pill" onclick={load}><RotateCw size={14} /> Retry</button></div>
    {:else if !page}
      <p class="muted">Loading artist…</p>
    {:else}
      <div class="hero">
        <div class="art"><Cover url={page.thumbnail} radius={999} /></div>
        <div>
          <div class="overline">Artist · YouTube Music</div>
          <h1 oncontextmenu={(e) => app.openMenu(e, artistMenu(page!.name, 'yt'))}>{page.name}</h1>
          <div class="count">{page.albums.length} releases{local.length ? ` · ${local.length} in your library` : ''}</div>
          <div class="buttons">
            {#if local.length}<button class="btn-secondary" onclick={() => app.navigate({ page: 'artist', name: local[0].artist })}>Your library</button>{/if}
            <button class="btn-round" title="Open on music.youtube.com" use:link={ytBrowseUrl(id)}><ExternalLink size={17} /></button>
          </div>
        </div>
      </div>
      {#if !page.albums.length}<p class="muted">No albums were found for this artist.</p>{/if}
      {#each groups as g}
        <h2>{g.title}</h2>
        <div class="grid">
          {#each g.items as a (a.browseId)}
            <div class="card" role="button" tabindex="0" onclick={() => app.navigate({ page: 'ytAlbum', id: a.browseId })}
                 onkeydown={(e) => e.key === 'Enter' && app.navigate({ page: 'ytAlbum', id: a.browseId })}
                 oncontextmenu={(e) => app.openMenu(e, ytAlbumMenu(a))}>
              <div class="cover">
                <Cover url={a.thumbnail} />
                <button class="fab" title="Download" onclick={(e) => { e.stopPropagation(); downloadAlbum(a.browseId, a.title); }}><Download size={17} /></button>
              </div>
              <div class="t">{a.title}</div>
              <div class="m">{[a.kind !== 'Album' ? a.kind : '', a.year].filter(Boolean).join(' · ')}</div>
            </div>
          {/each}
        </div>
      {/each}
    {/if}
  </div>
  {#if app.showDownloads}<DownloadsPanel />{/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; display: flex; gap: 28px; align-items: flex-start; }
  .main { flex: 1; min-width: 0; }
  .hero { display: flex; gap: 28px; align-items: center; margin-bottom: 30px; }
  .art { width: 180px; flex-shrink: 0; border-radius: 50%; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55); }
  h1 { font-size: 56px; font-weight: 800; letter-spacing: -1.8px; line-height: 1; margin: 10px 0 10px; overflow-wrap: anywhere; }
  .count { color: var(--text-secondary); font-size: 13px; }
  .buttons { display: flex; gap: 12px; margin-top: 18px; }
  h2 { font-size: 20px; font-weight: 700; margin: 10px 0 14px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 26px 20px; margin-bottom: 30px; }
  .card { cursor: pointer; min-width: 0; outline: none; }
  .cover { position: relative; }
  .fab {
    position: absolute; right: 10px; bottom: 10px; width: 40px; height: 40px; border-radius: 50%; background: #fff; color: #000;
    display: flex; align-items: center; justify-content: center; opacity: 0; transition: opacity 0.15s; box-shadow: 0 6px 16px rgba(0, 0, 0, 0.45);
  }
  .card:hover .fab { opacity: 1; }
  .t { font-size: 14px; font-weight: 600; margin-top: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--accent-badge-text); }
  .error p { white-space: pre-wrap; margin: 0 0 12px; }
</style>
