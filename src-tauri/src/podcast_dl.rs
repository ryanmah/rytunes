//! Podcast downloads and housekeeping, after the settings people know from
//! Apple Podcasts, Pocket Casts and Overcast: check for new episodes every so
//! often, download new episodes automatically, keep the newest N downloaded
//! per show, remove played downloads after a while, and skip a show's intro.
//! Each show can override the app-wide choices.
//!
//! Downloads live in the app's data folder (Podcasts/<show id>/), not the
//! music folder, so they never mix with the music library.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::library::PodcastEpisode;
use crate::AppState;

pub const KEY: &str = "podcast_settings";

/// App-wide podcast settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// How often to check feeds for new episodes, in hours (0: only when asked).
    pub refresh_hours: u32,
    /// Download new episodes automatically.
    pub auto_download: bool,
    /// How many downloaded episodes to keep per show (0: all).
    pub keep: u32,
    /// Remove played downloads: "now", "day", "week" or "never".
    pub delete_played: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { refresh_hours: 6, auto_download: false, keep: 3, delete_played: "day".into() }
    }
}

/// One show's choices; `None` follows the app-wide setting.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ShowSettings {
    pub auto_download: Option<bool>,
    pub keep: Option<u32>,
    pub delete_played: Option<String>,
    /// Start unplayed episodes this many seconds in (skip the intro).
    pub skip_intro_sec: u32,
    /// Copy this show's downloads to players when syncing.
    pub sync: Option<bool>,
}

pub struct Effective {
    pub auto_download: bool,
    pub keep: u32,
    pub delete_played: String,
}

pub fn effective(g: &Settings, s: &ShowSettings) -> Effective {
    Effective {
        auto_download: s.auto_download.unwrap_or(g.auto_download),
        keep: s.keep.unwrap_or(g.keep),
        delete_played: s.delete_played.clone().unwrap_or_else(|| g.delete_played.clone()),
    }
}

pub fn load(app: &AppHandle) -> Settings {
    app.state::<AppState>().library.lock().setting(KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

pub fn dir(app: &AppHandle) -> PathBuf {
    app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("Podcasts")
}

/// Space the downloads use, in bytes.
pub fn used_bytes(app: &AppHandle) -> u64 {
    fn walk(p: &std::path::Path) -> u64 {
        std::fs::read_dir(p)
            .map(|rd| rd.flatten().map(|e| if e.path().is_dir() { walk(&e.path()) } else { e.metadata().map(|m| m.len()).unwrap_or(0) }).sum())
            .unwrap_or(0)
    }
    walk(&dir(app))
}

// ---- Downloading -----------------------------------------------------------

static QUEUE: Mutex<VecDeque<(i64, &'static str)>> = Mutex::new(VecDeque::new());
static RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    id: i64,
    done: u64,
    total: u64,
    /// "queued", "downloading", "done" or "failed".
    state: &'static str,
    error: Option<String>,
}

/// Queues an episode download ("manual" or "auto"); one at a time.
pub fn enqueue(app: &AppHandle, id: i64, kind: &'static str) {
    {
        let mut q = QUEUE.lock();
        if q.iter().any(|(i, _)| *i == id) {
            return;
        }
        q.push_back((id, kind));
    }
    let _ = app.emit("podcast-download", Progress { id, done: 0, total: 0, state: "queued", error: None });
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            let next = QUEUE.lock().pop_front();
            let Some((id, kind)) = next else { break };
            let result = download(&app, id, kind);
            let (state, error) = match &result {
                Ok(_) => ("done", None),
                Err(e) => {
                    log::warn!("podcast episode {id} download failed: {e:#}");
                    ("failed", Some(format!("{e:#}")))
                }
            };
            let _ = app.emit("podcast-download", Progress { id, done: 0, total: 0, state, error });
        }
        RUNNING.store(false, Ordering::SeqCst);
        // Something may have been queued just as the worker finished.
        if let Some((id, kind)) = QUEUE.lock().pop_front() {
            enqueue(&app, id, kind);
        }
    });
}

/// Episodes waiting to download.
pub fn queued() -> Vec<i64> {
    QUEUE.lock().iter().map(|(i, _)| *i).collect()
}

fn download(app: &AppHandle, id: i64, kind: &str) -> Result<()> {
    let state = app.state::<AppState>();
    let e = state.library.lock().podcast_episode(id)?.ok_or_else(|| anyhow!("episode not found"))?;
    if e.download_path.as_deref().is_some_and(|p| std::path::Path::new(p).is_file()) {
        return Ok(());
    }
    if !(e.audio_url.starts_with("https://") || e.audio_url.starts_with("http://")) {
        bail!("this episode has no audio address");
    }
    let ext = crate::podcasts::audio_ext(&e.audio_url);
    let folder = dir(app).join(e.podcast_id.to_string());
    std::fs::create_dir_all(&folder)?;
    let out = folder.join(format!("{id}.{ext}"));
    // Already streamed in full while playing? Reuse it.
    let cached = app.path().app_cache_dir().map(|c| c.join("youtube").join("podcasts").join(format!("{id}.{ext}"))).ok();
    let part = out.with_extension(format!("{ext}.part"));
    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION"), " ( https://github.com/ryanmah/rytunes )"))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(4 * 3600))
        .build()?;
    let mut resp = client.get(&e.audio_url).send()?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    if let Some(c) = cached.filter(|c| total > 0 && std::fs::metadata(c).is_ok_and(|m| m.len() == total)) {
        drop(resp);
        std::fs::copy(&c, &out)?;
    } else {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&part)?);
        let mut buf = vec![0u8; 256 * 1024];
        let (mut done, mut last) = (0u64, Instant::now());
        loop {
            let n = resp.read(&mut buf)?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n])?;
            done += n as u64;
            if last.elapsed() > Duration::from_millis(300) {
                let _ = app.emit("podcast-download", Progress { id, done, total, state: "downloading", error: None });
                last = Instant::now();
            }
        }
        f.flush()?;
        drop(f);
        if total > 0 && done != total {
            let _ = std::fs::remove_file(&part);
            bail!("the download stopped early");
        }
        std::fs::rename(&part, &out)?;
    }
    state.library.lock().set_episode_download(id, Some(&out.to_string_lossy()), Some(kind))?;
    Ok(())
}

