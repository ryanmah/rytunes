//! Streaming playback for remote files (YouTube Music audio, podcast
//! episodes): a background thread fetches the file in ranges into a cache
//! file while the decoder reads from it, so playback starts after the first
//! chunk. Seeking past what's downloaded restarts the fetch at that point.
//! When every byte is in, the file is renamed to its final cache name, so the
//! next play is local.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const CHUNK: u64 = 256 * 1024;
const STALL: Duration = Duration::from_secs(30);

/// Byte ranges already on disk, kept sorted and merged.
#[derive(Default, Debug)]
struct Ranges(Vec<(u64, u64)>);

impl Ranges {
    fn add(&mut self, start: u64, end: u64) {
        self.0.push((start, end));
        self.0.sort();
        let mut merged: Vec<(u64, u64)> = vec![];
        for (s, e) in self.0.drain(..) {
            match merged.last_mut() {
                Some(last) if s <= last.1 => last.1 = last.1.max(e),
                _ => merged.push((s, e)),
            }
        }
        self.0 = merged;
    }
    /// End of the downloaded run containing `pos`, if `pos` is downloaded.
    fn covered_to(&self, pos: u64) -> Option<u64> {
        self.0.iter().find(|(s, e)| *s <= pos && pos < *e).map(|(_, e)| *e)
    }
    fn total(&self) -> u64 {
        self.0.iter().map(|(s, e)| e - s).sum()
    }
}

#[derive(Default)]
struct State {
    ranges: Ranges,
    /// Where the reader needs bytes next; the fetcher follows it.
    want: u64,
    error: Option<String>,
    finished: bool,
    closed: bool,
    /// Live readers; fetching stops when the last one goes.
    readers: usize,
}

struct Shared {
    len: u64,
    /// The `.part` file while downloading, the final cache file after.
    path: Mutex<PathBuf>,
    state: Mutex<State>,
    cond: Condvar,
}

/// Seekable reader over a file that is still downloading.
pub struct StreamReader {
    shared: Arc<Shared>,
    file: Mutex<File>,
    pos: u64,
}

/// Opens more readers over the same download (to restart decoding).
#[derive(Clone)]
pub struct StreamHandle {
    shared: Arc<Shared>,
}

impl StreamHandle {
    pub fn len(&self) -> u64 {
        self.shared.len
    }
    pub fn reader(&self) -> std::io::Result<StreamReader> {
        let path = self.shared.path.lock().unwrap().clone();
        let file = File::open(path)?;
        let mut st = self.shared.state.lock().unwrap();
        if st.closed {
            return Err(std::io::Error::other("the stream was closed"));
        }
        st.readers += 1;
        Ok(StreamReader { shared: self.shared.clone(), file: Mutex::new(file), pos: 0 })
    }
}

impl StreamReader {
    pub fn handle(&self) -> StreamHandle {
        StreamHandle { shared: self.shared.clone() }
    }
}

pub struct Opened {
    pub reader: StreamReader,
    pub len: u64,
    /// Format hint from the content type ("m4a", "mp3"…).
    pub hint: Option<&'static str>,
}

fn hint_for(content_type: &str, url: &str) -> Option<&'static str> {
    let ct = content_type.to_lowercase();
    if ct.contains("mp4") || ct.contains("m4a") {
        Some("m4a")
    } else if ct.contains("mpeg") || ct.contains("mp3") {
        Some("mp3")
    } else if ct.contains("aac") {
        Some("aac")
    } else if ct.contains("ogg") {
        Some("ogg")
    } else {
        let path = url.split('?').next().unwrap_or("").to_lowercase();
        [("mp3", "mp3"), ("m4a", "m4a"), ("mp4", "m4a"), ("aac", "aac"), ("ogg", "ogg")]
            .iter()
            .find(|(ext, _)| path.ends_with(&format!(".{ext}")))
            .map(|(_, h)| *h)
    }
}

fn client(headers: &HashMap<String, String>) -> reqwest::blocking::Client {
    let mut h = reqwest::header::HeaderMap::new();
    for (k, v) in headers {
        if let (Ok(name), Ok(val)) = (reqwest::header::HeaderName::from_bytes(k.as_bytes()), reqwest::header::HeaderValue::from_str(v)) {
            h.insert(name, val);
        }
    }
    reqwest::blocking::Client::builder()
        .default_headers(h)
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .build()
        .expect("http client")
}

