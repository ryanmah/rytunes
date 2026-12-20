<script lang="ts">
  import { untrack } from 'svelte';
  import { Download, ChevronRight, RotateCcw, Eraser, FolderOpen, Check, AlertCircle, HardDriveDownload } from 'lucide-svelte';
  import { revealItemInDir } from '@tauri-apps/plugin-opener';
  import { api, fmtBytes, type DlItem } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';

  let open = $state(false);
  let expanded = $state<Set<string>>(new Set());
  let root = $state<HTMLElement>();

  // One list per album (or per artist's loose songs), newest first.
  interface Group { key: string; title: string; artist: string; thumbnail: string; source: string; items: DlItem[] }
  const groups = $derived.by(() => {
    const map = new Map<string, Group>();
    for (const d of app.downloads) {
      const key = `${d.album || 'Songs'}\u0000${d.album ? '' : d.artist}\u0000${d.source ?? ''}`;
      let g = map.get(key);
      if (!g) map.set(key, (g = { key, title: d.album || 'Songs', artist: d.artist, thumbnail: d.thumbnail, source: d.source ?? '', items: [] }));
      g.items.push(d);
    }
    // Lists with failed songs first, then ones still going, then the rest;
    // newest first within each.
    const rank = (g: Group) => (g.items.some((d) => d.status === 'failed') ? 0 : g.items.some((d) => d.status === 'queued' || d.status === 'downloading') ? 1 : 2);
    const order = [...map.values()].reverse();
    for (const g of order) g.items.sort((a, b) => Number(b.status === 'failed') - Number(a.status === 'failed'));
    return order.map((g, i) => ({ g, i })).sort((a, b) => rank(a.g) - rank(b.g) || a.i - b.i).map((x) => x.g);
  });
  const pct = (items: DlItem[]) =>
    items.length ? Math.round(items.reduce((n, d) => n + (d.status === 'downloading' ? d.progress : d.status === 'queued' ? 0 : 100), 0) / items.length) : 0;
  const counts = (items: DlItem[]) => ({
    done: items.filter((d) => d.status === 'done' || d.status === 'skipped').length,
    failed: items.filter((d) => d.status === 'failed').length,
    busy: items.filter((d) => d.status === 'queued' || d.status === 'downloading').length,
  });
  const active = $derived(app.downloads.filter((d) => d.status === 'queued' || d.status === 'downloading'));
  // Overall progress of what's still going (the lists that have work left).
  const overall = $derived(pct(groups.filter((g) => counts(g.items).busy).flatMap((g) => g.items)));
  const failed = $derived(app.downloads.filter((d) => d.status === 'failed').length);
  const finished = $derived(app.downloads.filter((d) => d.status !== 'queued' && d.status !== 'downloading').length);
  const sync = $derived(app.syncing);
  const busy = $derived(active.length > 0 || !!sync);
  const R = 15, C = 2 * Math.PI * R;
  const ring = $derived(sync && !active.length ? (sync.progress ? sync.progress.bytesDone / Math.max(1, sync.progress.bytesTotal) * 100 : 0) : overall);

  // Failures not yet looked at turn the button red until it's opened.
  let seen = $state<Set<string>>(new Set());
  const failedIds = $derived(app.downloads.filter((d) => d.status === 'failed').map((d) => d.videoId));
  const unseen = $derived(failedIds.some((id) => !seen.has(id)));
  $effect(() => { const ids = failedIds; if (open) untrack(() => (seen = new Set([...seen, ...ids]))); });
  // Only there while something is downloading or syncing, or a failure is waiting.
  const visible = $derived(busy || unseen || open);
  async function retryIds(ids: string[]) {
    try { const n = await api.ytRetry(ids); app.notify(`Retrying ${n} ${n === 1 ? 'song' : 'songs'}`); }
    catch (e) { app.notify(String(e).split('\n')[0]); }
  }

  function toggle(key: string) {
    const s = new Set(expanded);
    if (s.has(key)) s.delete(key); else s.add(key);
    expanded = s;
  }
  async function retry() {
    try { const n = await api.ytRetryFailed(); app.notify(`Retrying ${n} ${n === 1 ? 'song' : 'songs'}`); }
    catch (e) { app.notify(String(e).split('\n')[0]); }
  }
  $effect(() => {
    if (!open) return;
    const close = (e: PointerEvent) => { if (root && !root.contains(e.target as Node)) open = false; };
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') open = false; };
    window.addEventListener('pointerdown', close);
    window.addEventListener('keydown', esc);
    return () => { window.removeEventListener('pointerdown', close); window.removeEventListener('keydown', esc); };
  });
</script>

