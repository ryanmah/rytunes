<script lang="ts">
  import { untrack } from 'svelte';
  import { HardDrive, FolderOpen, RotateCw, Usb, X, Music2 } from 'lucide-svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, fmtBytes, type DeviceConfig, type Drive, type SyncPlan, type Ipod } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import InnioasisPanel from './InnioasisPanel.svelte';
  import IpodPanel from './IpodPanel.svelte';

  const cached = pre.peek<[Drive[], DeviceConfig[]]>('devices');
  let drives = $state<Drive[]>(cached?.[0] ?? []);
  let saved = $state<DeviceConfig[]>(cached?.[1] ?? []);
  let cfg = $state<DeviceConfig | null>(null);
  let plan = $state<SyncPlan | null>(null);
  let planError = $state<string | null>(null);
  let planning = $state(false);

  $effect(() => { app.resetTint(); });
  // Device addons (Settings → Addons) bring their own panels.
  const addonOn = (id: string) => app.addons.some((a) => a.manifest.id === id && a.enabled);
  const ipodOn = $derived(addonOn('ipod'));
  const innioOn = $derived(addonOn('innioasis'));
  let ipods = $state<Ipod[]>([]);
  let ipodUnmounted = $state(false);
  $effect(() => {
    if (!ipodOn) { ipods = []; ipodUnmounted = false; return; }
    const poll = () => api.ipodDetect().then((r) => { ipods = r.ipods; ipodUnmounted = r.unmounted; }).catch(() => {});
    poll();
    const t = setInterval(poll, 4000);
    return () => clearInterval(t);
  });
  const ipodAt = (root: string) => ipods.find((i) => i.root === root);
  const thisIpod = $derived(cfg ? ipodAt(cfg.root) : undefined);
  const ipodLibrary = $derived(!!thisIpod && cfg!.ipodDatabase !== false && !thisIpod.unsupported);
  async function refresh() {
    [drives, saved] = await pageData.devices();
  }
  $effect(() => {
    refresh();
    const t = setInterval(() => { const asked = Date.now(); api.deviceDrives().then((d) => {
      // Ignore a look that started before the last save gave the device its id.
      if (asked < savedAt) return;
      drives = d;
      // Another player took this one's place (same drive letter): let go of it.
      if (cfg?.id && d.some((x) => x.mount === cfg!.root && x.deviceId !== cfg!.id)) { cfg = null; plan = null; }
    }); }, 4000); // notice plugging in
    return () => clearInterval(t);
  });

  const defaults = (root: string, name: string, id = ''): DeviceConfig => ({
    id, root, name, musicDir: 'Music', mode: 'all', playlists: [], deleteRemoved: true, writePlaylists: true, podcasts: true, ipodDatabase: true, lastSync: 0,
  });
  // Devices are known by the id ryTunes leaves on them, so two players that
  // both mount as F: keep their own settings. Older settings have no id and
  // go by where the device was mounted.
  const savedFor = (d: Drive) => (d.deviceId ? saved.find((s) => s.id === d.deviceId) : undefined) ?? saved.find((s) => !s.id && s.root === d.mount);
  const isConnected = (s: DeviceConfig) => drives.some((d) => (s.id ? d.deviceId === s.id : !d.deviceId && d.mount === s.root));
  const isSel = (d: Drive) => !!cfg && (cfg.id ? cfg.id === d.deviceId : cfg.root === d.mount && !d.deviceId);
  function select(root: string, name: string, id?: string | null) {
    const d = drives.find((x) => x.mount === root);
    const known = d ? savedFor(d) : saved.find((s) => (id ? s.id === id : s.root === root));
    // Same settings, wherever it's mounted today.
    cfg = known ? { ...known, root: d ? root : known.root } : defaults(root, name, d?.deviceId ?? '');
  }
  async function chooseFolder() {
    const dir = await open({ directory: true, title: 'Choose the player or folder to sync to' });
    if (typeof dir === 'string') select(dir, dir.split(/[\\/]/).filter(Boolean).pop() ?? dir);
  }
  const connected = (root: string) => drives.some((d) => d.mount === root) || saved.some((s) => s.root === root);

  // Save settings and re-plan when anything changes.
  let timer = 0;
  let savedAt = 0;
  $effect(() => {
    if (!cfg) return;
    const c = $state.snapshot(cfg) as DeviceConfig;
    clearTimeout(timer);
    timer = window.setTimeout(async () => {
      let stored: DeviceConfig;
      try { stored = await api.deviceSave(c); }
      catch (e) { plan = null; planError = String(e); return; }
      // The first save gives the device its id.
      savedAt = Date.now();
      if (cfg && !cfg.id && stored.id && cfg.root === stored.root) cfg.id = stored.id;
      saved = await api.deviceList();
      drives = await api.deviceDrives();
      planning = true;
      try { plan = await api.devicePlan(c); planError = null; }
      catch (e) { plan = null; planError = String(e); }
      finally { planning = false; }
    }, 300);
  });
  // Re-plan after a sync finishes.
  $effect(() => {
    app.syncResult;
    if (!app.syncing) untrack(async () => {
      if (!cfg) return;
      saved = await api.deviceList();
      const fresh = saved.find((d) => (cfg!.id ? d.id === cfg!.id : d.root === cfg!.root));
      cfg = { ...cfg, lastSync: fresh?.lastSync ?? cfg.lastSync };
    });
  });

  function togglePlaylist(id: number) {
    if (!cfg) return;
    cfg.playlists = cfg.playlists.includes(id) ? cfg.playlists.filter((x) => x !== id) : [...cfg.playlists, id];
  }
  async function sync() {
    if (!cfg) return;
    app.syncing = { root: cfg.root, id: cfg.id, progress: null };
    try { await api.deviceSync($state.snapshot(cfg) as DeviceConfig); }
    catch (e) { app.syncing = null; app.notify(String(e)); }
  }
  async function forget(s: DeviceConfig) {
    await api.deviceForget(s.root, s.id);
    if (cfg && (s.id ? cfg.id === s.id : cfg.root === s.root)) cfg = null;
    await refresh();
  }
  const pct = (a: number, b: number) => (b ? Math.round((a / b) * 100) : 0);
  const when = (s: number) => s ? new Date(s * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : 'never';
  const short = $derived(!!plan && plan.free != null && plan.bytesToCopy - plan.bytesToRemove > plan.free);
  // The same mount can be a different player later, so match ids too.
  const sameDevice = (x: { root: string; id?: string } | null | undefined) => !!cfg && !!x && x.root === cfg.root && (x.id ?? '') === cfg.id;
  const mySync = $derived(sameDevice(app.syncing));
</script>

<div class="page">
  <div class="overline">My collection</div>
  <h1>Devices</h1>
  <p class="lead">Copy your music to a player or memory card plugged in over USB.{innioOn ? ' On the Innioasis Y2, turn on USB storage on the player first.' : ''}{ipodOn || innioOn ? ` Device addons add more when their player is plugged in: ${[ipodOn && 'iPod sync and Rockbox', innioOn && 'Innioasis firmware'].filter(Boolean).join(', ')}.` : ''}</p>

  <div class="split">
    <aside>
      <div class="sec overline">Connected <button class="icon-btn" title="Look again" onclick={refresh}><RotateCw size={13} /></button></div>
      {#each drives as d (d.mount)}
        <button class="dev" class:sel={isSel(d)} onclick={() => select(d.mount, d.name, d.deviceId)}>
          <span class="ico">{#if ipodAt(d.mount)}<Music2 size={18} />{:else if d.removable}<Usb size={18} />{:else}<HardDrive size={18} />{/if}</span>
          <span class="text">
            <span class="n">{savedFor(d)?.name || d.name}</span>
            <span class="c">{fmtBytes(d.available)} free of {fmtBytes(d.total)}</span>
            <span class="free"><span style:width="{100 - pct(d.available, d.total)}%"></span></span>
          </span>
        </button>
      {:else}
        <p class="none">No players or memory cards found. Plug one in, turn on USB storage, or choose a folder.</p>
      {/each}
      {#if saved.filter((s) => !isConnected(s)).length}
        <div class="sec overline">Set up before</div>
        {#each saved.filter((s) => !isConnected(s)) as s (s.id || s.root)}
          <div class="dev off" class:sel={!!cfg && (s.id ? cfg.id === s.id : cfg.root === s.root)}>
            <button class="pick" onclick={() => select(s.root, s.name, s.id)}>
              <span class="ico"><HardDrive size={18} /></span>
              <span class="text"><span class="n">{s.name}</span><span class="c">Last synced {when(s.lastSync)}</span></span>
            </button>
            <button class="icon-btn" title="Forget this device" onclick={() => forget(s)}><X size={14} /></button>
          </div>
        {/each}
      {/if}
      <button class="pill choose" onclick={chooseFolder}><FolderOpen size={14} /> Choose a folder…</button>
    </aside>

    <section>
      {#if !cfg}
        <p class="muted">Pick a device to set up what goes on it.</p>
      {:else}
        <div class="row">
          <label class="field grow">Name<input bind:value={cfg.name} /></label>
          {#if !ipodLibrary}<label class="field">Music folder on the device<input bind:value={cfg.musicDir} placeholder="(top of the device)" /></label>{/if}
        </div>
        {#if thisIpod && !thisIpod.unsupported}
          <div class="ipodmode">
            <label class="opt"><input type="radio" name="ipodmode" checked={cfg.ipodDatabase !== false} onchange={() => (cfg!.ipodDatabase = true)} /> Into the iPod's music library <span>(shows in Apple's iPod software, like iTunes)</span></label>
            <label class="opt"><input type="radio" name="ipodmode" checked={cfg.ipodDatabase === false} onchange={() => (cfg!.ipodDatabase = false)} /> As plain files <span>(only {thisIpod.rockbox ? 'Rockbox' : 'Rockbox, once installed,'} can play these)</span></label>
          </div>
        {/if}
        <div class="where">{#if ipodLibrary}Syncs into <b>{thisIpod!.model}</b>'s music library{:else}Syncs into <b>{cfg.root}{cfg.musicDir ? `/${cfg.musicDir}` : ''}</b>{/if}{connected(cfg.root) ? '' : ' (not connected)'} · last synced {when(cfg.lastSync)}</div>

        <h3>What to put on it</h3>
        <div class="choice">
          <label class:on={cfg.mode === 'all'}><input type="radio" bind:group={cfg.mode} value="all" /> <b>All music</b><span>Every track in your library{app.playlists.length ? ', plus your playlists' : ''}</span></label>
          <label class:on={cfg.mode === 'playlists'}><input type="radio" bind:group={cfg.mode} value="playlists" /> <b>Chosen playlists</b><span>Only the tracks in the playlists you tick</span></label>
        </div>
        {#if cfg.mode === 'playlists'}
          {#if !app.playlists.length}
            <p class="muted">You don't have any playlists yet. Make some under Playlists, then pick them here.</p>
          {:else}
            <div class="pls">
              {#each app.playlists as p (p.id)}
                <label class="pl"><input type="checkbox" checked={cfg.playlists.includes(p.id)} onchange={() => togglePlaylist(p.id)} /> <span class="pn">{p.name}</span><span class="pc">{p.trackCount} tracks</span></label>
              {/each}
            </div>
          {/if}
        {/if}

        <h3>Options</h3>
        {#if ipodLibrary}
          <label class="opt"><input type="checkbox" bind:checked={cfg.writePlaylists} /> Add my playlists</label>
          <label class="opt"><input type="checkbox" bind:checked={cfg.podcasts} /> Add downloaded podcast episodes <span>(unplayed ones, under Podcasts on the iPod; played ones come off on the next sync)</span></label>
          <label class="opt"><input type="checkbox" bind:checked={cfg.deleteRemoved} /> Remove songs I no longer sync <span>(only songs ryTunes added; ones from iTunes or another app stay)</span></label>
        {:else}
          <label class="opt"><input type="checkbox" bind:checked={cfg.writePlaylists} /> Copy playlists as .m3u8 files</label>
          <label class="opt"><input type="checkbox" bind:checked={cfg.podcasts} /> Copy downloaded podcast episodes <span>(unplayed ones, into a Podcasts folder; played ones come off on the next sync)</span></label>
          <label class="opt"><input type="checkbox" bind:checked={cfg.deleteRemoved} /> Remove music I no longer sync <span>(only files ryTunes copied; anything else on the device is left alone)</span></label>
        {/if}

        <div class="plan">
          {#if planError}<p class="err">{planError}</p>
          {:else if plan}
            <div class="nums">
              <div><b>{plan.tracks}</b><span>tracks · {fmtBytes(plan.bytesTotal)}</span></div>
              {#if plan.episodes}<div><b>{plan.episodes}</b><span>podcast episodes</span></div>{/if}
              <div><b>{plan.toCopy}</b><span>files to copy · {fmtBytes(plan.bytesToCopy)}</span></div>
              <div><b>{plan.toRemove}</b><span>to remove · {fmtBytes(plan.bytesToRemove)}</span></div>
              {#if plan.free != null}<div class:warn={short}><b>{fmtBytes(plan.free)}</b><span>free on the device</span></div>{/if}
            </div>
            {#if short}<p class="err">This doesn't fit: pick fewer playlists or make room on the device.</p>{/if}
          {:else if planning}<p class="muted">Working out what to copy…</p>{/if}
        </div>

        {#if mySync}
          {@const p = app.syncing?.progress}
          <div class="progress">
            <div class="bar"><span style:width="{p ? pct(p.bytesDone, p.bytesTotal || 1) : 0}%"></span></div>
            <div class="pline">
              <span>{p ? `${p.done} of ${p.total} · ${fmtBytes(p.bytesDone)} of ${fmtBytes(p.bytesTotal)}` : 'Starting…'}</span>
              <span class="cur">{p?.current ?? ''}</span>
            </div>
            <button class="pill" onclick={() => api.deviceCancel()}>Stop</button>
          </div>
        {:else}
          <button class="btn-primary sync" disabled={!plan || short || !!app.syncing || (cfg.mode === 'playlists' && !cfg.playlists.length)} onclick={sync}>
            <RotateCw size={16} /> {plan && plan.toCopy === 0 && plan.toRemove === 0 ? 'Up to date: sync again' : 'Sync now'}
          </button>
          {#if sameDevice(app.syncResult) && app.syncResult?.report}
            {@const r = app.syncResult.report}
            <p class="result">{r.cancelled ? 'Stopped. ' : 'Done. '}{r.copied} copied, {r.skipped} already there, {r.removed} removed{r.playlists ? `, ${r.playlists} playlists written` : ''}.{r.failed.length ? ` ${r.failed.length} problems: ${r.failed.slice(0, 3).join('; ')}` : ''}</p>
          {/if}
        {/if}
      {/if}
    </section>
  </div>

  {#if ipodOn}<IpodPanel {ipods} unmounted={ipodUnmounted} onselect={select} />{/if}
  {#if innioOn}<InnioasisPanel />{/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 8px 0 8px; }
  .lead { color: var(--text-secondary); margin: 0 0 24px; max-width: 720px; line-height: 1.5; }
  .split { display: flex; gap: 24px; align-items: flex-start; }
  aside { width: 300px; flex-shrink: 0; background: var(--bg-card); border-radius: 12px; padding: 12px; border: 1px solid rgba(255, 255, 255, 0.06); }
  .sec { display: flex; align-items: center; justify-content: space-between; padding: 6px 8px 8px; }
  .sec .icon-btn { width: 26px; height: 26px; }
  .dev { display: flex; align-items: center; gap: 12px; width: 100%; padding: 10px; border-radius: 8px; text-align: left; }
  .dev:hover { background: rgba(255, 255, 255, 0.04); }
  .dev.sel { background: var(--bg-control); }
  .dev.off { opacity: 0.75; padding-right: 4px; }
  .pick { display: flex; align-items: center; gap: 12px; flex: 1; min-width: 0; text-align: left; }
  .ico { width: 36px; height: 36px; border-radius: 8px; background: var(--bg-control-active); display: flex; align-items: center; justify-content: center; flex-shrink: 0; }
  .text { display: flex; flex-direction: column; min-width: 0; flex: 1; }
  .n { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .c { font-size: 12px; color: var(--text-tertiary); margin-top: 2px; }
  .free { height: 3px; background: var(--track-inactive); border-radius: 3px; margin-top: 6px; overflow: hidden; }
  .free span { display: block; height: 100%; background: #fff; }
  .none { font-size: 12px; color: var(--text-tertiary); padding: 4px 10px 10px; line-height: 1.5; }
  .choose { margin: 10px 8px 4px; }
  section { flex: 1; min-width: 0; background: var(--bg-card); border-radius: 12px; padding: 20px 22px; border: 1px solid rgba(255, 255, 255, 0.06); }
  .row { display: flex; gap: 14px; flex-wrap: wrap; }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--text-tertiary); font-weight: 600; }
  .field.grow { flex: 1; min-width: 200px; }
  .field input { height: 36px; border-radius: 8px; background: var(--bg-input); border: 1px solid var(--border-strong); padding: 0 10px; outline: none; font-size: 14px; color: #fff; }
  .where { font-size: 12px; color: var(--text-tertiary); margin-top: 8px; word-break: break-all; }
  .where b { color: var(--text-secondary); font-weight: 600; }
  h3 { font-size: 15px; font-weight: 700; margin: 22px 0 10px; }
  .choice { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  .choice label { display: grid; grid-template-columns: auto 1fr; column-gap: 8px; padding: 12px 14px; border-radius: 10px; background: var(--bg-control); cursor: pointer; border: 1px solid transparent; }
  .choice label.on { border-color: rgba(255, 255, 255, 0.4); }
  .choice span { grid-column: 2; font-size: 12px; color: var(--text-tertiary); margin-top: 3px; }
  input[type='radio'], input[type='checkbox'] { accent-color: var(--accent); }
  .pls { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 6px; margin-top: 12px; }
  .pl { display: flex; align-items: center; gap: 8px; padding: 8px 10px; border-radius: 8px; background: var(--bg-input); font-size: 13px; cursor: pointer; }
  .pn { flex: 1; font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pc { font-size: 11px; color: var(--text-tertiary); }
  .ipodmode { display: flex; flex-direction: column; gap: 4px; margin: 10px 0 4px; }
  .opt { display: flex; align-items: center; gap: 8px; font-size: 13px; margin: 8px 0; }
  .opt span { color: var(--text-tertiary); font-size: 12px; }
  .plan { margin: 20px 0 16px; }
  .nums { display: grid; grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); gap: 10px; }
  .nums div { padding: 12px; border-radius: 10px; background: var(--bg-input); display: flex; flex-direction: column; gap: 2px; }
  .nums b { font-size: 20px; font-weight: 800; }
  .nums span { font-size: 12px; color: var(--text-tertiary); }
  .nums .warn b { color: var(--accent-badge-text); }
  .err { color: var(--accent-badge-text); font-size: 13px; }
  .muted { color: var(--text-secondary); }
  .progress { display: flex; flex-direction: column; gap: 8px; align-items: flex-start; }
  .bar { width: 100%; height: 6px; background: var(--track-inactive); border-radius: 6px; overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 0.3s; }
  .pline { display: flex; gap: 14px; width: 100%; font-size: 12px; color: var(--text-secondary); }
  .cur { color: var(--text-tertiary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; flex: 1; text-align: right; direction: rtl; }
  .result { font-size: 13px; color: var(--text-secondary); margin-top: 12px; }
</style>