/// Starts streaming `url` into `final_path` (as `final_path.part` until
/// complete). Returns once the size is known.
pub fn open(url: &str, headers: HashMap<String, String>, final_path: &Path) -> Result<Opened, String> {
    let http = client(&headers);
    // Ask for the first chunk: tells us the size and whether ranges work.
    let first = http
        .get(url)
        .header("Range", format!("bytes=0-{}", CHUNK - 1))
        .send()
        .map_err(|e| format!("Couldn't start the stream: {e}"))?;
    let status = first.status();
    if !status.is_success() {
        return Err(format!("The stream answered {status}"));
    }
    let content_type = first.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let ranged = status.as_u16() == 206;
    let len = if ranged {
        first
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|n| n.parse::<u64>().ok())
    } else {
        first.content_length()
    }
    .ok_or("The stream didn't say how long it is")?;
    let hint = hint_for(&content_type, url);

    if let Some(dir) = final_path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = PathBuf::from(format!("{}.part", final_path.to_string_lossy()));
    let writer = OpenOptions::new().create(true).write(true).truncate(true).open(&part).map_err(|e| e.to_string())?;
    writer.set_len(len).map_err(|e| e.to_string())?;
    let reader_file = File::open(&part).map_err(|e| e.to_string())?;

    let shared = Arc::new(Shared {
        len,
        path: Mutex::new(part.clone()),
        state: Mutex::new(State { readers: 1, ..State::default() }),
        cond: Condvar::new(),
    });
    let mut writer = writer;
    let first = if ranged {
        // Take the first chunk now, so the decoder can start without waiting.
        let head = first.bytes().map_err(|e| format!("Couldn't start the stream: {e}"))?;
        store(&shared, &mut writer, 0, &head).map_err(|e| e.to_string())?;
        None
    } else {
        Some(first)
    };
    let sh = shared.clone();
    let url = url.to_string();
    let final_path = final_path.to_path_buf();
    std::thread::Builder::new()
        .name("rytunes-stream".into())
        .spawn(move || fetch_loop(http, url, first, writer, sh, part, final_path))
        .map_err(|e| e.to_string())?;

    Ok(Opened { reader: StreamReader { shared, file: Mutex::new(reader_file), pos: 0 }, len, hint })
}

fn store(sh: &Shared, out: &mut File, at: u64, bytes: &[u8]) -> std::io::Result<()> {
    out.seek(SeekFrom::Start(at))?;
    out.write_all(bytes)?;
    let mut st = sh.state.lock().unwrap();
    st.ranges.add(at, at + bytes.len() as u64);
    sh.cond.notify_all();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn fetch_loop(
    http: reqwest::blocking::Client,
    url: String,
    first: Option<reqwest::blocking::Response>,
    mut out: File,
    sh: Arc<Shared>,
    part: PathBuf,
    final_path: PathBuf,
) {
    let len = sh.len;
    let fail = |msg: String| {
        let mut st = sh.state.lock().unwrap();
        st.error = Some(msg);
        sh.cond.notify_all();
    };
    let store = |out: &mut File, at: u64, bytes: &[u8]| store(&sh, out, at, bytes);

    if let Some(mut resp) = first {
        // Server ignores ranges: read straight through.
        let mut buf = vec![0u8; 64 * 1024];
        let mut at = 0;
        loop {
            if sh.state.lock().unwrap().closed {
                return;
            }
            match resp.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = store(&mut out, at, &buf[..n]) {
                        return fail(e.to_string());
                    }
                    at += n as u64;
                }
                Err(e) => return fail(format!("The stream stopped: {e}")),
            }
        }
    } else {
        loop {
            // Next gap: from where the reader wants bytes, else the first hole.
            let start = {
                let st = sh.state.lock().unwrap();
                if st.closed {
                    return;
                }
                let from_want = match st.ranges.covered_to(st.want) {
                    Some(end) => end,
                    None => st.want,
                };
                if from_want < len {
                    from_want
                } else {
                    // Everything after the reader is in; fill earlier holes.
                    let mut p = 0;
                    while let Some(end) = st.ranges.covered_to(p) {
                        p = end;
                    }
                    p
                }
            };
            if start >= len {
                break;
            }
            let end = (start + CHUNK).min(len) - 1;
            let mut tries = 0;
            let bytes = loop {
                match http.get(&url).header("Range", format!("bytes={start}-{end}")).send().and_then(|r| r.error_for_status()).and_then(|r| r.bytes()) {
                    Ok(b) if !b.is_empty() => break Some(b),
                    _ if tries < 3 => {
                        tries += 1;
                        std::thread::sleep(Duration::from_millis(400 * tries));
                    }
                    _ => break None,
                }
            };
            let Some(bytes) = bytes else { return fail("The stream stopped downloading.".into()) };
            if let Err(e) = store(&mut out, start, &bytes) {
                return fail(e.to_string());
            }
        }
    }
    let _ = out.flush();
    drop(out);
    let complete = sh.state.lock().unwrap().ranges.total() >= len;
    if complete {
        // Keep it: the next play of this track is a local file.
        if std::fs::rename(&part, &final_path).is_ok() {
            *sh.path.lock().unwrap() = final_path.clone();
        }
    }
    let mut st = sh.state.lock().unwrap();
    st.finished = true;
    sh.cond.notify_all();
}

