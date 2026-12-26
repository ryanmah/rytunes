<script lang="ts">
  // Set up ryTunes: checks for the programs YouTube playback needs (yt-dlp,
  // Deno, ffmpeg) and installs what's missing with a button. Opens by itself
  // on first start when something required is missing; also from Settings and
  // the YouTube Music warning.
  import { onMount } from 'svelte';
  import { Check, Download, LoaderCircle, TriangleAlert, X, RefreshCw } from 'lucide-svelte';
  import { api, type SetupTool } from '../lib/api';
  import { app } from '../lib/app.svelte';

  const SEEN = 'rytunes.setup.seen';
  let tools = $state<SetupTool[]>([]);
  let checking = $state(false);
  let busy = $state<Record<string, { percent: number | null; text: string }>>({});
  let errors = $state<Record<string, string>>({});
  let copied = $state('');

  const missing = $derived(tools.filter((t) => !t.path));
  const installable = $derived(missing.filter((t) => t.canInstall));
  const anyBusy = $derived(Object.keys(busy).length > 0);
  const allGood = $derived(tools.length > 0 && tools.every((t) => t.path || !t.required));

  async function refresh() {
    checking = true;
    try { tools = await api.setupCheck(); } catch { /* keep what we had */ }
    checking = false;
  }

  async function install(t: SetupTool) {
    if (busy[t.id]) return;
    delete errors[t.id];
    busy[t.id] = { percent: 0, text: 'Starting' };
    try {
      const done = await api.setupInstall(t.id);
      tools = tools.map((x) => (x.id === done.id ? done : x));
    } catch (e) {
      errors[t.id] = String(e);
    }
    delete busy[t.id];
    await refresh();
  }

  // One at a time: ffmpeg and Deno are big downloads.
  async function installAll() {
    for (const t of installable) await install(t);
  }

  function close() {
    localStorage.setItem(SEEN, '1');
    app.setupOpen = false;
  }

  async function copy(cmd: string) {
    try { await navigator.clipboard.writeText(cmd); copied = cmd; setTimeout(() => (copied = ''), 1500); } catch { /* nothing to copy to */ }
  }

  onMount(() => {
    const off = api.setupProgress((p) => { if (busy[p.id]) busy[p.id] = { percent: p.percent, text: p.text }; });
    // First start: open by itself if something required is missing.
    (async () => {
      await refresh();
      if (!localStorage.getItem(SEEN) && tools.some((t) => t.required && !t.path)) app.setupOpen = true;
    })();
    return () => { off.then((f) => f()); };
  });

  // Opened again (from Settings or the warning): check afresh.
  $effect(() => { if (app.setupOpen) void refresh(); });
</script>

