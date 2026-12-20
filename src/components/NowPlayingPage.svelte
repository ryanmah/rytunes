<script lang="ts">
  import { link } from '../lib/links';
  import { FolderOpen } from 'lucide-svelte';
  import { revealItemInDir } from '@tauri-apps/plugin-opener';
  import { api, fmtBytes, quality, ytWatchUrl, type Lyrics, type Track, type TrackDetails } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';
  import TrackTable from './TrackTable.svelte';

  let { tab = 'lyrics' }: { tab?: 'lyrics' | 'next' | 'album' } = $props();
  const t = $derived(app.current);
  let lyrics = $state<Lyrics | null>(null);
  let details = $state<TrackDetails | null>(null);
  let albumTracks = $state<Track[]>([]);
  let lyricBox = $state<HTMLDivElement>();

  // The player sends a fresh state object several times a second; key the
  // loads on ids (primitives only change when the track does) so the details
  // don't reload and flicker on every position update.
  const trackId = $derived(app.current?.id ?? null);
  const albumId = $derived(app.current?.albumId ?? null);
  $effect(() => { app.tintFromAlbum(albumId && !albumId.includes(':') ? albumId : null); });
  $effect(() => {
    const id = trackId;
    lyrics = null; details = null;
    if (id == null || id < 0) return; // YouTube and radio aren't library files
    api.lyrics(id).then((l) => { if (trackId === id) lyrics = l; }).catch(() => {});
    api.trackDetails(id).then((d) => { if (trackId === id) details = d; }).catch(() => {});
  });
  $effect(() => {
    const a = albumId;
    app.version;
    if (!a || a.includes(':')) { albumTracks = []; return; }
    api.album(a).then((d) => { if (albumId === a) albumTracks = d.tracks; }).catch(() => {});
  });

  // Index of the line being sung (synced lyrics only).
  const currentLine = $derived.by(() => {
    if (!lyrics?.synced) return -1;
    const pos = app.player.positionMs + 150;
    let k = -1;
    for (let i = 0; i < lyrics.lines.length; i++) {
      if ((lyrics.lines[i].timeMs ?? 0) <= pos) k = i; else break;
    }
    return k;
  });
  $effect(() => {
    const k = currentLine;
    if (k < 0 || !lyricBox) return;
    const el = lyricBox.querySelectorAll<HTMLElement>('.line')[k];
    el?.scrollIntoView({ block: 'center', behavior: 'smooth' });
  });

  const tabs: [typeof tab, string][] = [['lyrics', 'Lyrics'], ['next', 'Up next'], ['album', 'Album']];
  const setTab = (k: typeof tab) => app.replace({ page: 'nowPlaying', tab: k });
  const upNext = $derived(app.player.queue);
</script>

