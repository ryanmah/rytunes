<script lang="ts">
  import { Play, Pause, Check, AudioLines, ArrowDownToLine, CircleCheck, LoaderCircle, CircleAlert } from 'lucide-svelte';
  import { api, fmtTime, type PodcastEpisode } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';
  import { podcastDl } from '../lib/podcastDl.svelte';

  let { ep, list, index, showPodcast = false, onchange }:
    { ep: PodcastEpisode; list: PodcastEpisode[]; index: number; showPodcast?: boolean; onchange?: () => void } = $props();

  const playing = $derived(app.current?.path === `podcast:${ep.id}`);
  // While it plays, the live position; otherwise the saved one.
  const pos = $derived(playing ? app.player.positionMs : ep.positionMs);
  const dur = $derived(playing && app.player.durationMs ? app.player.durationMs : ep.durationSec * 1000);
  const started = $derived(!ep.played && pos > 5000);
  const date = (s: number) => s ? new Date(s * 1000).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: new Date(s * 1000).getFullYear() === new Date().getFullYear() ? undefined : 'numeric' }) : '';
  const left = $derived(dur ? Math.max(0, dur - pos) : 0);

  function play() {
    if (playing) api.togglePause();
    else api.podcastPlay(list.map((e) => e.id), index);
  }
  const dl = $derived(podcastDl.status(ep));
  const dlTitle = $derived(dl === 'saved' ? `Downloaded${ep.downloadKind === 'auto' ? ' automatically' : ''} — click to remove` : dl === 'queued' ? 'Waiting to download' : dl === 'downloading' ? `Downloading ${podcastDl.percent(ep.id)}%` : dl === 'failed' ? `Download failed: ${podcastDl.live[ep.id]?.error ?? ''} — click to try again` : 'Download');
  async function toggleDownload() {
    if (dl === 'saved') { await podcastDl.remove([ep.id]); onchange?.(); }
    else if (dl === 'none' || dl === 'failed') await podcastDl.download([ep.id]);
  }
  async function mark(played: boolean) {
    await api.podcastMark(ep.id, played);
    onchange?.();
  }
</script>

<div class="row" class:played={ep.played && !playing} class:playing role="row" tabindex="-1" ondblclick={play}
     oncontextmenu={(e) => app.openMenu(e, [
       { label: playing && app.player.playing ? 'Pause' : started ? 'Resume' : 'Play', action: play },
       { label: ep.played ? 'Mark as unplayed' : 'Mark as played', action: () => mark(!ep.played) },
       dl === 'saved' ? { label: 'Remove download', action: toggleDownload } : { label: dl === 'none' || dl === 'failed' ? 'Download' : 'Downloading…', action: toggleDownload },
       ...(showPodcast ? [{ label: 'Go to podcast', action: () => app.navigate({ page: 'podcast', id: ep.podcastId }) }] : []),
     ])}>
  <button class="art" title={playing && app.player.playing ? 'Pause' : started ? 'Resume' : 'Play'} onclick={play}>
    <Cover url={ep.image} radius={6} />
    <span class="ov">
      {#if playing && app.player.loading}<span class="dots">…</span>
      {:else if playing && app.player.playing}<Pause size={16} fill="#fff" />{:else}<Play size={16} fill="#fff" />{/if}
    </span>
  </button>
  <div class="body">
    {#if showPodcast}<button class="pod" onclick={() => app.navigate({ page: 'podcast', id: ep.podcastId })}>{ep.podcastTitle}</button>{/if}
    <div class="title">{#if playing && app.player.playing}<AudioLines size={13} color="var(--accent)" /> {/if}{ep.title}</div>
    {#if ep.description}<div class="desc">{ep.description}</div>{/if}
    <div class="meta">
      <span>{date(ep.published)}</span>
      {#if ep.played}<span class="done"><Check size={12} /> Played</span>
      {:else if started && dur}<span class="bar"><span style:width="{Math.min(100, (pos / dur) * 100)}%"></span></span><span>{fmtTime(left)} left</span>
      {:else if dur}<span>{fmtTime(dur)}</span>{/if}
    </div>
  </div>
  <button class="dl" class:on={dl === 'saved'} class:busy={dl === 'queued' || dl === 'downloading'} class:bad={dl === 'failed'} title={dlTitle} aria-label={dlTitle} onclick={toggleDownload}>
    {#if dl === 'saved'}<CircleCheck size={16} />
    {:else if dl === 'downloading'}<span class="pct">{podcastDl.percent(ep.id)}%</span>
    {:else if dl === 'queued'}<LoaderCircle size={16} class="spin" />
    {:else if dl === 'failed'}<CircleAlert size={16} />
    {:else}<ArrowDownToLine size={16} />{/if}
  </button>
  <button class="mark" title={ep.played ? 'Mark as unplayed' : 'Mark as played'} onclick={() => mark(!ep.played)}><Check size={15} /></button>
</div>

<style>
  .row { display: flex; gap: 14px; padding: 12px 10px; border-bottom: 1px solid var(--border-table-row); border-radius: 8px; align-items: flex-start; }
  .row:hover { background: rgba(255, 255, 255, 0.04); }
  .row.playing { background: var(--bg-row-playing); }
  .row.playing .title { color: var(--accent); }
  .row.played .title, .row.played .desc { opacity: 0.55; }
  .art { width: 64px; flex-shrink: 0; position: relative; }
  .ov { position: absolute; inset: 0; display: none; align-items: center; justify-content: center; background: rgba(0, 0, 0, 0.5); border-radius: 6px; }
  .art:hover .ov, .playing .ov { display: flex; }
  .dots { font-weight: 800; letter-spacing: 2px; }
  .body { flex: 1; min-width: 0; }
  .pod { font-size: 11px; font-weight: 700; letter-spacing: 1px; text-transform: uppercase; color: var(--text-tertiary); margin-bottom: 3px; text-align: left; }
  .pod:hover { color: #fff; }
  .title { font-weight: 600; font-size: 14px; line-height: 1.3; display: flex; align-items: center; gap: 6px; }
  .desc { font-size: 12px; color: var(--text-secondary); margin-top: 4px; line-height: 1.4; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .meta { display: flex; align-items: center; gap: 10px; font-size: 12px; color: var(--text-tertiary); margin-top: 6px; }
  .done { display: inline-flex; align-items: center; gap: 4px; }
  .bar { width: 80px; height: 3px; background: var(--track-inactive); border-radius: 3px; overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); }
  .dl { color: var(--text-tertiary); opacity: 0; padding: 6px; align-self: center; min-width: 30px; display: flex; justify-content: center; }
  .row:hover .dl, .dl.on, .dl.busy, .dl.bad { opacity: 1; }
  .dl:hover { color: #fff; }
  .dl.on { color: var(--accent); }
  .dl.bad { color: #e5534b; }
  .pct { font-size: 11px; font-weight: 700; font-variant-numeric: tabular-nums; color: var(--accent); }
  .dl :global(.spin) { animation: spin 1.2s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .mark { color: var(--text-tertiary); opacity: 0; padding: 6px; align-self: center; }
  .row:hover .mark { opacity: 1; }
  .mark:hover { color: #fff; }
  .played .mark { color: var(--accent); opacity: 1; }
</style>
