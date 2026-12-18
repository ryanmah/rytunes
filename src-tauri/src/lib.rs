//! ryTunes — Tauri entry point. Owns the library database, cover cache and the
//! player engine, and exposes them to the web UI as commands, events and a
//! `cover://` URI scheme for album art.

mod covers;
mod library;
mod nts;
mod player;
mod youtube;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::http::{Response, StatusCode};
use tauri::{AppHandle, Emitter, Manager, State};

use covers::{CoverCache, Palette};
use library::{Album, ArtistSummary, Library, Lyrics, Playlist, ScanReport, SmartKind, Stats, Track, TrackDetails};
use player::{Command, Player, PlayerState, Repeat};
use youtube::client::{Client as YtClient, SearchResults};
use youtube::download::{DlItem, Downloader, Host, YtSettings};
use youtube::parser::{join_artists, YtAlbum, YtArtistPage, YtTrack};
use youtube::ytdlp;

const FOLDER_KEY: &str = "library_folder";
const YT_KEY: &str = "youtube";

struct AppState {
    nts: nts::Client,
    db_path: PathBuf,
    library: Mutex<Library>,
    covers: CoverCache,
    player: Player,
    scanning: Arc<AtomicBool>,
    yt: YtClient,
    downloader: Downloader,
}

impl AppState {
    fn yt_settings(&self) -> YtSettings {
        self.library.lock().setting(YT_KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
    }
}

/// Connects the downloader to the app: settings, target folder, and adding
/// finished files to the library.
struct AppHost {
    app: AppHandle,
}

impl Host for AppHost {
    fn settings(&self) -> YtSettings {
        self.app.state::<AppState>().yt_settings()
    }
    fn download_dir(&self) -> Option<PathBuf> {
        let state = self.app.state::<AppState>();
        let s = state.yt_settings();
        if !s.download_dir.is_empty() {
            return Some(PathBuf::from(s.download_dir));
        }
        current_folder(&state).map(PathBuf::from)
    }
    fn imported(&self, path: &Path) {
        let state = self.app.state::<AppState>();
        if let Err(e) = state.library.lock().import_file(path) {
            log::warn!("importing {}: {e:#}", path.display());
        }
        let _ = self.app.emit("library-changed", ());
    }
    fn changed(&self, items: &[DlItem]) {
        let _ = self.app.emit("yt-downloads", items);
    }
}

/// A YouTube Music result as a queue entry; the player fetches it on demand.
fn yt_queue_track(t: &YtTrack, album_artist: &str) -> Track {
    // Stable negative id so it never collides with library rows.
    let mut h: i64 = 0;
    for b in t.video_id.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as i64);
    }
    let artist = join_artists(&t.artists);
    Track {
        id: -(h.abs().max(1)),
        path: format!("ytmusic:{}", t.video_id),
        title: t.title.clone(),
        artist: if artist.is_empty() { album_artist.to_string() } else { artist },
        album: t.album.clone(),
        album_artist: if album_artist.is_empty() { join_artists(&t.artists) } else { album_artist.to_string() },
        year: t.year,
        track_no: t.track_no,
        disc_no: None,
        duration_ms: t.duration_sec * 1000,
        format: "YouTube".into(),
        sample_rate: None,
        bitrate: None,
        added_at: 0,
        album_id: format!("yt:{}", t.album_id),
        play_count: 0,
        last_played: None,
        favourite: false,
        youtube_id: Some(t.video_id.clone()),
        art_url: (!t.thumbnail.is_empty()).then(|| t.thumbnail.clone()),
    }
}

