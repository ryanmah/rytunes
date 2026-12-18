<script lang="ts">
  import { ChevronLeft, ChevronRight, Search, X, User, Disc3, Music } from 'lucide-svelte';
  import { api, type Suggestion } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import DownloadsButton from './DownloadsButton.svelte';

  // Typing only asks the library for a few text suggestions (no artwork, no
  // YouTube); the real search runs when Enter is pressed.
  let input = $state<HTMLInputElement>();
  let text = $state('');
  let suggestions = $state<Suggestion[]>([]);
  let open = $state(false);
  let highlight = $state(-1);
  let timer = 0;
  let inFlight = false;
  let pending: string | null = null;

  async function fetchSuggestions(q: string) {
    if (inFlight) { pending = q; return; } // one request at a time; the latest wins
    inFlight = true;
    try {
      const r = q.trim() ? await api.searchSuggestions(q) : [];
      if (text === q) { suggestions = r; highlight = -1; }
    } catch { /* suggestions are optional */ }
    inFlight = false;
    if (pending !== null) { const p = pending; pending = null; if (p === text) fetchSuggestions(p); }
  }
  function onInput() {
    open = true;
    clearTimeout(timer);
    if (!text.trim()) { suggestions = []; return; }
    timer = window.setTimeout(() => fetchSuggestions(text), 180);
  }
  function submit() {
    const q = text.trim();
    clearTimeout(timer);
    open = false;
    if (!q) return;
    app.navigate({ page: 'search', q });
  }
  function pick(s: Suggestion) {
    open = false;
    clearTimeout(timer);
    if (s.kind === 'artist') app.navigate({ page: 'artist', name: s.id });
    else if (s.kind === 'album') app.navigate({ page: 'album', id: s.id });
    else { text = s.text; submit(); }
  }
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') { if (open && suggestions.length) open = false; else { text = ''; input?.blur(); } }
    else if (e.key === 'ArrowDown' && suggestions.length) { e.preventDefault(); open = true; highlight = (highlight + 1) % suggestions.length; }
    else if (e.key === 'ArrowUp' && suggestions.length) { e.preventDefault(); highlight = highlight <= 0 ? suggestions.length - 1 : highlight - 1; }
    else if (e.key === 'Enter') { if (open && highlight >= 0 && suggestions[highlight]) pick(suggestions[highlight]); else submit(); }
  }

  // Show the query of a results page when arriving on one (only on navigation,
  // never while typing).
  let lastRoute = '';
  $effect(() => {
    const r = app.route;
    const key = JSON.stringify(r);
    if (key === lastRoute) return;
    lastRoute = key;
    if (r.page === 'search') text = r.q;
    else if (document.activeElement !== input) text = '';
    open = false;
  });
  const icons = { artist: User, album: Disc3, track: Music };
</script>

<header>
  <button class="nav" disabled={!app.canBack} onclick={() => app.back()} title="Back"><ChevronLeft size={18} /></button>
  <button class="nav" disabled={!app.canForward} onclick={() => app.forward()} title="Forward"><ChevronRight size={18} /></button>
  <div class="searchwrap">
    <label class="search">
      <Search size={16} color="#8a8a92" />
      <input bind:this={input} placeholder="Search your library and YouTube Music" bind:value={text}
             oninput={onInput} onkeydown={onKey} onfocus={() => (open = true)} onblur={() => setTimeout(() => (open = false), 150)}
             autocomplete="off" spellcheck="false" />
      {#if text}<button class="clear" onclick={() => { text = ''; suggestions = []; input?.focus(); }} title="Clear"><X size={14} /></button>{/if}
    </label>
    {#if open && text.trim()}
      <div class="suggest" role="listbox">
        <button class="row" class:hl={highlight === -1} onmousedown={(e) => { e.preventDefault(); submit(); }}>
          <Search size={14} /> <span>Search for “<b>{text.trim()}</b>”</span><span class="hint">Enter</span>
        </button>
        {#each suggestions as s, i (s.kind + s.id)}
          {@const Icon = icons[s.kind]}
          <button class="row" class:hl={highlight === i} onmousedown={(e) => { e.preventDefault(); pick(s); }} onmouseenter={() => (highlight = i)}>
            <Icon size={14} /> <span class="text">{s.text}</span><span class="detail">{s.detail}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
  <div class="spacer"></div>
  {#if app.importing}
    <div class="scan" title={app.importing.current ?? ''}>Importing {app.importing.done} / {app.importing.total}</div>
  {:else if app.scan}
    <div class="scan">Scanning {app.scan.done} / {app.scan.total}</div>
  {/if}
  <DownloadsButton />
</header>

<style>
  header { height: 72px; display: flex; align-items: center; gap: 10px; padding: 0 var(--pad-x) 0 28px; flex-shrink: 0; position: relative; z-index: 30; }
  .nav {
    width: 34px; height: 34px; border-radius: 50%; background: var(--bg-input);
    display: inline-flex; align-items: center; justify-content: center; color: #fff;
  }
  .nav:disabled { opacity: 0.45; }
  .searchwrap { position: relative; margin-left: 12px; }
  .search {
    width: 420px; height: 38px; border-radius: 999px; background: var(--bg-input);
    display: flex; align-items: center; gap: 10px; padding: 0 14px;
  }
  .search input { flex: 1; background: none; border: 0; outline: none; font-size: 14px; min-width: 0; }
  .search input::placeholder { color: var(--text-tertiary); }
  .clear { color: var(--text-tertiary); display: inline-flex; }
  .suggest {
    position: absolute; top: 44px; left: 0; width: 420px; padding: 6px; border-radius: 12px;
    background: var(--bg-popover); backdrop-filter: var(--blur); -webkit-backdrop-filter: var(--blur);
    border: 1px solid var(--border-strong); box-shadow: 0 16px 40px rgba(0, 0, 0, 0.55);
  }
  .row { display: flex; align-items: center; gap: 10px; width: 100%; padding: 8px 10px; border-radius: 8px; text-align: left; font-size: 13px; color: var(--text-secondary); }
  .row.hl { background: var(--bg-control-active); color: #fff; }
  .row b { color: #fff; }
  .text { color: #fff; font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .detail, .hint { margin-left: auto; font-size: 11px; color: var(--text-tertiary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 45%; }
  .spacer { flex: 1; }
  .scan { font-size: 12px; color: var(--text-secondary); }
</style>
