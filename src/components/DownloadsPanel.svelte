<script lang="ts">
  import { RotateCcw, Eraser, FolderOpen } from 'lucide-svelte';
  import { revealItemInDir } from '@tauri-apps/plugin-opener';
  import { api, type YtSettings } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';

  let settings = $state<YtSettings | null>(null);
  $effect(() => { app.route; api.ytSettings().then((s) => (settings = s)); });

  // Newest first, with failed ones on top.
  const items = $derived(app.downloads.slice().reverse().sort((a, b) => Number(b.status === 'failed') - Number(a.status === 'failed')));
  const active = $derived(app.downloads.filter((d) => d.status === 'downloading').length);
  const queued = $derived(app.downloads.filter((d) => d.status === 'queued').length);
  const failed = $derived(app.downloads.filter((d) => d.status === 'failed').length);
  const finished = $derived(app.downloads.filter((d) => d.status !== 'queued' && d.status !== 'downloading').length);
  const formatLabel: Record<string, string> = { m4a: 'M4A · original', opus: 'Opus', mp3: 'MP3 · VBR' };

  async function retry() {
    try { const n = await api.ytRetryFailed(); app.notify(`Retrying ${n} ${n === 1 ? 'song' : 'songs'}`); }
    catch (e) { app.notify(String(e).split('\n')[0]); }
  }
</script>

<aside>
  <div class="head">
    <h3>Downloads</h3>
    <span class="summary">{active} active · {queued} queued</span>
  </div>
  {#if items.length === 0}
    <p class="empty">Songs and albums you download from YouTube Music or a streaming addon, and library upgrades, show here. They land in your music folder and your library right away.</p>
  {:else}
    <div class="list">
      {#each items as d (d.videoId)}
        <div class="item" title={d.error ?? d.path ?? ''}>
          <div class="thumb"><Cover url={d.thumbnail} radius={3} /></div>
          <div class="text">
            <div class="t">{d.title}</div>
            {#if d.status === 'downloading'}
              {#if d.source}<div class="a"><span class="src">{d.source}</span>{d.artist}</div>{/if}
              <div class="bar"><span style:width="{d.progress}%"></span></div>
            {:else if d.status === 'failed'}
              <div class="err">{d.error?.split('\n')[0]}</div>
            {:else}
              <div class="a">{#if d.source}<span class="src">{d.source}</span>{/if}{d.detail ?? d.artist}</div>
            {/if}
          </div>
          <span class="st" class:fail={d.status === 'failed'}>
            {#if d.status === 'downloading'}{d.progress}%
            {:else if d.status === 'queued'}Queued
            {:else if d.status === 'failed'}Failed
            {:else if d.status === 'skipped'}{d.note ?? 'Had it'}
            {:else}
              {#if d.path}<button class="icon" title="Show in folder" onclick={() => revealItemInDir(d.path!)}><FolderOpen size={13} /></button>{/if}{d.note ?? 'Added'}
            {/if}
          </span>
        </div>
      {/each}
    </div>
    <div class="actions">
      {#if failed}<button class="pill small" onclick={retry}><RotateCcw size={12} /> Retry all failed ({failed})</button>{/if}
      {#if finished}<button class="pill small" onclick={() => api.ytClearFinished()}><Eraser size={12} /> Clear finished</button>{/if}
    </div>
  {/if}

  {#if settings}
    <div class="overline sec">Save settings</div>
    <dl>
      <dt>Format</dt><dd>{formatLabel[settings.format] ?? settings.format}</dd>
      <dt>Save to</dt><dd title={settings.downloadDir || app.info?.folder || ''}>{'\u200E' + (settings.downloadDir || app.info?.folder || 'Music folder not set') + '\u200E'}</dd>
      <dt>Tags</dt><dd>From YouTube Music</dd>
      <dt>Cover art</dt><dd>{settings.embedCover ? 'Embedded' : 'Not embedded'}{settings.saveCoverFile ? ' + cover.jpg' : ''}</dd>
      <dt>Add to collection</dt><dd>On</dd>
    </dl>
    <button class="settings" onclick={() => app.navigate({ page: 'settings', section: 'youtube' })}>Download settings</button>
  {/if}
</aside>

<style>
  aside {
    width: 300px; flex-shrink: 0; align-self: flex-start; position: sticky; top: 0;
    background: var(--bg-card); border: 1px solid rgba(255, 255, 255, 0.06); border-radius: 10px; padding: 16px;
  }
  .head { display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 12px; }
  h3 { margin: 0; font-size: 15px; font-weight: 700; }
  .summary { font-size: 11px; color: var(--text-tertiary); }
  .empty { font-size: 12px; color: var(--text-secondary); line-height: 1.5; margin: 0 0 8px; }
  .list { max-height: 330px; overflow-y: auto; margin: 0 -6px; }
  .item { display: flex; align-items: center; gap: 10px; padding: 6px; border-radius: 6px; }
  .thumb { width: 32px; flex-shrink: 0; }
  .text { flex: 1; min-width: 0; }
  .t { font-size: 12px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .a, .err { font-size: 11px; color: var(--text-tertiary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-top: 2px; }
  .err { color: var(--accent-badge-text); }
  .bar { height: 3px; background: var(--track-inactive); border-radius: 3px; overflow: hidden; margin-top: 6px; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 0.3s; }
  .st { font-size: 11px; color: var(--text-secondary); white-space: nowrap; display: flex; align-items: center; gap: 4px; }
  .st.fail { color: var(--accent-badge-text); }
  .icon { color: var(--text-tertiary); display: inline-flex; }
  .icon:hover { color: #fff; }
  .actions { display: flex; gap: 6px; flex-wrap: wrap; margin-top: 10px; }
  .pill.small { height: 28px; font-size: 12px; padding: 0 10px; }
  .sec { margin: 18px 0 8px; font-size: 10px; }
  dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 7px 10px; margin: 0; font-size: 12px; }
  dt { color: var(--text-tertiary); }
  dd { margin: 0; text-align: right; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; direction: rtl; }
  .settings { width: 100%; height: 32px; margin-top: 14px; border-radius: 999px; background: var(--bg-control); font-size: 12px; font-weight: 600; }
  .settings:hover { background: var(--bg-control-active); }
  .src { font-size: 10px; font-weight: 600; letter-spacing: 0.02em; color: var(--text-secondary); background: var(--bg-elevated, rgba(255,255,255,0.08)); border-radius: 3px; padding: 0 4px; margin-right: 5px; }
</style>
