<script lang="ts">
  import { Play, Pause, RotateCw, Search, Pin, AudioLines } from 'lucide-svelte';
  import { api, type NtsChannel, type NtsMixtape, type NtsShow } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';

  let live = $state<NtsChannel[] | null>(null);
  let mixtapes = $state<NtsMixtape[]>([]);
  let shows = $state<NtsShow[] | null>(radioShowsCache);
  let error = $state<string | null>(null);
  let showsError = $state<string | null>(null);
  let filter = $state('');
  let limit = $state(60);
  let more = $state<HTMLDivElement>();

  $effect(() => { app.resetTint(); });
  async function loadLive() {
    try { live = await api.ntsLive(); error = null; } catch (e) { error = String(e); }
  }
  $effect(() => {
    loadLive();
    api.ntsMixtapes().then((m) => (mixtapes = m)).catch(() => {});
    if (!shows) api.ntsShows().then((s) => (shows = radioShowsCache = s)).catch((e) => (showsError = String(e)));
    // What's on changes on the hour: refresh while the page is open.
    const t = setInterval(loadLive, 60_000);
    return () => clearInterval(t);
  });

  const shown = $derived.by(() => {
    if (!shows) return [];
    const q = filter.trim().toLowerCase();
    return q ? shows.filter((s) => `${s.name} ${s.genres.join(' ')} ${s.location}`.toLowerCase().includes(q)) : shows;
  });
  $effect(() => { filter; limit = 60; });
  // Load more show cards as the end of the list scrolls into view.
  $effect(() => {
    if (!more) return;
    const io = new IntersectionObserver((e) => { if (e[0].isIntersecting) limit += 60; }, { root: app.scroller, rootMargin: '600px' });
    io.observe(more);
    return () => io.disconnect();
  });

  const playingUrl = $derived(app.current?.path.startsWith('stream:') ? app.current.path.slice(7) : null);
  function playStream(url: string, title: string, subtitle: string, image: string) {
    if (playingUrl === url) api.togglePause();
    else api.radioPlayStream(url, title, subtitle, image);
  }
  const time = (iso: string) => iso ? new Date(iso).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }) : '';
</script>

<script lang="ts" module>
  import type { NtsShow as S } from '../lib/api';
  let radioShowsCache: S[] | null = null;
</script>

