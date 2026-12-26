<script lang="ts">
  import {
    House, Compass, Radio, Podcast, ListMusic, Disc3, Music, User, MonitorSmartphone,
    Clock, ChartNoAxesColumn, CircleSlash, Heart, SlidersHorizontal, ChevronsLeft, ChevronDown,
    Sparkles, Tv,
  } from 'lucide-svelte';
  import { app, type Route } from '../lib/app.svelte';
  import { startRowDrag, justDragged } from '../lib/dragsort';
  import { addonIcon, addonIconUrl } from '../lib/addonIcons';

  type Item = { name: string; icon: typeof House | null; iconUrl?: string | null; route: Route };
  type Section = { key: string; title: string | null; items: Item[] };

  // Defaults; the person's order (by name) and collapsed sections are kept in localStorage.
  // Enabled addons join the top section, each with its own icon.
  const defaults = (): Section[] => [
    { key: 'top', title: null, items: [
      { name: 'Home', icon: House, route: { page: 'home' } },
      { name: 'YouTube Music', icon: Compass, route: { page: 'yt' } },
      { name: 'Radio', icon: Radio, route: { page: 'radio' } },
      { name: 'Podcasts', icon: Podcast, route: { page: 'podcasts' } },
      ...(app.assistantOn ? [{ name: 'Assistant', icon: Sparkles, route: { page: 'assistant' } as Route }] : []),
      ...(app.addons.some((a) => a.manifest.id === 'mvp' && a.enabled) ? [{ name: 'mVP', icon: Tv, route: { page: 'mvp' } as Route }] : []),
      ...app.addons.filter((a) => a.enabled && a.manifest.kind !== 'builtin').map((a) => ({
        name: a.manifest.name, icon: addonIcon(a.manifest.icon), iconUrl: addonIconUrl(a.manifest.icon),
        route: { page: 'addon', id: a.manifest.id } as Route,
      })),
    ] },
    { key: 'collection', title: 'My collection', items: [
      { name: 'Playlists', icon: ListMusic, route: { page: 'playlists' } },
      { name: 'Albums', icon: Disc3, route: { page: 'albums' } },
      { name: 'Tracks', icon: Music, route: { page: 'tracks' } },
      { name: 'Artists', icon: User, route: { page: 'artists' } },
      { name: 'Saved podcasts', icon: Podcast, route: { page: 'savedPodcasts' } },
      { name: 'Devices', icon: MonitorSmartphone, route: { page: 'devices' } },
    ] },
    { key: 'smart', title: 'Smart playlists', items: [
      { name: 'Newest tracks', icon: Clock, route: { page: 'smart', kind: 'newest' } },
      { name: 'Most played', icon: ChartNoAxesColumn, route: { page: 'smart', kind: 'mostPlayed' } },
      { name: 'Never played', icon: CircleSlash, route: { page: 'smart', kind: 'neverPlayed' } },
      { name: 'Favourite tracks', icon: Heart, route: { page: 'smart', kind: 'favourites' } },
    ] },
  ];

  function load(): Section[] {
    return defaults().map((sec) => {
      let order: string[] = [];
      try { order = JSON.parse(localStorage.getItem(`sidebar.order.${sec.key}`) ?? '[]'); } catch { /* fresh */ }
      const rank = (n: string) => { const i = order.indexOf(n); return i < 0 ? 1000 + sec.items.findIndex((x) => x.name === n) : i; };
      return { ...sec, items: sec.items.slice().sort((a, b) => rank(a.name) - rank(b.name)) };
    });
  }
  let sections = $state(load());
  $effect(() => { app.addons; app.assistantOn; sections = load(); });
  let collapsed = $state<Record<string, boolean>>(JSON.parse(localStorage.getItem('sidebar.collapsed') ?? '{}'));
  let dropAt = $state<{ key: string; gap: number } | null>(null);
  const lists: Record<string, HTMLDivElement> = {};

  function move(key: string, from: number, to: number) {
    const sec = sections.find((s) => s.key === key)!;
    const items = sec.items.slice();
    const [it] = items.splice(from, 1);
    items.splice(to, 0, it);
    sec.items = items;
    localStorage.setItem(`sidebar.order.${key}`, JSON.stringify(items.map((i) => i.name)));
  }
  function toggle(key: string) {
    collapsed[key] = !collapsed[key];
    localStorage.setItem('sidebar.collapsed', JSON.stringify(collapsed));
  }
  function resetOrder() {
    for (const s of defaults()) localStorage.removeItem(`sidebar.order.${s.key}`);
    sections = load();
  }

  function active(r: Route) {
    const cur = app.route;
    if (r.page === 'albums') return cur.page === 'albums' || cur.page === 'album';
    if (r.page === 'artists') return cur.page === 'artists' || cur.page === 'artist';
    if (r.page === 'placeholder') return cur.page === 'placeholder' && cur.name === r.name;
    if (r.page === 'smart') return cur.page === 'smart' && cur.kind === r.kind;
    if (r.page === 'yt') return cur.page === 'yt' || cur.page === 'ytAlbum' || cur.page === 'ytArtist' || cur.page === 'ytPlaylist';
    if (r.page === 'addon') return cur.page === 'addon' && cur.id === r.id;
    if (r.page === 'podcasts') return cur.page === 'podcasts' || cur.page === 'podcast';
    return cur.page === r.page;
  }
</script>

