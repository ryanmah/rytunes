//! Playback engine. A dedicated thread owns the audio output (rodio + symphonia
//! decoders) and the play queue; the rest of the app talks to it through a
//! command channel and reads a shared snapshot of its state.

use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{unbounded, Receiver, RecvTimeoutError, Sender};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::library::Track;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub queue: Vec<Track>,
    pub index: Option<usize>,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub error: Option<String>,
    /// Fetching the current track before it can play (YouTube Music).
    pub loading: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            queue: vec![],
            index: None,
            playing: false,
            position_ms: 0,
            duration_ms: 0,
            volume: 0.8,
            shuffle: false,
            repeat: Repeat::Off,
            error: None,
            loading: false,
        }
    }
}

impl PlayerState {
    pub fn current(&self) -> Option<&Track> {
        self.index.and_then(|i| self.queue.get(i))
    }
}

#[derive(Debug)]
pub enum Command {
    /// Replace the queue and start playing `queue[start]`.
    Load {
        queue: Vec<Track>,
        start: usize,
    },
    TogglePause,
    Next,
    Previous,
    Seek(Duration),
    Volume(f32),
    Shuffle(bool),
    Repeat(Repeat),
    PlayIndex(usize),
    /// Add tracks after the current one (`next`) or at the end of the queue.
    Enqueue {
        tracks: Vec<Track>,
        next: bool,
    },
    RemoveFromQueue(usize),
    MoveInQueue {
        from: usize,
        to: usize,
    },
    /// Clears everything except the current track.
    ClearQueue,
}

pub type Listener = Box<dyn Fn(&PlayerState) + Send + 'static>;
/// Called once per play, when a track passes half its length (or 4 minutes).
pub type PlayedListener = Box<dyn Fn(&Track) + Send + 'static>;
/// What a non-local track (`ytmusic:`, `ytdl:`, `podcast:`) resolves to.
pub enum Resolved {
    /// A local (cached) file.
    File(String),
    /// A remote file streaming into the cache as it plays.
    Stream(crate::stream::Opened),
}

/// Turns a track whose path isn't a local file into something playable.
/// Shared so the next track can be fetched on another thread while this one plays.
pub type Resolver = Arc<dyn Fn(&Track) -> Result<Resolved, String> + Send + Sync + 'static>;

#[derive(Clone)]
pub struct Player {
    tx: Sender<Command>,
    state: Arc<Mutex<PlayerState>>,
}