<div class="page">
  <div class="overline">Radio</div>
  <h1>NTS</h1>

  {#if error}
    <div class="error"><p>{error}</p><button class="pill" onclick={loadLive}><RotateCw size={14} /> Retry</button></div>
  {/if}
  <div class="live">
    {#each live ?? [] as c (c.channel)}
      {@const on = playingUrl === c.streamUrl}
      <div class="channel" class:on>
        <div class="cimg"><Cover url={c.now.image} radius={8} /></div>
        <div class="cbody">
          <div class="badge-live"><span class="dot"></span> NTS {c.channel} · Live</div>
          <button class="ctitle" disabled={!c.now.showAlias} onclick={() => app.navigate({ page: 'ntsShow', alias: c.now.showAlias })}>{c.now.title}</button>
          <div class="cmeta">{time(c.now.start)} – {time(c.now.end)}{c.now.location ? ` · ${c.now.location}` : ''}</div>
          {#if c.now.genres.length}<div class="genres">{#each c.now.genres.slice(0, 4) as g}<span>{g}</span>{/each}</div>{/if}
          <div class="next">
            {#each c.next.slice(0, 3) as n}
              <div><span class="nt">{time(n.start)}</span> {n.title}</div>
            {/each}
          </div>
        </div>
        <button class="bigplay" title={on && app.player.playing ? 'Pause' : `Listen to NTS ${c.channel}`}
                onclick={() => playStream(c.streamUrl, c.now.title, `NTS ${c.channel} · Live`, c.now.image)}>
          {#if on && app.player.playing}<Pause size={20} fill="#000" />{:else}<Play size={20} fill="#000" />{/if}
        </button>
      </div>
    {:else}
      {#if !error}<p class="muted">Tuning in…</p>{/if}
    {/each}
  </div>

  {#if mixtapes.length}
    <h2>Infinite Mixtapes</h2>
    <div class="mixtapes">
      {#each mixtapes as m (m.alias)}
        {@const on = playingUrl === m.streamUrl}
        <button class="mix" class:on onclick={() => playStream(m.streamUrl, m.title, 'NTS Infinite Mixtape', m.image)} title={m.description}>
          <div class="mimg">
            <Cover url={m.image} radius={8} />
            <span class="mplay">{#if on && app.player.playing}<AudioLines size={18} />{:else}<Play size={16} fill="#000" />{/if}</span>
          </div>
          <div class="t">{m.title}</div>
          <div class="m">{m.subtitle}</div>
        </button>
      {/each}
    </div>
  {/if}

  {#if app.pinnedShows.length}
    <h2>Your shows</h2>
    <div class="pins">
      {#each app.pinnedShows as p (p.alias)}
        <button class="pin" onclick={() => app.navigate({ page: 'ntsShow', alias: p.alias })}>
          <span class="pimg"><Cover url={p.image} radius={6} /></span><span>{p.name}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="showhead">
    <h2>All shows {#if shows}<span class="n">{shows.length}</span>{/if}</h2>
    <label class="filter"><Search size={14} color="#8a8a92" /><input placeholder="Find a show, genre or city" bind:value={filter} /></label>
  </div>
  {#if showsError}
    <div class="error"><p>{showsError}</p><button class="pill" onclick={() => { showsError = null; api.ntsShows(true).then((s) => (shows = radioShowsCache = s)).catch((e) => (showsError = String(e))); }}><RotateCw size={14} /> Retry</button></div>
  {:else if !shows}
    <p class="muted">Loading every NTS show… the first time takes a little while, then it's kept for a week.</p>
  {:else}
    <div class="shows">
      {#each shown.slice(0, limit) as s (s.alias)}
        <button class="show" onclick={() => app.navigate({ page: 'ntsShow', alias: s.alias })}
                oncontextmenu={(e) => app.openMenu(e, [{ label: app.isPinned(s.alias) ? 'Unpin from Your shows' : 'Pin to Your shows', action: () => app.togglePin(s) }])}>
          <Cover url={s.image} radius={8} />
          <div class="t">{#if app.isPinned(s.alias)}<Pin size={11} /> {/if}{s.name}</div>
          <div class="m">{[s.location, s.genres.slice(0, 2).join(', ')].filter(Boolean).join(' · ')}</div>
        </button>
      {/each}
    </div>
    {#if shown.length > limit}<div class="more" bind:this={more}>Loading more shows…</div>{/if}
    {#if !shown.length}<p class="muted">No shows match “{filter}”.</p>{/if}
  {/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 8px 0 22px; }
  h2 { font-size: 22px; font-weight: 800; margin: 36px 0 14px; display: flex; gap: 10px; align-items: baseline; }
  h2 .n { font-size: 13px; color: var(--text-tertiary); font-weight: 600; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--accent-badge-text); margin-bottom: 16px; }
  .error p { white-space: pre-wrap; margin: 0 0 12px; }
  .live { display: grid; grid-template-columns: repeat(auto-fit, minmax(420px, 1fr)); gap: 14px; }
  .channel { display: flex; gap: 18px; padding: 16px; border-radius: 12px; background: var(--bg-card); border: 1px solid rgba(255, 255, 255, 0.06); position: relative; min-width: 0; }
  .channel.on { border-color: rgba(255, 59, 78, 0.5); }
  .cimg { width: 132px; flex-shrink: 0; }
  .cbody { flex: 1; min-width: 0; padding-right: 50px; }
  .badge-live { display: inline-flex; align-items: center; gap: 6px; font-size: 11px; font-weight: 700; letter-spacing: 1.2px; text-transform: uppercase; color: var(--accent-badge-text); }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--accent); animation: pulse 1.6s infinite; }
  @keyframes pulse { 50% { opacity: 0.35; } }
  .ctitle { display: block; font-size: 20px; font-weight: 800; margin: 6px 0 4px; text-align: left; line-height: 1.2; }
  .ctitle:hover:not(:disabled) { text-decoration: underline; }
  .ctitle:disabled { opacity: 1; cursor: default; }
  .cmeta { font-size: 12px; color: var(--text-secondary); }
  .genres { display: flex; gap: 6px; flex-wrap: wrap; margin-top: 8px; }
  .genres span { font-size: 11px; padding: 2px 8px; border-radius: 999px; background: var(--bg-control); color: #e8e8ec; }
  .next { margin-top: 10px; font-size: 12px; color: var(--text-tertiary); display: flex; flex-direction: column; gap: 3px; }
  .next div { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .nt { color: var(--text-secondary); font-variant-numeric: tabular-nums; margin-right: 6px; }
  .bigplay { position: absolute; right: 16px; top: 16px; width: 48px; height: 48px; border-radius: 50%; background: #fff; display: flex; align-items: center; justify-content: center; }
  .bigplay:hover { transform: scale(1.05); }
  .mixtapes { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 22px 18px; }
  .mix, .show { text-align: left; min-width: 0; display: flex; flex-direction: column; justify-content: flex-start; }
  .mimg { position: relative; }
  .mplay { position: absolute; right: 8px; bottom: 8px; width: 34px; height: 34px; border-radius: 50%; background: #fff; color: var(--accent); display: flex; align-items: center; justify-content: center; opacity: 0; transition: opacity 0.15s; }
  .mix:hover .mplay, .mix.on .mplay { opacity: 1; }
  .mix.on .t { color: var(--accent); }
  .t { font-size: 14px; font-weight: 600; margin-top: 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; display: flex; align-items: center; gap: 4px; }
  .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; line-height: 1.35; }
  .pins { display: flex; flex-wrap: wrap; gap: 8px; }
  .pin { display: flex; align-items: center; gap: 10px; padding: 6px 14px 6px 6px; border-radius: 999px; background: var(--bg-control); font-size: 13px; font-weight: 600; }
  .pin:hover { background: var(--bg-control-active); }
  .pimg { width: 28px; }
  .showhead { display: flex; align-items: flex-end; justify-content: space-between; gap: 16px; }
  .filter { height: 36px; width: 280px; border-radius: 999px; background: var(--bg-input); display: flex; align-items: center; gap: 8px; padding: 0 14px; margin-bottom: 14px; }
  .filter input { flex: 1; min-width: 0; background: none; border: 0; outline: none; font-size: 13px; }
  .filter input::placeholder { color: var(--text-tertiary); }
  .shows { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 22px 18px; }
  .more { color: var(--text-tertiary); font-size: 12px; padding: 20px 0; text-align: center; }
</style>
