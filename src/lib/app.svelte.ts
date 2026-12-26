// Shared UI state: navigation, library data, the player snapshot, favourites,
// menus/prompts and backdrop colours.
import { api, events, type Album, type AddonInfo, type YtAccount, type DlItem, type SyncProgress, type SyncReport, type LibraryInfo, type PlayerState, type Playlist, type AiPlaylist, type SmartKind, type Track, type YtSearch } from './api';

export type Route =
  | { page: 'home' }
  | { page: 'search'; q: string }
  | { page: 'radio' }
  | { page: 'podcasts' }
  | { page: 'podcast'; id: number }
  | { page: 'savedPodcasts' }
  | { page: 'devices' }
  | { page: 'assistant' }
  | { page: 'mvp' }
  | { page: 'addon'; id: string; browse?: string; q?: string }
  | { page: 'albums'; q?: string }
  | { page: 'album'; id: string }
  | { page: 'tracks'; q?: string }
  | { page: 'artists'; name?: string }
  | { page: 'artist'; name: string }
  | { page: 'nowPlaying'; tab?: 'lyrics' | 'next' | 'album' }
  | { page: 'playlists'; id?: number; ai?: number }
  | { page: 'smart'; kind: SmartKind }
  | { page: 'yt'; q?: string; tab?: 'songs' | 'albums' | 'artists' }
  | { page: 'ytAlbum'; id: string }
  | { page: 'ytArtist'; id: string }
  | { page: 'ytPlaylist'; id: string }
  | { page: 'settings'; section?: 'youtube' | 'podcasts' }
  | { page: 'placeholder'; name: string };

export const smartNames: Record<SmartKind, string> = {
  newest: 'Newest tracks',
  mostPlayed: 'Most played',
  neverPlayed: 'Never played',
  favourites: 'Favourite tracks',
};

/** mVP, while it's open: the player bar shows and controls it instead of the music. */
export interface MvpBar {
  title: string; artist: string; thumbnail: string;
  playing: boolean; positionMs: number; durationMs: number;
  toggle: () => void; next: () => void; previous: () => void; seek: (ms: number) => void;
}

export type MenuItem =
  | { separator: true }
  | { label: string; action?: () => void; disabled?: boolean; danger?: boolean; submenu?: MenuItem[] };

const WARM = { primary: '#c25a1e', secondary: '#7a1e3a' };

class AppStore {
  route = $state<Route>({ page: 'home' });
  addons = $state<AddonInfo[]>([]);
  /** The Claude assistant addon is on: shows the Assistant page in the sidebar. */
  assistantOn = $state(false);
  async loadAssistantOn() { try { this.assistantOn = (await api.mcpStatus()).enabled; } catch { /* ignore */ } }
  /** Files being copied in after a drop. */
  importing = $state<{ done: number; total: number; current: string | null } | null>(null);
  async importPaths(paths: string[]) {
    try {
      const n = await api.importPaths(paths);
      this.importing = { done: 0, total: n, current: null };
    } catch (e) { this.notify(String(e)); }
  }
  /** The signed-in YouTube Music account; undefined until checked. */
  ytAccount = $state<YtAccount | null | undefined>(undefined);
  ytAccountError = $state<string | null>(null);
  async checkYtAccount() {
    try { this.ytAccount = await api.ytAccount(); this.ytAccountError = null; }
    catch (e) { this.ytAccount = null; this.ytAccountError = String(e); }
  }
  history: Route[] = [];
  future: Route[] = [];
  canBack = $state(false);
  canForward = $state(false);
  scroller = $state<HTMLElement | null>(null);

  search = $state('');
  albums = $state<Album[]>([]);
  playlists = $state<Playlist[]>([]);
  aiPlaylists = $state<AiPlaylist[]>([]);
  /** Keep playing similar music when the queue runs out. */
  autoplay = $state(false);
  /** Bumped per album when its cover changes. */
  coverRevs = $state<Record<string, number>>({});
  info = $state<LibraryInfo | null>(null);
  scan = $state<{ done: number; total: number } | null>(null);
  scanMessage = $state<string | null>(null);
  /** Bumped when the library or play counts change, so pages reload. */
  version = $state(0);

  mvp = $state<MvpBar | null>(null);
  /** Set up ryTunes (yt-dlp, Deno, ffmpeg) is open. */
  setupOpen = $state(false);
  player = $state<PlayerState>({
    queue: [], index: null, playing: false, positionMs: 0, durationMs: 0,
    volume: 0.8, shuffle: false, repeat: 'off', error: null, loading: false,
  });