/// Deletes an episode's download.
pub fn remove(app: &AppHandle, e: &PodcastEpisode) -> Result<()> {
    if let Some(p) = &e.download_path {
        let p = PathBuf::from(p);
        // Only files in the downloads folder.
        if p.starts_with(dir(app)) {
            let _ = std::fs::remove_file(&p);
        }
    }
    app.state::<AppState>().library.lock().set_episode_download(e.id, None, None)?;
    Ok(())
}

// ---- Housekeeping ----------------------------------------------------------

fn played_expired(policy: &str, played_at: i64, now: i64) -> bool {
    let after = match policy {
        "now" => 0,
        "day" => 24 * 3600,
        "week" => 7 * 24 * 3600,
        _ => return false,
    };
    played_at > 0 && now - played_at >= after
}

/// Applies the download settings: queues new episodes to download, and
/// removes downloads beyond the keep limit or played long enough ago. The
/// episode playing now is never removed.
pub fn tidy(app: &AppHandle) {
    let state = app.state::<AppState>();
    let g = load(app);
    let playing = state.player.state().index.and_then(|i| state.player.state().queue.get(i).map(|t| t.path.clone()));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let shows = state.library.lock().podcasts().unwrap_or_default();
    let queued = queued();
    for show in shows {
        let eff = effective(&g, &show.settings);
        let eps = state.library.lock().podcast_episodes(show.id, 300, 0).unwrap_or_default();
        let is_playing = |e: &PodcastEpisode| playing.as_deref() == Some(&format!("podcast:{}", e.id));
        // Gone from disk: forget the download.
        for e in eps.iter().filter(|e| e.download_path.as_deref().is_some_and(|p| !std::path::Path::new(p).is_file())) {
            let _ = state.library.lock().set_episode_download(e.id, None, None);
        }
        // Played long enough ago.
        for e in eps.iter().filter(|e| e.download_path.is_some() && e.played && !is_playing(e)) {
            if played_expired(&eff.delete_played, e.played_at, now) {
                let _ = remove(app, e);
            }
        }
        let eps = state.library.lock().podcast_episodes(show.id, 300, 0).unwrap_or_default();
        // Keep the newest N unplayed automatic downloads (played ones go by
        // the "remove played" setting; ones saved by hand stay).
        if eff.keep > 0 {
            let autos: Vec<&PodcastEpisode> = eps.iter().filter(|e| e.download_path.is_some() && !e.played && e.download_kind.as_deref() == Some("auto")).collect();
            for e in autos.iter().skip(eff.keep as usize) {
                if !is_playing(e) {
                    let _ = remove(app, e);
                }
            }
        }
        // New episodes: the newest unplayed ones, up to the keep limit — from
        // the latest few or the past month, so a long back catalogue isn't
        // pulled down as you listen.
        if eff.auto_download {
            let want = if eff.keep == 0 { 5 } else { eff.keep as usize };
            let recent = now - 30 * 86400;
            let missing: Vec<&PodcastEpisode> = eps
                .iter()
                .enumerate()
                .filter(|(i, e)| !e.played && (*i < want || e.published >= recent))
                .map(|(_, e)| e)
                .take(want)
                .filter(|e| e.download_path.is_none() && !queued.contains(&e.id))
                .collect();
            for e in missing {
                enqueue(app, e.id, "auto");
            }
        }
    }
    let _ = app.emit("podcasts-changed", ());
}

/// Checks feeds on the chosen schedule and tidies downloads, every few minutes.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        let g = load(&app);
        if g.refresh_hours > 0 {
            let state = app.state::<AppState>();
            let stale = state.library.lock().stale_podcasts(g.refresh_hours as i64 * 3600).unwrap_or_default();
            for f in stale {
                let _ = tauri::async_runtime::block_on(crate::subscribe(state.inner(), &f));
            }
        }
        tidy(&app);
        std::thread::sleep(Duration::from_secs(10 * 60));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_settings_override_the_app() {
        let g = Settings::default();
        let e = effective(&g, &ShowSettings::default());
        assert!(!e.auto_download && e.keep == 3 && e.delete_played == "day");
        let e = effective(&g, &ShowSettings { auto_download: Some(true), keep: Some(0), sync: Some(false), ..Default::default() });
        assert!(e.auto_download && e.keep == 0);
        assert!(played_expired("now", 100, 100));
        assert!(!played_expired("day", 100, 100 + 3600));
        assert!(played_expired("week", 100, 100 + 7 * 86400));
        assert!(!played_expired("never", 1, i64::MAX));
        assert!(!played_expired("now", 0, 100), "not played yet");
    }
}
