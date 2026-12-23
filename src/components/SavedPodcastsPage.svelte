<script lang="ts">
  import { Compass, Settings2, Trash2, HardDrive } from 'lucide-svelte';
  import { ask } from '@tauri-apps/plugin-dialog';
  import { api, fmtBytes, type Podcast, type PodcastEpisode } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import { podcastDl } from '../lib/podcastDl.svelte';
  import Cover from './Cover.svelte';
  import EpisodeRow from './EpisodeRow.svelte';

  const cached = pre.peek<Awaited<ReturnType<typeof pageData.savedPodcasts>>>('savedPodcasts');
  let pods = $state<Podcast[]>(cached?.[0] ?? []);
  let eps = $state<PodcastEpisode[]>(cached?.[1].episodes ?? []);
  let bytes = $state(cached?.[1].bytes ?? 0);
  let tab = $state<'shows' | 'downloads'>((localStorage.getItem('savedPodcasts.tab') as 'shows' | 'downloads') ?? 'shows');
  $effect(() => { localStorage.setItem('savedPodcasts.tab', tab); });

  $effect(() => { app.resetTint(); });
  async function load() {
    const [p, d] = await pageData.savedPodcasts();
    pods = p;
    eps = d.episodes;
    bytes = d.bytes;
  }
  $effect(() => { app.version; podcastDl.version; load(); });

  const downloading = $derived(Object.keys(podcastDl.live).length);
  const played = $derived(eps.filter((e) => e.played));
  const unplayed = $derived(eps.filter((e) => !e.played));

  async function removePlayed() {
    if (!(await ask(`Remove ${played.length} played download${played.length === 1 ? '' : 's'} from this computer? They can still be streamed.`, { title: 'Remove played downloads', kind: 'warning', okLabel: 'Remove' }))) return;
    await podcastDl.remove(played.map((e) => e.id));
  }
</script>

<div class="page">
  <div class="head">
    <div>
      <div class="overline">My collection</div>
      <h1>Saved podcasts</h1>
      <div class="stats">
        {pods.length} show{pods.length === 1 ? '' : 's'} · {eps.length} downloaded episode{eps.length === 1 ? '' : 's'}
        <span class="disk"><HardDrive size={13} /> {fmtBytes(bytes)}</span>
        {#if downloading}<span class="busy">· {downloading} downloading</span>{/if}
      </div>
    </div>
    <div class="actions">
      <button class="pill" onclick={() => app.navigate({ page: 'podcasts' })}><Compass size={14} /> Find podcasts</button>
      <button class="pill" onclick={() => app.navigate({ page: 'settings', section: 'podcasts' })}><Settings2 size={14} /> Download settings</button>
    </div>
  </div>

  <div class="tabs">
    <button class="pill" class:selected={tab === 'shows'} onclick={() => (tab = 'shows')}>Shows</button>
    <button class="pill" class:selected={tab === 'downloads'} onclick={() => (tab = 'downloads')}>Downloaded</button>
  </div>

  {#if tab === 'shows'}
    {#if !pods.length}
      <div class="empty">
        <h2>No saved podcasts yet</h2>
        <p>Subscribe to shows in Podcasts and they’ll be kept here, with their downloads.</p>
      </div>
    {:else}
      <div class="grid">
        {#each pods as p (p.id)}
          <button class="pod" onclick={() => app.navigate({ page: 'podcast', id: p.id })}>
            <div class="pimg">
              <Cover url={p.image} radius={10} />
              {#if p.unplayed}<span class="badge-n">{p.unplayed > 99 ? '99+' : p.unplayed}</span>{/if}
            </div>
            <div class="t">{p.title}</div>
            <div class="m">{p.downloaded ? `${p.downloaded} downloaded` : p.author}{(p.settings.autoDownload ?? null) === true ? ' · auto' : ''}</div>
          </button>
        {/each}
      </div>
    {/if}
  {:else}
    {#if !eps.length}
      <div class="empty">
        <h2>Nothing downloaded</h2>
        <p>Download episodes with the arrow on any episode, or turn on <b>Download new episodes</b> in settings (or for one show, from its page). Downloads play offline and go to your devices when you sync.</p>
      </div>
    {:else}
      {#if unplayed.length}
        <h2>Unplayed</h2>
        {#each unplayed as e, i (e.id)}<EpisodeRow ep={e} list={unplayed} index={i} showPodcast onchange={load} />{/each}
      {/if}
      {#if played.length}
        <h2>Played <button class="clear" onclick={removePlayed}><Trash2 size={13} /> Remove all</button></h2>
        {#each played as e, i (e.id)}<EpisodeRow ep={e} list={played} index={i} showPodcast onchange={load} />{/each}
      {/if}
    {/if}
  {/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .head { display: flex; align-items: flex-end; justify-content: space-between; gap: 20px; flex-wrap: wrap; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 8px 0 6px; }
  .stats { color: var(--text-secondary); font-size: 13px; display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .disk { display: inline-flex; align-items: center; gap: 4px; color: var(--text-tertiary); }
  .busy { color: var(--accent); }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; }
  .tabs { display: flex; gap: 8px; margin: 22px 0 18px; }
  h2 { font-size: 22px; font-weight: 800; margin: 26px 0 8px; display: flex; align-items: center; gap: 12px; }
  .clear { font-size: 12px; font-weight: 600; color: var(--text-tertiary); display: inline-flex; align-items: center; gap: 4px; }
  .clear:hover { color: #fff; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 22px 18px; }
  .pod { text-align: left; min-width: 0; display: flex; flex-direction: column; }
  .pimg { position: relative; }
  .badge-n { position: absolute; top: 8px; right: 8px; min-width: 22px; height: 22px; padding: 0 6px; border-radius: 999px; background: var(--accent); color: #fff; font-size: 11px; font-weight: 700; display: flex; align-items: center; justify-content: center; }
  .t { font-size: 14px; font-weight: 600; margin-top: 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .empty { margin-top: 24px; max-width: 620px; }
  .empty p { color: var(--text-secondary); line-height: 1.55; }
</style>
