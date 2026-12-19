<script lang="ts">
  // YouTube Music songs with their library / download state, per the design:
  // In library ✓ · Download · progress bar · Queued.
  import { Check, Download, Play, AudioLines, RotateCcw } from 'lucide-svelte';
  import { api, fmtTime, joinArtists, type YtTrack } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { download, ytSongMenu } from '../lib/menus';
  import Cover from './Cover.svelte';

  let { tracks, albumArtist = '', showAlbum = true, numbered = false }:
    { tracks: YtTrack[]; albumArtist?: string; showAlbum?: boolean; numbered?: boolean } = $props();

  const play = (i: number) => api.ytPlay(tracks, i, albumArtist);
  const playingId = $derived(app.current?.youtubeId ?? null);
</script>

<div class="table" class:no-album={!showAlbum}>
  <div class="row header">
    <span>{numbered ? '#' : 'Song'}</span>{#if numbered}<span>Title</span>{/if}
    {#if showAlbum}<span>Album</span>{/if}<span class="r">Time</span><span></span>
  </div>
  {#each tracks as t, i (t.videoId + i)}
    {@const dl = app.dlStatus(t.videoId)}
    {@const inLib = app.ytInLibrary.has(t.videoId)}
    {@const playing = playingId === t.videoId}
    <div class="row" class:playing role="row" tabindex="-1" ondblclick={() => play(i)}
         oncontextmenu={(e) => app.openMenu(e, ytSongMenu(t, tracks, i, albumArtist))}>
      {#if numbered}
        <span class="n tabular">{#if playing && app.player.playing}<AudioLines size={14} color="var(--accent)" />{:else}{t.trackNo ?? i + 1}{/if}</span>
      {/if}
      <span class="song">
        {#if !numbered}
          <button class="thumb" title="Play" onclick={() => play(i)}>
            <Cover url={t.thumbnail} radius={3} />
            <span class="hover"><Play size={14} fill="#fff" /></span>
          </button>
        {/if}
        <span class="text">
          <button class="title tlink" title="Play" onclick={() => play(i)} ondblclick={(e) => e.stopPropagation()}>{t.title}</button>
          <span class="artists">
            {#each t.artists as a, k}{#if k}{', '}{/if}{#if a.id}<button onclick={() => app.navigate({ page: 'ytArtist', id: a.id })}>{a.name}</button>{:else}{a.name}{/if}{/each}
          </span>
        </span>
      </span>
      {#if showAlbum}
        <span class="album">{#if t.albumId}<button onclick={() => app.navigate({ page: 'ytAlbum', id: t.albumId })}>{t.album}</button>{:else}{t.album}{/if}</span>
      {/if}
      <span class="time tabular">{t.durationSec ? fmtTime(t.durationSec * 1000) : ''}</span>
      <span class="status">
        {#if dl?.status === 'downloading'}
          <span class="bar"><span style:width="{dl.progress}%"></span></span><span class="pct tabular">{dl.progress}%</span>
        {:else if dl?.status === 'queued'}
          <span class="muted">Queued</span>
        {:else if dl?.status === 'failed'}
          <button class="dl failed" title={dl.error ?? ''} onclick={() => download([t], albumArtist)}><RotateCcw size={12} /> Retry</button>
        {:else if inLib || dl?.status === 'done' || dl?.status === 'skipped'}
          <span class="inlib"><Check size={13} /> In library</span>
        {:else}
          <button class="dl" onclick={() => download([t], albumArtist)}><Download size={12} /> Download</button>
        {/if}
      </span>
    </div>
  {/each}
</div>

<style>
  .row {
    display: grid; grid-template-columns: minmax(0, 3fr) minmax(0, 2fr) 60px 130px; align-items: center; gap: 12px;
    min-height: 52px; padding: 0 10px; border-bottom: 1px solid var(--border-table-row); font-size: 13px;
  }
  .no-album .row { grid-template-columns: minmax(0, 1fr) 60px 130px; }
  .table:has(.n) .row { grid-template-columns: 34px minmax(0, 1fr) 60px 130px; min-height: 44px; }
  /* Numbered with an album column (playlists). */
  .table:not(.no-album):has(.n) .row { grid-template-columns: 34px minmax(0, 3fr) minmax(0, 2fr) 60px 130px; }
  .table:has(.n) .row:not(.header) .song { padding-left: 0; }
  .row:not(.header):hover { background: rgba(255, 255, 255, 0.04); border-radius: 6px; }
  .row.playing { background: var(--bg-row-playing); border-radius: 6px; }
  .row.playing .title { color: var(--accent); }
  .header { min-height: 34px; font-size: 11px; font-weight: 700; letter-spacing: 1.2px; text-transform: uppercase; color: var(--text-tertiary); border-bottom-color: var(--border-table-header); }
  .r { text-align: right; }
  .n { color: var(--text-secondary); display: flex; align-items: center; }
  .song { display: flex; align-items: center; gap: 12px; min-width: 0; }
  .thumb { width: 40px; flex-shrink: 0; position: relative; }
  .hover { position: absolute; inset: 0; display: none; align-items: center; justify-content: center; background: rgba(0, 0, 0, 0.55); border-radius: 3px; }
  .thumb:hover .hover { display: flex; }
  .text { display: flex; flex-direction: column; min-width: 0; }
  .title { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .artists { color: var(--text-secondary); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-top: 2px; }
  .artists button:hover, .album button:hover { text-decoration: underline; color: #fff; }
  .album { color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .album button { text-align: left; max-width: 100%; overflow: hidden; text-overflow: ellipsis; }
  .time { color: var(--text-secondary); text-align: right; }
  .status { display: flex; justify-content: flex-end; align-items: center; gap: 8px; font-size: 12px; }
  .dl {
    height: 26px; padding: 0 10px; border-radius: 999px; border: 1px solid var(--border-strong); display: inline-flex;
    align-items: center; gap: 5px; font-size: 12px; font-weight: 600;
  }
  .dl:hover { border-color: #fff; }
  .dl.failed { color: var(--accent-badge-text); border-color: rgba(255, 59, 78, 0.4); }
  .inlib { display: inline-flex; align-items: center; gap: 4px; color: #e8e8ec; font-weight: 600; }
  .muted { color: var(--text-tertiary); }
  .bar { width: 70px; height: 3px; background: var(--track-inactive); border-radius: 3px; overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 0.3s; }
  .pct { color: var(--accent-badge-text); font-weight: 600; width: 32px; text-align: right; }
  .tlink { text-align: left; font: inherit; font-weight: 600; color: inherit; cursor: pointer; max-width: 100%; }
  .tlink:hover { text-decoration: underline; }
</style>
