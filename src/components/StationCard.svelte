<script lang="ts">
  import { Play, Pause, Star, Radio as RadioIcon, AudioLines } from 'lucide-svelte';
  import { api, type Station } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { radio, stationLine } from '../lib/radio.svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';

  let { station: s }: { station: Station } = $props();
  let imgFailed = $state(false);
  const playing = $derived(radio.playing(s));
  const preset = $derived(radio.isPreset(s));

  function click() {
    if (playing) api.togglePause();
    else radio.play(s);
  }
</script>

<div class="st" class:playing role="button" tabindex="0" onclick={click} onkeydown={(e) => e.key === 'Enter' && click()}
     oncontextmenu={(e) => app.openMenu(e, [
       { label: playing && app.player.playing ? 'Pause' : 'Play', action: click },
       { label: preset ? 'Remove from presets' : 'Save as preset', action: () => radio.toggle(s) },
       ...(s.homepage ? [{ label: 'Open station website', action: () => openUrl(s.homepage) }] : []),
     ])}>
  <div class="logo">
    {#if s.favicon && !imgFailed}<img src={s.favicon} alt="" referrerpolicy="no-referrer" loading="lazy" onerror={() => (imgFailed = true)} />
    {:else}<span class="initial">{s.name.replace(/[^\p{L}\p{N}]/gu, '').slice(0, 2) || '♪'}</span>{/if}
    <span class="ov">{#if playing && app.player.loading}…{:else if playing && app.player.playing}<Pause size={16} fill="#fff" />{:else}<Play size={16} fill="#fff" />{/if}</span>
  </div>
  <div class="text">
    <div class="name">{#if playing && app.player.playing}<AudioLines size={13} color="var(--accent)" />{/if}{s.name}</div>
    <div class="line">{stationLine(s) || ' '}</div>
    <div class="fmt">{s.codec}{s.bitrate ? ` ${s.bitrate}k` : ''}</div>
  </div>
  <button class="star" class:on={preset} title={preset ? 'Remove from presets' : 'Save as preset'} onclick={(e) => { e.stopPropagation(); radio.toggle(s); }}>
    <Star size={16} fill={preset ? 'currentColor' : 'none'} />
  </button>
</div>

<style>
  .st { display: flex; align-items: center; gap: 12px; padding: 8px 8px 8px 8px; border-radius: 10px; background: var(--bg-card); min-width: 0; cursor: pointer; border: 1px solid transparent; }
  .st:hover { background: var(--bg-control); }
  .st.playing { border-color: rgba(255, 255, 255, 0.25); }
  .logo { width: 56px; height: 56px; border-radius: 8px; background: #fff; flex-shrink: 0; position: relative; overflow: hidden; display: flex; align-items: center; justify-content: center; }
  .logo img { width: 100%; height: 100%; object-fit: contain; }
  .initial { font-weight: 800; font-size: 18px; color: #222; text-transform: uppercase; }
  .ov { position: absolute; inset: 0; display: none; align-items: center; justify-content: center; background: rgba(0, 0, 0, 0.55); font-weight: 800; }
  .st:hover .ov, .playing .ov { display: flex; }
  .text { flex: 1; min-width: 0; }
  .name { font-size: 14px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; display: flex; align-items: center; gap: 5px; }
  .playing .name { color: var(--accent); }
  .line, .fmt { font-size: 12px; color: var(--text-tertiary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-top: 2px; }
  .fmt { font-size: 11px; opacity: 0.8; }
  .star { color: var(--text-tertiary); padding: 6px; opacity: 0; display: inline-flex; }
  .st:hover .star, .star.on { opacity: 1; }
  .star.on { color: #f5c542; }
  .star:hover { color: #fff; }
</style>
