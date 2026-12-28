// Typed wrappers around the Rust commands and events.
import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export interface Track {
  id: number; path: string; title: string; artist: string; album: string; albumArtist: string;
  year: number | null; trackNo: number | null; discNo: number | null; durationMs: number;
  format: string; sampleRate: number | null; bitrate: number | null; addedAt: number; albumId: string;
  playCount: number; lastPlayed: number | null; favourite: boolean;
  youtubeId: string | null; artUrl?: string;
  /** A streaming addon song's artist page: "addon:<addon>:<browse>". */
  artistLink?: string;
}
export interface ArtistSummary { name: string; albumCount: number; trackCount: number; durationMs: number; coverAlbumId: string }
export interface Playlist { id: number; name: string; trackCount: number; durationMs: number; coverAlbumId: string | null }
/** A playlist Claude made: kept apart from yours; its YouTube songs stream until you keep it. */
export interface AiPlaylist { id: number; name: string; note: string; trackCount: number; createdAt: number }
export interface RemoveReport { removed: number; failed: string[] }
export interface ApplyReport { retagged: number; removed: number; failed: string[] }
export interface ProposalTrack {
  libraryId: number; title: string; artist: string; albumArtist: string; album: string; year: number | null;
  trackNo: number | null; durationSec: number; format: string; bitrateKbps: number | null; file: string | null; fromYoutube: boolean;
}
export interface ProposalChange { kind: 'retag' | 'remove'; trackIds: number[]; set?: Record<string, string | number>; reason: string; tracks: ProposalTrack[] }
export interface TagSet { title?: string; artist?: string; albumArtist?: string; album?: string; year?: number; trackNo?: number; discNo?: number }
export interface TagCandidate { title: string; artist: string; albumArtist: string; album: string; year: number | null; trackNo: number | null; discNo: number | null; releaseType: string; score: number; lengthSec: number | null; cover: string }
export interface ArtCandidate { source: string; url: string; title: string; artist: string; year: string | null }
export interface CleanupProposal { id: number; createdAt: number; status: 'open' | 'applied' | 'dismissed'; body: { title: string; changes: ProposalChange[] } }
export type SmartKind = 'newest' | 'mostPlayed' | 'neverPlayed' | 'favourites';
export interface Lyrics { synced: boolean; lines: { timeMs: number | null; text: string }[]; source: string }
export interface TrackDetails { bitDepth: number | null; channels: number | null; fileSize: number }
export interface Album {
  id: string; title: string; artist: string; year: number | null; format: string; lossless: boolean;
  trackCount: number; durationMs: number; addedAt: number; coverTrackId: number; fromYoutube: boolean;
}
export interface Stats { albums: number; tracks: number; durationMs: number }
export interface LibraryInfo { folder: string | null; stats: Stats; scanning: boolean }
export interface Palette { primary: string; secondary: string }
export type Repeat = 'off' | 'all' | 'one';
export interface PlayerState {
  queue: Track[]; index: number | null; playing: boolean; positionMs: number; durationMs: number;
  volume: number; shuffle: boolean; repeat: Repeat; error: string | null; loading: boolean;
}

// ---- YouTube Music ----------------------------------------------------------
export interface YtArtist { name: string; id: string }
export interface YtTrack {
  videoId: string; title: string; artists: YtArtist[]; album: string; albumId: string;
  durationSec: number; year: number | null; trackNo: number | null; thumbnail: string; available: boolean;
}
export interface YtAlbum { browseId: string; title: string; kind: string; artists: YtArtist[]; year: number | null; thumbnail: string; tracks: YtTrack[] }
export interface YtArtistResult { browseId: string; name: string; thumbnail: string }
export interface YtArtistPage { name: string; thumbnail: string; albums: YtAlbum[] }
export interface YtSearch { songs: YtTrack[]; albums: YtAlbum[]; artists: YtArtistResult[] }
export type DlStatus = 'queued' | 'downloading' | 'done' | 'skipped' | 'failed';
export interface DlItem {
  videoId: string; title: string; artist: string; album: string; thumbnail: string;
  status: DlStatus; progress: number; error: string | null; path: string | null;
  /** Where it's from when it isn't YouTube Music ("Qobuz", "Qobuz upgrade"). */
  source?: string;
  /** What a finished entry says instead of Added / Had it ("Upgraded"). */
  note?: string;
  /** A line under the title once finished ("128 kbps → 24-bit/96 kHz"). */
  detail?: string;
}
export interface YtSettings {
  format: 'm4a' | 'opus' | 'mp3'; cookiesFromBrowser: string; ytdlpPath: string; downloadDir: string;
  embedCover: boolean; saveCoverFile: boolean;
}
export interface YtStatus { ytdlp: string | null; version: string | null; ffmpeg: string | null; jsRuntime: string | null }
export interface RecArtist { artist: YtArtistResult; because: string }
export interface YtHome {
  generatedAt: number; seeds: string[]; newFromYourArtists: YtAlbum[]; artistsForYou: RecArtist[];
  newForYou: YtAlbum[]; newReleases: YtAlbum[];
}

