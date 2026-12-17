<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from './lib/api';
  import { app } from './lib/app.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import TopBar from './components/TopBar.svelte';
  import PlayerBar from './components/PlayerBar.svelte';
  import QueuePanel from './components/QueuePanel.svelte';
  import AlbumsPage from './components/AlbumsPage.svelte';
  import AlbumPage from './components/AlbumPage.svelte';
  import SettingsPage from './components/SettingsPage.svelte';
  import Placeholder from './components/Placeholder.svelte';

  let content: HTMLElement;
  onMount(() => { app.init(); });

  // Scroll back to the top when the page changes.
  $effect(() => { app.route; content?.scrollTo(0, 0); });

  function onKey(e: KeyboardEvent) {
    const tag = (e.target as HTMLElement)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA') return;
    if (e.code === 'Space') { e.preventDefault(); api.togglePause(); }
    else if (e.altKey && e.key === 'ArrowLeft') app.back();
    else if (e.altKey && e.key === 'ArrowRight') app.forward();
    else if ((e.ctrlKey || e.metaKey) && e.key === 'ArrowRight') api.next();
    else if ((e.ctrlKey || e.metaKey) && e.key === 'ArrowLeft') api.previous();
  }
</script>

<svelte:window onkeydown={onKey} onmouseup={(e) => { if (e.button === 3) app.back(); if (e.button === 4) app.forward(); }} />

<div class="shell" style:--bd1={app.backdrop.primary} style:--bd2={app.backdrop.secondary}>
  <div class="main">
    <Sidebar />
    <div class="content-col">
      <div class="backdrop"></div>
      <TopBar />
      <main bind:this={content}>
        {#if app.route.page === 'albums'}
          <AlbumsPage />
        {:else if app.route.page === 'album'}
          {#key app.route.id}<AlbumPage id={app.route.id} />{/key}
        {:else if app.route.page === 'settings'}
          <SettingsPage />
        {:else}
          <Placeholder name={app.route.name} />
        {/if}
      </main>
    </div>
    {#if app.queueOpen}<QueuePanel />{/if}
  </div>
  <PlayerBar />
</div>

<style>
  .shell { height: 100vh; display: flex; flex-direction: column; transition: --bd1 0.8s ease, --bd2 0.8s ease; }
  .main { flex: 1; display: flex; min-height: 0; }
  .content-col { flex: 1; display: flex; flex-direction: column; min-width: 0; position: relative; isolation: isolate; }
  /* Warm by default; tinted from the album cover on album pages. */
  .backdrop {
    position: absolute; inset: 0; z-index: -1; pointer-events: none;
    background:
      radial-gradient(90% 60% at 10% -10%, color-mix(in srgb, var(--bd1) 62%, transparent), transparent 70%),
      radial-gradient(80% 55% at 95% -5%, color-mix(in srgb, var(--bd2) 55%, transparent), transparent 70%),
      linear-gradient(180deg, transparent 0, #000 520px);
  }
  main { flex: 1; overflow-y: auto; min-height: 0; }
</style>
