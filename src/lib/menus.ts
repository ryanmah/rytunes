// Right-click menus shared by every track and album list.
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { linkItems } from './links';
import { ask } from '@tauri-apps/plugin-dialog';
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
    const links: MenuItem[] = one?.youtubeId ? linkItems(ytWatchUrl(one.youtubeId), 'Open on music.youtube.com') : [];
    if (one && one.title) links.unshift({ label: 'Find in', submenu: findIn(`${one.artist} ${one.title}`, 'songs', { from: one.youtubeId ? 'yt' : 'library' }) });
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
      { label: 'Find in', submenu: findIn(`${one.artist} ${one.title}`, 'songs', { track: one }) },
    );
    if (one.youtubeId) items.push(...linkItems(ytWatchUrl(one.youtubeId), 'Open on music.youtube.com'));
  }
  items.push(
    { separator: true },
    ...trackUpgradeItems(tracks),
    { label: one ? 'Edit info…' : `Edit info for ${tracks.length} songs…`, action: () => (app.dialog = { kind: 'tags', tracks, auto: false }) },
    { label: one ? 'Auto tag…' : `Auto tag ${tracks.length} songs…`, action: () => (app.dialog = { kind: 'tags', tracks, auto: true }) },
  );
  items.push({ separator: true }, { label: one ? 'Delete from library…' : `Delete ${tracks.length} songs from library…`, danger: true, action: () => deleteTracks(tracks) });
  return extra.length ? [...extra, { separator: true }, ...items] : items;
}

const trashName = () => (navigator.userAgent.includes('Windows') ? 'Recycle Bin' : 'Trash');

function reportRemoval(r: { removed: number; failed: string[] }) {
  if (r.failed.length) app.notify(`Removed ${r.removed}; ${r.failed.length} couldn't be moved to the ${trashName()}: ${r.failed[0]}`);
  else app.notify(r.removed === 1 ? `Moved 1 song to the ${trashName()}` : `Moved ${r.removed} songs to the ${trashName()}`);
}

/** Asks, then moves the songs' files to the trash and removes them from the library and playlists. */
export async function deleteTracks(tracks: Track[]) {
  const lib = tracks.filter((t) => t.id > 0);
  if (!lib.length) return;
  const what = lib.length === 1 ? `“${lib[0].title}”` : `these ${lib.length} songs`;
  const ok = await ask(`Delete ${what}? The ${lib.length === 1 ? 'file goes' : 'files go'} to the ${trashName()}, and ${lib.length === 1 ? "it's" : "they're"} removed from your library and playlists.`, { title: 'Delete from library', kind: 'warning', okLabel: 'Delete' });
  if (!ok) return;
  try { reportRemoval(await api.deleteTracks(lib.map((t) => t.id))); } catch (e) { app.notify(String(e)); }
}

export async function deleteAlbum(a: Album) {
  const ok = await ask(`Delete the album “${a.title}” by ${a.artist} (${a.trackCount} ${a.trackCount === 1 ? 'song' : 'songs'})? The files go to the ${trashName()}, and the songs are removed from your library and playlists.`, { title: 'Delete album', kind: 'warning', okLabel: 'Delete' });
  if (!ok) return false;
  try { reportRemoval(await api.deleteAlbum(a.id)); return true; } catch (e) { app.notify(String(e)); return false; }
}

/** Where an item came from, so Find in doesn't offer the same place. */
export type FindFrom = 'library' | 'yt' | `addon:${string}`;

/** Find in → your library, YouTube Music and every addon that can search (not
 *  the one the item is from), and a library song's folder. */
export function findIn(q: string, tab: 'songs' | 'albums' | 'artists', opts: { from?: FindFrom; track?: Track } = {}): MenuItem[] {
  const from = opts.from ?? 'library';
  const items: MenuItem[] = [];
  if (from !== 'library') items.push({ label: 'Your library', action: () => app.navigate({ page: 'search', q }) });
  if (from !== 'yt') items.push({ label: 'YouTube Music', action: () => app.navigate({ page: 'yt', q, tab }) });
  for (const a of app.addons.filter((x) => x.enabled && x.manifest.capabilities.includes('search') && from !== `addon:${x.manifest.id}`)) {
    items.push({ label: a.manifest.name, action: () => app.navigate({ page: 'addon', id: a.manifest.id, q }) });
  }
  if (opts.track && opts.track.id > 0) items.push({ separator: true }, { label: 'Show in folder', action: () => revealItemInDir(opts.track!.path) });
  return items;
}