{#snippet item(it: Item, i: number, sec: Section | null)}
  <button class="item" class:active={active(it.route)} class:smart={sec?.key === 'smart'} data-index={i}
          class:drop-before={sec && dropAt?.key === sec.key && dropAt.gap === i}
          class:drop-after={sec && dropAt?.key === sec.key && dropAt.gap === i + 1 && i === sec.items.length - 1}
          title={app.sidebarCollapsed ? it.name : undefined}
          onpointerdown={(e) => sec && startRowDrag(e, i, lists[sec.key], (g) => (dropAt = g === null ? null : { key: sec.key, gap: g }), (f, t) => move(sec.key, f, t))}
          onclick={() => !justDragged() && app.navigate(it.route)}>
    {#if it.iconUrl}<img class="aicon" src={it.iconUrl} alt="" width="20" height="20" />{:else if it.icon}<it.icon size={20} strokeWidth={1.75} />{/if}
    <span class="label">{it.name}</span>
    {#if it.route.page === 'yt' && app.activeDownloads}<span class="count" title="Downloading">{app.activeDownloads}</span>{/if}
    {#if it.route.page === 'devices' && app.syncing}<span class="count" title="Syncing">↻</span>{/if}
  </button>
{/snippet}

<nav class:collapsed={app.sidebarCollapsed}>
  <div class="brand">
    <img class="mark" src="/rytunes-mark.svg" alt="" width="22" height="22" />
    <span class="label name"><span class="ry">ry</span>Tunes</span>
    <button class="collapse icon-btn" title={app.sidebarCollapsed ? 'Expand sidebar' : 'Collapse sidebar'}
            onclick={() => app.toggleSidebar()}>
      <ChevronsLeft size={18} />
    </button>
  </div>
  <div class="scroll">
    {#each sections as sec (sec.key)}
      {#if sec.title}
        <button class="overline label section" onclick={() => toggle(sec.key)} oncontextmenu={(e) => app.openMenu(e, [{ label: 'Reset menu order', action: resetOrder }])}
                title={collapsed[sec.key] ? 'Show' : 'Hide'}>
          {sec.title}
          <span class="chev" class:shut={collapsed[sec.key]}><ChevronDown size={13} /></span>
        </button>
      {:else if sec.key !== 'top'}
        <div class="gap"></div>
      {/if}
      <div class="group" bind:this={lists[sec.key]} class:hidden={collapsed[sec.key] && !app.sidebarCollapsed}>
        {#each sec.items as it, i (it.name)}{@render item(it, i, sec)}{/each}
      </div>
      {#if app.sidebarCollapsed}<div class="gap"></div>{/if}
    {/each}
  </div>
  {@render item({ name: 'Settings', icon: SlidersHorizontal, route: { page: 'settings' } }, 0, null)}
</nav>

<style>
  .aicon { border-radius: 5px; object-fit: cover; flex-shrink: 0; }
  nav {
    width: 240px; background: var(--bg-sidebar); padding: 18px 12px; display: flex; flex-direction: column;
    transition: width 0.18s ease; overflow: hidden; flex-shrink: 0;
  }
  nav.collapsed { width: 76px; }
  .brand { display: flex; align-items: center; gap: 10px; padding: 0 6px 18px 6px; height: 44px; }
  /* The notes at 60%, then "ry" heavy at 60% and "Tunes" regular. */
  .mark { opacity: 0.6; margin-left: 4px; flex-shrink: 0; }
  .name { font-size: 21px; font-weight: 400; letter-spacing: -0.4px; flex: 1; }
  .name .ry { font-weight: 900; color: rgba(255, 255, 255, 0.6); }
  .collapse { width: 36px; height: 36px; transition: transform 0.18s; flex-shrink: 0; }
  nav.collapsed .collapse { transform: rotate(180deg); }
  nav.collapsed .brand { flex-direction: column; height: auto; gap: 8px; padding-bottom: 10px; }
  .scroll { flex: 1; overflow-y: auto; overflow-x: hidden; }
  .item {
    display: flex; align-items: center; gap: 12px; width: 100%; padding: 9px 12px; border-radius: 6px;
    color: var(--text-secondary); font-size: 14px; font-weight: 600; text-align: left; white-space: nowrap;
    margin-bottom: 2px; position: relative; touch-action: none;
  }
  .item.smart { font-weight: 500; }
  .item:hover { color: #fff; }
  .item.active { background: var(--bg-sidebar-active); color: #fff; }
  .item.drop-before::before, .item.drop-after::after { content: ''; position: absolute; left: 8px; right: 8px; height: 2px; background: var(--accent); border-radius: 2px; }
  .item.drop-before::before { top: -2px; }
  .item.drop-after::after { bottom: -2px; }
  .section { display: flex; align-items: center; justify-content: space-between; width: 100%; padding: 20px 12px 8px; text-align: left; }
  .section:hover { color: #fff; }
  .chev { display: inline-flex; transition: transform 0.15s; opacity: 0; }
  .section:hover .chev, .chev.shut { opacity: 1; }
  .chev.shut { transform: rotate(-90deg); }
  .group.hidden { display: none; }
  .gap { height: 14px; }
  .count { margin-left: auto; min-width: 20px; height: 18px; padding: 0 6px; border-radius: 999px; background: var(--accent); color: #fff; font-size: 11px; font-weight: 700; display: inline-flex; align-items: center; justify-content: center; }
  nav.collapsed .count { position: absolute; margin: -18px 0 0 22px; min-width: 16px; height: 16px; padding: 0 4px; font-size: 10px; }
  nav.collapsed .label { display: none; }
  nav.collapsed .item { justify-content: center; padding: 10px 0; }
</style>
