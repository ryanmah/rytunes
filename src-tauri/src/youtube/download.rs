//! Download queue: runs yt-dlp per track (two at a time), retries refused
//! streams with other player clients, tags the file and adds it to the library.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use super::parser::{join_artists, YtTrack};
use super::ytdlp;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct YtSettings {
    /// "m4a" (original, no re-encode), "opus" or "mp3" (need ffmpeg).
    pub format: String,
    /// Browser to borrow YouTube cookies from ("" = none).
    pub cookies_from_browser: String,
    /// yt-dlp location; "" = search PATH and the usual install places.
    pub ytdlp_path: String,
    /// Download folder; "" = the music folder.
    pub download_dir: String,
    pub embed_cover: bool,
    pub save_cover_file: bool,
}

impl Default for YtSettings {
    fn default() -> Self {
        Self {
            format: "m4a".into(),
            cookies_from_browser: String::new(),
            ytdlp_path: String::new(),
            download_dir: String::new(),
            embed_cover: true,
            save_cover_file: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum DlStatus {
    Queued,
    Downloading,
    Done,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DlItem {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub thumbnail: String,
    pub status: DlStatus,
    pub progress: u8,
    pub error: Option<String>,
    pub path: Option<String>,
    /// Where it comes from when it isn't YouTube Music ("Qobuz").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What a finished entry says instead of Added / Had it ("Upgraded").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A line under the title once finished ("MP3 128 kbps → 24-bit/96 kHz").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone)]
struct Job {
    track: YtTrack,
    album_artist: String,
    base: PathBuf,
}

/// What the app gives the downloader: settings, where to put files, and what
/// to do with a finished file (add it to the library).
pub trait Host: Send + Sync + 'static {
    fn settings(&self) -> YtSettings;
    fn download_dir(&self) -> Option<PathBuf>;
    /// A song finished (or was already there): add it to the library and to
    /// any playlist slots waiting for `video_id`.
    fn imported(&self, path: &Path, video_id: &str);
    fn changed(&self, items: &[DlItem]);
}

struct State {
    queue: VecDeque<Job>,
    running: usize,
    items: Vec<DlItem>,
    jobs: Vec<Job>,
}

pub struct Downloader {
    host: Arc<dyn Host>,
    state: Arc<Mutex<State>>,
}

pub const CONCURRENT: usize = 2;

impl Downloader {
    pub fn new(host: Arc<dyn Host>) -> Self {
        Self { host, state: Arc::new(Mutex::new(State { queue: VecDeque::new(), running: 0, items: vec![], jobs: vec![] })) }
    }

    pub fn items(&self) -> Vec<DlItem> {
        self.state.lock().items.clone()
    }

    /// Queues tracks. `album_artist` names the folder (falls back to the track's artists).
    pub fn enqueue(&self, tracks: Vec<YtTrack>, album_artist: &str) -> Result<usize> {
        let settings = self.host.settings();
        if ytdlp::find_ytdlp(Some(&settings.ytdlp_path)).is_none() {
            return Err(anyhow!("yt-dlp wasn't found. Install it (winget install yt-dlp, brew install yt-dlp, or pipx install yt-dlp) or set its location in Settings → YouTube Music."));
        }
        if settings.format != "m4a" && ytdlp::find("ffmpeg").is_none() {
            return Err(anyhow!("Converting to {} needs ffmpeg, which wasn't found. Install ffmpeg or choose M4A in Settings → YouTube Music.", settings.format.to_uppercase()));
        }
        let dir = self.host.download_dir().ok_or_else(|| anyhow!("Choose a music folder in Settings first; downloads go there."))?;
        let mut added = 0;
        {
            let mut st = self.state.lock();
            for t in tracks {
                if t.video_id.is_empty() {
                    continue;
                }
                if st.items.iter().any(|i| i.video_id == t.video_id && matches!(i.status, DlStatus::Queued | DlStatus::Downloading)) {
                    continue;
                }
                // Single songs file under their main artist, so a song from an album lands
                // next to the rest of that album instead of in a "A, B, C" folder.
                let artist = if album_artist.is_empty() {
                    t.artists.first().map(|a| a.name.clone()).unwrap_or_default()
                } else {
                    album_artist.to_string()
                };
                let base = dir.join(ytdlp::relative_base_path(&artist, &t.album, t.track_no, &t.title));
                st.items.retain(|i| i.video_id != t.video_id);
                st.items.push(DlItem {
                    video_id: t.video_id.clone(),
                    title: t.title.clone(),
                    artist: join_artists(&t.artists),
                    album: t.album.clone(),
                    thumbnail: t.thumbnail.clone(),
                    status: DlStatus::Queued,
                    progress: 0,
                    error: None,
                    path: None,
                    source: None,
                    note: None,
                    detail: None,
                });
                let job = Job { track: t, album_artist: artist, base };
                st.jobs.retain(|j| j.track.video_id != job.track.video_id);
                st.jobs.push(job.clone());
                st.queue.push_back(job);
                added += 1;
            }
        }
        self.notify();
        self.pump();
        Ok(added)
    }

    /// Retries failed downloads: all of them, or only `only` (video ids).
    pub fn retry(&self, only: Option<&[String]>) -> Result<usize> {
        let failed: Vec<(YtTrack, String)> = {
            let st = self.state.lock();
            st.items
                .iter()
                .filter(|i| i.status == DlStatus::Failed)
                .filter(|i| only.map_or(true, |ids| ids.contains(&i.video_id)))
                .filter_map(|i| st.jobs.iter().find(|j| j.track.video_id == i.video_id))
                .map(|j| (j.track.clone(), j.album_artist.clone()))
                .collect()
        };
        let mut n = 0;
        for (t, a) in failed {
            n += self.enqueue(vec![t], &a)?;
        }
        Ok(n)
    }

    /// Adds entries for songs fetched elsewhere (a streaming addon), replacing
    /// finished entries with the same id. They're updated with `set`.
    pub fn add_external(&self, items: Vec<DlItem>) {
        {
            let mut st = self.state.lock();
            for i in items {
                st.items.retain(|x| x.video_id != i.video_id || matches!(x.status, DlStatus::Queued | DlStatus::Downloading));
                if !st.items.iter().any(|x| x.video_id == i.video_id) {
                    st.items.push(i);
                }
            }
        }
        self.notify();
    }

    /// Changes an entry (status, progress…) and tells the app.
    pub fn set(&self, id: &str, f: impl FnOnce(&mut DlItem)) {
        self.update(id, f);
    }

    /// Failed entries that came from elsewhere (not YouTube Music jobs).
    pub fn failed_external(&self) -> Vec<String> {
        let st = self.state.lock();
        st.items.iter().filter(|i| i.status == DlStatus::Failed && i.source.is_some()).map(|i| i.video_id.clone()).collect()
    }

    pub fn clear_finished(&self) {
        let mut st = self.state.lock();
        st.items.retain(|i| matches!(i.status, DlStatus::Queued | DlStatus::Downloading));
        drop(st);
        self.notify();
    }

    fn notify(&self) {
        let items = self.items();
        self.host.changed(&items);
    }

    fn update(&self, id: &str, f: impl FnOnce(&mut DlItem)) {
        {
            let mut st = self.state.lock();
            if let Some(i) = st.items.iter_mut().find(|i| i.video_id == id) {
                f(i);
            }
        }
        self.notify();
    }

    /// Starts workers until CONCURRENT are running or the queue is empty.
    fn pump(&self) {
        loop {
            let job = {
                let mut st = self.state.lock();
                if st.running >= CONCURRENT {
                    return;
                }
                let Some(j) = st.queue.pop_front() else { return };
                st.running += 1;
                j
            };
            let me = Self { host: self.host.clone(), state: self.state.clone() };
            std::thread::spawn(move || {
                me.run(job);
                me.state.lock().running -= 1;
                me.pump();
            });
        }
    }

    fn run(&self, job: Job) {
        let id = job.track.video_id.clone();
        if let Some(existing) = ytdlp::existing_file(&job.base) {
            self.host.imported(&existing, &id);
            self.update(&id, |i| {
                i.status = DlStatus::Skipped;
                i.progress = 100;
                i.path = Some(existing.to_string_lossy().into());
            });
            return;
        }
        self.update(&id, |i| i.status = DlStatus::Downloading);
        let settings = self.host.settings();
        match self.download(&job, &settings).and_then(|file| {
            tag_file(&file, &job, &settings);
            Ok(file)
        }) {
            Ok(file) => {
                self.host.imported(&file, &id);
                self.update(&id, |i| {
                    i.status = DlStatus::Done;
                    i.progress = 100;
                    i.path = Some(file.to_string_lossy().into());
                });
            }
            Err(e) => {
                log::error!("download {id}: {e:#}");
                self.update(&id, |i| {
                    i.status = DlStatus::Failed;
                    i.error = Some(ytdlp::explain(&format!("{e:#}")));
                });
            }
        }
    }

    fn download(&self, job: &Job, settings: &YtSettings) -> Result<PathBuf> {
        let exe = ytdlp::find_ytdlp(Some(&settings.ytdlp_path)).ok_or_else(|| anyhow!("yt-dlp wasn't found."))?;
        if let Some(dir) = job.base.parent() {
            std::fs::create_dir_all(dir).map_err(|e| anyhow!("Couldn't create {}: {e}", dir.display()))?;
        }
        let id = job.track.video_id.clone();
        let mut last_err = String::new();
        for attempt in 0..ytdlp::attempts(&settings.cookies_from_browser) {
            let args = download_args(&settings.format, attempt, &settings.cookies_from_browser, &job.base, &id);
            match run_ytdlp(&exe, &args, DOWNLOAD_STALL, |p| self.update(&id, |i| i.progress = p)) {
                Ok(Some(path)) if path.is_file() => return Ok(path),
                Ok(_) => {
                    if let Some(p) = ytdlp::existing_file(&job.base) {
                        return Ok(p);
                    }
                    return Err(anyhow!("yt-dlp finished, but the downloaded file wasn't found."));
                }
                Err(e) => {
                    last_err = e;
                    if !ytdlp::is_refused(&last_err) {
                        break;
                    }
                    log::info!("retrying {id} with another yt-dlp client (attempt {})", attempt + 2);
                    self.update(&id, |i| i.progress = 0);
                }
            }
        }
        Err(anyhow!("{last_err}"))
    }
}

pub fn download_args(format: &str, attempt: usize, cookies: &str, base: &Path, video_id: &str) -> Vec<String> {
    let mut a = ytdlp::common_args(cookies, attempt);
    match format {
        "opus" => a.extend(["-f", "bestaudio[acodec=opus]/bestaudio/best", "-x", "--audio-format", "opus"].map(String::from)),
        "mp3" => a.extend(["-f", "bestaudio/best", "-x", "--audio-format", "mp3", "--audio-quality", "0"].map(String::from)),
        _ => {
            a.extend(["-f", "bestaudio[ext=m4a]/bestaudio/best"].map(String::from));
            // Fallback clients may only offer HLS streams with video: keep the audio as M4A.
            if attempt > 0 && ytdlp::find("ffmpeg").is_some() {
                a.extend(["-x", "--audio-format", "m4a"].map(String::from));
            }
        }
    }
    a.extend(ytdlp::client_args(attempt));
    a.extend(["--no-mtime", "--no-part", "--newline", "--progress"].map(String::from));
    a.extend(["--progress-template".into(), "download:RYTUNES_PROGRESS %(progress._percent_str)s".into()]);
    a.extend(["--print".into(), "after_move:RYTUNES_FILE %(filepath)s".into()]);
    a.extend(["-o".into(), format!("{}.%(ext)s", base.to_string_lossy())]);
    a.push(ytdlp::download_url(video_id));
    a
}

/// Args for any page yt-dlp understands (SoundCloud, Mixcloud…). Prefers
/// formats the player can decode (MP3/AAC) over Opus.
pub fn url_args(cookies: &str, base: &Path, url: &str) -> Vec<String> {
    let mut a = ytdlp::common_args(cookies, 0);
    a.extend(["-f", "bestaudio[ext=mp3]/bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]/bestaudio[acodec=mp3]/bestaudio/best"].map(String::from));
    if ytdlp::find("ffmpeg").is_some() {
        // If only Opus is offered, convert it to something we can play.
        a.extend(["-x", "--audio-format", "mp3"].map(String::from));
    }
    a.extend(["--no-mtime", "--no-part", "--newline", "--progress"].map(String::from));
    a.extend(["--progress-template".into(), "download:RYTUNES_PROGRESS %(progress._percent_str)s".into()]);
    a.extend(["--print".into(), "after_move:RYTUNES_FILE %(filepath)s".into()]);
    a.extend(["-o".into(), format!("{}.%(ext)s", base.to_string_lossy())]);
    a.push(url.to_string());
    a
}

/// Asks yt-dlp only for the audio stream's address and the headers to send
/// with it (no download): about a second, versus the whole file. Prefers AAC
/// in M4A, which the player decodes; tries the fallback clients on refusal.
pub fn stream_url(exe: &Path, cookies: &str, video_id: &str) -> std::result::Result<(String, std::collections::HashMap<String, String>), String> {
    let mut last = String::new();
    for attempt in 0..ytdlp::attempts(cookies) {
        let mut a = ytdlp::common_args(cookies, attempt);
        a.extend(["-f", "bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]"].map(String::from));
        a.extend(ytdlp::client_args(attempt));
        a.extend(["-O", "%(url)s", "-O", "%(http_headers)j"].map(String::from));
        a.push(ytdlp::download_url(video_id));
        let started = std::time::Instant::now();
        match run_capture(exe, &a, LOOKUP_TIMEOUT) {
            Ok(text) => {
                let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
                if let Some(url) = lines.next().filter(|u| u.starts_with("http")) {
                    let headers = lines.next().and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
                    log::info!("{video_id}: yt-dlp attempt {} found the stream in {:?}", attempt + 1, started.elapsed());
                    return Ok((url.to_string(), headers));
                }
                last = "yt-dlp didn't return a stream address.".into();
            }
            Err(e) => last = e,
        }
        log::warn!("{video_id}: yt-dlp attempt {} failed after {:?}: {last}", attempt + 1, started.elapsed());
        if !ytdlp::is_refused(&last) {
            break;
        }
    }
    Err(last)
}

/// Runs yt-dlp, reporting progress; Ok(final path if printed) or Err(error lines).
/// A download that prints nothing for this long is stuck.
pub const DOWNLOAD_STALL: Duration = Duration::from_secs(90);
/// Looking up a stream address should take seconds.
pub const LOOKUP_TIMEOUT: Duration = Duration::from_secs(45);

/// Kills `child` if `activity` isn't touched for `stall`. Returns a flag
/// that's set when it did.
fn watchdog(child: Arc<Mutex<std::process::Child>>, activity: Arc<Mutex<std::time::Instant>>, stall: Duration) -> Arc<std::sync::atomic::AtomicBool> {
    let killed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = killed.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(500));
        let mut c = child.lock();
        if matches!(c.try_wait(), Ok(Some(_)) | Err(_)) {
            return;
        }
        if activity.lock().elapsed() > stall {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            ytdlp::kill_tree(&mut c);
            return;
        }
    });
    killed
}

/// Runs yt-dlp and returns its output, giving up after `timeout`.
pub fn run_capture(exe: &Path, args: &[String], timeout: Duration) -> std::result::Result<String, String> {
    let mut child = ytdlp::command(exe)
        .args(args)
        .args(ytdlp::run_args(exe))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't start yt-dlp ({}): {e}", exe.display()))?;
    let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let (out_tx, out_rx) = std::sync::mpsc::channel();
    let (err_tx, err_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = out_tx.send(std::io::read_to_string(out).unwrap_or_default());
    });
    std::thread::spawn(move || {
        let _ = err_tx.send(BufReader::new(err).lines().map_while(|l| l.ok()).collect::<Vec<_>>());
    });
    let child = Arc::new(Mutex::new(child));
    // A fixed limit: activity never refreshes.
    let killed = watchdog(child.clone(), Arc::new(Mutex::new(std::time::Instant::now())), timeout);
    let status = wait_exit(&child);
    // Leftover processes can hold the pipes open: don't wait on them for long.
    let stdout = out_rx.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
    let err_lines = err_rx.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
    if killed.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(format!("yt-dlp stopped responding (timed out after {}s)", timeout.as_secs()));
    }
    if status.success() {
        Ok(stdout)
    } else {
        let errors: Vec<_> = err_lines.iter().filter(|l| l.contains("ERROR")).cloned().collect();
        Err(if errors.is_empty() { format!("yt-dlp exited with {status}") } else { errors.join("\n") })
    }
}

