<script lang="ts">
  import TagDialog from './components/TagDialog.svelte';
  import ArtDialog from './components/ArtDialog.svelte';
  import { onMount } from 'svelte';
  import { pre } from './lib/precache.svelte';
  import { api } from './lib/api';
  import { app } from './lib/app.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import TopBar from './components/TopBar.svelte';
  import PlayerBar from './components/PlayerBar.svelte';
  import QueuePanel from './components/QueuePanel.svelte';
  import ContextMenu from './components/ContextMenu.svelte';
  import Overlays from './components/Overlays.svelte';
  import AlbumsPage from './components/AlbumsPage.svelte';
  import AlbumPage from './components/AlbumPage.svelte';
  import TracksPage from './components/TracksPage.svelte';
  import ArtistsPage from './components/ArtistsPage.svelte';
  import ArtistPage from './components/ArtistPage.svelte';
  import NowPlayingPage from './components/NowPlayingPage.svelte';
  import PlaylistsPage from './components/PlaylistsPage.svelte';
  import SmartPage from './components/SmartPage.svelte';
  import SettingsPage from './components/SettingsPage.svelte';
  import YouTubePage from './components/YouTubePage.svelte';
  import YtAlbumPage from './components/YtAlbumPage.svelte';
  import YtArtistPage from './components/YtArtistPage.svelte';
  import Placeholder from './components/Placeholder.svelte';
  import HomePage from './components/HomePage.svelte';
  import SearchPage from './components/SearchPage.svelte';
  import RadioPage from './components/RadioPage.svelte';
  import AddonPage from './components/AddonPage.svelte';
  import SetupDialog from './components/SetupDialog.svelte';
  import MvpPage from './components/MvpPage.svelte';
  import AssistantPage from './components/AssistantPage.svelte';
  import PodcastsPage from './components/PodcastsPage.svelte';
  import PodcastPage from './components/PodcastPage.svelte';
  import SavedPodcastsPage from './components/SavedPodcastsPage.svelte';
  import DevicesPage from './components/DevicesPage.svelte';

  let content = $state<HTMLElement>();
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { Import } from 'lucide-svelte';

  // Files and folders dropped on the window are imported into the library.
  let dropping = $state(false);
  onMount(() => {
    app.init().then(() => pre.start());
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === 'enter' || p.type === 'over') dropping = true;
      else if (p.type === 'leave') dropping = false;
      else if (p.type === 'drop') {
        dropping = false;
        if (p.paths.length) app.importPaths(p.paths);
      }
    });
    return () => { un.then((f) => f()); };
  });
  $effect(() => { app.scroller = content ?? null; });

  // Scroll back to the top when the page changes (not when the artist split view swaps artists).
  let lastPage = '';
  $effect(() => {
    const r = app.route;
    const key = r.page === 'artists' ? 'artists' : JSON.stringify(r);
    if (key !== lastPage) content?.scrollTo(0, 0);
    lastPage = key;
  });

  function onKey(e: KeyboardEvent) {
    const tag = (e.target as HTMLElement)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || app.prompt) return;
    // mVP has its own keys (space pauses the video, not the music).
    if (app.route.page === 'mvp' && ['Space', 'ArrowRight', 'KeyF', 'Escape'].includes(e.code)) return;
    if (e.code === 'Space') { e.preventDefault(); api.togglePause(); }
    else if (e.altKey && e.key === 'ArrowLeft') app.back();
    else if (e.altKey && e.key === 'ArrowRight') app.forward();
    else if ((e.ctrlKey || e.metaKey) && e.key === 'ArrowRight') api.next();
    else if ((e.ctrlKey || e.metaKey) && e.key === 'ArrowLeft') api.previous();
    else if ((e.ctrlKey || e.metaKey) && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault();
      api.setVolume(Math.min(1, Math.max(0, app.player.volume + (e.key === 'ArrowUp' ? 0.05 : -0.05))));
    }
    else if (e.key === 'MediaPlayPause') app.mvp ? app.mvp.toggle() : api.togglePause();
    else if (e.key === 'MediaTrackNext') app.mvp ? app.mvp.next() : api.next();
    else if (e.key === 'MediaTrackPrevious') app.mvp ? app.mvp.previous() : api.previous();
    else if ((e.ctrlKey || e.metaKey) && e.key === 'f') { e.preventDefault(); document.querySelector<HTMLInputElement>('header input')?.focus(); }
  }
</script>

<svelte:window onkeydown={onKey} oncontextmenu={(e) => e.preventDefault()}
               onmouseup={(e) => { if (e.button === 3) app.back(); if (e.button === 4) app.forward(); }} />

