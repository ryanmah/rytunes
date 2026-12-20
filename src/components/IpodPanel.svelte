<script lang="ts">
  import { untrack } from 'svelte';
  import { Music2, Download, ExternalLink, LoaderCircle, TriangleAlert, Check, RefreshCw } from 'lucide-svelte';
  import { ask } from '@tauri-apps/plugin-dialog';
  import { link } from '../lib/links';
  import { api, events, fmtBytes, type Ipod, type RockboxBuild } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let { ipods, unmounted, onselect }: { ipods: Ipod[]; unmounted: boolean; onselect: (root: string, name: string) => void } = $props();

  // Rockbox builds per model, and an install in progress.
  let builds = $state<Record<string, RockboxBuild[] | string>>({});
  let installing = $state<{ root: string; done: number; total: number } | null>(null);
  let installed = $state<Record<string, string>>({});
  $effect(() => {
    const un = events.ipodProgress((p) => { if (installing) { installing.done = p.done; installing.total = p.total; } });
    return () => { un.then((f) => f()); };
  });
  function loadBuilds(t: string) {
    builds[t] = [];
    api.ipodRockboxBuilds(t).then((b) => (builds[t] = b)).catch((e) => (builds[t] = String(e)));
  }
  $effect(() => {
    for (const i of ipods) {
      const t = i.rockboxTarget;
      if (t && !(t in untrack(() => builds))) untrack(() => loadBuilds(t));
    }
  });

  async function installRockbox(i: Ipod, b: RockboxBuild) {
    const update = !!i.rockbox;
    if (!update && !(await ask(`Put Rockbox ${b.version} on “${i.name}”?\n\nThis copies Rockbox onto the iPod; your music and Apple's software stay. To start Rockbox, the iPod also needs Rockbox's bootloader, which Rockbox Utility installs once.`, { title: 'Install Rockbox', kind: 'info', okLabel: 'Install' }))) return;
    installing = { root: i.root, done: 0, total: 0 };
    try {
      await api.ipodInstallRockbox(i.root, b);
      installed[i.root] = b.version;
      app.notify(update ? `Rockbox updated to ${b.version}. Eject the iPod to use it.` : `Rockbox ${b.version} copied. Install the bootloader with Rockbox Utility to start it.`);
    } catch (e) { app.notify(String(e)); }
    finally { installing = null; }
  }
  const used = (i: Ipod) => (i.total ? Math.round(((i.total - i.available) / i.total) * 100) : 0);
  const shortVer = (v: string) => v.length > 18 ? v.slice(0, 18) + '…' : v;
</script>

