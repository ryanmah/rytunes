<script lang="ts">
  import { Play, Radio } from 'lucide-svelte';
  import { api, type HomeData } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import AlbumGrid from './AlbumGrid.svelte';
  import TrackTable from './TrackTable.svelte';
  import Cover from './Cover.svelte';

  let home = $state<HomeData | null>(pre.peek('home') ?? null);
  $effect(() => { app.version; pageData.home().then((h) => (home = h)); });
  $effect(() => { app.tintFromAlbum(home?.recentlyPlayed[0]?.id ?? home?.recentlyAdded[0]?.id ?? null); });

  const hour = new Date().getHours();
  const greeting = hour < 5 ? 'Up late' : hour < 12 ? 'Good morning' : hour < 18 ? 'Good afternoon' : 'Good evening';
  const ago = (secs: number) => {
    const d = Math.floor((Date.now() / 1000 - secs) / 86400);
    return d <= 0 ? 'Added today' : d === 1 ? 'Added yesterday' : d < 30 ? `Added ${d} days ago` : `Added ${new Date(secs * 1000).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' })}`;
  };
</script>

<div class="page">
  <div class="overline">Home</div>
  <h1>{greeting}</h1>

  {#if home}
    {#if home.recentlyPlayed.length}
      <h2>Recently played</h2>
      <div class="tiles">
        {#each home.recentlyPlayed.slice(0, 8) as a (a.id)}
          <div class="tile" role="button" tabindex="0" onclick={() => app.navigate({ page: 'album', id: a.id })}
               onkeydown={(e) => e.key === 'Enter' && app.navigate({ page: 'album', id: a.id })}>
            <div class="thumb"><Cover albumId={a.id} radius={4} /></div>
            <div class="text"><div class="t">{a.title}</div><div class="m">{a.artist}</div></div>
            <button class="play" title="Play" onclick={(e) => { e.stopPropagation(); api.playAlbum(a.id); }}><Play size={15} fill="#000" /></button>
          </div>
        {/each}
      </div>
    {/if}

    {#if home.recentlyAdded.length}
      <div class="row"><h2>Latest music</h2><button class="pill" onclick={() => app.navigate({ page: 'smart', kind: 'newest' })}>Newest tracks</button></div>
      <AlbumGrid albums={home.recentlyAdded.slice(0, 12)} min={160} meta={(a) => ago(a.addedAt)} />
    {/if}

    {#if home.recentTracks.length}
      <h2>Recent tracks</h2>
      <TrackTable tracks={home.recentTracks} thumbs numbering="position" columns={['index', 'title', 'artist', 'album', 'heart', 'time']}
                  onplay={(list, i) => api.playTracks(list.map((t) => t.id), i)} />
    {/if}

    {#if !home.recentlyPlayed.length && !home.recentlyAdded.length}
      <p class="muted">Your music shows up here once ryTunes has scanned your music folder. Choose it in Settings.</p>
    {:else if !home.recentlyPlayed.length}
      <p class="muted hint">Albums you play show up under Recently played.</p>
    {/if}

    <div class="shortcuts">
      <button class="short" onclick={() => app.navigate({ page: 'yt' })}><span class="overline">YouTube Music</span><b>Picked for you</b><span class="m">New releases and artists based on what you play</span></button>
      <button class="short" onclick={() => app.navigate({ page: 'radio' })}><span class="overline"><Radio size={11} /> NTS Radio</span><b>Live now</b><span class="m">Two live channels, Infinite Mixtapes and every show</span></button>
    </div>
  {/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 8px 0 26px; }
  h2 { font-size: 22px; font-weight: 800; margin: 34px 0 14px; }
  .row { display: flex; align-items: center; justify-content: space-between; }
  .row h2 { margin-bottom: 14px; }
  .tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 10px; }
  .tile { display: flex; align-items: center; gap: 12px; background: var(--bg-control); border-radius: 6px; overflow: hidden; padding-right: 12px; cursor: pointer; min-width: 0; }
  .tile:hover { background: var(--bg-control-active); }
  .thumb { width: 64px; flex-shrink: 0; }
  .text { flex: 1; min-width: 0; }
  .t { font-weight: 700; font-size: 14px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .m { font-size: 12px; color: var(--text-secondary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .play { width: 34px; height: 34px; border-radius: 50%; background: #fff; display: flex; align-items: center; justify-content: center; opacity: 0; flex-shrink: 0; }
  .tile:hover .play { opacity: 1; }
  .muted { color: var(--text-secondary); }
  .hint { font-size: 13px; margin-top: 20px; }
  .shortcuts { display: grid; grid-template-columns: repeat(auto-fit, minmax(280px, 1fr)); gap: 12px; margin-top: 40px; }
  .short { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; text-align: left; padding: 18px 20px; border-radius: 10px; background: var(--bg-card); border: 1px solid rgba(255, 255, 255, 0.06); }
  .short:hover { background: var(--bg-control); }
  .short b { font-size: 18px; }
  .short .overline { display: inline-flex; gap: 5px; align-items: center; }
</style>
