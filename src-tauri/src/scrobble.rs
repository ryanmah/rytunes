//! ListenBrainz: recording what you play ("scrobbling"), and keeping the
//! music going with similar artists when the queue runs out ("autoplay").

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use rand::seq::SliceRandom;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::library::Track;
use crate::player::Command;
use crate::AppState;

pub const AUTOPLAY_KEY: &str = "autoplay";

fn base() -> String {
    if cfg!(debug_assertions) {
        if let Ok(u) = std::env::var("RYTUNES_LB_URL") {
            return u;
        }
    }
    "https://api.listenbrainz.org".into()
}

fn dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("com.ryanmah.rytunes"))
}

pub fn token() -> Option<String> {
    std::fs::read_to_string(dir()?.join("listenbrainz-token")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn set_token(t: Option<&str>) -> Result<(), String> {
    let d = dir().ok_or("No app data folder")?;
    let f = d.join("listenbrainz-token");
    match t {
        Some(t) => {
            std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
            std::fs::write(&f, t.trim()).map_err(|e| e.to_string())?;
            crate::youtube::account::restrict(&f);
        }
        None => {
            let _ = std::fs::remove_file(&f);
            let _ = std::fs::remove_file(d.join("listenbrainz-queue.json"));
        }
    }
    Ok(())
}

fn client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(15))
        .build()
        .expect("http client")
}

/// Checks a token; returns the ListenBrainz user name.
pub fn validate(token: &str) -> Result<String, String> {
    let v: Value = client()
        .get(format!("{}/1/validate-token", base()))
        .header("Authorization", format!("Token {}", token.trim()))
        .send()
        .and_then(|r| r.json())
        .map_err(|e| format!("Couldn't reach ListenBrainz: {e}"))?;
    if v["valid"].as_bool() == Some(true) {
        Ok(v["user_name"].as_str().unwrap_or_default().to_string())
    } else {
        Err("ListenBrainz didn't accept that token.".into())
    }
}

/// Songs worth recording: music with an artist, not radio, podcasts or shows.
fn scrobbleable(t: &Track) -> bool {
    !t.title.trim().is_empty()
        && !t.artist.trim().is_empty()
        && !["stream:", "podcast:", "ytdl:"].iter().any(|p| t.path.starts_with(p))
        && !matches!(t.format.as_str(), "Radio" | "Episode")
}

fn metadata(t: &Track) -> Value {
    let mut info = json!({
        "media_player": "ryTunes",
        "submission_client": "ryTunes",
        "submission_client_version": env!("CARGO_PKG_VERSION"),
    });
    if t.duration_ms > 0 {
        info["duration_ms"] = json!(t.duration_ms);
    }
    if let Some(n) = t.track_no {
        info["tracknumber"] = json!(n);
    }
    let yt = t.youtube_id.clone().or_else(|| t.path.strip_prefix("ytmusic:").map(str::to_string));
    if let Some(id) = yt {
        info["music_service"] = json!("music.youtube.com");
        info["origin_url"] = json!(format!("https://music.youtube.com/watch?v={id}"));
    }
    let mut m = json!({ "artist_name": t.artist, "track_name": t.title, "additional_info": info });
    if !t.album.is_empty() && !t.album_id.starts_with("addon:") {
        m["release_name"] = json!(t.album);
    }
    m
}

static QUEUE_LOCK: Mutex<()> = Mutex::new(());

fn queue_file() -> Option<PathBuf> {
    Some(dir()?.join("listenbrainz-queue.json"))
}

fn post(token: &str, body: &Value) -> Result<(), String> {
    let r = client()
        .post(format!("{}/1/submit-listens", base()))
        .header("Authorization", format!("Token {token}"))
        .json(body)
        .send()
        .map_err(|e| e.to_string())?;
    if r.status().is_success() {
        Ok(())
    } else {
        Err(format!("ListenBrainz answered {}", r.status()))
    }
}

/// Tells ListenBrainz what's playing now (best effort).
pub fn now_playing(t: &Track) {
    let (Some(token), true) = (token(), scrobbleable(t)) else { return };
    let body = json!({ "listen_type": "playing_now", "payload": [{ "track_metadata": metadata(t) }] });
    std::thread::spawn(move || {
        if let Err(e) = post(&token, &body) {
            log::info!("ListenBrainz now playing: {e}");
        }
    });
}

/// Records a listen; kept and retried later if ListenBrainz can't be reached.
pub fn listen(t: &Track) {
    let (Some(token), true) = (token(), scrobbleable(t)) else { return };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // Counted once half the song (or 4 minutes) has played: it started about then.
    let started = now.saturating_sub((t.duration_ms / 2000).min(240));
    let listen = json!({ "listened_at": started, "track_metadata": metadata(t) });
    std::thread::spawn(move || {
        let _g = QUEUE_LOCK.lock();
        let file = queue_file();
        let mut pending: Vec<Value> = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        pending.push(listen);
        let batch: Vec<Value> = pending.iter().take(100).cloned().collect();
        let kind = if batch.len() == 1 { "single" } else { "import" };
        match post(&token, &json!({ "listen_type": kind, "payload": batch })) {
            Ok(()) => {
                pending.drain(..batch.len());
                log::info!("ListenBrainz: recorded {} listen(s)", batch.len());
            }
            Err(e) => log::info!("ListenBrainz offline ({e}); {} listen(s) waiting", pending.len()),
        }
        pending.truncate(1000);
        if let Some(f) = file {
            if pending.is_empty() {
                let _ = std::fs::remove_file(&f);
            } else if std::fs::write(&f, serde_json::to_vec(&pending).unwrap_or_default()).is_ok() {
                crate::youtube::account::restrict(&f);
            }
        }
    });
}

