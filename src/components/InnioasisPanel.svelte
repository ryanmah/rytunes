<script lang="ts">
  import { link, openLink } from '../lib/links';
  import { untrack } from 'svelte';
  import { Cpu, Download, ExternalLink, FolderOpen, LoaderCircle, RotateCw, TriangleAlert, Check, Wifi, Ellipsis } from 'lucide-svelte';
  import { ask } from '@tauri-apps/plugin-dialog';
  import { open } from '@tauri-apps/plugin-dialog';
  import { revealItemInDir } from '@tauri-apps/plugin-opener';
  import { api, events, fmtBytes, type FirmwarePackage, type FirmwareRelease, type InnioasisDetected, type InnioasisSetup, type FlashEvent } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let setup = $state<InnioasisSetup | null>(null);
  let detected = $state<InnioasisDetected>({ state: 'none', usb: '', product: '', system: '' });
  let model = $state<'Y1' | 'Y2'>('Y2');
  let packages = $state<FirmwarePackage[] | null>(null);
  let loadError = $state<string | null>(null);
  let loading = $state(false);
  /** Chosen version per project (repo → tag); the newest by default. */
  let chosen = $state<Record<string, string>>({});
  let openNotes = $state<Record<string, boolean>>({});
  /** Download progress and finished files, by download address. */
  let progress = $state<Record<string, { done: number; total: number }>>({});
  let busy = $state<Record<string, 'download' | 'install'>>({});
  let files = $state<Record<string, string>>({});

  async function loadSetup() {
    setup = await api.innioasisSetup();
    model = setup.model;
  }
  async function loadCatalogue(refresh = false) {
    loading = true;
    try { packages = await api.innioasisCatalogue(model, refresh); loadError = null; }
    catch (e) { loadError = String(e); }
    finally { loading = false; }
  }
  $effect(() => {
    untrack(() => loadSetup());
    const poll = () => api.innioasisDetect().then((d) => {
      detected = d;
      // Reborn only runs on the Y2.
      if (d.system === 'Y2 Reborn' && model !== 'Y2') setModel('Y2');
    }).catch(() => {});
    poll();
    const t = setInterval(poll, 3000);
    const un = events.innioasisProgress((p) => (progress[p.url] = { done: p.done, total: p.total }));
    const un2 = events.innioasisFlash(onFlash);
    const un3 = events.innioasisRadio((e) => { if (radio && (radio.stage === 'download' || radio.stage === 'copy' || radio.stage === 'installing')) { radio.stage = e.stage; radio.done = e.done; radio.total = e.total; } });
    return () => { clearInterval(t); un.then((f) => f()); un2.then((f) => f()); un3.then((f) => f()); };
  });

  async function setModel(m: 'Y1' | 'Y2') {
    model = m;
    chosen = {};
    await api.innioasisSet({ model: m });
    loadCatalogue();
  }
  async function locateUpdater() {
    const p = await open({ title: 'Find Innioasis Updater', directory: false });
    if (typeof p === 'string') { await api.innioasisSet({ updater: p }); await loadSetup(); }
  }

  const release = (p: FirmwarePackage): FirmwareRelease | undefined => p.releases.find((r) => r.tag === chosen[p.repo]) ?? p.releases[0];
  const day = (iso: string) => (iso ? new Date(iso).toLocaleDateString(undefined, { dateStyle: 'medium' }) : '');
  // Names for the projects a warning mentions, from the catalogue where possible.
  const projectName = (repo: string) => {
    const known = packages?.find((p) => p.repo.toLowerCase() === repo.toLowerCase())?.name;
    const raw = known ?? repo.split('/').pop() ?? repo;
    return known ? raw : raw.charAt(0).toUpperCase() + raw.slice(1);
  };

  async function get(p: FirmwarePackage, r: FirmwareRelease): Promise<string | null> {
    if (files[r.url]) return files[r.url];
    busy[r.url] = 'download';
    try {
      const path = await api.innioasisDownload(r, p.name);
      files[r.url] = path;
      return path;
    } catch (e) { app.notify(String(e)); return null; }
    finally { delete busy[r.url]; delete progress[r.url]; }
  }
  async function install(p: FirmwarePackage, r: FirmwareRelease) {
    const path = await get(p, r);
    if (!path) return;
    if (!setup?.updater) {
      app.notify(`Downloaded ${p.name} ${r.tag}. Install Innioasis Updater to put it on your player.`);
      return;
    }
    busy[r.url] = 'install';
    try {
      await api.innioasisInstall(path, model, p.name, r.tag);
      app.notify(`Innioasis Updater opened with ${p.name} ${r.tag}. Follow its steps to install it on your ${model}.`);
      await loadSetup();
    } catch (e) { app.notify(String(e)); }
    finally { delete busy[r.url]; }
  }
  // Installing from ryTunes, with Innioasis Updater's own installer.
  type Flash = { key: string; name: string; step: string; action: string; percent: number; log: string[]; writing: boolean; done?: boolean; error?: string; reborn: boolean };
  let flash = $state<Flash | null>(null);
  // Updater CE's installer reports its steps as codes.
  const steps: Record<string, string> = {
    EXTRACTING: 'Unpacking and checking the package',
    PLEASE_WAIT: 'Starting the installer',
    WAITING: 'Waiting for the player: switch it off, then plug it in',
    DETECT: 'Player found',
    DOWNLOAD_DA: 'Connecting to the player',
    DOWNLOAD_BL: 'Preparing the player',
    WRITE: 'Writing the firmware',
    DONE: 'Finishing',
  };
  const touching = new Set(['DETECT', 'DOWNLOAD_DA', 'DOWNLOAD_BL', 'WRITE', 'DONE']);
  function onFlash(e: FlashEvent) {
    if (!flash || flash.done || flash.error) return;
    if (e.kind === 'progress') flash.percent = e.percent;
    else if (e.kind === 'step') { flash.step = steps[e.text] ?? e.text; flash.action = ''; if (touching.has(e.text)) flash.writing = true; }
    else if (e.kind === 'action') flash.action = e.text;
    else flash.log = [...flash.log.slice(-5), e.text];
  }
  async function installHere(p: FirmwarePackage, r: FirmwareRelease) {
    const reborn = /schulzcode\/y2linux/i.test(p.repo);
    const erase = p.wipesData ? ' It erases the music and settings on the player.' : reborn ? " It replaces the player's software and settings; music on the player is kept, but copying it to a computer first is wise." : '';
    const label = r.name && r.name !== r.tag ? r.name : r.tag;
    if (!(await ask(`Install ${p.name} (${label}) on your ${model}?${erase}\n\nSwitch the player off now. Once the install says it's waiting, plug it in with its USB cable and leave it until it's done.`, { title: `Install ${p.name}`, kind: 'warning', okLabel: 'Install' }))) return;
    const path = await get(p, r);
    if (!path) return;
    flash = { key: r.url, name: p.name, step: 'Getting ready', action: '', percent: 0, log: [], writing: false, reborn };
    // Reborn's Wi-Fi and Bluetooth files: fetched while it installs.
    if (reborn) api.innioasisRebornRadio().catch(() => {});
    try {
      await api.innioasisFlash(path, model);
      flash.done = true;
      flash.percent = 100;
      // Copied over by themselves once the player comes up running Reborn.
      if (reborn) radio = { stage: 'waiting', done: 0, total: 0, restart: 0 };
    } catch (e) { flash.error = String(e); }
  }
  async function stopFlash() {
    if (flash?.writing && !(await ask('The player is being written to. Stopping now can leave it unable to start until you install firmware again. Stop anyway?', { title: 'Stop installing', kind: 'warning', okLabel: 'Stop' }))) return;
    await api.innioasisFlashCancel();
  }
  // Y2 Reborn's Wi-Fi and Bluetooth come from the stock package's system.img,
  // which goes in Internal Storage → Firmware. ryTunes copies it over MTP as
  // soon as the player shows up running Reborn; Reborn installs it and deletes it.
  // After a fresh install Reborn wants one restart first: `restart` counts it
  // (0: not seen yet, 1: seen running, 2: gone for the restart).
  type Radio = { stage: 'waiting' | 'download' | 'copy' | 'installing' | 'installed' | 'copied' | 'error'; done: number; total: number; error?: string; path?: string; restart?: 0 | 1 | 2 };
  let radio = $state<Radio | null>(null);
  async function pushRadio() {
    if (!radio) return;
    radio.stage = 'download'; radio.error = undefined; radio.done = 0; radio.total = 0;
    try { radio.stage = await api.innioasisPushRadio(); }
    catch (e) {
      radio.stage = 'error';
      radio.error = String(e);
      // For copying by hand.
      try { radio.path = (await api.innioasisRebornRadio()).path; } catch { /* the error says why */ }
    }
  }
  // Waiting, and the player is up running Reborn (after its restart): go.
  $effect(() => {
    if (radio?.stage !== 'waiting') return;
    const up = detected.system === 'Y2 Reborn';
    const r = radio.restart;
    if (r === 0 && up) radio.restart = 1;
    else if (r === 1 && !up) radio.restart = 2;
    else if ((r === undefined || r === 2) && up) untrack(() => pushRadio());
  });
  function startRadio() { radio = { stage: 'waiting', done: 0, total: 0 }; }

  async function openUpdater() {
    try { await api.innioasisInstall('', model, '', ''); } catch (e) { app.notify(String(e)); }
  }

  // Shown when a player is found, or when asked for (one that isn't recognised).
  let forced = $state(false);
  const shown = $derived(detected.state !== 'none' || forced);
  $effect(() => { if (shown && !packages && !loading && !loadError) untrack(() => loadCatalogue()); });

  const official = $derived(packages?.filter((p) => p.official) ?? []);
  const community = $derived(packages?.filter((p) => !p.official) ?? []);
  const status = $derived(
    detected.state === 'flash' ? { text: 'Plugged in while switched off: ready to install', on: true }
    : detected.state === 'on' && detected.system ? { text: `Running ${detected.system}, plugged in`, on: true }
    : detected.state === 'on' ? { text: 'Switched on and plugged in', on: true }
    : { text: 'Firmware for your player, ready when you plug it in', on: false },
  );
