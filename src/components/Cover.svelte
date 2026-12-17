<script lang="ts">
  import { Disc3 } from 'lucide-svelte';
  import { coverUrl } from '../lib/api';
  let { albumId, size = '100%', radius = 4 }: { albumId: string | null; size?: string; radius?: number } = $props();
  let failed = $state(false);
  $effect(() => { albumId; failed = false; });
</script>

<div class="cover" style:width={size} style:border-radius="{radius}px">
  {#if albumId && !failed}
    <img src={coverUrl(albumId)} alt="" loading="lazy" draggable="false" onerror={() => (failed = true)} />
  {:else}
    <div class="none"><Disc3 size={32} strokeWidth={1.25} /></div>
  {/if}
</div>

<style>
  .cover { aspect-ratio: 1; overflow: hidden; background: var(--bg-control); position: relative; flex-shrink: 0; }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .none { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; color: #4a4a52; }
</style>
