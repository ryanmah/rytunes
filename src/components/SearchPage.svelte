<script lang="ts">
  import { RotateCw, Download, Radio, Podcast, Plus, Check, X } from 'lucide-svelte';
  import StationCard from './StationCard.svelte';
  import AddonSections from './AddonSections.svelte';
  import { addonIcon, addonIconUrl } from '../lib/addonIcons';
  import { api, joinArtists, type LibrarySearch, type YtAlbum, type Station, type AddonPage, type PodcastResult, type Podcast as Pod } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { downloadAlbum, ytAlbumMenu, artistMenu } from '../lib/menus';
  import Cover from './Cover.svelte';
  import AlbumGrid from './AlbumGrid.svelte';
  import TrackTable from './TrackTable.svelte';
  import YtSongTable from './YtSongTable.svelte';

  let { q }: { q: string } = $props();
  let lib = $state<LibrarySearch | null>(null);
  let ytError = $state<string | null>(null);
  let ytLoading = $state(false);

  $effect(() => { app.resetTint(); });
  // Runs once per submitted search (Enter in the top bar).
  $effect(() => {
    const query = q;
    app.version;
    api.searchLibrary(query).then((r) => { if (q === query) lib = r; });
  });
  async function loadYt(force = false) {
    const query = q;
    if (app.ytResults[query] && !force) return;
    ytLoading = true; ytError = null;
    try { app.ytResults[query] = await api.ytSearch(query); }
    catch (e) { if (q === query) ytError = String(e); }
    finally { if (q === query) ytLoading = false; }
  }
  $effect(() => { q; ytError = null; loadYt(); });

  // Radio, podcast and addon results: only when asked for, kept per query.
  let show = $state<{ radio: boolean; podcasts: boolean; addons: string[] }>({ radio: false, podcasts: false, addons: [] });
  let radio = $state<Record<string, Station[] | string>>({});
  let pods = $state<Record<string, PodcastResult[] | string>>({});
  let addonRes = $state<Record<string, AddonPage | string>>({});
  let subs = $state<Pod[]>([]);
  let adding = $state<Set<string>>(new Set());
  $effect(() => { q; show = { radio: false, podcasts: false, addons: [] }; });
  const searchable = $derived(app.addons.filter((a) => a.enabled && a.manifest.capabilities.includes('search')));
  async function searchRadio() {
    show.radio = !show.radio;
    const query = q;
    if (!show.radio || (radio[query] && typeof radio[query] !== 'string')) return;
    delete radio[query];
    try { radio[query] = await api.radioSearch(query); } catch (e) { radio[query] = String(e); }
  }
  async function searchPodcasts() {
    show.podcasts = !show.podcasts;
    const query = q;
    if (!show.podcasts || (pods[query] && typeof pods[query] !== 'string')) return;
    delete pods[query];
    api.podcasts().then((p) => (subs = p));
    try { pods[query] = await api.podcastSearch(query); } catch (e) { pods[query] = String(e); }
  }
  async function searchAddon(id: string) {
    const on = !show.addons.includes(id);
    show.addons = on ? [...show.addons, id] : show.addons.filter((x) => x !== id);
    const key = `${id}\u0000${q}`;
    if (!on || (addonRes[key] && typeof addonRes[key] !== 'string')) return;
    delete addonRes[key];
    try { addonRes[key] = await api.addonPage(id, 'search', q); } catch (e) { addonRes[key] = String(e); }
  }
  const subscribed = (feed: string) => subs.find((p) => p.feedUrl === feed);
  async function subscribe(feed: string) {
    adding = new Set([...adding, feed]);
    try { await api.podcastSubscribe(feed); subs = await api.podcasts(); app.notify('Subscribed'); }
    catch (e) { app.notify(String(e)); }
    finally { const n = new Set(adding); n.delete(feed); adding = n; }
  }
  const radioRes = $derived(radio[q]);
  const podRes = $derived(pods[q]);

  const yt = $derived(app.ytResults[q]);
  const libEmpty = $derived(!!lib && !lib.albums.length && !lib.artists.length && !lib.tracks.length);
  const meta = (a: YtAlbum) => [a.kind, a.year, joinArtists(a.artists)].filter(Boolean).join(' · ');
</script>

