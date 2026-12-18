<script lang="ts">
  import {
    House, Compass, Radio, ListMusic, Disc3, Music, User, Folder, MonitorSmartphone,
    Clock, ChartNoAxesColumn, CircleSlash, Heart, SlidersHorizontal, ChevronsLeft,
  } from 'lucide-svelte';
  import { app, type Route } from '../lib/app.svelte';

  type Item = { name: string; icon: typeof House; route: Route };
  const ph = (name: string): Route => ({ page: 'placeholder', name });
  const top: Item[] = [
    { name: 'Home', icon: House, route: ph('Home') },
    { name: 'YouTube Music', icon: Compass, route: { page: 'yt' } },
    { name: 'Radios', icon: Radio, route: ph('Radios') },
  ];
  const collection: Item[] = [
    { name: 'Playlists', icon: ListMusic, route: { page: 'playlists' } },
    { name: 'Albums', icon: Disc3, route: { page: 'albums' } },
    { name: 'Tracks', icon: Music, route: { page: 'tracks' } },
    { name: 'Artists', icon: User, route: { page: 'artists' } },
    { name: 'Files', icon: Folder, route: ph('Files') },
    { name: 'Devices', icon: MonitorSmartphone, route: ph('Devices') },
  ];
  const smart: Item[] = [
    { name: 'Newest tracks', icon: Clock, route: { page: 'smart', kind: 'newest' } },
    { name: 'Most played', icon: ChartNoAxesColumn, route: { page: 'smart', kind: 'mostPlayed' } },
    { name: 'Never played', icon: CircleSlash, route: { page: 'smart', kind: 'neverPlayed' } },
    { name: 'Favourite tracks', icon: Heart, route: { page: 'smart', kind: 'favourites' } },
  ];

  function active(r: Route) {
    const cur = app.route;
    if (r.page === 'albums') return cur.page === 'albums' || cur.page === 'album';
    if (r.page === 'artists') return cur.page === 'artists' || cur.page === 'artist';
    if (r.page === 'placeholder') return cur.page === 'placeholder' && cur.name === r.name;
    if (r.page === 'smart') return cur.page === 'smart' && cur.kind === r.kind;
    if (r.page === 'yt') return cur.page === 'yt' || cur.page === 'ytAlbum' || cur.page === 'ytArtist';
    return cur.page === r.page;
  }
</script>

{#snippet item(it: Item, smartItem = false)}
  <button class="item" class:active={active(it.route)} class:smart={smartItem}
          title={app.sidebarCollapsed ? it.name : undefined} onclick={() => app.navigate(it.route)}>
    <it.icon size={20} strokeWidth={1.75} />
    <span class="label">{it.name}</span>
    {#if it.route.page === 'yt' && app.activeDownloads}<span class="count" title="Downloading">{app.activeDownloads}</span>{/if}
  </button>
{/snippet}

<nav class:collapsed={app.sidebarCollapsed}>
  <div class="brand">
    <img src="/rytunes-icon.svg" alt="" width="26" height="26" />
    <span class="label name">ryTunes</span>
    <button class="collapse icon-btn" title={app.sidebarCollapsed ? 'Expand sidebar' : 'Collapse sidebar'}
            onclick={() => app.toggleSidebar()}>
      <ChevronsLeft size={18} />
    </button>
  </div>
  <div class="scroll">
    {#each top as it}{@render item(it)}{/each}
    <div class="overline label">My collection</div>
    {#each collection as it}{@render item(it)}{/each}
    <div class="overline label">Smart playlists</div>
    {#each smart as it}{@render item(it, true)}{/each}
  </div>
  {@render item({ name: 'Settings', icon: SlidersHorizontal, route: { page: 'settings' } })}
</nav>

<style>
  nav {
    width: 240px; background: var(--bg-sidebar); padding: 18px 12px; display: flex; flex-direction: column;
    transition: width 0.18s ease; overflow: hidden; flex-shrink: 0;
  }
  nav.collapsed { width: 76px; }
  .brand { display: flex; align-items: center; gap: 10px; padding: 0 6px 18px 6px; height: 44px; }
  .name { font-size: 19px; font-weight: 800; letter-spacing: -0.4px; flex: 1; }
  .collapse { width: 36px; height: 36px; transition: transform 0.18s; flex-shrink: 0; }
  nav.collapsed .collapse { transform: rotate(180deg); }
  nav.collapsed .brand { flex-direction: column; height: auto; gap: 8px; padding-bottom: 10px; }
  .scroll { flex: 1; overflow-y: auto; overflow-x: hidden; }
  .item {
    display: flex; align-items: center; gap: 12px; width: 100%; padding: 9px 12px; border-radius: 6px;
    color: var(--text-secondary); font-size: 14px; font-weight: 600; text-align: left; white-space: nowrap;
    margin-bottom: 2px;
  }
  .item.smart { font-weight: 500; }
  .count { margin-left: auto; min-width: 20px; height: 18px; padding: 0 6px; border-radius: 999px; background: var(--accent); color: #fff; font-size: 11px; font-weight: 700; display: inline-flex; align-items: center; justify-content: center; }
  nav.collapsed .count { position: absolute; margin: -18px 0 0 22px; min-width: 16px; height: 16px; padding: 0 4px; font-size: 10px; }
  .item { position: relative; }
  .item:hover { color: #fff; }
  .item.active { background: var(--bg-sidebar-active); color: #fff; }
  .overline { padding: 20px 12px 8px; }
  nav.collapsed .label { display: none; }
  nav.collapsed .item { justify-content: center; padding: 10px 0; }
  nav.collapsed .scroll .item:nth-child(4) { margin-top: 18px; }
  nav.collapsed .scroll .item:nth-child(11) { margin-top: 18px; }
</style>