impl Read for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let len = self.shared.len;
        if self.pos >= len || buf.is_empty() {
            return Ok(0);
        }
        // Wait until the byte at `pos` is on disk.
        let avail_to = {
            let mut st = self.shared.state.lock().unwrap();
            st.want = self.pos;
            self.shared.cond.notify_all();
            loop {
                if let Some(end) = st.ranges.covered_to(self.pos) {
                    break end;
                }
                if let Some(e) = &st.error {
                    return Err(std::io::Error::other(e.clone()));
                }
                if st.finished {
                    return Err(std::io::Error::other("stream ended early"));
                }
                let (g, timeout) = self.shared.cond.wait_timeout(st, STALL).unwrap();
                st = g;
                if timeout.timed_out() && st.ranges.covered_to(self.pos).is_none() {
                    return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the stream stalled"));
                }
            }
        };
        let n = buf.len().min((avail_to - self.pos) as usize);
        let mut f = self.file.lock().unwrap();
        f.seek(SeekFrom::Start(self.pos))?;
        let got = f.read(&mut buf[..n])?;
        self.pos += got as u64;
        Ok(got)
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let len = self.shared.len as i64;
        let p = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(d) => len + d,
            SeekFrom::Current(d) => self.pos as i64 + d,
        };
        if p < 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek before start"));
        }
        self.pos = (p as u64).min(self.shared.len);
        let mut st = self.shared.state.lock().unwrap();
        st.want = self.pos;
        self.shared.cond.notify_all();
        Ok(self.pos)
    }
}