/** An artist's menu, wherever the artist is shown. `open` goes to their page. */
export function artistMenu(name: string, from: FindFrom, open?: () => void): MenuItem[] {
  const items: MenuItem[] = [];
  if (open) items.push({ label: 'Go to artist', action: open }, { separator: true });
  items.push({ label: 'Find in', submenu: findIn(name, 'artists', { from }) });
  return items;
}

async function albumTracks(a: Album) {
  return (await api.album(a.id)).tracks;
}

async function albumTrackIds(a: Album) {
  return (await api.album(a.id)).tracks.map((t) => t.id);
}

/** The streaming addons an upgrade can use, if any are on. */
function upgradeSources(): string[] {
  return ['qobuz', 'tidal'].filter((id) => app.addon(id)?.enabled).map((id) => app.addon(id)!.manifest.name);
}

export async function upgradeAlbum(albumId: string | null, opts: Parameters<typeof api.libraryUpgrade>[1] = {}) {
  try { app.notify(await api.libraryUpgrade(albumId, opts)); }
  catch (e) { app.notify(String(e).split('\n')[0]); }
}

function trackUpgradeItems(tracks: Track[]): MenuItem[] {
  const from = upgradeSources();
  if (!from.length) return [];
  const what = tracks.length === 1 ? `“${tracks[0].title}”` : `${tracks.length} songs`;
  return [{ label: tracks.length === 1 ? `Upgrade from ${from.join(' or ')}` : `Upgrade ${tracks.length} songs from ${from.join(' or ')}`, action: () => { app.notify(`Looking for ${what} on ${from.join(' and ')}…`); upgradeAlbum(null, { trackIds: tracks.map((t) => t.id) }); } }];
}

function upgradeItems(a: Album): MenuItem[] {
  const from = upgradeSources();
  return from.length ? [{ label: `Upgrade from ${from.join(' or ')}`, action: () => { app.notify(`Looking for “${a.title}” on ${from.join(' and ')}…`); upgradeAlbum(a.id); } }] : [];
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
    { label: 'Find in', submenu: findIn(`${a.artist} ${a.title}`, 'albums') },
    { label: `Find ${a.artist} in`, submenu: findIn(a.artist, 'artists') },
    { separator: true },
    { label: 'Find album art…', action: () => (app.dialog = { kind: 'art', album: a }) },
    { label: 'Edit album info…', action: async () => (app.dialog = { kind: 'tags', tracks: await albumTracks(a), auto: false }) },
    { label: 'Auto tag album…', action: async () => (app.dialog = { kind: 'tags', tracks: await albumTracks(a), auto: true }) },
    { separator: true },
    ...upgradeItems(a),
    { separator: true },
    { label: 'Delete album…', danger: true, action: async () => { if ((await deleteAlbum(a)) && app.route.page === 'album' && app.route.id === a.id) app.back(); } },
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
  items.push({ label: 'Find in', submenu: findIn(`${joinArtists(t.artists)} ${t.title}`, 'songs', { from: 'yt' }) });
  items.push(...linkItems(ytWatchUrl(t.videoId), 'Open on music.youtube.com'));
  return items;
}

export function ytAlbumMenu(a: YtAlbum): MenuItem[] {
  const items: MenuItem[] = [
    { label: 'Open album', action: () => app.navigate({ page: 'ytAlbum', id: a.browseId }) },
    { label: 'Download album', action: () => downloadAlbum(a.browseId, a.title) },
  ];
  const artist = a.artists.find((x) => x.id);
  if (artist) items.push({ label: `Go to ${joinArtists(a.artists)}`, action: () => app.navigate({ page: 'ytArtist', id: artist.id }) });
  items.push({ separator: true }, { label: 'Find in', submenu: findIn(`${joinArtists(a.artists)} ${a.title}`, 'albums', { from: 'yt' }) });
  items.push(...linkItems(ytBrowseUrl(a.browseId), 'Open on music.youtube.com'));
  return items;
}
