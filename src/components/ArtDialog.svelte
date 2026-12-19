<script lang="ts">
  // Find album art: covers from Apple Music and the Cover Art Archive for an
  // album without one; the chosen one is saved as cover.jpg in its folder.
  import { X, LoaderCircle } from 'lucide-svelte';
  import { api, type Album, type ArtCandidate } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let { album }: { album: Album } = $props();
  let found = $state<ArtCandidate[] | null>(null);
  let hasCover = $state(false);
  let error = $state('');
  let saving = $state<string | null>(null);
  let broken = $state(new Set<string>());

  $effect(() => {
    api.albumArtFind(album.id)
      .then((r) => { found = r.candidates; hasCover = r.hasCover; })
      .catch((e) => { error = String(e); found = []; });
  });
  async function save(c: ArtCandidate) {
    saving = c.url;
    try { await api.albumArtSave(album.id, c.url); app.notify(`Saved a cover for ${album.title}`); app.dialog = null; }
    catch (e) { app.notify(String(e)); }
    finally { saving = null; }
  }
  const visible = $derived((found ?? []).filter((c) => !broken.has(c.url)));
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && (app.dialog = null)} />
<div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && (app.dialog = null)}>
  <div class="dlg" role="dialog" aria-modal="true">
    <div class="top">
      <div><h2>Album art</h2><div class="sub">{album.title} · {album.artist}</div></div>
      <button class="icon-btn" title="Close" onclick={() => (app.dialog = null)}><X size={16} /></button>
    </div>
    {#if hasCover}
      <p class="note">This album already has a cover. ryTunes only adds covers to albums that have none.</p>
    {:else if found === null}
      <p class="note"><LoaderCircle size={13} class="spin" /> Looking on Apple Music and the Cover Art Archive…</p>
    {:else if !visible.length}
      <p class="note">{error || 'No covers found for this album.'}</p>
    {:else}
      <p class="note">Pick the right one: it's saved as cover.jpg in the album's folder.</p>
      <div class="grid">
        {#each visible as c (c.url)}
          <button class="cand" disabled={!!saving} onclick={() => save(c)}>
            <img src={c.url} alt="" loading="lazy" onerror={() => (broken = new Set([...broken, c.url]))} />
            <b>{c.title}</b>
            <span>{c.artist}{c.year ? ` · ${c.year}` : ''}</span>
            <span class="src">{saving === c.url ? 'Saving…' : c.source}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); z-index: 200; display: flex; align-items: center; justify-content: center; }
  .dlg { width: min(860px, 92vw); max-height: 86vh; overflow-y: auto; background: #17171a; border: 1px solid var(--border-strong); border-radius: 14px; padding: 18px 22px 22px; box-shadow: 0 30px 80px rgba(0, 0, 0, 0.6); }
  .top { display: flex; align-items: flex-start; justify-content: space-between; }
  h2 { font-size: 20px; margin: 0; }
  .sub { font-size: 13px; color: var(--text-secondary); margin-top: 2px; }
  .note { font-size: 13px; color: var(--text-secondary); display: flex; align-items: center; gap: 6px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(170px, 1fr)); gap: 14px; }
  .cand { display: flex; flex-direction: column; gap: 3px; text-align: left; padding: 8px; border-radius: 10px; }
  .cand:hover { background: var(--bg-control); }
  .cand img { width: 100%; aspect-ratio: 1; object-fit: cover; border-radius: 6px; background: var(--bg-control); margin-bottom: 4px; }
  .cand b { font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .cand span { font-size: 12px; color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .cand .src { color: var(--text-tertiary); font-size: 11px; }
</style>