  /** YouTube Music: search results by query, downloads, and which videos are already in the library. */
  ytResults = $state<Record<string, YtSearch>>({});
  downloads = $state<DlItem[]>([]);
  ytInLibrary = $state<Set<string>>(new Set());
  showDownloads = $state(localStorage.getItem('yt.showDownloads') !== '0');
  /** YouTube Music downloads still going (addon songs count only in the Downloads button). */
  get activeDownloads() { return this.downloads.filter((d) => !d.source && (d.status === 'queued' || d.status === 'downloading')).length; }
  dlStatus(videoId: string): DlItem | undefined { return this.downloads.find((d) => d.videoId === videoId); }
  toggleDownloads() {
    this.showDownloads = !this.showDownloads;
    localStorage.setItem('yt.showDownloads', this.showDownloads ? '1' : '0');
  }
  queueOpen = $state(false);
  /** Device sync in progress (root of the device being synced) and the last result. */
  syncing = $state<{ root: string; id?: string; progress: SyncProgress | null } | null>(null);
  syncResult = $state<{ root: string; id?: string; report: SyncReport | null; error: string | null } | null>(null);
  /** Download progress while an NTS episode is being fetched before it plays. */
  loadingPercent = $state<number | null>(null);
  /** Pinned NTS shows (shortcuts at the top of Radio). */
  pinnedShows = $state<{ alias: string; name: string; image: string }[]>(JSON.parse(localStorage.getItem('nts.pinned') ?? '[]'));
  isPinned(alias: string) { return this.pinnedShows.some((p) => p.alias === alias); }
  togglePin(show: { alias: string; name: string; image: string }) {
    this.pinnedShows = this.isPinned(show.alias)
      ? this.pinnedShows.filter((p) => p.alias !== show.alias)
      : [...this.pinnedShows, { alias: show.alias, name: show.name, image: show.image }];
    localStorage.setItem('nts.pinned', JSON.stringify(this.pinnedShows));
  }
  sidebarCollapsed = $state(localStorage.getItem('sidebarCollapsed') === '1');

  /** Favourite changes made this session, layered over the values tracks were loaded with. */
  favs = $state<Record<number, boolean>>({});

  menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  /** Edit info / Auto tag (tracks) and Find album art (album) dialogs. */
  dialog = $state<{ kind: 'tags'; tracks: Track[]; auto: boolean } | { kind: 'art'; album: Album } | null>(null);
  prompt = $state<{ title: string; value: string; ok: string; resolve: (v: string | null) => void } | null>(null);
  toast = $state<string | null>(null);
  private toastTimer = 0;

  backdrop = $state(WARM);

  get current() {
    const p = this.player;
    return p.index != null ? p.queue[p.index] ?? null : null;
  }

  navigate(r: Route) {
    if (JSON.stringify(r) === JSON.stringify(this.route)) return;
    this.history.push(this.route);
    this.future = [];
    this.route = r;
    this.sync();
  }
  /** Replace the current route without adding history (e.g. picking an artist in the split view). */
  replace(r: Route) { this.route = r; }
  back() {
    const r = this.history.pop();
    if (!r) return;
    this.future.push(this.route);
    this.route = r;
    this.sync();
  }
  forward() {
    const r = this.future.pop();
    if (!r) return;
    this.history.push(this.route);
    this.route = r;
    this.sync();
  }
  private sync() {
    this.canBack = this.history.length > 0;
    this.canForward = this.future.length > 0;
  }

  toggleSidebar() {
    this.sidebarCollapsed = !this.sidebarCollapsed;
    localStorage.setItem('sidebarCollapsed', this.sidebarCollapsed ? '1' : '0');
  }

  isFav(t: Track) { return this.favs[t.id] ?? t.favourite; }
  async setFav(tracks: Track[], on: boolean) {
    for (const t of tracks) {
      this.favs[t.id] = on;
      await api.setFavourite(t.id, on);
    }
    this.version++;
  }

  openMenu(e: MouseEvent, items: MenuItem[]) {
    e.preventDefault();
    e.stopPropagation();
    this.menu = { x: e.clientX, y: e.clientY, items };
  }
  ask(title: string, value = '', ok = 'Save'): Promise<string | null> {
    return new Promise((resolve) => (this.prompt = { title, value, ok, resolve }));
  }
  notify(msg: string) {
    this.toast = msg;
    clearTimeout(this.toastTimer);
    this.toastTimer = window.setTimeout(() => (this.toast = null), msg.length > 60 ? 5000 : 2600);
  }

