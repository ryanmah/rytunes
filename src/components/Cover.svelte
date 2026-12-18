<script lang="ts">
  import { Disc3 } from 'lucide-svelte';
  import { coverUrl } from '../lib/api';
  import { app } from '../lib/app.svelte';
  // `url` (a remote image, e.g. YouTube Music artwork) wins over the album's local cover.
  let { albumId = null, url = null, size = '100%', radius = 4 }:
    { albumId?: string | null; url?: string | null; size?: string; radius?: number } = $props();
  let failed = $state(false);
  // A cover that changed (saved or undone) gets a fresh address past the image cache.
  const rev = $derived(albumId ? app.coverRevs[albumId] ?? 0 : 0);
  $effect(() => { albumId; url; rev; failed = false; });
  const src = $derived(url || (albumId && !albumId.startsWith('yt:') ? coverUrl(albumId) + (rev ? `?r=${rev}` : '') : null));
</script>

<div class="cover" style:width={size} style:border-radius="{radius}px">
  {#if src && !failed}
    <img {src} referrerpolicy="no-referrer" alt="" loading="lazy" draggable="false" onerror={() => (failed = true)} />
  {:else}
    <div class="none"><Disc3 size={32} strokeWidth={1.25} /></div>
  {/if}
</div>

<style>
  .cover { aspect-ratio: 1; overflow: hidden; background: var(--bg-control); position: relative; flex-shrink: 0; }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .none { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; color: #4a4a52; }
</style>
