<script lang="ts">
  import { artistMenu } from '../lib/menus';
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
  let appearsOn = $state<Album[]>([]);
  let top = $state<Track[]>([]);
  let error = $state<string | null>(null);

  $effect(() => {
    const n = name;
    app.version;
    api.artist(n).then((d) => {
      if (n !== name) return;
      artist = d.artist; albums = d.albums; appearsOn = d.appearsOn; top = d.topTracks; error = null;
      app.tintFromAlbum(d.artist.coverAlbumId);
    }).catch((e) => (error = String(e)));
  });

  async function play(shuffle = false) {
    const ids = (await artistTracks(albums.length ? albums : appearsOn)).map((t) => t.id);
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
        <h1 oncontextmenu={(e) => app.openMenu(e, artistMenu(artist!.name, 'library'))}>{artist.name}</h1>
        <div class="count">
          {albums.length} {albums.length === 1 ? 'album' : 'albums'}{appearsOn.length ? ` · appears on ${appearsOn.length} more` : ''} · {artist.trackCount} tracks in your collection
        </div>
        <div class="buttons">
          <button class="btn-primary" onclick={() => play()}><Play size={16} fill="#000" /> Play</button>
          <button class="btn-secondary" onclick={() => play(true)}><Shuffle size={16} /> Shuffle</button>
          <button class="btn-secondary" onclick={() => app.navigate({ page: 'yt', q: artist!.name, tab: 'artists' })}>On YouTube Music</button>
        </div>
      </div>
    </div>
    {#if top.length}
      <h2>Top tracks</h2>
      <div class="top">
        <TrackTable tracks={top} thumbs numbering="position" columns={['index', 'title', 'album', 'plays', 'heart', 'time']}
                    onplay={(list, i) => api.playTracks(list.map((t) => t.id), i)} />
      </div>
    {/if}
    {#if albums.length}
      <h2>Albums <span class="n">{albums.length}</span></h2>
      <AlbumGrid {albums} min={168} showArtist={false} meta={(a) => [a.year, `${a.trackCount} tracks`, a.format].filter(Boolean).join(' · ')} />
    {/if}
    {#if appearsOn.length}
      <h2>Appears on <span class="n">{appearsOn.length}</span></h2>
      <AlbumGrid albums={appearsOn} min={168} meta={(a) => [a.year, a.format].filter(Boolean).join(' · ')} />
    {/if}
  </div>
{/if}

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .hero { display: flex; gap: 32px; align-items: center; margin-bottom: 36px; }
  .art { width: 200px; flex-shrink: 0; border-radius: 50%; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55); }
  h1 { font-size: 64px; font-weight: 800; letter-spacing: -2px; line-height: 1; margin: 10px 0 12px; overflow-wrap: anywhere; }
  .count { color: var(--text-secondary); font-size: 13px; }
  .buttons { display: flex; gap: 12px; margin-top: 20px; }
  h2 { font-size: 20px; font-weight: 700; margin: 34px 0 14px; display: flex; align-items: baseline; gap: 10px; }
  h2 .n { font-size: 13px; font-weight: 600; color: var(--text-tertiary); }
  .top { max-width: 1100px; }
  .err { color: var(--accent-badge-text); }
</style>