{#if ipods.length || unmounted}
<section class="ipod">
  {#if !ipods.length}
    <div class="head">
      <div class="dev-ico"><Music2 size={22} /></div>
      <div class="htext">
        <h2>iPod plugged in</h2>
        <div class="st">It isn't showing up as a drive yet. Give it a few seconds; if it stays like this, unplug it and plug it in again.</div>
      </div>
    </div>
  {/if}
  {#each ipods as i (i.root)}
    <div class="head">
      <div class="dev-ico on"><Music2 size={22} /></div>
      <div class="htext">
        <h2>{i.name}</h2>
        <div class="st"><span class="dot on"></span>{i.model}{i.firmware ? ` · software ${i.firmware.replace(/^0x[0-9a-f]+ ?/i, '').replace(/[()]/g, '')}` : ''}</div>
      </div>
      <button class="pill small selected" onclick={() => onselect(i.root, i.name)}>Set up sync</button>
    </div>
    <div class="cap">
      <div class="bar"><span style:width="{used(i)}%"></span></div>
      <div class="capline">{fmtBytes(i.total - i.available)} of {fmtBytes(i.total)} used · {i.songs} song{i.songs === 1 ? '' : 's'} in its library</div>
    </div>
    {#if i.unsupported}
      <p class="warn"><TriangleAlert size={13} /> {i.unsupported}</p>
    {:else}
      <p class="note">Syncing puts music, playlists and podcasts into the iPod's own library, as iTunes did, so they show up in its menus. Songs you added with iTunes or another app stay. Files the iPod can't play (FLAC, Ogg, Opus, hi-res) go across as Apple Lossless.</p>
    {/if}

    {#if i.rockboxTarget}
      {@const list = builds[i.rockboxTarget]}
      <div class="rb">
        <div class="rbhead">
          <b>Rockbox</b>
          {#if installed[i.root] || i.rockbox}
            <span class="ok"><Check size={12} /> {installed[i.root] ? shortVer(installed[i.root]) : shortVer(i.rockbox!.version)} on this iPod</span>
          {:else}
            <span class="muted">Free, open-source software for this iPod: plays FLAC and more, gapless, with themes</span>
          {/if}
        </div>
        {#if typeof list === 'string'}
          <p class="warn">{list} <button class="link" onclick={() => loadBuilds(i.rockboxTarget!)}>Try again</button></p>
        {:else if !list?.length}
          <p class="muted"><LoaderCircle size={12} class="spin" /> Looking for builds…</p>
        {:else}
          <div class="actions">
            {#each list as b (b.channel)}
              <button class="pill small" class:selected={b.channel === 'release'} disabled={!!installing} onclick={() => installRockbox(i, b)}>
                {#if installing?.root === i.root}<LoaderCircle size={12} class="spin" />{:else if i.rockbox}<RefreshCw size={12} />{:else}<Download size={12} />{/if}
                {(installed[i.root] ?? i.rockbox?.version) === b.version ? 'Reinstall' : i.rockbox || installed[i.root] ? 'Update to' : 'Install'} {b.channel === 'release' ? `Rockbox ${b.version}` : `daily build ${shortVer(b.version)}`}
              </button>
            {/each}
            {#if !i.rockbox}<button class="pill small ghost" use:link={'https://www.rockbox.org/download/'}><ExternalLink size={12} /> Rockbox Utility (bootloader)</button>{/if}
          </div>
          {#if installing?.root === i.root}
            <div class="bar dl"><span style:width="{installing.total ? Math.round((installing.done / installing.total) * 100) : 0}%"></span></div>
          {/if}
          {#if i.rockbox}<p class="note">With Rockbox on it, Rockbox can also play music synced as plain files: choose that in the sync settings.</p>{/if}
        {/if}
      </div>
    {/if}
  {/each}
</section>
{/if}

<style>
  .ipod { background: var(--bg-card); border-radius: 12px; padding: 18px 20px; border: 1px solid rgba(255, 255, 255, 0.06); margin-top: 24px; display: flex; flex-direction: column; gap: 10px; }
  .head { display: flex; align-items: center; gap: 14px; }
  .dev-ico { width: 44px; height: 44px; border-radius: 10px; background: var(--bg-control-active); display: flex; align-items: center; justify-content: center; color: var(--text-tertiary); }
  .dev-ico.on { color: #fff; }
  .htext { flex: 1; min-width: 0; }
  h2 { font-size: 20px; font-weight: 800; margin: 0; }
  .st { font-size: 13px; color: var(--text-secondary); display: flex; align-items: center; gap: 7px; margin-top: 3px; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text-tertiary); flex-shrink: 0; }
  .dot.on { background: #3ddc84; }
  .bar { height: 6px; background: var(--track-inactive); border-radius: 4px; overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); }
  .bar.dl { height: 4px; margin-top: 8px; }
  .capline { font-size: 12px; color: var(--text-tertiary); margin-top: 5px; }
  .note, .muted { font-size: 12px; color: var(--text-tertiary); margin: 0; line-height: 1.5; display: flex; gap: 6px; align-items: center; }
  .warn { font-size: 12px; color: var(--accent-badge-text); margin: 0; display: flex; gap: 6px; align-items: flex-start; line-height: 1.4; }
  .warn :global(svg) { flex-shrink: 0; margin-top: 2px; }
  .rb { background: var(--bg-input); border-radius: 10px; padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; }
  .rbhead { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; font-size: 14px; }
  .ok { font-size: 12px; color: #3ddc84; display: inline-flex; align-items: center; gap: 4px; }
  .actions { display: flex; gap: 6px; flex-wrap: wrap; }
  .ghost { background: transparent; }
  .link { color: var(--text-secondary); text-decoration: underline; font-size: 12px; }
</style>