// ---- Radio (NTS) ---------------------------------------------------------------
export interface NtsSlot { title: string; start: string; end: string; showAlias: string; episodeAlias: string; image: string; genres: string[]; location: string; description: string }
export interface NtsChannel { channel: string; streamUrl: string; now: NtsSlot; next: NtsSlot[] }
export interface NtsMixtape { alias: string; title: string; subtitle: string; description: string; streamUrl: string; image: string }
export interface YtAccount { name: string; handle: string; photo: string }
export interface YtPlaylistCard { browseId: string; title: string; subtitle: string; thumbnail: string }
export interface AddonSettingField { key: string; label: string; type: 'text' | 'password' | 'select'; placeholder: string; help: string; options: string[] }
export interface AddonManifest {
  id: string; name: string; description: string; version: string; icon: string; searchHint: string; capabilities: string[]; protocol: number; endpoint: string; builtin: boolean;
  kind: string; settings: AddonSettingField[]; actions: { id: string; label: string }[]; help: string; links: { label: string; url: string }[];
}
export interface AddonMeta { artist: string; album: string; albumArtist: string; durationMs: number; trackNo: number | null; discNo: number | null; year: number | null; isrc: string }
export interface AddonInfo { manifest: AddonManifest; enabled: boolean; manifestUrl: string }
export interface AddonItem { id: string; title: string; subtitle: string; description: string; image: string; date: string; duration: number; tags: string[]; live: boolean; play: { url: string; via: string } | null; browse: string | null; meta?: AddonMeta | null; download?: boolean; albumBrowse?: string | null; artistBrowse?: string | null; link?: string | null; subtitleLinks?: { text: string; browse: string }[] }
export interface AddonSection { title: string; layout: 'live' | 'cards' | 'rows'; items: AddonItem[]; more: string | null; moreLabel: string | null }
export interface AddonPage { title: string; subtitle: string; description: string; image: string; sections: AddonSection[]; downloadable?: boolean; subtitleLinks?: { text: string; browse: string }[] }
export interface Station { uuid: string; name: string; url: string; favicon: string; homepage: string; tags: string[]; country: string; countryCode: string; codec: string; bitrate: number; votes: number; clicks: number }
export interface RadioHome { presets: Station[]; recent: Station[] }
export interface RadioDiscover { tags: string[]; forYou: Station[]; local: Station[]; world: Station[] }
export interface NtsShow { alias: string; name: string; description: string; image: string; genres: string[]; location: string; frequency: string }
export interface NtsEpisode { alias: string; showAlias: string; name: string; broadcast: string; image: string; genres: string[]; description: string; audioUrl: string | null; source: string }
export interface NtsSearch { shows: NtsShow[]; episodes: NtsEpisode[] }
export interface NtsEpisodePage { episodes: NtsEpisode[]; total: number; offset: number }
// ---- Podcasts -------------------------------------------------------------------
export interface ShowSettings { autoDownload?: boolean | null; keep?: number | null; deletePlayed?: string | null; skipIntroSec: number; sync?: boolean | null }
export interface PodcastSettings { refreshHours: number; autoDownload: boolean; keep: number; deletePlayed: 'now' | 'day' | 'week' | 'never' }
export interface Podcast { id: number; feedUrl: string; title: string; author: string; image: string; description: string; episodeCount: number; unplayed: number; latest: number; downloaded: number; settings: ShowSettings }
export interface PodcastEpisode {
  id: number; podcastId: number; podcastTitle: string; title: string; published: number; durationSec: number;
  audioUrl: string; image: string; description: string; positionMs: number; played: boolean;
  downloadPath: string | null; downloadKind: 'auto' | 'manual' | null; playedAt: number;
}
export interface PodcastDownloadEvent { id: number; done: number; total: number; state: 'queued' | 'downloading' | 'done' | 'failed'; error: string | null }
export interface PodcastResult { title: string; author: string; image: string; feedUrl: string; genre: string }

