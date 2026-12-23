<script lang="ts">
  import { Play, Shuffle, Plus, Pencil, Trash2, Filter, Sparkles, BookmarkPlus, PanelLeft, Search, ListMusic } from 'lucide-svelte';
  import { ask } from '@tauri-apps/plugin-dialog';
  import { api, fmtLong, type Track } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { pre, pageData } from '../lib/precache.svelte';
  import TrackTable from './TrackTable.svelte';
  import Cover from './Cover.svelte';

  let { id, ai }: { id?: number; ai?: number } = $props();
  let tracks = $state<Track[]>([]);
  let filter = $state('');
  // Left-hand list of playlists, as on the Artists page.
  let listFilter = $state('');
  let listOpen = $state(localStorage.getItem('playlists.listOpen') !== '0');
  $effect(() => { localStorage.setItem('playlists.listOpen', listOpen ? '1' : '0'); });
  let right = $state<HTMLDivElement>();
  const match = (n: string) => !listFilter || n.toLowerCase().includes(listFilter.toLowerCase());
  $effect(() => { current?.id; aiCurrent?.id; right?.scrollTo(0, 0); filter = ''; });

  $effect(() => { app.resetTint(); });
  // A playlist Claude made, when one is selected (or when it's all there is).
  const aiCurrent = $derived(ai != null ? app.aiPlaylists.find((p) => p.id === ai) ?? null : id == null && !app.playlists.length ? app.aiPlaylists[0] ?? null : null);
  const current = $derived(aiCurrent ? null : app.playlists.find((p) => p.id === id) ?? app.playlists[0] ?? null);
  $effect(() => {
    const pid = current?.id;
    const aid = aiCurrent?.id;
    app.version;
    if (aid != null) {
      const c = pre.peek<Track[]>(`ai:${aid}`); if (c) tracks = c;
      pageData.aiPlaylist(aid).then((t) => { if (aiCurrent?.id === aid) tracks = t; });
      return;
    }
    if (pid == null) { tracks = []; return; }
    const c = pre.peek<Track[]>(`playlist:${pid}`); if (c) tracks = c;
    pageData.playlist(pid).then((t) => { if (current?.id === pid) tracks = t; });
  });
  const streaming = $derived(tracks.filter((t) => t.id < 0).length);

  const shown = $derived(filter ? tracks.filter((t) => `${t.title} ${t.artist} ${t.album}`.toLowerCase().includes(filter.toLowerCase())) : tracks);
  const total = $derived(tracks.reduce((n, t) => n + t.durationMs, 0));
  const playingPos = $derived.by(() => {
    const cur = app.current;
    if (!cur) return -1;
    return tracks.findIndex((t) => t.id === cur.id);
  });

  async function save(next: Track[]) {
    if (!current) return;
    tracks = next;
    await api.setPlaylistTracks(current.id, next.map((t) => t.id));
    await app.refreshPlaylists();
  }
  function removeShown(idx: number[]) {
    const drop = new Set(idx.map((i) => shown[i]));
    save(tracks.filter((t) => !drop.has(t)));
  }
  function move(from: number, to: number) {
    const next = tracks.slice();
    const [t] = next.splice(from, 1);
    next.splice(to, 0, t);
    save(next);
  }
  async function create() {
    const name = await app.ask('New playlist', '', 'Create');
    if (!name) return;
    const pid = await api.createPlaylist(name);
    await app.refreshPlaylists();
    app.replace({ page: 'playlists', id: pid });
  }
  async function rename() {
    if (!current) return;
    const name = await app.ask('Rename playlist', current.name);
    if (!name) return;
    await api.renamePlaylist(current.id, name);
    await app.refreshPlaylists();
  }
  // ---- Made by Claude ----
  function aiRemoveShown(idx: number[]) {
    if (!aiCurrent) return;
    const drop = new Set(idx.map((i) => shown[i]));
    const keep = tracks.map((t, i) => (drop.has(t) ? -1 : i)).filter((i) => i >= 0);
    tracks = tracks.filter((t) => !drop.has(t));
    api.aiPlaylistSet(aiCurrent.id, keep).then(() => app.refreshPlaylists());
  }
  async function aiKeep() {
    if (!aiCurrent) return;
    const msg = streaming
      ? `Keep “${aiCurrent.name}” as one of your playlists? Its ${streaming === 1 ? 'YouTube Music song' : `${streaming} YouTube Music songs`} will be downloaded into your library.`
      : `Keep “${aiCurrent.name}” as one of your playlists?`;
    if (!(await ask(msg, { title: 'Keep playlist', okLabel: 'Keep' }))) return;
    const pid = await api.aiPlaylistKeep(aiCurrent.id);
    await app.refreshPlaylists();
    app.replace({ page: 'playlists', id: pid });
    app.notify(streaming ? `Kept. Downloading ${streaming} ${streaming === 1 ? 'song' : 'songs'} into your library` : 'Kept');
  }
  async function aiRename() {
    if (!aiCurrent) return;
    const name = await app.ask('Rename playlist', aiCurrent.name);
    if (!name) return;
    await api.aiPlaylistRename(aiCurrent.id, name);
    await app.refreshPlaylists();
  }
  async function aiDelete() {
    if (!aiCurrent) return;
    if (!(await ask(`Delete “${aiCurrent.name}”? Nothing in your library is touched.`, { title: 'Delete playlist', kind: 'warning', okLabel: 'Delete' }))) return;
    await api.aiPlaylistDelete(aiCurrent.id);
    await app.refreshPlaylists();
    app.replace({ page: 'playlists' });
  }

  async function remove() {
    if (!current) return;
    const ok = await ask(`Delete the playlist “${current.name}”? The music files aren't touched.`, { title: 'Delete playlist', kind: 'warning', okLabel: 'Delete' });
    if (!ok) return;
    await api.deletePlaylist(current.id);
    await app.refreshPlaylists();
    app.replace({ page: 'playlists' });
  }
