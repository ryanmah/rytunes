import { api, type Album, type Track } from './api';

/** Every track by an album artist, album by album (oldest first). */
export async function artistTracks(albums: Album[]): Promise<Track[]> {
  const all = await Promise.all(albums.map((a) => api.album(a.id)));
  return all.flatMap((d) => d.tracks);
}
