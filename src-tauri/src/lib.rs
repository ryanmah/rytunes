//! ryTunes — Tauri entry point. Owns the library database, cover cache and the
//! player engine, and exposes them to the web UI as commands, events and a
//! `cover://` URI scheme for album art.

mod addons;
mod cleanup;
mod covers;
mod import;
mod mcp;
mod assistant;
mod library;
mod nts;
mod opus;
mod dash;
mod innioasis;
mod ipod;
mod shortcuts;
mod matching;
mod mvp;
mod new_releases;
mod setup;
mod tagging;
mod scrobble;
mod player;
mod podcasts;
mod podcast_dl;
mod radio;
mod stream;
mod sync;
mod update;
mod upgrade;
mod youtube;

use std::collections::HashMap;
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
use player::{Command, Player, PlayerState, Repeat, Resolved};
use youtube::client::{Client as YtClient, SearchResults};
use youtube::download::{DlItem, DlStatus, Downloader, Host, YtSettings};
use youtube::parser::{join_artists, YtAlbum, YtArtistPage, YtTrack};
use youtube::ytdlp;

pub(crate) const FOLDER_KEY: &str = "library_folder";
const YT_KEY: &str = "youtube";

/// Stream addresses from yt-dlp by video id, reused for a few hours.
type UrlCache = Mutex<HashMap<String, (String, HashMap<String, String>, std::time::Instant)>>;
const URL_TTL: Duration = Duration::from_secs(4 * 3600);

struct AppState {
    /// System-wide shortcuts another app already holds.
    shortcut_issues: Mutex<Vec<String>>,
    sync_cancel: Arc<AtomicBool>,
    syncing: Arc<AtomicBool>,
    nts: nts::Client,
    radio: radio::Client,
    stream_urls: Arc<UrlCache>,
    db_path: PathBuf,
    library: Mutex<Library>,
    covers: CoverCache,
    player: Player,
    scanning: Arc<AtomicBool>,
    yt: YtClient,
    downloader: Downloader,
    mvp: Arc<mvp::Mvp>,
    /// Where the player loads fetched videos from (127.0.0.1).
    mvp_base: String,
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
    fn imported(&self, path: &Path, video_id: &str) {
        let state = self.app.state::<AppState>();
        let lib = state.library.lock();
        match lib.import_file(path) {
            // Playlists the assistant made may be waiting for this song.
            Ok(t) => {
                if let Ok(n) = lib.fill_pending(t.id, video_id) {
                    if n > 0 {
                        log::info!("added {} to {n} playlist(s) after downloading", t.title);
                    }
                }
            }
            Err(e) => log::warn!("importing {}: {e:#}", path.display()),
        }
        drop(lib);
        let _ = self.app.emit("library-changed", ());
    }
    fn changed(&self, items: &[DlItem]) {
        let _ = self.app.emit("yt-downloads", items);
    }
}

/// A YouTube Music result as a queue entry; the player fetches it on demand.
pub(crate) fn yt_queue_track(t: &YtTrack, album_artist: &str) -> Track {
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
        resume_ms: None,
        artist_link: None,
    }
}

/// The stream address for a video, from the cache or yt-dlp.
fn youtube_stream_url(app: &AppHandle, video_id: &str) -> Result<(String, HashMap<String, String>), String> {
    let state = app.state::<AppState>();
    if let Some((u, h, at)) = state.stream_urls.lock().get(video_id) {
        if at.elapsed() < URL_TTL {
            return Ok((u.clone(), h.clone()));
        }
    }
    let t = std::time::Instant::now();
    // Fast path: one request to YouTube's player API. Fixture runs use yt-dlp's stand-in.
    let direct = if cfg!(debug_assertions) && std::env::var_os("RYTUNES_YT_FIXTURES").is_some() {
        Err("fixtures".to_string())
    } else {
        youtube::player::audio_url(video_id)
    };
    let (u, h) = match direct {
        Ok(found) => {
            log::info!("{video_id}: address from the player API in {:?}", t.elapsed());
            found
        }
        Err(e) => {
            log::info!("{video_id}: player API lookup failed ({e}); asking yt-dlp");
            youtube_stream_url_ytdlp(app, video_id)?
        }
    };
    state.stream_urls.lock().insert(video_id.to_string(), (u.clone(), h.clone(), std::time::Instant::now()));
    Ok((u, h))
}

fn youtube_stream_url_ytdlp(app: &AppHandle, video_id: &str) -> Result<(String, HashMap<String, String>), String> {
    let settings = app.state::<AppState>().yt_settings();
    let exe = ytdlp::find_ytdlp(Some(&settings.ytdlp_path))
        .ok_or("Playing from YouTube Music needs yt-dlp. Install it, or set its location in Settings → YouTube Music.")?;
    let t = std::time::Instant::now();
    let r = youtube::download::stream_url(&exe, &settings.cookies_from_browser, video_id);
    log::info!("{video_id}: yt-dlp lookup took {:?}", t.elapsed());
    r
}

/// Resolves a non-local queue entry:
/// - `ytmusic:<id>`: the cached file, else streamed while it caches;
/// - `podcast:<episode id>`: likewise from the episode's audio URL;
/// - `ytdl:<url>`: fetched whole by yt-dlp (NTS archive on SoundCloud/Mixcloud).
fn resolve_track(app: &AppHandle, cache: &Path, t: &Track) -> Result<Resolved, String> {
    if let Some(id) = t.path.strip_prefix("ytmusic:") {
        let base = cache.join(id);
        if let Some(p) = ytdlp::existing_file(&base) {
            return Ok(Resolved::File(p.to_string_lossy().into()));
        }
        let started = std::time::Instant::now();
        let target = base.with_extension("m4a");
        match youtube_stream_url(app, id).and_then(|(url, headers)| stream::open(&url, headers, &target)) {
            Ok(o) => {
                log::info!("{id}: streaming after {:?}", started.elapsed());
                return Ok(Resolved::Stream(o));
            }
            Err(e) => {
                // An expired or refused address: forget it, ask yt-dlp, and only then download first.
                log::warn!("streaming {id} failed ({e})");
                app.state::<AppState>().stream_urls.lock().remove(id);
                match youtube_stream_url_ytdlp(app, id) {
                    Ok((url, headers)) => match stream::open(&url, headers.clone(), &target) {
                        Ok(o) => {
                            app.state::<AppState>().stream_urls.lock().insert(id.to_string(), (url, headers, std::time::Instant::now()));
                            return Ok(Resolved::Stream(o));
                        }
                        Err(e) => log::warn!("streaming {id} via yt-dlp failed ({e}); downloading instead"),
                    },
                    // yt-dlp couldn't find it at all: a full download would fail the same way.
                    Err(e) => return Err(format!("Couldn't play this from YouTube Music. {}", ytdlp::explain(&e))),
                }
            }
        }
        return resolve_youtube(app, cache, t).map(Resolved::File);
    }
    if let Some(ep) = t.path.strip_prefix("podcast:") {
        let id: i64 = ep.parse().map_err(|_| "Bad episode id")?;
        let e = app.state::<AppState>().library.lock().podcast_episode(id).map_err(err)?.ok_or("Episode not found")?;
        // Downloaded: play that.
        if let Some(p) = e.download_path.as_deref().filter(|p| Path::new(p).is_file()) {
            return Ok(Resolved::File(p.to_string()));
        }
        let ext = podcasts::audio_ext(&e.audio_url);
        let final_path = cache.join("podcasts").join(format!("{id}.{ext}"));
        if final_path.is_file() {
            return Ok(Resolved::File(final_path.to_string_lossy().into()));
        }
        return stream::open(&e.audio_url, HashMap::new(), &final_path).map(Resolved::Stream);
    }
    // A song from Spotify (or elsewhere) played through its YouTube Music match.
    if let Some(j) = t.path.strip_prefix("match:") {
        let w: matching::Wanted = serde_json::from_str(j).map_err(err)?;
        let state = app.state::<AppState>();
        let found = tauri::async_runtime::block_on(matching::find(&state.yt, &w))?;
        // Downloaded already? Play the library copy.
        if let Ok(Some(have)) = state.library.lock().track_by_youtube_id(&found.video_id) {
            return Ok(Resolved::File(have.path));
        }
        let mut via = t.clone();
        via.path = format!("ytmusic:{}", found.video_id);
        return resolve_track(app, cache, &via);
    }
    // A script addon's song: ask the addon for its address now (they expire).
    if let Some(rest) = t.path.strip_prefix("addon:") {
        let (addon, id) = rest.split_once(':').ok_or("Bad addon song")?;
        let state = app.state::<AppState>();
        let m = script_addon(&state, addon)?;
        use sha2::Digest;
        let key = format!("{:x}", sha2::Sha256::digest(rest.as_bytes()));
        let dir = cache.join("addon-audio");
        if let Some(p) = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.file_stem().is_some_and(|s| s.to_string_lossy() == key[..20])) {
            return Ok(Resolved::File(p.to_string_lossy().into()));
        }
        let v = addons::script::call(&m, "resolve", vec![serde_json::json!(id), serde_json::json!("stream")], std::time::Duration::from_secs(60)).map_err(|e| format!("{e:#}"))?;
        // Segmented FLAC (Tidal): fetched whole, then played.
        if let Some(segs) = segments(&v) {
            let headers: HashMap<String, String> = serde_json::from_value(v["headers"].clone()).unwrap_or_default();
            let out = dir.join(format!("{}.flac", &key[..20]));
            let started = std::time::Instant::now();
            dash::fetch_flac(&segs, &headers, &out, &|_| {}).map_err(|e| format!("Couldn't get this song from {}: {e:#}", m.name))?;
            log::info!("{}: {} segments in {:?}", m.name, segs.len(), started.elapsed());
            return Ok(Resolved::File(out.to_string_lossy().into()));
        }
        let url = v["url"].as_str().ok_or_else(|| format!("{} gave no address to play.", m.name))?.to_string();
        if v["via"].as_str() == Some("ytdlp") {
            let mut via = t.clone();
            via.path = format!("ytdl:{url}");
            return resolve_youtube(app, cache, &via).map(Resolved::File);
        }
        if !url.starts_with("https://") && !(cfg!(debug_assertions) && url.starts_with("http://127.0.0.1:")) {
            return Err(format!("{} gave an address ryTunes won't play.", m.name));
        }
        let headers: HashMap<String, String> = serde_json::from_value(v["headers"].clone()).unwrap_or_default();
        let ext = v["ext"].as_str().filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()) && e.len() <= 5).map(str::to_string).unwrap_or_else(|| podcasts::audio_ext(&url).to_string());
        return stream::open(&url, headers, &dir.join(format!("{}.{ext}", &key[..20]))).map(Resolved::Stream);
    }
    // Addon audio that isn't live: streamed with seeking, kept for a week.
    if let Some(url) = t.path.strip_prefix("url:") {
        use sha2::Digest;
        let name = format!("{:x}", sha2::Sha256::digest(url.as_bytes()));
        let final_path = cache.join("addon-audio").join(format!("{}.{}", &name[..20], podcasts::audio_ext(url)));
        if final_path.is_file() {
            return Ok(Resolved::File(final_path.to_string_lossy().into()));
        }
        return stream::open(url, HashMap::new(), &final_path).map(Resolved::Stream);
    }
    resolve_youtube(app, cache, t).map(Resolved::File)
}

/// A script addon's segmented audio: `{"segments": [init, media…], "ext": "flac"}`.
fn segments(v: &serde_json::Value) -> Option<Vec<String>> {
    let list: Vec<String> = v["segments"].as_array()?.iter().filter_map(|u| u.as_str().map(str::to_string)).collect();
    (list.len() >= 2 && v["ext"].as_str() == Some("flac")).then_some(list)
}

/// Removes cached addon audio older than a week.
fn prune_addon_audio(cache: &std::path::Path) {
    let week = std::time::Duration::from_secs(7 * 24 * 3600);
    for e in std::fs::read_dir(cache.join("addon-audio")).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > week) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Looks up the next YouTube track's stream address in the background so it
