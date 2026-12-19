<script lang="ts">
  import { SkipBack, SkipForward, Play, Pause, Maximize2, X, Heart } from 'lucide-svelte';
  import { api, events, fmtTime, type PlayerState, type Palette } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';

  // The MiniPlayer runs in its own small window: it only follows the player.
  let p = $state<PlayerState>({ queue: [], index: null, playing: false, positionMs: 0, durationMs: 0, volume: 1, shuffle: false, repeat: 'off', error: null, loading: false });
  let tint = $state<Palette | null>(null);
  $effect(() => {
    api.playerState().then((s) => (p = s)).catch(() => {});
    const un = events.playerState((s) => (p = s));
    return () => { un.then((f) => f()); };
  });
  const t = $derived(p.index != null ? p.queue[p.index] ?? null : null);
  const live = $derived(!!t?.path.startsWith('stream:'));
  // Colours from the cover, as in the main window.
  $effect(() => {
    const id = t?.albumId;
    if (!id || id.includes(':')) { tint = null; return; }
    api.albumPalette(id).then((x) => (tint = x)).catch(() => (tint = null));
  });

  function seek(e: MouseEvent) {
    if (!t || live || !p.durationMs) return;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    api.seek(((e.clientX - r.left) / r.width) * p.durationMs);
  }
  const expand = () => api.miniPlayer(false);
  const pct = $derived(p.durationMs ? Math.min(100, (p.positionMs / p.durationMs) * 100) : 0);
  const fav = $derived(!!t && t.id > 0 && app.isFav(t));
</script>

<svelte:window onkeydown={(e) => { if (e.key === ' ' && t) { e.preventDefault(); api.togglePause(); } if (e.key === 'Escape') expand(); }} />

<div class="mini" style:--c1={tint?.primary ?? '#3a2418'} style:--c2={tint?.secondary ?? '#1a1012'} data-tauri-drag-region>
  <div class="art" data-tauri-drag-region>
    {#if t}<Cover albumId={t.albumId} url={t.artUrl} radius={6} />{:else}<div class="empty"></div>{/if}
  </div>
  <div class="body" data-tauri-drag-region>
    <div class="top" data-tauri-drag-region>
      <div class="text" data-tauri-drag-region>
        <div class="title" data-tauri-drag-region>{t?.title ?? 'Nothing playing'}</div>
        <div class="artist" data-tauri-drag-region>{#if p.loading}Loading…{:else if p.error}<span class="err" title={p.error}>{p.error.split('\n')[0]}</span>{:else}{t?.artist ?? 'ryTunes'}{/if}</div>
      </div>
      <div class="win">
        <button title="Back to ryTunes (Esc)" onclick={expand}><Maximize2 size={13} /></button>
        <button title="Close MiniPlayer" onclick={expand}><X size={14} /></button>
      </div>
    </div>
    <div class="controls">
      {#if t && t.id > 0}
        <button class="side" title={fav ? 'Remove from favourites' : 'Add to favourites'} onclick={() => app.setFav([t], !fav)}><Heart size={15} fill={fav ? 'currentColor' : 'none'} /></button>
      {:else}<span class="side"></span>{/if}
      <button class="ctl" title="Previous" disabled={!t} onclick={() => api.previous()}><SkipBack size={17} fill="currentColor" /></button>
      <button class="play" title={p.playing ? 'Pause' : 'Play'} disabled={!t} onclick={() => api.togglePause()}>
        {#if p.playing}<Pause size={17} fill="#000" />{:else}<Play size={17} fill="#000" style="margin-left:2px" />{/if}
      </button>
      <button class="ctl" title="Next" disabled={!t} onclick={() => api.next()}><SkipForward size={17} fill="currentColor" /></button>
      <span class="side time tabular">{live ? 'LIVE' : t ? `${fmtTime(p.positionMs)}` : ''}</span>
    </div>
    <button class="bar" class:live title={live ? 'Live' : 'Seek'} onclick={seek} aria-label="Seek"><span style:width="{live ? 100 : pct}%"></span></button>
  </div>
</div>

<style>
  .mini {
    position: fixed; inset: 0; display: flex; gap: 14px; padding: 14px; user-select: none; overflow: hidden;
    background: linear-gradient(120deg, color-mix(in srgb, var(--c1) 55%, #000), color-mix(in srgb, var(--c2) 70%, #000));
    border: 1px solid rgba(255, 255, 255, 0.08); border-radius: 0;
  }
  .art { height: 100%; max-height: 172px; aspect-ratio: 1; align-self: center; flex-shrink: 0; border-radius: 6px; overflow: hidden; box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45); }
  .empty { width: 100%; height: 100%; background: rgba(255, 255, 255, 0.06); }
  .body { flex: 1; min-width: 0; display: flex; flex-direction: column; justify-content: space-between; max-height: 172px; align-self: center; height: 100%; }
  .top { display: flex; gap: 8px; align-items: flex-start; }
  .text { flex: 1; min-width: 0; }
  .title { font-weight: 700; font-size: 14px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .artist { font-size: 12px; color: rgba(255, 255, 255, 0.7); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-top: 2px; }
  .err { color: var(--accent-badge-text, #ff8a8a); }
  .win { display: flex; gap: 2px; margin: -4px -4px 0 0; }
  .win button { width: 24px; height: 24px; border-radius: 6px; display: flex; align-items: center; justify-content: center; color: rgba(255, 255, 255, 0.65); }
  .win button:hover { background: rgba(255, 255, 255, 0.12); color: #fff; }
  .controls { display: flex; align-items: center; justify-content: space-between; }
  .side { width: 44px; display: flex; color: rgba(255, 255, 255, 0.7); font-size: 11px; }
  .side.time { justify-content: flex-end; }
  button.side:hover { color: #fff; }
  .ctl { color: #fff; opacity: 0.9; display: flex; padding: 4px; }
  .ctl:hover { opacity: 1; }
  .play { width: 36px; height: 36px; border-radius: 50%; background: #fff; display: flex; align-items: center; justify-content: center; }
  .play:hover { transform: scale(1.05); }
  button:disabled { opacity: 0.35; }
  .bar { height: 4px; width: 100%; border-radius: 4px; background: rgba(255, 255, 255, 0.18); overflow: hidden; cursor: pointer; padding: 0; }
  .bar span { display: block; height: 100%; background: #fff; transition: width 0.25s linear; }
  .bar.live { cursor: default; }
  .bar.live span { background: var(--accent); }
  .bar:hover { height: 6px; }
</style>
