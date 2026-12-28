// Sidebar pages' data, loaded in the background at start-up and kept fresh,
// so a page opens already filled in. A page shows the cached copy at once and
// asks for a fresh one behind it (two requests for the same thing share one).
import { untrack } from 'svelte';
import { api, type SmartKind } from './api';
import { app } from './app.svelte';
import { radio, homeCountry } from './radio.svelte';

/** Every page's data, by key. */
export const pageData = {
  home: () => pre.load('home', api.home),
  newReleases: () => pre.load('newReleases', api.newReleases),
  tracks: () => pre.load('tracks', api.allTracks),
  artists: () => pre.load('artists', api.artists),
  smart: (k: SmartKind) => pre.load(`smart:${k}`, () => api.smart(k)),
  playlist: (id: number) => pre.load(`playlist:${id}`, () => api.playlistTracks(id)),
  aiPlaylist: (id: number) => pre.load(`ai:${id}`, () => api.aiPlaylistTracks(id)),
  podcasts: () => pre.load('podcasts', () => Promise.all([api.podcasts(), api.podcastLatest()])),
  savedPodcasts: () => pre.load('savedPodcasts', () => Promise.all([api.podcasts(), api.podcastDownloads()])),
  devices: () => pre.load('devices', () => Promise.all([api.deviceDrives(), api.deviceList()])),
  radioCategories: (maxAge = HOUR) => pre.fresh('radioCategories', api.radioCategories, maxAge),
  radioDiscover: (maxAge = 30 * MIN) => pre.fresh('radioDiscover', () => api.radioDiscover(homeCountry()), maxAge),
  ytHome: (refresh = false) => refresh ? pre.load('ytHome', () => api.ytHome(true), true) : pre.fresh('ytHome', () => api.ytHome(false), HOUR),
  ytLibrary: (maxAge = 15 * MIN) => pre.fresh('ytLibrary', api.ytLibraryPlaylists, maxAge),
  addon: (id: string, browse = '') => pre.load(`addon:${id}:${browse}`, () => api.addonPage(id, browse ? 'browse' : 'home', browse)),
};

const MIN = 60_000;
const HOUR = 60 * MIN;

class Precache {
  // Raw: big track lists stay plain arrays; pages copy what they show.
  private data = $state.raw<Record<string, unknown>>({});
  private at: Record<string, number> = {};
  private inflight: Record<string, Promise<unknown>> = {};

  /** The cached copy, if any. Untracked, so a page's effect doesn't re-run on every cache update. */
  peek<T>(key: string): T | undefined { return untrack(() => this.data[key]) as T | undefined; }

  /** Fetch now and keep it. A fetch already going is shared, unless `force`. */
  load<T>(key: string, fn: () => Promise<T>, force = false): Promise<T> {
    const going = this.inflight[key];
    if (going && !force) return going as Promise<T>;
    const p = fn().then((v) => {
      if (this.inflight[key] === p) { this.data = { ...this.data, [key]: v }; this.at[key] = Date.now(); }
      return v;
    }).finally(() => { if (this.inflight[key] === p) delete this.inflight[key]; });
    this.inflight[key] = p;
    return p;
  }

  /** The cached copy if it's younger than `maxAge` ms, otherwise a fresh one. */
  fresh<T>(key: string, fn: () => Promise<T>, maxAge: number): Promise<T> {
    if (key in this.data && Date.now() - (this.at[key] ?? 0) < maxAge) return Promise.resolve(this.data[key] as T);
    return this.load(key, fn);
  }

  // ---- Background loading ----

  private started = false;
  /** Library pages: cheap, local. */
  private warmLibrary() {
    const quiet = (p: Promise<unknown>) => p.catch((e) => console.warn('precache', e));
    for (const p of [pageData.home(), pageData.newReleases(), pageData.tracks(), pageData.artists(), pageData.podcasts(), pageData.savedPodcasts(), pageData.devices()]) quiet(p);
    for (const k of ['newest', 'mostPlayed', 'neverPlayed', 'favourites'] as SmartKind[]) quiet(pageData.smart(k));
    for (const p of app.playlists.slice(0, 50)) quiet(pageData.playlist(p.id));
    for (const p of app.aiPlaylists.slice(0, 20)) quiet(pageData.aiPlaylist(p.id));
  }
  /** Online pages: one after another, so start-up isn't a burst of requests. */
  private async warmOnline(refresh: boolean) {
    const steps: (() => Promise<unknown>)[] = [
      () => radio.load(),
      () => pageData.radioCategories(refresh ? 0 : HOUR),
      () => pageData.radioDiscover(refresh ? 0 : 30 * MIN),
      () => pageData.ytHome(),
      ...(app.ytAccount ? [() => pageData.ytLibrary(refresh ? 0 : 15 * MIN)] : []),
      ...app.addons.filter((a) => a.enabled && a.manifest.kind !== 'builtin').map((a) => () => pageData.addon(a.manifest.id)),
    ];
    for (const s of steps) {
      try { await s(); } catch (e) { console.warn('precache', e); }
    }
  }

  /** Called once the library has loaded: fill everything in, then keep it fresh. */
  start() {
    if (this.started) return;
    this.started = true;
    this.warmLibrary();
    // Library pages again a few seconds after the library changes (or a song is played).
    let timer = 0, online = 0;
    let first = true;
    $effect.root(() => {
      $effect(() => {
        app.version;
        if (first) { first = false; return; }
        clearTimeout(timer);
        timer = window.setTimeout(() => untrack(() => this.warmLibrary()), 4000);
      });
      // Online pages shortly after start-up (the first page and the YouTube
      // account check go first), and again when an addon is turned on or
      // YouTube Music is signed in to.
      $effect(() => {
        app.addons; app.ytAccount;
        clearTimeout(online);
        online = window.setTimeout(() => untrack(() => this.warmOnline(false)), 1500);
      });
    });
    // And everything every 10 minutes.
    setInterval(() => { this.warmLibrary(); this.warmOnline(true); }, 10 * MIN);
  }
}

export const pre = new Precache();
