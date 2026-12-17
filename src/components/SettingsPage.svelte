<script lang="ts">
  import { FolderOpen, RefreshCw } from 'lucide-svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import { api } from '../lib/api';
  import { app } from '../lib/app.svelte';

  $effect(() => { app.resetTint(); });

  async function chooseFolder() {
    const dir = await open({ directory: true, title: 'Choose your music folder', defaultPath: app.info?.folder ?? undefined });
    if (typeof dir === 'string') { app.scanMessage = null; await api.setLibraryFolder(dir); await app.refresh(); }
  }
  async function rescan() { app.scanMessage = null; await api.rescan(); }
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
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; max-width: 860px; }
  h1 { font-size: 28px; font-weight: 800; letter-spacing: -0.6px; margin: 8px 0 28px; }
  h2 { font-size: 15px; font-weight: 700; margin: 0 0 12px; }
  section { background: var(--bg-card); border: 1px solid var(--border-subtle); border-radius: 10px; padding: 20px 22px; }
  .field { display: flex; justify-content: space-between; align-items: center; gap: 20px; padding: 14px 0; border-top: 1px solid var(--border-table-row); }
  .field:first-of-type { border-top: 0; }
  .label { font-weight: 600; }
  .value { color: var(--text-secondary); font-size: 13px; margin-top: 4px; word-break: break-all; }
  .note { color: var(--text-tertiary); font-size: 12px; margin: 10px 0 0; }
</style>
