//! Music library: folder scanning, tag reading and the SQLite store.
//!
//! Tracks are read with `lofty` and kept in a small SQLite database under the
//! platform data directory (`~/.local/share/ryTunes/library.db` on Linux,
//! `%APPDATA%\ryTunes\library.db` on Windows). Albums are derived on the fly by
//! grouping tracks on (album artist, album), so there is no album table to keep
//! in sync.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use lofty::file::FileType;
use lofty::prelude::*;
use lofty::tag::ItemKey;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use walkdir::WalkDir;

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "mp4", "aac", "wav", "aif", "aiff", "wv", "ape",
];

pub const LOSSLESS_FORMATS: &[&str] = &["FLAC", "WAV", "AIFF", "ALAC", "APE", "WV"];

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: Option<i32>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub duration_ms: u64,
    pub format: String,
    pub sample_rate: Option<u32>,
    pub bitrate: Option<u32>,
    pub added_at: i64,
    pub album_id: String,
    pub play_count: u32,
    pub last_played: Option<i64>,
    pub favourite: bool,
    /// Video id for tracks downloaded from YouTube Music (from the comment tag).
    pub youtube_id: Option<String>,
    /// Remote cover for tracks that aren't in the library (YouTube previews).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art_url: Option<String>,
    /// Where to start playing (podcast episodes resume).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_ms: Option<u64>,
    /// For a streaming addon's song: its artist's page ("addon:<id>:<browse>").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_link: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<i32>,
    pub format: String,
    pub lossless: bool,
    pub track_count: u32,
    pub duration_ms: u64,
    pub added_at: i64,
    /// Track whose file is used to find the cover.
    pub cover_track_id: i64,
    /// Some tracks were downloaded from YouTube Music.
    pub from_youtube: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub albums: u32,
    pub tracks: u32,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub scanned: u32,
    pub added_or_updated: u32,
    pub removed: u32,
    pub failed: u32,
}

/// Stable id for an album: lower-cased album artist + album title.
pub fn album_key(album_artist: &str, album: &str) -> String {
    format!("{}\u{1f}{}", album_artist.trim().to_lowercase(), album.trim().to_lowercase())
}

/// URL-safe album id derived from the key (hex of a 64-bit FNV-1a hash).
pub fn album_id(album_artist: &str, album: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in album_key(album_artist, album).bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

pub struct Library {
    conn: Connection,
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn mtime_secs(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn format_name(ft: &FileType, path: &Path) -> String {
    let s = match ft {
        FileType::Mpeg => "MP3",
        FileType::Flac => "FLAC",
        FileType::Opus => "Opus",
        FileType::Vorbis => "Ogg",
        FileType::Speex => "Speex",
        FileType::Mp4 => "M4A",
        FileType::Aac => "AAC",
        FileType::Wav => "WAV",
        FileType::Aiff => "AIFF",
        FileType::WavPack => "WV",
        FileType::Ape => "APE",
        FileType::Mpc => "MPC",
        _ => "",
    };
    if !s.is_empty() {
        return s.to_string();
    }
    path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// "artist", "album" or "track".
    pub kind: String,
    pub text: String,
    pub detail: String,
    /// Artist name, album id or track id.
    pub id: String,
}

/// `%word%` for LIKE, with LIKE's own wildcards escaped.
fn like_pattern(word: &str) -> String {
    let esc = word.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("%{esc}%")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Podcast {
    pub id: i64,
    pub feed_url: String,
    pub title: String,
    pub author: String,
    pub image: String,
    pub description: String,
    pub episode_count: u32,
    pub unplayed: u32,
    pub latest: i64,
    pub downloaded: u32,
    /// This show's own choices (auto-download, keep, skip intro…).
    pub settings: crate::podcast_dl::ShowSettings,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PodcastEpisode {
    pub id: i64,
    pub podcast_id: i64,
    pub podcast_title: String,
    pub title: String,
    pub published: i64,
    pub duration_sec: u64,
    pub audio_url: String,
    pub image: String,
    pub description: String,
    pub position_ms: u64,
    pub played: bool,
    /// The downloaded file, if any.
    pub download_path: Option<String>,
    /// "auto" (by the auto-download setting) or "manual".
    pub download_kind: Option<String>,
    pub played_at: i64,
}

const EPISODE_COLUMNS: &str = "e.id, e.podcast_id, p.title, e.title, e.published, e.duration_sec, e.audio_url, e.image, e.description, e.position_ms, e.played, e.download_path, e.download_kind, e.played_at";

fn row_to_episode(r: &rusqlite::Row) -> rusqlite::Result<PodcastEpisode> {
    Ok(PodcastEpisode {
        id: r.get(0)?,
        podcast_id: r.get(1)?,
        podcast_title: r.get(2)?,
        title: r.get(3)?,
        published: r.get(4)?,
        duration_sec: r.get::<_, i64>(5)? as u64,
        audio_url: r.get(6)?,
        image: r.get(7)?,
        description: r.get(8)?,
        position_ms: r.get::<_, i64>(9)? as u64,
        played: r.get::<_, i64>(10)? != 0,
        download_path: r.get(11)?,
        download_kind: r.get(12)?,
        played_at: r.get(13)?,
    })
}

/// Whether an artist credit ("A feat. B", "A, B & C") includes `name`
/// (case-insensitive). The whole credit always counts, so "Harbor & Ash" matches itself.
pub fn credits(credit: &str, name: &str) -> bool {
    let c = credit.trim().to_lowercase();
    let n = name.trim().to_lowercase();
    if n.is_empty() {
        return false;
    }
    if c == n {
        return true;
    }
    let mut parts = vec![c.clone()];
    for sep in [" featuring ", " feat. ", " feat ", " ft. ", " ft ", " with ", " vs. ", " x ", ", ", " & ", " + ", " / ", "; "] {
        parts = parts.iter().flat_map(|p| p.split(sep).map(|x| x.trim().to_string()).collect::<Vec<_>>()).collect();
    }
    parts.iter().any(|p| p.trim_matches(|ch: char| ch == '(' || ch == ')') == n)
}

/// The video id in a YouTube watch URL ("…watch?v=ID…").
pub fn youtube_id_from(text: &str) -> Option<String> {
    let i = text.find("youtube.com/watch?v=")? + "youtube.com/watch?v=".len();
    let id: String = text[i..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    (id.len() >= 6).then_some(id)
}

fn parse_year(s: &str) -> Option<i32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 4 {
        digits[..4].parse().ok()
    } else {
        None
    }
}

/// Reads tags and audio properties for one file. Missing tags fall back to the
/// file name (title) and folder names (album / artist).
pub fn read_track(path: &Path) -> Result<Track> {
    let tagged = lofty::read_from_path(path).with_context(|| format!("reading {}", path.display()))?;
    let props = tagged.properties();
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());

    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let parent = path.parent();
    let folder = parent.and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string());
    let grand = parent
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string());

    let get = |k: ItemKey| tag.and_then(|t| t.get_string(&k)).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

    let title = tag.and_then(|t| t.title()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or(stem);
    let artist = tag
        .and_then(|t| t.artist())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| grand.clone())
        .unwrap_or_else(|| "Unknown Artist".into());
    let album = tag
        .and_then(|t| t.album())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| folder.clone())
        .unwrap_or_else(|| "Unknown Album".into());
    let album_artist = get(ItemKey::AlbumArtist).unwrap_or_else(|| artist.clone());
    let year = get(ItemKey::Year)
        .or_else(|| get(ItemKey::RecordingDate))
        .or_else(|| get(ItemKey::OriginalReleaseDate))
        .and_then(|s| parse_year(&s));

    Ok(Track {
        id: 0,
        path: path.to_string_lossy().to_string(),
        title,
        album_id: album_id(&album_artist, &album),
        artist,
        album,
        album_artist,
        year,
        track_no: tag.and_then(|t| t.track()),
        disc_no: tag.and_then(|t| t.disk()),
        duration_ms: props.duration().as_millis() as u64,
        format: format_name(&tagged.file_type(), path),
        sample_rate: props.sample_rate(),
        bitrate: props.audio_bitrate(),
        added_at: now_secs(),
        play_count: 0,
        last_played: None,
        favourite: false,
        youtube_id: tag.and_then(|t| t.comment()).and_then(|c| youtube_id_from(&c)),
        art_url: None,
        resume_ms: None,
        artist_link: None,
    })
}

/// Schema upgrades, tracked with `PRAGMA user_version`.
fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(
            "ALTER TABLE tracks ADD COLUMN play_count INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE tracks ADD COLUMN last_played INTEGER;
             ALTER TABLE tracks ADD COLUMN favourite INTEGER NOT NULL DEFAULT 0;
             CREATE TABLE IF NOT EXISTS playlists (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS playlist_items (
                 playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                 position INTEGER NOT NULL,
                 track_id INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS playlist_items_pl ON playlist_items(playlist_id, position);
             PRAGMA user_version = 1;",
        )?;
    }
    if version < 3 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS podcasts (
                 id INTEGER PRIMARY KEY,
                 feed_url TEXT NOT NULL UNIQUE,
                 title TEXT NOT NULL,
                 author TEXT NOT NULL DEFAULT '',
                 image TEXT NOT NULL DEFAULT '',
                 description TEXT NOT NULL DEFAULT '',
                 added_at INTEGER NOT NULL,
                 refreshed_at INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS podcast_episodes (
                 id INTEGER PRIMARY KEY,
                 podcast_id INTEGER NOT NULL REFERENCES podcasts(id) ON DELETE CASCADE,
                 guid TEXT NOT NULL,
                 title TEXT NOT NULL,
                 published INTEGER NOT NULL DEFAULT 0,
                 duration_sec INTEGER NOT NULL DEFAULT 0,
                 audio_url TEXT NOT NULL,
                 image TEXT NOT NULL DEFAULT '',
                 description TEXT NOT NULL DEFAULT '',
                 position_ms INTEGER NOT NULL DEFAULT 0,
                 played INTEGER NOT NULL DEFAULT 0,
                 UNIQUE(podcast_id, guid)
             );
             CREATE INDEX IF NOT EXISTS podcast_episodes_pub ON podcast_episodes(podcast_id, published DESC);",
        )?;
    }
    if version < 2 {
        // Re-read every file once (mtime 0) so existing YouTube downloads get their id.
        conn.execute_batch(
            "ALTER TABLE tracks ADD COLUMN youtube_id TEXT;
             UPDATE tracks SET mtime = 0;
             PRAGMA user_version = 2;",
        )?;
    }
    if version < 3 {
        conn.execute_batch("PRAGMA user_version = 3;")?;
    }
    if version < 4 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS radio_presets (uuid TEXT PRIMARY KEY, position INTEGER NOT NULL, station TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS radio_plays (uuid TEXT NOT NULL, played_at INTEGER NOT NULL, station TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS radio_plays_at ON radio_plays (played_at);
             PRAGMA user_version = 4;",
        )?;
    }
    if version < 5 {
        // Playlist slots waiting for a YouTube Music download to finish.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS playlist_pending (playlist_id INTEGER NOT NULL, position INTEGER NOT NULL, youtube_id TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS playlist_pending_yt ON playlist_pending (youtube_id);
             PRAGMA user_version = 5;",
        )?;
    }
    if version < 6 {
        // Playlists Claude makes: kept apart from the user's own, with YouTube
        // songs stored as references (streamed, never downloaded) until kept.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ai_playlists (id INTEGER PRIMARY KEY, name TEXT NOT NULL, note TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS ai_playlist_items (playlist_id INTEGER NOT NULL, position INTEGER NOT NULL, track_id INTEGER, yt TEXT);
             CREATE INDEX IF NOT EXISTS ai_playlist_items_pl ON ai_playlist_items (playlist_id, position);
             CREATE TABLE IF NOT EXISTS cleanup_proposals (id INTEGER PRIMARY KEY, created_at INTEGER NOT NULL, status TEXT NOT NULL DEFAULT 'open', body TEXT NOT NULL);
             PRAGMA user_version = 6;",
        )?;
    }
    if version < 7 {
        // Podcast downloads, per-show settings, and when an episode was finished
        // (for "remove played downloads after…").
        conn.execute_batch(
            "ALTER TABLE podcasts ADD COLUMN settings TEXT NOT NULL DEFAULT '{}';
             ALTER TABLE podcast_episodes ADD COLUMN download_path TEXT;
             ALTER TABLE podcast_episodes ADD COLUMN download_kind TEXT;
             ALTER TABLE podcast_episodes ADD COLUMN played_at INTEGER NOT NULL DEFAULT 0;
             PRAGMA user_version = 7;",
        )?;
    }
    Ok(())
}

