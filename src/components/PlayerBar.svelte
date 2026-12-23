<script lang="ts">
  import { Shuffle, SkipBack, SkipForward, Play, Pause, Repeat, Repeat1, ListMusic, Volume2, Volume1, VolumeX, Heart, PictureInPicture2 } from 'lucide-svelte';
  import { api, fmtTime, quality, type Repeat as RepeatMode } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';
  import Slider from './Slider.svelte';

  const t = $derived(app.current);
  const p = $derived(app.player);
  // mVP open: the bar shows and controls the video.
  const m = $derived(app.mvp);
  let seekPreview = $state<number | null>(null);
  let lastVolume = 0.8;
  const nextRepeat: Record<RepeatMode, RepeatMode> = { off: 'all', all: 'one', one: 'off' };

  function toggleMute() {
    if (p.volume > 0) { lastVolume = p.volume; api.setVolume(0); }
    else api.setVolume(lastVolume || 0.8);
  }
</script>

<footer>
  <div class="left">
    {#if m}
      <button class="thumb mvp-thumb" onclick={() => app.navigate({ page: 'mvp' })} title="mVP">
        {#if m.thumbnail}<img src={m.thumbnail} alt="" />{:else}<span>mVP</span>{/if}
      </button>
      <div class="text">
        <button class="title" onclick={() => app.navigate({ page: 'mvp' })}>{m.title}</button>
        <span class="artist plain">{m.artist}</span>
        <span class="badge">mVP · Music video</span>
      </div>
    {:else if t}
      <button class="thumb" onclick={() => app.navigate({ page: 'nowPlaying' })} title="Now playing">
        <Cover albumId={t.albumId} url={t.artUrl} radius={3} />
      </button>
      <div class="text">
        <button class="title" onclick={() => app.navigate({ page: 'nowPlaying' })} title="Now playing">{t.title}</button>
        <button class="artist" onclick={() => t.artistLink ? app.navigate(app.linkRoute(t.artistLink)) : t.format === 'Podcast' ? app.navigate({ page: 'podcast', id: Number(t.albumId.slice(4)) }) : t.format === 'Radio' || t.format === 'Episode' ? app.navigate(app.sourceRoute(t)) : t.id < 0 ? app.navigate({ page: 'yt', q: t.artist, tab: 'artists' }) : app.navigate({ page: 'artist', name: t.albumArtist })}>{t.artist}</button>
        <span class="badge">{quality(t)}</span>
      </div>
      {@const fav = app.isFav(t)}
      {#if t.id > 0}
      <button class="heart" title={fav ? 'Remove from favourites' : 'Add to favourites'} onclick={() => app.setFav([t], !fav)}>
        <Heart size={16} color="var(--accent)" fill={fav ? 'var(--accent)' : 'none'} />
      </button>
      {/if}
    {/if}
  </div>

  <div class="center">
    <div class="transport">
      {#if m}
      <button class="icon-btn" disabled title="Shuffle"><Shuffle size={18} /></button>
      <button class="icon-btn" title="Start this video again" onclick={() => m.previous()}><SkipBack size={18} fill="currentColor" /></button>
      <button class="playbtn" title={m.playing ? 'Pause' : 'Play'} onclick={() => m.toggle()}>
        {#if m.playing}<Pause size={18} fill="#000" />{:else}<Play size={18} fill="#000" style="margin-left:2px" />{/if}
      </button>
      <button class="icon-btn" title="Next video" onclick={() => m.next()}><SkipForward size={18} fill="currentColor" /></button>
      <button class="icon-btn" disabled title="Repeat"><Repeat size={18} /></button>
      {:else}
      <button class="icon-btn" class:on={p.shuffle} title="Shuffle" onclick={() => api.setShuffle(!p.shuffle)}><Shuffle size={18} /></button>
      <button class="icon-btn" title="Previous" disabled={!t} onclick={() => api.previous()}><SkipBack size={18} fill="currentColor" /></button>
      <button class="playbtn" title={p.playing ? 'Pause' : 'Play'} disabled={!t} onclick={() => api.togglePause()}>
        {#if p.playing}<Pause size={18} fill="#000" />{:else}<Play size={18} fill="#000" style="margin-left:2px" />{/if}
      </button>
      <button class="icon-btn" title="Next" disabled={!t} onclick={() => api.next()}><SkipForward size={18} fill="currentColor" /></button>
      <button class="icon-btn" class:on={p.repeat !== 'off'} title="Repeat: {p.repeat}" onclick={() => api.setRepeat(nextRepeat[p.repeat])}>
        {#if p.repeat === 'one'}<Repeat1 size={18} />{:else}<Repeat size={18} />{/if}
      </button>
      {/if}
    </div>
    {#if m}
    <div class="seek">
      <span class="time tabular">{fmtTime(seekPreview ?? m.positionMs)}</span>
      <Slider value={m.positionMs} max={m.durationMs} label="Seek"
              ondrag={(v) => (seekPreview = v)} onchange={(v) => { seekPreview = null; m.seek(v); }} />
      <span class="time tabular">{fmtTime(m.durationMs)}</span>
    </div>
    {:else}
    <div class="seek">
      <span class="time tabular">{fmtTime(seekPreview ?? p.positionMs)}</span>
      <Slider value={p.positionMs} max={t ? p.durationMs : 0} label="Seek"
              ondrag={(v) => (seekPreview = v)} onchange={(v) => api.seek(v)} />
      {#if t?.path.startsWith('stream:')}<span class="time live">LIVE</span>
      {:else}<span class="time tabular">{fmtTime(t ? p.durationMs : 0)}</span>{/if}
    </div>
    {/if}
    {#if p.loading && !m}<div class="status">
      {#if t?.path.startsWith('stream:')}Tuning in to {t.artist}…
      {:else if t?.path.startsWith('podcast:')}Loading the episode…
      {:else if t?.path.startsWith('ytdl:')}Getting the episode from NTS's archive…{app.loadingPercent != null ? ` ${app.loadingPercent}%` : ''}
      {:else}Getting “{t?.title}” from YouTube Music…{/if}
    </div>
    {:else if p.error}<div class="error" title={p.error}>{p.error.split('\n')[0]}</div>{/if}
  </div>

  <div class="right">
    <button class="icon-btn" class:on={app.queueOpen} title="Play queue" onclick={() => (app.queueOpen = !app.queueOpen)}><ListMusic size={18} /></button>
    <button class="icon-btn" title="MiniPlayer" onclick={() => api.miniPlayer(true).catch((e) => app.notify(String(e)))}><PictureInPicture2 size={18} /></button>
    <button class="icon-btn" title={p.volume > 0 ? 'Mute' : 'Unmute'} onclick={toggleMute}>
      {#if p.volume === 0}<VolumeX size={18} />{:else if p.volume < 0.5}<Volume1 size={18} />{:else}<Volume2 size={18} />{/if}
    </button>
    <div class="volume"><Slider value={p.volume} max={1} live handle={10} label="Volume" onchange={(v) => api.setVolume(v)} /></div>
  </div>
</footer>

<style>
  footer {
    height: 108px; background: var(--bg-panel); border-top: 1px solid var(--border-subtle); flex-shrink: 0;
    display: grid; grid-template-columns: 1fr 1.4fr 1fr; align-items: center; padding: 0 20px 20px; gap: 20px;
  }
  .left { display: flex; align-items: center; gap: 14px; min-width: 0; }
  .thumb { width: 56px; flex-shrink: 0; }
  .mvp-thumb { height: 56px; border-radius: 3px; overflow: hidden; background: #ff3b4e; display: grid; place-items: center; }
  .mvp-thumb img { width: 100%; height: 100%; object-fit: cover; }
  .mvp-thumb span { font: 900 17px Inter, sans-serif; letter-spacing: -0.06em; color: #fff; }
  .artist.plain { cursor: default; }
  .text { min-width: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 2px; }
  .title { font-size: 14px; font-weight: 600; max-width: 100%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; text-align: left; }
  .title:hover { text-decoration: underline; }
  .artist { text-align: left; font-size: 13px; color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 100%; }
  .badge { margin-top: 3px; }
  .heart { flex-shrink: 0; margin-left: 4px; display: inline-flex; }
  .artist:hover { text-decoration: underline; color: #fff; }

  .center { display: flex; flex-direction: column; align-items: center; gap: 4px; min-width: 0; position: relative; }
  .transport { display: flex; align-items: center; gap: 18px; }
  .transport .icon-btn:disabled { opacity: 0.35; }
  .playbtn {
    width: 44px; height: 44px; border-radius: 50%; background: #fff; color: #000;
    display: flex; align-items: center; justify-content: center;
  }
  .playbtn:hover:not(:disabled) { transform: scale(1.04); }
  .seek { display: flex; align-items: center; gap: 12px; width: 100%; max-width: 620px; }
  .time.live { color: var(--accent-badge-text); font-weight: 700; letter-spacing: 1px; }
  .time { font-size: 11px; color: var(--text-secondary); width: 40px; text-align: center; }
  .status { position: absolute; bottom: -14px; font-size: 11px; color: var(--text-secondary); white-space: nowrap; }
  .error {
    position: absolute; bottom: -14px; font-size: 11px; color: var(--accent-badge-text); max-width: 100%;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }

  .right { display: flex; align-items: center; justify-content: flex-end; gap: 6px; }
  .volume { width: 96px; display: flex; margin-left: 4px; }
</style>
