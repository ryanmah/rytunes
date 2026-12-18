<script lang="ts">
  import { FolderOpen, RefreshCw, Check, X } from 'lucide-svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, type YtSettings, type YtStatus } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let { section }: { section?: 'youtube' } = $props();
  let yt = $state<YtSettings | null>(null);
  let status = $state<YtStatus | null>(null);
  let ytEl = $state<HTMLElement>();

  $effect(() => { app.resetTint(); });
  $effect(() => {
    api.ytSettings().then((s) => (yt = s));
    api.ytStatus().then((s) => (status = s));
  });
  $effect(() => { if (section === 'youtube' && ytEl) ytEl.scrollIntoView({ block: 'start' }); });

  async function chooseFolder() {
    const dir = await open({ directory: true, title: 'Choose your music folder', defaultPath: app.info?.folder ?? undefined });
    if (typeof dir === 'string') { app.scanMessage = null; await api.setLibraryFolder(dir); await app.refresh(); }
  }
  async function rescan() { app.scanMessage = null; await api.rescan(); }

  async function saveYt(patch: Partial<YtSettings>) {
    if (!yt) return;
    yt = { ...yt, ...patch };
    await api.setYtSettings(yt);
    status = await api.ytStatus();
  }
  async function chooseDownloadDir() {
    const dir = await open({ directory: true, title: 'Where downloads go', defaultPath: yt?.downloadDir || app.info?.folder || undefined });
    if (typeof dir === 'string') saveYt({ downloadDir: dir });
  }
  async function chooseYtdlp() {
    const f = await open({ title: 'Locate yt-dlp', multiple: false, directory: false });
    if (typeof f === 'string') saveYt({ ytdlpPath: f });
  }
  const browsers = [['', 'None'], ['chrome', 'Chrome'], ['firefox', 'Firefox'], ['edge', 'Edge'], ['brave', 'Brave'], ['safari', 'Safari'], ['chromium', 'Chromium'], ['opera', 'Opera'], ['vivaldi', 'Vivaldi']];
</script>