</script>

{#snippet radioBox(rd: Radio)}
  <div class="flash radio" class:ok={rd.stage === 'installed'} class:bad={rd.stage === 'error'}>
    <div class="fl-title">
      {#if rd.stage === 'installed'}<Check size={14} /> Wi-Fi and Bluetooth are ready
      {:else if rd.stage === 'error'}<TriangleAlert size={14} /> Wi-Fi and Bluetooth: not copied yet
      {:else if rd.stage === 'waiting'}<Wifi size={14} /> Wi-Fi and Bluetooth: waiting for the player
      {:else}<LoaderCircle size={14} class="spin" /> Setting up Wi-Fi and Bluetooth{/if}
    </div>
    {#if rd.stage === 'waiting'}
      <div class="fl-sub">
        {#if rd.restart === 1}Reborn is running. When <b>Setting up storage</b> has finished, restart the player once (keep it plugged in); ryTunes copies the files when it's back.
        {:else if rd.restart === 2}Waiting for the player to come back after its restart…
        {:else}Turn the player on and keep it plugged in. When <b>Setting up storage</b> has finished, restart it once. ryTunes then copies the Wi-Fi and Bluetooth files from the stock firmware by itself.{/if}
      </div>
      {#if detected.system === 'Y2 Reborn'}<div class="actions"><button class="pill small" onclick={pushRadio}>Already restarted? Copy now</button></div>{/if}
    {:else if rd.stage === 'download'}
      <div class="bar"><span style:width="{rd.total ? Math.round((rd.done / rd.total) * 100) : 0}%"></span></div>
      <div class="fl-sub">{rd.total ? `Getting system.img from the stock firmware: ${fmtBytes(rd.done)} of ${fmtBytes(rd.total)}` : 'Getting system.img from the stock firmware…'}</div>
    {:else if rd.stage === 'copy'}
      <div class="bar"><span style:width="{rd.total ? Math.round((rd.done / rd.total) * 100) : 0}%"></span></div>
      <div class="fl-sub">{rd.total ? `Copying to the player's Firmware folder: ${fmtBytes(rd.done)} of ${fmtBytes(rd.total)}. Leave it plugged in.` : 'Opening the player…'}</div>
    {:else if rd.stage === 'installing'}
      <div class="fl-sub">Copied. Reborn is installing it (10 to 20 seconds); leave the player plugged in.</div>
    {:else if rd.stage === 'installed'}
      <div class="fl-sub">Reborn installed them. Connect in Settings → System → Network → Wi-Fi (2.4 GHz networks), and pair headphones in Settings → Bluetooth.</div>
    {:else if rd.stage === 'copied'}
      <div class="fl-sub"><Check size={12} /> Copied to the player's Firmware folder. Reborn installs it within a minute and shows "Wi-Fi and Bluetooth are ready".</div>
    {:else if rd.stage === 'error'}
      <div class="fl-sub err">{rd.error}</div>
      <div class="actions">
        <button class="pill small selected" onclick={pushRadio}>Try again</button>
        {#if rd.path}<button class="pill small" onclick={() => revealItemInDir(rd.path!)}><FolderOpen size={12} /> Show system.img</button>{/if}
      </div>
      {#if rd.path}<div class="fl-sub">Or copy it by hand: drag system.img into a folder called <b>Firmware</b> at the top of the player's Internal Storage{navigator.platform.startsWith('Mac') ? ' (on a Mac, with OpenMTP)' : ''}.</div>{/if}
    {/if}
  </div>
{/snippet}

{#snippet card(p: FirmwarePackage)}
  {@const r = release(p)}
  <div class="fw" class:official={p.official}>
    <div class="top">
      <div class="logo">{#if p.icon}<img src={p.icon} alt="" />{:else}<Cpu size={18} />{/if}</div>
      <div class="meta">
        <div class="name">
          {p.name}{#if r?.prerelease}<span class="tag">Beta</span>{/if}
          {#if (p.installFirst && p.installFirstWhen.length) || p.wipesData}
            {@const text = [p.installFirst && p.installFirstWhen.length ? `If your player has ${p.installFirstWhen.map(projectName).join(', ')} on it, install ${projectName(p.installFirst)} first.` : '', p.wipesData ? 'Erases the music and settings on the player.' : ''].filter(Boolean).join(' ')}
            <button type="button" class="caution" aria-label={text}><TriangleAlert size={14} /><span class="tip">{text}</span></button>
          {/if}
        </div>
        {#if r}
          <div class="sub">{r.name !== r.tag ? `${r.name} · ` : ''}{r.tag} · {day(r.published)}{r.size ? ` · ${fmtBytes(r.size)}` : ''}</div>
        {:else if p.error}
          <div class="sub err">Couldn't get its versions: {p.error}</div>
        {:else}
          <div class="sub">Install it from Innioasis Updater</div>
        {/if}
      </div>
      <button class="icon-btn" title="Project page" use:link={p.homepage}><ExternalLink size={14} /></button>
    </div>

    {#if p.description}<p class="desc">{p.description}</p>{/if}

    {#if r}
      {@const b = busy[r.url]}
      {@const pr = progress[r.url]}
      <div class="actions">
        {#if p.releases.length > 1}
          <select value={r.tag} onchange={(e) => (chosen[p.repo] = (e.currentTarget as HTMLSelectElement).value)} title="Version">
            {#each p.releases as v, i (v.tag)}<option value={v.tag}>{v.tag}{i === 0 ? ' (latest)' : ''}{v.prerelease ? ' · beta' : ''}</option>{/each}
          </select>
        {/if}
        {#if p.direct && setup?.updater}
          <button class="pill small selected" disabled={!!b || !!(flash && !flash.done && !flash.error)} onclick={() => installHere(p, r)}>
            {#if b === 'download'}<LoaderCircle size={12} class="spin" />{:else}<Download size={12} />{/if}
            {b === 'download' ? 'Downloading…' : 'Install'}
          </button>
        {:else}
          <button class="pill small selected" disabled={!!b} onclick={() => install(p, r)}>
            {#if b}<LoaderCircle size={12} class="spin" />{:else}<Download size={12} />{/if}
            {b === 'download' ? 'Downloading…' : b === 'install' ? 'Opening…' : setup?.updater ? 'Install' : 'Download'}
          </button>
        {/if}
        {#if (p.direct && setup?.updater) || files[r.url] || r.notes || p.postInstall}
          <button class="icon-btn more" aria-label="More options" disabled={!!b} onclick={(e) => {
            const at = (e.currentTarget as HTMLElement).getBoundingClientRect();
            app.openMenu(new MouseEvent('click', { clientX: at.left, clientY: at.bottom + 4 }), [
              ...(p.direct && setup?.updater ? [{ label: 'Install in Innioasis Updater', action: () => install(p, r) }] : []),
              ...(files[r.url] ? [{ label: 'Show downloaded file', action: () => revealItemInDir(files[r.url]) }] : []),
              ...(r.notes ? [{ label: openNotes[p.repo + r.tag] ? "Hide what's new" : "What's new", action: () => (openNotes[p.repo + r.tag] = !openNotes[p.repo + r.tag]) }] : []),
              ...(p.postInstall ? [{ label: 'After installing (guide)', action: () => openLink(p.postInstall!) }] : []),
            ]);
          }}><Ellipsis size={16} /></button>
        {/if}
      </div>
      {#if b === 'download'}
        <div class="bar"><span style:width="{pr?.total ? Math.round((pr.done / pr.total) * 100) : 0}%"></span></div>
        <div class="pline">{pr ? `${fmtBytes(pr.done)} of ${fmtBytes(pr.total || r.size)}` : 'Starting…'}</div>
      {/if}
      {#if flash && flash.key === r.url}
        <div class="flash" class:ok={flash.done} class:bad={!!flash.error}>
          {#if flash.done}
            <div class="fl-title"><Check size={14} /> {flash.name} is on your {model}. Unplug it and press Power.</div>
          {:else if flash.error}
            <div class="fl-title"><TriangleAlert size={14} /> Couldn't install: {flash.error}</div>
            <div class="fl-sub">You can try again, or use “In Innioasis Updater” for its guided steps.</div>
          {:else}
            <div class="fl-title"><LoaderCircle size={14} class="spin" /> {flash.writing ? `Installing ${flash.name}: don't unplug the player` : flash.step}</div>
            <div class="bar"><span style:width="{flash.percent}%"></span></div>
            <div class="fl-sub">{flash.writing ? `${flash.step}${flash.action ? ` · ${flash.action}` : ''} · ${Math.round(flash.percent)}%` : flash.action}</div>
            <button class="pill small ghost" onclick={stopFlash}>Stop</button>
          {/if}
          {#if flash.log.length && !flash.done}<pre class="notes small">{flash.log.join('\n')}</pre>{/if}
        </div>
        {#if flash.done && flash.reborn && radio}{@render radioBox(radio)}{/if}
      {/if}
      {#if openNotes[p.repo + r.tag]}<pre class="notes">{r.notes}</pre>{/if}
    {:else if !p.error}
      <div class="actions">
        <button class="pill small" disabled={!setup?.updater} onclick={openUpdater}>Open Innioasis Updater</button>
      </div>
    {/if}
  </div>
{/snippet}

<!-- Only while an Innioasis player is plugged in. -->
{#if !shown}
  <p class="notseen"><button class="link" onclick={() => (forced = true)}>Innioasis Y1 or Y2 plugged in but not showing up? Show its firmware</button></p>
{:else}
<section class="innio">
  <div class="head">
    <div class="dev-ico" class:on={status.on}><Cpu size={22} /></div>
    <div class="htext">
      <h2>{status.on ? `Innioasis ${model} connected` : `No Innioasis ${model} connected`}</h2>
      <div class="st"><span class="dot" class:on={status.on}></span>{status.text}{#if detected.usb} <span class="usb">USB {detected.usb}</span>{/if}</div>
    </div>
    <div class="seg">
      {#each ['Y2', 'Y1'] as m (m)}<button class:sel={model === m} onclick={() => setModel(m as 'Y1' | 'Y2')}>{m}</button>{/each}
    </div>
    {#if forced && detected.state === 'none'}<button class="pill small ghost" onclick={() => (forced = false)}>Hide</button>{/if}
    <button class="icon-btn" title="Check for new firmware" onclick={() => loadCatalogue(true)}><RotateCw size={14} class={loading ? 'spin' : ''} /></button>
  </div>
  {#if detected.system === 'Y2 Reborn' && !flash?.reborn}
    {#if radio}{@render radioBox(radio)}
    {:else}
      <div class="flash radio">
        <div class="fl-title"><Wifi size={14} /> Wi-Fi and Bluetooth</div>
        <div class="fl-sub">Reborn needs the Wi-Fi and Bluetooth files from the stock firmware, once. ryTunes can copy them to the player now.</div>
        <div class="actions"><button class="pill small selected" onclick={startRadio}><Wifi size={12} /> Set up Wi-Fi and Bluetooth</button></div>
      </div>
    {/if}
  {/if}

  {#if detected.state === 'on'}
    <p class="hint">To install firmware, Innioasis Updater will ask you to switch the player off and plug it back in.</p>
  {/if}

  {#if setup}
    {#if setup.updater}
      <p class="updater">Installs here using Innioasis Updater's installer · <span class="path">{setup.updater}</span> <button class="link" onclick={locateUpdater}>Change</button></p>
    {:else}
      <div class="need">
        <TriangleAlert size={15} />
        <span>ryTunes finds and downloads firmware; installing uses <b>Innioasis Updater</b>'s installer (it has the MediaTek flashing tools and drivers). Get it once; after that, installs run right here.</span>
        <button class="pill small selected" use:link={setup!.updaterPage}><ExternalLink size={12} /> Get Innioasis Updater</button>
        <button class="pill small" onclick={locateUpdater}>Locate…</button>
      </div>
    {/if}
    {#if setup.last}
      <p class="last">Last sent to Innioasis Updater: {setup.last.package} {setup.last.tag} for the {setup.last.model}, {new Date(setup.last.at * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' })}</p>
    {/if}
  {/if}

  {#if loadError}
    <p class="err">{loadError} <button class="link" onclick={() => loadCatalogue(true)}>Try again</button></p>
  {:else if !packages}
    <p class="muted"><LoaderCircle size={13} class="spin" /> Getting the firmware list…</p>
  {:else}
    {#if official.length}
      <h3>Official firmware</h3>
      <div class="grid one">{#each official as p (p.repo)}{@render card(p)}{/each}</div>
    {/if}
    {#if community.length}
      <h3>Community firmware</h3>
      <div class="grid">{#each community as p (p.repo)}{@render card(p)}{/each}</div>
    {/if}
    <p class="src">From the community firmware catalogue used by Innioasis Updater. Downloads go to {setup?.firmwareDir ?? 'your Downloads folder'}. Community firmware is made by volunteers; installing any firmware replaces what's on the player.</p>
  {/if}
</section>
{/if}

<style>
  .innio { background: var(--bg-card); border-radius: 12px; padding: 18px 20px; border: 1px solid rgba(255, 255, 255, 0.06); margin-top: 24px; }
  .head { display: flex; align-items: center; gap: 14px; }
  .dev-ico { width: 44px; height: 44px; border-radius: 10px; background: var(--bg-control-active); display: flex; align-items: center; justify-content: center; color: var(--text-tertiary); }
  .dev-ico.on { color: #fff; }
  .htext { flex: 1; min-width: 0; }
  h2 { font-size: 20px; font-weight: 800; margin: 0; }
  .st { font-size: 13px; color: var(--text-secondary); display: flex; align-items: center; gap: 7px; margin-top: 3px; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text-tertiary); }
  .dot.on { background: #3ddc84; }
  .usb { font-size: 11px; color: var(--text-tertiary); }
  .seg { display: flex; background: var(--bg-control); border-radius: 8px; padding: 2px; }
  .seg button { padding: 5px 12px; border-radius: 6px; font-size: 13px; font-weight: 600; color: var(--text-secondary); }
  .seg button.sel { background: var(--bg-control-active); color: #fff; }
  .hint, .updater, .last, .src { font-size: 12px; color: var(--text-tertiary); margin: 10px 0 0; line-height: 1.5; }
  .updater .path { color: var(--text-secondary); word-break: break-all; }
  .link { color: var(--text-secondary); text-decoration: underline; font-size: 12px; }
  .need { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-top: 12px; padding: 10px 12px; border-radius: 10px; background: var(--bg-input); font-size: 13px; color: var(--text-secondary); line-height: 1.45; }
  .need span { flex: 1; min-width: 260px; }
  h3 { font-size: 14px; font-weight: 700; margin: 20px 0 10px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); gap: 10px; }
  .grid.one { grid-template-columns: 1fr; }
  .fw { background: var(--bg-input); border-radius: 10px; padding: 12px 14px; border: 1px solid transparent; min-width: 0; }
  .fw.official { border-color: rgba(255, 255, 255, 0.14); }
  .top { display: flex; align-items: center; gap: 12px; }
  .logo { width: 40px; height: 40px; border-radius: 8px; overflow: hidden; background: var(--bg-control-active); display: flex; align-items: center; justify-content: center; flex-shrink: 0; }
  .logo img { width: 100%; height: 100%; object-fit: cover; }
  .meta { flex: 1; min-width: 0; }
  .name { font-weight: 700; display: flex; align-items: center; gap: 6px; }
  .tag { font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.5px; padding: 1px 6px; border-radius: 4px; background: var(--accent-badge-bg, rgba(255, 80, 80, 0.15)); color: var(--accent-badge-text); }
  .sub { font-size: 12px; color: var(--text-tertiary); margin-top: 2px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .desc { font-size: 12px; color: var(--text-secondary); margin: 8px 0 0; }
  .caution { position: relative; display: inline-flex; background: none; border: 0; padding: 0; color: var(--accent-badge-text); cursor: help; outline: none; }
  .caution .tip { display: none; position: absolute; left: 50%; top: calc(100% + 8px); transform: translateX(-50%); z-index: 20; width: 240px; padding: 8px 10px; border-radius: 8px; background: var(--bg-elevated, #222); border: 1px solid rgba(255, 255, 255, 0.12); box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45); color: var(--text-primary, #fff); font-size: 12px; font-weight: 500; line-height: 1.45; white-space: normal; }
  .caution:hover .tip, .caution:focus .tip { display: block; }
  .more { margin-left: auto; }
  .actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; margin-top: 10px; }
  .ghost { background: transparent; }
  select { height: 28px; border-radius: 7px; background: var(--bg-control); color: #fff; border: 1px solid var(--border-strong); padding: 0 6px; font-size: 12px; color-scheme: dark; max-width: 190px; }
  .bar { height: 4px; background: var(--track-inactive); border-radius: 4px; overflow: hidden; margin-top: 10px; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 0.3s; }
  .pline { font-size: 11px; color: var(--text-tertiary); margin-top: 4px; }
  .notes { white-space: pre-wrap; font: inherit; font-size: 12px; color: var(--text-secondary); background: rgba(0, 0, 0, 0.25); border-radius: 8px; padding: 10px; margin: 10px 0 0; max-height: 220px; overflow: auto; }
  .err { color: var(--accent-badge-text); font-size: 13px; }
  .sub.err { font-size: 12px; }
  .notseen { margin: 18px 0 0; font-size: 12px; }
  .notseen .link { color: var(--text-tertiary); }
  .notseen .link:hover { color: var(--text-secondary); }
  .flash { margin-top: 10px; padding: 10px 12px; border-radius: 8px; background: rgba(0, 0, 0, 0.25); display: flex; flex-direction: column; gap: 6px; align-items: flex-start; }
  .flash .bar { width: 100%; margin-top: 2px; }
  .flash.ok .fl-title { color: #3ddc84; }
  .flash.bad .fl-title { color: var(--accent-badge-text); }
  .flash.radio { background: rgba(255, 255, 255, 0.04); }
  .fl-title { font-size: 13px; font-weight: 700; display: flex; align-items: center; gap: 6px; }
  .fl-sub { font-size: 12px; color: var(--text-secondary); line-height: 1.45; }
  .fl-sub.err { color: var(--accent-badge-text); }
  .notes.small { max-height: 90px; margin: 0; width: 100%; box-sizing: border-box; }
  .muted { color: var(--text-secondary); font-size: 13px; display: flex; align-items: center; gap: 6px; margin-top: 14px; }
</style>
