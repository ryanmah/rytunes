<script lang="ts">
  import { untrack } from 'svelte';
  import { Heart, LogIn, RotateCw } from 'lucide-svelte';
  import { api, type YtPlaylistCard } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import Cover from './Cover.svelte';

  let lists = $state<YtPlaylistCard[] | null>(pre.peek('ytLibrary') ?? null);
  let error = $state<string | null>(null);
  async function load() {
    error = null;
    try { lists = await pageData.ytLibrary(lists ? 15 * 60_000 : 0); } catch (e) { if (!lists) error = String(e); }
  }
  $effect(() => { if (app.ytAccount) untrack(() => load()); });
</script>

{#if app.ytAccount}
  <div class="lib">
    <div class="head">
      <h2>Your library</h2>
      <span class="who">{#if app.ytAccount.photo}<img src={app.ytAccount.photo} alt="" referrerpolicy="no-referrer" />{/if}{app.ytAccount.name}</span>
    </div>
    {#if error}
      <div class="error"><p>{error}</p><button class="pill" onclick={load}><RotateCw size={14} /> Retry</button></div>
    {:else if !lists}
      <p class="muted">Loading your playlists…</p>
    {:else}
      <div class="rowscroll">
        {#each lists as p (p.browseId)}
          <button class="card" onclick={() => app.navigate({ page: 'ytPlaylist', id: p.browseId })}>
            <div class="art">
              {#if p.browseId === 'VLLM'}<div class="liked"><Heart size={42} fill="#fff" /></div>{:else}<Cover url={p.thumbnail} />{/if}
            </div>
            <div class="t">{p.title}</div>
            <div class="m">{p.subtitle}</div>
          </button>
        {/each}
      </div>
    {/if}
  </div>
{:else if app.ytAccount === null}
  <div class="signin">
    <LogIn size={18} />
    <span>{app.ytAccountError ? `Your YouTube Music session needs renewing: ${app.ytAccountError}` : 'Sign in to see your playlists and liked music here.'}</span>
    <button class="pill" onclick={() => app.navigate({ page: 'settings', section: 'youtube' })}>Sign in…</button>
  </div>
{/if}

<style>
  .lib { margin: 26px 0 30px; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
  h2 { font-size: 22px; font-weight: 800; margin: 0 0 14px; }
  .who { display: inline-flex; align-items: center; gap: 8px; font-size: 13px; color: var(--text-secondary); }
  .who img { width: 24px; height: 24px; border-radius: 50%; }
  .rowscroll { display: grid; grid-auto-flow: column; grid-auto-columns: 170px; gap: 18px; overflow-x: auto; padding-bottom: 8px; }
  .card { text-align: left; min-width: 0; }
  .liked { aspect-ratio: 1; border-radius: 4px; background: linear-gradient(135deg, #e8324a, #7b1fd1); display: flex; align-items: center; justify-content: center; }
  .t { font-size: 14px; font-weight: 600; margin-top: 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .signin { display: flex; align-items: center; gap: 12px; padding: 12px 16px; border-radius: 12px; background: var(--bg-card); margin-bottom: 24px; font-size: 13px; color: var(--text-secondary); }
  .signin span { flex: 1; }
  .muted { color: var(--text-secondary); }
  .error { display: flex; align-items: center; gap: 12px; color: var(--accent-badge-text); }
</style>
