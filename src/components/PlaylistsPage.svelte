<script lang="ts">
  import { Play, Shuffle, Plus, Pencil, Trash2, Filter } from 'lucide-svelte';
  import { ask } from '@tauri-apps/plugin-dialog';
  import { api, fmtLong, type Track } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import TrackTable from './TrackTable.svelte';

  let { id }: { id?: number } = $props();
  let tracks = $state<Track[]>([]);
  let filter = $state('');

  $effect(() => { app.resetTint(); });
  const current = $derived(app.playlists.find((p) => p.id === id) ?? app.playlists[0] ?? null);
  $effect(() => {
    const pid = current?.id;
    app.version;
    if (pid == null) { tracks = []; return; }
    api.playlistTracks(pid).then((t) => { if (current?.id === pid) tracks = t; });
  });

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
  async function remove() {
    if (!current) return;
    const ok = await ask(`Delete the playlist “${current.name}”? The music files aren't touched.`, { title: 'Delete playlist', kind: 'warning', okLabel: 'Delete' });
    if (!ok) return;
    await api.deletePlaylist(current.id);
    await app.refreshPlaylists();
    app.replace({ page: 'playlists' });
  }
</script>

<div class="page">
  <div class="tabs">
    {#each app.playlists as p (p.id)}
      <button class="pill" class:selected={current?.id === p.id} onclick={() => app.replace({ page: 'playlists', id: p.id })}>{p.name}</button>
    {/each}
    <button class="pill add" title="New playlist" onclick={create}><Plus size={15} /></button>
  </div>

  {#if !current}
    <div class="empty">
      <h1>Playlists</h1>
      <p>No playlists yet. Make one with <b>+</b>, or right-click any track or album and choose <b>Add to playlist</b>. You can also save the play queue as a playlist.</p>
      <button class="btn-primary" onclick={create}><Plus size={16} /> New playlist</button>
    </div>
  {:else}
    <div class="head">
      <div>
        <div class="overline">Playlist</div>
        <h1>{current.name}</h1>
        <div class="count">{tracks.length} tracks · {fmtLong(total)}{playingPos >= 0 ? ` · playing track ${playingPos + 1}` : ''}</div>
      </div>
      <div class="controls">
        <label class="filter"><Filter size={13} color="#8a8a92" /><input placeholder="Filter playlist" bind:value={filter} /></label>
        <button class="pill selected" disabled={!tracks.length} onclick={() => api.playTracks(tracks.map((t) => t.id))}><Play size={13} fill="#000" /> Play</button>
        <button class="pill" disabled={!tracks.length} onclick={() => api.playTracks(tracks.map((t) => t.id), undefined, true)}><Shuffle size={13} /> Shuffle</button>
        <button class="pill" onclick={rename}><Pencil size={13} /> Rename</button>
        <button class="pill" onclick={remove}><Trash2 size={13} /> Delete</button>
      </div>
    </div>
    {#if tracks.length === 0}
      <p class="hint">This playlist is empty. Right-click tracks anywhere in ryTunes and choose <b>Add to playlist → {current.name}</b>.</p>
    {/if}
    <TrackTable tracks={shown} thumbs numbering="position" columns={['index', 'title', 'artist', 'album', 'quality', 'heart', 'time']}
                onplay={(list, i) => api.playTracks(list.map((t) => t.id), i)}
                reorder={filter ? undefined : move}
                extraMenu={(_, idx) => [{ label: 'Remove from playlist', action: () => removeShown(idx) }]}
                ondelete={removeShown} />
  {/if}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  .tabs { display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 26px; }
  .add { width: 34px; padding: 0; justify-content: center; }
  .head { display: flex; align-items: flex-end; justify-content: space-between; gap: 24px; margin-bottom: 22px; flex-wrap: wrap; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; line-height: 1; margin: 8px 0 10px; }
  .count { color: var(--text-secondary); font-size: 14px; }
  .controls { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .filter { height: 34px; width: 190px; border-radius: 999px; background: var(--bg-input); display: flex; align-items: center; gap: 8px; padding: 0 12px; }
  .filter input { flex: 1; min-width: 0; background: none; border: 0; outline: none; font-size: 13px; }
  .filter input::placeholder { color: var(--text-tertiary); }
  .empty p, .hint { color: var(--text-secondary); line-height: 1.55; max-width: 560px; margin: 0 0 22px; }
</style>