<div class="shell" style:--bd1={app.backdrop.primary} style:--bd2={app.backdrop.secondary}>
  <div class="backdrop"></div>
  <div class="main">
    <Sidebar />
    <div class="content-col">
      <TopBar />
      <main bind:this={content} class:fill={app.route.page === 'artists' || app.route.page === 'mvp'}>
        {#if app.route.page === 'home'}
          <HomePage />
        {:else if app.route.page === 'search'}
          <SearchPage q={app.route.q} />
        {:else if app.route.page === 'radio'}
          <RadioPage />
        {:else if app.route.page === 'mvp'}
          <MvpPage />
        {:else if app.route.page === 'assistant'}
          <AssistantPage />
        {:else if app.route.page === 'addon'}
          {#key `${app.route.id}|${app.route.browse ?? ''}|${app.route.q ?? ''}`}<AddonPage id={app.route.id} browse={app.route.browse ?? ''} q={app.route.q ?? ''} />{/key}
        {:else if app.route.page === 'podcasts'}
          <PodcastsPage />
        {:else if app.route.page === 'savedPodcasts'}
          <SavedPodcastsPage />
        {:else if app.route.page === 'podcast'}
          {#key app.route.id}<PodcastPage id={app.route.id} />{/key}
        {:else if app.route.page === 'devices'}
          <DevicesPage />
        {:else if app.route.page === 'albums'}
          {#key app.route.q}<AlbumsPage q={app.route.q} />{/key}
        {:else if app.route.page === 'album'}
          {#key app.route.id}<AlbumPage id={app.route.id} />{/key}
        {:else if app.route.page === 'tracks'}
          {#key app.route.q}<TracksPage q={app.route.q} />{/key}
        {:else if app.route.page === 'artists'}
          <ArtistsPage name={app.route.name} />
        {:else if app.route.page === 'artist'}
          {#key app.route.name}<ArtistPage name={app.route.name} />{/key}
        {:else if app.route.page === 'nowPlaying'}
          <NowPlayingPage tab={app.route.tab} />
        {:else if app.route.page === 'playlists'}
          <PlaylistsPage id={app.route.id} ai={app.route.ai} />
        {:else if app.route.page === 'smart'}
          <SmartPage kind={app.route.kind} />
        {:else if app.route.page === 'yt'}
          <YouTubePage q={app.route.q} tab={app.route.tab} />
        {:else if app.route.page === 'ytAlbum'}
          {#key app.route.id}<YtAlbumPage id={app.route.id} />{/key}
        {:else if app.route.page === 'ytPlaylist'}
          {#key app.route.id}<YtAlbumPage id={app.route.id} playlist />{/key}
        {:else if app.route.page === 'ytArtist'}
          {#key app.route.id}<YtArtistPage id={app.route.id} />{/key}
        {:else if app.route.page === 'settings'}
          <SettingsPage section={app.route.section} />
        {:else}
          <Placeholder name={app.route.name} />
        {/if}
      </main>
    </div>
    {#if app.queueOpen}<QueuePanel />{/if}
  </div>
  <PlayerBar />
  {#if dropping}
    <div class="dropzone">
      <div class="dropcard"><Import size={40} strokeWidth={1.5} /><b>Drop to add to your library</b><span>Songs and folders are copied into your music folder as Artist / Album.</span></div>
    </div>
  {/if}
</div>
<ContextMenu />
<SetupDialog />
<Overlays />

{#if app.dialog?.kind === 'tags'}
  {#key app.dialog}<TagDialog tracks={app.dialog.tracks} auto={app.dialog.auto} />{/key}
{:else if app.dialog?.kind === 'art'}
  {#key app.dialog}<ArtDialog album={app.dialog.album} />{/key}
{/if}

<style>
  .dropzone { position: fixed; inset: 0; z-index: 900; background: rgba(0, 0, 0, 0.6); display: flex; align-items: center; justify-content: center; pointer-events: none; }
  .dropcard { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 40px 56px; border-radius: 20px; border: 2px dashed rgba(255, 255, 255, 0.5); background: var(--bg-popover); text-align: center; max-width: 440px; }
  .dropcard b { font-size: 20px; }
  .dropcard span { color: var(--text-secondary); font-size: 13px; }
  .shell { height: 100vh; display: flex; flex-direction: column; transition: --bd1 0.8s ease, --bd2 0.8s ease; position: relative; isolation: isolate; }
  .main { flex: 1; display: flex; min-height: 0; }
  .content-col { flex: 1; display: flex; flex-direction: column; min-width: 0; }
  /* Behind the whole window, so the 70%-opaque sidebar, panels and player bar
     show it. Warm by default; tinted from the album cover on album, artist,
     home and now-playing pages. */
  .backdrop {
    position: absolute; inset: 0; z-index: -1; pointer-events: none; background-color: #000;
    background-image:
      radial-gradient(70% 55% at 0% -5%, color-mix(in srgb, var(--bd1) 70%, transparent), transparent 70%),
      radial-gradient(70% 50% at 100% -5%, color-mix(in srgb, var(--bd2) 60%, transparent), transparent 70%),
      radial-gradient(60% 40% at 15% 108%, color-mix(in srgb, var(--bd2) 38%, transparent), transparent 70%),
      radial-gradient(50% 35% at 90% 110%, color-mix(in srgb, var(--bd1) 30%, transparent), transparent 70%);
  }
  main { flex: 1; overflow-y: auto; min-height: 0; }
  main.fill { overflow: hidden; }
</style>
