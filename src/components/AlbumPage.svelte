<script lang="ts">
  import { Play, Shuffle, Heart, Ellipsis } from 'lucide-svelte';
  import { api, fmtLong, type Album, type Track } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { albumMenu } from '../lib/menus';
  import Cover from './Cover.svelte';
  import TrackTable from './TrackTable.svelte';

  let { id }: { id: string } = $props();
  let album = $state<Album | null>(null);
  let tracks = $state<Track[]>([]);
  let error = $state<string | null>(null);

  $effect(() => { app.tintFromAlbum(id); });
  $effect(() => {
    const cur = id;
    app.version; // reload after favourites / plays change
    api.album(cur).then((d) => { if (cur === id) { album = d.album; tracks = d.tracks; error = null; } }).catch((e) => (error = String(e)));
  });

  const first = $derived(tracks[0]);
  const badge = $derived(first?.bitrate ? `${album?.format} · ${first.bitrate} kbps` : album?.format ?? '');
  const allFav = $derived(tracks.length > 0 && tracks.every((t) => app.isFav(t)));
  const multiDisc = $derived(new Set(tracks.map((t) => t.discNo ?? 1)).size > 1);
  const discs = $derived.by(() => {
    if (!multiDisc) return [{ disc: 1, tracks }];
    const m = new Map<number, Track[]>();
    for (const t of tracks) m.set(t.discNo ?? 1, [...(m.get(t.discNo ?? 1) ?? []), t]);
    return [...m].map(([disc, tracks]) => ({ disc, tracks }));
  });
</script>

{#if error}
  <div class="page"><p class="err">{error}</p></div>
{:else if album}
  {@const a = album}
  <div class="page">
    <div class="hero">
      <div class="art"><Cover albumId={a.id} /></div>
      <div class="info">
        <div class="overline">Album</div>
        <h1>{a.title}</h1>
        <div class="meta">
          <span class="avatar">{a.artist.slice(0, 1)}</span>
          <button class="artist" onclick={() => app.navigate({ page: 'artist', name: a.artist })}>{a.artist}</button>
          {#if a.year}<span class="dot">·</span><span>{a.year}</span>{/if}
          <span class="dot">·</span><span>{a.trackCount} tracks ({fmtLong(a.durationMs)})</span>
          {#if badge}<span class="badge quality">{badge}</span>{/if}
        </div>
        <div class="buttons">
          <button class="btn-primary" onclick={() => api.playAlbum(a.id)}><Play size={16} fill="#000" /> Play</button>
          <button class="btn-secondary" onclick={() => api.playAlbum(a.id, undefined, true)}><Shuffle size={16} /> Shuffle</button>
          <button class="btn-round" title={allFav ? 'Remove album from favourites' : 'Add album to favourites'}
                  onclick={() => app.setFav(tracks, !allFav)}>
            <Heart size={18} color="var(--accent)" fill={allFav ? 'var(--accent)' : 'none'} />
          </button>
          <button class="btn-round" title="More" onclick={(e) => app.openMenu(e, albumMenu(a).filter((it) => !('label' in it) || it.label !== 'Go to album'))}>
            <Ellipsis size={18} />
          </button>
        </div>
      </div>
    </div>

    {#each discs as d, k}
      {#if multiDisc}<div class="disc overline">Disc {d.disc}</div>{/if}
      <TrackTable tracks={d.tracks} header={k === 0} columns={['index', 'title', 'artist', 'quality', 'heart', 'time']}
                  onplay={(_, i) => api.playAlbum(a.id, tracks.indexOf(d.tracks[i]))} />
    {/each}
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
  .artist:hover { text-decoration: underline; }
  .dot { color: var(--text-tertiary); }
  .buttons { display: flex; gap: 12px; margin-top: 22px; }
  .disc { padding: 20px 10px 8px; }
  .err { color: var(--accent-badge-text); }
</style>