  /** Tints the page with colours from an album cover, or the warm default. */
  async tintFromAlbum(id: string | null) {
    if (!id) { this.backdrop = WARM; return; }
    try { this.backdrop = (await api.albumPalette(id)) ?? WARM; } catch { this.backdrop = WARM; }
  }
  resetTint() { this.backdrop = WARM; }

  async refresh() {
    const [info, albums, playlists, ai, ids] = await Promise.all([api.libraryInfo(), api.albums(), api.playlists(), api.aiPlaylists(), api.libraryYoutubeIds()]);
    this.info = info; this.albums = albums; this.playlists = playlists; this.aiPlaylists = ai; this.ytInLibrary = new Set(ids);
    this.version++;
  }
  private refreshTimer = 0;
  /** Coalesces bursts of library changes (several downloads finishing) into one refresh. */
  refreshSoon() {
    clearTimeout(this.refreshTimer);
    this.refreshTimer = window.setTimeout(() => this.refresh(), 400);
  }
  async refreshPlaylists() {
    [this.playlists, this.aiPlaylists] = await Promise.all([api.playlists(), api.aiPlaylists()]);
    this.version++;
  }

  async loadAddons() {
    try { this.addons = await api.addonsList(); } catch (e) { console.warn(e); }
  }
  /** Where a radio or addon queue entry came from. */
  /** The page an "addon:<addon>:<browse>" link opens. */
  linkRoute(link: string): Route {
    const m = link.match(/^addon:([^:]+):(.*)$/);
    return m ? (m[2] ? { page: 'addon', id: m[1], browse: m[2] } : { page: 'addon', id: m[1] }) : { page: 'radio' };
  }
  sourceRoute(t: Track): Route {
    const m = t.albumId.match(/^addon:([^:]+):(.*)$/);
    if (m) return m[2] ? { page: 'addon', id: m[1], browse: m[2] } : { page: 'addon', id: m[1] };
    return { page: 'radio' };
  }
  addon(id: string) {
    return this.addons.find((a) => a.manifest.id === id);
  }

  async init() {
    await events.playerState((s) => {
      if (!s.loading) this.loadingPercent = null;
      this.player = s;
    });
    await events.playerLoading((p) => (this.loadingPercent = p));
    await events.notify((m) => this.notify(m));
    await events.syncProgress((p) => { if (this.syncing) this.syncing.progress = p; });
    await events.syncDone((d) => {
      this.syncing = null;
      this.syncResult = d;
      if (d.error) this.notify(d.error);
      else if (d.report) this.notify(d.report.cancelled ? 'Sync stopped' : `Synced: ${d.report.copied} copied, ${d.report.removed} removed`);
    });
    this.loadAddons();
    this.loadAssistantOn();
    await events.importProgress((p) => (this.importing = p));
    await events.importDone((r) => {
      this.importing = null;
      const parts = [`Added ${r.added} ${r.added === 1 ? 'song' : 'songs'}`];
      if (r.skipped) parts.push(`${r.skipped} already in your library`);
      if (r.failed.length) { parts.push(`${r.failed.length} couldn't be read`); console.warn(r.failed); }
      this.notify(parts.join(', '));
      this.refreshSoon();
    });
    this.checkYtAccount();
    await events.trackPlayed(() => this.version++);
    await events.coverChanged((id) => { this.coverRevs = { ...this.coverRevs, [id]: (this.coverRevs[id] ?? 0) + 1 }; });
    await events.ytDownloads((items) => (this.downloads = items));
    await events.libraryChanged(() => this.refreshSoon());
    this.downloads = await api.ytDownloads();
    await events.scanProgress((p) => (this.scan = p));
    await events.scanDone(async (d) => {
      this.scan = null;
      if (d.error) this.scanMessage = `Scan failed: ${d.error}`;
      else if (d.report) {
        const r = d.report;
        this.scanMessage = `Scanned ${r.scanned} files · ${r.addedOrUpdated} new or changed · ${r.removed} removed${r.failed ? ` · ${r.failed} unreadable` : ''}`;
      }
      await this.refresh();
    });
    this.player = await api.playerState();
    await this.refresh();
  }
}

export const app = new AppStore();
