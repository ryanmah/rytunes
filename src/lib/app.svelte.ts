// Shared UI state: navigation, library data, the player snapshot and backdrop colours.
import { api, events, type Album, type LibraryInfo, type PlayerState } from './api';

export type Route =
  | { page: 'albums' }
  | { page: 'album'; id: string }
  | { page: 'settings' }
  | { page: 'placeholder'; name: string };

const WARM = { primary: '#c25a1e', secondary: '#7a1e3a' };

class AppStore {
  route = $state<Route>({ page: 'albums' });
  history: Route[] = [];
  future: Route[] = [];
  canBack = $state(false);
  canForward = $state(false);

  search = $state('');
  albums = $state<Album[]>([]);
  info = $state<LibraryInfo | null>(null);
  scan = $state<{ done: number; total: number } | null>(null);
  scanMessage = $state<string | null>(null);

  player = $state<PlayerState>({
    queue: [], index: null, playing: false, positionMs: 0, durationMs: 0,
    volume: 0.8, shuffle: false, repeat: 'off', error: null,
  });
  queueOpen = $state(false);
  sidebarCollapsed = $state(localStorage.getItem('sidebarCollapsed') === '1');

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

  /** Tints the page with colours from an album cover, or the warm default. */
  async tintFromAlbum(id: string | null) {
    if (!id) { this.backdrop = WARM; return; }
    try { this.backdrop = (await api.albumPalette(id)) ?? WARM; } catch { this.backdrop = WARM; }
  }
  resetTint() { this.backdrop = WARM; }

  async refresh() {
    [this.info, this.albums] = await Promise.all([api.libraryInfo(), api.albums()]);
  }

  async init() {
    await events.playerState((s) => (this.player = s));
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