{#if app.setupOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scrim" onclick={(e) => { if (e.target === e.currentTarget && !anyBusy) close(); }}>
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="setup-title">
      <div class="head">
        <img src="/rytunes-icon.svg" alt="" width="44" height="44" />
        <div>
          <h2 id="setup-title">Set up ryTunes</h2>
          <p>Playing and downloading from YouTube Music uses three free programs. ryTunes can install anything missing for you.</p>
        </div>
      </div>

      <div class="list">
        {#each tools as t (t.id)}
          <div class="row" class:ok={!!t.path}>
            <div class="state">
              {#if busy[t.id]}<LoaderCircle size={18} class="spin" />
              {:else if t.path}<Check size={18} />
              {:else if t.required}<X size={18} />
              {:else}<TriangleAlert size={18} />{/if}
            </div>
            <div class="info">
              <div class="name">{t.name} {#if !t.required}<span class="opt">Recommended</span>{/if}</div>
              <div class="purpose">{t.purpose}</div>
              {#if busy[t.id]}
                <div class="bar"><div class="fill" class:indeterminate={busy[t.id].percent == null} style:width={busy[t.id].percent != null ? `${busy[t.id].percent}%` : '100%'}></div></div>
                <div class="detail">{busy[t.id].text}…</div>
              {:else if t.path}
                <div class="detail found">Installed{t.version ? ` · ${t.version}` : ''} <span class="where" title={t.path}>{t.path}</span></div>
              {:else if errors[t.id]}
                <div class="detail err">{errors[t.id]}</div>
              {:else if !t.canInstall}
                <div class="detail">Install it from a terminal: <button class="cmd" onclick={() => copy(t.manual)} title="Copy">{t.manual}</button>{copied === t.manual ? ' Copied' : ''}</div>
              {:else}
                <div class="detail">Not installed</div>
              {/if}
            </div>
            <div class="act">
              {#if !t.path && t.canInstall && !busy[t.id]}
                <button class="pill" onclick={() => install(t)}><Download size={14} /> {errors[t.id] ? 'Try again' : 'Install'}</button>
              {/if}
            </div>
          </div>
        {:else}
          <div class="row"><LoaderCircle size={18} class="spin" /> Checking…</div>
        {/each}
      </div>

      <div class="foot">
        <div class="note">Installed from the official yt-dlp, Deno and ffmpeg builds into ryTunes' own folder. Programs you've installed yourself are used as they are.</div>
        <div class="buttons">
          <button class="ghost" onclick={refresh} disabled={checking || anyBusy} title="Check again"><RefreshCw size={14} class={checking ? 'spin' : ''} /></button>
          {#if installable.length > 1 && !anyBusy}
            <button class="primary" onclick={installAll}>Install all missing</button>
          {/if}
          <button class={allGood && !anyBusy ? 'primary' : 'ghost text'} onclick={close} disabled={anyBusy}>{allGood ? 'Done' : 'Not now'}</button>
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; z-index: 1000; background: rgba(0, 0, 0, 0.6); display: grid; place-items: center; backdrop-filter: blur(4px); }
  .dialog { width: min(620px, calc(100vw - 48px)); max-height: calc(100vh - 48px); overflow: auto; background: #18181b; border: 1px solid rgba(255, 255, 255, 0.1); border-radius: 16px; box-shadow: 0 30px 80px rgba(0, 0, 0, 0.6); padding: 26px 26px 20px; }
  .head { display: flex; gap: 16px; align-items: flex-start; margin-bottom: 20px; }
  .head img { border-radius: 10px; flex-shrink: 0; }
  h2 { margin: 2px 0 6px; font-size: 22px; font-weight: 800; letter-spacing: -0.4px; }
  .head p { margin: 0; font-size: 13.5px; line-height: 1.5; color: var(--text-secondary); }
  .list { display: grid; gap: 8px; }
  .row { display: flex; gap: 14px; align-items: flex-start; padding: 14px; border-radius: 12px; background: rgba(255, 255, 255, 0.04); border: 1px solid rgba(255, 255, 255, 0.06); }
  .state { width: 22px; padding-top: 1px; color: #ff6b78; flex-shrink: 0; }
  .row.ok .state { color: #4cd07d; }
  .info { flex: 1; min-width: 0; }
  .name { font-weight: 700; font-size: 14.5px; }
  .opt { font-size: 10px; font-weight: 700; letter-spacing: 0.08em; text-transform: uppercase; color: var(--text-tertiary); margin-left: 6px; }
  .purpose { font-size: 12.5px; color: var(--text-secondary); margin-top: 3px; line-height: 1.45; }
  .detail { font-size: 12px; color: var(--text-tertiary); margin-top: 6px; }
  .detail.found { color: #8fd6a8; display: flex; gap: 8px; min-width: 0; }
  .where { color: var(--text-tertiary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; user-select: text; }
  .detail.err { color: #ff8a95; white-space: pre-wrap; user-select: text; }
  .cmd { font-family: ui-monospace, Menlo, monospace; background: rgba(255, 255, 255, 0.08); padding: 1px 6px; border-radius: 4px; font-size: 11.5px; color: #e8e8ec; }
  .bar { height: 4px; border-radius: 2px; background: rgba(255, 255, 255, 0.1); overflow: hidden; margin-top: 9px; }
  .fill { height: 100%; background: var(--accent); transition: width 0.2s; }
  .fill.indeterminate { animation: pulse 1.1s ease-in-out infinite; }
  .act { flex-shrink: 0; align-self: center; }
  .pill { display: inline-flex; align-items: center; gap: 6px; background: #fff; color: #000; font-weight: 700; font-size: 13px; padding: 7px 14px; border-radius: 999px; }
  .pill:hover { transform: scale(1.03); }
  .foot { margin-top: 18px; display: flex; gap: 16px; align-items: center; justify-content: space-between; }
  .note { font-size: 11.5px; line-height: 1.45; color: var(--text-tertiary); max-width: 300px; }
  .buttons { display: flex; gap: 8px; align-items: center; flex-shrink: 0; }
  .primary { background: var(--accent); color: #fff; font-weight: 700; font-size: 13.5px; padding: 9px 18px; border-radius: 999px; }
  .ghost { display: grid; place-items: center; width: 36px; height: 36px; border-radius: 50%; background: rgba(255, 255, 255, 0.08); color: #fff; }
  .ghost.text { width: auto; padding: 0 16px; border-radius: 999px; font-weight: 600; font-size: 13.5px; }
  button:disabled { opacity: 0.45; cursor: default; }
  :global(.spin) { animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @keyframes pulse { 50% { opacity: 0.35; } }
</style>