const TRACK_COLUMNS: &str = "id, path, title, artist, album, album_artist, year, track_no, disc_no, \
     duration_ms, format, sample_rate, bitrate, added_at, album_id, play_count, last_played, favourite, youtube_id";

fn row_to_track(r: &rusqlite::Row) -> rusqlite::Result<Track> {
    Ok(Track {
        id: r.get(0)?,
        path: r.get(1)?,
        title: r.get(2)?,
        artist: r.get(3)?,
        album: r.get(4)?,
        album_artist: r.get(5)?,
        year: r.get(6)?,
        track_no: r.get(7)?,
        disc_no: r.get(8)?,
        duration_ms: r.get::<_, i64>(9)? as u64,
        format: r.get(10)?,
        sample_rate: r.get(11)?,
        bitrate: r.get(12)?,
        added_at: r.get(13)?,
        album_id: r.get(14)?,
        play_count: r.get(15)?,
        last_played: r.get(16)?,
        favourite: r.get::<_, i64>(17)? != 0,
        youtube_id: r.get(18)?,
        art_url: None,
        resume_ms: None,
        artist_link: None,
    })
}

impl Library {
    pub fn open(db_path: &Path) -> Result<Self> {
        if let Some(dir) = db_path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(db_path)?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS tracks (
                 id INTEGER PRIMARY KEY,
                 path TEXT NOT NULL UNIQUE,
                 title TEXT NOT NULL,
                 artist TEXT NOT NULL,
                 album TEXT NOT NULL,
                 album_artist TEXT NOT NULL,
                 year INTEGER,
                 track_no INTEGER,
                 disc_no INTEGER,
                 duration_ms INTEGER NOT NULL DEFAULT 0,
                 format TEXT NOT NULL DEFAULT '',
                 sample_rate INTEGER,
                 bitrate INTEGER,
                 mtime INTEGER NOT NULL DEFAULT 0,
                 added_at INTEGER NOT NULL DEFAULT 0,
                 album_id TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS tracks_album ON tracks(album_id);
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        migrate(&conn)?;
        Ok(Self { conn })
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Inserts or updates one track; `conn` may be a transaction.
    fn upsert_on(conn: &Connection, t: &Track, mtime: i64) -> Result<()> {
        conn.execute(
            "INSERT INTO tracks (path, title, artist, album, album_artist, year, track_no, disc_no,
                                 duration_ms, format, sample_rate, bitrate, mtime, added_at, album_id, youtube_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(path) DO UPDATE SET
                 title = excluded.title, artist = excluded.artist, album = excluded.album,
                 album_artist = excluded.album_artist, year = excluded.year, track_no = excluded.track_no,
                 disc_no = excluded.disc_no, duration_ms = excluded.duration_ms, format = excluded.format,
                 sample_rate = excluded.sample_rate, bitrate = excluded.bitrate, mtime = excluded.mtime,
                 album_id = excluded.album_id, youtube_id = excluded.youtube_id",
            params![
                t.path, t.title, t.artist, t.album, t.album_artist, t.year, t.track_no, t.disc_no,
                t.duration_ms as i64, t.format, t.sample_rate, t.bitrate, mtime, t.added_at, t.album_id, t.youtube_id
            ],
        )?;
        Ok(())
    }

    /// Walks `root`, (re)reads files whose mtime changed and drops tracks whose
    /// files are gone. `progress(done, total)` is called as files are processed.
    pub fn scan(&mut self, root: &Path, mut progress: impl FnMut(u32, u32)) -> Result<ScanReport> {
        let files: Vec<PathBuf> = WalkDir::new(root)
            .follow_links(true)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .filter(|e| {
                e.path()
                    .extension()
                    .map(|x| AUDIO_EXTENSIONS.contains(&x.to_string_lossy().to_lowercase().as_str()))
                    .unwrap_or(false)
            })
            .map(|e| e.into_path())
            .collect();

        let known: std::collections::HashMap<String, i64> = {
            let mut stmt = self.conn.prepare("SELECT path, mtime FROM tracks")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            rows.filter_map(|r| r.ok()).collect()
        };

        let mut report = ScanReport::default();
        let total = files.len() as u32;
        let mut seen = HashSet::new();
        let tx = self.conn.transaction()?;
        // Writes go through one transaction for speed.
        for (i, path) in files.iter().enumerate() {
            let p = path.to_string_lossy().to_string();
            seen.insert(p.clone());
            let mtime = mtime_secs(path);
            report.scanned += 1;
            if known.get(&p) == Some(&mtime) {
                // Unchanged.
            } else {
                match read_track(path) {
                    Ok(mut t) => {
                        // "Added" = when the file arrived, so first scans keep a useful order.
                        t.added_at = if mtime > 0 { mtime.min(now_secs()) } else { t.added_at };
                        Library::upsert_on(&tx, &t, mtime)?;
                        report.added_or_updated += 1;
                    }
                    Err(e) => {
                        log::warn!("{e:#}");
                        report.failed += 1;
                    }
                }
            }
            if i % 8 == 0 || i + 1 == files.len() {
                progress(i as u32 + 1, total);
            }
        }
        // Remove tracks under this root that no longer exist.
        let root_s = root.to_string_lossy().to_string();
        for p in known.keys() {
            if p.starts_with(&root_s) && !seen.contains(p) {
                tx.execute("DELETE FROM tracks WHERE path = ?1", [p])?;
                report.removed += 1;
            }
        }
        tx.commit()?;
        Ok(report)
    }

    pub fn albums(&self) -> Result<Vec<Album>> {
        let mut stmt = self.conn.prepare(
            "SELECT album_id, album, album_artist, MAX(year), GROUP_CONCAT(DISTINCT format),
                    COUNT(*), SUM(duration_ms), MIN(added_at),
                    (SELECT t2.id FROM tracks t2 WHERE t2.album_id = t.album_id
                       ORDER BY COALESCE(t2.disc_no, 1), COALESCE(t2.track_no, 0), t2.path LIMIT 1),
                    MAX(youtube_id IS NOT NULL)
             FROM tracks t GROUP BY album_id",
        )?;
        let rows = stmt.query_map([], |r| {
            let formats: String = r.get::<_, Option<String>>(4)?.unwrap_or_default();
            let fmts: Vec<&str> = formats.split(',').filter(|s| !s.is_empty()).collect();
            let format = if fmts.len() == 1 { fmts[0].to_string() } else { "Mixed".to_string() };
            let lossless = !fmts.is_empty() && fmts.iter().all(|f| LOSSLESS_FORMATS.contains(f));
            Ok(Album {
                id: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
                year: r.get(3)?,
                format,
                lossless,
                track_count: r.get(5)?,
                duration_ms: r.get::<_, i64>(6)? as u64,
                added_at: r.get(7)?,
                cover_track_id: r.get(8)?,
                from_youtube: r.get::<_, i64>(9)? != 0,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Adds or refreshes one file (a finished download) without a full scan.
    pub fn import_file(&self, path: &Path) -> Result<Track> {
        let mut t = read_track(path)?;
        let mtime = mtime_secs(path);
        t.added_at = now_secs();
        Library::upsert_on(&self.conn, &t, mtime)?;
        let id: i64 = self.conn.query_row("SELECT id FROM tracks WHERE path = ?1", [&t.path], |r| r.get(0))?;
        Ok(self.track(id)?.expect("just inserted"))
    }

    /// Points track `id` at a new file (an upgraded copy of the same song),
    /// keeping its id — and so its playlists, plays and favourite — and its
    /// tags; only the audio details change.
    pub fn replace_track_file(&self, id: i64, path: &Path) -> Result<Track> {
        let t = read_track(path)?;
        // A scan may have picked the new file up as a track of its own.
        self.conn.execute("DELETE FROM tracks WHERE path = ?1 AND id != ?2", params![t.path, id])?;
        self.conn.execute(
            "UPDATE tracks SET path = ?1, format = ?2, sample_rate = ?3, bitrate = ?4, duration_ms = ?5, mtime = ?6, youtube_id = NULL WHERE id = ?7",
            params![t.path, t.format, t.sample_rate, t.bitrate, t.duration_ms as i64, mtime_secs(path), id],
        )?;
        self.track(id)?.ok_or_else(|| anyhow::anyhow!("track {id} is gone"))
    }

    pub fn album(&self, id: &str) -> Result<Option<Album>> {
        Ok(self.albums()?.into_iter().find(|a| a.id == id))
    }

    pub fn album_tracks(&self, id: &str) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {TRACK_COLUMNS} FROM tracks WHERE album_id = ?1
             ORDER BY COALESCE(disc_no, 1), COALESCE(track_no, 0), path"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([id], row_to_track)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn track(&self, id: i64) -> Result<Option<Track>> {
        let sql = format!("SELECT {TRACK_COLUMNS} FROM tracks WHERE id = ?1");
        Ok(self.conn.query_row(&sql, [id], row_to_track).optional()?)
    }

    pub fn tracks(&self, ids: &[i64]) -> Result<Vec<Track>> {
        ids.iter().map(|id| self.track(*id)).filter_map(|r| r.transpose()).collect()
    }

    pub fn stats(&self) -> Result<Stats> {
        Ok(self.conn.query_row(
            "SELECT COUNT(DISTINCT album_id), COUNT(*), COALESCE(SUM(duration_ms), 0) FROM tracks",
            [],
            |r| Ok(Stats { albums: r.get(0)?, tracks: r.get(1)?, duration_ms: r.get::<_, i64>(2)? as u64 }),
        )?)
    }
}


#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistSummary {
    pub name: String,
    pub album_count: u32,
    pub track_count: u32,
    pub duration_ms: u64,
    /// Album whose cover stands in for the artist picture.
    pub cover_album_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub track_count: u32,
    pub duration_ms: u64,
    /// Album of the first song, for the playlist's picture.
    pub cover_album_id: Option<String>,
}

/// A playlist Claude made (see `ai_playlists`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPlaylist {
    pub id: i64,
    pub name: String,
    pub note: String,
    pub track_count: u32,
    pub created_at: i64,
}

/// One song in an AI playlist: a library track, or a YouTube Music song that
/// streams when played.
#[derive(Debug, Clone)]
pub enum AiItem {
    Library(i64),
    Youtube(crate::youtube::parser::YtTrack),
}

/// A set of library changes Claude suggested, waiting for the user.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredProposal {
    pub id: i64,
    pub created_at: i64,
    pub status: String,
    pub body: serde_json::Value,
}

#[derive(Debug, Clone, Copy, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SmartKind {
    Newest,
    MostPlayed,
    NeverPlayed,
    Favourites,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub time_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    pub synced: bool,
    pub lines: Vec<LyricLine>,
    /// "lrc file" or "file tags".
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackDetails {
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub file_size: u64,
}

/// Parses LRC text. Lines with one or more `[mm:ss.xx]` stamps become timed
/// lines (sorted); metadata tags like `[ar:...]` are skipped. Text with no
/// stamps at all comes back as plain unsynced lines.
pub fn parse_lrc(text: &str) -> (bool, Vec<LyricLine>) {
    let mut timed: Vec<LyricLine> = vec![];
    let mut plain: Vec<LyricLine> = vec![];
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = vec![];
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            if let Some(ms) = parse_stamp(tag) {
                stamps.push(ms);
            } else if stamps.is_empty() && tag.contains(':') {
                // [ar:Artist] style metadata.
                rest = "";
                break;
            } else {
                break;
            }
            rest = rest[end + 1..].trim_start();
        }
        if stamps.is_empty() {
            if !raw.trim().is_empty() && !(raw.trim().starts_with('[') && raw.trim().ends_with(']')) {
                plain.push(LyricLine { time_ms: None, text: raw.trim().to_string() });
            }
        } else {
            for ms in stamps {
                timed.push(LyricLine { time_ms: Some(ms), text: rest.to_string() });
            }
        }
    }
    if timed.is_empty() {
        (false, plain)
    } else {
        timed.sort_by_key(|l| l.time_ms);
        (true, timed)
    }
}

fn parse_stamp(tag: &str) -> Option<u64> {
    let (m, s) = tag.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let s: f64 = s.trim().parse().ok()?;
    if !(0.0..60.0).contains(&s) {
        return None;
    }
    Some(m * 60_000 + (s * 1000.0).round() as u64)
}

/// Lyrics for an audio file: a sidecar `.lrc` first, then the lyrics tag.
pub fn read_lyrics(path: &Path) -> Option<Lyrics> {
    let lrc = path.with_extension("lrc");
    if let Ok(text) = std::fs::read_to_string(&lrc) {
        let (synced, lines) = parse_lrc(&text);
        if !lines.is_empty() {
            return Some(Lyrics { synced, lines, source: "lrc file".into() });
        }
    }
    let tagged = lofty::read_from_path(path).ok()?;
    for tag in tagged.tags() {
        if let Some(text) = tag.get_string(&ItemKey::Lyrics) {
            let (synced, lines) = parse_lrc(text);
            if !lines.is_empty() {
                return Some(Lyrics { synced, lines, source: "file tags".into() });
            }
        }
    }
    None
}

pub fn track_details(path: &Path) -> TrackDetails {
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    match lofty::read_from_path(path) {
        Ok(t) => {
            let p = t.properties();
            TrackDetails { bit_depth: p.bit_depth(), channels: p.channels(), file_size }
        }
        Err(_) => TrackDetails { bit_depth: None, channels: None, file_size },
    }
}

const TRACK_ORDER: &str = "LOWER(album_artist), album_id, COALESCE(disc_no, 1), COALESCE(track_no, 0), path";

impl Library {
    fn query_tracks(&self, where_order: &str, args: impl rusqlite::Params) -> Result<Vec<Track>> {
        let sql = format!("SELECT {TRACK_COLUMNS} FROM tracks {where_order}");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(args, row_to_track)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn all_tracks(&self) -> Result<Vec<Track>> {
        self.query_tracks(&format!("ORDER BY {TRACK_ORDER}"), [])
    }

    /// Album artists, grouped case-insensitively ("2Pac" and "2PAC" are one).
    pub fn artists(&self) -> Result<Vec<ArtistSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT MIN(album_artist), COUNT(DISTINCT album_id), COUNT(*), SUM(duration_ms),
                    (SELECT t2.album_id FROM tracks t2 WHERE LOWER(t2.album_artist) = LOWER(t.album_artist)
                       ORDER BY COALESCE(t2.year, 9999), t2.album LIMIT 1)
             FROM tracks t GROUP BY LOWER(album_artist) ORDER BY LOWER(album_artist)",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ArtistSummary {
                name: r.get(0)?,
                album_count: r.get(1)?,
                track_count: r.get(2)?,
                duration_ms: r.get::<_, i64>(3)? as u64,
                cover_album_id: r.get(4)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// The artist's own albums (they're the album artist) and the albums they
    /// appear on (credited on some tracks, e.g. "X feat. Name").
    pub fn artist_albums(&self, name: &str) -> Result<(Vec<Album>, Vec<Album>)> {
        let mut own = HashSet::new();
        let mut appears = HashSet::new();
        {
            let mut stmt = self.conn.prepare("SELECT album_id, album_artist, artist FROM tracks")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
            for (id, album_artist, artist) in rows.filter_map(|r| r.ok()) {
                if credits(&album_artist, name) {
                    own.insert(id);
                } else if credits(&artist, name) {
                    appears.insert(id);
                }
            }
        }
        let by_year = |a: &Album, b: &Album| a.year.unwrap_or(9999).cmp(&b.year.unwrap_or(9999)).then(a.title.cmp(&b.title));
        let all = self.albums()?;
        let mut mine: Vec<Album> = all.iter().filter(|a| own.contains(&a.id)).cloned().collect();
        let mut other: Vec<Album> = all.into_iter().filter(|a| appears.contains(&a.id) && !own.contains(&a.id)).collect();
        mine.sort_by(by_year);
        other.sort_by(by_year);
        Ok((mine, other))
    }

    /// The artist's most played tracks (as album artist or credited artist), falling back to album order.
    pub fn artist_top_tracks(&self, name: &str, limit: usize) -> Result<Vec<Track>> {
        let mut t: Vec<Track> = self
            .query_tracks(
                "ORDER BY play_count DESC, favourite DESC, COALESCE(year, 9999), album_id, COALESCE(disc_no, 1), COALESCE(track_no, 0)",
                [],
            )?
            .into_iter()
            .filter(|t| credits(&t.album_artist, name) || credits(&t.artist, name))
            .collect();
        t.truncate(limit);
        Ok(t)
    }

    /// Album artists ranked by how much they're played, then by how many
    /// albums are in the library: the seeds for recommendations.
    pub fn top_artists(&self, limit: usize) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT MIN(album_artist) FROM tracks
             WHERE LOWER(album_artist) NOT IN ('various artists', 'unknown artist', 'va', '')
             GROUP BY LOWER(album_artist)
             ORDER BY SUM(play_count) DESC, COUNT(DISTINCT album_id) DESC, MAX(added_at) DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| r.get(0))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    // ---- Home ------------------------------------------------------------