/// starts without waiting on yt-dlp.
fn prefetch_next(app: &AppHandle, s: &PlayerState) {
    let Some(i) = s.index else { return };
    let Some(next) = s.queue.get(i + 1) else { return };
    let Some(id) = next.path.strip_prefix("ytmusic:") else { return };
    let state = app.state::<AppState>();
    if state.stream_urls.lock().contains_key(id) {
        return;
    }
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        let _ = youtube_stream_url(&app, &id);
    });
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
        return match youtube::download::run_ytdlp(&exe, &args, youtube::download::DOWNLOAD_STALL, move |p| {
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
    for attempt in 0..ytdlp::attempts(&settings.cookies_from_browser) {
        let args = youtube::download::download_args("m4a", attempt, &settings.cookies_from_browser, &base, id);
        match youtube::download::run_ytdlp(&exe, &args, youtube::download::DOWNLOAD_STALL, |_| {}) {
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

/// ryTunes' log: <local data>/com.ryanmah.rytunes/logs/rytunes.log.
fn log_file_path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("com.ryanmah.rytunes").join("logs").join("rytunes.log"))
}

/// Writes log lines to the file and to stderr.
struct Tee(std::fs::File);
impl std::io::Write for Tee {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

#[tauri::command]
fn log_file() -> Option<String> {
    log_file_path().filter(|p| p.exists()).map(|p| p.to_string_lossy().into())
}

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

// ---- mVP: the music video channel ---------------------------------------

/// The next videos on the channel, built from what you listen to.
#[tauri::command]
async fn mvp_next(app: AppHandle, state: State<'_, AppState>, count: usize) -> Res<Vec<mvp::Video>> {
    let profile = state.library.lock().listening_profile(40).map_err(err)?;
    let seeds = mvp::seeds_from_profile(&profile);
    let out = state.mvp.next(&state.yt, seeds, count.clamp(1, 10)).await;
    // Keep the ones after these downloaded too.
    mvp_warm(app);
    out
}

/// How many videos past the ones the channel has taken are kept downloaded.
const MVP_AHEAD: usize = 3;

/// Keeps the next few videos on mVP's channel downloaded in the background
/// (one at a time), so opening mVP and moving on never waits.
fn mvp_warm(app: AppHandle) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let on = device_addon_on(&state.library.lock(), "mvp");
        let settings = state.yt_settings();
        let exe = youtube::ytdlp::find_ytdlp(Some(&settings.ytdlp_path));
        if let (true, Some(exe)) = (on, exe) {
            let profile = state.library.lock().listening_profile(40);
            if let Ok(profile) = profile {
                match state.mvp.ensure(&state.yt, mvp::seeds_from_profile(&profile), MVP_AHEAD + 4).await {
                    Ok(()) => {
                        for v in state.mvp.upcoming(MVP_AHEAD) {
                            if state.mvp.is_fetched(&v.id) {
                                continue;
                            }
                            if let Err(e) = state.mvp.fetch(&v.id, exe.clone(), settings.cookies_from_browser.clone(), mvp_progress(&app, &v.id)).await {
                                log::info!("mvp: couldn't fetch {} ahead of time: {}", v.id, e.lines().next().unwrap_or(""));
                            }
                        }
                    }
                    Err(e) => log::info!("mvp: no lineup yet: {e}"),
                }
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
}

fn mvp_progress(app: &AppHandle, id: &str) -> impl Fn(u8) + Send + Sync + 'static {
    let handle = app.clone();
    let vid = id.to_string();
    move |p: u8| {
        let _ = handle.emit("mvp-progress", serde_json::json!({ "id": vid, "percent": p }));
    }
}

/// Fetches a video (if it isn't already) and returns its address once it can play.
/// Progress goes out as "mvp-progress" { id, percent }.
#[tauri::command]
async fn mvp_prepare(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<String> {
    let settings = state.yt_settings();
    let exe = youtube::ytdlp::find_ytdlp(Some(&settings.ytdlp_path)).ok_or("mVP fetches videos with yt-dlp. Install it, or set its location in Settings → YouTube Music.")?;
    state.mvp.fetch(&id, exe, settings.cookies_from_browser.clone(), mvp_progress(&app, &id)).await?;
    if state.mvp_base.is_empty() {
        return Err("mVP couldn't start its video server.".into());
    }
    Ok(format!("{}{id}.mp4", state.mvp_base))
}

#[tauri::command]
fn mvp_seen(state: State<'_, AppState>, id: String) {
    state.mvp.seen(&id);
}

/// "Not for me": this video (and, with `artist`, everything by them) never again.
#[tauri::command]
fn mvp_ban(state: State<'_, AppState>, id: String, artist: Option<String>) {
    state.mvp.ban(&id, artist.as_deref());
}

#[tauri::command]
fn mvp_fullscreen(app: AppHandle, on: bool) -> Res<()> {
    let w = app.get_webview_window("main").ok_or("no window")?;
    w.set_fullscreen(on).map_err(err)
}

// ---- Set up ryTunes: the programs YouTube playback needs -----------------

#[tauri::command]
async fn setup_check(state: State<'_, AppState>) -> Res<Vec<setup::Tool>> {
    let configured = state.yt_settings().ytdlp_path;
    tauri::async_runtime::spawn_blocking(move || setup::check(Some(&configured))).await.map_err(err)
}

/// Installs yt-dlp, Deno or ffmpeg into ryTunes' tools folder. Progress goes
/// out as "setup-progress" { id, percent, text }.
#[tauri::command]
async fn setup_install(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<setup::Tool> {
    let configured = state.yt_settings().ytdlp_path;
    tauri::async_runtime::spawn_blocking(move || {
        let progress = |p: Option<u8>, text: &str| {
            let _ = app.emit("setup-progress", serde_json::json!({ "id": id, "percent": p, "text": text }));
        };
        let r = setup::install(&id, Some(&configured), &progress);
        if let Err(e) = &r {
            log::warn!("setup: installing {id} failed: {e}");
        }
        r
    })
    .await
    .map_err(err)?
}

// ---- New from your artists ---------------------------------------------

fn owned_albums(state: &AppState) -> std::collections::HashSet<(String, String)> {
    state.library.lock().albums().unwrap_or_default().into_iter().map(|a| (mvp::norm(&a.artist), mvp::norm(&a.title))).collect()
}

/// Recent and upcoming albums by the artists you listen to, as last checked.
/// Checks again in the background once a day; "new-releases" events bring the
/// list as it fills in.
#[tauri::command]
async fn new_releases(app: AppHandle, state: State<'_, AppState>) -> Res<Vec<new_releases::Release>> {
    let dir = app.path().app_data_dir().map_err(err)?;
    let store = new_releases::load(&dir);
    let shown = new_releases::shown(&store, &owned_albums(&state));
    if store.checked_day < new_releases::today() {
        refresh_new_releases(app.clone());
    }
    Ok(shown)
}

fn refresh_new_releases(app: AppHandle) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let profile = state.library.lock().listening_profile(60);
        if let (Ok(dir), Ok(profile)) = (app.path().app_data_dir(), profile) {
            let seeds = mvp::seeds_from_profile(&profile);
            if !seeds.is_empty() {
                let owned = owned_albums(&state);
                let store = new_releases::refresh(new_releases::load(&dir), seeds, |partial| {
                    let _ = app.emit("new-releases", new_releases::shown(partial, &owned));
                })
                .await;
                new_releases::save(&dir, &store);
                let _ = app.emit("new-releases", new_releases::shown(&store, &owned));
                log::info!("new releases: {} found", store.releases.len());
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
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

/// Copies dropped files and folders into the music folder and adds them,
/// reporting progress with "import-progress" and the result with "import-done".
#[tauri::command]
async fn import_paths(app: AppHandle, state: State<'_, AppState>, paths: Vec<String>) -> Res<usize> {
    let root = state.library.lock().setting(FOLDER_KEY).ok_or("Choose a music folder in Settings first.")?;
    let root = PathBuf::from(root);
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let files = tauri::async_runtime::spawn_blocking(move || import::collect(&paths)).await.map_err(err)?;
    if files.is_empty() {
        return Err("No music files there (ryTunes imports MP3, FLAC, M4A, Ogg, Opus, WAV, AIFF and similar).".into());
    }
    let total = files.len();
    let handle = app.clone();
    std::thread::spawn(move || {
        let state = handle.state::<AppState>();
        let mut report = import::ImportReport::default();
        for (i, f) in files.iter().enumerate() {
            let _ = handle.emit("import-progress", serde_json::json!({ "done": i, "total": total, "current": f.file_name().map(|n| n.to_string_lossy().to_string()) }));
            match import::place(f, &root) {
                Ok(import::Placed::Add(p)) => match state.library.lock().import_file(&p) {
                    Ok(_) => report.added += 1,
                    Err(e) => report.failed.push(format!("{}: {e}", f.display())),
                },
                Ok(import::Placed::Skip(p)) => {
                    // Make sure it's in the library even if the copy was made before.
                    let _ = state.library.lock().import_file(&p);
                    report.skipped += 1;
                }
                Err(e) => report.failed.push(format!("{}: {e}", f.display())),
            }
        }
        let _ = handle.emit("library-changed", ());
        let _ = handle.emit("import-done", &report);
    });
    Ok(total)
}

#[tauri::command]
async fn yt_retry(app: AppHandle, state: State<'_, AppState>, video_ids: Vec<String>) -> Res<usize> {
    // Addon songs (ids "addon:…" and "upgrade:…") retry through their addon.
    let (addon, yt): (Vec<String>, Vec<String>) = video_ids.into_iter().partition(|id| id.starts_with("addon:") || id.starts_with("upgrade:"));
    let n = if addon.is_empty() { 0 } else { retry_addon_failed(&app, Some(&addon)) };
    if yt.is_empty() {
        return Ok(n);
    }
    state.downloader.retry(Some(&yt)).map(|m| m + n).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn yt_retry_failed(app: AppHandle, state: State<'_, AppState>) -> Res<usize> {
    // Streaming addons' songs first: YouTube Music's retry can fail outright
    // (no yt-dlp) without stopping them.
    let addon = retry_addon_failed(&app, None);
    match state.downloader.retry(None) {
        Ok(n) => Ok(n + addon),
        Err(_) if addon > 0 => Ok(addon),
        Err(e) => Err(format!("{e:#}")),
    }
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

// ---- Devices -------------------------------------------------------------

const DEVICES_KEY: &str = "devices";

fn device_configs(state: &AppState) -> Vec<sync::DeviceConfig> {
    state.library.lock().setting(DEVICES_KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

#[tauri::command]
async fn device_drives() -> Res<Vec<sync::Drive>> {
    Ok(sync::drives())
}

#[tauri::command]
async fn device_list(state: State<'_, AppState>) -> Res<Vec<sync::DeviceConfig>> {
    Ok(device_configs(&state))
}

/// Saves a device's settings, keyed by the id file on the device (made on
/// first save), so players that mount at the same place keep their own.
/// Returns the settings with their id.
#[tauri::command]
async fn device_save(state: State<'_, AppState>, mut config: sync::DeviceConfig) -> Res<sync::DeviceConfig> {
    let here = sync::device_id(Path::new(&config.root));
    if config.id.is_empty() {
        config.id = sync::ensure_device_id(Path::new(&config.root)).unwrap_or_default();
    } else if here.as_ref().is_some_and(|h| *h != config.id) {
        return Err(format!("A different device is plugged in at {} now.", config.root));
    }
    let mut all = device_configs(&state);
    // This device's old entry, and settings from before ids at the same place.
    all.retain(|d| !(same_device(d, &config) || (d.id.is_empty() && d.root == config.root)));
    all.push(config.clone());
    let json = serde_json::to_string(&all).map_err(err)?;
    state.library.lock().set_setting(DEVICES_KEY, &json).map_err(err)?;
    Ok(config)
}

fn same_device(a: &sync::DeviceConfig, b: &sync::DeviceConfig) -> bool {
    if a.id.is_empty() || b.id.is_empty() {
        a.id.is_empty() && b.id.is_empty() && a.root == b.root
    } else {
        a.id == b.id
    }
}

/// Refuses to plan or sync one device's settings onto another that has taken
/// its place (two players that both mount as F:).
fn check_device(config: &sync::DeviceConfig) -> Res<()> {
    if config.id.is_empty() {
        return Ok(());
    }
    match sync::device_id(Path::new(&config.root)) {
        Some(id) if id == config.id => Ok(()),
        _ if !Path::new(&config.root).exists() => Err(format!("{} isn't plugged in.", config.name)),
        _ => Err(format!("A different device is plugged in at {}. Choose it in the list to set it up.", config.root)),
    }
}

#[tauri::command]
async fn device_forget(state: State<'_, AppState>, root: String, id: Option<String>) -> Res<()> {
    let mut all = device_configs(&state);
    let id = id.unwrap_or_default();
    all.retain(|d| if id.is_empty() { !(d.id.is_empty() && d.root == root) } else { d.id != id });
    let json = serde_json::to_string(&all).map_err(err)?;
    state.library.lock().set_setting(DEVICES_KEY, &json).map_err(err)
}

/// What a sync would copy and remove, without doing it.
#[tauri::command]
async fn device_plan(state: State<'_, AppState>, config: sync::DeviceConfig) -> Res<sync::Plan> {
    check_device(&config)?;
    // Before taking the library lock: current_folder takes it too.
    let root = current_folder(&state);
    let lib = state.library.lock();
    if ipod_sync(&lib, &config) {
        return ipod::plan(&lib, &config).map_err(|e| format!("{e:#}"));
    }
    let root = root.ok_or("Choose your music folder in Settings first.")?;
    sync::plan(&lib, &config, Path::new(&root)).map_err(|e| format!("{e:#}"))
}

/// Whether a device is an iPod to sync through its own database.
fn ipod_sync(lib: &Library, config: &sync::DeviceConfig) -> bool {
    config.ipod_database && device_addon_on(lib, "ipod") && ipod::is_ipod(Path::new(&config.root))
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SyncDone {
    root: String,
    /// The device's id, as the same mount can be a different player later.
    id: String,
    report: Option<sync::Report>,
    error: Option<String>,
}

/// Syncs in the background; progress arrives as `sync-progress`, the result as `sync-done`.
#[tauri::command]
async fn device_sync(app: AppHandle, state: State<'_, AppState>, config: sync::DeviceConfig) -> Res<()> {
    check_device(&config)?;
    if state.syncing.swap(true, Ordering::SeqCst) {
        return Err("A sync is already running.".into());
    }
    state.sync_cancel.store(false, Ordering::SeqCst);
    let lib_root = current_folder(&state).ok_or("Choose your music folder in Settings first.")?;
    let db_path = state.db_path.clone();
    let (cancel, busy) = (state.sync_cancel.clone(), state.syncing.clone());
    std::thread::spawn(move || {
        let result = Library::open(&db_path).and_then(|lib| {
            if ipod_sync(&lib, &config) {
                let sel = ipod::snapshot(&lib, &config)?;
                drop(lib);
                let h = app.clone();
                return ipod::run(&sel, &config, &cancel, move |p| {
                    let _ = h.emit("sync-progress", &p);
                });
            }
            let plan = sync::plan(&lib, &config, Path::new(&lib_root))?;
            let h = app.clone();
            sync::run(&config, &plan, &cancel, move |p| {
                let _ = h.emit("sync-progress", &p);
            })
        });
        busy.store(false, Ordering::SeqCst);
        let done = match result {
            Ok(r) => {
                // Remember when it last synced.
                let state = app.state::<AppState>();
                let mut all = device_configs(&state);
                if let Some(d) = all.iter_mut().find(|d| same_device(d, &config)) {
                    d.last_sync = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                }
                if let Ok(json) = serde_json::to_string(&all) {
                    let _ = state.library.lock().set_setting(DEVICES_KEY, &json);
                }
                SyncDone { root: config.root.clone(), id: config.id.clone(), report: Some(r), error: None }
            }
            Err(e) => SyncDone { root: config.root.clone(), id: config.id.clone(), report: None, error: Some(format!("{e:#}")) },
        };
        let _ = app.emit("sync-done", done);
    });
    Ok(())
}

// ---- iPod addon --------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct IpodStatus {
    ipods: Vec<ipod::Ipod>,
    /// An iPod is plugged in but not showing as a drive.
    unmounted: bool,
}

#[tauri::command]
async fn ipod_detect() -> Res<IpodStatus> {
    tauri::async_runtime::spawn_blocking(|| {
        let ipods = ipod::find();
        let unmounted = ipods.is_empty() && ipod::plugged_in_not_mounted();
        IpodStatus { ipods, unmounted }
    })
    .await
    .map_err(err)
}

#[tauri::command]
async fn ipod_rockbox_builds(target: String) -> Res<Vec<ipod::RockboxBuild>> {
    tauri::async_runtime::spawn_blocking(move || ipod::rockbox_builds(&target)).await.map_err(err)?.map_err(|e| {
        if e.downcast_ref::<reqwest::Error>().is_some_and(|r| r.is_connect() || r.is_timeout()) {
            "Couldn't reach download.rockbox.org. Check your internet connection.".to_string()
        } else {
            format!("Couldn't get the Rockbox builds: {e:#}")
        }
    })
}

/// Puts a Rockbox build on the iPod; "ipod-progress" events report the download.
#[tauri::command]
async fn ipod_install_rockbox(app: AppHandle, root: String, build: ipod::RockboxBuild) -> Res<()> {
    if !ipod::is_ipod(Path::new(&root)) {
        return Err("That isn't an iPod.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        ipod::install_rockbox(Path::new(&root), &build, |done, total| {
            let _ = app.emit("ipod-progress", serde_json::json!({ "done": done, "total": total }));
        })
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))
}

const INNIOASIS_UPDATER_KEY: &str = "innioasis_updater";
const INNIOASIS_MODEL_KEY: &str = "innioasis_model";
const INNIOASIS_LAST_KEY: &str = "innioasis_last";

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct InnioasisSetup {
    /// Innioasis Updater CE, if found.
    updater: Option<String>,
    updater_page: &'static str,
    model: String,
    /// The last package ryTunes handed to Updater CE.
    last: Option<serde_json::Value>,
    firmware_dir: String,
}

const MINI_POS_KEY: &str = "mini_player_position";

/// Swaps the main window for the MiniPlayer (`open`), or back. Closing the
/// MiniPlayer in any way brings the main window back.
#[tauri::command]
async fn mini_player(app: AppHandle, state: State<'_, AppState>, open: bool) -> Res<()> {
    let main = app.get_webview_window("main");
    if !open {
        if let Some(m) = app.get_webview_window("mini") {
            let _ = m.close();
        }
        if let Some(w) = main {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        return Ok(());
    }
    if let Some(m) = app.get_webview_window("mini") {
        let _ = m.show();
        let _ = m.set_focus();
    } else {
        const W: f64 = 400.0;
        const H: f64 = 132.0;
        // The last spot it was dragged to, if that screen is still there.
        let saved: Option<(f64, f64)> = state.library.lock().setting(MINI_POS_KEY).and_then(|j| serde_json::from_str(&j).ok()).filter(|(x, y): &(f64, f64)| {
            app.available_monitors().unwrap_or_default().iter().any(|m| {
                let s = m.scale_factor();
                let (pos, size) = (m.position().to_logical::<f64>(s), m.size().to_logical::<f64>(s));
                *x >= pos.x - 40.0 && *y >= pos.y - 20.0 && *x + 80.0 <= pos.x + size.width && *y + 40.0 <= pos.y + size.height
            })
        });
        let mut b = tauri::WebviewWindowBuilder::new(&app, "mini", tauri::WebviewUrl::App("index.html#mini".into()))
            .title("ryTunes MiniPlayer")
            .inner_size(W, H)
            .min_inner_size(W, H)
            .max_inner_size(W, H)
            .resizable(false)
            .maximizable(false)
            .decorations(false)
            .always_on_top(true)
            .background_color(tauri::window::Color(0, 0, 0, 255))
            .theme(Some(tauri::Theme::Dark));
        b = match saved {
            Some((x, y)) => b.position(x, y),
            None => {
                // Bottom right of the screen the main window is on.
                let spot = main.as_ref().and_then(|w| w.current_monitor().ok().flatten()).map(|m| {
                    let s = m.scale_factor();
                    let (pos, size) = (m.position().to_logical::<f64>(s), m.size().to_logical::<f64>(s));
                    (pos.x + size.width - W - 24.0, pos.y + size.height - H - 72.0)
                });
                match spot {
                    Some((x, y)) => b.position(x, y),
                    None => b.center(),
                }
            }
        };
        let mini = b.build().map_err(err)?;
        let handle = app.clone();
        let mini2 = mini.clone();
        mini.on_window_event(move |e| match e {
            tauri::WindowEvent::Moved(_) => {
                if let (Ok(p), Ok(s)) = (mini2.outer_position(), mini2.scale_factor()) {
                    let l = p.to_logical::<f64>(s);
                    let state = handle.state::<AppState>();
                    let _ = state.library.lock().set_setting(MINI_POS_KEY, &serde_json::to_string(&(l.x, l.y)).unwrap_or_default());
                }
            }
            tauri::WindowEvent::Destroyed => {
                if let Some(w) = handle.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            _ => {}
        });
    }
    if let Some(w) = main {
        let _ = w.hide();
    }
    Ok(())
}

#[tauri::command]
async fn shortcuts_get(app: AppHandle, state: State<'_, AppState>) -> Res<shortcuts::Status> {
    let settings = shortcuts::load(&app);
    let unavailable = state.shortcut_issues.lock().clone();
    Ok(shortcuts::Status { settings, unavailable })
}

#[tauri::command]
async fn shortcuts_set(app: AppHandle, state: State<'_, AppState>, settings: shortcuts::Settings) -> Res<shortcuts::Status> {
    state.library.lock().set_setting(shortcuts::KEY, &serde_json::to_string(&settings).map_err(err)?).map_err(err)?;
    let unavailable = shortcuts::apply(&app, &settings);
    *state.shortcut_issues.lock() = unavailable.clone();
    Ok(shortcuts::Status { settings, unavailable })
}

#[tauri::command]
async fn innioasis_detect() -> Res<innioasis::Detected> {
    tauri::async_runtime::spawn_blocking(innioasis::detect).await.map_err(err)
}

#[tauri::command]
async fn innioasis_setup(state: State<'_, AppState>) -> Res<InnioasisSetup> {
    let (configured, model, last) = {
        let lib = state.library.lock();
        (lib.setting(INNIOASIS_UPDATER_KEY), lib.setting(INNIOASIS_MODEL_KEY), lib.setting(INNIOASIS_LAST_KEY))
    };
    let updater = tauri::async_runtime::spawn_blocking(move || innioasis::find_updater(configured.as_deref())).await.map_err(err)?;
    Ok(InnioasisSetup {
        updater: updater.map(|p| p.to_string_lossy().into()),
        updater_page: innioasis::UPDATER_PAGE,
        model: model.filter(|m| m == "Y1" || m == "Y2").unwrap_or_else(|| "Y2".into()),
        last: last.and_then(|j| serde_json::from_str(&j).ok()),
        firmware_dir: innioasis::firmware_dir().to_string_lossy().into(),
    })
}

#[tauri::command]
async fn innioasis_set(state: State<'_, AppState>, model: Option<String>, updater: Option<String>) -> Res<()> {
    let lib = state.library.lock();
    if let Some(m) = model.filter(|m| m == "Y1" || m == "Y2") {
        lib.set_setting(INNIOASIS_MODEL_KEY, &m).map_err(err)?;
    }
    if let Some(u) = updater {
        lib.set_setting(INNIOASIS_UPDATER_KEY, &u).map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
async fn innioasis_catalogue(model: String, refresh: bool) -> Res<Vec<innioasis::Package>> {
    tauri::async_runtime::spawn_blocking(move || innioasis::catalogue(&model, refresh)).await.map_err(err)?.map_err(|e| format!("{e:#}"))
}

/// Installs a downloaded package from ryTunes with Innioasis Updater's
/// headless installer; "innioasis-flash" events report each step.
#[tauri::command]
async fn innioasis_flash(app: AppHandle, state: State<'_, AppState>, path: String, model: String, keep_data: bool) -> Res<()> {
    let configured = state.library.lock().setting(INNIOASIS_UPDATER_KEY);
    let updater = innioasis::find_updater(configured.as_deref()).ok_or("Installing needs Innioasis Updater (ryTunes uses its installer). Install it, or set where it is.")?;
    tauri::async_runtime::spawn_blocking(move || {
        innioasis::flash(&updater, std::path::Path::new(&path), &model, keep_data, |e| {
            let _ = app.emit("innioasis-flash", e);
        })
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn innioasis_flash_cancel() {
    innioasis::cancel_flash();
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RadioFirmware {
    path: String,
    /// Mounted drives with a Firmware folder (the player, or its SD card).
    targets: Vec<String>,
}

/// Gets system.img for Y2 Reborn's Wi-Fi and Bluetooth.
#[tauri::command]
async fn innioasis_reborn_radio(app: AppHandle) -> Res<RadioFirmware> {
    let path = tauri::async_runtime::spawn_blocking(move || {
        innioasis::reborn_radio_firmware(|done, total| {
            let _ = app.emit("innioasis-progress", serde_json::json!({ "url": innioasis::REBORN_RADIO_URL, "done": done, "total": total }));
        })
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))?;
    let targets = sync::drives().into_iter().map(|d| PathBuf::from(d.mount).join("Firmware")).filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).collect();
    Ok(RadioFirmware { path: path.to_string_lossy().into(), targets })
}

/// Copies system.img into Reborn's Firmware folder over MTP (downloading it
/// first if needed) and waits for Reborn to install it. "innioasis-radio"
/// events report { stage, done, total }.
#[tauri::command]
async fn innioasis_push_radio(app: AppHandle) -> Res<innioasis::RadioOutcome> {
    let a = app.clone();
    let img = tauri::async_runtime::spawn_blocking(move || {
        innioasis::reborn_radio_firmware(|done, total| {
            let _ = a.emit("innioasis-progress", serde_json::json!({ "url": innioasis::REBORN_RADIO_URL, "done": done, "total": total }));
            let _ = a.emit("innioasis-radio", serde_json::json!({ "stage": "download", "done": done, "total": total }));
        })
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("Couldn't get system.img: {e:#}"))?;
    let _ = app.emit("innioasis-radio", serde_json::json!({ "stage": "copy", "done": 0, "total": 0 }));
    let a = app.clone();
    let mut last = 0u64;
    let outcome = innioasis::push_radio_firmware(&img, move |done, total| {
        // About every 4 MB.
        if done - last >= 4 << 20 || done == total {
            last = done;
            let _ = a.emit("innioasis-radio", serde_json::json!({ "stage": if done == total { "installing" } else { "copy" }, "done": done, "total": total }));
        }
    })
    .await
    .map_err(|e| format!("{e:#}"))?;
    Ok(outcome)
}

/// Copies system.img into a Firmware folder on the player or its card.
#[tauri::command]
async fn innioasis_copy_radio(path: String, target: String) -> Res<()> {
    let src = PathBuf::from(&path);
    let dir = PathBuf::from(&target);
    if src.file_name().is_none_or(|n| n != "system.img") || !dir.is_dir() || dir.file_name().is_none_or(|n| !n.to_string_lossy().eq_ignore_ascii_case("firmware")) {
        return Err("That isn't a Firmware folder.".into());
    }
    tauri::async_runtime::spawn_blocking(move || std::fs::copy(&src, dir.join("system.img")).map(|_| ())).await.map_err(err)?.map_err(|e| format!("Couldn't copy system.img: {e}"))
}

/// Downloads a release's package; "innioasis-progress" events report progress.
#[tauri::command]
async fn innioasis_download(app: AppHandle, url: String, package: String, tag: String, asset: String, size: u64) -> Res<String> {
    let key = url.clone();
    tauri::async_runtime::spawn_blocking(move || {
        innioasis::download(&url, &package, &tag, &asset, size, |done, total| {
            let _ = app.emit("innioasis-progress", serde_json::json!({ "url": key, "done": done, "total": total }));
        })
    })
    .await
    .map_err(err)?
    .map(|p| p.to_string_lossy().into())
    .map_err(|e| {
        log::warn!("firmware download failed: {e:#}");
        format!("Couldn't download the firmware: {e:#}")
    })
}

/// Opens Innioasis Updater CE with a downloaded package.
#[tauri::command]
async fn innioasis_install(state: State<'_, AppState>, path: String, model: String, package: String, tag: String) -> Res<()> {
    let configured = state.library.lock().setting(INNIOASIS_UPDATER_KEY);
    let updater = innioasis::find_updater(configured.as_deref()).ok_or("Innioasis Updater isn't installed (or ryTunes can't find it).")?;
    if path.is_empty() {
        return innioasis::launch(&updater, None).map_err(|e| format!("{e:#}"));
    }
    innioasis::launch(&updater, Some(std::path::Path::new(&path))).map_err(|e| format!("{e:#}"))?;
    let last = serde_json::json!({ "model": model, "package": package, "tag": tag, "path": path, "at": chrono_now() });
    state.library.lock().set_setting(INNIOASIS_LAST_KEY, &last.to_string()).map_err(err)?;
    Ok(())
}

fn chrono_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[tauri::command]
async fn device_cancel(state: State<'_, AppState>) -> Res<()> {
    state.sync_cancel.store(true, Ordering::SeqCst);
    Ok(())
}

// ---- Podcasts ------------------------------------------------------------

#[tauri::command]
async fn podcast_search(term: String) -> Res<Vec<podcasts::SearchResult>> {
    podcasts::search(&term).await.map_err(|e| format!("{e:#}"))
}

async fn subscribe(state: &AppState, feed_url: &str) -> Result<i64, String> {
    let (info, eps) = podcasts::fetch_feed(feed_url).await.map_err(|e| format!("{e:#}"))?;
    state.library.lock().save_podcast(feed_url, &info, &eps).map_err(err)
}

#[tauri::command]
async fn podcast_subscribe(state: State<'_, AppState>, feed_url: String) -> Res<i64> {
    subscribe(&state, feed_url.trim()).await
}

#[tauri::command]
async fn podcast_unsubscribe(app: AppHandle, state: State<'_, AppState>, id: i64) -> Res<()> {
    state.library.lock().delete_podcast(id).map_err(err)?;
    let _ = std::fs::remove_dir_all(podcast_dl::dir(&app).join(id.to_string()));
    Ok(())
}

#[tauri::command]
async fn podcast_list(state: State<'_, AppState>) -> Res<Vec<library::Podcast>> {
    state.library.lock().podcasts().map_err(err)
}

#[tauri::command]
async fn podcast_episodes(state: State<'_, AppState>, id: i64, offset: usize) -> Res<Vec<library::PodcastEpisode>> {
    state.library.lock().podcast_episodes(id, 30, offset).map_err(err)
}

#[tauri::command]
async fn podcast_latest(state: State<'_, AppState>) -> Res<Vec<library::PodcastEpisode>> {
    state.library.lock().latest_episodes(30).map_err(err)
}

#[tauri::command]
async fn podcast_mark(state: State<'_, AppState>, id: i64, played: bool) -> Res<()> {
    state.library.lock().mark_episode(id, played).map_err(err)
}

/// Re-reads feeds: one podcast, or every one when `id` is None.
#[tauri::command]
async fn podcast_refresh(state: State<'_, AppState>, id: Option<i64>) -> Res<u32> {
    let feeds: Vec<String> = state.library.lock().podcasts().map_err(err)?.into_iter().filter(|p| id.map(|i| i == p.id).unwrap_or(true)).map(|p| p.feed_url).collect();
    let mut ok = 0;
    for f in feeds {
        if subscribe(&state, &f).await.is_ok() {
            ok += 1;
        }
    }
    Ok(ok)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportResult {
    added: u32,
    failed: Vec<String>,
}

/// Imports an OPML file (Pocket Casts and most podcast apps can export one).
#[tauri::command]
async fn podcast_import_opml(state: State<'_, AppState>, path: String) -> Res<ImportResult> {
    let xml = std::fs::read_to_string(&path).map_err(|e| format!("Couldn't read {path}: {e}"))?;
    let feeds = podcasts::parse_opml(&xml).map_err(|e| format!("{e:#}"))?;
    let mut result = ImportResult { added: 0, failed: vec![] };
    for chunk in feeds.chunks(4) {
        let fetched = futures::future::join_all(chunk.iter().map(|(_, url)| podcasts::fetch_feed(url))).await;
        for ((title, url), r) in chunk.iter().zip(fetched) {
            match r.map_err(|e| format!("{e:#}")).and_then(|(info, eps)| state.library.lock().save_podcast(url, &info, &eps).map_err(err)) {
                Ok(_) => result.added += 1,
                Err(e) => result.failed.push(format!("{}: {e}", if title.is_empty() { url } else { title })),
            }
        }
    }
    Ok(result)
}

#[tauri::command]
async fn podcast_export_opml(state: State<'_, AppState>, path: String) -> Res<u32> {
    let pods = state.library.lock().podcasts().map_err(err)?;
    let feeds: Vec<(String, String)> = pods.iter().map(|p| (p.title.clone(), p.feed_url.clone())).collect();
    std::fs::write(&path, podcasts::write_opml(&feeds)).map_err(|e| format!("Couldn't write {path}: {e}"))?;
    Ok(feeds.len() as u32)
}

#[tauri::command]
fn podcast_settings_get(app: AppHandle) -> podcast_dl::Settings {
    podcast_dl::load(&app)
}

#[tauri::command]
fn podcast_settings_set(app: AppHandle, state: State<'_, AppState>, settings: podcast_dl::Settings) -> Res<()> {
    let j = serde_json::to_string(&settings).map_err(err)?;
    state.library.lock().set_setting(podcast_dl::KEY, &j).map_err(err)?;
    std::thread::spawn(move || podcast_dl::tidy(&app));
    Ok(())
}

#[tauri::command]
fn podcast_show_settings_set(app: AppHandle, state: State<'_, AppState>, id: i64, settings: podcast_dl::ShowSettings) -> Res<()> {
    state.library.lock().set_podcast_settings(id, &settings).map_err(err)?;
    std::thread::spawn(move || podcast_dl::tidy(&app));
    Ok(())
}

/// Saves episodes to this computer.
#[tauri::command]
fn podcast_download(app: AppHandle, ids: Vec<i64>) {
    for id in ids {
        podcast_dl::enqueue(&app, id, "manual");
    }
}

#[tauri::command]
fn podcast_remove_download(app: AppHandle, state: State<'_, AppState>, ids: Vec<i64>) -> Res<()> {
    for id in ids {
        let e = state.library.lock().podcast_episode(id).map_err(err)?;
        if let Some(e) = e {
            podcast_dl::remove(&app, &e).map_err(err)?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PodcastDownloads {
    episodes: Vec<library::PodcastEpisode>,
    queued: Vec<i64>,
    bytes: u64,
}

#[tauri::command]
fn podcast_downloads(app: AppHandle, state: State<'_, AppState>) -> Res<PodcastDownloads> {
    Ok(PodcastDownloads { episodes: state.library.lock().downloaded_episodes().map_err(err)?, queued: podcast_dl::queued(), bytes: podcast_dl::used_bytes(&app) })
}

/// Plays episodes in order from `start`, each resuming where it was left.
#[tauri::command]
async fn podcast_play(state: State<'_, AppState>, ids: Vec<i64>, start: usize) -> Res<()> {
    let queue: Vec<Track> = {
        let lib = state.library.lock();
        let pods = lib.podcasts().map_err(err)?;
        ids.iter()
            .filter_map(|id| lib.podcast_episode(*id).ok().flatten())
            .map(|e| {
                let pod = pods.iter().find(|p| p.id == e.podcast_id);
                Track {
                    id: podcasts::queue_id(e.id),
                    path: format!("podcast:{}", e.id),
                    title: e.title.clone(),
                    artist: e.podcast_title.clone(),
                    album: e.podcast_title.clone(),
                    album_artist: pod.map(|p| p.author.clone()).unwrap_or_default(),
                    year: None,
                    track_no: None,
                    disc_no: None,
                    duration_ms: e.duration_sec * 1000,
                    format: "Podcast".into(),
                    sample_rate: None,
                    bitrate: None,
                    added_at: 0,
                    album_id: format!("pod:{}", e.podcast_id),
                    play_count: 0,
                    last_played: None,
                    favourite: false,
                    youtube_id: None,
                    art_url: Some(if e.image.is_empty() { pod.map(|p| p.image.clone()).unwrap_or_default() } else { e.image.clone() }).filter(|u| !u.is_empty()),
                    // Where it was left; or, new, past the show's intro if one is set.
                    resume_ms: if e.played {
                        None
                    } else if e.position_ms > 0 {
                        Some(e.position_ms)
                    } else {
                        pod.map(|p| p.settings.skip_intro_sec as u64 * 1000).filter(|ms| *ms > 0)
                    },
                    artist_link: None,
                }
            })
            .collect()
    };
    if queue.is_empty() {
        return Err("Nothing to play".into());
    }
    state.player.send(Command::Load { queue, start: start.min(ids.len().saturating_sub(1)) });
    Ok(())
}

// ---- Radio (NTS) ---------------------------------------------------------

#[tauri::command]
async fn update_check() -> Res<update::UpdateCheck> {
    tauri::async_runtime::spawn_blocking(update::check).await.map_err(|e| e.to_string())
}

/// Downloads the newest build and starts installing it; quits when the
/// installer or the new copy takes over.
#[tauri::command]
async fn update_install(app: AppHandle) -> Res<String> {
    let check = tauri::async_runtime::spawn_blocking(update::check).await.map_err(|e| e.to_string())?;
    if let Some(e) = check.error {
        return Err(e);
    }
    let release = check.latest.ok_or("No ryTunes build found on GitHub.")?;
    let asset = release.asset.ok_or("That build has no file for this computer yet.")?;
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("updates");
    let a = app.clone();
    let file = tauri::async_runtime::spawn_blocking(move || {
        update::download(&asset, &dir, |done, total| {
            let _ = a.emit("update-progress", serde_json::json!({ "done": done, "total": total }));
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    let quit = update::install(&file, check.method)?;
    if quit {
        // Give the installer a moment to start before getting out of its way.
        let a = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(800));
            a.exit(0);
        });
        Ok("restarting".into())
    } else {
        Ok(match check.method {
            "dmg" => "Opened the disk image: drag ryTunes into Applications, replacing the old copy, then reopen it.".into(),
            _ => "Opened the package in your software installer: finish installing there, then reopen ryTunes.".into(),
        })
    }
}

#[tauri::command]
async fn nts_search(state: State<'_, AppState>, query: String) -> Res<nts::RadioSearch> {
    state.nts.search(&query).await.map_err(|e| format!("{e:#}"))
}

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
        resume_ms: None,
        artist_link: None,
    }
}

// ---- YouTube Music account ----

fn yt_session_file(state: &AppState) -> PathBuf {
    state.db_path.parent().map(|d| d.join("youtube-session.txt")).unwrap_or_else(|| PathBuf::from("youtube-session.txt"))
}

/// Uses the session file if it holds a signed-in session.
fn yt_load_session(state: &AppState) -> bool {
    let file = yt_session_file(state);
    match youtube::account::Auth::load(&file) {
        Some(auth) => {
            state.yt.set_auth(Some(auth));
            youtube::account::set_cookie_file(Some(file));
            true
        }
        None => {
            state.yt.set_auth(None);
            youtube::account::set_cookie_file(None);
            false
        }
    }
}

#[tauri::command]
async fn yt_account(state: State<'_, AppState>) -> Res<Option<youtube::parser::YtAccount>> {
    if !state.yt.signed_in() && !(cfg!(debug_assertions) && std::env::var_os("RYTUNES_YT_SIGNED_IN").is_some()) {
        return Ok(None);
    }
    state.yt.account().await.map(Some).map_err(|e| format!("{e:#}"))
}

/// Signs in with the session from a browser (read by yt-dlp).
#[tauri::command]
async fn yt_sign_in_browser(state: State<'_, AppState>, browser: String) -> Res<youtube::parser::YtAccount> {
    let settings = state.yt_settings();
    let exe = ytdlp::find_ytdlp(Some(&settings.ytdlp_path)).ok_or("Signing in from a browser uses yt-dlp. Install it first, or import a cookies.txt file instead.")?;
    let file = yt_session_file(&state);
    let tmp = file.with_extension("new");
    let _ = std::fs::remove_file(&tmp);
    let (t, b) = (tmp.clone(), browser.clone());
    let out = tauri::async_runtime::spawn_blocking(move || {
        ytdlp::command(&exe)
            .args(["--cookies-from-browser", &b, "--cookies"])
            .arg(&t)
            .args(["--skip-download", "--flat-playlist", "--playlist-items", "1", "--no-warnings", "-J", "https://www.youtube.com/playlist?list=LM"])
            .stdin(std::process::Stdio::null())
            .output()
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("Couldn't start yt-dlp: {e}"))?;
    let session = youtube::account::Auth::load(&tmp);
    if session.is_none() {
        let _ = std::fs::remove_file(&tmp);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let chromium = matches!(browser.as_str(), "chrome" | "edge" | "brave" | "chromium" | "opera" | "vivaldi");
        let hint = if cfg!(windows) && chromium {
            " On Windows, Chrome-family browsers lock their cookies away from other apps: sign in to YouTube in Firefox and choose Firefox, or import a cookies.txt file."
        } else {
            " Make sure you're signed in to music.youtube.com in that browser, then try again (closing the browser first can help)."
        };
        let detail = stderr.lines().rev().find(|l| l.contains("ERROR")).map(|l| format!(" ({})", l.trim())).unwrap_or_default();
        return Err(format!("No signed-in YouTube session found in {browser}.{hint}{detail}"));
    }
    youtube::account::restrict(&tmp);
    std::fs::rename(&tmp, &file).map_err(err)?;
    yt_load_session(&state);
    match state.yt.account().await {
        Ok(a) => Ok(a),
        Err(e) => {
            let _ = std::fs::remove_file(&file);
            yt_load_session(&state);
            Err(format!("{e:#}"))
        }
    }
}

/// Signs in with a cookies.txt the person exported.
#[tauri::command]
async fn yt_sign_in_file(state: State<'_, AppState>, path: String) -> Res<youtube::parser::YtAccount> {
    let file = yt_session_file(&state);
    let tmp = file.with_extension("new");
    youtube::account::import_file(std::path::Path::new(&path), &tmp).map_err(|e| format!("{e:#}"))?;
    std::fs::rename(&tmp, &file).map_err(err)?;
    yt_load_session(&state);
    match state.yt.account().await {
        Ok(a) => Ok(a),
        Err(e) => {
            let _ = std::fs::remove_file(&file);
            yt_load_session(&state);
            Err(format!("{e:#}"))
        }
    }
}

#[tauri::command]
async fn yt_sign_out(state: State<'_, AppState>) -> Res<()> {
    let _ = std::fs::remove_file(yt_session_file(&state));
    yt_load_session(&state);
    Ok(())
}

#[tauri::command]
async fn yt_library_playlists(state: State<'_, AppState>) -> Res<Vec<youtube::parser::YtPlaylistCard>> {
    state.yt.library_playlists().await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn yt_playlist(state: State<'_, AppState>, id: String) -> Res<YtAlbum> {
    state.yt.playlist(&id).await.map_err(|e| format!("{e:#}"))
}

const ADDONS_KEY: &str = "addons";
const ADDONS_OFF_KEY: &str = "addons_disabled";

fn installed_addons(lib: &Library) -> Vec<addons::Installed> {
    lib.setting(ADDONS_KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

fn disabled_builtins(lib: &Library) -> Vec<String> {
    lib.setting(ADDONS_OFF_KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

const ASSISTANT_REMOVED_KEY: &str = "assistant_removed";
const BUNDLED_KEY: &str = "bundled_addons";

/// Features inside ryTunes packaged as addons: they can be removed and added
/// back from their zip, and the device ones switched off.
const BUILTINS: &[(&str, &str)] = &[
    ("assistant", include_str!("../../addons/assistant/manifest.json")),
    ("innioasis", include_str!("../../addons/innioasis/manifest.json")),
    ("ipod", include_str!("../../addons/ipod/manifest.json")),
    ("mvp", include_str!("../../addons/mvp/manifest.json")),
];
const BUILTINS_REMOVED_KEY: &str = "builtins_removed";

fn builtin_manifest(id: &str) -> Option<addons::Manifest> {
    let (_, json) = BUILTINS.iter().find(|(i, _)| *i == id)?;
    let mut m: addons::Manifest = serde_json::from_str(json).ok()?;
    m.builtin = true;
    Some(m)
}

fn removed_builtins(lib: &Library) -> Vec<String> {
    let mut v: Vec<String> = lib.setting(BUILTINS_REMOVED_KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    if lib.setting(ASSISTANT_REMOVED_KEY).as_deref() == Some("1") && !v.iter().any(|x| x == "assistant") {
        v.push("assistant".into());
    }
    v
}

fn set_builtin_removed(lib: &Library, id: &str, removed: bool) -> Result<(), String> {
    let mut v = removed_builtins(lib);
    v.retain(|x| x != id);
    if removed {
        v.push(id.to_string());
    }
    if id == "assistant" {
        lib.set_setting(ASSISTANT_REMOVED_KEY, if removed { "1" } else { "0" }).map_err(err)?;
    }
    lib.set_setting(BUILTINS_REMOVED_KEY, &serde_json::to_string(&v).map_err(err)?).map_err(err)
}

/// Whether a device addon (Innioasis, iPod) is installed and switched on.
fn device_addon_on(lib: &Library, id: &str) -> bool {
    !removed_builtins(lib).iter().any(|x| x == id) && !disabled_builtins(lib).iter().any(|x| x == id)
}

/// Addons that come with ryTunes (NTS) are installed once, like any zip
/// addon, so they can be removed for good. NTS used to be built in: whether
/// it was switched on carries over.
fn install_bundled(app: &AppHandle) {
    const NTS: &[(&str, &[u8])] = &[("manifest.json", include_bytes!("../../addons/nts/manifest.json")), ("main.js", include_bytes!("../../addons/nts/main.js"))];
    let state = app.state::<AppState>();
    let lib = state.library.lock();
    let mut done: Vec<String> = lib.setting(BUNDLED_KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    for (id, files) in [("nts", NTS)] {
        let mut list = installed_addons(&lib);
        if done.iter().any(|d| d == id) {
            // Already offered: update it if this ryTunes carries a newer one.
            let bundled = files.iter().find(|(n, _)| *n == "manifest.json").and_then(|(_, b)| serde_json::from_slice::<addons::Manifest>(b).ok()).map(|m| m.version).unwrap_or_default();
            if let Some(a) = list.iter_mut().find(|a| a.manifest.id == id && a.manifest.kind == "script") {
                if newer(&bundled, &a.manifest.version) {
                    match addons::script::install_files(files) {
                        Ok(m) => {
                            a.manifest = m;
                            let _ = lib.set_setting(ADDONS_KEY, &serde_json::to_string(&list).unwrap_or_default());
                        }
                        Err(e) => log::warn!("couldn't update the bundled {id} addon: {e:#}"),
                    }
                }
            }
            continue;
        }
        if !list.iter().any(|a| a.manifest.id == id) {
            match addons::script::install_files(files) {
                Ok(m) => {
                    let enabled = !disabled_builtins(&lib).iter().any(|x| x == id);
                    list.push(addons::Installed { manifest_url: format!("zip:{id}"), manifest: m, enabled });
                    let _ = lib.set_setting(ADDONS_KEY, &serde_json::to_string(&list).unwrap_or_default());
                }
                Err(e) => {
                    log::warn!("couldn't install the bundled {id} addon: {e:#}");
                    continue;
                }
            }
        }
        done.push(id.to_string());
    }
    let _ = lib.set_setting(BUNDLED_KEY, &serde_json::to_string(&done).unwrap_or_default());
}

/// Whether version `a` is newer than `b` ("1.10.0" > "1.9.2").
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|x| x.trim().parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a) > parts(b)
}

#[tauri::command]
async fn addons_list(state: State<'_, AppState>) -> Res<Vec<addons::AddonInfo>> {
    let lib = state.library.lock();
    let mut out = vec![];
    let removed = removed_builtins(&lib);
    for (id, _) in BUILTINS.iter().filter(|(id, _)| !removed.iter().any(|r| r == id)) {
        let Some(manifest) = builtin_manifest(id) else { continue };
        let enabled = if *id == "assistant" { lib.setting(mcp::SETTING_KEY).as_deref() == Some("1") } else { device_addon_on(&lib, id) };
        out.push(addons::AddonInfo { enabled, manifest, manifest_url: String::new() });
    }
    out.extend(installed_addons(&lib).into_iter().map(|a| addons::AddonInfo { manifest: a.manifest, enabled: a.enabled, manifest_url: a.manifest_url }));
    Ok(out)
}

#[tauri::command]
async fn addon_install(state: State<'_, AppState>, url: String) -> Res<addons::Manifest> {
    let url = url.trim().to_string();
    let m = addons::fetch_manifest(&url).await.map_err(|e| format!("{e:#}"))?;
    let lib = state.library.lock();
    let mut list = installed_addons(&lib);
    if m.kind == "builtin" {
        return Err("That addon can only be installed from its zip file.".into());
    }
    list.retain(|a| a.manifest.id != m.id);
    list.push(addons::Installed { manifest_url: url, manifest: m.clone(), enabled: true });
    lib.set_setting(ADDONS_KEY, &serde_json::to_string(&list).map_err(err)?).map_err(err)?;
    Ok(m)
}

/// Installs an addon from a zip file.
#[tauri::command]
async fn addon_install_file(state: State<'_, AppState>, path: String) -> Res<addons::Manifest> {
    let p = PathBuf::from(&path);
    let m = tauri::async_runtime::spawn_blocking(move || addons::script::install_zip(&p)).await.map_err(err)?.map_err(|e| format!("{e:#}"))?;
    let lib = state.library.lock();
    if m.kind == "builtin" {
        // Adds the built-in feature back; it's switched on from its row.
        set_builtin_removed(&lib, &m.id, false)?;
        return Ok(m);
    }
    let mut list = installed_addons(&lib);
    // An update keeps the addon's place and whether it's on.
    let new = addons::Installed { manifest_url: format!("zip:{}", m.id), manifest: m.clone(), enabled: true };
    match list.iter_mut().find(|a| a.manifest.id == m.id) {
        Some(a) => *a = addons::Installed { enabled: a.enabled, ..new },
        None => list.push(new),
    }
    lib.set_setting(ADDONS_KEY, &serde_json::to_string(&list).map_err(err)?).map_err(err)?;
    Ok(m)
}

fn script_addon(state: &AppState, id: &str) -> Result<addons::Manifest, String> {
    installed_addons(&state.library.lock())
        .into_iter()
        .find(|a| a.manifest.id == id && a.manifest.kind == "script")
        .map(|a| a.manifest)
        .ok_or_else(|| "That addon isn't installed.".to_string())
}

/// Calls a script addon's function off the async runtime.
async fn script_call(m: addons::Manifest, func: &str, args: Vec<serde_json::Value>, timeout: std::time::Duration) -> Result<serde_json::Value, String> {
    let func = func.to_string();
    tauri::async_runtime::spawn_blocking(move || addons::script::call(&m, &func, args, timeout)).await.map_err(err)?.map_err(|e| format!("{e:#}"))
}

/// A script addon's settings, with saved passwords blanked out (and marked).
#[tauri::command]
fn addon_settings(state: State<AppState>, id: String) -> Res<serde_json::Value> {
    let m = script_addon(&state, &id)?;
    let mut v = addons::script::settings(&id);
    for f in m.settings.iter().filter(|f| f.kind == "password") {
        let has = v.get(&f.key).and_then(|x| x.as_str()).is_some_and(|x| !x.is_empty());
        v[&f.key] = serde_json::json!("");
        v[format!("{}__saved", f.key)] = serde_json::json!(has);
    }
    Ok(v)
}

/// Saves settings; an empty password field keeps the saved one.
#[tauri::command]
fn addon_set_settings(state: State<AppState>, id: String, values: serde_json::Value) -> Res<()> {
    let m = script_addon(&state, &id)?;
    let old = addons::script::settings(&id);
    let mut v = values;
    for f in m.settings.iter().filter(|f| f.kind == "password") {
        if v.get(&f.key).and_then(|x| x.as_str()).is_none_or(|x| x.is_empty()) {
            v[&f.key] = old.get(&f.key).cloned().unwrap_or_default();
        }
    }
    addons::script::set_settings(&m, v).map_err(|e| format!("{e:#}"))
}

/// Runs one of the addon's actions ("signIn"…); may wait on the browser.
#[tauri::command]
async fn addon_action(state: State<'_, AppState>, id: String, action: String) -> Res<serde_json::Value> {
    let m = script_addon(&state, &id)?;
    if !m.actions.iter().any(|a| a.id == action) && action != "status" {
        return Err("Unknown action".into());
    }
    script_call(m, &action, vec![], std::time::Duration::from_secs(330)).await
}

#[tauri::command]
async fn addon_remove(state: State<'_, AppState>, id: String) -> Res<()> {
    if id == "assistant" {
        let lib = state.library.lock();
        lib.set_setting(mcp::SETTING_KEY, "0").map_err(err)?;
        mcp::stop();
        return set_builtin_removed(&lib, "assistant", true);
    }
    if builtin_manifest(&id).is_some() {
        return set_builtin_removed(&state.library.lock(), &id, true);
    }
    let removed = {
        let lib = state.library.lock();
        let mut list = installed_addons(&lib);
        let script = list.iter().any(|a| a.manifest.id == id && a.manifest.kind == "script");
        list.retain(|a| a.manifest.id != id);
        lib.set_setting(ADDONS_KEY, &serde_json::to_string(&list).map_err(err)?).map_err(err)?;
        script
    };
    if removed {
        addons::script::uninstall(&id);
    }
    Ok(())
}

#[tauri::command]
async fn addon_set_enabled(app: AppHandle, state: State<'_, AppState>, id: String, enabled: bool) -> Res<()> {
    if id == "assistant" {
        return mcp_set_enabled(app, state, enabled).await;
    }
    let lib = state.library.lock();
    if builtin_manifest(&id).is_some() {
        let mut off = disabled_builtins(&lib);
        off.retain(|x| x != &id);
        if !enabled {
            off.push(id.clone());
        }
        return lib.set_setting(ADDONS_OFF_KEY, &serde_json::to_string(&off).map_err(err)?).map_err(err);
    }
    let mut list = installed_addons(&lib);
    for a in &mut list {
        if a.manifest.id == id {
            a.enabled = enabled;
        }
    }
    lib.set_setting(ADDONS_KEY, &serde_json::to_string(&list).map_err(err)?).map_err(err)
}

/// One of an addon's pages: `kind` is "home", "browse" (arg = page id) or "search" (arg = query).
#[tauri::command]
async fn addon_page(state: State<'_, AppState>, id: String, kind: String, arg: String) -> Res<addons::Page> {
    let r = {
        let m = installed_addons(&state.library.lock()).into_iter().find(|a| a.manifest.id == id).map(|a| a.manifest).ok_or("That addon isn't installed.")?;
        if m.kind == "script" {
            let (func, args) = match kind.as_str() {
                "home" => ("home", vec![]),
                "search" => ("search", vec![serde_json::json!(arg)]),
                _ => ("browse", vec![serde_json::json!(arg)]),
            };
            let v = script_call(m.clone(), func, args, std::time::Duration::from_secs(90)).await?;
            let page: addons::Page = serde_json::from_value(v).map_err(|e| format!("{} sent something that isn't a page: {e}", m.name))?;
            return Ok(addons::sanitize_for(page, true));
        }
        match kind.as_str() {
            "home" => addons::web_page(&m, "home", &[]).await,
            "search" => addons::web_page(&m, "search", &[("q", arg.as_str())]).await,
            _ => addons::web_page(&m, "browse", &[("id", arg.as_str())]).await,
        }
    };
    r.map_err(|e| format!("{e:#}"))
}

/// What to look for on YouTube Music for an addon song.
fn wanted(i: &addons::Item) -> matching::Wanted {
    let m = i.meta.clone().unwrap_or_default();
    matching::Wanted {
        title: i.title.clone(),
        artist: if m.artist.is_empty() { i.subtitle.clone() } else { m.artist },
        album: m.album,
        duration_ms: if m.duration_ms > 0 { m.duration_ms } else { i.duration * 1000 },
        track_no: m.track_no,
        year: m.year,
        image: i.image.clone(),
    }
}

/// Downloads an addon's songs into the library: matched songs through the
/// YouTube Music downloader, others (bought Qobuz albums…) from the addon.
#[tauri::command]
async fn addon_download(app: AppHandle, state: State<'_, AppState>, addon: String, items: Vec<addons::Item>) -> Res<usize> {
    let mut yt = vec![];
    let mut direct = vec![];
    let mut missing = vec![];
    for i in &items {
        match i.play.as_ref().map(|p| p.via.as_str()) {
            Some("match") => match matching::find(&state.yt, &wanted(i)).await {
                Ok(found) => yt.push(matching::as_download(&wanted(i), &found)),
                Err(e) => missing.push(e),
            },
            Some("resolve") if i.download => direct.push(i.clone()),
            _ => {}
        }
    }
    let queued = yt.len() + direct.len();
    if queued == 0 {
        return Err(missing.first().cloned().unwrap_or_else(|| "Nothing here can be downloaded.".into()));
    }
    if !yt.is_empty() {
        state.downloader.enqueue(yt, "").map_err(|e| format!("{e:#}"))?;
    }
    if !direct.is_empty() {
        let m = script_addon(&state, &addon)?;
        let app = app.clone();
        std::thread::spawn(move || addon_download_files(&app, &m, direct));
    }
    if !missing.is_empty() {
        let _ = app.emit("notify", format!("{} of {} songs weren't found on YouTube Music", missing.len(), items.len()));
    }
    Ok(queued)
}

/// Downloads one of an addon's songs to `stem`.<ext>; returns the file.
fn fetch_addon_audio(m: &addons::Manifest, i: &addons::Item, stem: &Path, client: &reqwest::blocking::Client, progress: &(dyn Fn(u8) + Sync)) -> Result<PathBuf, String> {
    let id = &i.play.as_ref().ok_or("no audio")?.url;
    let v = addons::script::call(m, "resolve", vec![serde_json::json!(id), serde_json::json!("download")], std::time::Duration::from_secs(120)).map_err(|e| format!("{e:#}"))?;
    if let Some(segs) = segments(&v) {
        let headers: HashMap<String, String> = serde_json::from_value(v["headers"].clone()).unwrap_or_default();
        let file = stem.with_extension("flac");
        dash::fetch_flac(&segs, &headers, &file, progress).map_err(|e| format!("{e:#}"))?;
        return Ok(file);
    }
    let url = v["url"].as_str().ok_or("The addon gave no download address.")?;
    if !url.starts_with("https://") && !(cfg!(debug_assertions) && url.starts_with("http://127.0.0.1:")) {
        return Err("The download address isn't https.".into());
    }
    let ext = v["ext"].as_str().filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()) && e.len() <= 5).map(str::to_string).unwrap_or_else(|| podcasts::audio_ext(url).to_string());
    let file = stem.with_extension(ext);
    let mut resp = client.get(url).send().and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let total = resp.content_length().unwrap_or(0);
    let mut out = std::fs::File::create(&file).map_err(|e| e.to_string())?;
    let (mut got, mut buf, mut shown) = (0u64, vec![0u8; 64 * 1024], 0u8);
    loop {
        let n = std::io::Read::read(&mut resp, &mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut out, &buf[..n]).map_err(|e| e.to_string())?;
        got += n as u64;
        if total > 0 {
            let pct = (got * 100 / total).min(99) as u8;
            if pct != shown {
                shown = pct;
                progress(pct);
            }
        }
    }
    Ok(file)
}

/// The library's copy of an addon song, if it has one: same album (by name
/// and artist) and the same song on it.
fn library_copy(state: &AppState, i: &addons::Item) -> Option<library::Track> {
    let meta = i.meta.as_ref()?;
    if meta.album.is_empty() {
        return None;
    }
    let album = addon_album_in_library_inner(state, std::slice::from_ref(i))?;
    let tracks = state.library.lock().album_tracks(&album).ok()?;
    upgrade::match_tracks(&tracks, std::slice::from_ref(i)).into_iter().next().map(|(t, _)| t)
}

/// An entry in the Downloads list for a song from an addon.
fn addon_dl_item(id: String, m: &addons::Manifest, title: &str, artist: &str, album: &str, image: &str, upgrade: bool) -> youtube::download::DlItem {
    youtube::download::DlItem {
        video_id: id,
        title: title.to_string(),
        artist: artist.to_string(),
        album: album.to_string(),
        thumbnail: image.to_string(),
        status: DlStatus::Queued,
        progress: 0,
        error: None,
        path: None,
        source: Some(if upgrade { format!("{} upgrade", m.name) } else { m.name.clone() }),
        note: None,
        detail: None,
    }
}

/// Failed addon downloads and upgrades, kept so Retry can run them again.
enum AddonRetry {
    Download(addons::Manifest, addons::Item),
    Upgrade(addons::Manifest, library::Track, addons::Item),
}
static ADDON_RETRY: std::sync::LazyLock<Mutex<HashMap<String, AddonRetry>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// Runs failed addon downloads and upgrades again; returns how many.
fn retry_addon_failed(app: &AppHandle, only: Option<&[String]>) -> usize {
    let state = app.state::<AppState>();
    let ids: Vec<String> = state.downloader.failed_external().into_iter().filter(|id| only.is_none_or(|o| o.contains(id))).collect();
    let (mut downloads, mut upgrades): (HashMap<String, (addons::Manifest, Vec<addons::Item>)>, Vec<(addons::Manifest, library::Track, addons::Item)>) = (HashMap::new(), vec![]);
    {
        let mut reg = ADDON_RETRY.lock();
        for id in &ids {
            match reg.remove(id) {
                Some(AddonRetry::Download(m, i)) => downloads.entry(m.id.clone()).or_insert_with(|| (m, vec![])).1.push(i),
                Some(AddonRetry::Upgrade(m, t, i)) => upgrades.push((m, t, i)),
                None => {}
            }
        }
    }
    let n = downloads.values().map(|(_, v)| v.len()).sum::<usize>() + upgrades.len();
    for (_, (m, items)) in downloads {
        let app = app.clone();
        std::thread::spawn(move || addon_download_files(&app, &m, items));
    }
    if !upgrades.is_empty() && !UPGRADING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        let app = app.clone();
        std::thread::spawn(move || {
            upgrade_files(&app, upgrades);
            UPGRADING.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }
    n
}

/// Fetches songs an addon offers as files, tags them from its details and
/// files them into the music folder.
fn addon_download_files(app: &AppHandle, m: &addons::Manifest, items: Vec<addons::Item>) {
    let state = app.state::<AppState>();
    let Some(root) = state.library.lock().setting(FOLDER_KEY).map(PathBuf::from) else {
        let _ = app.emit("notify", "Choose a music folder in Settings first");
        return;
    };
    let tmp = std::env::temp_dir().join(format!("rytunes-{}", m.id));
    let _ = std::fs::create_dir_all(&tmp);
    let client = reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(1800)).build().expect("http");
    let (mut done, mut failed) = (0, 0);
    // Every song shows in the Downloads list, queued, then with its progress.
    let ids: Vec<String> = items.iter().map(|i| format!("addon:{}:{}", m.id, i.id)).collect();
    state.downloader.add_external(
        items
            .iter()
            .zip(&ids)
            .map(|(i, id)| {
                let meta = i.meta.clone().unwrap_or_default();
                addon_dl_item(id.clone(), m, &i.title, &meta.artist, &meta.album, &i.image, false)
            })
            .collect(),
    );
    for (n, i) in items.iter().enumerate() {
        let id = &ids[n];
        // Already in the library: don't add a second copy (Upgrade replaces it).
        if let Some(have) = library_copy(&state, i) {
            state.downloader.set(id, |d| {
                d.status = DlStatus::Skipped;
                d.progress = 100;
                d.path = Some(have.path.clone());
                d.detail = Some("Already in your library; use Upgrade to replace it".into());
            });
            continue;
        }
        state.downloader.set(id, |d| d.status = DlStatus::Downloading);
        let r = (|| -> Result<PathBuf, String> {
            let dl = &state.downloader;
            let file = fetch_addon_audio(m, i, &tmp.join(n.to_string()), &client, &|p| dl.set(id, |d| d.progress = p))?;
            let meta = i.meta.clone().unwrap_or_default();
            let set = cleanup::TagSet {
                title: Some(i.title.clone()),
                artist: Some(meta.artist.clone()).filter(|s| !s.is_empty()),
                album_artist: Some(if meta.album_artist.is_empty() { meta.artist.clone() } else { meta.album_artist.clone() }).filter(|s| !s.is_empty()),
                album: Some(meta.album.clone()).filter(|s| !s.is_empty()),
                year: meta.year.map(|y| y as u32),
                track_no: meta.track_no,
                disc_no: meta.disc_no,
            };
            cleanup::write_tags(&file, &set).map_err(|e| format!("tags: {e}"))?;
            let placed = match import::place(&file, &root)? {
                import::Placed::Add(p) | import::Placed::Skip(p) => p,
            };
            let _ = std::fs::remove_file(&file);
            // The album's cover, if the folder has none.
            if i.image.starts_with("https://") {
                if let Some(dir) = placed.parent() {
                    if crate::covers::find_cover_bytes(&placed).is_none() {
                        if let Ok(b) = client.get(&i.image).send().and_then(|r| r.bytes()) {
                            let _ = std::fs::write(dir.join("cover.jpg"), &b);
                        }
                    }
                }
            }
            state.library.lock().import_file(&placed).map_err(|e| e.to_string())?;
            Ok(placed)
        })();
        match r {
            Ok(placed) => {
                done += 1;
                state.downloader.set(id, |d| {
                    d.status = DlStatus::Done;
                    d.progress = 100;
                    d.path = Some(placed.to_string_lossy().to_string());
                });
                let _ = app.emit("library-changed", ());
            }
            Err(e) => {
                failed += 1;
                log::warn!("{} download of {} failed: {e}", m.name, i.title);
                ADDON_RETRY.lock().insert(id.clone(), AddonRetry::Download(m.clone(), i.clone()));
                state.downloader.set(id, |d| {
                    d.status = DlStatus::Failed;
                    d.error = Some(e);
                });
            }
        }
    }
    let _ = app.emit("library-changed", ());
    let _ = app.emit("notify", if failed == 0 { format!("Downloaded {done} from {}", m.name) } else { format!("Downloaded {done} from {}; {failed} failed (see Downloads)", m.name) });
}

/// Addons an upgrade looks in, best first.
const UPGRADE_SOURCES: &[&str] = &["qobuz", "tidal"];
static UPGRADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The songs on an addon page (every section's items).
fn page_items(v: &serde_json::Value) -> Vec<addons::Item> {
    v["sections"].as_array().into_iter().flatten().flat_map(|s| s["items"].as_array().cloned().unwrap_or_default()).filter_map(|i| serde_json::from_value(i).ok()).collect()
}

/// Looks for a library album on one addon: searches, opens the likeliest
/// albums and keeps the one most of the songs match. Returns the matches
/// (downloadable ones only) or why there are none.
async fn find_upgrade(m: &addons::Manifest, tracks: &[library::Track]) -> Result<Vec<(library::Track, addons::Item)>, String> {
    find_upgrade_in(m, tracks).await.map_err(|e| {
        // Network and script errors, short: "couldn't reach Tidal".
        if e.contains("error sending request") || e.contains("timed out") {
            format!("couldn't reach {}", m.name)
        } else {
            e.lines().next().unwrap_or_default().chars().take(120).collect()
        }
    })
}

async fn find_upgrade_in(m: &addons::Manifest, tracks: &[library::Track]) -> Result<Vec<(library::Track, addons::Item)>, String> {
    let first = &tracks[0];
    let artist = if first.album_artist.is_empty() { first.artist.clone() } else { first.album_artist.clone() };
    let found = script_call(m.clone(), "search", vec![serde_json::json!(format!("{} {}", artist, upgrade::norm(&first.album)))], std::time::Duration::from_secs(60)).await?;
    if let Some(e) = found["error"].as_str() {
        return Err(if e == "NOT_SIGNED_IN" { format!("not signed in to {}", m.name) } else { e.to_string() });
    }
    let mut cards: Vec<(u8, addons::Item)> = page_items(&found)
        .into_iter()
        .filter(|i| i.play.is_none() && i.browse.is_some())
        .map(|i| (upgrade::album_card_score(&i, &first.album, &artist), i))
        .filter(|(s, _)| *s > 0)
        .collect();
    cards.sort_by(|a, b| b.0.cmp(&a.0));
    let mut best: Vec<(library::Track, addons::Item)> = vec![];
    let mut not_downloadable = false;
    for (_, card) in cards.iter().take(3) {
        let page = script_call(m.clone(), "browse", vec![serde_json::json!(card.browse.clone().unwrap_or_default())], std::time::Duration::from_secs(60)).await?;
        let items = page_items(&page);
        let pairs: Vec<(library::Track, addons::Item)> = upgrade::match_tracks(tracks, &items).into_iter().map(|(t, i)| (t, i.clone())).collect();
        if pairs.iter().any(|(_, i)| !i.download) {
            not_downloadable = true;
        }
        let pairs: Vec<_> = pairs.into_iter().filter(|(_, i)| i.download).collect();
        if pairs.len() > best.len() {
            best = pairs;
        }
        if best.len() == tracks.len() {
            break;
        }
    }
    // Songs the album didn't cover (singles, compilations, a different
    // edition): look each one up on its own.
    let missing: Vec<library::Track> = tracks.iter().filter(|t| !best.iter().any(|(b, _)| b.id == t.id)).cloned().collect();
    for t in missing.iter().take(50) {
        let who = if t.artist.is_empty() { &t.album_artist } else { &t.artist };
        let Ok(found) = script_call(m.clone(), "search", vec![serde_json::json!(format!("{} {}", who, upgrade::norm(&t.title)))], std::time::Duration::from_secs(60)).await else { continue };
        let songs: Vec<addons::Item> = page_items(&found).into_iter().filter(|i| i.play.is_some() && i.meta.is_some()).collect();
        if let Some(i) = upgrade::match_song(t, &songs) {
            if i.download {
                best.push((t.clone(), i.clone()));
            } else {
                not_downloadable = true;
            }
        }
    }
    if best.is_empty() {
        return Err(if not_downloadable {
            format!("{} has it, but downloads are off in its settings (or limited to bought albums)", m.name)
        } else {
            format!("{} doesn't seem to have it", m.name)
        });
    }
    Ok(best)
}

/// Upgrades a library album (or some of its songs) with better copies from
/// Qobuz or Tidal. With `addon` and `items` (an addon album page) it uses
/// those songs; otherwise it looks the album up itself. Replaced files go
/// to the trash, and each song keeps its place in the library and playlists.
#[tauri::command]
async fn library_upgrade(app: AppHandle, state: State<'_, AppState>, album_id: Option<String>, track_ids: Option<Vec<i64>>, addon: Option<String>, items: Option<Vec<addons::Item>>) -> Res<String> {
    let tracks = {
        let lib = state.library.lock();
        match (&album_id, &track_ids) {
            (Some(a), ids) if !a.is_empty() => {
                let mut t = lib.album_tracks(a).map_err(err)?;
                if let Some(ids) = ids {
                    t.retain(|x| ids.contains(&x.id));
                }
                t
            }
            (_, Some(ids)) => lib.tracks(ids).map_err(err)?,
            _ => vec![],
        }
    };
    if tracks.is_empty() {
        return Err("Those songs aren't in your library.".into());
    }
    let what = if tracks.len() == 1 { format!("“{}”", tracks[0].title) } else if tracks.iter().all(|t| t.album_id == tracks[0].album_id) { format!("“{}”", tracks[0].album) } else { format!("{} songs", tracks.len()) };
    let mut jobs: Vec<(addons::Manifest, library::Track, addons::Item)> = vec![];
    if let (Some(addon), Some(items)) = (addon, items) {
        let m = script_addon(&state, &addon)?;
        let items: Vec<_> = items.into_iter().filter(|i| i.download).collect();
        jobs = upgrade::match_tracks(&tracks, &items).into_iter().map(|(t, i)| (m.clone(), t, i.clone())).collect();
        if jobs.is_empty() {
            return Err(format!("None of the songs here match the ones in your library's “{}”.", tracks[0].album));
        }
    } else {
        let installed = installed_addons(&state.library.lock());
        let sources: Vec<addons::Manifest> = UPGRADE_SOURCES
            .iter()
            .filter_map(|id| installed.iter().find(|a| a.manifest.id == *id && a.manifest.kind == "script" && a.enabled))
            .map(|a| a.manifest.clone())
            .collect();
        if sources.is_empty() {
            return Err("Upgrading needs the Qobuz or Tidal addon, turned on and signed in.".into());
        }
        // One album at a time; each song from the first source that has it.
        let mut albums: Vec<Vec<library::Track>> = vec![];
        for t in tracks.iter() {
            match albums.iter_mut().find(|g| g[0].album_id == t.album_id) {
                Some(g) => g.push(t.clone()),
                None => albums.push(vec![t.clone()]),
            }
        }
        let mut why = vec![];
        for group in albums {
            let mut left = group;
            for m in &sources {
                if left.is_empty() {
                    break;
                }
                match find_upgrade(m, &left).await {
                    Ok(p) => {
                        left.retain(|t| !p.iter().any(|(x, _)| x.id == t.id));
                        jobs.extend(p.into_iter().map(|(t, i)| (m.clone(), t, i)));
                    }
                    Err(e) => why.push(e),
                }
            }
        }
        if jobs.is_empty() {
            why.dedup();
            return Err(format!("Couldn't find {what} to upgrade: {}.", why.join("; ")));
        }
    }
    if UPGRADING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return Err("An upgrade is already running.".into());
    }
    let missing = tracks.len() - jobs.len();
    let mut from: Vec<String> = vec![];
    for (m, _, _) in &jobs {
        if !from.contains(&m.name) {
            from.push(m.name.clone());
        }
    }
    let msg = format!(
        "Upgrading {} {} from {}{}",
        jobs.len(),
        if jobs.len() == 1 { "song" } else { "songs" },
        from.join(" and "),
        if missing > 0 { format!(" ({missing} not found)") } else { String::new() }
    );
    std::thread::spawn(move || {
        upgrade_files(&app, jobs);
        UPGRADING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
    Ok(msg)
}

/// Downloads each match and, if it's better than the library's file, puts it
/// in that file's place: same folder, same tags, same library entry.
fn upgrade_files(app: &AppHandle, pairs: Vec<(addons::Manifest, library::Track, addons::Item)>) {
    let state = app.state::<AppState>();
    let tmp = std::env::temp_dir().join("rytunes-upgrade");
    let _ = std::fs::create_dir_all(&tmp);
    let client = reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(1800)).build().expect("http");
    let (mut done, mut same, mut failed) = (0, 0, 0);
    let mut best: Option<upgrade::Quality> = None;
    let mut names: Vec<String> = vec![];
    for (m, _, _) in &pairs {
        if !names.contains(&m.name) {
            names.push(m.name.clone());
        }
    }
    let from = names.join(" and ");
    // Each song shows in the Downloads list while it's checked and replaced.
    let ids: Vec<String> = pairs.iter().map(|(_, t, _)| format!("upgrade:{}", t.id)).collect();
    state.downloader.add_external(pairs.iter().zip(&ids).map(|((m, t, i), id)| addon_dl_item(id.clone(), m, &t.title, &t.artist, &t.album, &i.image, true)).collect());
    for (n, (m, old, item)) in pairs.iter().enumerate() {
        let id = &ids[n];
        state.downloader.set(id, |d| d.status = DlStatus::Downloading);
        let mut quality = String::new();
        let r = (|| -> Result<bool, String> {
            let old_path = PathBuf::from(&old.path);
            let dl = &state.downloader;
            let file = fetch_addon_audio(m, item, &tmp.join(n.to_string()), &client, &|p| dl.set(id, |d| d.progress = p))?;
            let (Some(new_q), old_q) = (upgrade::quality(&file), upgrade::quality(&old_path)) else {
                let _ = std::fs::remove_file(&file);
                return Err("couldn't read the downloaded file".into());
            };
            quality = match old_q {
                Some(q) => format!("{} → {}", q.label(), new_q.label()),
                None => new_q.label(),
            };
            if old_q.is_some_and(|q| q >= new_q) {
                let _ = std::fs::remove_file(&file);
                quality = format!("Yours is {}; {} has {}", old_q.map(|q| q.label()).unwrap_or_default(), m.name, new_q.label());
                return Ok(false);
            }
            // The library's tags, so the song stays where it is.
            let set = cleanup::TagSet {
                title: Some(old.title.clone()),
                artist: Some(old.artist.clone()),
                album_artist: Some(old.album_artist.clone()).filter(|s| !s.is_empty()),
                album: Some(old.album.clone()),
                year: old.year.map(|y| y as u32),
                track_no: old.track_no,
                disc_no: old.disc_no,
            };
            cleanup::write_tags(&file, &set).map_err(|e| format!("tags: {e}"))?;
            let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "flac".into());
            let dir = old_path.parent().ok_or("no folder")?;
            let stem = old_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| old.title.clone());
            let mut dest = dir.join(format!("{stem}.{ext}"));
            if dest != old_path && dest.exists() {
                dest = dir.join(format!("{stem} (upgraded).{ext}"));
            }
            let staging = dir.join(format!(".{stem}.rytunes-upgrade.{ext}"));
            std::fs::copy(&file, &staging).map_err(|e| format!("writing into {}: {e}", dir.display()))?;
            let _ = std::fs::remove_file(&file);
            // The old file's embedded cover, if the folder has no other.
            let cover = covers::find_cover_bytes(&old_path);
            {
                let lib = state.library.lock();
                if let Err(e) = put_aside(app, &old_path) {
                    let _ = std::fs::remove_file(&staging);
                    return Err(format!("couldn't move the old file to the trash: {e}"));
                }
                std::fs::rename(&staging, &dest).map_err(|e| e.to_string())?;
                lib.replace_track_file(old.id, &dest).map_err(|e| e.to_string())?;
            }
            if covers::find_cover_bytes(&dest).is_none() {
                let bytes = cover.or_else(|| item.image.starts_with("https://").then(|| client.get(&item.image).send().and_then(|r| r.bytes()).ok().map(|b| b.to_vec())).flatten());
                if let Some(b) = bytes {
                    let _ = std::fs::write(dir.join("cover.jpg"), b);
                }
            }
            best = best.max(Some(new_q));
            Ok(true)
        })();
        match r {
            Ok(up) => {
                if up {
                    done += 1;
                } else {
                    same += 1;
                }
                let path = state.library.lock().track(old.id).ok().flatten().map(|t| t.path);
                state.downloader.set(id, |d| {
                    d.status = if up { DlStatus::Done } else { DlStatus::Skipped };
                    d.progress = 100;
                    d.note = Some(if up { "Upgraded".into() } else { "As good".into() });
                    d.detail = Some(quality);
                    d.path = path;
                });
                if up {
                    let _ = app.emit("library-changed", ());
                }
            }
            Err(e) => {
                failed += 1;
                log::warn!("Upgrading {} from {} failed: {e}", old.title, m.name);
                ADDON_RETRY.lock().insert(id.clone(), AddonRetry::Upgrade(m.clone(), old.clone(), item.clone()));
                state.downloader.set(id, |d| {
                    d.status = DlStatus::Failed;
                    d.error = Some(e);
                });
            }
        }
    }
    let _ = app.emit("library-changed", ());
    let mut parts = vec![if done == 0 { "Nothing was upgraded".to_string() } else { format!("Upgraded {done} {} from {}{}", if done == 1 { "song" } else { "songs" }, from, best.map(|q| format!(" (up to {})", q.label())).unwrap_or_default()) }];
    if same > 0 {
        parts.push(format!("{same} already as good"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed (see Downloads)"));
    }
    let _ = app.emit("notify", parts.join("; "));
}

/// Moves a replaced file to the trash, or (where there's no trash, such as
/// some USB drives) into ryTunes's "Replaced" folder.
fn put_aside(app: &AppHandle, path: &Path) -> Result<(), String> {
    if trash::delete(path).is_ok() {
        return Ok(());
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("Replaced");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = format!("{}-{}", chrono_stamp(), path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    let to = dir.join(name);
    if std::fs::rename(path, &to).is_err() {
        std::fs::copy(path, &to).map_err(|e| e.to_string())?;
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn chrono_stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The library album an addon album page is, if there is one: same title and
/// artist (editions and remaster notes aside).
#[tauri::command]
fn addon_album_in_library(state: State<AppState>, items: Vec<addons::Item>) -> Option<String> {
    addon_album_in_library_inner(&state, &items)
}

fn addon_album_in_library_inner(state: &AppState, items: &[addons::Item]) -> Option<String> {
    let meta = items.iter().find_map(|i| i.meta.clone().filter(|m| !m.album.is_empty()))?;
    let artist = if meta.album_artist.is_empty() { meta.artist } else { meta.album_artist };
    let (album, artist) = (upgrade::norm(&meta.album), upgrade::norm(&artist));
    let lib = state.library.lock();
    lib.albums().ok()?.into_iter().find(|a| upgrade::norm(&a.title) == album && { let x = upgrade::norm(&a.artist); !x.is_empty() && (x == artist || x.contains(&artist) || artist.contains(&x)) }).map(|a| a.id)
}

/// Plays an addon's items in order from `start` (items without audio are skipped).
#[tauri::command]
async fn addon_play(state: State<'_, AppState>, addon: String, addon_name: String, items: Vec<addons::Item>, start: usize, context: String) -> Res<()> {
    let target = items.get(start).map(|i| i.id.clone());
    let playable: Vec<&addons::Item> = items.iter().filter(|i| i.play.is_some()).collect();
    let queue = addon_tracks(&addon, &addon_name, &playable, &context);
    if queue.is_empty() {
        return Err("Nothing here can be played.".into());
    }
    let start = target.and_then(|t| playable.iter().position(|i| i.id == t)).unwrap_or(0);
    state.player.send(Command::Load { queue, start });
    Ok(())
}

/// Adds addon songs to the queue: next, or at the end.
#[tauri::command]
async fn addon_enqueue(state: State<'_, AppState>, addon: String, addon_name: String, items: Vec<addons::Item>, context: String, next: bool) -> Res<()> {
    let playable: Vec<&addons::Item> = items.iter().filter(|i| i.play.is_some()).collect();
    let tracks = addon_tracks(&addon, &addon_name, &playable, &context);
    if tracks.is_empty() {
        return Err("Nothing here can be played.".into());
    }
    state.player.send(Command::Enqueue { tracks, next });
    Ok(())
}

/// Queue entries for an addon's playable items.
fn addon_tracks(addon: &str, addon_name: &str, playable: &[&addons::Item], context: &str) -> Vec<Track> {
    let (addon, addon_name, context) = (addon.to_string(), addon_name.to_string(), context.to_string());
    playable
        .iter()
        .map(|i| {
            let p = i.play.as_ref().unwrap();
            let path = match (p.via.as_str(), i.live) {
                ("ytdlp", _) => format!("ytdl:{}", p.url),
                ("resolve", _) => format!("addon:{addon}:{}", p.url),
                ("match", _) => format!("match:{}", serde_json::to_string(&wanted(i)).unwrap_or_default()),
                (_, true) => format!("stream:{}", p.url),
                _ => format!("url:{}", p.url),
            };
            let date = i.date.get(..10).unwrap_or_default();
            let sub = [i.subtitle.as_str(), if i.subtitle.is_empty() { context.as_str() } else { "" }, if i.live { "" } else { date }]
                .iter()
                .filter(|x| !x.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" · ");
            let mut t = radio_track(path, &i.title, &sub, &i.image, &format!("{addon}:{}", i.id));
            t.album = if context.is_empty() { addon_name.clone() } else { context.clone() };
            t.album_artist = addon_name.clone();
            // The song's album page (or the page it came from) and its artist's.
            t.album_id = format!("addon:{addon}:{}", i.album_browse.clone().or_else(|| i.browse.clone()).unwrap_or_default());
            t.artist_link = i.artist_browse.as_ref().filter(|_| i.meta.is_some()).map(|b| format!("addon:{addon}:{b}"));
            t.duration_ms = i.duration * 1000;
            if !i.live {
                t.format = "Episode".into();
            }
            // Songs (Spotify, Qobuz…) show as songs, not episodes.
            if let Some(m) = &i.meta {
                t.artist = m.artist.clone();
                if !m.album.is_empty() {
                    t.album = m.album.clone();
                }
                t.album_artist = if m.album_artist.is_empty() { m.artist.clone() } else { m.album_artist.clone() };
                if m.duration_ms > 0 {
                    t.duration_ms = m.duration_ms;
                }
                t.track_no = m.track_no;
                t.year = m.year;
                t.format = addon_name.clone();
            }
            t
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RadioHome {
    presets: Vec<radio::Station>,
    recent: Vec<radio::Station>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RadioDiscover {
    /// The tags "For you" was built from.
    tags: Vec<String>,
    for_you: Vec<radio::Station>,
    local: Vec<radio::Station>,
    world: Vec<radio::Station>,
}

#[derive(Serialize)]
struct RadioCategory {
    label: &'static str,
    tag: &'static str,
}

#[tauri::command]
async fn radio_home(state: State<'_, AppState>) -> Res<RadioHome> {
    let lib = state.library.lock();
    Ok(RadioHome { presets: lib.radio_presets().map_err(err)?, recent: lib.recent_radio(12).map_err(err)? })
}

/// Recommendations: stations like the listener's presets and plays, and
/// what's popular in their country and worldwide.
#[tauri::command]
async fn radio_discover(state: State<'_, AppState>, country: String) -> Res<RadioDiscover> {
    let (presets, recent) = {
        let lib = state.library.lock();
        (lib.radio_presets().map_err(err)?, lib.recent_radio(30).map_err(err)?)
    };
    let tags = radio::favourite_tags(&presets, &recent);
    let mut have: Vec<String> = presets.iter().map(|s| s.uuid.clone()).collect();
    have.extend(recent.iter().take(12).map(|s| s.uuid.clone()));
    let country = country.trim().to_uppercase();
    let (for_you, local, world) = futures::join!(
        state.radio.for_you(&tags, &have),
        async {
            if country.len() == 2 {
                state.radio.popular_in(&country, 24).await.unwrap_or_default()
            } else {
                vec![]
            }
        },
        state.radio.popular(30),
    );
    let world = world.map_err(|e| format!("{e:#}"))?;
    Ok(RadioDiscover { tags, for_you, local, world })
}

#[tauri::command]
fn radio_categories() -> Vec<RadioCategory> {
    radio::CATEGORIES.iter().map(|(label, tag)| RadioCategory { label, tag }).collect()
}

#[tauri::command]
async fn radio_search(state: State<'_, AppState>, query: String) -> Res<Vec<radio::Station>> {
    state.radio.search(&query).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn radio_tag(state: State<'_, AppState>, tag: String) -> Res<Vec<radio::Station>> {
    state.radio.by_tag(&tag, 80).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn radio_set_preset(state: State<'_, AppState>, station: radio::Station, on: bool) -> Res<Vec<radio::Station>> {
    let lib = state.library.lock();
    lib.set_radio_preset(&station, on).map_err(err)?;
    lib.radio_presets().map_err(err)
}

#[tauri::command]
async fn radio_order_presets(state: State<'_, AppState>, uuids: Vec<String>) -> Res<()> {
    state.library.lock().order_radio_presets(&uuids).map_err(err)
}

/// Plays a station, remembering it for recommendations.
#[tauri::command]
async fn radio_play_station(state: State<'_, AppState>, station: radio::Station) -> Res<()> {
    let sub = [station.country.as_str(), station.tags.first().map(String::as_str).unwrap_or("")]
        .iter()
        .filter(|x| !x.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ");
    let mut t = radio_track(format!("stream:{}", station.url), &station.name, &sub, &station.favicon, &station.uuid);
    t.album = "Radio".into();
    t.album_artist = station.name.clone();
    t.album_id = format!("radio:{}", station.uuid);
    state.player.send(Command::Load { queue: vec![t], start: 0 });
    let _ = state.library.lock().record_radio_play(&station);
    state.radio.count_click(&station.uuid).await;
    Ok(())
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
// ---- AI playlists, removing music, cleanup --------------------------------

#[tauri::command]
fn ai_playlists(state: State<AppState>) -> Res<Vec<library::AiPlaylist>> {
    state.library.lock().ai_playlists().map_err(err)
}

/// An AI playlist's songs; YouTube songs come as streaming entries (negative ids).
#[tauri::command]
fn ai_playlist_tracks(state: State<AppState>, id: i64) -> Res<Vec<Track>> {
    mcp::ai_queue(&state.library.lock(), id).map_err(err)
}

#[tauri::command]
fn ai_playlist_play(state: State<AppState>, id: i64, start: Option<usize>, shuffle: Option<bool>) -> Res<()> {
    let mut queue = mcp::ai_queue(&state.library.lock(), id).map_err(err)?;
    if queue.is_empty() {
        return Err("Nothing to play".into());
    }
    let mut start = start.unwrap_or(0).min(queue.len() - 1);
    if shuffle.unwrap_or(false) {
        let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1;
        for i in (1..queue.len()).rev() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            queue.swap(i, (x % (i as u64 + 1)) as usize);
        }
        start = 0;
    }
    state.player.send(Command::Load { queue, start });
    Ok(())
}

/// Keeps only the songs at `positions` (the UI sends what's left after a removal).
#[tauri::command]
fn ai_playlist_set(app: AppHandle, state: State<AppState>, id: i64, positions: Vec<usize>) -> Res<()> {
    let lib = state.library.lock();
    let items = lib.ai_playlist_items(id).map_err(err)?;
    let keep: Vec<_> = positions.iter().filter_map(|&i| items.get(i).cloned()).collect();
    lib.set_ai_playlist_items(id, &keep).map_err(err)?;
    let _ = app.emit("library-changed", ());
    Ok(())
}

#[tauri::command]
fn ai_playlist_rename(state: State<AppState>, id: i64, name: String) -> Res<()> {
    state.library.lock().rename_ai_playlist(id, name.trim()).map_err(err)
}

#[tauri::command]
fn ai_playlist_delete(app: AppHandle, state: State<AppState>, id: i64) -> Res<()> {
    state.library.lock().delete_ai_playlist(id).map_err(err)?;
    let _ = app.emit("library-changed", ());
    Ok(())
}

#[tauri::command]
fn ai_playlist_keep(app: AppHandle, id: i64) -> Res<i64> {
    mcp::keep_ai_playlist(&app, id)
}

#[tauri::command]
async fn delete_tracks(app: AppHandle, ids: Vec<i64>) -> Res<cleanup::RemoveReport> {
    let ids: Vec<i64> = ids.into_iter().filter(|i| *i > 0).collect();
    tauri::async_runtime::spawn_blocking(move || cleanup::remove_tracks(&app, &ids)).await.map_err(err)
}

#[tauri::command]
async fn delete_album(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<cleanup::RemoveReport> {
    let ids: Vec<i64> = state.library.lock().album_tracks(&id).map_err(err)?.iter().map(|t| t.id).collect();
    tauri::async_runtime::spawn_blocking(move || cleanup::remove_tracks(&app, &ids)).await.map_err(err)
}

#[tauri::command]
fn cleanup_proposals(state: State<AppState>) -> Res<Vec<library::StoredProposal>> {
    state.library.lock().proposals(false).map_err(err)
}

#[tauri::command]
async fn cleanup_apply(app: AppHandle, id: i64, accepted: Vec<usize>) -> Res<cleanup::ApplyReport> {
    tauri::async_runtime::spawn_blocking(move || cleanup::apply(&app, id, &accepted)).await.map_err(err)?
}

#[tauri::command]
fn cleanup_dismiss(app: AppHandle, state: State<AppState>, id: i64) -> Res<()> {
    state.library.lock().set_proposal_status(id, "dismissed").map_err(err)?;
    let _ = app.emit("cleanup-proposals", ());
    Ok(())
}

/// MusicBrainz suggestions for a library song's tags.
#[tauri::command]
async fn tag_lookup(state: State<'_, AppState>, id: i64) -> Res<Vec<tagging::Candidate>> {
    let mut t = state.library.lock().track(id).map_err(err)?.ok_or("Song not found")?;
    // A title that's really the file name gets its track number dropped.
    let stem = std::path::Path::new(&t.path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    if stem == t.title {
        t.title = tagging::clean_title(&t.title);
    }
    tagging::lookup(&t).await
}

/// Writes the given tags into songs' files.
#[tauri::command]
async fn tags_write(app: AppHandle, ids: Vec<i64>, set: cleanup::TagSet) -> Res<serde_json::Value> {
    let ids: Vec<i64> = ids.into_iter().filter(|i| *i > 0).collect();
    let (n, failed) = tauri::async_runtime::spawn_blocking(move || cleanup::retag(&app, &ids, &set)).await.map_err(err)?;
    Ok(serde_json::json!({ "written": n, "failed": failed }))
}

#[tauri::command]
async fn album_art_find(state: State<'_, AppState>, album_id: String) -> Res<serde_json::Value> {
    let a = state.library.lock().album(&album_id).map_err(err)?.ok_or("Album not found")?;
    let has = state
        .library
        .lock()
        .track(a.cover_track_id)
        .ok()
        .flatten()
        .is_some_and(|t| covers::find_cover_bytes(std::path::Path::new(&t.path)).is_some());
    let found = cleanup::find_art(&a.artist, &a.title).await;
    Ok(serde_json::json!({ "hasCover": has, "candidates": found }))
}

#[tauri::command]
async fn album_art_save(app: AppHandle, album_id: String, url: String) -> Res<serde_json::Value> {
    cleanup::set_art(&app, &album_id, &url).await
}

/// ListenBrainz connection and the autoplay switch.
#[tauri::command]
fn listenbrainz_status(state: State<AppState>) -> serde_json::Value {
    serde_json::json!({
        "connected": scrobble::token().is_some(),
        "user": state.library.lock().setting("listenbrainz_user").unwrap_or_default(),
        "autoplay": state.library.lock().setting(scrobble::AUTOPLAY_KEY).as_deref() == Some("1"),
    })
}

#[tauri::command]
async fn listenbrainz_connect(state: State<'_, AppState>, token: String) -> Res<String> {
    let t = token.trim().to_string();
    let tok = t.clone();
    let user = tauri::async_runtime::spawn_blocking(move || scrobble::validate(&tok)).await.map_err(err)??;
    scrobble::set_token(Some(&t))?;
    state.library.lock().set_setting("listenbrainz_user", &user).map_err(err)?;
    Ok(user)
}

#[tauri::command]
fn listenbrainz_disconnect(state: State<AppState>) -> Res<()> {
    scrobble::set_token(None)?;
    state.library.lock().set_setting("listenbrainz_user", "").map_err(err)
}

#[tauri::command]
fn set_autoplay(app: AppHandle, state: State<AppState>, on: bool) -> Res<()> {
    state.library.lock().set_setting(scrobble::AUTOPLAY_KEY, if on { "1" } else { "0" }).map_err(err)?;
    // Switched on while the last song plays: fill now.
    if on {
        let s = state.player.state();
        if let Some(i) = s.index {
            scrobble::maybe_fill(&app, &s.queue, i);
        }
    }
    Ok(())
}

#[tauri::command]
fn album_art_undo(app: AppHandle, album_id: String) -> Res<()> {
    cleanup::undo_art(&app, &album_id)
}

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
            .header("Cache-Control", "max-age=600")
            .header("Access-Control-Allow-Origin", "*")
            .body(b)
            .unwrap(),
        None => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()).unwrap(),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// `rytunes --mcp`: run as the MCP server Claude starts, not as the app.
pub fn run_mcp_bridge() {
    mcp::bridge();
}

#[tauri::command]
async fn mcp_status(state: State<'_, AppState>) -> Res<serde_json::Value> {
    let enabled = state.library.lock().setting(mcp::SETTING_KEY).as_deref() == Some("1");
    Ok(serde_json::json!({
        "enabled": enabled,
        "running": mcp::running_port().is_some(),
        "command": mcp::launch_command(),
        "claudeDesktopConfig": mcp::claude_desktop_config().map(|p| p.to_string_lossy().to_string()),
        "claudeDesktopConfigured": mcp::claude_desktop_configured(),
    }))
}

#[tauri::command]
async fn mcp_set_enabled(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Res<()> {
    state.library.lock().set_setting(mcp::SETTING_KEY, if enabled { "1" } else { "0" }).map_err(err)?;
    if enabled {
        mcp::start(&app)?;
    } else {
        mcp::stop();
    }
    Ok(())
}

const ASSISTANT_ENGINE_KEY: &str = "assistant_engine";

#[tauri::command]
async fn assistant_setup(state: State<'_, AppState>) -> Res<assistant::Setup> {
    let preferred = state.library.lock().setting(ASSISTANT_ENGINE_KEY).unwrap_or_default();
    Ok(assistant::setup(&preferred))
}

#[tauri::command]
async fn assistant_configure(state: State<'_, AppState>, engine: Option<String>, api_key: Option<String>) -> Res<assistant::Setup> {
    if let Some(k) = api_key {
        assistant::set_api_key(&k)?;
    }
    if let Some(e) = engine {
        state.library.lock().set_setting(ASSISTANT_ENGINE_KEY, &e).map_err(err)?;
    }
    let preferred = state.library.lock().setting(ASSISTANT_ENGINE_KEY).unwrap_or_default();
    Ok(assistant::setup(&preferred))
}

/// Starts answering a prompt; steps arrive as "assistant-event" tagged with `turn`.
#[tauri::command]
async fn assistant_ask(app: AppHandle, state: State<'_, AppState>, prompt: String, turn: u64) -> Res<()> {
    let preferred = state.library.lock().setting(ASSISTANT_ENGINE_KEY).unwrap_or_default();
    let setup = assistant::setup(&preferred);
    if setup.engine.is_empty() {
        return Err("Set up the assistant first: install Claude Code, or add an Anthropic API key.".into());
    }
    // Claude Code reaches the tools through ryTunes' MCP server.
    if setup.engine == "claude-code" {
        mcp::start(&app)?;
    }
    assistant::ask(app, prompt, turn, setup.engine)
}

#[tauri::command]
fn assistant_reset() {
    assistant::reset();
}

#[tauri::command]
async fn mcp_add_to_claude_desktop() -> Res<String> {
    mcp::add_to_claude_desktop().map(|p| p.to_string_lossy().to_string())
}

pub fn run() {
    // Log to a file as well as stderr, so problems on a user's computer can be diagnosed.
    let log_target: Box<dyn std::io::Write + Send> = match log_file_path().and_then(|p| {
        std::fs::create_dir_all(p.parent()?).ok()?;
        // Keep the previous run's log alongside.
        let _ = std::fs::rename(&p, p.with_extension("old.log"));
        std::fs::File::create(&p).ok()
    }) {
        Some(f) => Box::new(Tee(f)),
        None => Box::new(std::io::stderr()),
    };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("rytunes=info"))
        .format_timestamp_millis()
        .target(env_logger::Target::Pipe(log_target))
        .init();
    log::info!("ryTunes {} (build {:?}) on {}", env!("CARGO_PKG_VERSION"), update::current_build(), std::env::consts::OS);
    // Before any other thread: a Mac app opened from the Dock doesn't get Terminal's PATH.
    youtube::ytdlp::adopt_shell_path();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("cover", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            std::thread::spawn(move || responder.respond(cover_response(&app, &path)));
        })
        .setup(|app| {
            addons::script::init(app.handle());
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
            let last_index: Mutex<Option<(usize, String)>> = Mutex::new(None);
            let player = Player::spawn(
                Box::new(move |s: &PlayerState| {
                    let _ = handle.emit("player-state", s);
                    // When the track changes: line up the next one, keep podcast places.
                    let now = s.index.and_then(|i| s.queue.get(i).map(|t| (i, t.path.clone())));
                    let mut last = last_index.lock();
                    if now != *last {
                        prefetch_next(&handle, s);
                        // A new song started: ListenBrainz "now playing", and more music if it's the last one.
                        if let (Some((i, _)), true) = (&now, s.playing || s.loading) {
                            scrobble::now_playing(&s.queue[*i]);
                            scrobble::maybe_fill(&handle, &s.queue, *i);
                        }
                        *last = now;
                    }
                    drop(last);
                    podcasts::remember_position(&handle, s);
                }),
                // Count the play, then tell the UI so play counts refresh.
                Box::new(move |t: &Track| {
                    let state = played_handle.state::<AppState>();
                    if let Err(e) = state.library.lock().record_play(t.id) {
                        log::warn!("recording play: {e}");
                    }
                    let _ = played_handle.emit("track-played", t.id);
                    scrobble::listen(t);
                }),
                std::sync::Arc::new(move |t: &Track| resolve_track(&resolve_handle, &yt_cache, t)),
            );

            app.manage(AppState {
                db_path,
                library: Mutex::new(library),
                covers: CoverCache::new(cache_dir.join("covers")),
                player,
                scanning: Arc::new(AtomicBool::new(false)),
                yt: YtClient::new(),
                nts: nts::Client::new(cache_dir.clone()),
                radio: radio::Client::new(),
                stream_urls: Arc::new(Mutex::new(HashMap::new())),
                sync_cancel: Arc::new(AtomicBool::new(false)),
                syncing: Arc::new(AtomicBool::new(false)),
                downloader: Downloader::new(Arc::new(AppHost { app: app.handle().clone() })),
                mvp: Arc::new(mvp::Mvp::new(&data_dir, &cache_dir)),
                mvp_base: mvp::start_server(cache_dir.join("mvp")).map(|s| s.base).unwrap_or_else(|e| { log::warn!("mVP's video server didn't start: {e}"); String::new() }),
                shortcut_issues: Mutex::new(vec![]),
            });
            install_bundled(app.handle());
            youtube::ytdlp::log_tools(Some(&app.state::<AppState>().yt_settings().ytdlp_path));
            // mVP's first videos, ready before it's opened.
            {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(20));
                    mvp_warm(h);
                });
            }
            let keys = shortcuts::load(app.handle());
            *app.state::<AppState>().shortcut_issues.lock() = shortcuts::apply(app.handle(), &keys);

            // A YouTube Music session saved by an earlier sign-in.
            {
                let state = app.state::<AppState>();
                youtube::account::clean_run_copies(&data_dir);
                // The assistant (MCP) server, if it's turned on.
                if state.library.lock().setting(mcp::SETTING_KEY).as_deref() == Some("1") {
                    if let Err(e) = mcp::start(app.handle()) {
                        log::warn!("assistant server: {e}");
                    }
                }
                prune_addon_audio(&cache_dir.join("youtube"));
                yt_load_session(&state);
            }

            // New podcast episodes on the chosen schedule, auto-downloads and clean-up.
            podcast_dl::start(app.handle());

            // Pick up changes made while the app was closed.
            if let Some(f) = folder {
                let state = app.state::<AppState>();
                start_scan(app.handle(), &state, f);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            new_releases,
            setup_check,
            setup_install,
            mvp_next,
            mvp_prepare,
            mvp_seen,
            mvp_ban,
            mvp_fullscreen,
            podcast_settings_get,
            podcast_settings_set,
            podcast_show_settings_set,
            podcast_download,
            podcast_remove_download,
            podcast_downloads,
            library_info,
            set_library_folder,
            ai_playlists,
            ai_playlist_tracks,
            ai_playlist_play,
            ai_playlist_set,
            ai_playlist_rename,
            ai_playlist_delete,
            ai_playlist_keep,
            delete_tracks,
            delete_album,
            cleanup_proposals,
            cleanup_apply,
            cleanup_dismiss,
            album_art_undo,
            listenbrainz_status,
            listenbrainz_connect,
            listenbrainz_disconnect,
            set_autoplay,
            tag_lookup,
            tags_write,
            album_art_find,
            album_art_save,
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
            podcast_search,
            device_drives,
            device_list,
            device_save,
            device_forget,
            device_plan,
            device_sync,
            device_cancel,
            mini_player,
            shortcuts_get,
            shortcuts_set,
            addon_enqueue,
            innioasis_detect,
            innioasis_setup,
            innioasis_set,
            innioasis_catalogue,
            innioasis_download,
            innioasis_install,
            innioasis_flash,
            ipod_detect,
            ipod_rockbox_builds,
            ipod_install_rockbox,
            innioasis_flash_cancel,
            innioasis_reborn_radio,
            innioasis_push_radio,
            innioasis_copy_radio,
            podcast_subscribe,
            podcast_unsubscribe,
            podcast_list,
            podcast_episodes,
            podcast_latest,
            podcast_mark,
            podcast_refresh,
            podcast_import_opml,
            podcast_export_opml,
            podcast_play,
            yt_home,
            update_check,
            update_install,
            nts_search,
            nts_live,
            nts_mixtapes,
            nts_shows,
            nts_show,
            nts_episodes,
            assistant_setup,
            assistant_configure,
            assistant_ask,
            assistant_reset,
            mcp_status,
            mcp_set_enabled,
            mcp_add_to_claude_desktop,
            log_file,
            import_paths,
            yt_retry,
            yt_account,
            yt_sign_in_browser,
            yt_sign_in_file,
            yt_sign_out,
            yt_library_playlists,
            yt_playlist,
            addons_list,
            addon_install,
            addon_remove,
            addon_install_file,
            addon_settings,
            addon_set_settings,
            addon_action,
            addon_download,
            library_upgrade,
            addon_album_in_library,
            addon_set_enabled,
            addon_page,
            addon_play,
            radio_home,
            radio_discover,
            radio_categories,
            radio_search,
            radio_tag,
            radio_set_preset,
            radio_order_presets,
            radio_play_station,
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
