<script module lang="ts">
  import type { RadioDiscover } from '../lib/api';
  // Recommendations survive leaving and coming back to the page.
  let discoverCache: RadioDiscover | null = null;
  let categoriesCache: { label: string; tag: string }[] = [];
</script>

<script lang="ts">
  import { Search, X, RotateCw, ChevronLeft, ChevronRight, Pause, Play } from 'lucide-svelte';
  import { api, type Station } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { radio, homeCountry, countryName } from '../lib/radio.svelte';
  import StationCard from './StationCard.svelte';

  let discover = $state<RadioDiscover | null>(discoverCache);
  let discoverError = $state<string | null>(null);
  let categories = $state(categoriesCache);
  let query = $state('');
  // What the list area shows instead of the home sections: a search or a category.
  let list = $state<{ title: string; stations: Station[] | null; error?: string } | null>(null);
  let listToken = 0;
  const country = homeCountry();

  $effect(() => { app.resetTint(); });
  $effect(() => {
    radio.load();
    if (!categories.length) api.radioCategories().then((c) => (categories = categoriesCache = c));
    loadDiscover(false);
  });
  // New presets change "For you": refresh recommendations when they do.
  let presetCount = -1;
  $effect(() => {
    const n = radio.presets.length;
    if (!radio.loaded) return;
    if (presetCount >= 0 && n !== presetCount) loadDiscover(true);
    presetCount = n;
  });
  async function loadDiscover(force: boolean) {
    if (discover && !force) return;
    discoverError = null;
    try { discover = discoverCache = await api.radioDiscover(country); }
    catch (e) { discoverError = String(e); }
  }
  async function show(title: string, fetch: () => Promise<Station[]>) {
    const token = ++listToken;
    list = { title, stations: null };
    try { const st = await fetch(); if (token === listToken) list = { title, stations: st }; }
    catch (e) { if (token === listToken) list = { title, stations: [], error: String(e) }; }
  }
  function search(e: Event) {
    e.preventDefault();
    const q = query.trim();
    if (!q) { list = null; return; }
    show(`“${q}”`, () => api.radioSearch(q));
  }
  function back() { list = null; query = ''; listToken++; }
  const presetPlaying = (s: Station) => radio.playing(s) && app.player.playing;
</script>