    pub fn recently_added_albums(&self, limit: usize) -> Result<Vec<Album>> {
        let mut a = self.albums()?;
        a.sort_by(|x, y| y.added_at.cmp(&x.added_at).then(x.title.cmp(&y.title)));
        a.truncate(limit);
        Ok(a)
    }

    /// Albums in the order they were last played.
    pub fn recently_played_albums(&self, limit: usize) -> Result<Vec<Album>> {
        let order: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT album_id FROM tracks WHERE last_played IS NOT NULL GROUP BY album_id ORDER BY MAX(last_played) DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map([limit as i64], |r| r.get(0))?;
            rows.filter_map(|r| r.ok()).collect()
        };
        let all = self.albums()?;
        Ok(order.iter().filter_map(|id| all.iter().find(|a| &a.id == id).cloned()).collect())
    }

    pub fn recently_played_tracks(&self, limit: usize) -> Result<Vec<Track>> {
        self.query_tracks("WHERE last_played IS NOT NULL ORDER BY last_played DESC LIMIT ?1", [limit as i64])
    }

    /// Library matches for a submitted search: albums, artists and tracks.
    /// Every word must appear (in any field); filtering happens in SQL.
    pub fn search(&self, query: &str, limit: usize) -> Result<(Vec<Album>, Vec<ArtistSummary>, Vec<Track>)> {
        let q = query.trim().to_lowercase();
        let words: Vec<String> = q.split_whitespace().map(like_pattern).collect();
        if words.is_empty() {
            return Ok((vec![], vec![], vec![]));
        }
        let all_words = |expr: &str| words.iter().enumerate().map(|(i, _)| format!("LOWER({expr}) LIKE ?{} ESCAPE '\\'", i + 1)).collect::<Vec<_>>().join(" AND ");
        let params = rusqlite::params_from_iter(words.iter());

        let album_ids: HashSet<String> = {
            let sql = format!("SELECT DISTINCT album_id FROM tracks WHERE {} LIMIT 200", all_words("album || ' ' || album_artist"));
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params.clone(), |r| r.get(0))?;
            rows.filter_map(|r| r.ok()).collect()
        };
        let mut albums: Vec<Album> = if album_ids.is_empty() { vec![] } else { self.albums()?.into_iter().filter(|a| album_ids.contains(&a.id)).collect() };
        albums.sort_by_key(|a| (!a.title.to_lowercase().starts_with(&q), a.title.to_lowercase()));
        albums.truncate(limit);

