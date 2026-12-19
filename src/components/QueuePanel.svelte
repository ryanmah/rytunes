<script lang="ts">
  import { X, AudioLines, ListPlus, Eraser, Infinity as InfinityIcon } from 'lucide-svelte';
  import { api, fmtTime } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { trackMenu } from '../lib/menus';
  import Cover from './Cover.svelte';
  import { startRowDrag } from '../lib/dragsort';

  let dropAt = $state<number | null>(null);
  let listEl: HTMLDivElement;
  async function saveAsPlaylist() {
    const name = await app.ask('Save queue as playlist', '', 'Save');
    if (!name) return;
    await api.createPlaylist(name, app.player.queue.map((t) => t.id));
    await app.refreshPlaylists();
    app.notify(`Saved “${name}”`);
  }
  $effect(() => { api.listenbrainzStatus().then((s) => (app.autoplay = s.autoplay)); });
  const remaining = $derived(app.player.queue.slice((app.player.index ?? -1) + 1).reduce((n, t) => n + t.durationMs, 0));
</script>

<aside>
  <div class="head">
    <div>
      <div class="overline">Play queue</div>
      <div class="count">{app.player.queue.length} tracks</div>
      {#if remaining}<div class="left">{fmtTime(remaining)} left after this</div>{/if}
    </div>
    <button class="icon-btn" title="Close" onclick={() => (app.queueOpen = false)}><X size={18} /></button>
  </div>
  <div class="actions">
    <button class="pill" disabled={!app.player.queue.length} onclick={saveAsPlaylist}><ListPlus size={14} /> Save as playlist</button>
    <button class="pill" disabled={app.player.queue.length < 2} onclick={() => api.clearQueue()}><Eraser size={14} /> Clear</button>
  </div>
  <label class="auto" title="When the queue is about to run out, add songs by similar artists: your library first, then YouTube Music">
    <InfinityIcon size={15} />
    <span>Keep playing similar music</span>
    <input type="checkbox" checked={app.autoplay} onchange={(e) => { app.autoplay = (e.currentTarget as HTMLInputElement).checked; api.setAutoplay(app.autoplay); }} />
  </label>
  <div class="list" role="list" bind:this={listEl}>
    {#if app.player.queue.length === 0}
      <p class="empty">Nothing queued. Play an album, or right-click tracks and choose Play next or Add to queue.</p>
    {/if}
    {#each app.player.queue as t, i (i + ':' + t.id)}
      {@const cur = app.player.index === i}
      <div class="row" class:cur class:drop-before={dropAt === i} class:drop-after={dropAt === i + 1 && i === app.player.queue.length - 1}
           role="listitem" data-index={i}
           onpointerdown={(e) => (e.target as HTMLElement).closest('.rm') || startRowDrag(e, i, listEl, (g) => (dropAt = g), (f, t) => api.moveInQueue(f, t))}
           ondblclick={() => api.playIndex(i)}
           oncontextmenu={(e) => app.openMenu(e, trackMenu([t], [{ label: 'Remove from queue', action: () => api.removeFromQueue(i) }]))}
           title="Double-click to play · drag to reorder">
        <div class="thumb"><Cover albumId={t.albumId} url={t.artUrl} radius={3} /></div>
        <div class="text">
          <div class="t">{t.title}</div>
          <div class="a">{t.artist}</div>
        </div>
        {#if cur && app.player.playing}<AudioLines size={14} color="var(--accent)" />{:else}<span class="d tabular">{fmtTime(t.durationMs)}</span>{/if}
        <button class="rm" title="Remove from queue" onclick={() => api.removeFromQueue(i)}><X size={14} /></button>
      </div>
    {/each}
  </div>
</aside>

<style>
  .auto { display: flex; align-items: center; gap: 8px; margin: 0 20px 10px; padding: 8px 12px; border-radius: 10px; background: var(--bg-control); font-size: 13px; cursor: pointer; }
  .auto span { flex: 1; }
  .auto input { accent-color: var(--accent); }
  aside {
    width: 340px; flex-shrink: 0; background: var(--bg-panel); border-left: 1px solid var(--border-subtle);
    display: flex; flex-direction: column; min-height: 0;
  }
  .head { display: flex; justify-content: space-between; align-items: flex-start; padding: 20px 16px 10px 20px; }
  .count { font-size: 20px; font-weight: 700; margin-top: 4px; }
  .left { font-size: 12px; color: var(--text-tertiary); margin-top: 4px; }
  .actions { display: flex; gap: 8px; padding: 0 20px 12px; }
  .actions .pill { height: 30px; font-size: 12px; padding: 0 12px; }
  .list { overflow-y: auto; padding: 0 8px 16px; flex: 1; }
  .row { display: flex; align-items: center; gap: 12px; width: 100%; padding: 7px 10px; border-radius: 6px; position: relative; cursor: grab; }
  .row:hover { background: rgba(255, 255, 255, 0.05); }
  .row.cur { background: var(--bg-row-playing); }
  .row.cur .t { color: var(--accent); font-weight: 600; }
  .row.drop-before::before, .row.drop-after::after { content: ''; position: absolute; left: 6px; right: 6px; height: 2px; background: var(--accent); }
  .row.drop-before::before { top: -1px; }
  .row.drop-after::after { bottom: -1px; }
  .thumb { width: 36px; flex-shrink: 0; }
  .text { flex: 1; min-width: 0; }
  .t { font-size: 13px; font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .a { font-size: 12px; color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-top: 2px; }
  .d { font-size: 12px; color: var(--text-tertiary); }
  .rm { color: var(--text-tertiary); display: none; }
  .rm:hover { color: #fff; }
  .row:hover .rm { display: inline-flex; }
  .row:hover .d { display: none; }
  .empty { color: var(--text-secondary); font-size: 13px; padding: 0 12px; line-height: 1.5; }
</style>