<div class="page">
  <div class="overline">Radio</div>
  <h1>Radio</h1>

  {#if radio.presets.length}
    <div class="presets">
      {#each radio.presets as p, i (p.uuid)}
        <button class="preset" class:on={radio.playing(p)} title={p.name}
                onclick={() => (radio.playing(p) ? api.togglePause() : radio.play(p))}
                oncontextmenu={(e) => app.openMenu(e, [
                  { label: 'Move left', action: () => radio.move(p, -1) },
                  { label: 'Move right', action: () => radio.move(p, 1) },
                  { label: 'Remove preset', action: () => radio.toggle(p) },
                ])}>
          <span class="num">{i + 1}</span>
          <span class="pname">{p.name}</span>
          <span class="pi">{#if presetPlaying(p)}<Pause size={13} fill="currentColor" />{:else}<Play size={13} fill="currentColor" />{/if}</span>
        </button>
      {/each}
    </div>
  {/if}

  <form class="search" onsubmit={search}>
    <Search size={16} color="#8a8a92" />
    <input placeholder="Search stations by name, genre or city" bind:value={query} />
    {#if query || list}<button type="button" class="clear" title="Clear" onclick={back}><X size={15} /></button>{/if}
  </form>

  {#if categories.length}
    <div class="cats">
      {#each categories as c (c.tag)}
        <button class="pill" class:selected={list?.title === c.label} onclick={() => { query = ''; show(c.label, () => api.radioTag(c.tag)); }}>{c.label}</button>
      {/each}
    </div>
  {/if}

  {#if list}
    <div class="listhead">
      <button class="icon-btn" title="Back to stations" onclick={back}><ChevronLeft size={18} /></button>
      <h2>{list.title}</h2>
    </div>
    {#if !list.stations}<p class="muted">Finding stations…</p>
    {:else if list.error}<p class="err">{list.error}</p>
    {:else if !list.stations.length}<p class="muted">No stations found that ryTunes can play.</p>
    {:else}<div class="grid">{#each list.stations as s (s.uuid)}<StationCard station={s} />{/each}</div>{/if}
  {:else}
    {#if !radio.presets.length && radio.loaded}
      <p class="hint">Tip: star a station to save it as a preset. Presets stay at the top of this page, numbered like the buttons on a car radio.</p>
    {/if}

    {#if radio.recent.length}
      <h2>Recently played</h2>
      <div class="grid">{#each radio.recent.slice(0, 6) as s (s.uuid)}<StationCard station={s} />{/each}</div>
    {/if}

    {#if discoverError}
      <div class="error"><p class="err">{discoverError}</p><button class="pill" onclick={() => loadDiscover(true)}><RotateCw size={14} /> Retry</button></div>
    {:else if !discover}
      <p class="muted">Finding stations…</p>
    {:else}
      {#if discover.forYou.length}
        <h2>For you</h2>
        <p class="sub">Like your {radio.presets.length ? 'presets and ' : ''}recent listening: {discover.tags.join(', ')}</p>
        <div class="grid">{#each discover.forYou.slice(0, 12) as s (s.uuid)}<StationCard station={s} />{/each}</div>
      {/if}
      {#if discover.local.length}
        <h2>Popular in {countryName(country)}</h2>
        <div class="grid">{#each discover.local.slice(0, 12) as s (s.uuid)}<StationCard station={s} />{/each}</div>
      {/if}
      <h2>Popular worldwide <button class="icon-btn small" title="Refresh" onclick={() => loadDiscover(true)}><RotateCw size={13} /></button></h2>
      <div class="grid">{#each discover.world.slice(0, 18) as s (s.uuid)}<StationCard station={s} />{/each}</div>
    {/if}
    <p class="credit">Stations from the community-run <button class="link" onclick={() => import('@tauri-apps/plugin-opener').then((o) => o.openUrl('https://www.radio-browser.info'))}>Radio Browser</button> directory.</p>
  {/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 8px 0 18px; }
  h2 { font-size: 22px; font-weight: 800; margin: 30px 0 12px; display: flex; align-items: center; gap: 10px; }
  .sub { color: var(--text-tertiary); font-size: 12px; margin: -6px 0 12px; }
  .muted { color: var(--text-secondary); }
  .err { color: var(--accent-badge-text); }
  .hint { color: var(--text-tertiary); font-size: 13px; margin: 18px 0 0; }
  .presets { display: grid; grid-template-columns: repeat(auto-fill, minmax(170px, 1fr)); gap: 8px; margin-bottom: 18px; }
  .preset { display: flex; align-items: center; gap: 10px; height: 46px; padding: 0 12px 0 6px; border-radius: 10px; background: var(--bg-card); border: 1px solid rgba(255, 255, 255, 0.08); min-width: 0; text-align: left; }
  .preset:hover { background: var(--bg-control); }
  .preset.on { border-color: var(--accent); }
  .num { width: 30px; height: 30px; border-radius: 7px; background: var(--bg-control-active); display: flex; align-items: center; justify-content: center; font-weight: 800; font-size: 14px; flex-shrink: 0; font-variant-numeric: tabular-nums; }
  .preset.on .num { background: var(--accent); }
  .pname { flex: 1; min-width: 0; font-size: 13px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pi { color: var(--text-tertiary); display: inline-flex; }
  .preset.on .pi { color: #fff; }
  .search { display: flex; align-items: center; gap: 10px; max-width: 640px; height: 46px; padding: 0 12px 0 16px; border-radius: 999px; background: var(--bg-input); }
  .search input { flex: 1; min-width: 0; background: none; border: 0; outline: none; font-size: 14px; }
  .clear { color: var(--text-tertiary); display: inline-flex; }
  .clear:hover { color: #fff; }
  .cats { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 16px; }
  .listhead { display: flex; align-items: center; gap: 8px; margin: 26px 0 12px; }
  .listhead h2 { margin: 0; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 8px; }
  .icon-btn.small { width: 28px; height: 28px; }
  .error { display: flex; align-items: center; gap: 12px; margin-top: 24px; }
  .credit { color: var(--text-tertiary); font-size: 12px; margin-top: 34px; }
  .link { color: var(--text-secondary); text-decoration: underline; }
  .link:hover { color: #fff; }
</style>
