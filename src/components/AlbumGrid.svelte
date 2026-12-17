<script lang="ts">
  import { Play } from 'lucide-svelte';
  import { api, type Album } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { albumMenu } from '../lib/menus';
  import Cover from './Cover.svelte';

  let { albums, min = 168, meta = (a: Album) => [a.year, a.format].filter(Boolean).join(' · '), showArtist = true }:
    { albums: Album[]; min?: number; meta?: (a: Album) => string; showArtist?: boolean } = $props();
</script>

<div class="grid" style:--min="{min}px">
  {#each albums as a (a.id)}
    <div class="card" role="button" tabindex="0"
         onclick={() => app.navigate({ page: 'album', id: a.id })}
         onkeydown={(e) => e.key === 'Enter' && app.navigate({ page: 'album', id: a.id })}
         oncontextmenu={(e) => app.openMenu(e, albumMenu(a))}>
      <div class="art">
        <Cover albumId={a.id} />
        <button class="play" title="Play {a.title}" onclick={(e) => { e.stopPropagation(); api.playAlbum(a.id); }}>
          <Play size={18} fill="#000" />
        </button>
      </div>
      <div class="title">{a.title}</div>
      {#if showArtist}<div class="artist">{a.artist}</div>{/if}
      <div class="meta">{meta(a)}</div>
    </div>
  {/each}
</div>

<style>
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(var(--min), 1fr)); gap: 28px 22px; }
  .card { cursor: pointer; outline: none; min-width: 0; }
  .art { position: relative; }
  .play {
    position: absolute; right: 10px; bottom: 10px; width: 40px; height: 40px; border-radius: 50%; background: #fff;
    display: flex; align-items: center; justify-content: center; color: #000; opacity: 0; transform: translateY(6px);
    transition: opacity 0.15s, transform 0.15s; box-shadow: 0 6px 16px rgba(0, 0, 0, 0.45);
  }
  .card:hover .play, .card:focus-visible .play { opacity: 1; transform: none; }
  .play:hover { transform: scale(1.06) !important; }
  .title { font-size: 14px; font-weight: 600; margin-top: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .artist { font-size: 13px; color: var(--text-secondary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .meta { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; }
</style>
