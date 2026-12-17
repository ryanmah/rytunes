<script lang="ts">
  import { Play, Shuffle, Heart, Ellipsis, AudioLines } from 'lucide-svelte';
  import { api, fmtLong, fmtTime, quality, type Album, type Track } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';

  let { id }: { id: string } = $props();
  let album = $state<Album | null>(null);
  let tracks = $state<Track[]>([]);
  let error = $state<string | null>(null);
  let selected = $state<number | null>(null);

  $effect(() => {
    const cur = id;
    error = null;
    api.album(cur).then((d) => { if (cur === id) { album = d.album; tracks = d.tracks; } }).catch((e) => (error = String(e)));
    app.tintFromAlbum(cur);
  });

  const first = $derived(tracks[0]);
  const bitrate = $derived(first?.bitrate ? `${album?.format} · ${first.bitrate} kbps` : album?.format ?? '');
  const multiDisc = $derived(new Set(tracks.map((t) => t.discNo ?? 1)).size > 1);
</script>

{#if error}
  <div class="page"><p class="err">{error}</p></div>
{:else if album}
  <div class="page">
    <div class="hero">
      <div class="art"><Cover albumId={album.id} /></div>
      <div class="info">
        <div class="overline">Album</div>
        <h1>{album.title}</h1>
        <div class="meta">
          <span class="avatar">{album.artist.slice(0, 1)}</span>
          <span class="artist">{album.artist}</span>
          {#if album.year}<span class="dot">·</span><span>{album.year}</span>{/if}
          <span class="dot">·</span><span>{album.trackCount} tracks ({fmtLong(album.durationMs)})</span>
          {#if bitrate}<span class="badge quality">{bitrate}</span>{/if}
        </div>
        <div class="buttons">
          <button class="btn-primary" onclick={() => api.playAlbum(album!.id)}><Play size={16} fill="#000" /> Play</button>
          <button class="btn-secondary" onclick={() => api.playAlbum(album!.id, undefined, true)}><Shuffle size={16} /> Shuffle</button>
          <button class="btn-round" title="Favourites arrive in a later build" disabled><Heart size={18} color="var(--accent)" /></button>
          <button class="btn-round" title="Album actions arrive in a later build" disabled><Ellipsis size={18} /></button>
        </div>
      </div>
    </div>

    <div class="table">
      <div class="row header">
        <span class="n">#</span><span class="t">Title</span><span class="a">Artist</span><span class="q">Quality</span><span class="d">Time</span>
      </div>
      {#each tracks as t, i (t.id)}
        {@const playing = app.current?.id === t.id}
        {#if multiDisc && (i === 0 || (tracks[i - 1].discNo ?? 1) !== (t.discNo ?? 1))}
          <div class="disc overline">Disc {t.discNo ?? 1}</div>
        {/if}
        <button class="row" class:playing class:selected={selected === i}
                onclick={() => (selected = i)} ondblclick={() => api.playAlbum(album!.id, i)}
                onkeydown={(e) => e.key === 'Enter' && api.playAlbum(album!.id, i)}
                title={t.path}>
          <span class="n tabular">
            {#if playing && app.player.playing}<AudioLines size={14} color="var(--accent)" />{:else}{t.trackNo ?? i + 1}{/if}
          </span>
          <span class="t">{t.title}</span>
          <span class="a">{t.artist}</span>
          <span class="q">{quality(t)}</span>
          <span class="d tabular">{fmtTime(t.durationMs)}</span>
        </button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .hero { display: flex; gap: 32px; align-items: flex-end; margin-bottom: 34px; }
  .art { width: 236px; flex-shrink: 0; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55); border-radius: 4px; }
  .info { min-width: 0; padding-bottom: 4px; }
  h1 { font-size: 58px; font-weight: 800; letter-spacing: -1.8px; line-height: 1; margin: 10px 0 16px; overflow-wrap: anywhere; }
  .meta { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; flex-wrap: wrap; }
  .avatar {
    width: 24px; height: 24px; border-radius: 50%; background: var(--bg-control-active); color: #fff;
    display: inline-flex; align-items: center; justify-content: center; font-size: 11px; font-weight: 700;
  }
  .artist { color: #fff; font-weight: 600; }
  .dot { color: var(--text-tertiary); }
  .buttons { display: flex; gap: 12px; margin-top: 22px; }

  .table { display: flex; flex-direction: column; }
  .row {
    display: grid; grid-template-columns: 44px minmax(0, 3fr) minmax(0, 2fr) 120px 64px; align-items: center;
    height: 38px; padding: 0 10px; font-size: 13px; text-align: left; border-bottom: 1px solid var(--border-table-row);
    border-radius: 0;
  }
  .row:not(.header):hover { background: rgba(255, 255, 255, 0.04); border-radius: 6px; }
  .row.selected { background: rgba(255, 255, 255, 0.07); border-radius: 6px; }
  .row.header {
    font-size: 11px; font-weight: 700; letter-spacing: 1.2px; text-transform: uppercase; color: var(--text-tertiary);
    border-bottom: 1px solid var(--border-table-header); height: 34px;
  }
  .row.playing { background: var(--bg-row-playing); border-radius: 6px; }
  .row.playing .t { color: var(--accent); font-weight: 600; }
  .t { font-weight: 500; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; padding-right: 16px; }
  .a { color: var(--text-secondary); overflow: hidden; white-space: nowrap; text-overflow: ellipsis; padding-right: 16px; }
  .n { color: var(--text-secondary); display: flex; align-items: center; }
  .q { color: var(--text-tertiary); font-size: 12px; text-transform: uppercase; }
  .d { color: var(--text-secondary); text-align: right; }
  .disc { padding: 18px 10px 8px; }
  .err { color: var(--accent-badge-text); }
</style>
