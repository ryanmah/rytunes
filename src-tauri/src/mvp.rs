//! mVP: a music video channel made from what you listen to. It picks artists
//! from your plays, favourites and recent listening (plus a few related
//! artists), finds their official videos on YouTube Music, and fetches each
//! one with yt-dlp a little ahead of time so the channel never stalls.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::future::{BoxFuture, FutureExt, Shared};
use parking_lot::Mutex;
use rand::seq::SliceRandom;
use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::youtube::client::Client as YtClient;
use crate::youtube::parser::YtTrack;
use crate::youtube::ytdlp;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<i32>,
    pub duration_sec: u64,
    pub thumbnail: String,
    /// Why it's on: "You play Daft Punk a lot", "Because you like M83"…
    pub why: String,
}

/// An artist to build the channel around, and why.
#[derive(Debug, Clone)]
pub struct Seed {
    pub name: String,
    pub weight: f64,
    pub why: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Memory {
    /// Recently shown videos, newest last: not shown again for a while.
    seen: VecDeque<String>,
    /// "Not for me": never again.
    banned_ids: Vec<String>,
    banned_artists: Vec<String>,
    /// The lineup still to come, kept so videos fetched ahead of time are the
    /// ones played next time too.
    upcoming: Vec<Video>,
}

const SEEN_KEEP: usize = 400;
/// Downloaded videos kept for replays and the next few: at most this many,
/// and at most this many bytes.
const CACHE_FILES: usize = 40;
const CACHE_BYTES: u64 = 3 << 30;

type Fetch = Shared<BoxFuture<'static, Result<String, String>>>;

pub struct Mvp {
    lineup: Mutex<VecDeque<Video>>,
    building: tokio::sync::Mutex<()>,
    memory: Mutex<Memory>,
    memory_path: PathBuf,
    pub cache: PathBuf,
    fetching: Mutex<HashMap<String, Fetch>>,
}

pub fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// "Daft Punk feat. Pharrell" → "Daft Punk". Only featured credits are cut:
/// "&" and commas are part of plenty of names (Earth, Wind & Fire).
pub fn main_artist(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut cut = s.len();
    for sep in [" feat.", " feat ", " ft.", " ft ", " featuring ", " (feat", " (ft"] {
        if let Some(i) = lower.find(sep) {
            cut = cut.min(i);
        }
    }
    s[..cut].trim().to_string()
}

/// Whether a search result looks like a proper music video (not a lyric
/// video, audio upload, live clip or something about the song).
fn video_score(title: &str) -> Option<i32> {
    let t = title.to_lowercase();
    const BAD: [&str; 14] = ["lyric", "(audio)", "[audio]", "official audio", "visualizer", "visualiser", "teaser", "trailer", "reaction", "interview", "behind the scenes", "making of", "karaoke", "1 hour"];
    if BAD.iter().any(|b| t.contains(b)) {
        return None;
    }
    let mut s = 0;
    if t.contains("official video") || t.contains("official music video") {
        s += 3;
    } else if t.contains("official") {
        s += 1;
    }
    if t.contains("live") || t.contains("remix") || t.contains("cover") {
        s -= 2;
    }
    Some(s)
}

/// Only real music videos: official ones (OMV), or uploads that call
/// themselves the official video. Art tracks (a song over its cover) and
/// official audio aren't videos.
fn is_music_video(kind: &str, title: &str) -> bool {
    let t = title.to_lowercase();
    let says_official = t.contains("official video") || t.contains("official music video") || t.contains("(mv)") || t.contains("[mv]") || t.contains(" m/v");
    match kind {
        "MUSIC_VIDEO_TYPE_OMV" => true,
        "MUSIC_VIDEO_TYPE_UGC" | "" => says_official,
        _ => false,
    }
}

impl Mvp {
    pub fn new(data_dir: &Path, cache_dir: &Path) -> Self {
        let memory_path = data_dir.join("mvp.json");
        let memory: Memory = std::fs::read(&memory_path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let cache = cache_dir.join("mvp");
        prune(&cache);
        let lineup = memory.upcoming.iter().filter(|v| !memory.banned_ids.contains(&v.id)).cloned().collect();
        Self { lineup: Mutex::new(lineup), building: tokio::sync::Mutex::new(()), memory: Mutex::new(memory), memory_path, cache, fetching: Mutex::new(HashMap::new()) }
    }

    fn save(&self) {
        let upcoming: Vec<Video> = self.lineup.lock().iter().cloned().collect();
        let mut m = self.memory.lock();
        m.upcoming = upcoming;
        if let Ok(b) = serde_json::to_vec(&*m) {
            let _ = std::fs::write(&self.memory_path, b);
        }
    }

    pub fn seen(&self, id: &str) {
        let mut m = self.memory.lock();
        m.seen.retain(|x| x != id);
        m.seen.push_back(id.to_string());
        while m.seen.len() > SEEN_KEEP {
            m.seen.pop_front();
        }
        drop(m);
        self.save();
    }

    /// "Not for me": this video, or everything by this artist, never again.
    pub fn ban(&self, id: &str, artist: Option<&str>) {
        let mut m = self.memory.lock();
        if !m.banned_ids.iter().any(|x| x == id) {
            m.banned_ids.push(id.to_string());
        }
        if let Some(a) = artist.map(norm).filter(|a| !a.is_empty()) {
            if !m.banned_artists.contains(&a) {
                m.banned_artists.push(a.clone());
            }
            self.lineup.lock().retain(|v| norm(&v.artist) != a);
        }
        drop(m);
        self.save();
    }

    /// Takes the next `count` videos, finding more first when the lineup runs low.
    pub async fn next(&self, yt: &YtClient, seeds: Vec<Seed>, count: usize) -> Result<Vec<Video>, String> {
        if self.lineup.lock().len() < count + 4 {
            self.top_up(yt, seeds).await?;
        }
        let mut l = self.lineup.lock();
        let n = count.min(l.len());
        if n == 0 {
            return Err("No music videos were found for the artists you listen to. Try again in a bit.".into());
        }
        let out = l.drain(..n).collect();
        drop(l);
        self.save();
        Ok(out)
    }

    /// Finds more videos if fewer than `n` are lined up.
    pub async fn ensure(&self, yt: &YtClient, seeds: Vec<Seed>, n: usize) -> Result<(), String> {
        if self.lineup.lock().len() < n {
            self.top_up(yt, seeds).await?;
        }
        Ok(())
    }

    /// The next `n` videos in the lineup, without taking them.
    pub fn upcoming(&self, n: usize) -> Vec<Video> {
        self.lineup.lock().iter().take(n).cloned().collect()
    }

    pub fn is_fetched(&self, id: &str) -> bool {
        self.file(id).metadata().map(|m| m.len() > 0).unwrap_or(false)
    }

    async fn top_up(&self, yt: &YtClient, seeds: Vec<Seed>) -> Result<(), String> {
        let _one = self.building.lock().await;
        if self.lineup.lock().len() >= 8 {
            return Ok(());
        }
        let (banned_artists, skip): (HashSet<String>, HashSet<String>) = {
            let m = self.memory.lock();
            let mut skip: HashSet<String> = m.seen.iter().chain(m.banned_ids.iter()).cloned().collect();
            skip.extend(self.lineup.lock().iter().map(|v| v.id.clone()));
            (m.banned_artists.iter().cloned().collect(), skip)
        };
        let seeds: Vec<Seed> = seeds.into_iter().filter(|s| !banned_artists.contains(&norm(&s.name))).collect();
        if seeds.is_empty() {
            return Err("mVP builds its channel from the music you play. Play a few songs in ryTunes, then come back.".into());
        }
        let picks = pick_weighted(&seeds, 6);
        // A few related artists, for discovery.
        let discover_from: Vec<Seed> = picks.iter().take(2).cloned().collect();
        let known: HashSet<String> = seeds.iter().map(|s| norm(&s.name)).collect();
        let related = futures::future::join_all(discover_from.iter().map(|s| related_artist(yt, s, &known, &banned_artists))).await;

        let mut wanted: Vec<(Seed, usize)> = picks.into_iter().map(|s| (s, 2)).collect();
        wanted.extend(related.into_iter().flatten().map(|s| (s, 1)));
        let found = futures::future::join_all(wanted.iter().map(|(s, _)| yt.search_videos(&s.name))).await;

        let mut new = vec![];
        let mut taken: HashSet<String> = HashSet::new();
        for ((seed, n), res) in wanted.iter().zip(found) {
            let results = match res {
                Ok(r) => r,
                Err(e) => {
                    log::info!("mvp: no videos for {}: {e:#}", seed.name);
                    continue;
                }
            };
            let want = norm(&seed.name);
            let mut good: Vec<(i32, YtTrack)> = results
                .into_iter()
                .filter(|t| t.artists.iter().any(|a| norm(&a.name) == want))
                .filter(|t| (90..=900).contains(&t.duration_sec) || t.duration_sec == 0)
                .filter(|t| !skip.contains(&t.video_id) && !taken.contains(&t.video_id))
                .filter(|t| is_music_video(&t.video_type, &t.title))
                .filter_map(|t| video_score(&t.title).map(|s| (s, t)))
                .collect();
            good.sort_by(|a, b| b.0.cmp(&a.0));
            good.truncate(6);
            good.shuffle(&mut rand::thread_rng());
            for (_, t) in good.into_iter().take(*n) {
                taken.insert(t.video_id.clone());
                new.push(Video {
                    id: t.video_id,
                    title: clean_title(&t.title, &seed.name),
                    artist: crate::youtube::parser::join_artists(&t.artists),
                    year: t.year,
                    duration_sec: t.duration_sec,
                    thumbnail: video_thumbnail(&t.thumbnail),
                    why: seed.why.clone(),
                });
            }
        }
        new.shuffle(&mut rand::thread_rng());
        let mut l = self.lineup.lock();
        for v in spread(new, l.back().map(|v| norm(&v.artist))) {
            l.push_back(v);
        }
        drop(l);
        self.save();
        Ok(())
    }

    /// Fetches a video into the cache (once, however many times it's asked
    /// for) and returns its file. `progress` gets 0–100.
    pub fn fetch(self: &Arc<Self>, id: &str, exe: PathBuf, cookies: String, progress: impl Fn(u8) + Send + Sync + 'static) -> Fetch {
        if let Some(f) = self.fetching.lock().get(id) {
            return f.clone();
        }
        let me = self.clone();
        let id_s = id.to_string();
        let fut = async move {
            let r = tokio::task::spawn_blocking({
                let me = me.clone();
                let id = id_s.clone();
                move || me.download(&id, &exe, &cookies, &progress)
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            if r.is_err() {
                // Let a later attempt try again.
                me.fetching.lock().remove(&id_s);
            }
            r
        }
        .boxed()
        .shared();
        self.fetching.lock().insert(id.to_string(), fut.clone());
        fut
    }

    pub fn file(&self, id: &str) -> PathBuf {
        self.cache.join(format!("{id}.mp4"))
    }

    fn download(&self, id: &str, exe: &Path, cookies: &str, progress: &dyn Fn(u8)) -> Result<String, String> {
        let out = self.file(id);
        if out.metadata().map(|m| m.len() > 0).unwrap_or(false) {
            // Touch it, so pruning keeps what's watched again.
            let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(out.to_string_lossy().into());
        }
        std::fs::create_dir_all(&self.cache).map_err(|e| e.to_string())?;
        let base = self.cache.join(id);
        let mut last = String::new();
        for attempt in 0..ytdlp::attempts(cookies) {
            let args = download_args(cookies, attempt, &base, id);
            match crate::youtube::download::run_ytdlp(exe, &args, crate::youtube::download::DOWNLOAD_STALL, progress) {
                Ok(_) if out.is_file() => {
                    prune(&self.cache);
                    return Ok(out.to_string_lossy().into());
                }
                Ok(_) => return Err("yt-dlp finished, but the video wasn't saved.".into()),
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
}

/// Videos the app's web view can play everywhere: H.264 + AAC in MP4, up to 1080p.
fn download_args(cookies: &str, attempt: usize, base: &Path, id: &str) -> Vec<String> {
    let mut a = ytdlp::common_args(cookies, attempt);
    if ytdlp::find("ffmpeg").is_some() {
        a.extend(["-f", "bv*[height<=1080][vcodec^=avc1]+ba[acodec^=mp4a]/bv*[height<=1080][ext=mp4]+ba[ext=m4a]/b[ext=mp4]/b", "--merge-output-format", "mp4"].map(String::from));
    } else {
        // Without ffmpeg only ready-made files work (often 360p).
        a.extend(["-f", "b[ext=mp4][vcodec^=avc1]/b[ext=mp4]"].map(String::from));
    }
    a.extend(ytdlp::client_args(attempt));
    a.extend(["--no-mtime", "--newline", "--progress", "--no-playlist"].map(String::from));
    a.extend(["--progress-template".into(), "download:RYTUNES_PROGRESS %(progress._percent_str)s".into()]);
    a.extend(["--print".into(), "after_move:RYTUNES_FILE %(filepath)s".into()]);
    a.extend(["-o".into(), format!("{}.%(ext)s", base.to_string_lossy())]);
    a.push(ytdlp::download_url(id));
    a
}

/// Keeps the newest videos within the count and size limits.
fn prune(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let day_ago = std::time::SystemTime::now() - Duration::from_secs(86400);
    let mut total = 0u64;
    for (i, (when, len, path)) in files.into_iter().enumerate() {
        total += len;
        // Leftover pieces of an interrupted download.
        let partial = path.extension().is_some_and(|e| e != "mp4") && when < day_ago;
        if i >= CACHE_FILES || total > CACHE_BYTES || partial {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Up to `n` seeds, likelier the heavier they are, no repeats.
fn pick_weighted(seeds: &[Seed], n: usize) -> Vec<Seed> {
    let mut pool: Vec<Seed> = seeds.to_vec();
    let mut out = vec![];
    let mut rng = rand::thread_rng();
    while out.len() < n && !pool.is_empty() {
        let total: f64 = pool.iter().map(|s| s.weight.max(0.1)).sum();
        let mut x = rng.gen::<f64>() * total;
        let mut k = pool.len() - 1;
        for (i, s) in pool.iter().enumerate() {
            x -= s.weight.max(0.1);
            if x <= 0.0 {
                k = i;
                break;
            }
        }
        out.push(pool.remove(k));
    }
    out
}

async fn related_artist(yt: &YtClient, seed: &Seed, known: &HashSet<String>, banned: &HashSet<String>) -> Option<Seed> {
    let a = yt.find_artist(&seed.name).await.ok()??;
    let page = yt.artist(&a.browse_id).await.ok()?;
    let mut fresh: Vec<_> = page.related.into_iter().filter(|r| !known.contains(&norm(&r.name)) && !banned.contains(&norm(&r.name))).collect();
    fresh.shuffle(&mut rand::thread_rng());
    let r = fresh.into_iter().next()?;
    Some(Seed { name: r.name, weight: 1.0, why: format!("Because you like {}", seed.name) })
}

/// Orders videos so the same artist never plays twice in a row (when it can).
fn spread(mut v: Vec<Video>, mut last: Option<String>) -> Vec<Video> {
    let mut out = Vec::with_capacity(v.len());
    while !v.is_empty() {
        let i = v.iter().position(|x| Some(norm(&x.artist)) != last).unwrap_or(0);
        let x = v.remove(i);
        last = Some(norm(&x.artist));
        out.push(x);
    }
    out
}

/// "Daft Punk - Get Lucky (Official Video)" → "Get Lucky".
pub fn clean_title(title: &str, artist: &str) -> String {
    let mut t = title.to_string();
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let Some(i) = t.find(open) {
            let inner_end = t[i..].find(close).map(|j| i + j);
            let Some(end) = inner_end else { break };
            let inner = t[i + 1..end].to_lowercase();
            if ["official", "video", "4k", "hd", "remaster", "music"].iter().any(|w| inner.contains(w)) {
                t.replace_range(i..=end, "");
            } else {
                break;
            }
        }
    }
    let lower = t.to_lowercase();
    let a = artist.to_lowercase();
    for sep in [" - ", " – ", " — ", ": "] {
        if lower.starts_with(&format!("{a}{sep}")) {
            t = t[a.len() + sep.len()..].to_string();
            break;
        }
    }
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        title.to_string()
    } else {
        t
    }
}

/// A full-size 16:9 frame for the interstitials, rather than a small square crop.
fn video_thumbnail(url: &str) -> String {
    if let Some(i) = url.find("/vi/") {
        let id: String = url[i + 4..].chars().take_while(|c| *c != '/').collect();
        if !id.is_empty() {
            return format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg");
        }
    }
    url.to_string()
}

/// Seeds from the library's listening profile (`Library::listening_profile`).
pub fn seeds_from_profile(p: &serde_json::Value) -> Vec<Seed> {
    let mut by: HashMap<String, Seed> = HashMap::new();
    let mut add = |name: &str, w: f64, why: String| {
        let name = main_artist(name);
        let k = norm(&name);
        if k.is_empty() || ["variousartists", "unknownartist", "va"].contains(&k.as_str()) {
            return;
        }
        let e = by.entry(k).or_insert(Seed { name: name.clone(), weight: 0.0, why: why.clone() });
        // The strongest reason wins the label.
        if w > e.weight {
            e.why = why;
        }
        e.weight += w;
    };
    let arr = |k: &str| p.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default();
    for a in arr("topArtists") {
        let name = a["artist"].as_str().unwrap_or("");
        let plays = a["plays"].as_f64().unwrap_or(0.0);
        let songs = a["songsInLibrary"].as_f64().unwrap_or(0.0);
        if plays > 0.0 {
            add(name, 2.0 + plays.sqrt(), format!("You play {} a lot", main_artist(name)));
        } else {
            add(name, 0.5 + songs.sqrt() * 0.2, format!("From your library: {}", main_artist(name)));
        }
    }
    for t in arr("favourites") {
        let name = t["artist"].as_str().unwrap_or("");
        add(name, 4.0, format!("You love {}", main_artist(name)));
    }
    for t in arr("recentlyPlayed") {
        let name = t["artist"].as_str().unwrap_or("");
        add(name, 3.0, format!("You played {} recently", main_artist(name)));
    }
    by.into_values().collect()
}

/// Which bytes of a `len`-byte file a Range header asks for (inclusive), or
/// None when it can't be satisfied. No header: the whole file.
fn byte_range(range: Option<&str>, len: u64) -> Option<(u64, u64, bool)> {
    let Some(r) = range.and_then(|r| r.trim().strip_prefix("bytes=")).and_then(|r| r.split(',').next()).and_then(|r| r.split_once('-')) else {
        return (len > 0).then(|| (0, len - 1, false));
    };
    let last = len.checked_sub(1)?;
    let (s, e) = match (r.0.trim().parse::<u64>().ok(), r.1.trim().parse::<u64>().ok()) {
        (Some(s), Some(e)) => (s, e.min(last)),
        (Some(s), None) => (s, last),
        (None, Some(n)) => (len.saturating_sub(n), last),
        (None, None) => return None,
    };
    (s <= e).then_some((s, e, true))
}

/// Serves fetched videos to the player on 127.0.0.1, with byte ranges so it
/// can seek. Web views play video from an ordinary local address everywhere,
/// which isn't true of the app's own schemes. Addresses carry a random token,
/// so nothing else on the computer can guess them.
pub struct Server {
    pub base: String,
}

pub fn start_server(cache: PathBuf) -> std::io::Result<Server> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let token: String = rand::thread_rng().sample_iter(&rand::distributions::Alphanumeric).take(24).map(char::from).collect();
    let base = format!("http://127.0.0.1:{port}/{token}/");
    std::thread::Builder::new().name("rytunes-mvp-http".into()).spawn(move || {
        for conn in listener.incoming().flatten() {
            let cache = cache.clone();
            let token = token.clone();
            std::thread::spawn(move || {
                if let Err(e) = handle(conn, &cache, &token) {
                    log::debug!("mvp http: {e}");
                }
            });
        }
    })?;
    Ok(Server { base })
}

fn handle(mut conn: std::net::TcpStream, cache: &Path, token: &str) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
    conn.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(conn.try_clone()?);
    // One request per connection keeps this simple; players just reconnect.
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    let mut range = None;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("range") {
                range = Some(v.trim().to_string());
            }
        }
    }
    let reply = |conn: &mut std::net::TcpStream, status: &str, extra: &str| write!(conn, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n{extra}\r\n");
    let path = target.split('?').next().unwrap_or("");
    let id = path.strip_prefix('/').and_then(|p| p.strip_prefix(token)).and_then(|p| p.strip_prefix('/')).unwrap_or("").trim_end_matches(".mp4");
    if method != "GET" && method != "HEAD" {
        return reply(&mut conn, "405 Method Not Allowed", "");
    }
    if id.is_empty() || id.len() > 32 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return reply(&mut conn, "404 Not Found", "");
    }
    let Ok(mut f) = std::fs::File::open(cache.join(format!("{id}.mp4"))) else { return reply(&mut conn, "404 Not Found", "") };
    let len = f.metadata()?.len();
    let Some((start, end, partial)) = byte_range(range.as_deref(), len) else {
        return reply(&mut conn, "416 Range Not Satisfiable", &format!("Content-Range: bytes */{len}\r\n"));
    };
    let n = end - start + 1;
    log::debug!("mvp http {method} {id} {range:?} -> {start}-{end}/{len}");
    let mut head = format!("HTTP/1.1 {}\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\nContent-Length: {n}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nConnection: close\r\n", if partial { "206 Partial Content" } else { "200 OK" });
    if partial {
        head.push_str(&format!("Content-Range: bytes {start}-{end}/{len}\r\n"));
    }
    head.push_str("\r\n");
    conn.write_all(head.as_bytes())?;
    if method == "GET" {
        f.seek(SeekFrom::Start(start))?;
        // A player that seeks just drops the connection: that's fine.
        if let Err(e) = std::io::copy(&mut (&mut f).take(n), &mut conn) {
            log::debug!("mvp http {id}: stopped after a seek or close ({e})");
        }
    }
    conn.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_lose_the_noise() {
        assert_eq!(clean_title("Daft Punk - Get Lucky (Official Video)", "Daft Punk"), "Get Lucky");
        assert_eq!(clean_title("Midnight City [Official Music Video] (4K)", "M83"), "Midnight City");
        assert_eq!(clean_title("Windowlicker (Director's Cut)", "Aphex Twin"), "Windowlicker (Director's Cut)");
    }

    #[test]
    fn no_art_tracks() {
        assert!(is_music_video("MUSIC_VIDEO_TYPE_OMV", "Get Lucky"));
        assert!(!is_music_video("MUSIC_VIDEO_TYPE_ATV", "Get Lucky (Official Video)"));
        assert!(!is_music_video("MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC", "Get Lucky"));
        assert!(is_music_video("MUSIC_VIDEO_TYPE_UGC", "Daft Punk - Get Lucky (Official Video)"));
        assert!(!is_music_video("MUSIC_VIDEO_TYPE_UGC", "Get Lucky"));
        assert!(!is_music_video("", "Get Lucky"));
    }

    #[test]
    fn only_real_music_videos() {
        assert!(video_score("Get Lucky (Official Video)").unwrap() > video_score("Get Lucky").unwrap());
        assert!(video_score("Get Lucky (Lyric Video)").is_none());
        assert!(video_score("Get Lucky (Official Audio)").is_none());
    }

    #[test]
    fn same_artist_never_back_to_back() {
        let v = |a: &str| Video { artist: a.into(), ..Default::default() };
        let out = spread(vec![v("A"), v("A"), v("B"), v("A"), v("C")], Some("a".into()));
        for w in out.windows(2) {
            assert!(w[0].artist != w[1].artist || out.iter().filter(|x| x.artist == w[0].artist).count() > 2);
        }
        assert_ne!(out[0].artist, "A");
    }

    #[test]
    fn seeds_weigh_plays_and_favourites() {
        let p = serde_json::json!({
            "topArtists": [{ "artist": "Daft Punk", "plays": 100, "songsInLibrary": 20 }, { "artist": "Various Artists", "plays": 50, "songsInLibrary": 9 }],
            "favourites": [{ "artist": "M83 feat. Someone" }],
            "recentlyPlayed": [{ "artist": "Daft Punk" }],
        });
        let s = seeds_from_profile(&p);
        assert_eq!(s.len(), 2);
        let dp = s.iter().find(|x| x.name == "Daft Punk").unwrap();
        assert!(dp.weight > 12.0 && dp.why == "You play Daft Punk a lot");
        assert!(s.iter().any(|x| x.name == "M83" && x.why == "You love M83"));
        assert_eq!(main_artist("Harbor & Ash"), "Harbor & Ash");
        assert_eq!(main_artist("Earth, Wind & Fire"), "Earth, Wind & Fire");
    }

    #[test]
    fn byte_ranges() {
        assert_eq!(byte_range(None, 10), Some((0, 9, false)));
        assert_eq!(byte_range(Some("bytes=2-5"), 10), Some((2, 5, true)));
        assert_eq!(byte_range(Some("bytes=8-"), 10), Some((8, 9, true)));
        assert_eq!(byte_range(Some("bytes=-3"), 10), Some((7, 9, true)));
        assert_eq!(byte_range(Some("bytes=12-"), 10), None);
    }

    #[test]
    fn serves_videos_over_http() {
        use std::io::{Read, Write};
        let dir = std::env::temp_dir().join("rytunes-mvp-http");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("abc123.mp4"), b"0123456789").unwrap();
        let srv = start_server(dir).unwrap();
        let get = |path: &str, range: &str| {
            let url = format!("{}{path}", srv.base);
            let rest = url.strip_prefix("http://").unwrap();
            let (host, p) = rest.split_once('/').unwrap();
            let mut c = std::net::TcpStream::connect(host).unwrap();
            write!(c, "GET /{p} HTTP/1.1\r\nHost: {host}\r\n{range}\r\n").unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        let r = get("abc123.mp4", "Range: bytes=2-5\r\n");
        assert!(r.starts_with("HTTP/1.1 206") && r.ends_with("\r\n\r\n2345"), "{r}");
        let r = get("abc123", "");
        assert!(r.starts_with("HTTP/1.1 200") && r.ends_with("0123456789"));
        assert!(get("../secret", "").starts_with("HTTP/1.1 404"));
        // Without the token: nothing.
        let wrong = srv.base.rsplit_once('/').unwrap().0.rsplit_once('/').unwrap().0.to_string() + "/nope/abc123";
        let rest = wrong.strip_prefix("http://").unwrap();
        let (host, p) = rest.split_once('/').unwrap();
        let mut c = std::net::TcpStream::connect(host).unwrap();
        write!(c, "GET /{p} HTTP/1.1\r\n\r\n").unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 404"));
    }
}