// ---- Devices ------------------------------------------------------------------------
export interface Drive { name: string; mount: string; total: number; available: number; removable: boolean; deviceId: string | null }
export interface DeviceConfig {
  root: string; name: string; musicDir: string; mode: 'all' | 'playlists'; playlists: number[];
  deleteRemoved: boolean; writePlaylists: boolean; podcasts: boolean; ipodDatabase: boolean; lastSync: number; id: string;
}
export interface SyncPlan { tracks: number; bytesTotal: number; toCopy: number; bytesToCopy: number; toRemove: number; bytesToRemove: number; free: number | null; playlists: number; episodes: number }
export interface SyncProgress { done: number; total: number; bytesDone: number; bytesTotal: number; current: string }
export interface SyncReport { copied: number; skipped: number; removed: number; playlists: number; failed: string[]; cancelled: boolean }

/** A recent or upcoming album or EP by an artist you listen to (MusicBrainz). */
export interface NewRelease { id: string; title: string; artist: string; kind: string; date: string; cover: string; why: string }
export interface HomeData { recentlyAdded: Album[]; recentlyPlayed: Album[]; recentTracks: Track[] }
export interface Suggestion { kind: 'artist' | 'album' | 'track'; text: string; detail: string; id: string }
export interface LibrarySearch { albums: Album[]; artists: ArtistSummary[]; tracks: Track[] }

export const joinArtists = (a: YtArtist[]) => a.map((x) => x.name).join(', ');
export const ytWatchUrl = (videoId: string) => `https://music.youtube.com/watch?v=${videoId}`;
export const ytBrowseUrl = (id: string) => `https://music.youtube.com/${id.startsWith('MPRE') ? 'browse' : 'channel'}/${id}`;
export interface ScanReport { scanned: number; addedOrUpdated: number; removed: number; failed: number }

