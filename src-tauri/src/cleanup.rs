//! Library housekeeping: removing music (to the system trash), finding what
//! needs tidying, sourcing missing album art, and applying the tag fixes and
//! removals Claude proposes once the user approves them.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::library::{Library, Track};
use crate::AppState;

const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp"];
const SIDE_FILES: &[&str] = &["lrc", "txt", "nfo", "cue", "log", "m3u", "m3u8", "sfv", "md5"];

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveReport {
    pub removed: usize,
    pub failed: Vec<String>,
}

fn is_audio(p: &Path) -> bool {
    p.extension().is_some_and(|e| crate::library::AUDIO_EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

fn ext_in(p: &Path, list: &[&str]) -> bool {
    p.extension().is_some_and(|e| list.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Moves tracks' files to the trash / Recycle Bin and forgets them. A folder
/// left with no music goes too when all that's left is cover art, lyrics and
/// similar leftovers; empty parent folders inside the music folder are removed.
pub fn remove_tracks(app: &AppHandle, ids: &[i64]) -> RemoveReport {
    let state = app.state::<AppState>();
    let (paths, root) = {
        let lib = state.library.lock();
        (lib.track_paths(ids).unwrap_or_default(), lib.setting(crate::FOLDER_KEY).map(PathBuf::from))
    };
    let mut report = RemoveReport::default();
    let mut gone = vec![];
    let mut dirs = std::collections::BTreeSet::new();
    for (id, path) in &paths {
        let p = Path::new(path);
        if !p.exists() {
            gone.push(*id);
            continue;
        }
        match trash::delete(p) {
            Ok(()) => {
                gone.push(*id);
                // Lyrics saved next to the song.
                let lrc = p.with_extension("lrc");
                if lrc.is_file() {
                    let _ = trash::delete(&lrc);
                }
                if let Some(d) = p.parent() {
                    dirs.insert(d.to_path_buf());
                }
            }
            Err(e) => report.failed.push(format!("{}: {e}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
        }
    }
    if let Err(e) = state.library.lock().forget_tracks(&gone) {
        report.failed.push(e.to_string());
    }
    report.removed = gone.len();
    for d in dirs.iter().rev() {
        tidy_folder(d, root.as_deref());
    }
    let _ = app.emit("library-changed", ());
    report
}

/// Removes a folder that no longer holds music, if only leftovers remain,
/// then any empty parents up to (not including) the music folder.
fn tidy_folder(dir: &Path, root: Option<&Path>) {
    let Some(root) = root else { return };
    if !dir.starts_with(root) || dir == root {
        return;
    }
    let entries: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    if entries.iter().any(|p| p.is_dir() || is_audio(p)) {
        return;
    }
    if entries.iter().all(|p| ext_in(p, IMAGE_EXTS) || ext_in(p, SIDE_FILES) || p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))) {
        if entries.is_empty() {
            let _ = std::fs::remove_dir(dir);
        } else if trash::delete(dir).is_err() {
            return;
        }
        let mut up = dir.parent();
        while let Some(p) = up {
            if p == root || !p.starts_with(root) || std::fs::remove_dir(p).is_err() {
                break;
            }
            up = p.parent();
        }
    }
}

// ---- What needs tidying ----------------------------------------------------

fn brief(t: &Track) -> Value {
    json!({
        "libraryId": t.id, "title": t.title, "artist": t.artist, "albumArtist": t.album_artist, "album": t.album,
        "year": t.year, "trackNo": t.track_no, "durationSec": t.duration_ms / 1000, "format": t.format,
        "bitrateKbps": t.bitrate, "file": Path::new(&t.path).file_name().map(|n| n.to_string_lossy().into_owned()),
        "fromYoutube": t.youtube_id.is_some(), "plays": t.play_count,
    })
}

/// Albums without any cover (embedded or in the folder), tracks with missing
/// tags, likely duplicates and albums split by inconsistent artist names.
pub fn library_issues(lib: &Library, limit: usize) -> anyhow::Result<Value> {
    let albums = lib.albums()?;
    let mut missing_art = vec![];
    for a in &albums {
        if missing_art.len() >= limit {
            break;
        }
        let Some(t) = lib.track(a.cover_track_id)? else { continue };
        if crate::covers::find_cover_bytes(Path::new(&t.path)).is_none() {
            missing_art.push(json!({ "albumId": a.id, "album": a.title, "artist": a.artist, "year": a.year, "tracks": a.track_count }));
        }
    }
    // Same album title under artist names that differ only in case, spacing or "The".
    let key = |s: &str| {
        let s = s.to_lowercase();
        let s = s.strip_prefix("the ").unwrap_or(&s).to_string();
        s.chars().filter(|c| c.is_alphanumeric()).collect::<String>()
    };
    let mut split = std::collections::BTreeMap::<(String, String), Vec<Value>>::new();
    for a in &albums {
        split.entry((key(&a.artist), key(&a.title))).or_default().push(json!({ "albumId": a.id, "album": a.title, "artist": a.artist, "tracks": a.track_count }));
    }
    let split: Vec<Value> = split.into_values().filter(|v| v.len() > 1).take(limit).map(Value::Array).collect();
    let untagged: Vec<Value> = lib.untagged_tracks(limit)?.iter().map(brief).collect();
    let dupes: Vec<Value> = lib.duplicate_groups(limit)?.iter().map(|g| Value::Array(g.iter().map(brief).collect())).collect();
    Ok(json!({
        "albumsMissingArt": missing_art,
        "tracksWithMissingTags": untagged,
        "likelyDuplicates": dupes,
        "splitAlbums": split,
        "note": "Lists are capped at the limit. Use find_album_art + set_album_art for covers; propose_cleanup for tag fixes and removals (the user approves them in ryTunes).",
    }))
}

// ---- Album art -------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtCandidate {
    pub source: String,
    pub url: String,
    pub title: String,
    pub artist: String,
    pub year: Option<String>,
}

/// Cover candidates from the iTunes catalogue and MusicBrainz' Cover Art
/// Archive, best guesses first.
pub async fn find_art(artist: &str, album: &str) -> Vec<ArtCandidate> {
    let http = crate::podcasts::http();
    let mut out = vec![];
    let term = format!("{artist} {album}");
    // Debug builds: RYTUNES_ART_TEST points both lookups at a local stand-in.
    let test = if cfg!(debug_assertions) { std::env::var("RYTUNES_ART_TEST").ok() } else { None };
    let itunes_base = test.clone().unwrap_or_else(|| "https://itunes.apple.com".into());
    let mb_base = test.unwrap_or_else(|| "https://musicbrainz.org".into());
    let itunes = format!("{itunes_base}/search?media=music&entity=album&limit=6&term={}", urlencoding::encode(&term));
    if let Ok(r) = http.get(&itunes).send().await {
        if let Ok(v) = r.json::<Value>().await {
            for x in v["results"].as_array().into_iter().flatten() {
                let Some(art) = x["artworkUrl100"].as_str() else { continue };
                out.push(ArtCandidate {
                    source: "Apple Music".into(),
                    url: art.replace("100x100bb", "1200x1200bb"),
                    title: x["collectionName"].as_str().unwrap_or_default().into(),
                    artist: x["artistName"].as_str().unwrap_or_default().into(),
                    year: x["releaseDate"].as_str().map(|d| d.chars().take(4).collect()),
                });
            }
        }
    }
    let q = format!("release:\"{}\" AND artist:\"{}\"", album.replace('"', ""), artist.replace('"', ""));
    let mb = format!("{mb_base}/ws/2/release-group/?fmt=json&limit=5&query={}", urlencoding::encode(&q));
    if let Ok(r) = http.get(&mb).send().await {
        if let Ok(v) = r.json::<Value>().await {
            for g in v["release-groups"].as_array().into_iter().flatten() {
                let Some(id) = g["id"].as_str() else { continue };
                if g["score"].as_i64().unwrap_or(0) < 80 {
                    continue;
                }
                out.push(ArtCandidate {
                    source: "Cover Art Archive".into(),
                    url: format!("https://coverartarchive.org/release-group/{id}/front-1200"),
                    title: g["title"].as_str().unwrap_or_default().into(),
                    artist: g["artist-credit"][0]["name"].as_str().unwrap_or_default().into(),
                    year: g["first-release-date"].as_str().filter(|d| !d.is_empty()).map(|d| d.chars().take(4).collect()),
                });
            }
        }
    }
    out
}

/// Covers ryTunes saved this session, so the user can undo them.
static SAVED: Mutex<Vec<(String, PathBuf)>> = Mutex::new(Vec::new());

/// Downloads an image and saves it as `cover.jpg` in the album's folder.
/// Albums that already have a cover are left alone.
pub async fn set_art(app: &AppHandle, album_id: &str, url: &str) -> Result<Value, String> {
    // Debug builds also take a local test server.
    let local_test = cfg!(debug_assertions) && url.starts_with("http://127.0.0.1:");
    if !url.starts_with("https://") && !local_test {
        return Err("The image address must start with https://".into());
    }
    let state = app.state::<AppState>();
    let (dir, album) = {
        let lib = state.library.lock();
        let a = lib.album(album_id).map_err(|e| e.to_string())?.ok_or("No album with that id.")?;
        let t = lib.track(a.cover_track_id).map_err(|e| e.to_string())?.ok_or("The album's songs weren't found.")?;
        if crate::covers::find_cover_bytes(Path::new(&t.path)).is_some() {
            return Err(format!("“{}” already has a cover; ryTunes only fills in missing ones.", a.title));
        }
        (Path::new(&t.path).parent().ok_or("No folder")?.to_path_buf(), a)
    };
    let resp = crate::podcasts::http().get(url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("The image couldn't be downloaded ({}).", resp.status()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() > 20 << 20 {
        return Err("That image is too large.".into());
    }
    let img = image::load_from_memory(&bytes).map_err(|_| "That address isn't an image ryTunes can read.")?;
    let (w, h) = (img.width(), img.height());
    let img = if w > 1400 || h > 1400 { img.resize(1400, 1400, image::imageops::FilterType::Lanczos3) } else { img };
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(img.to_rgb8())
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Jpeg)
        .map_err(|e| e.to_string())?;
    let target = dir.join("cover.jpg");
    if target.exists() {
        return Err("There's already a cover.jpg in that folder.".into());
    }
    std::fs::write(&target, &out).map_err(|e| format!("Couldn't save the cover: {e}"))?;
    state.covers.forget(album_id);
    SAVED.lock().push((album_id.to_string(), target.clone()));
    let _ = app.emit("cover-changed", album_id);
    let _ = app.emit("library-changed", ());
    Ok(json!({ "albumId": album_id, "album": album.title, "artist": album.artist, "saved": target.to_string_lossy(), "size": format!("{w}×{h}") }))
}

/// Removes a cover ryTunes saved this session.
pub fn undo_art(app: &AppHandle, album_id: &str) -> Result<(), String> {
    let path = {
        let mut saved = SAVED.lock();
        let i = saved.iter().rposition(|(a, _)| a == album_id).ok_or("Only covers saved this session can be undone.")?;
        saved.remove(i).1
    };
    std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    let state = app.state::<AppState>();
    state.covers.forget(album_id);
    let _ = app.emit("cover-changed", album_id);
    let _ = app.emit("library-changed", ());
    Ok(())
}

// ---- Proposals -------------------------------------------------------------

/// Tag values to write; only the fields given change.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TagSet {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_no: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc_no: Option<u32>,
}

impl TagSet {
    fn is_empty(&self) -> bool {
        self.title.is_none() && self.artist.is_none() && self.album_artist.is_none() && self.album.is_none() && self.year.is_none() && self.track_no.is_none() && self.disc_no.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Change {
    /// Write tags to these tracks.
    #[serde(rename = "retag", rename_all = "camelCase")]
    Retag { track_ids: Vec<i64>, set: TagSet, #[serde(default)] reason: String },
    /// Move these tracks to the trash.
    #[serde(rename = "remove", rename_all = "camelCase")]
    Remove { track_ids: Vec<i64>, #[serde(default)] reason: String },
}

/// Checks a proposal from Claude and stores it for the user to review, with
/// enough about each track that the review needs no further lookups.
pub fn propose(app: &AppHandle, title: &str, changes: Vec<Change>) -> Result<Value, String> {
    if changes.is_empty() {
        return Err("No changes given.".into());
    }
    let state = app.state::<AppState>();
    let lib = state.library.lock();
    let mut out = vec![];
    for c in &changes {
        let ids = match c {
            Change::Retag { track_ids, set, .. } => {
                if set.is_empty() {
                    return Err("A retag change needs at least one field in set.".into());
                }
                track_ids
            }
            Change::Remove { track_ids, .. } => track_ids,
        };
        if ids.is_empty() {
            return Err("Every change needs trackIds.".into());
        }
        let tracks = lib.tracks(ids).map_err(|e| e.to_string())?;
        if tracks.len() != ids.len() {
            return Err("Some trackIds aren't in the library.".into());
        }
        let mut v = serde_json::to_value(c).map_err(|e| e.to_string())?;
        v["tracks"] = Value::Array(tracks.iter().map(brief).collect());
        out.push(v);
    }
    let body = json!({ "title": title, "changes": out });
    let id = lib.add_proposal(&body).map_err(|e| e.to_string())?;
    drop(lib);
    let _ = app.emit("cleanup-proposals", ());
    Ok(json!({ "proposalId": id, "changes": changes.len(), "status": "Waiting for the user to review and apply it in ryTunes (Assistant page). Nothing has changed yet." }))
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyReport {
    pub retagged: usize,
    pub removed: usize,
    pub failed: Vec<String>,
}

pub(crate) fn write_tags(path: &Path, set: &TagSet) -> anyhow::Result<()> {
    use lofty::config::WriteOptions;
    use lofty::prelude::*;
    use lofty::tag::{ItemKey, Tag};
    let mut tagged = lofty::read_from_path(path)?;
    if tagged.primary_tag().is_none() {
        let kind = tagged.primary_tag_type();
        tagged.insert_tag(Tag::new(kind));
    }
    let tag = tagged.primary_tag_mut().expect("tag inserted");
    if let Some(v) = &set.title {
        tag.set_title(v.clone());
    }
    if let Some(v) = &set.artist {
        tag.set_artist(v.clone());
    }
    if let Some(v) = &set.album {
        tag.set_album(v.clone());
    }
    if let Some(v) = &set.album_artist {
        tag.insert_text(ItemKey::AlbumArtist, v.clone());
    }
    if let Some(v) = set.year {
        tag.set_year(v);
    }
    if let Some(v) = set.track_no {
        tag.set_track(v);
    }
    if let Some(v) = set.disc_no {
        tag.set_disk(v);
    }
    tag.save_to_path(path, WriteOptions::default())?;
    Ok(())
}

/// Writes tags to library songs and re-reads them. Returns (written, failures).
pub fn retag(app: &AppHandle, ids: &[i64], set: &TagSet) -> (usize, Vec<String>) {
    let state = app.state::<AppState>();
    let paths = state.library.lock().track_paths(ids).unwrap_or_default();
    let (mut n, mut failed) = (0, vec![]);
    for (_, path) in paths {
        let p = Path::new(&path);
        match write_tags(p, set) {
            Ok(()) => {
                let _ = state.library.lock().import_file(p);
                n += 1;
            }
            Err(e) => failed.push(format!("{}: {e}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
        }
    }
    let _ = app.emit("library-changed", ());
    (n, failed)
}

/// Applies the chosen changes (by index) of a stored proposal.
pub fn apply(app: &AppHandle, id: i64, accepted: &[usize]) -> Result<ApplyReport, String> {
    let state = app.state::<AppState>();
    let p = state.library.lock().proposal(id).map_err(|e| e.to_string())?.ok_or("That proposal wasn't found.")?;
    if p.status != "open" {
        return Err("That proposal was already handled.".into());
    }
    let changes: Vec<Change> = p.body["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| serde_json::from_value(v.clone()).map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    let mut report = ApplyReport::default();
    let mut remove = vec![];
    for (i, c) in changes.iter().enumerate() {
        if !accepted.contains(&i) {
            continue;
        }
        match c {
            Change::Retag { track_ids, set, .. } => {
                let paths = state.library.lock().track_paths(track_ids).unwrap_or_default();
                for (_, path) in paths {
                    let p = Path::new(&path);
                    match write_tags(p, set) {
                        Ok(()) => {
                            let _ = state.library.lock().import_file(p);
                            report.retagged += 1;
                        }
                        Err(e) => report.failed.push(format!("{}: {e}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
                    }
                }
            }
            Change::Remove { track_ids, .. } => remove.extend_from_slice(track_ids),
        }
    }
    if !remove.is_empty() {
        let r = remove_tracks(app, &remove);
        report.removed = r.removed;
        report.failed.extend(r.failed);
    }
    let _ = state.library.lock().set_proposal_status(id, "applied");
    let _ = app.emit("library-changed", ());
    let _ = app.emit("cleanup-proposals", ());
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_parse_from_claude_json() {
        let v = json!([
            { "kind": "retag", "trackIds": [1, 2], "set": { "albumArtist": "Caterina Barbieri", "year": 2019 }, "reason": "split album" },
            { "kind": "remove", "trackIds": [3], "reason": "lower-quality duplicate" }
        ]);
        let c: Vec<Change> = serde_json::from_value(v).unwrap();
        match &c[0] {
            Change::Retag { track_ids, set, .. } => {
                assert_eq!(track_ids, &[1, 2]);
                assert_eq!(set.album_artist.as_deref(), Some("Caterina Barbieri"));
                assert_eq!(set.year, Some(2019));
                assert!(set.artist.is_none());
            }
            _ => panic!(),
        }
        assert!(matches!(&c[1], Change::Remove { track_ids, .. } if track_ids == &[3]));
    }

    #[test]
    fn tidy_folder_only_removes_leftovers_inside_root() {
        let root = std::env::temp_dir().join(format!("rytunes-tidy-{}", std::process::id()));
        let album = root.join("Artist").join("Album");
        std::fs::create_dir_all(&album).unwrap();
        std::fs::write(album.join("song.flac"), b"x").unwrap();
        tidy_folder(&album, Some(&root));
        assert!(album.exists(), "a folder with music stays");
        std::fs::remove_file(album.join("song.flac")).unwrap();
        tidy_folder(&album, Some(&root));
        assert!(!album.exists() && !root.join("Artist").exists(), "an empty album folder and its empty artist folder go");
        assert!(root.exists(), "the music folder itself stays");
        let _ = std::fs::remove_dir_all(&root);
    }
}