{#if !t}
  <div class="page empty">
    <div class="overline">Now playing</div>
    <h1>Nothing playing</h1>
    <p>Play an album or a track and it shows up here, with its lyrics and what's up next.</p>
    <button class="pill" onclick={() => app.navigate({ page: 'albums' })}>Go to Albums</button>
  </div>
{:else}
  <div class="page">
    <div class="left">
      <div class="art"><Cover albumId={t.albumId} url={t.artUrl} /></div>
      <h1>{t.title}</h1>
      <div class="sub">
        {#if t.id < 0}
          {#if t.artistLink}<button onclick={() => app.navigate(app.linkRoute(t.artistLink!))}>{t.artist}</button>{:else}<span>{t.artist}</span>{/if}
          {#if t.album}<span class="dot">·</span>
            {#if t.albumId.startsWith('yt:')}<button class="album" onclick={() => app.navigate({ page: 'ytAlbum', id: t.albumId.slice(3) })}>{t.album}</button>
            {:else if t.albumId.startsWith('pod:')}<button class="album" onclick={() => app.navigate({ page: 'podcast', id: Number(t.albumId.slice(4)) })}>{t.album}</button>
            {:else}<button class="album" onclick={() => app.navigate(app.sourceRoute(t))}>{t.album}</button>{/if}{/if}
        {:else}
          <button onclick={() => app.navigate({ page: 'artist', name: t.albumArtist })}>{t.artist}</button>
          <span class="dot">·</span>
          <button class="album" onclick={() => app.navigate({ page: 'album', id: t.albumId })}>{t.album}</button>
        {/if}
      </div>
      <dl>
        <dt>Format</dt><dd>{quality(t)}{details?.channels ? ` · ${details.channels === 1 ? 'mono' : details.channels === 2 ? 'stereo' : `${details.channels} ch`}` : ''}</dd>
        {#if details?.bitDepth}<dt>Bit depth</dt><dd>{details.bitDepth} bit</dd>{/if}
        {#if t.bitrate}<dt>Bitrate</dt><dd>{t.bitrate} kbps</dd>{/if}
        {#if t.trackNo}<dt>Track</dt><dd>{t.trackNo}{albumTracks.length ? ` of ${albumTracks.length}` : ''}</dd>{/if}
        {#if t.id > 0}<dt>Plays</dt><dd>{t.playCount}</dd>{/if}
        {#if details}<dt>Size</dt><dd>{fmtBytes(details.fileSize)}</dd>{/if}
        {#if t.youtubeId}<dt>Source</dt><dd><button class="link" use:link={ytWatchUrl(t.youtubeId!)}>music.youtube.com</button></dd>{/if}
        {#if t.id > 0}
        <dt>File</dt>
        <dd class="file">
          <span title={t.path}>{'\u200E' + t.path + '\u200E'}</span>
          <button class="icon-btn" title="Show in folder" onclick={() => revealItemInDir(t.path)}><FolderOpen size={14} /></button>
        </dd>
        {/if}
      </dl>
    </div>

    <div class="right">
      <div class="tabs">
        {#each tabs as [k, label]}
          <button class="pill" class:selected={tab === k} onclick={() => setTab(k)}>{label}</button>
        {/each}
      </div>

      {#if tab === 'lyrics'}
        {#if lyrics}
          <div class="lyrics" class:synced={lyrics.synced} bind:this={lyricBox}>
            {#each lyrics.lines as l, i}
              <button class="line" class:current={i === currentLine} class:past={lyrics.synced && i < currentLine}
                      disabled={!lyrics.synced} onclick={() => l.timeMs != null && api.seek(l.timeMs)}>{l.text || '♪'}</button>
            {/each}
          </div>
          <div class="source">Lyrics from {lyrics.source === 'lrc file' ? 'the .lrc file next to the track' : "the file's tags"}{lyrics.synced ? ' · click a line to jump there' : ''}</div>
        {:else if t.format === 'Podcast'}
          <p class="none">Podcasts don't have lyrics. Your place in this episode is saved as you listen.</p>
        {:else if t.format === 'Radio' || t.format === 'Episode'}
          <p class="none">Radio has no lyrics. The show's page has its episodes and links.</p>
        {:else if t.id < 0}
          <p class="none">Lyrics show up once the track is downloaded to your library and has an .lrc file or lyrics in its tags.</p>
        {:else}
          <p class="none">No lyrics for this track. ryTunes reads <b>.lrc</b> files saved next to your music and lyrics stored in the file's tags.</p>
        {/if}
      {:else if tab === 'next'}
        <TrackTable tracks={upNext} thumbs numbering="position" playingIndex={app.player.index} columns={['index', 'title', 'artist', 'time']}
                    onplay={(_, i) => api.playIndex(i)} reorder={(f, to) => api.moveInQueue(f, to)}
                    extraMenu={(_, idx) => [{ label: 'Remove from queue', action: () => idx.reverse().forEach((i) => api.removeFromQueue(i)) }]}
                    ondelete={(idx) => idx.reverse().forEach((i) => api.removeFromQueue(i))} />
      {:else}
        <TrackTable tracks={albumTracks} columns={['index', 'title', 'heart', 'time']} onplay={(_, i) => api.playAlbum(t.albumId, i)} />
      {/if}
    </div>
  </div>
{/if}

<style>
  .page { padding: 4px var(--pad-x) 48px; display: grid; grid-template-columns: 380px minmax(0, 1fr); gap: 48px; }
  .page.empty { display: block; }
  .empty h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 8px 0 14px; }
  .empty p { color: var(--text-secondary); max-width: 520px; line-height: 1.55; margin: 0 0 20px; }
  .art { width: 100%; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55); border-radius: 4px; }
  h1 { font-size: 32px; font-weight: 800; letter-spacing: -0.6px; margin: 22px 0 6px; line-height: 1.1; }
  .sub { font-size: 14px; display: flex; gap: 6px; flex-wrap: wrap; }
  .sub button { font-weight: 600; }
  .sub button.album { font-weight: 400; color: var(--text-secondary); }
  .sub button:hover { text-decoration: underline; }
  .dot { color: var(--text-tertiary); }
  dl { display: grid; grid-template-columns: 96px minmax(0, 1fr); gap: 8px 12px; font-size: 12px; margin: 24px 0 0; }
  dt { color: var(--text-tertiary); }
  dd { margin: 0; color: #e8e8ec; }
  .file { display: flex; align-items: center; gap: 4px; min-width: 0; }
  .file span { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; direction: rtl; text-align: left; }
  .file .icon-btn { width: 24px; height: 24px; flex-shrink: 0; }
  .tabs { display: flex; gap: 8px; margin-bottom: 28px; }
  .lyrics { display: flex; flex-direction: column; align-items: flex-start; max-height: calc(100vh - 330px); overflow-y: auto; padding: 0 0 30vh; mask-image: linear-gradient(transparent, #000 8%, #000 80%, transparent); padding-top: 24px; }
  .line {
    font-size: 30px; font-weight: 700; letter-spacing: -0.4px; line-height: 1.35; text-align: left; color: #5e5e66;
    padding: 4px 0; transition: color 0.25s;
  }
  .lyrics:not(.synced) .line { color: #cfcfd4; cursor: default; opacity: 1; }
  .line:disabled { opacity: 1; }
  .synced .line:hover { color: #9a9aa2; }
  .line.past { color: #77777f; }
  .line.current { color: #fff; }
  .source { font-size: 11px; color: var(--text-tertiary); margin-top: 16px; }
  .link { color: #fff; text-decoration: underline; font-size: 12px; }
  .none { color: var(--text-secondary); line-height: 1.55; max-width: 520px; }
</style>