<div class="page">
  <h1>Settings</h1>
  <section>
    <h2>Collection</h2>
    <div class="field">
      <div>
        <div class="label">Music folder</div>
        <div class="value">{app.info?.folder ?? 'Not chosen yet'}</div>
      </div>
      <button class="pill" onclick={chooseFolder}><FolderOpen size={15} /> Change…</button>
    </div>
    <div class="field">
      <div>
        <div class="label">Library</div>
        <div class="value">
          {#if app.scan}Scanning… {app.scan.done} of {app.scan.total} files
          {:else if app.scanMessage}{app.scanMessage}
          {:else if app.info}{app.info.stats.albums} albums · {app.info.stats.tracks} tracks{/if}
        </div>
      </div>
      <button class="pill" onclick={rescan} disabled={!app.info?.folder || !!app.scan}><RefreshCw size={15} /> Rescan now</button>
    </div>
    <p class="note">ryTunes rescans the folder each time it starts. Only new or changed files are read again.</p>
  </section>

  <section bind:this={ytEl}>
    <h2>YouTube Music</h2>
    {#if status}
      <div class="tools">
        <span class:ok={!!status.ytdlp}>{#if status.ytdlp}<Check size={13} />{:else}<X size={13} />{/if} yt-dlp {status.version ?? (status.ytdlp ? '' : 'not found')}</span>
        <span class:ok={!!status.jsRuntime}>{#if status.jsRuntime}<Check size={13} />{:else}<X size={13} />{/if} JavaScript runtime {status.jsRuntime ?? 'not found'}</span>
        <span class:ok={!!status.ffmpeg}>{#if status.ffmpeg}<Check size={13} />{:else}<X size={13} />{/if} ffmpeg {status.ffmpeg ? '' : 'not found (needed for Opus/MP3)'}</span>
      </div>
    {/if}
    {#if yt}
      <div class="field">
        <div>
          <div class="label">yt-dlp</div>
          <div class="value">{yt.ytdlpPath || (status?.ytdlp ? `Found at ${status.ytdlp}` : 'Searching your PATH and the usual install folders')}</div>
        </div>
        <div class="row">
          {#if yt.ytdlpPath}<button class="pill" onclick={() => saveYt({ ytdlpPath: '' })}>Find automatically</button>{/if}
          <button class="pill" onclick={chooseYtdlp}>Locate…</button>
        </div>
      </div>
      <div class="field">
        <div>
          <div class="label">Download format</div>
          <div class="value">M4A keeps YouTube's original AAC audio. Opus and MP3 re-encode with ffmpeg.</div>
        </div>
        <select value={yt.format} onchange={(e) => saveYt({ format: (e.currentTarget as HTMLSelectElement).value as YtSettings['format'] })}>
          <option value="m4a">M4A (original)</option>
          <option value="opus">Opus</option>
          <option value="mp3">MP3 (VBR, best)</option>
        </select>
      </div>
      <div class="field">
        <div>
          <div class="label">Save downloads to</div>
          <div class="value">{yt.downloadDir || `Your music folder${app.info?.folder ? ` (${app.info.folder})` : ''}`}, as Artist/Album/01 - Title</div>
        </div>
        <div class="row">
          {#if yt.downloadDir}<button class="pill" onclick={() => saveYt({ downloadDir: '' })}>Use music folder</button>{/if}
          <button class="pill" onclick={chooseDownloadDir}><FolderOpen size={15} /> Change…</button>
        </div>
      </div>
      <div class="field">
        <div>
          <div class="label">Cookies from browser</div>
          <div class="value">If YouTube keeps refusing downloads (HTTP 403), yt-dlp can use your signed-in browser's YouTube cookies.</div>
        </div>
        <select value={yt.cookiesFromBrowser} onchange={(e) => saveYt({ cookiesFromBrowser: (e.currentTarget as HTMLSelectElement).value })}>
          {#each browsers as [v, label]}<option value={v}>{label}</option>{/each}
        </select>
      </div>
      <div class="field">
        <div>
          <div class="label">Cover art</div>
          <div class="value">Embed the album cover in each file, and save it as cover.jpg in the album folder.</div>
        </div>
        <div class="row">
          <label class="check"><input type="checkbox" checked={yt.embedCover} onchange={(e) => saveYt({ embedCover: (e.currentTarget as HTMLInputElement).checked })} /> Embed</label>
          <label class="check"><input type="checkbox" checked={yt.saveCoverFile} onchange={(e) => saveYt({ saveCoverFile: (e.currentTarget as HTMLInputElement).checked })} /> cover.jpg</label>
        </div>
      </div>
    {/if}
  </section>
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; max-width: 900px; }
  h1 { font-size: 28px; font-weight: 800; letter-spacing: -0.6px; margin: 8px 0 28px; }
  h2 { font-size: 15px; font-weight: 700; margin: 0 0 12px; }
  section { background: var(--bg-card); border: 1px solid var(--border-subtle); border-radius: 10px; padding: 20px 22px; margin-bottom: 20px; scroll-margin-top: 12px; }
  .field { display: flex; justify-content: space-between; align-items: center; gap: 20px; padding: 14px 0; border-top: 1px solid var(--border-table-row); }
  .field:first-of-type { border-top: 0; }
  .label { font-weight: 600; }
  .value { color: var(--text-secondary); font-size: 13px; margin-top: 4px; word-break: break-word; max-width: 520px; }
  .row { display: flex; gap: 8px; flex-shrink: 0; }
  .note { color: var(--text-tertiary); font-size: 12px; margin: 10px 0 0; }
  .tools { display: flex; gap: 18px; flex-wrap: wrap; font-size: 12px; color: var(--accent-badge-text); margin-bottom: 6px; }
  .tools span { display: inline-flex; align-items: center; gap: 5px; }
  .tools span.ok { color: var(--text-secondary); }
  select {
    height: 34px; border-radius: 8px; background: var(--bg-control); color: #fff; border: 1px solid var(--border-strong);
    padding: 0 10px; font: inherit; font-size: 13px; flex-shrink: 0;
  }
  .check { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; }
  .check input { accent-color: var(--accent); width: 16px; height: 16px; }
</style>