        let names: HashSet<String> = {
            let sql = format!("SELECT DISTINCT LOWER(album_artist) FROM tracks WHERE {} LIMIT 100", all_words("album_artist"));
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params.clone(), |r| r.get(0))?;
            rows.filter_map(|r| r.ok()).collect()
        };
        let mut artists: Vec<ArtistSummary> = if names.is_empty() { vec![] } else { self.artists()?.into_iter().filter(|a| names.contains(&a.name.to_lowercase())).collect() };
        artists.sort_by_key(|a| (!a.name.to_lowercase().starts_with(&q), a.name.to_lowercase()));
        artists.truncate(limit);

        let mut tracks = self.query_tracks(
            &format!("WHERE {} ORDER BY play_count DESC, {TRACK_ORDER} LIMIT {}", all_words("title || ' ' || artist || ' ' || album"), limit * 3),
            params,
        )?;
        tracks.sort_by_key(|t| !t.title.to_lowercase().starts_with(&q));
        Ok((albums, artists, tracks))
    }

    /// Text-only suggestions while typing: a few artists, albums and songs
    /// whose names start with (or contain) what's typed. Cheap on purpose.
    pub fn suggest(&self, query: &str, limit: usize) -> Result<Vec<Suggestion>> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Ok(vec![]);
        }
        let pat = like_pattern(&q);
        let mut out = vec![];
        let mut artist_stmt = self.conn.prepare(
            "SELECT MIN(album_artist) FROM tracks WHERE LOWER(album_artist) LIKE ?1 ESCAPE '\\'
             GROUP BY LOWER(album_artist) ORDER BY LOWER(album_artist) LIKE ?2 ESCAPE '\\' DESC, SUM(play_count) DESC LIMIT ?3",
        )?;
        let prefix = format!("{}%", pat.trim_start_matches('%').trim_end_matches('%'));
        for name in artist_stmt.query_map(params![pat, prefix, limit as i64], |r| r.get::<_, String>(0))?.flatten() {
            out.push(Suggestion { kind: "artist".into(), text: name.clone(), detail: "Artist".into(), id: name });
        }
        let mut album_stmt = self.conn.prepare(
            "SELECT album_id, MIN(album), MIN(album_artist) FROM tracks WHERE LOWER(album) LIKE ?1 ESCAPE '\\'
             GROUP BY album_id ORDER BY MIN(LOWER(album)) LIKE ?2 ESCAPE '\\' DESC, SUM(play_count) DESC LIMIT ?3",
        )?;
        for (id, title, artist) in album_stmt
            .query_map(params![pat, prefix, limit as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .flatten()
        {
            out.push(Suggestion { kind: "album".into(), text: title, detail: format!("Album · {artist}"), id });
        }
        let mut track_stmt = self.conn.prepare(
            "SELECT id, title, artist FROM tracks WHERE LOWER(title) LIKE ?1 ESCAPE '\\'
             ORDER BY LOWER(title) LIKE ?2 ESCAPE '\\' DESC, play_count DESC LIMIT ?3",
        )?;
        for (id, title, artist) in track_stmt
            .query_map(params![pat, prefix, limit as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .flatten()
        {
            out.push(Suggestion { kind: "track".into(), text: title, detail: format!("Song · {artist}"), id: id.to_string() });
        }
        Ok(out)
    }

    pub fn smart(&self, kind: SmartKind) -> Result<Vec<Track>> {
        let clause = match kind {
            SmartKind::Newest => "ORDER BY added_at DESC, album_id, COALESCE(disc_no, 1), COALESCE(track_no, 0) LIMIT 100",
            SmartKind::MostPlayed => "WHERE play_count > 0 ORDER BY play_count DESC, last_played DESC LIMIT 100",
            SmartKind::NeverPlayed => "WHERE play_count = 0 ORDER BY LOWER(album_artist), album_id, COALESCE(disc_no, 1), COALESCE(track_no, 0)",
            SmartKind::Favourites => "WHERE favourite = 1 ORDER BY LOWER(album_artist), album_id, COALESCE(disc_no, 1), COALESCE(track_no, 0)",
        };
        self.query_tracks(clause, [])
    }

    /// Video ids of every track downloaded from YouTube Music.
    pub fn youtube_ids(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT DISTINCT youtube_id FROM tracks WHERE youtube_id IS NOT NULL")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn set_favourite(&self, id: i64, on: bool) -> Result<()> {
        self.conn.execute("UPDATE tracks SET favourite = ?2 WHERE id = ?1", params![id, on as i64])?;
        Ok(())
    }

    pub fn record_play(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE tracks SET play_count = play_count + 1, last_played = ?2 WHERE id = ?1",
            params![id, now_secs()],
        )?;
        Ok(())
    }

    // ---- Podcasts --------------------------------------------------------

    /// Adds (or updates) a subscription and its episodes; returns its id.
    pub fn save_podcast(&self, feed_url: &str, info: &crate::podcasts::FeedInfo, eps: &[crate::podcasts::FeedEpisode]) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO podcasts (feed_url, title, author, image, description, added_at, refreshed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(feed_url) DO UPDATE SET title = excluded.title, author = excluded.author, image = excluded.image,
                 description = excluded.description, refreshed_at = excluded.refreshed_at",
            params![feed_url, info.title, info.author, info.image, info.description, now_secs()],
        )?;
        let id: i64 = self.conn.query_row("SELECT id FROM podcasts WHERE feed_url = ?1", [feed_url], |r| r.get(0))?;
        let mut stmt = self.conn.prepare(
            "INSERT INTO podcast_episodes (podcast_id, guid, title, published, duration_sec, audio_url, image, description)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(podcast_id, guid) DO UPDATE SET title = excluded.title, published = excluded.published,
                 duration_sec = excluded.duration_sec, audio_url = excluded.audio_url, image = excluded.image,
                 description = excluded.description",
        )?;
        for e in eps {
            stmt.execute(params![id, e.guid, e.title, e.published, e.duration_sec as i64, e.audio_url, e.image, e.description])?;
        }
        Ok(id)
    }

    pub fn radio_presets(&self) -> Result<Vec<crate::radio::Station>> {
        let mut stmt = self.conn.prepare("SELECT station FROM radio_presets ORDER BY position")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).filter_map(|j| serde_json::from_str(&j).ok()).collect())
    }

    /// Adds or removes a preset; new presets go at the end.
    pub fn set_radio_preset(&self, station: &crate::radio::Station, on: bool) -> Result<()> {
        if on {
            self.conn.execute(
                "INSERT INTO radio_presets (uuid, position, station) VALUES (?1, (SELECT COALESCE(MAX(position), 0) + 1 FROM radio_presets), ?2)
                 ON CONFLICT(uuid) DO UPDATE SET station = excluded.station",
                params![station.uuid, serde_json::to_string(station)?],
            )?;
        } else {
            self.conn.execute("DELETE FROM radio_presets WHERE uuid = ?1", [&station.uuid])?;
        }
        Ok(())
    }

    pub fn order_radio_presets(&self, uuids: &[String]) -> Result<()> {
        for (i, u) in uuids.iter().enumerate() {
            self.conn.execute("UPDATE radio_presets SET position = ?1 WHERE uuid = ?2", params![i as i64, u])?;
        }
        Ok(())
    }

    pub fn record_radio_play(&self, station: &crate::radio::Station) -> Result<()> {
        self.conn.execute(
            "INSERT INTO radio_plays (uuid, played_at, station) VALUES (?1, ?2, ?3)",
            params![station.uuid, now_secs(), serde_json::to_string(station)?],
        )?;
        // Keep the history short.
        self.conn.execute("DELETE FROM radio_plays WHERE rowid NOT IN (SELECT rowid FROM radio_plays ORDER BY played_at DESC LIMIT 500)", [])?;
        Ok(())
    }

    /// Recently played stations, newest first, each once.
    pub fn recent_radio(&self, limit: usize) -> Result<Vec<crate::radio::Station>> {
        let mut stmt = self.conn.prepare(
            "SELECT station FROM radio_plays p WHERE played_at = (SELECT MAX(played_at) FROM radio_plays q WHERE q.uuid = p.uuid)
             GROUP BY uuid ORDER BY played_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).filter_map(|j| serde_json::from_str(&j).ok()).collect())
    }

    pub fn podcasts(&self) -> Result<Vec<Podcast>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.feed_url, p.title, p.author, p.image, p.description,
                    COUNT(e.id), COALESCE(SUM(CASE WHEN e.played = 0 THEN 1 ELSE 0 END), 0), COALESCE(MAX(e.published), 0),
                    COALESCE(SUM(CASE WHEN e.download_path IS NOT NULL THEN 1 ELSE 0 END), 0), p.settings
             FROM podcasts p LEFT JOIN podcast_episodes e ON e.podcast_id = p.id
             GROUP BY p.id ORDER BY MAX(e.published) DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Podcast {
                id: r.get(0)?,
                feed_url: r.get(1)?,
                title: r.get(2)?,
                author: r.get(3)?,
                image: r.get(4)?,
                description: r.get(5)?,
                episode_count: r.get(6)?,
                unplayed: r.get(7)?,
                latest: r.get(8)?,
                downloaded: r.get(9)?,
                settings: serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or_default(),
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn delete_podcast(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM podcast_episodes WHERE podcast_id = ?1", [id])?;
        self.conn.execute("DELETE FROM podcasts WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn podcast_episodes(&self, podcast_id: i64, limit: usize, offset: usize) -> Result<Vec<PodcastEpisode>> {
        let sql = format!("SELECT {EPISODE_COLUMNS} FROM podcast_episodes e JOIN podcasts p ON p.id = e.podcast_id WHERE e.podcast_id = ?1 ORDER BY e.published DESC LIMIT ?2 OFFSET ?3");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![podcast_id, limit as i64, offset as i64], row_to_episode)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Newest episodes across all subscriptions, and ones in progress.
    pub fn latest_episodes(&self, limit: usize) -> Result<Vec<PodcastEpisode>> {
        let sql = format!("SELECT {EPISODE_COLUMNS} FROM podcast_episodes e JOIN podcasts p ON p.id = e.podcast_id ORDER BY (e.position_ms > 0 AND e.played = 0) DESC, e.published DESC LIMIT ?1");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([limit as i64], row_to_episode)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn podcast_episode(&self, id: i64) -> Result<Option<PodcastEpisode>> {
        let sql = format!("SELECT {EPISODE_COLUMNS} FROM podcast_episodes e JOIN podcasts p ON p.id = e.podcast_id WHERE e.id = ?1");
        Ok(self.conn.query_row(&sql, [id], row_to_episode).optional()?)
    }

    pub fn set_episode_position(&self, id: i64, position_ms: u64, played: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE podcast_episodes SET position_ms = ?2, played = MAX(played, ?3),
                 played_at = CASE WHEN ?3 = 1 AND played_at = 0 THEN ?4 ELSE played_at END WHERE id = ?1",
            params![id, position_ms as i64, played as i64, now_secs()],
        )?;
        Ok(())
    }

    pub fn mark_episode(&self, id: i64, played: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE podcast_episodes SET played = ?2, position_ms = 0, played_at = CASE WHEN ?2 = 1 THEN ?3 ELSE 0 END WHERE id = ?1",
            params![id, played as i64, now_secs()],
        )?;
        Ok(())
    }

    pub fn set_podcast_settings(&self, id: i64, settings: &crate::podcast_dl::ShowSettings) -> Result<()> {
        self.conn.execute("UPDATE podcasts SET settings = ?2 WHERE id = ?1", params![id, serde_json::to_string(settings)?])?;
        Ok(())
    }

    pub fn set_episode_download(&self, id: i64, path: Option<&str>, kind: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE podcast_episodes SET download_path = ?2, download_kind = ?3 WHERE id = ?1", params![id, path, kind])?;
        Ok(())
    }

    /// Every downloaded episode, newest first.
    pub fn downloaded_episodes(&self) -> Result<Vec<PodcastEpisode>> {
        let sql = format!("SELECT {EPISODE_COLUMNS} FROM podcast_episodes e JOIN podcasts p ON p.id = e.podcast_id WHERE e.download_path IS NOT NULL ORDER BY e.published DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], row_to_episode)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Feeds not refreshed for `older_than` seconds.
    pub fn stale_podcasts(&self, older_than: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT feed_url FROM podcasts WHERE refreshed_at < ?1")?;
        let rows = stmt.query_map([now_secs() - older_than], |r| r.get(0))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    // ---- Playlists -------------------------------------------------------

    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.name, COUNT(t.id), COALESCE(SUM(t.duration_ms), 0),
                    (SELECT t2.album_id FROM playlist_items i2 JOIN tracks t2 ON t2.id = i2.track_id
                      WHERE i2.playlist_id = p.id ORDER BY i2.position LIMIT 1)
             FROM playlists p
             LEFT JOIN playlist_items i ON i.playlist_id = p.id
             LEFT JOIN tracks t ON t.id = i.track_id
             GROUP BY p.id ORDER BY p.created_at, p.id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Playlist { id: r.get(0)?, name: r.get(1)?, track_count: r.get(2)?, duration_ms: r.get::<_, i64>(3)? as u64, cover_album_id: r.get(4)? })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn create_playlist(&self, name: &str, track_ids: &[i64]) -> Result<i64> {
        self.conn.execute("INSERT INTO playlists (name, created_at) VALUES (?1, ?2)", params![name, now_secs()])?;
        let id = self.conn.last_insert_rowid();
        self.write_playlist(id, track_ids)?;
        Ok(id)
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        self.conn.execute("UPDATE playlists SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn delete_playlist(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM playlist_items WHERE playlist_id = ?1", [id])?;
        self.conn.execute("DELETE FROM playlist_pending WHERE playlist_id = ?1", [id])?;
        self.conn.execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Track ids in order; ids whose files left the library are kept (they
    /// come back if the file does) but `playlist_tracks` skips them.
    fn playlist_ids(&self, id: i64) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare("SELECT track_id FROM playlist_items WHERE playlist_id = ?1 ORDER BY position")?;
        let rows = stmt.query_map([id], |r| r.get(0))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    fn write_playlist(&self, id: i64, ids: &[i64]) -> Result<()> {
        self.conn.execute("DELETE FROM playlist_items WHERE playlist_id = ?1", [id])?;
        let mut stmt = self.conn.prepare("INSERT INTO playlist_items (playlist_id, position, track_id) VALUES (?1, ?2, ?3)")?;
        for (pos, t) in ids.iter().enumerate() {
            stmt.execute(params![id, pos as i64, t])?;
        }
        Ok(())
    }

    pub fn playlist_tracks(&self, id: i64) -> Result<Vec<Track>> {
        let ids = self.playlist_ids(id)?;
        Ok(ids.into_iter().filter_map(|t| self.track(t).ok().flatten()).collect())
    }

    pub fn insert_playlist_item(&self, id: i64, position: i64, track_id: i64) -> Result<()> {
        self.conn.execute("INSERT INTO playlist_items (playlist_id, position, track_id) VALUES (?1, ?2, ?3)", params![id, position, track_id])?;
        Ok(())
    }

    /// Holds a playlist slot for a song that's still downloading.
    pub fn add_pending(&self, id: i64, position: i64, youtube_id: &str) -> Result<()> {
        self.conn.execute("INSERT INTO playlist_pending (playlist_id, position, youtube_id) VALUES (?1, ?2, ?3)", params![id, position, youtube_id])?;
        Ok(())
    }

    /// Puts a just-downloaded song into the playlist slots waiting for it.
    pub fn fill_pending(&self, track_id: i64, yt: &str) -> Result<usize> {
        let slots: Vec<(i64, i64)> = {
            let mut stmt = self.conn.prepare("SELECT playlist_id, position FROM playlist_pending WHERE youtube_id = ?1")?;
            let rows = stmt.query_map([yt], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.filter_map(|r| r.ok()).collect()
        };
        for (pl, pos) in &slots {
            self.insert_playlist_item(*pl, *pos, track_id)?;
        }
        self.conn.execute("DELETE FROM playlist_pending WHERE youtube_id = ?1", [yt])?;
        Ok(slots.len())
    }

    pub fn track_by_youtube_id(&self, youtube_id: &str) -> Result<Option<Track>> {
        Ok(self.query_tracks("WHERE youtube_id = ?1 LIMIT 1", [youtube_id])?.into_iter().next())
    }

    /// A summary of the listener's taste for the assistant: library size,
    /// most-played artists and songs, recent plays, favourites, playlists.
    pub fn listening_profile(&self, limit: usize) -> Result<serde_json::Value> {
        use serde_json::json;
        let count = |sql: &str| self.conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
        let top_artists: Vec<serde_json::Value> = {
            let mut stmt = self.conn.prepare(
                "SELECT MIN(album_artist), SUM(play_count), COUNT(*) FROM tracks
                 WHERE LOWER(album_artist) NOT IN ('various artists', 'unknown artist', 'va', '')
                 GROUP BY LOWER(album_artist) ORDER BY SUM(play_count) DESC, COUNT(*) DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map([limit as i64], |r| Ok(json!({ "artist": r.get::<_, String>(0)?, "plays": r.get::<_, i64>(1)?, "songsInLibrary": r.get::<_, i64>(2)? })))?;
            rows.filter_map(|r| r.ok()).collect()
        };
        let brief = |t: &Track| json!({ "id": t.id, "title": t.title, "artist": t.artist, "album": t.album, "year": t.year, "plays": t.play_count });
        let most_played: Vec<_> = self.query_tracks("WHERE play_count > 0 ORDER BY play_count DESC, last_played DESC LIMIT ?1", [limit as i64])?.iter().map(brief).collect();
        let recent: Vec<_> = self.recently_played_tracks(limit)?.iter().map(brief).collect();
        let favourites: Vec<_> = self.query_tracks("WHERE favourite = 1 ORDER BY last_played DESC LIMIT ?1", [limit as i64])?.iter().map(brief).collect();
        let playlists: Vec<_> = self.playlists()?.iter().map(|p| json!({ "id": p.id, "name": p.name, "tracks": p.track_count })).collect();
        Ok(json!({
            "library": {
                "songs": count("SELECT COUNT(*) FROM tracks"),
                "albums": count("SELECT COUNT(DISTINCT album_id) FROM tracks"),
                "artists": count("SELECT COUNT(DISTINCT LOWER(album_artist)) FROM tracks"),
            },
            "topArtists": top_artists,
            "mostPlayed": most_played,
            "recentlyPlayed": recent,
            "favourites": favourites,
            "playlists": playlists,
        }))
    }

    /// A library artist's songs (by artist or album artist, any case).
    pub fn tracks_by_artist(&self, name: &str) -> Result<Vec<Track>> {
        self.query_tracks("WHERE LOWER(artist) = LOWER(?1) OR LOWER(album_artist) = LOWER(?1) LIMIT 300", [name])
    }

    // ---- AI playlists ------------------------------------------------------

    pub fn ai_playlists(&self) -> Result<Vec<AiPlaylist>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.name, p.note, COUNT(i.position), p.created_at FROM ai_playlists p
             LEFT JOIN ai_playlist_items i ON i.playlist_id = p.id GROUP BY p.id ORDER BY p.created_at DESC, p.id DESC",
        )?;
        let rows = stmt.query_map([], |r| Ok(AiPlaylist { id: r.get(0)?, name: r.get(1)?, note: r.get(2)?, track_count: r.get(3)?, created_at: r.get(4)? }))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn create_ai_playlist(&self, name: &str, note: &str) -> Result<i64> {
        self.conn.execute("INSERT INTO ai_playlists (name, note, created_at) VALUES (?1, ?2, ?3)", params![name, note, now_secs()])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_ai_playlist(&self, id: i64, name: &str) -> Result<()> {
        self.conn.execute("UPDATE ai_playlists SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn delete_ai_playlist(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM ai_playlist_items WHERE playlist_id = ?1", [id])?;
        self.conn.execute("DELETE FROM ai_playlists WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn ai_playlist_items(&self, id: i64) -> Result<Vec<AiItem>> {
        let mut stmt = self.conn.prepare("SELECT track_id, yt FROM ai_playlist_items WHERE playlist_id = ?1 ORDER BY position")?;
        let rows = stmt.query_map([id], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<String>>(1)?)))?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|(t, yt)| match (t, yt) {
                (Some(t), _) => Some(AiItem::Library(t)),
                (None, Some(j)) => serde_json::from_str(&j).ok().map(AiItem::Youtube),
                _ => None,
            })
            .collect())
    }

    pub fn set_ai_playlist_items(&self, id: i64, items: &[AiItem]) -> Result<()> {
        self.conn.execute("DELETE FROM ai_playlist_items WHERE playlist_id = ?1", [id])?;
        self.append_ai_items(id, 0, items)
    }

    pub fn add_ai_playlist_items(&self, id: i64, items: &[AiItem]) -> Result<()> {
        let start: i64 = self
            .conn
            .query_row("SELECT MAX(position) FROM ai_playlist_items WHERE playlist_id = ?1", [id], |r| r.get::<_, Option<i64>>(0))?
            .map_or(0, |p| p + 1);
        self.append_ai_items(id, start, items)
    }

    fn append_ai_items(&self, id: i64, start: i64, items: &[AiItem]) -> Result<()> {
        let mut stmt = self.conn.prepare("INSERT INTO ai_playlist_items (playlist_id, position, track_id, yt) VALUES (?1, ?2, ?3, ?4)")?;
        for (i, it) in items.iter().enumerate() {
            let pos = start + i as i64;
            match it {
                AiItem::Library(t) => stmt.execute(params![id, pos, t, Option::<String>::None])?,
                AiItem::Youtube(y) => stmt.execute(params![id, pos, Option::<i64>::None, serde_json::to_string(y)?])?,
            };
        }
        Ok(())
    }

    // ---- Removing music ----------------------------------------------------

    /// Forgets tracks (after their files went to the trash): out of the
    /// library, playlists, AI playlists and pending slots.
    pub fn forget_tracks(&self, ids: &[i64]) -> Result<()> {
        for id in ids {
            self.conn.execute("DELETE FROM playlist_items WHERE track_id = ?1", [id])?;
            self.conn.execute("DELETE FROM ai_playlist_items WHERE track_id = ?1", [id])?;
            self.conn.execute("DELETE FROM tracks WHERE id = ?1", [id])?;
        }
        Ok(())
    }

    /// Every library path, for checks that a file still belongs to the library.
    pub fn track_paths(&self, ids: &[i64]) -> Result<Vec<(i64, String)>> {
        Ok(self.tracks(ids)?.into_iter().map(|t| (t.id, t.path)).collect())
    }

    // ---- Cleanup proposals -------------------------------------------------

    pub fn add_proposal(&self, body: &serde_json::Value) -> Result<i64> {
        self.conn.execute("INSERT INTO cleanup_proposals (created_at, body) VALUES (?1, ?2)", params![now_secs(), body.to_string()])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn proposals(&self, open_only: bool) -> Result<Vec<StoredProposal>> {
        let sql = if open_only {
            "SELECT id, created_at, status, body FROM cleanup_proposals WHERE status = 'open' ORDER BY id DESC"
        } else {
            "SELECT id, created_at, status, body FROM cleanup_proposals ORDER BY id DESC LIMIT 50"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| {
            let body: String = r.get(3)?;
            Ok(StoredProposal { id: r.get(0)?, created_at: r.get(1)?, status: r.get(2)?, body: serde_json::from_str(&body).unwrap_or_default() })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn proposal(&self, id: i64) -> Result<Option<StoredProposal>> {
        Ok(self.proposals(false)?.into_iter().find(|p| p.id == id))
    }

    pub fn set_proposal_status(&self, id: i64, status: &str) -> Result<()> {
        self.conn.execute("UPDATE cleanup_proposals SET status = ?2 WHERE id = ?1", params![id, status])?;
        Ok(())
    }

    /// Tracks whose tags look missing: unknown artist/album, or a title that's
    /// just the file name.
    pub fn untagged_tracks(&self, limit: usize) -> Result<Vec<Track>> {
        self.query_tracks(
            "WHERE LOWER(artist) IN ('', 'unknown artist') OR LOWER(album) IN ('', 'unknown album')
                OR LOWER(album_artist) IN ('', 'unknown artist')
                OR (path LIKE '%' || title || '.%')
             ORDER BY path LIMIT ?1",
            [limit as i64],
        )
    }

    /// Groups of tracks that look like the same song (same artist and title,
    /// lengths within 3 seconds).
    pub fn duplicate_groups(&self, limit: usize) -> Result<Vec<Vec<Track>>> {
        let all = self.query_tracks("ORDER BY LOWER(artist), LOWER(title), duration_ms", [])?;
        let norm = |s: &str| {
            let s = s.to_lowercase();
            let s = s.split(" (").next().unwrap_or(&s).split(" [").next().unwrap_or(&s).to_string();
            s.chars().filter(|c| c.is_alphanumeric()).collect::<String>()
        };
        let mut groups: Vec<Vec<Track>> = vec![];
        let mut cur: Vec<Track> = vec![];
        for t in all {
            let same = cur.last().is_some_and(|p: &Track| {
                norm(&p.artist) == norm(&t.artist) && norm(&p.title) == norm(&t.title) && !norm(&t.title).is_empty() && t.duration_ms.abs_diff(p.duration_ms) <= 3000
            });
            if !same {
                if cur.len() > 1 {
                    groups.push(std::mem::take(&mut cur));
                    if groups.len() >= limit {
                        return Ok(groups);
                    }
                }
                cur.clear();
            }
            cur.push(t);
        }
        if cur.len() > 1 {
            groups.push(cur);
        }
        groups.truncate(limit);
        Ok(groups)
    }

    pub fn add_to_playlist(&self, id: i64, track_ids: &[i64]) -> Result<()> {
        let mut ids = self.playlist_ids(id)?;
        ids.extend_from_slice(track_ids);
        self.write_playlist(id, &ids)
    }

    /// Replaces the playlist's contents (used for removing and reordering;
    /// the UI sends the full new order of visible tracks).
    pub fn set_playlist_tracks(&self, id: i64, track_ids: &[i64]) -> Result<()> {
        self.write_playlist(id, track_ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_ids_ignore_case_and_whitespace() {
        assert_eq!(album_id("Harbor & Ash", "Tidewater"), album_id(" harbor & ash", "TIDEWATER "));
        assert_ne!(album_id("A", "B"), album_id("A", "C"));
    }

    #[test]
    fn year_parsing() {
        assert_eq!(parse_year("2021-05-03"), Some(2021));
        assert_eq!(parse_year("1999"), Some(1999));
        assert_eq!(parse_year("99"), None);
    }

    /// Scans the sample library when it's present (RYTUNES_TEST_MUSIC or
    /// /home/claude/music), checks grouping and that rescans are incremental.
    #[test]
    fn scan_sample_library() {
        let root = std::env::var("RYTUNES_TEST_MUSIC").unwrap_or_else(|_| "/home/claude/music".into());
        let root = Path::new(&root);
        if !root.is_dir() {
            eprintln!("skipping: no sample library");
            return;
        }
        let mut lib = Library::open_in_memory().unwrap();
        let first = lib.scan(root, |_, _| {}).unwrap();
        assert!(first.added_or_updated > 0);
        let stats = lib.stats().unwrap();
        let albums = lib.albums().unwrap();
        assert_eq!(stats.albums as usize, albums.len());
        for a in &albums {
            let tracks = lib.album_tracks(&a.id).unwrap();
            assert_eq!(tracks.len() as u32, a.track_count);
            assert_eq!(tracks[0].id, a.cover_track_id, "cover track is the first track");
            let nos: Vec<_> = tracks.iter().filter_map(|t| t.track_no).collect();
            assert!(nos.windows(2).all(|w| w[0] <= w[1]), "tracks sorted: {nos:?}");
        }
        // Favourites, plays and playlists.
        let first_track = lib.all_tracks().unwrap()[0].clone();
        lib.set_favourite(first_track.id, true).unwrap();
        lib.record_play(first_track.id).unwrap();
        lib.record_play(first_track.id).unwrap();
        assert_eq!(lib.smart(SmartKind::Favourites).unwrap().len(), 1);
        let top = &lib.smart(SmartKind::MostPlayed).unwrap()[0];
        assert_eq!((top.id, top.play_count), (first_track.id, 2));
        assert_eq!(lib.smart(SmartKind::NeverPlayed).unwrap().len() as u32, stats.tracks - 1);
        let artists = lib.artists().unwrap();
        assert_eq!(artists.iter().map(|a| a.album_count).sum::<u32>(), stats.albums);
        for a in &artists {
            let (own, _) = lib.artist_albums(&a.name).unwrap();
            assert_eq!(own.len() as u32, a.album_count, "{} discography", a.name);
            assert_eq!(lib.artist_albums(&a.name.to_uppercase()).unwrap().0.len(), own.len(), "case-insensitive");
        }
        assert_eq!(lib.recently_played_albums(5).unwrap()[0].id, first_track.album_id);
        assert_eq!(lib.recently_played_tracks(5).unwrap()[0].id, first_track.id);
        let (albums, _, tracks) = lib.search(&first_track.title, 5).unwrap();
        assert!(tracks.iter().any(|t| t.id == first_track.id));
        assert!(albums.len() <= 5);
        let word = first_track.album.split_whitespace().next().unwrap().to_lowercase();
        let (albums, _, _) = lib.search(&word, 5).unwrap();
        assert!(albums.iter().any(|a| a.id == first_track.album_id), "album found by a word of its title");
        let sug = lib.suggest(&first_track.album_artist[..3], 4).unwrap();
        assert!(sug.iter().any(|s| s.kind == "artist" && s.text == first_track.album_artist));
        assert!(lib.suggest("%", 4).unwrap().is_empty(), "wildcards are literal");

        // Podcasts: subscribe, positions, played, refresh keeps progress.
        let info = crate::podcasts::FeedInfo { title: "Show".into(), ..Default::default() };
        let ep = |g: &str, t: i64| crate::podcasts::FeedEpisode { guid: g.into(), title: g.into(), published: t, audio_url: format!("https://x/{g}.mp3"), ..Default::default() };
        let pid = lib.save_podcast("https://x/feed", &info, &[ep("a", 1), ep("b", 2)]).unwrap();
        let eps = lib.podcast_episodes(pid, 10, 0).unwrap();
        assert_eq!(eps.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), vec!["b", "a"], "newest first");
        lib.set_episode_position(eps[1].id, 90_000, false).unwrap();
        assert_eq!(lib.latest_episodes(5).unwrap()[0].id, eps[1].id, "in-progress episodes come first");
        lib.save_podcast("https://x/feed", &info, &[ep("a", 1), ep("b", 2), ep("c", 3)]).unwrap();
        assert_eq!(lib.podcast_episode(eps[1].id).unwrap().unwrap().position_ms, 90_000, "refresh keeps the place");
        assert_eq!(lib.podcasts().unwrap()[0].episode_count, 3);
        lib.mark_episode(eps[1].id, true).unwrap();
        assert_eq!(lib.podcasts().unwrap()[0].unplayed, 2);
        lib.delete_podcast(pid).unwrap();
        assert!(lib.podcasts().unwrap().is_empty());
        let pl = lib.create_playlist("Road trip", &[first_track.id]).unwrap();
        let second_id = lib.all_tracks().unwrap()[1].id;
        lib.add_to_playlist(pl, &[second_id, first_track.id]).unwrap();
        let ids: Vec<i64> = lib.playlist_tracks(pl).unwrap().iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![first_track.id, second_id, first_track.id]);
        lib.set_playlist_tracks(pl, &[second_id]).unwrap();
        assert_eq!(lib.playlists().unwrap()[0].track_count, 1);
        lib.delete_playlist(pl).unwrap();
        assert!(lib.playlists().unwrap().is_empty());

        let second = lib.scan(root, |_, _| {}).unwrap();
        // Plays and favourites survive a rescan.
        assert!(lib.track(first_track.id).unwrap().unwrap().favourite);
        assert_eq!(second.added_or_updated, 0, "unchanged files are skipped");
        assert_eq!(second.removed, 0);
    }

    #[test]
    fn artist_credits() {
        assert!(credits("2Pac", "2pac"));
        assert!(credits("2Pac feat. Dr. Dre & Roger Troutman", "Dr. Dre"));
        assert!(credits("Daft Punk, Pharrell Williams", "pharrell williams"));
        assert!(credits("Harbor & Ash", "Harbor & Ash"));
        assert!(credits("Song (feat. Nile Rodgers)", "nile rodgers") == false);
        assert!(!credits("2Pac", "Pac"));
    }

    #[test]
    fn ai_playlists_hold_library_and_streaming_songs() {
        let lib = Library::open_in_memory().unwrap();
        lib.conn.execute("INSERT INTO tracks (path, title, artist, album, album_artist, album_id) VALUES ('/m/a.flac', 'A', 'X', 'Al', 'X', 'x|al')", []).unwrap();
        let tid = lib.conn.last_insert_rowid();
        let id = lib.create_ai_playlist("Spirals", "arpeggios").unwrap();
        let yt = crate::youtube::parser::YtTrack { video_id: "abc".into(), title: "Fantas".into(), ..Default::default() };
        lib.set_ai_playlist_items(id, &[AiItem::Youtube(yt), AiItem::Library(tid)]).unwrap();
        lib.add_ai_playlist_items(id, &[AiItem::Library(tid)]).unwrap();
        let items = lib.ai_playlist_items(id).unwrap();
        assert_eq!(items.len(), 3);
        assert!(matches!(&items[0], AiItem::Youtube(y) if y.title == "Fantas"));
        assert_eq!(lib.ai_playlists().unwrap()[0].track_count, 3);
        assert!(lib.playlists().unwrap().is_empty(), "kept apart from the user's playlists");
        lib.forget_tracks(&[tid]).unwrap();
        assert_eq!(lib.ai_playlist_items(id).unwrap().len(), 1, "a removed song leaves AI playlists too");
        assert!(lib.track(tid).unwrap().is_none());
    }

    #[test]
    fn youtube_ids() {
        assert_eq!(youtube_id_from("https://music.youtube.com/watch?v=a5uQMwRMHcs").as_deref(), Some("a5uQMwRMHcs"));
        assert_eq!(youtube_id_from("see https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(youtube_id_from("no link"), None);
    }

    #[test]
    fn lrc_parsing() {
        let (synced, lines) = parse_lrc("[ar:Someone]\n[00:12.50]First\n[00:05.00][01:00.00]Chorus\n\n[00:20]Last");
        assert!(synced);
        let t: Vec<_> = lines.iter().map(|l| (l.time_ms.unwrap(), l.text.as_str())).collect();
        assert_eq!(t, vec![(5000, "Chorus"), (12500, "First"), (20000, "Last"), (60000, "Chorus")]);
        let (synced, lines) = parse_lrc("Just words\nMore words");
        assert!(!synced);
        assert_eq!(lines.len(), 2);
    }
}
