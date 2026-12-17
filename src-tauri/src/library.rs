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

const LOSSLESS_FORMATS: &[&str] = &["FLAC", "WAV", "AIFF", "ALAC", "APE", "WV"];

#[derive(Debug, Clone, Serialize, PartialEq)]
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
    })
}

const TRACK_COLUMNS: &str = "id, path, title, artist, album, album_artist, year, track_no, disc_no, \
     duration_ms, format, sample_rate, bitrate, added_at, album_id";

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
                                 duration_ms, format, sample_rate, bitrate, mtime, added_at, album_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(path) DO UPDATE SET
                 title = excluded.title, artist = excluded.artist, album = excluded.album,
                 album_artist = excluded.album_artist, year = excluded.year, track_no = excluded.track_no,
                 disc_no = excluded.disc_no, duration_ms = excluded.duration_ms, format = excluded.format,
                 sample_rate = excluded.sample_rate, bitrate = excluded.bitrate, mtime = excluded.mtime,
                 album_id = excluded.album_id",
            params![
                t.path, t.title, t.artist, t.album, t.album_artist, t.year, t.track_no, t.disc_no,
                t.duration_ms as i64, t.format, t.sample_rate, t.bitrate, mtime, t.added_at, t.album_id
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
                    Ok(t) => {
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
                       ORDER BY COALESCE(t2.disc_no, 1), COALESCE(t2.track_no, 0), t2.path LIMIT 1)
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
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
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
        let second = lib.scan(root, |_, _| {}).unwrap();
        assert_eq!(second.added_or_updated, 0, "unchanged files are skipped");
        assert_eq!(second.removed, 0);
    }
}