{#if visible}
<div class="wrap" bind:this={root}>
  <button class="btn" class:busy class:on={open} class:error={unseen} title={unseen ? 'Some downloads failed' : busy ? `Downloading ${active.length} ${active.length === 1 ? 'song' : 'songs'}` : 'Downloads'} onclick={() => (open = !open)}>
    {#if busy}
      <svg viewBox="0 0 36 36" class="ring"><circle cx="18" cy="18" r={R} class="track" /><circle cx="18" cy="18" r={R} class="fill" stroke-dasharray={C} stroke-dashoffset={C * (1 - ring / 100)} /></svg>
    {/if}
    <Download size={17} />
    {#if unseen}<span class="badge err">!</span>
    {:else if active.length}<span class="badge">{active.length > 99 ? '99+' : active.length}</span>{/if}
  </button>

  {#if open}
    <div class="pop" role="dialog" aria-label="Downloads">
      <div class="head">
        <h3>Downloads</h3>
        {#if failed}<button class="pill small retryall" onclick={retry} title="Try every failed download again"><RotateCcw size={12} /> Retry all failed ({failed})</button>{/if}
        <span class="sum">{active.length ? `${active.length} left · ${overall}%` : app.downloads.length ? (failed ? '' : 'All done') : ''}</span>
      </div>

      {#if sync}
        {@const p = sync.progress}
        <div class="group">
          <button class="ghead" onclick={() => { open = false; app.navigate({ page: 'devices' }); }}>
            <span class="gicon"><HardDriveDownload size={18} /></span>
            <span class="gtext">
              <span class="gt">Syncing to your device</span>
              <span class="gm">{p ? `${p.done} of ${p.total} files · ${fmtBytes(p.bytesDone)} of ${fmtBytes(p.bytesTotal)}` : 'Starting…'}</span>
              <span class="bar"><span style:width="{p ? (p.bytesDone / Math.max(1, p.bytesTotal)) * 100 : 0}%"></span></span>
            </span>
          </button>
        </div>
      {/if}

      {#if !groups.length && !sync}
        <p class="empty">Nothing downloading. Songs and albums you download from YouTube Music or a streaming addon, and library upgrades, show up here, then in your library.</p>
      {:else}
        <div class="list">
          {#each groups as g (g.key)}
            {@const c = counts(g.items)}
            {@const p = pct(g.items)}
            {@const isOpen = expanded.has(g.key)}
            <div class="group">
              <button class="ghead" onclick={() => toggle(g.key)}>
                <span class="gimg"><Cover url={g.thumbnail} radius={4} /></span>
                <span class="gtext">
                  <span class="gt">{g.title}</span>
                  <span class="gm">
                    {#if g.source}<span class="src">{g.source}</span>{/if}{g.artist} · {c.done} of {g.items.length}{#if c.failed} · <span class="fail">{c.failed} failed</span>{/if}
                  </span>
                  {#if c.busy}<span class="bar"><span style:width="{p}%"></span></span>{/if}
                </span>
                <span class="gst">
                  {#if c.failed && !c.busy}
                    <span role="button" tabindex="0" class="gretry" title="Retry the failed songs"
                          onclick={(e) => { e.stopPropagation(); retryIds(g.items.filter((d) => d.status === 'failed').map((d) => d.videoId)); }}
                          onkeydown={(e) => { if (e.key === 'Enter') { e.stopPropagation(); retryIds(g.items.filter((d) => d.status === 'failed').map((d) => d.videoId)); } }}>
                      <RotateCcw size={12} /> Retry
                    </span>
                  {:else if c.busy}{p}%{:else if c.failed}<AlertCircle size={15} color="var(--accent-badge-text)" />{:else}<Check size={15} />{/if}
                </span>
                <span class="chev" class:rot={isOpen}><ChevronRight size={15} /></span>
              </button>
              {#if isOpen}
                <div class="items">
                  {#each g.items as d (d.videoId)}
                    <div class="item" title={d.error ?? d.path ?? ''}>
                      <span class="it">{d.title}{#if d.detail}<span class="idet">{d.detail}</span>{/if}</span>
                      {#if d.status === 'downloading'}
                        <span class="mini"><span style:width="{d.progress}%"></span></span><span class="ist">{d.progress}%</span>
                      {:else if d.status === 'queued'}<span class="ist">Queued</span>
                      {:else if d.status === 'failed'}<span class="ist fail" title={d.error ?? ''}>{d.error?.split('\n')[0] ?? 'Failed'}</span>
                        <button class="iretry" title="Retry" onclick={() => retryIds([d.videoId])}><RotateCcw size={12} /> Retry</button>
                      {:else if d.status === 'skipped'}<span class="ist">{d.note ?? 'Had it'}</span>
                      {:else}
                        {#if d.path}<button class="icon" title="Show in folder" onclick={() => revealItemInDir(d.path!)}><FolderOpen size={13} /></button>{/if}
                        <span class="ist">{d.note ?? 'Added'}</span>
                      {/if}
                    </div>
                  {/each}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {/if}

      {#if failed || finished}
        <div class="actions">
          {#if finished}<button class="pill small" onclick={() => api.ytClearFinished()}><Eraser size={12} /> Clear finished</button>{/if}
        </div>
      {/if}
    </div>
  {/if}
</div>
{/if}

<style>
  .wrap { position: relative; }
  .btn { width: 38px; height: 38px; border-radius: 50%; background: var(--bg-input); display: inline-flex; align-items: center; justify-content: center; color: var(--text-secondary); position: relative; }
  .btn:hover, .btn.on { color: #fff; background: var(--bg-control-active); }
  .btn.busy { color: #fff; }
  .btn.error { color: #fff; background: #d92d3f; }
  .btn.error:hover { background: #ee3e51; }
  .badge.err { background: #fff; color: #d92d3f; }
  .gretry, .iretry { display: inline-flex; align-items: center; gap: 4px; font-size: 11px; font-weight: 700; padding: 3px 8px; border-radius: 999px; background: var(--bg-control-active); color: #fff; cursor: pointer; flex-shrink: 0; }
  .gretry:hover, .iretry:hover { background: var(--accent); }
  .ring { position: absolute; inset: 0; width: 38px; height: 38px; transform: rotate(-90deg); }
  .ring circle { fill: none; stroke-width: 2.5; }
  .ring .track { stroke: rgba(255, 255, 255, 0.12); }
  .ring .fill { stroke: var(--accent); stroke-linecap: round; transition: stroke-dashoffset 0.4s; }
  .badge { position: absolute; top: -4px; right: -6px; min-width: 18px; height: 18px; padding: 0 5px; border-radius: 999px; background: var(--accent); color: #fff; font-size: 10px; font-weight: 700; display: flex; align-items: center; justify-content: center; }
  .pop {
    position: absolute; top: 48px; right: 0; width: 400px; max-height: min(620px, calc(100vh - 200px)); display: flex; flex-direction: column;
    padding: 14px; border-radius: 14px; background: var(--bg-popover); backdrop-filter: var(--blur); -webkit-backdrop-filter: var(--blur);
    border: 1px solid var(--border-strong); box-shadow: 0 18px 48px rgba(0, 0, 0, 0.6);
  }
  .head { display: flex; align-items: baseline; justify-content: space-between; margin: 0 4px 10px; }
  h3 { margin: 0; font-size: 16px; font-weight: 800; }
  .sum { font-size: 12px; color: var(--text-tertiary); }
  .empty { color: var(--text-secondary); font-size: 13px; line-height: 1.5; margin: 6px 4px; }
  .list { overflow-y: auto; min-height: 0; display: flex; flex-direction: column; gap: 2px; }
  .ghead { display: flex; align-items: center; gap: 12px; width: 100%; padding: 8px; border-radius: 10px; text-align: left; }
  .ghead:hover { background: rgba(255, 255, 255, 0.05); }
  .gimg { width: 44px; flex-shrink: 0; }
  .gicon { width: 44px; height: 44px; border-radius: 6px; background: var(--bg-control-active); display: flex; align-items: center; justify-content: center; flex-shrink: 0; }
  .gtext { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .gt { font-size: 14px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .gm { font-size: 12px; color: var(--text-tertiary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .fail { color: var(--accent-badge-text); }
  .bar { display: block; height: 3px; border-radius: 3px; background: var(--track-inactive); overflow: hidden; margin-top: 3px; }
  .bar span, .mini span { display: block; height: 100%; background: var(--accent); transition: width 0.3s; }
  .gst { font-size: 12px; font-weight: 600; color: var(--text-secondary); display: inline-flex; }
  .chev { color: var(--text-tertiary); display: inline-flex; transition: transform 0.15s; }
  .chev.rot { transform: rotate(90deg); }
  .items { padding: 0 8px 8px 64px; display: flex; flex-direction: column; gap: 6px; }
  .item { display: flex; align-items: center; gap: 8px; font-size: 12px; min-width: 0; }
  .it { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; color: var(--text-secondary); }
  .mini { width: 60px; height: 3px; border-radius: 3px; background: var(--track-inactive); overflow: hidden; flex-shrink: 0; }
  .ist { color: var(--text-tertiary); flex-shrink: 0; max-width: 150px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .icon { color: var(--text-tertiary); display: inline-flex; }
  .icon:hover { color: #fff; }
  .actions { display: flex; gap: 8px; margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--border-subtle); }
  .src { font-size: 10px; font-weight: 600; color: var(--text-secondary); background: rgba(255,255,255,0.08); border-radius: 3px; padding: 0 4px; margin-right: 5px; }
  .idet { display: block; font-size: 11px; color: var(--text-tertiary, var(--text-secondary)); }
  .retryall { margin-left: auto; margin-right: 8px; }
</style>
