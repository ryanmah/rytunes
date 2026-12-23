<script lang="ts">
  import { Play, Shuffle } from 'lucide-svelte';
  import { api, fmtLong, type SmartKind, type Track } from '../lib/api';
  import { app, smartNames } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import TrackTable, { type Col } from './TrackTable.svelte';

  let { kind }: { kind: SmartKind } = $props();
  let tracks = $state<Track[]>(pre.peek(`smart:${kind}`) ?? []);
  $effect(() => { app.resetTint(); });
  $effect(() => { const k = kind; app.version; pageData.smart(k).then((t) => { if (k === kind) tracks = t; }); });
  // Switching between smart playlists shows the cached list at once.
  $effect.pre(() => { const c = pre.peek<Track[]>(`smart:${kind}`); if (c) tracks = c; });

  const blurb: Record<SmartKind, string> = {
    newest: 'The 100 tracks most recently added to your collection.',
    mostPlayed: 'A track counts as played once you hear half of it, or four minutes.',
    neverPlayed: "Tracks you haven't played in ryTunes yet.",
    favourites: 'Tracks you’ve hearted.',
  };
  const columns = $derived<Col[]>(kind === 'mostPlayed'
    ? ['index', 'title', 'artist', 'album', 'plays', 'heart', 'time']
    : ['index', 'title', 'artist', 'album', 'quality', 'heart', 'time']);
  const total = $derived(tracks.reduce((n, t) => n + t.durationMs, 0));
  const ids = $derived(tracks.map((t) => t.id));
</script>

<div class="page">
  <div class="head">
    <div>
      <div class="overline">Smart playlist</div>
      <h1>{smartNames[kind]}</h1>
      <div class="count">{tracks.length} tracks · {fmtLong(total)} · {blurb[kind]}</div>
    </div>
    <div class="buttons">
      <button class="pill selected" disabled={!tracks.length} onclick={() => api.playTracks(ids)}><Play size={13} fill="#000" /> Play</button>
      <button class="pill" disabled={!tracks.length} onclick={() => api.playTracks(ids, undefined, true)}><Shuffle size={13} /> Shuffle</button>
    </div>
  </div>
  {#if tracks.length === 0}
    <p class="hint">{kind === 'favourites' ? 'Nothing here yet. Click the heart next to a track to add it.' : kind === 'mostPlayed' ? 'Nothing here yet. Play some music.' : 'Nothing here.'}</p>
  {:else}
    <TrackTable {tracks} thumbs sortable numbering="position" {columns}
                onplay={(list, i) => api.playTracks(list.map((t) => t.id), i)} />
  {/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .head { display: flex; align-items: flex-end; justify-content: space-between; gap: 24px; margin-bottom: 22px; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; line-height: 1; margin: 8px 0 10px; }
  .count { color: var(--text-secondary); font-size: 14px; }
  .buttons { display: flex; gap: 8px; }
  .hint { color: var(--text-secondary); }
</style>