export const api = {
  libraryInfo: () => invoke<LibraryInfo>('library_info'),
  newReleases: () => invoke<NewRelease[]>('new_releases'),
  setLibraryFolder: (path: string) => invoke<void>('set_library_folder', { path }),
  rescan: () => invoke<void>('rescan'),
  albums: () => invoke<Album[]>('albums'),
  album: (id: string) => invoke<{ album: Album; tracks: Track[] }>('album', { id }),
  albumPalette: (id: string) => invoke<Palette | null>('album_palette', { id }),
  playAlbum: (id: string, start?: number, shuffle?: boolean) => invoke<void>('play_album', { id, start, shuffle }),
  allTracks: () => invoke<Track[]>('all_tracks'),
  artists: () => invoke<ArtistSummary[]>('artists'),
  artist: (name: string) => invoke<{ artist: ArtistSummary; albums: Album[]; appearsOn: Album[]; topTracks: Track[] }>('artist', { name }),
  home: () => invoke<HomeData>('home'),
  searchSuggestions: (query: string) => invoke<Suggestion[]>('search_suggestions', { query }),
  searchLibrary: (query: string) => invoke<LibrarySearch>('search_library', { query }),
  ytHome: (refresh = false) => invoke<YtHome>('yt_home', { refresh }),
  ntsLive: () => invoke<NtsChannel[]>('nts_live'),
  ntsMixtapes: () => invoke<NtsMixtape[]>('nts_mixtapes'),
  updateCheck: () => invoke<UpdateCheck>('update_check'),
  updateInstall: () => invoke<string>('update_install'),
  ntsSearch: (query: string) => invoke<NtsSearch>('nts_search', { query }),
  ntsShows: (refresh = false) => invoke<NtsShow[]>('nts_shows', { refresh }),
  ntsShow: (alias: string) => invoke<NtsShow>('nts_show', { alias }),
  ntsEpisodes: (alias: string, offset = 0) => invoke<NtsEpisodePage>('nts_episodes', { alias, offset }),
  assistantSetup: () => invoke<AssistantSetup>('assistant_setup'),
  assistantConfigure: (engine: string | null, apiKey: string | null) => invoke<AssistantSetup>('assistant_configure', { engine, apiKey }),
  assistantAsk: (prompt: string, turn: number) => invoke<void>('assistant_ask', { prompt, turn }),
  assistantReset: () => invoke<void>('assistant_reset'),
  mcpStatus: () => invoke<{ enabled: boolean; running: boolean; command: string | null; claudeDesktopConfig: string | null; claudeDesktopConfigured: boolean }>('mcp_status'),
  mcpSetEnabled: (enabled: boolean) => invoke<void>('mcp_set_enabled', { enabled }),
  mcpAddToClaudeDesktop: () => invoke<string>('mcp_add_to_claude_desktop'),
  logFile: () => invoke<string | null>('log_file'),
  importPaths: (paths: string[]) => invoke<number>('import_paths', { paths }),
  ytRetry: (videoIds: string[]) => invoke<number>('yt_retry', { videoIds }),
  ytAccount: () => invoke<YtAccount | null>('yt_account'),
  ytSignInBrowser: (browser: string) => invoke<YtAccount>('yt_sign_in_browser', { browser }),
  ytSignInFile: (path: string) => invoke<YtAccount>('yt_sign_in_file', { path }),
  ytSignOut: () => invoke<void>('yt_sign_out'),
  ytLibraryPlaylists: () => invoke<YtPlaylistCard[]>('yt_library_playlists'),
  ytPlaylist: (id: string) => invoke<YtAlbum>('yt_playlist', { id }),
  addonsList: () => invoke<AddonInfo[]>('addons_list'),
  addonInstall: (url: string) => invoke<AddonManifest>('addon_install', { url }),
  addonRemove: (id: string) => invoke<void>('addon_remove', { id }),
  addonInstallFile: (path: string) => invoke<AddonManifest>('addon_install_file', { path }),
  addonSettings: (id: string) => invoke<Record<string, string | boolean>>('addon_settings', { id }),
  addonSetSettings: (id: string, values: Record<string, string>) => invoke<void>('addon_set_settings', { id, values }),
  addonAction: (id: string, action: string) => invoke<{ message?: string; signedIn?: boolean; text?: string } | null>('addon_action', { id, action }),
  addonDownload: (addon: string, items: AddonItem[]) => invoke<number>('addon_download', { addon, items }),
  /** Replaces a library album's songs with better copies from Qobuz or Tidal (or the given addon songs). */
  libraryUpgrade: (albumId: string | null, opts: { trackIds?: number[]; addon?: string; items?: AddonItem[] } = {}) =>
    invoke<string>('library_upgrade', { albumId, trackIds: opts.trackIds ?? null, addon: opts.addon ?? null, items: opts.items ?? null }),
  addonAlbumInLibrary: (items: AddonItem[]) => invoke<string | null>('addon_album_in_library', { items }),
  addonSetEnabled: (id: string, enabled: boolean) => invoke<void>('addon_set_enabled', { id, enabled }),
  addonPage: (id: string, kind: 'home' | 'browse' | 'search', arg = '') => invoke<AddonPage>('addon_page', { id, kind, arg }),
  addonPlay: (addon: string, addonName: string, items: AddonItem[], start: number, context: string) => invoke<void>('addon_play', { addon, addonName, items, start, context }),
  addonEnqueue: (addon: string, addonName: string, items: AddonItem[], context: string, next: boolean) => invoke<void>('addon_enqueue', { addon, addonName, items, context, next }),
  radioHome: () => invoke<RadioHome>('radio_home'),
  radioDiscover: (country: string) => invoke<RadioDiscover>('radio_discover', { country }),
  radioCategories: () => invoke<{ label: string; tag: string }[]>('radio_categories'),
  radioSearch: (query: string) => invoke<Station[]>('radio_search', { query }),
  radioTag: (tag: string) => invoke<Station[]>('radio_tag', { tag }),
  radioSetPreset: (station: Station, on: boolean) => invoke<Station[]>('radio_set_preset', { station, on }),
  radioOrderPresets: (uuids: string[]) => invoke<void>('radio_order_presets', { uuids }),
  radioPlayStation: (station: Station) => invoke<void>('radio_play_station', { station }),
  radioPlayStream: (url: string, title: string, subtitle: string, image: string) => invoke<void>('radio_play_stream', { url, title, subtitle, image }),
  radioPlayEpisodes: (episodes: NtsEpisode[], start: number, showName: string) => invoke<void>('radio_play_episodes', { episodes, start, showName }),
  smart: (kind: SmartKind) => invoke<Track[]>('smart_playlist', { kind }),
  setFavourite: (id: number, on: boolean) => invoke<void>('set_favourite', { id, on }),
  lyrics: (id: number) => invoke<Lyrics | null>('lyrics', { id }),
  trackDetails: (id: number) => invoke<TrackDetails>('track_details', { id }),
  playlists: () => invoke<Playlist[]>('playlists'),
  createPlaylist: (name: string, trackIds: number[] = []) => invoke<number>('create_playlist', { name, trackIds }),
  renamePlaylist: (id: number, name: string) => invoke<void>('rename_playlist', { id, name }),
  deletePlaylist: (id: number) => invoke<void>('delete_playlist', { id }),
  playlistTracks: (id: number) => invoke<Track[]>('playlist_tracks', { id }),
  aiPlaylists: () => invoke<AiPlaylist[]>('ai_playlists'),
  aiPlaylistTracks: (id: number) => invoke<Track[]>('ai_playlist_tracks', { id }),
  aiPlaylistPlay: (id: number, start?: number, shuffle?: boolean) => invoke<void>('ai_playlist_play', { id, start, shuffle }),
  aiPlaylistSet: (id: number, positions: number[]) => invoke<void>('ai_playlist_set', { id, positions }),
  aiPlaylistRename: (id: number, name: string) => invoke<void>('ai_playlist_rename', { id, name }),
  aiPlaylistDelete: (id: number) => invoke<void>('ai_playlist_delete', { id }),
  aiPlaylistKeep: (id: number) => invoke<number>('ai_playlist_keep', { id }),
  deleteTracks: (ids: number[]) => invoke<RemoveReport>('delete_tracks', { ids }),
  deleteAlbum: (id: string) => invoke<RemoveReport>('delete_album', { id }),
  cleanupProposals: () => invoke<CleanupProposal[]>('cleanup_proposals'),
  cleanupApply: (id: number, accepted: number[]) => invoke<ApplyReport>('cleanup_apply', { id, accepted }),
  cleanupDismiss: (id: number) => invoke<void>('cleanup_dismiss', { id }),
  albumArtUndo: (albumId: string) => invoke<void>('album_art_undo', { albumId }),
  listenbrainzStatus: () => invoke<{ connected: boolean; user: string; autoplay: boolean }>('listenbrainz_status'),
  listenbrainzConnect: (token: string) => invoke<string>('listenbrainz_connect', { token }),
  listenbrainzDisconnect: () => invoke<void>('listenbrainz_disconnect'),
  setAutoplay: (on: boolean) => invoke<void>('set_autoplay', { on }),
  tagLookup: (id: number) => invoke<TagCandidate[]>('tag_lookup', { id }),
  tagsWrite: (ids: number[], set: TagSet) => invoke<{ written: number; failed: string[] }>('tags_write', { ids, set }),
  albumArtFind: (albumId: string) => invoke<{ hasCover: boolean; candidates: ArtCandidate[] }>('album_art_find', { albumId }),
  albumArtSave: (albumId: string, url: string) => invoke<{ album: string }>('album_art_save', { albumId, url }),
  addToPlaylist: (id: number, trackIds: number[]) => invoke<void>('add_to_playlist', { id, trackIds }),
  setPlaylistTracks: (id: number, trackIds: number[]) => invoke<void>('set_playlist_tracks', { id, trackIds }),
  playTracks: (ids: number[], start?: number, shuffle?: boolean) => invoke<void>('play_tracks', { ids, start, shuffle }),
  enqueue: (ids: number[], next: boolean) => invoke<void>('enqueue', { ids, next }),
  removeFromQueue: (index: number) => invoke<void>('remove_from_queue', { index }),
  moveInQueue: (from: number, to: number) => invoke<void>('move_in_queue', { from, to }),
  clearQueue: () => invoke<void>('clear_queue'),
  ytSearch: (query: string) => invoke<YtSearch>('yt_search', { query }),
  ytAlbum: (browseId: string) => invoke<YtAlbum>('yt_album', { browseId }),
  ytArtist: (browseId: string) => invoke<YtArtistPage>('yt_artist', { browseId }),
  ytDownload: (tracks: YtTrack[], albumArtist = '') => invoke<number>('yt_download', { tracks, albumArtist }),
  ytDownloadAlbum: (browseId: string) => invoke<number>('yt_download_album', { browseId }),
  ytDownloads: () => invoke<DlItem[]>('yt_downloads'),
  ytRetryFailed: () => invoke<number>('yt_retry_failed'),
  ytClearFinished: () => invoke<void>('yt_clear_finished'),
  ytSettings: () => invoke<YtSettings>('yt_settings'),
  setYtSettings: (settings: YtSettings) => invoke<void>('set_yt_settings', { settings }),
  ytStatus: () => invoke<YtStatus>('yt_status'),
  setupCheck: () => invoke<SetupTool[]>('setup_check'),
  setupInstall: (id: string) => invoke<SetupTool>('setup_install', { id }),
  setupProgress: (f: (p: { id: string; percent: number | null; text: string }) => void) => listen<{ id: string; percent: number | null; text: string }>('setup-progress', (e) => f(e.payload)),
  ytPlay: (tracks: YtTrack[], start: number, albumArtist = '') => invoke<void>('yt_play', { tracks, start, albumArtist }),
  ytEnqueue: (tracks: YtTrack[], next: boolean, albumArtist = '') => invoke<void>('yt_enqueue', { tracks, albumArtist, next }),
  libraryYoutubeIds: () => invoke<string[]>('library_youtube_ids'),
  podcastSearch: (term: string) => invoke<PodcastResult[]>('podcast_search', { term }),
  podcastSubscribe: (feedUrl: string) => invoke<number>('podcast_subscribe', { feedUrl }),
  podcastUnsubscribe: (id: number) => invoke<void>('podcast_unsubscribe', { id }),
  podcasts: () => invoke<Podcast[]>('podcast_list'),
  podcastEpisodes: (id: number, offset = 0) => invoke<PodcastEpisode[]>('podcast_episodes', { id, offset }),
  podcastLatest: () => invoke<PodcastEpisode[]>('podcast_latest'),
  podcastMark: (id: number, played: boolean) => invoke<void>('podcast_mark', { id, played }),
  podcastRefresh: (id?: number) => invoke<number>('podcast_refresh', { id: id ?? null }),
  podcastImportOpml: (path: string) => invoke<{ added: number; failed: string[] }>('podcast_import_opml', { path }),
  podcastExportOpml: (path: string) => invoke<number>('podcast_export_opml', { path }),
  podcastPlay: (ids: number[], start: number) => invoke<void>('podcast_play', { ids, start }),
  podcastSettings: () => invoke<PodcastSettings>('podcast_settings_get'),
  podcastSetSettings: (settings: PodcastSettings) => invoke<void>('podcast_settings_set', { settings }),
  podcastSetShowSettings: (id: number, settings: ShowSettings) => invoke<void>('podcast_show_settings_set', { id, settings }),
  podcastDownload: (ids: number[]) => invoke<void>('podcast_download', { ids }),
  podcastRemoveDownload: (ids: number[]) => invoke<void>('podcast_remove_download', { ids }),
  podcastDownloads: () => invoke<{ episodes: PodcastEpisode[]; queued: number[]; bytes: number }>('podcast_downloads'),
  deviceDrives: () => invoke<Drive[]>('device_drives'),
  deviceList: () => invoke<DeviceConfig[]>('device_list'),
  deviceSave: (config: DeviceConfig) => invoke<DeviceConfig>('device_save', { config }),
  deviceForget: (root: string, id: string) => invoke<void>('device_forget', { root, id }),
  devicePlan: (config: DeviceConfig) => invoke<SyncPlan>('device_plan', { config }),
  deviceSync: (config: DeviceConfig) => invoke<void>('device_sync', { config }),
  deviceCancel: () => invoke<void>('device_cancel'),
  innioasisDetect: () => invoke<InnioasisDetected>('innioasis_detect'),
  innioasisSetup: () => invoke<InnioasisSetup>('innioasis_setup'),
  innioasisSet: (o: { model?: string; updater?: string }) => invoke<void>('innioasis_set', { model: o.model ?? null, updater: o.updater ?? null }),
  innioasisCatalogue: (model: string, refresh = false) => invoke<FirmwarePackage[]>('innioasis_catalogue', { model, refresh }),
  innioasisDownload: (r: FirmwareRelease, packageName: string) => invoke<string>('innioasis_download', { url: r.url, package: packageName, tag: r.tag, asset: r.asset, size: r.size }),
  innioasisInstall: (path: string, model: string, packageName: string, tag: string) => invoke<void>('innioasis_install', { path, model, package: packageName, tag }),
  innioasisFlash: (path: string, model: string) => invoke<void>('innioasis_flash', { path, model, keepData: false }),
  innioasisFlashCancel: () => invoke<void>('innioasis_flash_cancel'),
  innioasisRebornRadio: () => invoke<{ path: string; targets: string[] }>('innioasis_reborn_radio'),
  innioasisCopyRadio: (path: string, target: string) => invoke<void>('innioasis_copy_radio', { path, target }),
  /** Copies system.img to a Y2 running Reborn over MTP and waits for it to be installed. */
  innioasisPushRadio: () => invoke<'installed' | 'copied'>('innioasis_push_radio'),
  ipodDetect: () => invoke<{ ipods: Ipod[]; unmounted: boolean }>('ipod_detect'),
  ipodRockboxBuilds: (target: string) => invoke<RockboxBuild[]>('ipod_rockbox_builds', { target }),
  ipodInstallRockbox: (root: string, build: RockboxBuild) => invoke<void>('ipod_install_rockbox', { root, build }),
  playerState: () => invoke<PlayerState>('player_state'),
  togglePause: () => invoke<void>('toggle_pause'),
  miniPlayer: (open: boolean) => invoke<void>('mini_player', { open }),
  shortcutsGet: () => invoke<ShortcutStatus>('shortcuts_get'),
  shortcutsSet: (settings: { mediaKeys: boolean; global: boolean }) => invoke<ShortcutStatus>('shortcuts_set', { settings }),
  next: () => invoke<void>('next_track'),
  previous: () => invoke<void>('previous_track'),
  playIndex: (index: number) => invoke<void>('play_index', { index }),
  seek: (ms: number) => invoke<void>('seek', { ms: Math.max(0, Math.round(ms)) }),
  setVolume: (volume: number) => invoke<void>('set_volume', { volume }),
  setShuffle: (on: boolean) => invoke<void>('set_shuffle', { on }),
  setRepeat: (mode: Repeat) => invoke<void>('set_repeat', { mode }),
};