</script>

<div class="split">
  {#if listOpen}
    <aside>
      <label class="lfilter">
        <Search size={14} color="#8a8a92" />
        <input placeholder="Filter playlists" bind:value={listFilter} />
      </label>
      <div class="list">
        <button class="item new" onclick={create}>
          <span class="tile add"><Plus size={18} /></span>
          <span class="text"><span class="n">New playlist</span></span>
        </button>
        {#each app.playlists.filter((p) => match(p.name)) as p (p.id)}
          <button class="item" class:sel={current?.id === p.id} onclick={() => app.replace({ page: 'playlists', id: p.id })}>
            <span class="tile">{#if p.coverAlbumId}<Cover albumId={p.coverAlbumId} radius={6} />{:else}<ListMusic size={18} />{/if}</span>
            <span class="text"><span class="n">{p.name}</span><span class="c">{p.trackCount} {p.trackCount === 1 ? 'song' : 'songs'}</span></span>
          </button>
        {/each}
        {#if app.aiPlaylists.some((p) => match(p.name))}
          <div class="group"><Sparkles size={12} /> Made by Claude</div>
          {#each app.aiPlaylists.filter((p) => match(p.name)) as p (p.id)}
            <button class="item" class:sel={aiCurrent?.id === p.id} onclick={() => app.replace({ page: 'playlists', ai: p.id })}>
              <span class="tile ai"><Sparkles size={17} /></span>
              <span class="text"><span class="n">{p.name}</span><span class="c">{p.trackCount} {p.trackCount === 1 ? 'song' : 'songs'}</span></span>
            </button>
          {/each}
        {/if}
      </div>
    </aside>
  {/if}

  <div class="right" bind:this={right}>
    <div class="head">
      <button class="icon-btn panel" title={listOpen ? 'Hide playlist list' : 'Show playlist list'} onclick={() => (listOpen = !listOpen)}><PanelLeft size={18} /></button>
      {#if aiCurrent}
        <div class="title">
          <div class="over ai-over"><Sparkles size={11} /> Made by Claude</div>
          <h1>{aiCurrent.name}</h1>
          <div class="count">{tracks.length} songs · {fmtLong(total)}{#if streaming} · {tracks.length - streaming} in your library, {streaming} streaming{/if}</div>
        </div>
        <button class="pill selected" disabled={!tracks.length} onclick={() => api.aiPlaylistPlay(aiCurrent.id)}><Play size={13} fill="#000" /> Play</button>
        <button class="pill" disabled={!tracks.length} onclick={() => api.aiPlaylistPlay(aiCurrent.id, undefined, true)}><Shuffle size={13} /> Shuffle</button>
        <button class="pill" title={streaming ? 'Make it one of your playlists and download its YouTube songs' : 'Make it one of your playlists'} onclick={aiKeep}><BookmarkPlus size={13} /> Keep</button>
        <button class="icon-btn" title="Rename" onclick={aiRename}><Pencil size={15} /></button>
        <button class="icon-btn" title="Delete playlist" onclick={aiDelete}><Trash2 size={15} /></button>
      {:else if current}
        <div class="title">
          <div class="over">Playlist</div>
          <h1>{current.name}</h1>
          <div class="count">{tracks.length} songs · {fmtLong(total)}{playingPos >= 0 ? ` · playing song ${playingPos + 1}` : ''}</div>
        </div>
        <label class="filter"><Filter size={13} color="#8a8a92" /><input placeholder="Filter playlist" bind:value={filter} /></label>
        <button class="pill selected" disabled={!tracks.length} onclick={() => api.playTracks(tracks.map((t) => t.id))}><Play size={13} fill="#000" /> Play</button>
        <button class="pill" disabled={!tracks.length} onclick={() => api.playTracks(tracks.map((t) => t.id), undefined, true)}><Shuffle size={13} /> Shuffle</button>
        <button class="icon-btn" title="Rename" onclick={rename}><Pencil size={15} /></button>
        <button class="icon-btn" title="Delete playlist" onclick={remove}><Trash2 size={15} /></button>
      {:else}
        <div class="title"><h1>Playlists</h1></div>
      {/if}
    </div>

    {#if aiCurrent}
      {#if aiCurrent.note}<p class="note">{aiCurrent.note}</p>{/if}
      <p class="hint small">Nothing here is downloaded: YouTube Music songs stream when played. <b>Keep</b> makes it one of your playlists and downloads them.</p>
      <TrackTable tracks={shown} thumbs numbering="position" columns={['index', 'title', 'artist', 'album', 'quality', 'time']}
                  onplay={(list, i) => api.aiPlaylistPlay(aiCurrent.id, tracks.indexOf(list[i]))}
                  extraMenu={(_, idx) => [{ label: 'Remove from playlist', action: () => aiRemoveShown(idx) }]}
                  ondelete={aiRemoveShown} />
    {:else if current}
      {#if tracks.length === 0}
        <p class="hint">This playlist is empty. Right-click songs anywhere in ryTunes and choose <b>Add to playlist → {current.name}</b>.</p>
      {/if}
      <TrackTable tracks={shown} thumbs numbering="position" columns={['index', 'title', 'artist', 'album', 'quality', 'heart', 'time']}
                  onplay={(list, i) => api.playTracks(list.map((t) => t.id), i)}
                  reorder={filter ? undefined : move}
                  extraMenu={(_, idx) => [{ label: 'Remove from playlist', action: () => removeShown(idx) }]}
                  ondelete={removeShown} />
    {:else}
      <div class="empty">
        <p>No playlists yet. Make one with <b>New playlist</b>, or right-click any song or album and choose <b>Add to playlist</b>. You can also save the play queue as a playlist.</p>
        <button class="btn-primary" onclick={create}><Plus size={16} /> New playlist</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .split { display: flex; height: 100%; min-height: 0; }
  aside { width: 270px; flex-shrink: 0; background: var(--bg-panel); display: flex; flex-direction: column; min-height: 0; border-radius: 0 10px 0 0; }
  .lfilter { margin: 12px; height: 34px; border-radius: 999px; background: var(--bg-input); display: flex; align-items: center; gap: 8px; padding: 0 12px; }
  .lfilter input, .filter input { flex: 1; background: none; border: 0; outline: none; font-size: 13px; min-width: 0; }
  .lfilter input::placeholder, .filter input::placeholder { color: var(--text-tertiary); }
  .list { overflow-y: auto; padding: 0 8px 12px; flex: 1; }
  .item { display: flex; align-items: center; gap: 12px; width: 100%; padding: 7px 8px; border-radius: 8px; text-align: left; }
  .item:hover { background: rgba(255, 255, 255, 0.04); }
  .item.sel { background: var(--bg-control); }
  .tile { width: 40px; height: 40px; border-radius: 6px; overflow: hidden; flex-shrink: 0; display: flex; align-items: center; justify-content: center; background: var(--bg-control-active); color: var(--text-secondary); }
  .tile.add { background: none; border: 1px dashed var(--border-strong); }
  .tile.ai { background: linear-gradient(135deg, #e08a66, #8b3fd1); color: #fff; }
  .text { display: flex; flex-direction: column; min-width: 0; }
  .n { font-size: 14px; font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sel .n { font-weight: 600; }
  .c { font-size: 12px; color: var(--text-tertiary); margin-top: 2px; }
  .group { display: flex; align-items: center; gap: 6px; font-size: 11px; font-weight: 600; letter-spacing: 0.6px; text-transform: uppercase; color: #e08a66; padding: 16px 8px 6px; }

  .right { flex: 1; min-width: 0; overflow-y: auto; padding: 0 var(--pad-x) 48px 28px; }
  .head {
    position: sticky; top: 0; z-index: 5; display: flex; align-items: center; gap: 8px; padding: 8px 0 16px;
    background: rgba(0, 0, 0, 0.45); backdrop-filter: blur(24px); -webkit-backdrop-filter: blur(24px);
    border-bottom: 1px solid var(--border-subtle); margin: 0 calc(var(--pad-x) * -1) 20px -28px; padding-left: 28px; padding-right: var(--pad-x);
  }
  .panel { background: var(--bg-input); }
  .title { flex: 1; min-width: 0; margin-left: 6px; }
  .over { font-size: 10px; font-weight: 700; letter-spacing: 1.2px; text-transform: uppercase; color: var(--text-tertiary); margin-bottom: 2px; }
  .ai-over { display: flex; align-items: center; gap: 4px; color: #e08a66; }
  h1 { font-size: 28px; font-weight: 800; letter-spacing: -0.6px; margin: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .count { font-size: 12px; color: var(--text-secondary); margin-top: 4px; }
  .filter { height: 34px; width: 170px; border-radius: 999px; background: var(--bg-input); display: flex; align-items: center; gap: 8px; padding: 0 12px; }
  .note { color: var(--text-secondary); font-size: 14px; margin: 0 0 6px; }
  .hint { color: var(--text-secondary); line-height: 1.55; margin: 0 0 18px; }
  .hint.small { font-size: 12px; color: var(--text-tertiary); }
  .empty p { color: var(--text-secondary); line-height: 1.55; max-width: 560px; margin: 0 0 22px; }
</style>
