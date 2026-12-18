<script lang="ts">
  import { ChevronLeft, ChevronRight, Search, X } from 'lucide-svelte';
  import { app } from '../lib/app.svelte';

  // One search for everything: your library first, then YouTube Music.
  let input = $state<HTMLInputElement>();
  let timer = 0;
  function go(q: string) {
    const v = q.trim();
    if (!v) return;
    if (app.route.page === 'search') app.replace({ page: 'search', q: v });
    else app.navigate({ page: 'search', q: v });
  }
  function onInput() {
    clearTimeout(timer);
    timer = window.setTimeout(() => go(app.search), 220);
  }
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') { app.search = ''; input?.blur(); }
    if (e.key === 'Enter') { clearTimeout(timer); go(app.search); }
  }
  // Show the query of the results page; clear the box elsewhere.
  $effect(() => {
    const r = app.route;
    if (r.page === 'search') { if (app.search.trim() !== r.q) app.search = r.q; }
    else if (document.activeElement !== input) app.search = '';
  });
</script>

<header>
  <button class="nav" disabled={!app.canBack} onclick={() => app.back()} title="Back"><ChevronLeft size={18} /></button>
  <button class="nav" disabled={!app.canForward} onclick={() => app.forward()} title="Forward"><ChevronRight size={18} /></button>
  <label class="search">
    <Search size={16} color="#8a8a92" />
    <input bind:this={input} placeholder="Search your library and YouTube Music" bind:value={app.search} oninput={onInput} onkeydown={onKey} />
    {#if app.search}<button class="clear" onclick={() => { app.search = ''; input?.focus(); }} title="Clear"><X size={14} /></button>{/if}
  </label>
  <div class="spacer"></div>
  {#if app.activeDownloads}
    <button class="scan dl" onclick={() => app.navigate({ page: 'yt' })}>Downloading {app.activeDownloads} from YouTube Music…</button>
  {/if}
  {#if app.scan}
    <div class="scan">Scanning {app.scan.done} / {app.scan.total}</div>
  {/if}
</header>

<style>
  header { height: 72px; display: flex; align-items: center; gap: 10px; padding: 0 var(--pad-x) 0 28px; flex-shrink: 0; }
  .nav {
    width: 34px; height: 34px; border-radius: 50%; background: var(--bg-input);
    display: inline-flex; align-items: center; justify-content: center; color: #fff;
  }
  .nav:disabled { opacity: 0.45; }
  .search {
    margin-left: 12px; width: 420px; height: 38px; border-radius: 999px; background: var(--bg-input);
    display: flex; align-items: center; gap: 10px; padding: 0 14px;
  }
  .search input { flex: 1; background: none; border: 0; outline: none; font-size: 14px; min-width: 0; }
  .search input::placeholder { color: var(--text-tertiary); }
  .clear { color: var(--text-tertiary); display: inline-flex; }
  .spacer { flex: 1; }
  .scan { font-size: 12px; color: var(--text-secondary); }
  .dl:hover { color: #fff; }
</style>
