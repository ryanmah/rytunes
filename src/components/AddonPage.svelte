<script lang="ts">
  import { Search, RotateCw, X, Download, Play, CircleArrowUp } from 'lucide-svelte';
  import { api, type AddonPage } from '../lib/api';
  import { untrack } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import { addonIcon, addonIconUrl } from '../lib/addonIcons';
  import Cover from './Cover.svelte';
  import AddonSections from './AddonSections.svelte';
  import AddonSubtitle from './AddonSubtitle.svelte';
  import { upgradeAlbum } from '../lib/menus';

  let { id, browse = '', q = '' }: { id: string; browse?: string; q?: string } = $props();
  const addon = $derived(app.addon(id));
  let page = $state<AddonPage | null>(null);
  let error = $state<string | null>(null);
  let query = $state('');
  let results = $state<AddonPage | null>(null);
  let searching = $state(false);

  $effect(() => { app.resetTint(); });
  // Shows the copy loaded earlier (home pages load in the background at
  // start-up) and swaps in a fresh one when it arrives.
  async function load() {
    const key = `addon:${id}:${browse}`;
    error = null; page = pre.peek<AddonPage>(key) ?? null;
    try { const p = await pageData.addon(id, browse); if (`addon:${id}:${browse}` === key) page = p; }
    catch (e) { if (`addon:${id}:${browse}` === key && !page) error = String(e); }
  }
  $effect(() => { id; browse; load(); });

  // Opened with a search (from "Find in"): run it.
  $effect(() => { if (q) { query = q; untrack(() => search()); } });
  async function search(e?: Event) {
    e?.preventDefault();
    const q = query.trim();
    if (!q) { results = null; return; }
    searching = true;
    try { results = await api.addonPage(id, 'search', q); }
    catch (err) { app.notify(String(err)); }
    finally { searching = false; }
  }
  const Icon = $derived(addon ? addonIcon(addon.manifest.icon) : null);
  const iconUrl = $derived(addon ? addonIconUrl(addon.manifest.icon) : null);
  const canSearch = $derived(!!addon?.manifest.capabilities.includes('search'));
  const songs = $derived(page ? page.sections.flatMap((s) => s.items.filter((i) => i.play)) : []);
  let downloading = $state(false);
  async function downloadAll() {
    if (!addon || !songs.length) return;
    downloading = true;
    try { const n = await api.addonDownload(addon.manifest.id, songs.filter((i) => i.download)); app.notify(`Downloading ${n} ${n === 1 ? 'song' : 'songs'} into your library`); }
    catch (e) { app.notify(String(e)); }
    finally { downloading = false; }
  }
  // An album page for an album that's already in the library: its download
  // button upgrades the library's copy instead of adding a second one.
  let libraryAlbum = $state<string | null>(null);
  $effect(() => {
    libraryAlbum = null;
    const items = songs.filter((i) => i.download && i.meta?.album);
    if (!browse || !items.length) return;
    api.addonAlbumInLibrary(items).then((a) => { if (songs.includes(items[0])) libraryAlbum = a; }).catch(() => {});
  });
  async function upgrade() {
    if (!addon || !libraryAlbum) return;
    downloading = true;
    try { await upgradeAlbum(libraryAlbum, { addon: addon.manifest.id, items: songs.filter((i) => i.download) }); }
    finally { downloading = false; }
  }
  function playAll() {
    if (addon && songs.length) api.addonPlay(addon.manifest.id, addon.manifest.name, songs, 0, page?.title ?? '').catch((e) => app.notify(String(e)));
  }
</script>

