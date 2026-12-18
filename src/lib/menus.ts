// Right-click menus shared by every track and album list.
import { revealItemInDir, openUrl } from '@tauri-apps/plugin-opener';
import { api, joinArtists, ytBrowseUrl, ytWatchUrl, type Album, type Track, type YtAlbum, type YtTrack } from './api';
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
  // YouTube previews in the queue aren't library tracks: only offer what applies.
  if (tracks.some((t) => t.id < 0)) {
    const links: MenuItem[] = one?.youtubeId ? [{ label: 'Open on music.youtube.com', action: () => openUrl(ytWatchUrl(one.youtubeId!)) }] : [];
    return [...extra, ...(extra.length && links.length ? [{ separator: true } as MenuItem] : []), ...links];
  }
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
      { label: 'Search on YouTube Music', action: () => app.navigate({ page: 'yt', q: `${one.artist} ${one.title}` }) },
    );
    if (one.youtubeId) items.push({ label: 'Open on music.youtube.com', action: () => openUrl(ytWatchUrl(one.youtubeId!)) });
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
    { separator: true },
    { label: `Search “${a.title}” on YouTube Music`, action: () => app.navigate({ page: 'yt', q: `${a.artist} ${a.title}`, tab: 'albums' }) },
    { label: `Search “${a.artist}” on YouTube Music`, action: () => app.navigate({ page: 'yt', q: a.artist, tab: 'artists' }) },
  ];
}

// ---- YouTube Music -----------------------------------------------------------

export async function download(tracks: YtTrack[], albumArtist = '') {
  try {
    const n = await api.ytDownload(tracks, albumArtist);
    app.notify(n === 0 ? 'Already downloading' : n === 1 ? 'Downloading 1 song' : `Downloading ${n} songs`);
  } catch (e) {
    app.notify(String(e).split('\n')[0]);
  }
}

export async function downloadAlbum(id: string, title: string) {
  try {
    const n = await api.ytDownloadAlbum(id);
    app.notify(n ? `Downloading “${title}” (${n} songs)` : 'Already downloading');
  } catch (e) {
    app.notify(String(e).split('\n')[0]);
  }
}

/** Menu for one YouTube Music song; `list` + `index` let Play continue through the list. */
export function ytSongMenu(t: YtTrack, list: YtTrack[], index: number, albumArtist = ''): MenuItem[] {
  const items: MenuItem[] = [
    { label: 'Play', action: () => api.ytPlay(list, index, albumArtist) },
    { label: 'Play next', action: () => { api.ytEnqueue([t], true, albumArtist); app.notify('Playing next'); } },
    { label: 'Add to queue', action: () => { api.ytEnqueue([t], false, albumArtist); app.notify('Added to queue'); } },
    { separator: true },
    { label: app.ytInLibrary.has(t.videoId) ? 'Download again' : 'Download to library', action: () => download([t], albumArtist) },
    { separator: true },
  ];
  if (t.albumId) items.push({ label: 'Go to album', action: () => app.navigate({ page: 'ytAlbum', id: t.albumId }) });
  const artist = t.artists.find((a) => a.id);
  if (artist) items.push({ label: 'Go to artist', action: () => app.navigate({ page: 'ytArtist', id: artist.id }) });
  items.push({ label: 'Open on music.youtube.com', action: () => openUrl(ytWatchUrl(t.videoId)) });
  return items;
}

export function ytAlbumMenu(a: YtAlbum): MenuItem[] {
  const items: MenuItem[] = [
    { label: 'Open album', action: () => app.navigate({ page: 'ytAlbum', id: a.browseId }) },
    { label: 'Download album', action: () => downloadAlbum(a.browseId, a.title) },
  ];
  const artist = a.artists.find((x) => x.id);
  if (artist) items.push({ label: `Go to ${joinArtists(a.artists)}`, action: () => app.navigate({ page: 'ytArtist', id: artist.id }) });
  items.push({ separator: true }, { label: 'Open on music.youtube.com', action: () => openUrl(ytBrowseUrl(a.browseId)) });
  return items;
}