impl Player {
    /// Starts the engine thread. `listener` is called (on that thread) whenever
    /// the state changes and about four times a second while playing.
    pub fn spawn(listener: Listener, on_played: PlayedListener, resolver: Resolver) -> Self {
        let (tx, rx) = unbounded();
        let state = Arc::new(Mutex::new(PlayerState::default()));
        let st = state.clone();
        thread::Builder::new()
            .name("rytunes-player".into())
            .spawn(move || Engine::new(rx, st, listener, on_played, resolver).run())
            .expect("spawn player thread");
        Self { tx, state }
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    pub fn state(&self) -> PlayerState {
        self.state.lock().clone()
    }
}

/// Tiny xorshift so shuffling needs no extra crate.
struct Rng(u64);
impl Rng {
    fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        Self(seed | 1)
    }
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

struct Engine {
    rx: Receiver<Command>,
    shared: Arc<Mutex<PlayerState>>,
    listener: Listener,
    on_played: PlayedListener,
    resolver: Resolver,
    /// Whether the current track has been counted as played yet.
    counted: bool,
    state: PlayerState,
    /// Queue in the order it was given, restored when shuffle is turned off.
    original: Vec<Track>,
    stream: Option<rodio::OutputStream>,
    sink: Option<rodio::Sink>,
    /// The current track's download, its format hint, and whether its decoder can seek.
    streaming: Option<Streaming>,
    /// The next track, opened ahead of time and lined up behind this one so
    /// there's no gap between them.
    preload: Option<Preload>,
    rng: Rng,
}

type Streaming = (crate::stream::StreamHandle, Option<&'static str>, bool);

/// A track opened and ready to play.
struct Opened {
    source: Box<dyn rodio::Source + Send>,
    streaming: Option<Streaming>,
}

struct Preload {
    /// Queue entry it is (kept up to date as the queue changes) and its path.
    index: usize,
    path: String,
    /// The opening, while it's going on another thread.
    rx: Option<Receiver<Result<Opened, String>>>,
    /// Set once it's lined up in the sink.
    queued: Option<Queued>,
}

struct Queued {
    cancel: Arc<AtomicBool>,
    streaming: Option<Streaming>,
    duration: Option<Duration>,
}

/// Seconds before the end to start opening the next track: local files open
/// at once; streamed ones need time to be looked up and start downloading.
const LEAD_LOCAL: u64 = 8_000;
const LEAD_REMOTE: u64 = 30_000;
const REMOTE: [&str; 6] = ["ytmusic:", "ytdl:", "podcast:", "url:", "match:", "addon:"];

fn is_remote(path: &str) -> bool {
    REMOTE.iter().any(|p| path.starts_with(p))
}

impl Engine {
    fn new(
        rx: Receiver<Command>,
        shared: Arc<Mutex<PlayerState>>,
        listener: Listener,
        on_played: PlayedListener,
        resolver: Resolver,
    ) -> Self {
        Self {
            rx,
            shared,
            listener,
            on_played,
            resolver,
            counted: false,
            state: PlayerState::default(),
            original: vec![],
            stream: None,
            sink: None,
            streaming: None,
            preload: None,
            rng: Rng::new(),
        }
    }

    /// Opens the default output lazily, so the app starts even without a device.
    fn ensure_output(&mut self) -> Result<(), String> {
        if self.stream.is_none() {
            let mut stream = rodio::OutputStreamBuilder::open_default_stream()
                .map_err(|e| format!("No audio output device: {e}"))?;
            stream.log_on_drop(false);
            self.stream = Some(stream);
        }
        Ok(())
    }

    fn publish(&self) {
        *self.shared.lock() = self.state.clone();
        (self.listener)(&self.state);
    }

    fn run(mut self) {
        loop {
            // Poll quickly around a gapless switch so the player bar follows it.
            let wait = if self.preload.as_ref().is_some_and(|p| p.queued.is_some())
                && self.remaining_ms() < 2_000
            {
                40
            } else {
                250
            };
            match self.rx.recv_timeout(Duration::from_millis(wait)) {
                Ok(cmd) => {
                    self.handle(cmd);
                    // Drain anything else that queued up before publishing once.
                    while let Ok(cmd) = self.rx.try_recv() {
                        self.handle(cmd);
                    }
                    self.tick();
                    self.publish();
                }
                Err(RecvTimeoutError::Timeout) => {
                    if self.tick() || self.state.playing {
                        self.publish();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    /// Updates the position and moves on when a track ends. Returns true when
    /// something other than the position changed.
    fn tick(&mut self) -> bool {
        let Some(sink) = &self.sink else { return false };
        // The lined-up next track has started: the one before it finished.
        let switched = self.preload.as_ref().is_some_and(|p| p.queued.is_some()) && sink.len() == 1;
        if switched {
            let p = self.preload.take().unwrap();
            let q = p.queued.unwrap();
            self.state.index = Some(p.index);
            self.counted = false;
            self.streaming = q.streaming;
            self.state.error = None;
            let d = self
                .state
                .queue
                .get(p.index)
                .map(|t| t.duration_ms)
                .unwrap_or(0);
            self.state.duration_ms = if d > 0 {
                d
            } else {
                q.duration.map(|d| d.as_millis() as u64).unwrap_or(0)
            };
        }
        let Some(sink) = &self.sink else { return false };
        self.state.position_ms = sink.get_pos().as_millis() as u64;
        let pos = self.state.position_ms;
        let dur = self.state.duration_ms;
        if !self.counted && dur > 0 && (pos * 2 >= dur || pos >= 240_000) {
            self.counted = true;
            if let Some(t) = self.state.current() {
                (self.on_played)(t);
            }
        }
        if self.state.playing && sink.empty() {
            match self.preload.take() {
                // The lined-up track played out too before we looked (a very
                // short one): it's the one that just ended.
                Some(Preload {
                    index,
                    queued: Some(_),
                    ..
                }) => {
                    self.state.index = Some(index);
                    self.counted = true;
                }
                // The next track is still being opened (this one ended earlier
                // than its listed length): wait for it rather than opening it again.
                Some(Preload {
                    index,
                    rx: Some(rx),
                    queued: None,
                    ..
                }) => {
                    self.state.loading = true;
                    self.publish();
                    let r = rx
                        .recv()
                        .unwrap_or_else(|_| Err("Couldn't open the next track".into()));
                    self.state.loading = false;
                    if let Ok(o) = r {
                        if let Some(track) = self.state.queue.get(index).cloned() {
                            self.counted = false;
                            self.state.index = Some(index);
                            self.state.duration_ms = track.duration_ms;
                            self.state.error = None;
                            self.streaming = o.streaming;
                            self.start(o.source, index, &track);
                            return true;
                        }
                    }
                }
                _ => {}
            }
            self.advance(true);
            return true;
        }
        self.preload_next();
        switched
    }

    fn remaining_ms(&self) -> u64 {
        self.state
            .duration_ms
            .saturating_sub(self.state.position_ms)
    }

    /// The queue entry that plays when the current one ends on its own.
    fn next_index(&self) -> Option<usize> {
        let i = self.state.index?;
        let len = self.state.queue.len();
        if self.state.repeat == Repeat::One {
            Some(i)
        } else if i + 1 < len {
            Some(i + 1)
        } else if self.state.repeat == Repeat::All && len > 0 {
            Some(0)
        } else {
            None
        }
    }

    /// Near the end of a track, opens the next one on another thread, then
    /// lines it up in the sink so it starts the moment this one ends.
    fn preload_next(&mut self) {
        if let Some(p) = &mut self.preload {
            let Some(rx) = &p.rx else { return };
            let Ok(r) = rx.try_recv() else { return };
            p.rx = None;
            match (r, &self.sink) {
                (Ok(o), Some(sink)) if sink.len() == 1 => {
                    let cancel = Arc::new(AtomicBool::new(false));
                    let duration = o.source.total_duration();
                    sink.append(Cancelable {
                        inner: o.source,
                        cancel: cancel.clone(),
                    });
                    p.queued = Some(Queued {
                        cancel,
                        streaming: o.streaming,
                        duration,
                    });
                }
                (Ok(_), _) => {}
                (Err(e), _) => log::info!("couldn't open the next track ahead of time: {e}"),
            }
            return;
        }
        if !self.state.playing || self.state.duration_ms == 0 {
            return;
        }
        let Some(cur) = self.state.current() else {
            return;
        };
        if cur.path.starts_with("stream:") {
            return;
        }
        let Some(n) = self.next_index() else { return };
        let Some(next) = self.state.queue.get(n).cloned() else {
            return;
        };
        // Live radio has no end to line up behind; a podcast resuming partway
        // needs a seek, which only works on the playing track.
        if next.path.starts_with("stream:") || next.resume_ms.is_some_and(|m| m > 5000) {
            return;
        }
        let lead = if is_remote(&next.path) {
            LEAD_REMOTE
        } else {
            LEAD_LOCAL
        };
        if self.remaining_ms() > lead {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let path = next.path.clone();
        if is_remote(&next.path) {
            // Looking it up can take seconds: do it off this thread.
            let resolver = self.resolver.clone();
            let spawned = thread::Builder::new()
                .name("rytunes-preload".into())
                .spawn(move || {
                    let _ = tx.send(open_track(&resolver, &next));
                });
            if spawned.is_err() {
                return;
            }
        } else {
            // A local file opens in milliseconds: line it up now.
            let _ = tx.send(open_track(&self.resolver, &next));
        }
        self.preload = Some(Preload {
            index: n,
            path,
            rx: Some(rx),
            queued: None,
        });
        self.preload_next();
    }

    /// After the queue, shuffle or repeat changed: keep the lined-up track if
    /// it's still the one that plays next, otherwise drop it.
    fn check_preload(&mut self) {
        let Some(p) = &self.preload else { return };
        let want = self
            .next_index()
            .and_then(|n| self.state.queue.get(n).map(|t| (n, t.path == p.path)));
        match want {
            Some((n, true)) => self.preload.as_mut().unwrap().index = n,
            _ => self.drop_preload(),
        }
    }

    fn drop_preload(&mut self) {
        if let Some(q) = self.preload.take().and_then(|p| p.queued) {
            q.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn handle(&mut self, cmd: Command) {
        self.handle_inner(cmd);
        self.check_preload();
    }

    fn handle_inner(&mut self, cmd: Command) {
        match cmd {
            Command::Load { queue, start } => {
                self.original = queue.clone();
                self.state.queue = queue;
                let mut start = start.min(self.state.queue.len().saturating_sub(1));
                if self.state.shuffle && !self.state.queue.is_empty() {
                    start = self.shuffle_around(start);
                }
                self.play_at(start);
            }
            Command::PlayIndex(i) => self.play_at(i),
            Command::TogglePause => match &self.sink {
                Some(sink) if self.state.index.is_some() => {
                    if sink.is_paused() {
                        sink.play();
                        self.state.playing = true;
                    } else {
                        sink.pause();
                        self.state.playing = false;
                    }
                }
                _ => {
                    // Nothing loaded yet: resume the current queue entry, if any.
                    if let Some(i) = self.state.index {
                        self.play_at(i);
                    }
                }
            },
            Command::Next => self.advance(false),
            Command::Previous => {
                if self.state.position_ms > 3000 || self.state.index == Some(0) {
                    self.seek(Duration::ZERO);
                } else if let Some(i) = self.state.index {
                    self.play_at(i - 1);
                }
            }
            Command::Seek(d) => self.seek(d),
            Command::Volume(v) => {
                self.state.volume = v.clamp(0.0, 1.0);
                if let Some(sink) = &self.sink {
                    sink.set_volume(self.state.volume * self.state.volume);
                }
            }
            Command::Shuffle(on) => {
                if on == self.state.shuffle {
                    return;
                }
                self.state.shuffle = on;
                let cur = self.state.index;
                if on {
                    if let Some(i) = cur {
                        self.state.index = Some(self.shuffle_around(i));
                    } else {
                        self.shuffle_around(0);
                    }
                } else {
                    let current_path = self.state.current().map(|t| t.path.clone());
                    self.state.queue = self.original.clone();
                    self.state.index = current_path
                        .and_then(|p| self.state.queue.iter().position(|t| t.path == p))
                        .or(cur);
                }
            }
            Command::Repeat(r) => self.state.repeat = r,
            Command::Enqueue { tracks, next } => {
                let at = match (next, self.state.index) {
                    (true, Some(i)) => i + 1,
                    _ => self.state.queue.len(),
                };
                let was_empty = self.state.queue.is_empty();
                for (k, t) in tracks.iter().enumerate() {
                    self.state.queue.insert(at + k, t.clone());
                }
                self.original.extend(tracks);
                if was_empty {
                    // Nothing was loaded: start playing the new queue.
                    self.state.index = Some(0);
                    self.play_at(0);
                }
            }
            Command::RemoveFromQueue(i) => {
                if i >= self.state.queue.len() {
                    return;
                }
                let removed = self.state.queue.remove(i);
                if let Some(pos) = self.original.iter().position(|t| t.path == removed.path) {
                    self.original.remove(pos);
                }
                match self.state.index {
                    Some(cur) if cur == i => {
                        // Removing the playing track moves on to what's now at `i`.
                        if i < self.state.queue.len() {
                            self.play_at(i);
                        } else {
                            self.stop();
                            self.state.index = if self.state.queue.is_empty() {
                                None
                            } else {
                                Some(0)
                            };
                        }
                    }
                    Some(cur) if cur > i => self.state.index = Some(cur - 1),
                    _ => {}
                }
            }
            Command::MoveInQueue { from, to } => {
                let len = self.state.queue.len();
                if from >= len || to >= len || from == to {
                    return;
                }
                let t = self.state.queue.remove(from);
                self.state.queue.insert(to, t);
                if let Some(cur) = self.state.index {
                    self.state.index = Some(if cur == from {
                        to
                    } else if from < cur && to >= cur {
                        cur - 1
                    } else if from > cur && to <= cur {
                        cur + 1
                    } else {
                        cur
                    });
                }
            }
            Command::ClearQueue => match self.state.current().cloned() {
                Some(t) => {
                    self.state.queue = vec![t.clone()];
                    self.original = vec![t];
                    self.state.index = Some(0);
                }
                None => {
                    self.state.queue.clear();
                    self.original.clear();
                }
            },
        }
    }

    /// Puts `queue[keep]` first and shuffles the rest. Returns the new index (0).
    fn shuffle_around(&mut self, keep: usize) -> usize {
        let q = &mut self.state.queue;
        if q.is_empty() {
            return 0;
        }
        q.swap(0, keep);
        for i in (2..q.len()).rev() {
            let j = 1 + self.rng.next(i);
            q.swap(i, j);
        }
        0
    }

    fn advance(&mut self, natural_end: bool) {
        let Some(i) = self.state.index else { return };
        let len = self.state.queue.len();
        if natural_end && self.state.repeat == Repeat::One {
            self.play_at(i);
        } else if i + 1 < len {
            self.play_at(i + 1);
        } else if self.state.repeat == Repeat::All && len > 0 {
            self.play_at(0);
        } else {
            // End of queue: stop and rewind to the first track.
            self.stop();
            self.state.index = if len > 0 { Some(0) } else { None };
        }
    }

    fn stop(&mut self) {
        self.drop_preload();
        self.streaming = None;
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.state.playing = false;
        self.state.position_ms = 0;
    }

    fn seek(&mut self, d: Duration) {
        if self
            .state
            .current()
            .map(|t| t.path.starts_with("stream:"))
            .unwrap_or(false)
        {
            return;
        }
        if let Some((handle, hint, false)) = self.streaming.clone() {
            // First seek in a stream: reopen it seekable over what has downloaded.
            let was_playing = self.state.playing;
            self.state.loading = true;
            self.publish();
            let built = handle.reader().map_err(|e| e.to_string()).and_then(|r| {
                build_stream_decoder(r, handle.len(), hint, true).map_err(|e| e.to_string())
            });
            self.state.loading = false;
            match built {
                Ok(source) => {
                    self.drop_preload();
                    if let Some(old) = self.sink.take() {
                        old.stop();
                    }
                    let sink = rodio::Sink::connect_new(self.stream.as_ref().unwrap().mixer());
                    sink.set_volume(self.state.volume * self.state.volume);
                    sink.append(source);
                    if let Err(e) = sink.try_seek(d) {
                        log::warn!("seek failed: {e}");
                    }
                    if was_playing {
                        sink.play();
                    } else {
                        sink.pause();
                    }
                    self.state.position_ms = sink.get_pos().as_millis() as u64;
                    self.sink = Some(sink);
                    self.streaming = Some((handle, hint, true));
                }
                Err(e) => log::warn!("reopening the stream to seek failed: {e}"),
            }
            return;
        }
        if let Some(sink) = &self.sink {
            if let Err(e) = sink.try_seek(d) {
                log::warn!("seek failed: {e}");
            }
            self.state.position_ms = sink.get_pos().as_millis() as u64;
        }
    }

    /// Starts a decoded source as queue entry `i`, resuming where the track
    /// asks to (podcasts).
    fn start<S>(&mut self, source: S, i: usize, track: &Track)
    where
        S: rodio::Source + Send + 'static,
    {
        // Radio episodes and streams may arrive without a known length.
        if self.state.duration_ms == 0 {
            if let Some(d) = source.total_duration().filter(|d| !d.is_zero()) {
                self.state.duration_ms = d.as_millis() as u64;
                if let Some(t) = self.state.queue.get_mut(i) {
                    t.duration_ms = self.state.duration_ms;
                }
            }
        }
        let sink = rodio::Sink::connect_new(self.stream.as_ref().unwrap().mixer());
        sink.set_volume(self.state.volume * self.state.volume);
        sink.append(source);
        if let Some(ms) = track.resume_ms.filter(|m| *m > 5000) {
            if let Err(e) = sink.try_seek(Duration::from_millis(ms)) {
                log::warn!("resume seek: {e}");
            }
        }
        sink.play();
        self.sink = Some(sink);
        self.state.playing = true;
    }

    fn play_at(&mut self, i: usize) {
        let Some(track) = self.state.queue.get(i).cloned() else {
            return;
        };
        self.stop();
        self.counted = false;
        self.state.index = Some(i);
        self.state.duration_ms = track.duration_ms;
        self.state.error = None;
        if let Err(e) = self.ensure_output() {
            self.state.error = Some(e);
            return;
        }
        // Live radio: an endless HTTP stream, decoded as it arrives.
        if let Some(url) = track.path.strip_prefix("stream:") {
            self.state.loading = true;
            self.publish();
            let r = HttpStream::open(url);
            self.state.loading = false;
            match r.and_then(|(reader, hint)| {
                let mut b = rodio::Decoder::builder()
                    .with_data(reader)
                    .with_seekable(false);
                if let Some(h) = hint {
                    b = b.with_hint(h);
                }
                b.build()
                    .map_err(|e| format!("Can't play this stream: {e}"))
            }) {
                Ok(source) => {
                    let sink = rodio::Sink::connect_new(self.stream.as_ref().unwrap().mixer());
                    sink.set_volume(self.state.volume * self.state.volume);
                    sink.append(source);
                    sink.play();
                    self.sink = Some(sink);
                    self.state.playing = true;
                    self.counted = true; // radio doesn't count as library plays
                }
                Err(e) => self.state.error = Some(e),
            }
            return;
        }
        let remote = is_remote(&track.path);
        if remote {
            self.state.loading = true;
            self.publish();
        }
        let r = open_track(&self.resolver, &track);
        self.state.loading = false;
        match r {
            Ok(o) => {
                self.streaming = o.streaming;
                self.start(o.source, i, &track)
            }
            Err(e) => {
                log::warn!("{e}");
                self.state.error = Some(e);
            }
        }
    }
}

/// Fetches (if it isn't a local file) and decodes a track, ready to play.
/// Blocks; used for the track being started and, on another thread, the next.
fn open_track(resolver: &Resolver, track: &Track) -> Result<Opened, String> {
    let mut path = track.path.clone();
    if is_remote(&path) {
        match resolver(track)? {
            Resolved::File(p) => path = p,
            Resolved::Stream(o) => {
                // Decode straight through: a seekable MP4 decoder reads
                // every fragment of the file before playing, which is as
                // slow as downloading first. Seeking reopens it (`seek`).
                let resume = track.resume_ms.is_some_and(|m| m > 5000);
                let handle = o.reader.handle();
                // Files whose index sits at the end can't be read straight through.
                let built = match build_stream_decoder(o.reader, o.len, o.hint, resume) {
                    Err(e) if !resume => {
                        log::info!(
                            "{}: straight-through decoding failed ({e}); reading it seekable",
                            track.title
                        );
                        handle.reader().map_err(|e| e.to_string()).and_then(|r| {
                            build_stream_decoder(r, o.len, o.hint, true)
                                .map(|d| (d, true))
                                .map_err(|e| e.to_string())
                        })
                    }
                    other => other.map(|d| (d, resume)).map_err(|e| e.to_string()),
                };
                let (source, seekable) =
                    built.map_err(|e| format!("Can't play {}: {e}", track.title))?;
                return Ok(Opened {
                    source: Box::new(source),
                    streaming: Some((handle, o.hint, seekable)),
                });
            }
        }
    }
    // Opus needs its own decoder (see opus.rs).
    if crate::opus::is_opus(std::path::Path::new(&path)) {
        let source = crate::opus::OpusSource::open(std::path::Path::new(&path))
            .map_err(|e| format!("Can't decode {}: {e}", track.title))?;
        log::info!(
            "playing Opus: {} ({} Hz, {} ch)",
            track.title,
            rodio::Source::sample_rate(&source),
            rodio::Source::channels(&source)
        );
        return Ok(Opened {
            source: Box::new(source),
            streaming: None,
        });
    }
    // rodio's decoder trims encoder padding (gapless) by default.
    let source = File::open(&path)
        .map_err(|e| format!("Can't open {path}: {e}"))
        .and_then(|f| {
            rodio::Decoder::try_from(f).map_err(|e| format!("Can't decode {}: {e}", track.title))
        })?;
    Ok(Opened {
        source: Box::new(source),
        streaming: None,
    })
}

/// A source that can be ended early from outside: a track lined up in the sink
/// that's no longer next (the queue changed) is cut off before it plays.
struct Cancelable<S> {
    inner: S,
    cancel: Arc<AtomicBool>,
}

impl<S: rodio::Source> Iterator for Cancelable<S> {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<rodio::Sample> {
        if self.cancel.load(Ordering::Relaxed) {
            return None;
        }
        self.inner.next()
    }
}

impl<S: rodio::Source> rodio::Source for Cancelable<S> {
    fn current_span_len(&self) -> Option<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            Some(0)
        } else {
            self.inner.current_span_len()
        }
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.inner.try_seek(pos)
    }
}

/// A live HTTP audio stream as a reader the decoder can use. It can't seek;
/// `Seek` only reports the current position (all the probe asks for).
struct HttpStream {
    body: std::sync::Mutex<reqwest::blocking::Response>,
    pos: u64,
}

impl HttpStream {
    /// Connects and returns the stream plus a format hint from its content type.
    fn open(url: &str) -> Result<(Self, Option<&'static str>), String> {
        let resp = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())?
            .get(url)
            .send()
            .map_err(|e| format!("Couldn't connect to the stream: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("The stream answered {}", resp.status()));
        }
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();
        let hint = if ct.contains("mpeg") || ct.contains("mp3") {
            Some("mp3")
        } else if ct.contains("aac") || ct.contains("aacp") {
            Some("aac")
        } else if ct.contains("ogg") {
            Some("ogg")
        } else {
            None
        };
        Ok((
            Self {
                body: std::sync::Mutex::new(resp),
                pos: 0,
            },
            hint,
        ))
    }
}

impl std::io::Read for HttpStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self
            .body
            .get_mut()
            .map_err(|_| std::io::Error::other("stream poisoned"))?
            .read(buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl std::io::Seek for HttpStream {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        match to {
            std::io::SeekFrom::Current(0) => Ok(self.pos),
            std::io::SeekFrom::Start(p) if p == self.pos => Ok(self.pos),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "live streams can't seek",
            )),
        }
    }
}

fn build_stream_decoder(
    reader: crate::stream::StreamReader,
    len: u64,
    hint: Option<&'static str>,
    seekable: bool,
) -> Result<rodio::Decoder<crate::stream::StreamReader>, rodio::decoder::DecoderError> {
    let mut b = rodio::Decoder::builder()
        .with_data(reader)
        .with_byte_len(len)
        .with_seekable(seekable)
        // Jump by byte estimate instead of decoding up to the target,
        // so a seek only downloads what's needed.
        .with_coarse_seek(true);
    if let Some(h) = hint {
        b = b.with_hint(h);
    }
    b.build()
}

#[cfg(test)]
mod gapless_tests {
    use super::*;

    /// Plays two halves of one tone back to back. Needs an audio device;
    /// the gap check reads what reached it (see the test notes in the commit).
    /// GAPLESS_FILES="a.wav,b.wav" cargo test gapless -- --ignored
    #[test]
    #[ignore]
    fn plays_halves_back_to_back() {
        let files = std::env::var("GAPLESS_FILES").expect("GAPLESS_FILES");
        let queue: Vec<Track> = files
            .split(',')
            .map(|p| Track {
                path: p.into(),
                title: p.into(),
                duration_ms: 3000,
                ..Default::default()
            })
            .collect();
        let player = Player::spawn(
            Box::new(|_| {}),
            Box::new(|_| {}),
            Arc::new(|_| Err("local only".into())),
        );
        player.send(Command::Load { queue, start: 0 });
        // Wait for it to start, then to finish; the recording is what's checked.
        let mut started = false;
        for _ in 0..400 {
            thread::sleep(Duration::from_millis(25));
            let s = player.state();
            started |= s.playing;
            if started && !s.playing {
                break;
            }
        }
        assert!(started && player.state().error.is_none(), "{:?}", player.state().error);
    }
}
