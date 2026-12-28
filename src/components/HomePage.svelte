<script lang="ts">
  import { Play, Radio } from 'lucide-svelte';
  import { api, events, type HomeData, type NewRelease } from '../lib/api';
  import { findIn } from '../lib/menus';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import AlbumGrid from './AlbumGrid.svelte';
  import TrackTable from './TrackTable.svelte';
  import Cover from './Cover.svelte';

  let home = $state<HomeData | null>(pre.peek('home') ?? null);
  // New from your artists (checked on MusicBrainz once a day).
  let fresh = $state<NewRelease[]>(pre.peek('newReleases') ?? []);
  $effect(() => {
    pageData.newReleases().then((r) => (fresh = r)).catch(() => {});
    const off = events.newReleases((r) => (fresh = r));
    return () => { off.then((f) => f()); };
  });
  let noCover = $state<Record<string, boolean>>({});
  const norm = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
  /** Opens a release on YouTube Music: its album page if search finds it, else the search. */
  async function openRelease(r: NewRelease) {
    const q = `${r.artist} ${r.title}`;
    try {
      const res = await api.ytSearch(q);
      const hit = res.albums.find((a) => norm(a.title) === norm(r.title) && a.artists.some((x) => norm(x.name) === norm(r.artist)))
        ?? res.albums.find((a) => norm(a.title).startsWith(norm(r.title)) && a.artists.some((x) => norm(x.name) === norm(r.artist)));
      if (hit) { app.navigate({ page: 'ytAlbum', id: hit.browseId }); return; }
    } catch { /* fall through to the search page */ }
    app.navigate({ page: 'yt', q, tab: 'albums' });
  }
  function releaseMenu(e: MouseEvent, r: NewRelease) {
    e.preventDefault();
    app.openMenu(e, [{ label: 'Open on YouTube Music', action: () => openRelease(r) }, { label: 'Find in', submenu: findIn(`${r.artist} ${r.title}`, 'albums', { from: 'yt' }) }]);
  }
  /** "Out today", "3 days ago", "Out Jan 15"… */
  function when(date: string) {
    const [y, m, d] = date.split('-').map(Number);
    const day = new Date(y, m - 1, d);
    const today = new Date(); today.setHours(0, 0, 0, 0);
    const n = Math.round((day.getTime() - today.getTime()) / 86400000);
    if (n > 0) return `Out ${day.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })}`;
    if (n === 0) return 'Out today';
    if (n === -1) return 'Yesterday';
    if (n > -14) return `${-n} days ago`;
    return day.toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: day.getFullYear() === today.getFullYear() ? undefined : 'numeric' });
  }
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

    {#if fresh.length}
      <h2>New from your artists</h2>
      <div class="fresh">
        {#each fresh.slice(0, 12) as r (r.id)}
          <button class="rel" onclick={() => openRelease(r)} oncontextmenu={(e) => releaseMenu(e, r)} title={r.why}>
            <div class="art">
              {#if noCover[r.id]}<div class="ph"><span>{r.title}</span></div>
              {:else}<img src={r.cover} alt="" loading="lazy" onerror={() => (noCover[r.id] = true)} />{/if}
              {#if r.date > new Date().toISOString().slice(0, 10)}<span class="badge">Coming soon</span>{/if}
            </div>
            <div class="rt">{r.title}</div>
            <div class="rm">{r.artist} · {r.kind === 'EP' ? 'EP · ' : ''}{when(r.date)}</div>
          </button>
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
  .fresh { display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 18px; }
  .rel { text-align: left; min-width: 0; padding: 0; background: none; cursor: pointer; }
  .art { position: relative; aspect-ratio: 1; border-radius: 6px; overflow: hidden; background: var(--bg-control); box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35); }
  .art img { width: 100%; height: 100%; object-fit: cover; display: block; transition: transform 0.2s; }
  .rel:hover .art img { transform: scale(1.03); }
  .ph { width: 100%; height: 100%; display: flex; align-items: flex-end; padding: 12px; box-sizing: border-box; background: linear-gradient(135deg, #3b2238, #141014 60%, #4a1a22); }
  .ph span { font-weight: 800; font-size: 15px; line-height: 1.15; color: rgba(255, 255, 255, 0.85); overflow: hidden; display: -webkit-box; -webkit-line-clamp: 3; -webkit-box-orient: vertical; }
  .badge { position: absolute; left: 8px; top: 8px; background: var(--accent); color: #fff; font-size: 10px; font-weight: 800; letter-spacing: 0.06em; text-transform: uppercase; padding: 3px 7px; border-radius: 999px; }
  .rt { font-weight: 700; font-size: 14px; margin-top: 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .rm { font-size: 12px; color: var(--text-secondary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .hint { font-size: 13px; margin-top: 20px; }
  .shortcuts { display: grid; grid-template-columns: repeat(auto-fit, minmax(280px, 1fr)); gap: 12px; margin-top: 40px; }
  .short { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; text-align: left; padding: 18px 20px; border-radius: 10px; background: var(--bg-card); border: 1px solid rgba(255, 255, 255, 0.06); }
  .short:hover { background: var(--bg-control); }
  .short b { font-size: 18px; }
  .short .overline { display: inline-flex; gap: 5px; align-items: center; }
</style>