<div class="page">
  <div class="overline">Search</div>
  <div class="titlerow">
    <h1>“{q}”</h1>
    <div class="also">
      <button class="pill" class:selected={show.radio} onclick={searchRadio}><Radio size={14} /> Search radio</button>
      <button class="pill" class:selected={show.podcasts} onclick={searchPodcasts}><Podcast size={14} /> Search podcasts</button>
      {#each searchable as a (a.manifest.id)}
        {@const Icon = addonIcon(a.manifest.icon)}
        {@const url = addonIconUrl(a.manifest.icon)}
        <button class="pill" class:selected={show.addons.includes(a.manifest.id)} onclick={() => searchAddon(a.manifest.id)}>
          {#if url}<img class="pico" src={url} alt="" />{:else if Icon}<Icon size={14} />{/if} Search {a.manifest.name}
        </button>
      {/each}
    </div>
  </div>

  {#if show.radio}
    <section>
      <div class="sechead"><h2>Radio stations</h2><button class="icon-btn" title="Hide" onclick={() => (show.radio = false)}><X size={16} /></button></div>
      {#if !radioRes}
        <p class="muted">Searching radio stations…</p>
      {:else if typeof radioRes === 'string'}
        <div class="error"><p>{radioRes}</p><button class="pill" onclick={() => { show.radio = false; searchRadio(); }}><RotateCw size={14} /> Retry</button></div>
      {:else if !radioRes.length}
        <p class="muted">No stations match.</p>
      {:else}
        <div class="eps">{#each radioRes.slice(0, 24) as s (s.uuid)}<StationCard station={s} />{/each}</div>
      {/if}
    </section>
  {/if}

  {#each searchable.filter((a) => show.addons.includes(a.manifest.id)) as a (a.manifest.id)}
    {@const res = addonRes[`${a.manifest.id}\u0000${q}`]}
    <section>
      <div class="sechead"><h2>{a.manifest.name}</h2><button class="icon-btn" title="Hide" onclick={() => searchAddon(a.manifest.id)}><X size={16} /></button></div>
      {#if !res}
        <p class="muted">Searching {a.manifest.name}…</p>
      {:else if typeof res === 'string'}
        <div class="error"><p>{res}</p><button class="pill" onclick={() => { searchAddon(a.manifest.id); searchAddon(a.manifest.id); }}><RotateCw size={14} /> Retry</button></div>
      {:else if !res.sections.length}
        <p class="muted">Nothing on {a.manifest.name} matches.</p>
      {:else}
        <div class="addonres"><AddonSections addon={a} bind:sections={res.sections} /></div>
      {/if}
    </section>
  {/each}

  {#if show.podcasts}
    <section>
      <div class="sechead"><h2>Podcasts</h2><button class="icon-btn" title="Hide" onclick={() => (show.podcasts = false)}><X size={16} /></button></div>
      {#if !podRes}
        <p class="muted">Searching podcasts…</p>
      {:else if typeof podRes === 'string'}
        <div class="error"><p>{podRes}</p><button class="pill" onclick={() => { show.podcasts = false; searchPodcasts(); }}><RotateCw size={14} /> Retry</button></div>
      {:else if !podRes.length}
        <p class="muted">No podcasts match.</p>
      {:else}
        <div class="pods">
          {#each podRes as r (r.feedUrl)}
            {@const sub = subscribed(r.feedUrl)}
            <div class="pod">
              <button class="pimg" disabled={!sub} onclick={() => sub && app.navigate({ page: 'podcast', id: sub.id })}><Cover url={r.image} radius={8} /></button>
              <div class="etext"><div class="et">{r.title}</div><div class="m">{[r.author, r.genre].filter(Boolean).join(' · ')}</div></div>
              {#if sub}
                <button class="pill" onclick={() => app.navigate({ page: 'podcast', id: sub.id })}><Check size={13} /> Subscribed</button>
              {:else}
                <button class="pill selected" disabled={adding.has(r.feedUrl)} onclick={() => subscribe(r.feedUrl)}><Plus size={13} /> {adding.has(r.feedUrl) ? 'Adding…' : 'Subscribe'}</button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </section>
  {/if}

  <section>
    <div class="sechead"><h2>In your library</h2></div>
    {#if !lib}
      <p class="muted">Searching your library…</p>
    {:else if libEmpty}
      <p class="muted">Nothing in your library matches. YouTube Music results are below.</p>
    {:else}
      {#if lib.artists.length}
        <div class="artists">
          {#each lib.artists as a (a.name)}
            <button class="artist" onclick={() => app.navigate({ page: 'artist', name: a.name })} oncontextmenu={(e) => app.openMenu(e, artistMenu(a.name, 'library', () => app.navigate({ page: 'artist', name: a.name })))}>
              <Cover albumId={a.coverAlbumId} radius={999} />
              <span class="t">{a.name}</span>
              <span class="m">{a.albumCount} {a.albumCount === 1 ? 'album' : 'albums'}</span>
            </button>
          {/each}
        </div>
      {/if}
      {#if lib.albums.length}
        <div class="subhead"><h3>Albums</h3><button class="pill small" onclick={() => app.navigate({ page: 'albums', q })}>See all albums</button></div>
        <AlbumGrid albums={lib.albums} min={150} />
      {/if}
      {#if lib.tracks.length}
        <div class="subhead"><h3>Songs</h3><button class="pill small" onclick={() => app.navigate({ page: 'tracks', q })}>See all tracks</button></div>
        <TrackTable tracks={lib.tracks} thumbs numbering="position" columns={['index', 'title', 'artist', 'album', 'heart', 'time']}
                    onplay={(list, i) => api.playTracks(list.map((t) => t.id), i)} />
      {/if}
    {/if}
  </section>

  <section>
    <div class="sechead">
      <h2>YouTube Music</h2>
      <button class="pill" onclick={() => app.navigate({ page: 'yt', q })}>Open in YouTube Music</button>
    </div>
    {#if ytError}
      <div class="error"><p>{ytError}</p><button class="pill" onclick={() => loadYt(true)}><RotateCw size={14} /> Retry</button></div>
    {:else if !yt}
      <p class="muted">{ytLoading ? 'Searching YouTube Music…' : ''}</p>
    {:else}
      {#if yt.songs.length}
        <div class="subhead"><h3>Songs</h3>{#if yt.songs.length > 10}<button class="pill small" onclick={() => app.navigate({ page: 'yt', q, tab: 'songs' })}>See all tracks</button>{/if}</div>
        <YtSongTable tracks={yt.songs.slice(0, 10)} />
      {/if}
      {#if yt.albums.length}
        <div class="subhead"><h3>Albums</h3>{#if yt.albums.length > 12}<button class="pill small" onclick={() => app.navigate({ page: 'yt', q, tab: 'albums' })}>See all albums</button>{/if}</div>
        <div class="grid">
          {#each yt.albums.slice(0, 12) as a (a.browseId)}
            <div class="card" role="button" tabindex="0" onclick={() => app.navigate({ page: 'ytAlbum', id: a.browseId })}
                 onkeydown={(e) => e.key === 'Enter' && app.navigate({ page: 'ytAlbum', id: a.browseId })}
                 oncontextmenu={(e) => app.openMenu(e, ytAlbumMenu(a))}>
              <div class="art">
                <Cover url={a.thumbnail} />
                <button class="fab" title="Download album" onclick={(e) => { e.stopPropagation(); downloadAlbum(a.browseId, a.title); }}><Download size={17} /></button>
              </div>
              <div class="t">{a.title}</div>
              <div class="m">{meta(a)}</div>
            </div>
          {/each}
        </div>
      {/if}
      {#if yt.artists.length}
        <h3>Artists</h3>
        <div class="artists">
          {#each yt.artists.slice(0, 10) as a (a.browseId)}
            <button class="artist" onclick={() => app.navigate({ page: 'ytArtist', id: a.browseId })} oncontextmenu={(e) => app.openMenu(e, artistMenu(a.name, 'yt', () => app.navigate({ page: 'ytArtist', id: a.browseId })))}>
              <Cover url={a.thumbnail} radius={999} />
              <span class="t">{a.name}</span>
              <span class="m">YouTube Music</span>
            </button>
          {/each}
        </div>
      {/if}
      {#if !yt.songs.length && !yt.albums.length && !yt.artists.length}<p class="muted">No results on YouTube Music.</p>{/if}
    {/if}
  </section>
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  h1 { font-size: 40px; font-weight: 800; letter-spacing: -1px; margin: 8px 0 22px; overflow-wrap: anywhere; }
  .titlerow { display: flex; align-items: center; gap: 20px; flex-wrap: wrap; }
  .titlerow h1 { margin-bottom: 14px; }
  .also { display: flex; gap: 8px; margin-bottom: 8px; }
  .sechead .icon-btn { width: 30px; height: 30px; }
  .pico { width: 14px; height: 14px; border-radius: 3px; }
  .addonres :global(section:first-child) { margin-top: 0; }
  .addonres :global(h2) { font-size: 16px; }
  .eps { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 8px; }
  .pod { display: flex; align-items: center; gap: 12px; padding: 8px; border-radius: 10px; background: var(--bg-card); min-width: 0; }
  .pimg { width: 64px; flex-shrink: 0; }
  .etext { flex: 1; min-width: 0; }
  .et { display: block; max-width: 100%; text-align: left; font-size: 14px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .etext .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pods { display: grid; grid-template-columns: repeat(auto-fill, minmax(380px, 1fr)); gap: 10px; }
  section { margin-bottom: 40px; }
  .sechead { display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px; border-bottom: 1px solid var(--border-subtle); padding-bottom: 10px; }
  h2 { font-size: 22px; font-weight: 800; margin: 0; }
  h3 { font-size: 15px; font-weight: 700; margin: 24px 0 12px; color: var(--text-secondary); }
  .muted { color: var(--text-secondary); }
  .error { color: var(--accent-badge-text); }
  .error p { white-space: pre-wrap; margin: 0 0 12px; }
  .artists { display: grid; grid-template-columns: repeat(auto-fill, minmax(130px, 1fr)); gap: 20px; margin-bottom: 8px; }
  .artist { display: flex; flex-direction: column; align-items: center; gap: 4px; text-align: center; min-width: 0; }
  .artist .t { font-size: 14px; font-weight: 600; margin-top: 8px; max-width: 100%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .artist .m { font-size: 12px; color: var(--text-tertiary); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 24px 20px; }
  .card { cursor: pointer; min-width: 0; outline: none; }
  .art { position: relative; }
  .fab {
    position: absolute; right: 10px; bottom: 10px; width: 38px; height: 38px; border-radius: 50%; background: #fff; color: #000;
    display: flex; align-items: center; justify-content: center; opacity: 0; transition: opacity 0.15s;
  }
  .card:hover .fab { opacity: 1; }
  .card .t { font-size: 14px; font-weight: 600; margin-top: 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .card .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .subhead { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .subhead h3 { margin-bottom: 10px; }
  .subhead .pill { margin-top: 8px; }
</style>
