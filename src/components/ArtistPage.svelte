<script lang="ts">
  import { Play, Shuffle } from 'lucide-svelte';
  import { api, type Album, type ArtistSummary, type Track } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { artistTracks } from '../lib/artist';
  import Cover from './Cover.svelte';
  import AlbumGrid from './AlbumGrid.svelte';
  import TrackTable from './TrackTable.svelte';

  let { name }: { name: string } = $props();
  let artist = $state<ArtistSummary | null>(null);
  let albums = $state<Album[]>([]);
  let top = $state<Track[]>([]);
  let error = $state<string | null>(null);

  $effect(() => {
    const n = name;
    app.version;
    api.artist(n).then((d) => {
      if (n !== name) return;
      artist = d.artist; albums = d.albums; top = d.topTracks; error = null;
      app.tintFromAlbum(d.artist.coverAlbumId);
    }).catch((e) => (error = String(e)));
  });

  async function play(shuffle = false) {
    const ids = (await artistTracks(albums)).map((t) => t.id);
    if (ids.length) api.playTracks(ids, undefined, shuffle || undefined);
  }
</script>

{#if error}
  <div class="page"><p class="err">{error}</p></div>
{:else if artist}
  <div class="page">
    <div class="hero">
      <div class="art"><Cover albumId={artist.coverAlbumId} radius={999} /></div>
      <div>
        <div class="overline">Artist</div>
        <h1>{artist.name}</h1>
        <div class="count">{artist.albumCount} {artist.albumCount === 1 ? 'album' : 'albums'} · {artist.trackCount} tracks in your collection</div>
        <div class="buttons">
          <button class="btn-primary" onclick={() => play()}><Play size={16} fill="#000" /> Play</button>
          <button class="btn-secondary" onclick={() => play(true)}><Shuffle size={16} /> Shuffle</button>
        </div>
      </div>
    </div>
    <div class="cols">
      <div>
        <h2>Top tracks</h2>
        <TrackTable tracks={top} thumbs numbering="position" columns={['index', 'title', 'album', 'heart', 'time']}
                    onplay={(list, i) => api.playTracks(list.map((t) => t.id), i)} />
      </div>
      <div>
        <h2>Albums</h2>
        <AlbumGrid {albums} min={150} showArtist={false} meta={(a) => [a.year, `${a.trackCount} tracks`].filter(Boolean).join(' · ')} />
      </div>
    </div>
  </div>
{/if}

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .hero { display: flex; gap: 32px; align-items: center; margin-bottom: 36px; }
  .art { width: 200px; flex-shrink: 0; border-radius: 50%; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55); }
  h1 { font-size: 64px; font-weight: 800; letter-spacing: -2px; line-height: 1; margin: 10px 0 12px; overflow-wrap: anywhere; }
  .count { color: var(--text-secondary); font-size: 13px; }
  .buttons { display: flex; gap: 12px; margin-top: 20px; }
  .cols { display: grid; grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); gap: 36px; }
  h2 { font-size: 20px; font-weight: 700; margin: 0 0 14px; }
  .err { color: var(--accent-badge-text); }
</style>
