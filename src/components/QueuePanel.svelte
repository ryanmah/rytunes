<script lang="ts">
  import { X, AudioLines } from 'lucide-svelte';
  import { api, fmtTime } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';
</script>

<aside>
  <div class="head">
    <div>
      <div class="overline">Play queue</div>
      <div class="count">{app.player.queue.length} tracks</div>
    </div>
    <button class="icon-btn" title="Close" onclick={() => (app.queueOpen = false)}><X size={18} /></button>
  </div>
  <div class="list">
    {#if app.player.queue.length === 0}
      <p class="empty">Nothing queued. Play an album to fill the queue.</p>
    {/if}
    {#each app.player.queue as t, i (i + ':' + t.id)}
      {@const cur = app.player.index === i}
      <button class="row" class:cur ondblclick={() => api.playIndex(i)} title="Double-click to play">
        <div class="thumb"><Cover albumId={t.albumId} radius={3} /></div>
        <div class="text">
          <div class="t">{t.title}</div>
          <div class="a">{t.artist}</div>
        </div>
        {#if cur && app.player.playing}<AudioLines size={14} color="var(--accent)" />{:else}<span class="d tabular">{fmtTime(t.durationMs)}</span>{/if}
      </button>
    {/each}
  </div>
</aside>

<style>
  aside {
    width: 340px; flex-shrink: 0; background: var(--bg-panel); border-left: 1px solid var(--border-subtle);
    display: flex; flex-direction: column; min-height: 0;
  }
  .head { display: flex; justify-content: space-between; align-items: center; padding: 20px 16px 12px 20px; }
  .count { font-size: 20px; font-weight: 700; margin-top: 4px; }
  .list { overflow-y: auto; padding: 0 8px 16px; flex: 1; }
  .row { display: flex; align-items: center; gap: 12px; width: 100%; padding: 7px 10px; border-radius: 6px; text-align: left; }
  .row:hover { background: rgba(255, 255, 255, 0.05); }
  .row.cur { background: var(--bg-row-playing); }
  .row.cur .t { color: var(--accent); font-weight: 600; }
  .thumb { width: 36px; flex-shrink: 0; }
  .text { flex: 1; min-width: 0; }
  .t { font-size: 13px; font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .a { font-size: 12px; color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-top: 2px; }
  .d { font-size: 12px; color: var(--text-tertiary); }
  .empty { color: var(--text-secondary); font-size: 13px; padding: 0 12px; }
</style>
