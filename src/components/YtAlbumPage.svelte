<script lang="ts">
  import { Play, Shuffle, Download, ExternalLink, RotateCw, Check } from 'lucide-svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { api, fmtLong, joinArtists, ytBrowseUrl, type YtAlbum } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { downloadAlbum } from '../lib/menus';
  import Cover from './Cover.svelte';
  import YtSongTable from './YtSongTable.svelte';
  import DownloadsPanel from './DownloadsPanel.svelte';

  let { id, playlist = false }: { id: string; playlist?: boolean } = $props();
  let album = $state<YtAlbum | null>(null);
  let error = $state<string | null>(null);

  async function load() {
    const cur = id;
    error = null; album = null;
    try { const a = playlist ? await api.ytPlaylist(cur) : await api.ytAlbum(cur); if (cur === id) album = a; }
    catch (e) { if (cur === id) error = String(e); }
  }
  $effect(() => { id; load(); app.resetTint(); });

  // Playlist songs keep their own artists and albums.
  const artist = $derived(album && !playlist ? joinArtists(album.artists) : '');
  const inLib = $derived(album ? album.tracks.filter((t) => app.ytInLibrary.has(t.videoId)).length : 0);
  const total = $derived(album ? album.tracks.reduce((n, t) => n + t.durationSec * 1000, 0) : 0);
  async function downloadPlaylist(a: YtAlbum) {
    const todo = a.tracks.filter((t) => !app.ytInLibrary.has(t.videoId));
    try { const n = await api.ytDownload(todo, ''); app.notify(`Downloading ${n} ${n === 1 ? 'song' : 'songs'} from “${a.title}”`); }
    catch (e) { app.notify(String(e)); }
  }
  function shuffle() {
    if (!album) return;
    api.setShuffle(true);
    api.ytPlay(album.tracks, Math.floor(Math.random() * album.tracks.length), artist);
  }
</script>

<div class="page">
  <div class="main">
    {#if error}
      <div class="error"><p>{error}</p><button class="pill" onclick={load}><RotateCw size={14} /> Retry</button></div>
    {:else if !album}
      <p class="muted">Loading {playlist ? 'playlist' : 'album'}…</p>
    {:else}
      {@const a = album}
      <div class="hero">
        <div class="art"><Cover url={a.thumbnail} /></div>
        <div class="info">
          <div class="overline">{a.kind || 'Album'} · YouTube Music</div>
          <h1>{a.title}</h1>
          <div class="meta">
            {#each a.artists as ar, k}{#if k}<span>,</span>{/if}
              {#if ar.id}<button class="artist" onclick={() => app.navigate({ page: 'ytArtist', id: ar.id })}>{ar.name}</button>{:else}<span class="artist">{ar.name}</span>{/if}
            {/each}
            {#if a.year}<span class="dot">·</span><span>{a.year}</span>{/if}
            <span class="dot">·</span><span>{a.tracks.length} songs ({fmtLong(total)})</span>
            {#if inLib}<span class="badge quality"><Check size={10} /> {inLib} of {a.tracks.length} in library</span>{/if}
          </div>
          <div class="buttons">
            <button class="btn-primary" disabled={!a.tracks.length} onclick={() => api.ytPlay(a.tracks, 0, artist)}><Play size={16} fill="#000" /> Play</button>
            <button class="btn-secondary" disabled={!a.tracks.length} onclick={shuffle}><Shuffle size={16} /> Shuffle</button>
            <button class="btn-secondary" disabled={!a.tracks.length || inLib === a.tracks.length} onclick={() => playlist ? downloadPlaylist(a) : downloadAlbum(a.browseId, a.title)}>
              <Download size={16} /> {inLib === a.tracks.length && inLib ? 'In library' : inLib ? 'Download the rest' : playlist ? 'Download all' : 'Download album'}
            </button>
            <button class="btn-round" title="Open on music.youtube.com" onclick={() => openUrl(ytBrowseUrl(a.browseId))}><ExternalLink size={17} /></button>
          </div>
        </div>
      </div>
      {#if a.tracks.length}
        <YtSongTable tracks={a.tracks} albumArtist={artist} showAlbum={playlist} numbered />
      {:else}
        <p class="muted">None of this album's songs can be played here.</p>
      {/if}
    {/if}
  </div>
  {#if app.showDownloads}<DownloadsPanel />{/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; display: flex; gap: 28px; align-items: flex-start; }
  .main { flex: 1; min-width: 0; }
  .hero { display: flex; gap: 28px; align-items: flex-end; margin-bottom: 30px; }
  .art { width: 220px; flex-shrink: 0; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55); border-radius: 4px; }
  .info { min-width: 0; }
  h1 { font-size: 48px; font-weight: 800; letter-spacing: -1.4px; line-height: 1.02; margin: 10px 0 14px; overflow-wrap: anywhere; }
  .meta { display: flex; align-items: center; gap: 6px; color: var(--text-secondary); font-size: 13px; flex-wrap: wrap; }
  .artist { color: #fff; font-weight: 600; }
  button.artist:hover { text-decoration: underline; }
  .dot { color: var(--text-tertiary); }
  .badge { display: inline-flex; align-items: center; gap: 4px; margin-left: 4px; }
  .buttons { display: flex; gap: 12px; margin-top: 20px; flex-wrap: wrap; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--accent-badge-text); }
  .error p { white-space: pre-wrap; margin: 0 0 12px; }
</style>