impl Drop for StreamReader {
    fn drop(&mut self) {
        // Stop fetching when playback moves on. A finished download stays.
        if let Ok(mut st) = self.shared.state.lock() {
            st.readers = st.readers.saturating_sub(1);
            if st.readers == 0 {
                st.closed = true;
            }
        }
        self.shared.cond.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    /// Tiny HTTP server that honours single Range requests.
    fn serve(data: Vec<u8>) -> String {
        serve_slow(data, Duration::ZERO, Arc::new(std::sync::atomic::AtomicUsize::new(0)))
    }

    fn serve_slow(data: Vec<u8>, delay: Duration, hits: Arc<std::sync::atomic::AtomicUsize>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for conn in l.incoming().flatten() {
                let data = data.clone();
                let hits = hits.clone();
                std::thread::spawn(move || {
                    hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    std::thread::sleep(delay);
                    let mut r = BufReader::new(conn.try_clone().unwrap());
                    let mut range = None;
                    loop {
                        let mut line = String::new();
                        if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some(v) = line.to_lowercase().strip_prefix("range: bytes=") {
                            let (a, b) = v.trim().split_once('-').unwrap();
                            range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                        }
                    }
                    let mut w = conn;
                    let (a, b) = range.unwrap_or((0, data.len() - 1));
                    let b = b.min(data.len() - 1);
                    let body = &data[a..=b];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/mpeg\r\nContent-Length: {}\r\nContent-Range: bytes {a}-{b}/{}\r\nConnection: close\r\n\r\n",
                        body.len(),
                        data.len()
                    );
                    let _ = w.write_all(head.as_bytes());
                    let _ = w.write_all(body);
                });
            }
        });
        format!("http://{addr}/episode.mp3")
    }

    #[test]
    fn reads_seeks_and_keeps_the_finished_file() {
        let data: Vec<u8> = (0..(CHUNK as usize * 5 + 12345)).map(|i| (i * 31 % 251) as u8).collect();
        let url = serve(data.clone());
        let dir = tempfile::tempdir().unwrap();
        let final_path = dir.path().join("ep.mp3");
        let mut o = open(&url, HashMap::new(), &final_path).unwrap();
        assert_eq!(o.len, data.len() as u64);
        assert_eq!(o.hint, Some("mp3"));

        let mut buf = vec![0u8; 1000];
        o.reader.read_exact(&mut buf).unwrap();
        assert_eq!(&buf[..], &data[..1000]);

        // Jump near the end (not downloaded yet) and read across a chunk edge.
        let far = data.len() as u64 - 5000;
        o.reader.seek(SeekFrom::Start(far)).unwrap();
        let mut tail = vec![0u8; 5000];
        o.reader.read_exact(&mut tail).unwrap();
        assert_eq!(&tail[..], &data[far as usize..]);
        assert_eq!(o.reader.read(&mut buf).unwrap(), 0, "end of stream");

        // Back to the middle; then let it finish and check the cache file.
        o.reader.seek(SeekFrom::Start(CHUNK * 2 - 10)).unwrap();
        let mut mid = vec![0u8; 20];
        o.reader.read_exact(&mut mid).unwrap();
        assert_eq!(&mid[..], &data[(CHUNK * 2 - 10) as usize..(CHUNK * 2 + 10) as usize]);
        for _ in 0..100 {
            if final_path.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(std::fs::read(&final_path).unwrap(), data, "complete download renamed into the cache");
    }

    /// Time to first audio for a fragmented MP4 over a slow link.
    /// `RYTUNES_FRAG_M4A=/path/file.m4a cargo test startup -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn startup_latency() {
        use rodio::Source;
        let data = std::fs::read(std::env::var("RYTUNES_FRAG_M4A").unwrap()).unwrap();
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let url = serve_slow(data, Duration::from_millis(150), hits.clone()).replace(".mp3", ".m4a");
        let dir = tempfile::tempdir().unwrap();
        let t = std::time::Instant::now();
        let o = open(&url, HashMap::new(), &dir.path().join("a.m4a")).unwrap();
        let opened = t.elapsed();
        let handle = o.reader.handle();
        let mut src = rodio::Decoder::builder().with_data(o.reader).with_byte_len(o.len).with_seekable(false).with_hint("m4a").build().unwrap();
        let first = src.next();
        println!("opened in {opened:?}, first sample after {:?} ({first:?}), {} requests", t.elapsed(), hits.load(std::sync::atomic::Ordering::SeqCst));
        let n = (&mut src).take(44100 * 2 * 30).count();
        println!("decoded {n} samples straight through by {:?}", t.elapsed());
        // Seeking: reopen seekable over the same download.
        let t2 = std::time::Instant::now();
        let mut s2 = rodio::Decoder::builder().with_data(handle.reader().unwrap()).with_byte_len(handle.len()).with_seekable(true).with_coarse_seek(true).with_hint("m4a").build().unwrap();
        s2.try_seek(Duration::from_secs(120)).unwrap();
        let _ = s2.next();
        println!("reopened and seeked to 2:00 in {:?}", t2.elapsed());
        drop(src);
        drop(s2);
    }

    #[test]
    fn ranges_merge() {
        let mut r = Ranges::default();
        r.add(10, 20);
        r.add(0, 10);
        r.add(30, 40);
        assert_eq!(r.0, vec![(0, 20), (30, 40)]);
        assert_eq!(r.covered_to(5), Some(20));
        assert_eq!(r.covered_to(25), None);
        assert_eq!(r.total(), 30);
    }
}