// ---- Autoplay ----------------------------------------------------------------

/// Artists like `artist`: ListenBrainz' similar artists (via the artist's
/// MusicBrainz id), else YouTube Music's "fans might also like".
async fn similar_artists(app: &AppHandle, artist: &str) -> Vec<String> {
    let first = artist.split([',', '&']).next().unwrap_or(artist).trim().to_string();
    let lb = async {
        let q = format!("artist:\"{}\"", first.replace('"', ""));
        let v = crate::tagging::get_json(&format!("/ws/2/artist?fmt=json&limit=1&query={}", urlencoding::encode(&q))).await.ok()?;
        let a = &v["artists"][0];
        if a["score"].as_u64().unwrap_or(0) < 90 {
            return None;
        }
        let mbid = a["id"].as_str()?.to_string();
        let url = format!("{}/1/lb-radio/artist/{mbid}?mode=easy&max_similar_artists=12&max_recordings_per_artist=1&pop_begin=0&pop_end=100", base());
        let v: Value = reqwest::Client::new().get(url).timeout(Duration::from_secs(15)).send().await.ok()?.json().await.ok()?;
        let mut names = vec![];
        let lists: Vec<&Value> = match &v {
            Value::Object(o) => o.values().collect(),
            Value::Array(a) => a.iter().collect(),
            _ => vec![],
        };
        for list in lists {
            for r in list.as_array().into_iter().flatten() {
                if let Some(n) = r["similar_artist_name"].as_str() {
                    if !n.eq_ignore_ascii_case(&first) && !names.iter().any(|x: &String| x.eq_ignore_ascii_case(n)) {
                        names.push(n.to_string());
                    }
                }
            }
        }
        (!names.is_empty()).then_some(names)
    };
    if let Some(n) = lb.await {
        return n;
    }
    let state = app.state::<AppState>();
    if let Ok(Some(id)) = state.yt.find_artist(&first).await.map(|a| a.map(|a| a.browse_id)) {
        if let Ok(page) = state.yt.artist(&id).await {
            return page.related.into_iter().map(|r| r.name).collect();
        }
    }
    vec![]
}

static FILLING: Mutex<bool> = Mutex::new(false);

/// When the last song in the queue starts and autoplay is on, adds songs by
/// similar artists: from the library first, else YouTube Music.
pub fn maybe_fill(app: &AppHandle, queue: &[Track], index: usize) {
    if index + 1 != queue.len() {
        return;
    }
    let state = app.state::<AppState>();
    if state.library.lock().setting(AUTOPLAY_KEY).as_deref() != Some("1") {
        return;
    }
    let seed = &queue[index];
    if seed.artist.trim().is_empty() || seed.path.starts_with("stream:") || seed.path.starts_with("podcast:") {
        return;
    }
    {
        let mut f = FILLING.lock();
        if *f {
            return;
        }
        *f = true;
    }
    let (app, seed) = (app.clone(), seed.clone());
    let recent: Vec<(String, String)> = queue.iter().rev().take(200).map(|t| (t.artist.to_lowercase(), t.title.to_lowercase())).collect();
    tauri::async_runtime::spawn(async move {
        let tracks = fill(&app, &seed, &recent).await;
        *FILLING.lock() = false;
        if tracks.is_empty() {
            log::info!("autoplay: nothing similar found for {}", seed.artist);
            return;
        }
        log::info!("autoplay: adding {} songs after {}", tracks.len(), seed.artist);
        let state = app.state::<AppState>();
        state.player.send(Command::Enqueue { tracks, next: false });
        let _ = app.emit("notify", "Keeping the music going with similar artists");
    });
}

async fn fill(app: &AppHandle, seed: &Track, recent: &[(String, String)]) -> Vec<Track> {
    let mut artists = similar_artists(app, &seed.artist).await;
    artists.shuffle(&mut rand::thread_rng());
    let state = app.state::<AppState>();
    let mut out: Vec<Track> = vec![];
    let fresh = |t: &Track, out: &Vec<Track>| {
        let key = (t.artist.to_lowercase(), t.title.to_lowercase());
        !recent.contains(&key) && !out.iter().any(|o| o.artist.to_lowercase() == key.0 && o.title.to_lowercase() == key.1)
    };
    for name in artists.iter().take(10) {
        // The library first.
        let mut mine = state.library.lock().tracks_by_artist(name).unwrap_or_default();
        mine.retain(|t| fresh(t, &out));
        if let Some(t) = mine.choose(&mut rand::thread_rng()) {
            out.push(t.clone());
            continue;
        }
        if let Ok(songs) = state.yt.search_songs(name).await {
            let n = name.to_lowercase();
            if let Some(s) = songs.iter().take(5).filter(|s| s.artists.iter().any(|a| a.name.to_lowercase() == n)).map(|s| crate::yt_queue_track(s, "")).find(|t| fresh(t, &out)) {
                out.push(s);
            }
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}
