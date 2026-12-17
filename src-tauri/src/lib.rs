//! ryTunes — Tauri entry point. Owns the library database, cover cache and the
//! player engine, and exposes them to the web UI as commands, events and a
//! `cover://` URI scheme for album art.

mod covers;
mod library;
mod player;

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

const FOLDER_KEY: &str = "library_folder";

struct AppState {
    db_path: PathBuf,
    library: Mutex<Library>,
    covers: CoverCache,
    player: Player,
    scanning: Arc<AtomicBool>,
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
fn library_info(state: State<AppState>) -> Res<LibraryInfo> {
    let lib = state.library.lock();
    Ok(LibraryInfo {
        folder: lib.setting(FOLDER_KEY),
        stats: lib.stats().map_err(err)?,
        scanning: state.scanning.load(Ordering::SeqCst),
    })
}

#[tauri::command]
fn set_library_folder(app: AppHandle, state: State<AppState>, path: String) -> Res<()> {
    state.library.lock().set_setting(FOLDER_KEY, &path).map_err(err)?;
    start_scan(&app, &state, path);
    Ok(())
}

#[tauri::command]
fn rescan(app: AppHandle, state: State<AppState>) -> Res<()> {
    let folder = current_folder(&state).ok_or("No music folder chosen yet")?;
    start_scan(&app, &state, folder);
    Ok(())
}

#[tauri::command]
fn albums(state: State<AppState>) -> Res<Vec<Album>> {
    state.library.lock().albums().map_err(err)
}

#[tauri::command]
fn album(state: State<AppState>, id: String) -> Res<AlbumDetail> {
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
fn play_album(state: State<AppState>, id: String, start: Option<usize>, shuffle: Option<bool>) -> Res<()> {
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
    top_tracks: Vec<Track>,
}

#[tauri::command]
fn all_tracks(state: State<AppState>) -> Res<Vec<Track>> {
    state.library.lock().all_tracks().map_err(err)
}

#[tauri::command]
fn artists(state: State<AppState>) -> Res<Vec<ArtistSummary>> {
    state.library.lock().artists().map_err(err)
}

#[tauri::command]
fn artist(state: State<AppState>, name: String) -> Res<ArtistDetail> {
    let lib = state.library.lock();
    let artist = lib.artists().map_err(err)?.into_iter().find(|a| a.name == name).ok_or("Artist not found")?;
    Ok(ArtistDetail {
        albums: lib.artist_albums(&name).map_err(err)?,
        top_tracks: lib.artist_top_tracks(&name, 5).map_err(err)?,
        artist,
    })
}

#[tauri::command]
fn smart_playlist(state: State<AppState>, kind: SmartKind) -> Res<Vec<Track>> {
    state.library.lock().smart(kind).map_err(err)
}

#[tauri::command]
fn set_favourite(state: State<AppState>, id: i64, on: bool) -> Res<()> {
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
fn playlists(state: State<AppState>) -> Res<Vec<Playlist>> {
    state.library.lock().playlists().map_err(err)
}

#[tauri::command]
fn create_playlist(state: State<AppState>, name: String, track_ids: Vec<i64>) -> Res<i64> {
    state.library.lock().create_playlist(&name, &track_ids).map_err(err)
}

#[tauri::command]
fn rename_playlist(state: State<AppState>, id: i64, name: String) -> Res<()> {
    state.library.lock().rename_playlist(id, &name).map_err(err)
}

#[tauri::command]
fn delete_playlist(state: State<AppState>, id: i64) -> Res<()> {
    state.library.lock().delete_playlist(id).map_err(err)
}

#[tauri::command]
fn playlist_tracks(state: State<AppState>, id: i64) -> Res<Vec<Track>> {
    state.library.lock().playlist_tracks(id).map_err(err)
}

#[tauri::command]
fn add_to_playlist(state: State<AppState>, id: i64, track_ids: Vec<i64>) -> Res<()> {
    state.library.lock().add_to_playlist(id, &track_ids).map_err(err)
}

#[tauri::command]
fn set_playlist_tracks(state: State<AppState>, id: i64, track_ids: Vec<i64>) -> Res<()> {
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
fn play_tracks(state: State<AppState>, ids: Vec<i64>, start: Option<usize>, shuffle: Option<bool>) -> Res<()> {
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
fn enqueue(state: State<AppState>, ids: Vec<i64>, next: bool) -> Res<()> {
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
            );

            app.manage(AppState {
                db_path,
                library: Mutex::new(library),
                covers: CoverCache::new(cache_dir.join("covers")),
                player,
                scanning: Arc::new(AtomicBool::new(false)),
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