fn wait_exit(child: &Arc<Mutex<std::process::Child>>) -> std::process::ExitStatus {
    loop {
        if let Ok(Some(s)) = child.lock().try_wait() {
            return s;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn run_ytdlp(exe: &Path, args: &[String], stall: Duration, mut progress: impl FnMut(u8)) -> std::result::Result<Option<PathBuf>, String> {
    let mut child = ytdlp::command(exe)
        .args(args)
        .args(ytdlp::run_args(exe))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't start yt-dlp ({}): {e}", exe.display()))?;
    let activity = Arc::new(Mutex::new(std::time::Instant::now()));
    let stderr = child.stderr.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let act = activity.clone();
    let (err_tx, err_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let lines = BufReader::new(stderr).lines().map_while(|l| l.ok()).inspect(|_| *act.lock() = std::time::Instant::now()).collect::<Vec<_>>();
        let _ = err_tx.send(lines);
    });
    let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(|l| l.ok()) {
            if line_tx.send(line).is_err() {
                break;
            }
        }
    });
    let child = Arc::new(Mutex::new(child));
    let killed = watchdog(child.clone(), activity.clone(), stall);
    let mut file = None;
    let mut last = 255u8;
    let mut handle = |line: &str| {
        let line = line.trim();
        if let Some(p) = line.strip_prefix("RYTUNES_FILE ") {
            file = Some(PathBuf::from(p));
        } else if let Some(p) = line.strip_prefix("RYTUNES_PROGRESS ") {
            if let Ok(v) = p.trim().trim_end_matches('%').trim().parse::<f32>() {
                let v = v.clamp(0.0, 100.0) as u8;
                if v != last {
                    last = v;
                    progress(v);
                }
            }
        }
    };
    let status = loop {
        match line_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                *activity.lock() = std::time::Instant::now();
                handle(&line);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break wait_exit(&child),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(Some(s)) = child.lock().try_wait() {
                    // Exited: take what's already printed, then stop waiting.
                    while let Ok(line) = line_rx.recv_timeout(Duration::from_millis(300)) {
                        handle(&line);
                    }
                    break s;
                }
            }
        }
    };
    let err_lines = err_rx.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
    if killed.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(format!("yt-dlp stopped responding (nothing for {}s)", stall.as_secs()));
    }
    if status.success() {
        Ok(file)
    } else {
        let errors: Vec<_> = err_lines.iter().filter(|l| l.contains("ERROR")).cloned().collect();
        let msg = if errors.is_empty() { format!("yt-dlp exited with {status}") } else { errors.join("\n") };
        Err(msg)
    }
}

