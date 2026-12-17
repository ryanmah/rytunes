// Right-click menus shared by every track and album list.
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { api, type Album, type Track } from './api';
import { app, type MenuItem } from './app.svelte';

function playlistSubmenu(getIds: () => Promise<number[]>): MenuItem[] {
  const items: MenuItem[] = [
    {
      label: 'New playlist…',
      action: async () => {
        const name = await app.ask('New playlist', '', 'Create');
        if (!name) return;
        await api.createPlaylist(name, await getIds());
        await app.refreshPlaylists();
        app.notify(`Created “${name}”`);
      },
    },
  ];
  if (app.playlists.length) items.push({ separator: true });
  for (const p of app.playlists) {
    items.push({
      label: p.name,
      action: async () => {
        const ids = await getIds();
        await api.addToPlaylist(p.id, ids);
        await app.refreshPlaylists();
        app.notify(`Added ${ids.length === 1 ? '1 track' : `${ids.length} tracks`} to “${p.name}”`);
      },
    });
  }
  return items;
}

/** Menu for one or more selected tracks. `extra` items go at the top (e.g. "Remove from playlist"). */
export function trackMenu(tracks: Track[], extra: MenuItem[] = []): MenuItem[] {
  const ids = tracks.map((t) => t.id);
  const one = tracks.length === 1 ? tracks[0] : null;
  const allFav = tracks.every((t) => app.isFav(t));
  const items: MenuItem[] = [
    { label: 'Play', action: () => api.playTracks(ids) },
    { label: 'Play next', action: () => { api.enqueue(ids, true); app.notify('Playing next'); } },
    { label: 'Add to queue', action: () => { api.enqueue(ids, false); app.notify('Added to queue'); } },
    { separator: true },
    { label: 'Add to playlist', submenu: playlistSubmenu(async () => ids) },
    { label: allFav ? 'Remove from favourites' : 'Add to favourites', action: () => app.setFav(tracks, !allFav) },
  ];
  if (one) {
    items.push(
      { separator: true },
      { label: 'Go to album', action: () => app.navigate({ page: 'album', id: one.albumId }) },
      { label: 'Go to artist', action: () => app.navigate({ page: 'artist', name: one.albumArtist }) },
      { label: 'Show in folder', action: () => revealItemInDir(one.path) },
    );
  }
  return extra.length ? [...extra, { separator: true }, ...items] : items;
}

async function albumTrackIds(a: Album) {
  return (await api.album(a.id)).tracks.map((t) => t.id);
}

export function albumMenu(a: Album): MenuItem[] {
  return [
    { label: 'Play', action: () => api.playAlbum(a.id) },
    { label: 'Shuffle', action: () => api.playAlbum(a.id, undefined, true) },
    { label: 'Play next', action: async () => { await api.enqueue(await albumTrackIds(a), true); app.notify('Playing next'); } },
    { label: 'Add to queue', action: async () => { await api.enqueue(await albumTrackIds(a), false); app.notify('Added to queue'); } },
    { separator: true },
    { label: 'Add to playlist', submenu: playlistSubmenu(() => albumTrackIds(a)) },
    { separator: true },
    { label: 'Go to album', action: () => app.navigate({ page: 'album', id: a.id }) },
    { label: 'Go to artist', action: () => app.navigate({ page: 'artist', name: a.artist }) },
  ];
}
