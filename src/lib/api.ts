// Typed wrappers around the Rust commands and events.
import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export interface Track {
  id: number; path: string; title: string; artist: string; album: string; albumArtist: string;
  year: number | null; trackNo: number | null; discNo: number | null; durationMs: number;
  format: string; sampleRate: number | null; bitrate: number | null; addedAt: number; albumId: string;
}
export interface Album {
  id: string; title: string; artist: string; year: number | null; format: string; lossless: boolean;
  trackCount: number; durationMs: number; addedAt: number; coverTrackId: number;
}
export interface Stats { albums: number; tracks: number; durationMs: number }
export interface LibraryInfo { folder: string | null; stats: Stats; scanning: boolean }
export interface Palette { primary: string; secondary: string }
export type Repeat = 'off' | 'all' | 'one';
export interface PlayerState {
  queue: Track[]; index: number | null; playing: boolean; positionMs: number; durationMs: number;
  volume: number; shuffle: boolean; repeat: Repeat; error: string | null;
}
export interface ScanReport { scanned: number; addedOrUpdated: number; removed: number; failed: number }

export const api = {
  libraryInfo: () => invoke<LibraryInfo>('library_info'),
  setLibraryFolder: (path: string) => invoke<void>('set_library_folder', { path }),
  rescan: () => invoke<void>('rescan'),
  albums: () => invoke<Album[]>('albums'),
  album: (id: string) => invoke<{ album: Album; tracks: Track[] }>('album', { id }),
  albumPalette: (id: string) => invoke<Palette | null>('album_palette', { id }),
  playAlbum: (id: string, start?: number, shuffle?: boolean) => invoke<void>('play_album', { id, start, shuffle }),
  playerState: () => invoke<PlayerState>('player_state'),
  togglePause: () => invoke<void>('toggle_pause'),
  next: () => invoke<void>('next_track'),
  previous: () => invoke<void>('previous_track'),
  playIndex: (index: number) => invoke<void>('play_index', { index }),
  seek: (ms: number) => invoke<void>('seek', { ms: Math.max(0, Math.round(ms)) }),
  setVolume: (volume: number) => invoke<void>('set_volume', { volume }),
  setShuffle: (on: boolean) => invoke<void>('set_shuffle', { on }),
  setRepeat: (mode: Repeat) => invoke<void>('set_repeat', { mode }),
};

export const events = {
  playerState: (f: (s: PlayerState) => void): Promise<UnlistenFn> => listen<PlayerState>('player-state', (e) => f(e.payload)),
  scanProgress: (f: (p: { done: number; total: number }) => void) => listen<{ done: number; total: number }>('scan-progress', (e) => f(e.payload)),
  scanDone: (f: (p: { report: ScanReport | null; error: string | null }) => void) => listen<{ report: ScanReport | null; error: string | null }>('scan-done', (e) => f(e.payload)),
};

/** URL of an album's cover served by the Rust `cover://` protocol. */
export const coverUrl = (albumId: string) => convertFileSrc(albumId, 'cover');

export function fmtTime(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(sec).padStart(2, '0')}` : `${m}:${String(sec).padStart(2, '0')}`;
}

/** "3 hr 30 min" / "39 min" */
export function fmtLong(ms: number): string {
  const min = Math.round(ms / 60000);
  const h = Math.floor(min / 60), m = min % 60;
  return h ? `${h} hr ${m} min` : `${m} min`;
}

export function quality(t: Pick<Track, 'format' | 'sampleRate'>): string {
  const sr = t.sampleRate ? ` · ${(t.sampleRate / 1000).toLocaleString(undefined, { maximumFractionDigits: 1 })} kHz` : '';
  return `${t.format}${sr}`;
}