<div class="page">
  {#if !addon}
    <p class="muted">This addon isn't installed. Add it under Settings → Addons.</p>
  {:else}
    {#if !browse}
      <div class="head">
        <span class="badge">{#if iconUrl}<img src={iconUrl} alt="" />{:else if Icon}<Icon size={26} />{/if}</span>
        <div>
          <div class="overline">Addon</div>
          <h1>{addon.manifest.name}</h1>
        </div>
      </div>
      {#if canSearch}
        <form class="search" onsubmit={search}>
          <Search size={16} color="#8a8a92" />
          <input placeholder={addon.manifest.searchHint || `Search ${addon.manifest.name}`} bind:value={query} />
          {#if query || results}<button type="button" class="clear" title="Clear" onclick={() => { query = ''; results = null; }}><X size={15} /></button>{/if}
          <button class="pill selected" type="submit" disabled={!query.trim() || searching}>{searching ? 'Searching…' : 'Search'}</button>
        </form>
      {/if}
    {:else if page}
      <div class="hero">
        {#if page.image}<div class="hart"><Cover url={page.image} radius={12} /></div>{/if}
        <div class="hinfo">
          <div class="overline">{addon.manifest.name}</div>
          <h1>{page.title}</h1>
          {#if page.subtitle}<div class="sub"><AddonSubtitle addon={addon.manifest.id} text={page.subtitle} links={page.subtitleLinks ?? []} /></div>{/if}
          {#if page.description}<p class="desc">{page.description}</p>{/if}
          {#if songs.length}
            <div class="acts">
              <button class="pill selected" onclick={playAll}><Play size={13} fill="#000" /> Play</button>
              {#if page.downloadable && songs.some((i) => i.download)}
                {#if libraryAlbum}
                  <button class="pill" disabled={downloading} onclick={upgrade} title="Replace the songs in your library's copy of this album with these, where they're better quality. They keep their place in your playlists."><CircleArrowUp size={13} /> {downloading ? 'Matching songs…' : 'Upgrade library album'}</button>
                {:else}
                  <button class="pill" disabled={downloading} onclick={downloadAll}><Download size={13} /> {downloading ? 'Finding songs…' : 'Download'}</button>
                {/if}
              {/if}
            </div>
          {/if}
        </div>
      </div>
    {/if}

    {#if results}
      {#if !results.sections.length}<p class="muted">Nothing on {addon.manifest.name} matches.</p>
      {:else}<AddonSections {addon} bind:sections={results.sections} />{/if}
    {:else if error}
      <div class="error"><p>{error}</p><button class="pill" onclick={load}><RotateCw size={14} /> Retry</button></div>
    {:else if !page}
      <p class="muted">Loading {addon.manifest.name}…</p>
    {:else}
      <AddonSections {addon} bind:sections={page.sections} context={browse ? page.title : ''} here={browse} />
    {/if}
  {/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .head { display: flex; align-items: center; gap: 16px; margin-bottom: 18px; }
  .badge { width: 56px; height: 56px; border-radius: 14px; background: var(--bg-control-active); display: flex; align-items: center; justify-content: center; overflow: hidden; }
  .badge img { width: 100%; height: 100%; object-fit: cover; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 4px 0 0; line-height: 1.05; }
  .search { display: flex; align-items: center; gap: 10px; max-width: 640px; height: 46px; padding: 0 6px 0 16px; border-radius: 999px; background: var(--bg-input); }
  .search input { flex: 1; min-width: 0; background: none; border: 0; outline: none; font-size: 14px; }
  .clear { color: var(--text-tertiary); display: inline-flex; }
  .clear:hover { color: #fff; }
  .hero { display: flex; gap: 28px; align-items: flex-end; }
  .hart { width: 220px; flex-shrink: 0; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55); border-radius: 12px; }
  .hinfo { min-width: 0; }
  .hinfo h1 { margin-top: 10px; }
  .sub { color: var(--text-secondary); font-size: 13px; margin-top: 8px; }
  .desc { color: var(--text-secondary); font-size: 13px; line-height: 1.5; max-width: 760px; margin: 12px 0 0; display: -webkit-box; -webkit-line-clamp: 5; line-clamp: 5; -webkit-box-orient: vertical; overflow: hidden; }
  .muted { color: var(--text-secondary); margin-top: 24px; }
  .acts { display: flex; gap: 8px; margin-top: 16px; }
  .error { display: flex; align-items: center; gap: 12px; margin-top: 24px; color: var(--accent-badge-text); }
</style>