/// Fetches a YouTube track (or, for `ytdl:<url>`, any page yt-dlp can read,
/// like an NTS episode on SoundCloud) into the playback cache.
fn resolve_youtube(app: &AppHandle, cache: &Path, t: &Track) -> Result<String, String> {
    if let Some(url) = t.path.strip_prefix("ytdl:") {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in url.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        let base = cache.join(format!("ep-{h:016x}"));
        if let Some(p) = ytdlp::existing_file(&base) {
            return Ok(p.to_string_lossy().into());
        }
        let _ = std::fs::create_dir_all(cache);
        let settings = app.state::<AppState>().yt_settings();
        let exe = ytdlp::find_ytdlp(Some(&settings.ytdlp_path))
            .ok_or("Playing radio episodes needs yt-dlp. Install it, or set its location in Settings → YouTube Music.")?;
        let args = youtube::download::url_args(&settings.cookies_from_browser, &base, url);
        let handle = app.clone();
        return match youtube::download::run_ytdlp(&exe, &args, move |p| {
            let _ = handle.emit("player-loading", p);
        }) {
            Ok(Some(p)) if p.is_file() => Ok(p.to_string_lossy().into()),
            Ok(_) => ytdlp::existing_file(&base).map(|p| p.to_string_lossy().into()).ok_or("yt-dlp finished, but the file wasn't found.".into()),
            Err(e) => Err(ytdlp::explain(&e)),
        };
    }
    let id = t.path.trim_start_matches("ytmusic:");
    let base = cache.join(id);
    if let Some(p) = ytdlp::existing_file(&base) {
        return Ok(p.to_string_lossy().into());
    }
    let _ = std::fs::create_dir_all(cache);
    let settings = app.state::<AppState>().yt_settings();
    let exe = ytdlp::find_ytdlp(Some(&settings.ytdlp_path))
        .ok_or("Playing from YouTube Music needs yt-dlp. Install it, or set its location in Settings → YouTube Music.")?;
    let mut last = String::new();
    for attempt in 0..ytdlp::FALLBACK_CLIENTS.len() {
        let args = youtube::download::download_args("m4a", attempt, &settings.cookies_from_browser, &base, id);
        match youtube::download::run_ytdlp(&exe, &args, |_| {}) {
            Ok(_) => {
                if let Some(p) = ytdlp::existing_file(&base) {
                    return Ok(p.to_string_lossy().into());
                }
                return Err("yt-dlp finished, but the file wasn't found.".into());
            }
            Err(e) => {
                last = e;
                if !ytdlp::is_refused(&last) {
                    break;
                }
            }
        }
    }
    Err(ytdlp::explain(&last))
}

