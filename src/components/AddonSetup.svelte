<script lang="ts">
  import { link } from '../lib/links';
  // Settings for a zip addon: its fields (client ids, accounts…), action
  // buttons (Sign in…), status and help.
  import { ExternalLink, LoaderCircle, Check } from 'lucide-svelte';
  import { untrack } from 'svelte';
  import { api, type AddonManifest } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let { manifest }: { manifest: AddonManifest } = $props();
  let values = $state<Record<string, string>>({});
  let saved = $state<Record<string, string | boolean>>({});
  let status = $state('');
  let busy = $state<string | null>(null);
  let dirty = $state(false);

  async function load() {
    saved = await api.addonSettings(manifest.id);
    values = Object.fromEntries(manifest.settings.map((f) => {
      const v = f.type === 'password' ? '' : String(saved[f.key] ?? '');
      // A menu shows its first choice until one is picked.
      return [f.key, f.type === 'select' && !f.options.includes(v) ? (f.options[0] ?? '') : v];
    }));
    dirty = false;
    try { const s = await api.addonAction(manifest.id, 'status'); status = s?.text ?? ''; } catch { status = ''; }
  }
  // Reload only for a different addon: the list refreshes in the background, which must not wipe what's being typed.
  const addonId = $derived(manifest.id);
  $effect(() => { addonId; untrack(load); });

  async function save() {
    await api.addonSetSettings(manifest.id, values);
    app.notify(`Saved ${manifest.name} settings`);
    await load();
  }
  async function run(action: string) {
    if (dirty) await api.addonSetSettings(manifest.id, values);
    busy = action;
    try {
      const r = await api.addonAction(manifest.id, action);
      if (r?.message) app.notify(r.message);
      await load();
      await app.loadAddons();
    } catch (e) {
      app.notify(String(e));
    } finally {
      busy = null;
    }
  }
</script>

<div class="setup">
  {#if manifest.help}<p class="help">{manifest.help}</p>{/if}
  {#if manifest.links.length}
    <div class="links">
      {#each manifest.links as l (l.url)}
        {#if l.url.startsWith('https://')}<button class="pill small" use:link={l.url}><ExternalLink size={12} /> {l.label}</button>{/if}
      {/each}
    </div>
  {/if}
  {#if manifest.settings.length}
    <form class="fields" onsubmit={(e) => { e.preventDefault(); save(); }}>
      {#each manifest.settings as f (f.key)}
        <label class="f">
          <span class="fl">{f.label}</span>
          {#if f.type === 'select'}
            <select bind:value={values[f.key]} onchange={() => (dirty = true)}>
              {#each f.options as o (o)}<option value={o}>{o}</option>{/each}
            </select>
          {:else}
            <input type={f.type === 'password' ? 'password' : 'text'} autocomplete="off" spellcheck="false"
                   placeholder={f.type === 'password' && saved[`${f.key}__saved`] ? 'Saved: type to replace' : f.placeholder}
                   bind:value={values[f.key]} oninput={() => (dirty = true)} />
          {/if}
          {#if f.help}<span class="fh">{f.help}</span>{/if}
        </label>
      {/each}
      <div class="row">
        <button class="pill small" type="submit" disabled={!dirty}>Save</button>
        {#each manifest.actions as a (a.id)}
          <button class="pill small" class:selected={a.id === 'signIn'} type="button" disabled={!!busy} onclick={() => run(a.id)}>
            {#if busy === a.id}<LoaderCircle size={12} class="spin" />{/if} {a.label}
          </button>
        {/each}
        {#if status}<span class="status">{#if status.startsWith('Signed in')}<Check size={12} />{/if} {status}</span>{/if}
      </div>
      {#if busy === 'signIn'}<p class="fh">Finish signing in in the window or browser that opened, then come back here.</p>{:else if busy === 'signInCode'}<p class="fh">Approve ryTunes on the page that opened in your browser; this finishes by itself.</p>{/if}
    </form>
  {:else if manifest.actions.length}
    <div class="row">
      {#each manifest.actions as a (a.id)}
        <button class="pill small" type="button" disabled={!!busy} onclick={() => run(a.id)}>
          {#if busy === a.id}<LoaderCircle size={12} class="spin" />{/if} {a.label}
        </button>
      {/each}
      {#if status}<span class="status">{status}</span>{/if}
    </div>
  {/if}
</div>

<style>
  .setup { margin: 8px 0 4px; display: flex; flex-direction: column; gap: 10px; }
  .help { font-size: 12px; color: var(--text-secondary); line-height: 1.55; margin: 0; max-width: 720px; }
  .links { display: flex; gap: 8px; flex-wrap: wrap; }
  .fields { display: flex; flex-direction: column; gap: 10px; }
  .f { display: flex; flex-direction: column; gap: 4px; max-width: 460px; }
  .fl { font-size: 12px; font-weight: 600; }
  .fh { font-size: 11px; color: var(--text-tertiary); }
  select { color-scheme: dark; color: var(--text-primary, #fff); }
  input, select { height: 32px; border-radius: 8px; background: var(--bg-input); border: 1px solid var(--border-subtle); padding: 0 10px; font-size: 13px; outline: none; }
  input:focus { border-color: var(--border-strong); }
  .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .status { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; color: var(--text-secondary); }
</style>
