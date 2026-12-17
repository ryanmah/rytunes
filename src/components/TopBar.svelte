<script lang="ts">
  import { ChevronLeft, ChevronRight, Search, X } from 'lucide-svelte';
  import { app } from '../lib/app.svelte';

  function onInput() {
    // Search filters Albums and Tracks; from anywhere else it jumps to Albums.
    if (app.route.page !== 'albums' && app.route.page !== 'tracks') app.navigate({ page: 'albums' });
  }
</script>

<header>
  <button class="nav" disabled={!app.canBack} onclick={() => app.back()} title="Back"><ChevronLeft size={18} /></button>
  <button class="nav" disabled={!app.canForward} onclick={() => app.forward()} title="Forward"><ChevronRight size={18} /></button>
  <label class="search">
    <Search size={16} color="#8a8a92" />
    <input placeholder="Search" bind:value={app.search} oninput={onInput}
           onkeydown={(e) => e.key === 'Escape' && (app.search = '')} />
    {#if app.search}
      <button class="clear" onclick={() => (app.search = '')} title="Clear"><X size={14} /></button>
    {/if}
  </label>
  <div class="spacer"></div>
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
    margin-left: 12px; width: 380px; height: 38px; border-radius: 999px; background: var(--bg-input);
    display: flex; align-items: center; gap: 10px; padding: 0 14px;
  }
  .search input { flex: 1; background: none; border: 0; outline: none; font-size: 14px; min-width: 0; }
  .search input::placeholder { color: var(--text-tertiary); }
  .clear { color: var(--text-tertiary); display: inline-flex; }
  .spacer { flex: 1; }
  .scan { font-size: 12px; color: var(--text-secondary); }
</style>