/// Drops cached YouTube audio older than two weeks.
fn prune_cache(dir: &Path) {
    let cutoff = std::time::SystemTime::now() - Duration::from_secs(14 * 86400);
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.metadata().and_then(|m| m.modified()).map(|t| t < cutoff).unwrap_or(false) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryInfo {
    folder: Option<String>,
    stats: Stats,
    scanning: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AlbumDetail {
    album: Album,
    tracks: Vec<Track>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ScanProgress {
    done: u32,
    total: u32,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ScanDone {
    report: Option<ScanReport>,
    error: Option<String>,
}

fn current_folder(state: &AppState) -> Option<String> {
    state.library.lock().setting(FOLDER_KEY)
}

/// Scans `folder` on a background thread with its own DB connection, emitting
/// `scan-progress` and `scan-done`.
fn start_scan(app: &AppHandle, state: &AppState, folder: String) {
    if state.scanning.swap(true, Ordering::SeqCst) {
        return; // already scanning
    }
    let app = app.clone();
    let db_path = state.db_path.clone();
    let flag = state.scanning.clone();
    std::thread::spawn(move || {
        let result = Library::open(&db_path).and_then(|mut lib| {
            lib.scan(Path::new(&folder), |done, total| {
                let _ = app.emit("scan-progress", ScanProgress { done, total });
            })
        });
        flag.store(false, Ordering::SeqCst);
        let payload = match result {
            Ok(r) => ScanDone { report: Some(r), error: None },
            Err(e) => ScanDone { report: None, error: Some(format!("{e:#}")) },
        };
        let _ = app.emit("scan-done", payload);
    });
}

#[tauri::command]
async fn library_info(state: State<'_, AppState>) -> Res<LibraryInfo> {
    let lib = state.library.lock();
    Ok(LibraryInfo {
        folder: lib.setting(FOLDER_KEY),
        stats: lib.stats().map_err(err)?,
        scanning: state.scanning.load(Ordering::SeqCst),
    })
}

#[tauri::command]
async fn set_library_folder(app: AppHandle, state: State<'_, AppState>, path: String) -> Res<()> {
    state.library.lock().set_setting(FOLDER_KEY, &path).map_err(err)?;
    start_scan(&app, &state, path);
    Ok(())
}

#[tauri::command]
async fn rescan(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    let folder = current_folder(&state).ok_or("No music folder chosen yet")?;
    start_scan(&app, &state, folder);
    Ok(())
}

#[tauri::command]
async fn albums(state: State<'_, AppState>) -> Res<Vec<Album>> {
    state.library.lock().albums().map_err(err)
}

#[tauri::command]
async fn album(state: State<'_, AppState>, id: String) -> Res<AlbumDetail> {
    let lib = state.library.lock();
    let album = lib.album(&id).map_err(err)?.ok_or("Album not found")?;
    let tracks = lib.album_tracks(&id).map_err(err)?;
    Ok(AlbumDetail { album, tracks })
}

fn cover_track_path(state: &AppState, album_id: &str) -> Option<String> {
    let lib = state.library.lock();
    let album = lib.album(album_id).ok()??;
    lib.track(album.cover_track_id).ok()?.map(|t| t.path)
}

#[tauri::command]
async fn album_palette(state: State<'_, AppState>, id: String) -> Res<Option<Palette>> {
    let Some(path) = cover_track_path(&state, &id) else { return Ok(None) };
    Ok(state.covers.get(&id, Path::new(&path)).ok().and_then(|jpeg| covers::palette(&jpeg).ok()))
}

#[tauri::command]
async fn play_album(state: State<'_, AppState>, id: String, start: Option<usize>, shuffle: Option<bool>) -> Res<()> {
    let tracks = state.library.lock().album_tracks(&id).map_err(err)?;
    if tracks.is_empty() {
        return Err("Album has no tracks".into());
    }
    if let Some(s) = shuffle {
        state.player.send(Command::Shuffle(s));
    }
    let start = match (start, shuffle) {
        (Some(i), _) => i,
        (None, Some(true)) => (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() as usize) % tracks.len(),
        _ => 0,
    };
    state.player.send(Command::Load { queue: tracks, start });
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ArtistDetail {
    artist: ArtistSummary,
    albums: Vec<Album>,
    appears_on: Vec<Album>,
    top_tracks: Vec<Track>,
}

#[tauri::command]
async fn all_tracks(state: State<'_, AppState>) -> Res<Vec<Track>> {
    state.library.lock().all_tracks().map_err(err)
}

#[tauri::command]
async fn artists(state: State<'_, AppState>) -> Res<Vec<ArtistSummary>> {
    state.library.lock().artists().map_err(err)
}

#[tauri::command]
async fn artist(state: State<'_, AppState>, name: String) -> Res<ArtistDetail> {
    let lib = state.library.lock();
    let (albums, appears_on) = lib.artist_albums(&name).map_err(err)?;
    let mut artist = lib
        .artists()
        .map_err(err)?
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(&name))
        // Someone who only appears on others' albums still gets a page.
        .unwrap_or(ArtistSummary {
            name: name.clone(),
            album_count: 0,
            track_count: 0,
            duration_ms: 0,
            cover_album_id: appears_on.first().map(|a| a.id.clone()).unwrap_or_default(),
        });
    if albums.is_empty() && appears_on.is_empty() {
        return Err("Artist not found".into());
    }
    artist.album_count = albums.len() as u32;
    Ok(ArtistDetail { top_tracks: lib.artist_top_tracks(&name, 10).map_err(err)?, albums, appears_on, artist })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HomeData {
    recently_added: Vec<Album>,
    recently_played: Vec<Album>,
    recent_tracks: Vec<Track>,
}

#[tauri::command]
async fn home(state: State<'_, AppState>) -> Res<HomeData> {
    let lib = state.library.lock();
    Ok(HomeData {
        recently_added: lib.recently_added_albums(18).map_err(err)?,
        recently_played: lib.recently_played_albums(12).map_err(err)?,
        recent_tracks: lib.recently_played_tracks(20).map_err(err)?,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibrarySearch {
    albums: Vec<Album>,
    artists: Vec<ArtistSummary>,
    tracks: Vec<Track>,
}

#[tauri::command]
async fn search_library(state: State<'_, AppState>, query: String) -> Res<LibrarySearch> {
    let (albums, artists, tracks) = state.library.lock().search(&query, 8).map_err(err)?;
    Ok(LibrarySearch { albums, artists, tracks })
}

/// Text-only suggestions for the search box (no artwork, no network).
#[tauri::command]
async fn search_suggestions(state: State<'_, AppState>, query: String) -> Res<Vec<library::Suggestion>> {
    state.library.lock().suggest(&query, 4).map_err(err)
}

#[tauri::command]
async fn smart_playlist(state: State<'_, AppState>, kind: SmartKind) -> Res<Vec<Track>> {
    state.library.lock().smart(kind).map_err(err)
}

#[tauri::command]
async fn set_favourite(state: State<'_, AppState>, id: i64, on: bool) -> Res<()> {
    state.library.lock().set_favourite(id, on).map_err(err)
}

fn track_path(state: &AppState, id: i64) -> Res<String> {
    Ok(state.library.lock().track(id).map_err(err)?.ok_or("Track not found")?.path)
}

#[tauri::command]
async fn lyrics(state: State<'_, AppState>, id: i64) -> Res<Option<Lyrics>> {
    let path = track_path(&state, id)?;
    Ok(library::read_lyrics(Path::new(&path)))
}

#[tauri::command]
async fn track_details(state: State<'_, AppState>, id: i64) -> Res<TrackDetails> {
    let path = track_path(&state, id)?;
    Ok(library::track_details(Path::new(&path)))
}

#[tauri::command]
async fn playlists(state: State<'_, AppState>) -> Res<Vec<Playlist>> {
    state.library.lock().playlists().map_err(err)
}

#[tauri::command]
async fn create_playlist(state: State<'_, AppState>, name: String, track_ids: Vec<i64>) -> Res<i64> {
    state.library.lock().create_playlist(&name, &track_ids).map_err(err)
}

#[tauri::command]
async fn rename_playlist(state: State<'_, AppState>, id: i64, name: String) -> Res<()> {
    state.library.lock().rename_playlist(id, &name).map_err(err)
}

#[tauri::command]
async fn delete_playlist(state: State<'_, AppState>, id: i64) -> Res<()> {
    state.library.lock().delete_playlist(id).map_err(err)
}

#[tauri::command]
async fn playlist_tracks(state: State<'_, AppState>, id: i64) -> Res<Vec<Track>> {
    state.library.lock().playlist_tracks(id).map_err(err)
}

#[tauri::command]
async fn add_to_playlist(state: State<'_, AppState>, id: i64, track_ids: Vec<i64>) -> Res<()> {
    state.library.lock().add_to_playlist(id, &track_ids).map_err(err)
}

#[tauri::command]
async fn set_playlist_tracks(state: State<'_, AppState>, id: i64, track_ids: Vec<i64>) -> Res<()> {
    state.library.lock().set_playlist_tracks(id, &track_ids).map_err(err)
}

fn load_tracks(state: &AppState, ids: &[i64]) -> Res<Vec<Track>> {
    let tracks = state.library.lock().tracks(ids).map_err(err)?;
    if tracks.is_empty() {
        return Err("No playable tracks".into());
    }
    Ok(tracks)
}

/// Plays a list of tracks (a playlist, search results, an artist...).
#[tauri::command]
async fn play_tracks(state: State<'_, AppState>, ids: Vec<i64>, start: Option<usize>, shuffle: Option<bool>) -> Res<()> {
    let tracks = load_tracks(&state, &ids)?;
    if let Some(s) = shuffle {
        state.player.send(Command::Shuffle(s));
    }
    let start = match (start, shuffle) {
        (Some(i), _) => i,
        (None, Some(true)) => (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() as usize) % tracks.len(),
        _ => 0,
    };
    state.player.send(Command::Load { queue: tracks, start });
    Ok(())
}

#[tauri::command]
async fn enqueue(state: State<'_, AppState>, ids: Vec<i64>, next: bool) -> Res<()> {
    let tracks = load_tracks(&state, &ids)?;
    state.player.send(Command::Enqueue { tracks, next });
    Ok(())
}

#[tauri::command]
fn remove_from_queue(state: State<AppState>, index: usize) {
    state.player.send(Command::RemoveFromQueue(index));
}

#[tauri::command]
fn move_in_queue(state: State<AppState>, from: usize, to: usize) {
    state.player.send(Command::MoveInQueue { from, to });
}

#[tauri::command]
fn clear_queue(state: State<AppState>) {
    state.player.send(Command::ClearQueue);
}

#[tauri::command]
async fn yt_search(state: State<'_, AppState>, query: String) -> Res<SearchResults> {
    state.yt.search(&query).await.map_err(|e| format!("{e:#}"))
}

/// The YouTube Music landing page, from today's cache unless `refresh`.
#[tauri::command]
async fn yt_home(app: AppHandle, state: State<'_, AppState>, refresh: bool) -> Res<youtube::recommend::YtHome> {
    let file = app.path().app_cache_dir().map_err(err)?.join("yt-home.json");
    if !refresh {
        if let Some(h) = youtube::recommend::read_cache(&file) {
            return Ok(h);
        }
    }
    let (top, known) = {
        let lib = state.library.lock();
        let top = lib.top_artists(20).map_err(err)?;
        let known: std::collections::HashSet<String> = lib.artists().map_err(err)?.into_iter().map(|a| a.name.to_lowercase()).collect();
        (top, known)
    };
    let home = youtube::recommend::build(&state.yt, &top, &known).await.map_err(|e| format!("{e:#}"))?;
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&file, serde_json::to_vec(&home).map_err(err)?);
    Ok(home)
}

#[tauri::command]
async fn yt_album(state: State<'_, AppState>, browse_id: String) -> Res<YtAlbum> {
    state.yt.album(&browse_id).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn yt_artist(state: State<'_, AppState>, browse_id: String) -> Res<YtArtistPage> {
    state.yt.artist(&browse_id).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn yt_download(state: State<'_, AppState>, tracks: Vec<YtTrack>, album_artist: String) -> Res<usize> {
    state.downloader.enqueue(tracks, &album_artist).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn yt_download_album(state: State<'_, AppState>, browse_id: String) -> Res<usize> {
    let album = state.yt.album(&browse_id).await.map_err(|e| format!("{e:#}"))?;
    if album.tracks.is_empty() {
        return Err("This album has no tracks that can be downloaded.".into());
    }
    state.downloader.enqueue(album.tracks, &join_artists(&album.artists)).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn library_youtube_ids(state: State<'_, AppState>) -> Res<Vec<String>> {
    state.library.lock().youtube_ids().map_err(err)
}

#[tauri::command]
fn yt_downloads(state: State<AppState>) -> Vec<DlItem> {
    state.downloader.items()
}

#[tauri::command]
async fn yt_retry_failed(state: State<'_, AppState>) -> Res<usize> {
    state.downloader.retry_failed().map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn yt_clear_finished(state: State<AppState>) {
    state.downloader.clear_finished();
}

#[tauri::command]
fn yt_settings(state: State<AppState>) -> YtSettings {
    state.yt_settings()
}

#[tauri::command]
async fn set_yt_settings(state: State<'_, AppState>, settings: YtSettings) -> Res<()> {
    let json = serde_json::to_string(&settings).map_err(err)?;
    state.library.lock().set_setting(YT_KEY, &json).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct YtStatus {
    ytdlp: Option<String>,
    version: Option<String>,
    ffmpeg: Option<String>,
    js_runtime: Option<String>,
}

#[tauri::command]
async fn yt_status(state: State<'_, AppState>) -> Res<YtStatus> {
    let s = state.yt_settings();
    let exe = ytdlp::find_ytdlp(Some(&s.ytdlp_path));
    Ok(YtStatus {
        version: exe.as_deref().and_then(ytdlp::version),
        ytdlp: exe.map(|p| p.to_string_lossy().into()),
        ffmpeg: ytdlp::find("ffmpeg").map(|p| p.to_string_lossy().into()),
        js_runtime: ytdlp::find_js_runtime().map(|(n, _)| n),
    })
}

// ---- Radio (NTS) ---------------------------------------------------------

#[tauri::command]
async fn nts_live(state: State<'_, AppState>) -> Res<Vec<nts::Channel>> {
    state.nts.live().await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn nts_mixtapes(state: State<'_, AppState>) -> Res<Vec<nts::Mixtape>> {
    state.nts.mixtapes().await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn nts_shows(state: State<'_, AppState>, refresh: bool) -> Res<Vec<nts::Show>> {
    state.nts.all_shows(refresh).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn nts_show(state: State<'_, AppState>, alias: String) -> Res<nts::Show> {
    state.nts.show(&alias).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn nts_episodes(state: State<'_, AppState>, alias: String, offset: u64) -> Res<nts::EpisodePage> {
    state.nts.episodes(&alias, offset).await.map_err(|e| format!("{e:#}"))
}

/// A radio item as a queue entry. Live streams use `stream:`, archived
/// episodes `ytdl:` (fetched by yt-dlp when they play).
fn radio_track(path: String, title: &str, subtitle: &str, image: &str, key: &str) -> Track {
    let mut h: i64 = 7;
    for b in key.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as i64);
    }
    Track {
        id: -(h.abs().max(1)),
        path,
        title: title.to_string(),
        artist: subtitle.to_string(),
        album: "NTS Radio".into(),
        album_artist: "NTS".into(),
        year: None,
        track_no: None,
        disc_no: None,
        duration_ms: 0,
        format: "Radio".into(),
        sample_rate: None,
        bitrate: None,
        added_at: 0,
        album_id: format!("nts:{key}"),
        play_count: 0,
        last_played: None,
        favourite: false,
        youtube_id: None,
        art_url: (!image.is_empty()).then(|| image.to_string()),
    }
}

#[tauri::command]
fn radio_play_stream(state: State<AppState>, url: String, title: String, subtitle: String, image: String) {
    let t = radio_track(format!("stream:{url}"), &title, &subtitle, &image, &url);
    state.player.send(Command::Load { queue: vec![t], start: 0 });
}

/// Plays archived episodes in order, starting at `start`.
#[tauri::command]
async fn radio_play_episodes(state: State<'_, AppState>, episodes: Vec<nts::Episode>, start: usize, show_name: String) -> Res<()> {
    let playable: Vec<&nts::Episode> = episodes.iter().filter(|e| e.audio_url.is_some()).collect();
    let target = episodes.get(start).map(|e| e.alias.clone());
    let queue: Vec<Track> = playable
        .iter()
        .map(|e| {
            let date = e.broadcast.get(..10).unwrap_or_default();
            let sub = if date.is_empty() { show_name.clone() } else { format!("{show_name} · {date}") };
            radio_track(format!("ytdl:{}", e.audio_url.clone().unwrap()), &e.name, &sub, &e.image, &e.alias)
        })
        .collect();
    if queue.is_empty() {
        return Err("NTS has no audio for these episodes.".into());
    }
    let start = target.and_then(|a| playable.iter().position(|e| e.alias == a)).unwrap_or(0);
    state.player.send(Command::Load { queue, start });
    Ok(())
}

/// Plays YouTube Music results; each track is fetched when its turn comes.
#[tauri::command]
async fn yt_play(state: State<'_, AppState>, tracks: Vec<YtTrack>, start: usize, album_artist: String) -> Res<()> {
    if tracks.is_empty() {
        return Err("Nothing to play".into());
    }
    let queue = tracks.iter().map(|t| yt_queue_track(t, &album_artist)).collect();
    state.player.send(Command::Load { queue, start });
    Ok(())
}

#[tauri::command]
fn yt_enqueue(state: State<AppState>, tracks: Vec<YtTrack>, album_artist: String, next: bool) {
    let tracks = tracks.iter().map(|t| yt_queue_track(t, &album_artist)).collect();
    state.player.send(Command::Enqueue { tracks, next });
}

#[tauri::command]
fn player_state(state: State<AppState>) -> PlayerState {
    state.player.state()
}

#[tauri::command]
fn toggle_pause(state: State<AppState>) {
    state.player.send(Command::TogglePause);
}

#[tauri::command]
fn next_track(state: State<AppState>) {
    state.player.send(Command::Next);
}

#[tauri::command]
fn previous_track(state: State<AppState>) {
    state.player.send(Command::Previous);
}

#[tauri::command]
fn play_index(state: State<AppState>, index: usize) {
    state.player.send(Command::PlayIndex(index));
}

#[tauri::command]
fn seek(state: State<AppState>, ms: u64) {
    state.player.send(Command::Seek(Duration::from_millis(ms)));
}

#[tauri::command]
fn set_volume(state: State<AppState>, volume: f32) {
    state.player.send(Command::Volume(volume));
}

#[tauri::command]
fn set_shuffle(state: State<AppState>, on: bool) {
    state.player.send(Command::Shuffle(on));
}

#[tauri::command]
fn set_repeat(state: State<AppState>, mode: Repeat) {
    state.player.send(Command::Repeat(mode));
}

/// Serves `cover://localhost/<album_id>` as a JPEG (404 when there's no art).
fn cover_response(app: &AppHandle, uri_path: &str) -> Response<Vec<u8>> {
    let id = uri_path.trim_start_matches('/').split(['?', '/']).next().unwrap_or("").to_string();
    let state = app.state::<AppState>();
    let bytes = cover_track_path(&state, &id).and_then(|p| state.covers.get(&id, Path::new(&p)).ok());
    match bytes {
        Some(b) => Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", "image/jpeg")
            .header("Cache-Control", "max-age=31536000")
            .header("Access-Control-Allow-Origin", "*")
            .body(b)
            .unwrap(),
        None => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()).unwrap(),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("rytunes=info")).init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("cover", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            std::thread::spawn(move || responder.respond(cover_response(&app, &path)));
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let cache_dir = app.path().app_cache_dir()?;
            let db_path = data_dir.join("library.db");
            let library = Library::open(&db_path)?;

            // First run: default to $RYTUNES_MUSIC_DIR or the system Music folder.
            if library.setting(FOLDER_KEY).is_none() {
                let default = std::env::var("RYTUNES_MUSIC_DIR").ok().map(PathBuf::from).or_else(dirs::audio_dir);
                if let Some(d) = default.filter(|d| d.is_dir()) {
                    library.set_setting(FOLDER_KEY, &d.to_string_lossy())?;
                }
            }
            let folder = library.setting(FOLDER_KEY);

            let handle = app.handle().clone();
            let played_handle = app.handle().clone();
            let resolve_handle = app.handle().clone();
            let yt_cache = cache_dir.join("youtube");
            prune_cache(&yt_cache);
            let player = Player::spawn(
                Box::new(move |s: &PlayerState| {
                    let _ = handle.emit("player-state", s);
                }),
                // Count the play, then tell the UI so play counts refresh.
                Box::new(move |t: &Track| {
                    let state = played_handle.state::<AppState>();
                    if let Err(e) = state.library.lock().record_play(t.id) {
                        log::warn!("recording play: {e}");
                    }
                    let _ = played_handle.emit("track-played", t.id);
                }),
                Box::new(move |t: &Track| resolve_youtube(&resolve_handle, &yt_cache, t)),
            );

            app.manage(AppState {
                db_path,
                library: Mutex::new(library),
                covers: CoverCache::new(cache_dir.join("covers")),
                player,
                scanning: Arc::new(AtomicBool::new(false)),
                yt: YtClient::new(),
                nts: nts::Client::new(cache_dir.clone()),
                downloader: Downloader::new(Arc::new(AppHost { app: app.handle().clone() })),
            });

            // Pick up changes made while the app was closed.
            if let Some(f) = folder {
                let state = app.state::<AppState>();
                start_scan(app.handle(), &state, f);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library_info,
            set_library_folder,
            rescan,
            albums,
            album,
            album_palette,
            play_album,
            player_state,
            all_tracks,
            artists,
            artist,
            smart_playlist,
            home,
            search_library,
            search_suggestions,
            set_favourite,
            lyrics,
            track_details,
            playlists,
            create_playlist,
            rename_playlist,
            delete_playlist,
            playlist_tracks,
            add_to_playlist,
            set_playlist_tracks,
            play_tracks,
            enqueue,
            remove_from_queue,
            move_in_queue,
            clear_queue,
            yt_search,
            yt_home,
            nts_live,
            nts_mixtapes,
            nts_shows,
            nts_show,
            nts_episodes,
            radio_play_stream,
            radio_play_episodes,
            yt_album,
            yt_artist,
            yt_download,
            yt_download_album,
            yt_downloads,
            library_youtube_ids,
            yt_retry_failed,
            yt_clear_finished,
            yt_settings,
            set_yt_settings,
            yt_status,
            yt_play,
            yt_enqueue,
            toggle_pause,
            next_track,
            previous_track,
            play_index,
            seek,
            set_volume,
            set_shuffle,
            set_repeat,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ryTunes");
}
