<script lang="ts">
  import { untrack } from 'svelte';
  import { Play, Shuffle } from 'lucide-svelte';
  import { api, fmtLong, type Track } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import TrackTable from './TrackTable.svelte';
  import FilterField from './FilterField.svelte';

  let { q = '' }: { q?: string } = $props();
  let tracks = $state<Track[]>(pre.peek('tracks') ?? []);
  let filter = $state(untrack(() => q));
  $effect(() => { app.resetTint(); });
  $effect(() => { app.version; pageData.tracks().then((t) => (tracks = t)); });

  // Every word has to appear in the title, artist, album or album artist.
  const shown = $derived.by(() => {
    const words = filter.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return tracks;
    return tracks.filter((t) => {
      const hay = `${t.title} ${t.artist} ${t.album} ${t.albumArtist ?? ''}`.toLowerCase();
      return words.every((w) => hay.includes(w));
    });
  });
  const total = $derived(shown.reduce((n, t) => n + t.durationMs, 0));
  const ids = $derived(shown.map((t) => t.id));
</script>

<div class="page">
  <div class="head">
    <div>
      <div class="overline">My collection</div>
      <h1>Tracks</h1>
      <div class="count">{shown.length}{filter ? ` of ${tracks.length}` : ''} tracks · {fmtLong(total)}</div>
    </div>
    <div class="buttons">
      <FilterField bind:value={filter} placeholder="Filter tracks" />
      <button class="pill selected" disabled={!shown.length} onclick={() => api.playTracks(ids)}><Play size={14} fill="#000" /> Play</button>
      <button class="pill" disabled={!shown.length} onclick={() => api.playTracks(ids, undefined, true)}><Shuffle size={14} /> Shuffle</button>
    </div>
  </div>
  <TrackTable tracks={shown} thumbs sortable numbering="position"
              columns={['index', 'title', 'artist', 'album', 'quality', 'heart', 'time']}
              onplay={(list, i) => api.playTracks(list.map((t) => t.id), i)} />
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .head { display: flex; align-items: flex-end; justify-content: space-between; gap: 24px; margin-bottom: 22px; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; line-height: 1; margin: 8px 0 10px; }
  .count { color: var(--text-secondary); font-size: 14px; }
  .buttons { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; justify-content: flex-end; }
</style>
