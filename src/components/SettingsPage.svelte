<script lang="ts">
  import { link } from '../lib/links';
  import { FolderOpen, RefreshCw, Check, X, Download, ExternalLink, Plus, Trash2, Copy, Settings2 } from 'lucide-svelte';
  import { addonIcon, addonIconUrl } from '../lib/addonIcons';
  import AddonSetup from './AddonSetup.svelte';
  import Credits from './Credits.svelte';
  import { ask } from '@tauri-apps/plugin-dialog';
  import { revealItemInDir } from '@tauri-apps/plugin-opener';
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, events, fmtBytes, type YtSettings, type YtStatus, type UpdateCheck, type PodcastSettings } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let { section }: { section?: 'youtube' | 'podcasts' } = $props();
  let yt = $state<YtSettings | null>(null);
  let status = $state<YtStatus | null>(null);
  let ytEl = $state<HTMLElement>();
  let podEl = $state<HTMLElement>();

  $effect(() => { app.resetTint(); });

  // YouTube Music account.
  let signBrowser = $state('firefox');
  let signing = $state(false);
  let signError = $state<string | null>(null);
  async function signIn(fn: () => Promise<unknown>) {
    signing = true; signError = null;
    try { await fn(); await app.checkYtAccount(); app.notify(`Signed in as ${app.ytAccount?.name ?? 'your account'}`); }
    catch (e) { signError = String(e); }
    finally { signing = false; }
  }
  async function signInFile() {
    const f = await open({ title: 'Choose your exported cookies.txt', filters: [{ name: 'Cookies', extensions: ['txt'] }] });
    if (typeof f === 'string') signIn(() => api.ytSignInFile(f));
  }
  async function signOut() {
    if (!(await ask('Sign out of YouTube Music in ryTunes? Your saved session is deleted from this computer.', { title: 'Sign out', okLabel: 'Sign out' }))) return;
    await api.ytSignOut();
    await app.checkYtAccount();
  }

  // Claude assistant (MCP).
  let mcp = $state<Awaited<ReturnType<typeof api.mcpStatus>> | null>(null);
  const loadMcp = async () => { mcp = await api.mcpStatus(); };
  $effect(() => { loadMcp(); });
  async function addToClaude() {
    try { const p = await api.mcpAddToClaudeDesktop(); app.notify('Added. Quit and reopen Claude Desktop to use it.'); console.info(p); }
    catch (e) { app.notify(String(e)); }
    await loadMcp();
  }
  // The in-app Assistant page: Claude Code or an API key.
  let aSetup = $state<Awaited<ReturnType<typeof api.assistantSetup>> | null>(null);
  let apiKey = $state('');
  $effect(() => { api.assistantSetup().then((x) => (aSetup = x)); });
  async function setEngine(engine: string) { aSetup = await api.assistantConfigure(engine, null); }
  async function saveApiKey() { aSetup = await api.assistantConfigure('api', apiKey); apiKey = ''; app.notify('API key saved'); }
  async function removeApiKey() { aSetup = await api.assistantConfigure('claude-code', ''); }
  const claudeCode = $derived(mcp?.command ? `claude mcp add rytunes -- "${mcp.command}" --mcp` : '');

  // Addons.
  let addonUrl = $state('');
  let addonBusy = $state(false);
  async function installAddon(e: Event) {
    e.preventDefault();
    if (!addonUrl.trim()) return;
    addonBusy = true;
    try { const m = await api.addonInstall(addonUrl); addonUrl = ''; await app.loadAddons(); app.notify(`Added ${m.name}`); }
    catch (err) { app.notify(String(err)); }
    finally { addonBusy = false; }
  }
  // ListenBrainz.
  let lb = $state<{ connected: boolean; user: string; autoplay: boolean } | null>(null);
  let lbToken = $state('');
  let lbBusy = $state(false);
  $effect(() => { api.listenbrainzStatus().then((s) => { lb = s; app.autoplay = s.autoplay; }); });
  async function connectLb() {
    lbBusy = true;
    try { const u = await api.listenbrainzConnect(lbToken); lbToken = ''; app.notify(`Connected to ListenBrainz as ${u}`); lb = await api.listenbrainzStatus(); }
    catch (e) { app.notify(String(e)); }
    finally { lbBusy = false; }
  }
  async function disconnectLb() { await api.listenbrainzDisconnect(); lb = await api.listenbrainzStatus(); }
  async function installAddonFile() {
    const path = await open({ title: 'Install an addon', multiple: false, directory: false, filters: [{ name: 'ryTunes addon', extensions: ['zip'] }] });
    if (!path || Array.isArray(path)) return;
    addonBusy = true;
    try {
      const m = await api.addonInstallFile(path);
      if (m.kind === 'builtin') { await api.addonSetEnabled(m.id, true); if (m.id === 'assistant') { await loadMcp(); app.assistantOn = !!mcp?.enabled; } }
      await app.loadAddons();
      app.notify(`Installed ${m.name}`);
    }
    catch (err) { app.notify(String(err)); }
    finally { addonBusy = false; }
  }
  let openSettings = $state<string | null>(null);
  let pods = $state<PodcastSettings | null>(null);
  api.podcastSettings().then((s) => (pods = s));
  async function setPods(change: Partial<PodcastSettings>) {
    if (!pods) return;
    pods = { ...pods, ...change };
    await api.podcastSetSettings(pods);
  }
  const sel = (e: Event) => (e.currentTarget as HTMLSelectElement).value;
  let keys = $state<Awaited<ReturnType<typeof api.shortcutsGet>> | null>(null);
  $effect(() => { api.shortcutsGet().then((k) => (keys = k)).catch(() => {}); });
  async function setKeys(change: { mediaKeys?: boolean; global?: boolean }) {
    try { keys = await api.shortcutsSet({ mediaKeys: keys?.mediaKeys ?? true, global: keys?.global ?? true, ...change }); }
    catch (e) { app.notify(String(e)); }
  }
  async function toggleAddon(id: string, enabled: boolean) {
    try { await api.addonSetEnabled(id, enabled); } catch (e) { app.notify(String(e)); }
    await app.loadAddons();
    if (id === 'assistant') { await loadMcp(); app.assistantOn = !!mcp?.enabled; }
  }
  async function removeAddon(id: string, name: string) {
    const extra = id === 'assistant' ? ' Claude Desktop and Claude Code will lose access to ryTunes. You can add it back with its zip file (Install from file…).' : ' You can add it back with its zip file (Install from file…).';
    if (!(await ask(`Remove the ${name} addon?${extra}`, { title: 'Remove addon', kind: 'warning', okLabel: 'Remove' }))) return;
    await api.addonRemove(id);
    if (openSettings === id) openSettings = null;
    await app.loadAddons();
    if (id === 'assistant') { await loadMcp(); app.assistantOn = false; }
  }

  // Updates from GitHub.
  let upd = $state<UpdateCheck | null>(null);
  let checking = $state(false);
  let updError = $state<string | null>(null);
  let installing = $state<{ done: number; total: number } | null>(null);
  let updMessage = $state<string | null>(null);
  async function checkUpdates() {
    checking = true; updError = null;
    try { upd = await api.updateCheck(); updError = upd.error; } catch (e) { updError = String(e); } finally { checking = false; }
  }
  $effect(() => { checkUpdates(); });
  $effect(() => {
    const un = events.updateProgress((p) => (installing = p));
    return () => { un.then((f) => f()); };
  });
  async function installUpdate() {
    installing = { done: 0, total: upd?.latest?.asset?.size ?? 0 }; updError = null; updMessage = null;
    try {
      const r = await api.updateInstall();
      updMessage = r === 'restarting' ? 'Installing… ryTunes will restart on the new version.' : r;
      if (r !== 'restarting') installing = null;
    } catch (e) { updError = String(e); installing = null; }
  }
  const when = (iso: string) => iso ? new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '';
  const how = $derived(upd ? { installer: 'Installs in place and restarts ryTunes.', appimage: 'Replaces this AppImage and restarts ryTunes.', deb: 'Installs the .deb (asks for your password) and restarts ryTunes.', dmg: 'Downloads the disk image and opens it for you to drag into Applications.' }[upd.method] : '');
  $effect(() => {
    api.ytSettings().then((s) => (yt = s));
    api.ytStatus().then((s) => (status = s));
  });
  $effect(() => { if (section === 'youtube' && ytEl) ytEl.scrollIntoView({ block: 'start' }); });
  $effect(() => { if (section === 'podcasts' && podEl) podEl.scrollIntoView({ block: 'start' }); });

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
    <h2>Update ryTunes</h2>
    <div class="field">
      <div>
        <div class="label">{upd?.current ? `This is build ${upd.current}` : 'This is a development build'}</div>
        <div class="value">
          {#if checking}Checking GitHub for a newer build…
          {:else if updError}<span class="err">{updError}</span>
          {:else if upd?.available && upd.latest}Build {upd.latest.build} is available ({when(upd.latest.published)}{upd.latest.asset ? ` · ${fmtBytes(upd.latest.asset.size)}` : ''}). {how}
          {:else if upd?.latest}You're up to date (newest is build {upd.latest.build}, {when(upd.latest.published)}).
          {:else if upd}No ryTunes builds with a file for this computer were found on GitHub.{/if}
        </div>
      </div>
      <div class="row">
        <button class="pill" onclick={checkUpdates} disabled={checking || !!installing}><RefreshCw size={15} /> Check</button>
        {#if upd?.available}
          <button class="pill selected" onclick={installUpdate} disabled={!!installing}><Download size={15} /> {upd.method === 'dmg' ? 'Download update' : 'Update and restart'}</button>
        {/if}
      </div>
    </div>
    {#if installing}
      <div class="progress">
        <div class="bar"><span style:width="{installing.total ? (installing.done / installing.total) * 100 : 0}%"></span></div>
        <span>{installing.total && installing.done >= installing.total ? 'Downloaded. Starting the install…' : `Downloading ${fmtBytes(installing.done)} of ${fmtBytes(installing.total)}`}</span>
      </div>
    {/if}
    {#if updMessage}<p class="note strong">{updMessage}</p>{/if}
    {#if upd?.available && upd.latest?.notes}
      <div class="notes"><div class="label">What's new in build {upd.latest.build}</div><pre>{upd.latest.notes}</pre></div>
    {/if}
    <div class="links">
      {#if upd?.latest}<button class="link" use:link={upd!.latest!.page}><ExternalLink size={12} /> See all builds on GitHub</button>{/if}
      <button class="link" onclick={async () => { const f = await api.logFile(); if (f) revealItemInDir(f); else app.notify('No log file yet'); }}><FolderOpen size={12} /> Show log file</button>
    </div>
  </section>
  <section>
    <h2>Keyboard shortcuts</h2>
    <div class="field">
      <div>
        <div class="label">Media keys</div>
        <div class="value">Your keyboard’s play/pause, next, previous and stop keys control ryTunes, even when it isn’t in front. Turn off if another app should get them.</div>
      </div>
      <label class="check"><input type="checkbox" checked={keys?.mediaKeys ?? true} onchange={(e) => setKeys({ mediaKeys: (e.currentTarget as HTMLInputElement).checked })} /> On</label>
    </div>
    <div class="field">
      <div>
        <div class="label">Shortcuts in any app</div>
        <div class="value">Ctrl+Alt+Shift with Space play/pause · → next · ← previous · ↑/↓ volume</div>
      </div>
      <label class="check"><input type="checkbox" checked={keys?.global ?? true} onchange={(e) => setKeys({ global: (e.currentTarget as HTMLInputElement).checked })} /> On</label>
    </div>
    {#if keys?.unavailable.length}
      <p class="note">Couldn’t set up: {keys.unavailable.join(', ')}. Another app may be using it, or the keyboard doesn’t have that key.</p>
    {/if}
    <p class="note">In ryTunes: Space play/pause · Ctrl+→ next · Ctrl+← previous · Ctrl+↑/↓ volume · Ctrl+F search · Alt+←/→ back and forward. On a Mac, Cmd instead of Ctrl.</p>
  </section>
  {#if pods}
  <section bind:this={podEl}>
    <h2>Podcasts</h2>
    <div class="field">
      <div>
        <div class="label">Check for new episodes</div>
        <div class="value">While ryTunes is open.</div>
      </div>
      <select value={String(pods.refreshHours)} onchange={(e) => setPods({ refreshHours: Number(sel(e)) })}>
        <option value="1">Every hour</option>
        <option value="3">Every 3 hours</option>
        <option value="6">Every 6 hours</option>
        <option value="12">Every 12 hours</option>
        <option value="24">Once a day</option>
        <option value="0">Only when I refresh</option>
      </select>
    </div>
    <div class="field">
      <div>
        <div class="label">Download new episodes</div>
        <div class="value">Save new episodes to this computer as they come out, so they play offline and can go to your devices. Each show can choose differently.</div>
      </div>
      <label class="check"><input type="checkbox" checked={pods.autoDownload} onchange={(e) => setPods({ autoDownload: (e.currentTarget as HTMLInputElement).checked })} /> On</label>
    </div>
    <div class="field">
      <div>
        <div class="label">Keep downloaded</div>
        <div class="value">How many unplayed episodes to keep downloaded per show; older automatic downloads make way for new ones. Episodes you download yourself are kept.</div>
      </div>
      <select value={String(pods.keep)} onchange={(e) => setPods({ keep: Number(sel(e)) })}>
        {#each [1, 2, 3, 5, 10] as n}<option value={String(n)}>{n === 1 ? 'Latest episode' : `Latest ${n} episodes`}</option>{/each}
        <option value="0">All episodes</option>
      </select>
    </div>
    <div class="field">
      <div>
        <div class="label">Remove played downloads</div>
        <div class="value">Frees space once you’ve finished an episode.</div>
      </div>
      <select value={pods.deletePlayed} onchange={(e) => setPods({ deletePlayed: sel(e) as PodcastSettings['deletePlayed'] })}>
        <option value="now">Right away</option>
        <option value="day">After 24 hours</option>
        <option value="week">After a week</option>
        <option value="never">Never</option>
      </select>
    </div>
    <p class="note">Device sync copies downloaded, unplayed episodes to a Podcasts folder; turn it on or off per device in Devices.</p>
  </section>
  {/if}
  <section>
    <h2>ListenBrainz</h2>
    <div class="field">
      <div>
        <div class="label">Record what you play</div>
        <div class="value">
          {#if lb?.connected}Connected as <b>{lb.user}</b>. Songs are recorded once half has played (or 4 minutes); radio and podcasts aren't.
          {:else}ListenBrainz is a free, open service that keeps your listening history (like Last.fm). Paste your user token from your ListenBrainz settings.{/if}
        </div>
        {#if !lb?.connected}
          <form class="lbform" onsubmit={(e) => { e.preventDefault(); connectLb(); }}>
            <input type="password" autocomplete="off" placeholder="ListenBrainz user token" bind:value={lbToken} />
            <button class="pill small selected" type="submit" disabled={!lbToken.trim() || lbBusy}>{lbBusy ? 'Checking…' : 'Connect'}</button>
            <button class="pill small" type="button" use:link={'https://listenbrainz.org/settings/'}><ExternalLink size={12} /> Get your token</button>
          </form>
        {/if}
      </div>
      {#if lb?.connected}<button class="pill" onclick={disconnectLb}>Disconnect</button>{/if}
    </div>
    <div class="field">
      <div>
        <div class="label">Keep playing similar music</div>
        <div class="value">When the queue is about to run out, add songs by similar artists (from ListenBrainz, or YouTube Music): your library first, then YouTube Music. Also on the queue panel.</div>
      </div>
      <label class="check"><input type="checkbox" checked={app.autoplay} onchange={(e) => { app.autoplay = (e.currentTarget as HTMLInputElement).checked; api.setAutoplay(app.autoplay); }} /> On</label>
    </div>
  </section>
  <section>
    <h2>Addons</h2>
    {#each app.addons as a (a.manifest.id)}
      {@const Icon = addonIcon(a.manifest.icon)}
      {@const url = addonIconUrl(a.manifest.icon)}
      {@const isAssistant = a.manifest.id === 'assistant'}
      {@const configurable = isAssistant || (a.manifest.kind === 'script' && (a.manifest.settings.length || a.manifest.help || a.manifest.actions.length || a.manifest.links.length))}
      <div class="field addonrow">
        <div class="addon">
          <span class="aicon" class:claude={isAssistant}>{#if url}<img src={url} alt="" />{:else if Icon}<Icon size={18} />{/if}</span>
          <div class="ainfo">
            <div class="label">{a.manifest.name} <span class="ver">{isAssistant ? 'MCP · built into ryTunes' : a.manifest.capabilities?.includes('device') ? 'Device addon · shows in Devices' : `v${a.manifest.version}`}</span></div>
            <div class="value oneline">{a.manifest.description}</div>
          </div>
        </div>
        <div class="row">
          <label class="check"><input type="checkbox" checked={a.enabled} onchange={(e) => toggleAddon(a.manifest.id, (e.currentTarget as HTMLInputElement).checked)} /> On</label>
          {#if configurable}
            <button class="icon-btn" class:on={openSettings === a.manifest.id} title="Settings" onclick={() => (openSettings = openSettings === a.manifest.id ? null : a.manifest.id)}><Settings2 size={15} /></button>
          {/if}
          <button class="icon-btn" title="Remove" onclick={() => removeAddon(a.manifest.id, a.manifest.name)}><Trash2 size={15} /></button>
        </div>
      </div>
      {#if openSettings === a.manifest.id}
        <div class="asettings">
          {#if isAssistant}
            <p class="src">Ask Claude for playlists and recommendations, e.g. “make a playlist of avant-garde synth music in the style of Caterina Barbieri”. Claude can read your library and listening history, search YouTube Music, and make, fill and play playlists here. Its playlists go under Playlists → Made by Claude and stream until you press Keep.</p>
            {#if !mcp?.enabled}
              <p class="src">Switch it on to connect Claude Desktop or Claude Code.</p>
            {:else}
              <div class="mcpsteps">
                <div class="step">
                  {#if mcp.claudeDesktopConfigured}<span class="okline"><Check size={13} /> Added to Claude Desktop. Quit and reopen Claude Desktop if it was open, then ask away.</span>
                  {:else}<button class="pill small selected" onclick={addToClaude}>Add to Claude Desktop</button> <span class="src">adds ryTunes to {mcp.claudeDesktopConfig ?? 'its settings'}</span>{/if}
                </div>
                {#if claudeCode}
                  <div class="step"><span class="src">Claude Code:</span> <code>{claudeCode}</code>
                    <button class="icon-btn" title="Copy" onclick={() => { navigator.clipboard.writeText(claudeCode); app.notify('Copied'); }}><Copy size={13} /></button></div>
                {/if}
              </div>
            {/if}
            <div class="mcpsteps">
              <div class="step assist">
                <span class="src">The Assistant page uses:</span>
                <label class="check"><input type="radio" name="engine" checked={aSetup?.engine === 'claude-code'} disabled={!aSetup?.claudeCode} onchange={() => setEngine('claude-code')} /> Claude Code {aSetup?.claudeCode ? '(your Claude plan)' : '(not installed)'}</label>
                <label class="check"><input type="radio" name="engine" checked={aSetup?.engine === 'api'} disabled={!aSetup?.hasApiKey} onchange={() => setEngine('api')} /> Anthropic API key {aSetup?.hasApiKey ? '' : '(none saved)'}</label>
              </div>
              <form class="step" onsubmit={(e) => { e.preventDefault(); saveApiKey(); }}>
                <input class="keyin" type="password" autocomplete="off" placeholder={aSetup?.hasApiKey ? 'API key saved: paste a new one to replace it' : 'Anthropic API key (sk-ant-…), billed per use'} bind:value={apiKey} />
                <button class="pill small" type="submit" disabled={!apiKey.trim()}>Save</button>
                {#if aSetup?.hasApiKey}<button class="pill small" type="button" onclick={removeApiKey}>Remove</button>{/if}
              </form>
            </div>
          {:else if !a.enabled}
            <p class="src">Switch {a.manifest.name} on to change its settings.</p>
          {:else}
            <AddonSetup manifest={a.manifest} />
          {/if}
          {#if a.manifestUrl && !a.manifestUrl.startsWith('zip:')}<p class="src">From {a.manifestUrl}</p>{/if}
        </div>
      {/if}
    {/each}
    <form class="addform" onsubmit={installAddon}>
      <input placeholder="Add an addon by its manifest address (https://…/manifest.json)" bind:value={addonUrl} />
      <button class="pill" type="submit" disabled={!addonUrl.trim() || addonBusy}><Plus size={15} /> {addonBusy ? 'Adding…' : 'Add'}</button>
      <button class="pill" type="button" disabled={addonBusy} onclick={installAddonFile}><Plus size={15} /> Install from file…</button>
    </form>
    <p class="note">Addons add sources to ryTunes: each gets its own sidebar entry and, if it can search, a button on the search page. Addon files (.zip) can only reach the websites they list. Only add addons from people you trust.</p>
  </section>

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
    <div class="field">
      <div>
        <div class="label">Account</div>
        {#if app.ytAccount}
          <div class="value acct">{#if app.ytAccount.photo}<img src={app.ytAccount.photo} alt="" referrerpolicy="no-referrer" />{/if}Signed in as <b>{app.ytAccount.name}</b> {app.ytAccount.handle}</div>
          <div class="value">Your playlists and liked music show on the YouTube Music page, and downloads use your account (Premium gets its higher-quality audio where yt-dlp can reach it).</div>
        {:else}
          <div class="value">Sign in to see your playlists and liked music. ryTunes uses the session from a browser where you're signed in to music.youtube.com, or a cookies.txt you export. It's kept only on this computer.</div>
          {#if app.ytAccountError}<div class="value err">{app.ytAccountError}</div>{/if}
          {#if signError}<div class="value err">{signError}</div>{/if}
        {/if}
      </div>
      <div class="row">
        {#if app.ytAccount}
          <button class="pill" onclick={signOut}>Sign out</button>
        {:else}
          <select bind:value={signBrowser} disabled={signing} title="Browser to sign in from">
            {#each browsers.filter(([v]) => v) as [v, label] (v)}<option value={v}>{label}</option>{/each}
          </select>
          <button class="pill selected" disabled={signing} onclick={() => signIn(() => api.ytSignInBrowser(signBrowser))}>{signing ? 'Signing in…' : 'Sign in'}</button>
          <button class="pill" disabled={signing} onclick={signInFile}>cookies.txt…</button>
        {/if}
      </div>
    </div>
    {#if status}
      <div class="tools">
        <span class:ok={!!status.ytdlp}>{#if status.ytdlp}<Check size={13} />{:else}<X size={13} />{/if} yt-dlp {status.version ?? (status.ytdlp ? '' : 'not found')}</span>
        <span class:ok={!!status.jsRuntime}>{#if status.jsRuntime}<Check size={13} />{:else}<X size={13} />{/if} JavaScript runtime {status.jsRuntime ?? 'not found'}</span>
        <span class:ok={!!status.ffmpeg}>{#if status.ffmpeg}<Check size={13} />{:else}<X size={13} />{/if} ffmpeg {status.ffmpeg ? '' : 'not found (needed for Opus/MP3)'}</span>
        <button class="pill" onclick={() => (app.setupOpen = true)}>Set up…</button>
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
  <section id="credits"><Credits /></section>
</div>

<style>
  .lbform { display: flex; gap: 8px; margin-top: 10px; align-items: center; flex-wrap: wrap; }
  .lbform input { height: 32px; width: 300px; border-radius: 8px; background: var(--bg-input); border: 1px solid var(--border-subtle); padding: 0 10px; font-size: 13px; outline: none; }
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
    height: 34px; color-scheme: dark; border-radius: 8px; background: var(--bg-control); color: #fff; border: 1px solid var(--border-strong);
    padding: 0 10px; font: inherit; font-size: 13px; flex-shrink: 0;
  }
  .err { color: var(--accent-badge-text); }
  .acct { display: flex; align-items: center; gap: 8px; }
  .acct img { width: 22px; height: 22px; border-radius: 50%; }
  .addon { display: flex; gap: 12px; align-items: flex-start; min-width: 0; }
  .aicon { width: 34px; height: 34px; border-radius: 8px; background: var(--bg-control-active); display: flex; align-items: center; justify-content: center; flex-shrink: 0; overflow: hidden; }
  .aicon img { width: 100%; height: 100%; object-fit: cover; }
  .ver { font-size: 11px; font-weight: 500; color: var(--text-tertiary); margin-left: 6px; }
  .src { font-size: 11px; color: var(--text-tertiary); }
  .aicon.claude { background: #d97757; color: #fff; }
  .mcpsteps { display: flex; flex-direction: column; gap: 8px; margin-top: 10px; }
  .step { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 12px; }
  .step code { font-size: 11px; background: var(--bg-input); padding: 4px 8px; border-radius: 6px; word-break: break-all; }
  .step .icon-btn { width: 26px; height: 26px; }
  .keyin { flex: 1; min-width: 220px; height: 30px; border-radius: 8px; background: var(--bg-input); border: 1px solid var(--border-strong); padding: 0 10px; outline: none; color: #fff; font-size: 12px; }
  .step.assist .check { font-size: 12px; }
  .okline { display: inline-flex; align-items: center; gap: 6px; color: var(--text-secondary); }
  .addform { display: flex; gap: 8px; margin-top: 12px; }
  .addform input { flex: 1; height: 36px; border-radius: 8px; background: var(--bg-input); border: 1px solid var(--border-strong); padding: 0 10px; outline: none; font-size: 13px; color: #fff; min-width: 0; }
  .progress { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--text-secondary); padding-bottom: 8px; }
  .bar { height: 4px; border-radius: 4px; background: var(--track-inactive); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 0.2s; }
  .note.strong { color: var(--text-primary, #fff); font-size: 13px; }
  .notes { border-top: 1px solid var(--border-table-row); padding-top: 12px; margin-top: 4px; }
  .notes pre { white-space: pre-wrap; font: inherit; font-size: 12px; line-height: 1.5; color: var(--text-secondary); margin: 6px 0 0; max-height: 180px; overflow-y: auto; }
  .links { display: flex; gap: 18px; flex-wrap: wrap; }
  .link { display: inline-flex; align-items: center; gap: 5px; font-size: 12px; color: var(--text-tertiary); margin-top: 10px; }
  .link:hover { color: #fff; }
  .check { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; }
  .check input { accent-color: var(--accent); width: 16px; height: 16px; }
  .addonrow { align-items: center; }
  .ainfo { min-width: 0; }
  .oneline { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 640px; }
  .icon-btn.on { color: #fff; background: var(--bg-control-active); }
  .asettings { margin: -6px 0 14px 42px; padding: 12px 14px; border-radius: 10px; background: var(--bg-input); display: flex; flex-direction: column; gap: 8px; }
</style>