export interface UpdateRelease { build: number; tag: string; name: string; notes: string; published: string; page: string; asset: { name: string; size: number } | null }
export interface UpdateCheck { current: number | null; latest: UpdateRelease | null; available: boolean; error: string | null; method: 'installer' | 'appimage' | 'deb' | 'dmg' }

export interface AssistantSetup { engine: '' | 'claude-code' | 'api'; claudeCode: string | null; hasApiKey: boolean; preferred: string }
export interface AssistantEvent { turn: number; kind: 'status' | 'tool' | 'text' | 'done' | 'error'; tool?: string; input?: any; result?: any; text?: string }
export interface ImportReport { added: number; skipped: number; failed: string[] }
/** A program ryTunes uses for YouTube (Set up ryTunes). */
export interface SetupTool { id: string; name: string; purpose: string; required: boolean; path: string | null; version: string | null; canInstall: boolean; manual: string }

export interface MvpVideo { id: string; title: string; artist: string; year: number | null; durationSec: number; thumbnail: string; why: string }
export const mvp = {
  next: (count: number) => invoke<MvpVideo[]>('mvp_next', { count }),
  /** Fetches a video if needed; resolves to where the player loads it from. */
  prepare: (id: string) => invoke<string>('mvp_prepare', { id }),
  seen: (id: string) => invoke<void>('mvp_seen', { id }),
  ban: (id: string, artist?: string) => invoke<void>('mvp_ban', { id, artist: artist ?? null }),
  fullscreen: (on: boolean) => invoke<void>('mvp_fullscreen', { on }),
  progress: (f: (p: { id: string; percent: number }) => void) => listen<{ id: string; percent: number }>('mvp-progress', (e) => f(e.payload)),
};