/// Fetches the album art once per album (in memory for this session).
fn cover_bytes(url: &str) -> Option<Vec<u8>> {
    static CACHE: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());
    if url.is_empty() {
        return None;
    }
    if let Some((_, b)) = CACHE.lock().iter().find(|(u, _)| u == url) {
        return Some(b.clone());
    }
    let resp = reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(20)).build().ok()?.get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().ok()?.to_vec();
    let mut c = CACHE.lock();
    if c.len() > 20 {
        c.remove(0);
    }
    c.push((url.to_string(), bytes.clone()));
    Some(bytes)
}

/// Writes our tags over yt-dlp's and embeds the cover. Failures are logged:
/// the file still plays and the scan reads whatever tags it has.
fn tag_file(path: &Path, job: &Job, settings: &YtSettings) {
    let t = &job.track;
    let cover = if settings.embed_cover || settings.save_cover_file { cover_bytes(&t.thumbnail) } else { None };
    if settings.save_cover_file && !t.album.is_empty() {
        if let (Some(b), Some(dir)) = (&cover, path.parent()) {
            let f = dir.join("cover.jpg");
            if !f.exists() {
                let _ = std::fs::write(f, b);
            }
        }
    }
    let result = (|| -> Result<()> {
        let mut tagged = lofty::read_from_path(path)?;
        if tagged.primary_tag().is_none() {
            let tt = tagged.primary_tag_type();
            tagged.insert_tag(Tag::new(tt));
        }
        let tag = tagged.primary_tag_mut().unwrap();
        tag.set_title(t.title.clone());
        let artist = join_artists(&t.artists);
        tag.set_artist(if artist.is_empty() { job.album_artist.clone() } else { artist });
        if !t.album.is_empty() {
            tag.set_album(t.album.clone());
        }
        tag.insert_text(ItemKey::AlbumArtist, job.album_artist.clone());
        // Replace, don't merge: anything yt-dlp guessed for these goes.
        for k in [ItemKey::TrackTotal, ItemKey::DiscNumber, ItemKey::DiscTotal, ItemKey::Year, ItemKey::RecordingDate] {
            tag.remove_key(&k);
        }
        match t.track_no {
            Some(n) => tag.set_track(n),
            None => tag.remove_track(),
        }
        if let Some(y) = t.year {
            tag.insert_text(ItemKey::Year, y.to_string());
            tag.insert_text(ItemKey::RecordingDate, y.to_string());
        }
        tag.set_comment(ytdlp::watch_url(&t.video_id));
        if settings.embed_cover {
            if let Some(b) = &cover {
                tag.remove_picture_type(PictureType::CoverFront);
                tag.push_picture(Picture::new_unchecked(PictureType::CoverFront, Some(MimeType::Jpeg), None, b.clone()));
            }
        }
        tag.save_to_path(path, WriteOptions::default())?;
        Ok(())
    })();
    if let Err(e) = result {
        log::warn!("tagging {}: {e:#}", path.display());
    }
}

#[cfg(all(test, unix))]
mod watchdog_tests {
    use super::*;

    #[test]
    fn hung_ytdlp_is_killed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("hang");
        std::fs::write(&exe, "#!/bin/sh\nsleep 30\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = std::time::Instant::now();
        let e = run_capture(&exe, &[], Duration::from_secs(1)).unwrap_err();
        assert!(e.contains("stopped responding") && ytdlp::is_refused(&e), "{e}");
        let e = run_ytdlp(&exe, &[], Duration::from_secs(1), |_| {}).unwrap_err();
        assert!(e.contains("stopped responding"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(5), "took {:?}", t.elapsed());
    }

    #[test]
    fn account_goes_last() {
        assert!(!ytdlp::FALLBACK_CLIENTS[..ytdlp::FALLBACK_CLIENTS.len() - 1].iter().any(|(_, acc)| *acc));
        assert!(ytdlp::FALLBACK_CLIENTS.last().unwrap().1);
        assert!(ytdlp::is_refused("ERROR: No player clients have been requested"));
    }
}