export const events = {
  newReleases: (f: (r: NewRelease[]) => void) => listen<NewRelease[]>('new-releases', (e) => f(e.payload)),
  /** Short notices from background jobs (addon downloads, upgrades). */
  notify: (f: (msg: string) => void) => listen<string>('notify', (e) => f(e.payload)),
  assistant: (f: (e: AssistantEvent) => void) => listen<AssistantEvent>('assistant-event', (e) => f(e.payload)),
  cleanupProposals: (f: () => void) => listen('cleanup-proposals', () => f()),
  innioasisProgress: (f: (p: { url: string; done: number; total: number }) => void) => listen<{ url: string; done: number; total: number }>('innioasis-progress', (e) => f(e.payload)),
  innioasisFlash: (f: (e: FlashEvent) => void) => listen<FlashEvent>('innioasis-flash', (e) => f(e.payload)),
  innioasisRadio: (f: (e: { stage: 'download' | 'copy' | 'installing'; done: number; total: number }) => void) => listen<{ stage: 'download' | 'copy' | 'installing'; done: number; total: number }>('innioasis-radio', (e) => f(e.payload)),
  ipodProgress: (f: (p: { done: number; total: number }) => void) => listen<{ done: number; total: number }>('ipod-progress', (e) => f(e.payload)),
  coverChanged: (f: (albumId: string) => void) => listen<string>('cover-changed', (e) => f(e.payload)),
  importProgress: (f: (p: { done: number; total: number; current: string | null }) => void) => listen<{ done: number; total: number; current: string | null }>('import-progress', (e) => f(e.payload)),
  importDone: (f: (r: ImportReport) => void) => listen<ImportReport>('import-done', (e) => f(e.payload)),
  updateProgress: (f: (p: { done: number; total: number }) => void) => listen<{ done: number; total: number }>('update-progress', (e) => f(e.payload)),
  playerState: (f: (s: PlayerState) => void): Promise<UnlistenFn> => listen<PlayerState>('player-state', (e) => f(e.payload)),
  scanProgress: (f: (p: { done: number; total: number }) => void) => listen<{ done: number; total: number }>('scan-progress', (e) => f(e.payload)),
  trackPlayed: (f: (id: number) => void) => listen<number>('track-played', (e) => f(e.payload)),
  ytDownloads: (f: (items: DlItem[]) => void) => listen<DlItem[]>('yt-downloads', (e) => f(e.payload)),
  playerLoading: (f: (percent: number) => void) => listen<number>('player-loading', (e) => f(e.payload)),
  syncProgress: (f: (p: SyncProgress) => void) => listen<SyncProgress>('sync-progress', (e) => f(e.payload)),
  syncDone: (f: (d: { root: string; id?: string; report: SyncReport | null; error: string | null }) => void) => listen<{ root: string; id?: string; report: SyncReport | null; error: string | null }>('sync-done', (e) => f(e.payload)),
  libraryChanged: (f: () => void) => listen('library-changed', () => f()),
  podcastDownload: (f: (e: PodcastDownloadEvent) => void) => listen<PodcastDownloadEvent>('podcast-download', (e) => f(e.payload)),
  podcastsChanged: (f: () => void) => listen('podcasts-changed', () => f()),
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

export function quality(t: Pick<Track, 'format' | 'sampleRate' | 'albumArtist'>): string {
  if (t.format === 'YouTube') return 'YouTube Music';
  if (t.format === 'Radio') return 'Live radio';
  if (t.format === 'Episode') return t.albumArtist;
  if (t.format === 'Podcast') return 'Podcast';
  const sr = t.sampleRate ? ` · ${(t.sampleRate / 1000).toLocaleString(undefined, { maximumFractionDigits: 1 })} kHz` : '';
  return `${t.format}${sr}`;
}

export function fmtBytes(n: number): string {
  if (n >= 1 << 30) return `${(n / (1 << 30)).toFixed(1)} GB`;
  if (n >= 1 << 20) return `${(n / (1 << 20)).toFixed(1)} MB`;
  return `${Math.round(n / 1024)} KB`;
}

export interface InnioasisDetected { state: 'none' | 'on' | 'flash'; usb: string; product: string; system: string }
export interface InnioasisSetup {
  updater: string | null;
  updaterPage: string;
  model: 'Y1' | 'Y2';
  last: { model: string; package: string; tag: string; path: string; at: number } | null;
  firmwareDir: string;
}
export interface FirmwareRelease { tag: string; name: string; published: string; prerelease: boolean; notes: string; url: string; size: number; asset: string }
export interface FirmwarePackage {
  name: string; repo: string; official: boolean; homepage: string; icon: string; description: string;
  installFirst: string | null; installFirstWhen: string[]; postInstall: string | null; wipesData: boolean; direct: boolean;
  releases: FirmwareRelease[]; error: string | null;
}

export type FlashEvent = { kind: 'step' | 'action' | 'log'; text: string } | { kind: 'progress'; percent: number };
export interface Ipod {
  root: string; name: string; model: string; generation: string; modelNumber: string; serial: string; firmware: string;
  total: number; available: number; songs: number; rockbox: { version: string; target: string } | null; rockboxTarget: string | null; unsupported: string | null;
}
export interface RockboxBuild { channel: 'release' | 'daily'; version: string; url: string }
export interface ShortcutStatus { mediaKeys: boolean; global: boolean; unavailable: string[] }
