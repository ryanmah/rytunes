//! Copying music to players and USB drives (the Innioasis Y2 in USB storage
//! mode, SD cards…): all music, or chosen playlists. Only changed files are
//! copied, playlists are written as .m3u8, and ryTunes keeps a manifest on the
//! device so "remove what's no longer selected" only ever touches files it
//! put there itself.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};

use crate::library::{Library, Track};

pub const MANIFEST: &str = ".rytunes-sync.json";
const SIDECAR_IMAGES: &[&str] = &["cover.jpg", "cover.png", "folder.jpg", "folder.png", "front.jpg", "front.png", "album.jpg"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceConfig {
    /// The device's own id, kept in a small file on it (`.rytunes-device`),
    /// so two players that mount at the same place (both F:) keep their own
    /// settings. Empty for settings saved before ids, or a read-only device.
    pub id: String,
    /// Where the device is mounted (or any folder the person picked).
    pub root: String,
    pub name: String,
    /// Folder on the device for music, relative to `root` ("" = the root).
    pub music_dir: String,
    /// "all" or "playlists".
    pub mode: String,
    pub playlists: Vec<i64>,
    pub delete_removed: bool,
    pub write_playlists: bool,
    /// Copy downloaded, unplayed podcast episodes to Podcasts/<show>/ (played
    /// ones come off again on the next sync, like an iPod).
    pub podcasts: bool,
    /// On an iPod: sync into its own music database (as iTunes did), not as
    /// plain files (which only Rockbox plays).
    pub ipod_database: bool,
    pub last_sync: i64,
}

impl Default for DeviceConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            root: String::new(),
            name: String::new(),
            music_dir: "Music".into(),
            mode: "all".into(),
            playlists: vec![],
            delete_removed: true,
            write_playlists: true,
            podcasts: true,
            ipod_database: true,
            last_sync: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub available: u64,
    pub removable: bool,
    /// The id ryTunes left on it, if it has synced before.
    pub device_id: Option<String>,
}

pub const ID_FILE: &str = ".rytunes-device";

/// The id ryTunes left on a device or folder.
pub fn device_id(root: &Path) -> Option<String> {
    let id = std::fs::read_to_string(root.join(ID_FILE)).ok()?;
    let id = id.trim();
    (id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit())).then(|| id.to_lowercase())
}

/// Gives a device an id (once); None if it can't be written to.
pub fn ensure_device_id(root: &Path) -> Option<String> {
    if let Some(id) = device_id(root) {
        return Some(id);
    }
    if !root.is_dir() {
        return None;
    }
    let id: String = (0..16).map(|_| format!("{:02x}", rand::random::<u8>())).collect();
    let path = root.join(ID_FILE);
    std::fs::write(&path, format!("{id}\n")).ok()?;
    #[cfg(windows)]
    {
        // Hidden, like the device's other system files.
        let _ = std::process::Command::new("attrib").arg("+h").arg(&path).status();
    }
    Some(id)
}

/// Mounted drives, removable ones first (internal system disks are left out).
pub fn drives() -> Vec<Drive> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut out: Vec<Drive> = disks
        .iter()
        .filter(|d| {
            let m = d.mount_point().to_string_lossy().to_string();
            d.is_removable() || m.starts_with("/media/") || m.starts_with("/run/media/") || m.starts_with("/Volumes/")
        })
        .map(|d| Drive {
            name: {
                let n = d.name().to_string_lossy().to_string();
                if n.is_empty() || n.starts_with("/dev/") {
                    d.mount_point().file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| d.mount_point().to_string_lossy().to_string())
                } else {
                    n
                }
            },
            mount: d.mount_point().to_string_lossy().to_string(),
            total: d.total_space(),
            available: d.available_space(),
            removable: d.is_removable(),
            device_id: device_id(d.mount_point()),
        })
        .collect();
    out.sort_by_key(|d| (!d.removable, d.mount.clone()));
    out.dedup_by(|a, b| a.mount == b.mount);
    out
}

pub fn free_space(path: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

#[derive(Debug, Clone)]
pub struct Item {
    pub src: PathBuf,
    /// Relative to the device music folder, with '/' separators.
    pub rel: String,
    pub size: u64,
    pub copy: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub tracks: u32,
    pub bytes_total: u64,
    pub to_copy: u32,
    pub bytes_to_copy: u64,
    pub to_remove: u32,
    pub bytes_to_remove: u64,
    pub free: Option<u64>,
    pub playlists: u32,
    pub episodes: u32,
    #[serde(skip)]
    pub items: Vec<Item>,
    #[serde(skip)]
    pub remove: Vec<String>,
    #[serde(skip)]
    pub playlist_files: Vec<(String, Vec<String>)>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub copied: u32,
    pub skipped: u32,
    pub removed: u32,
    pub playlists: u32,
    pub failed: Vec<String>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: u32,
    pub total: u32,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: String,
}

fn sanitize(s: &str) -> String {
    crate::youtube::ytdlp::sanitize(s)
}

/// Where a track goes on the device: its path under the library folder,
/// else Artist/Album/file.
pub fn device_rel(track: &Track, library_root: &Path) -> String {
    let src = Path::new(&track.path);
    if let Ok(rel) = src.strip_prefix(library_root) {
        let parts: Vec<String> = rel.components().map(|c| sanitize(&c.as_os_str().to_string_lossy())).collect();
        if !parts.is_empty() {
            return parts.join("/");
        }
    }
    let file = src.file_name().map(|f| sanitize(&f.to_string_lossy())).unwrap_or_else(|| "track".into());
    format!("{}/{}/{}", sanitize(&track.album_artist), sanitize(&track.album), file)
}

/// Where an episode goes on the device: Podcasts/<show>/<date> - <title>.<ext>.
pub fn episode_rel(e: &crate::library::PodcastEpisode, file: &str) -> String {
    let ext = Path::new(file).extension().map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| "mp3".into());
    let date = chrono::DateTime::from_timestamp(e.published, 0).map(|d| d.format("%Y-%m-%d ").to_string()).unwrap_or_default();
    let mut title = sanitize(&e.title);
    title.truncate(title.char_indices().nth(100).map(|(i, _)| i).unwrap_or(title.len()));
    format!("Podcasts/{}/{date}- {title}.{ext}", sanitize(&e.podcast_title)).replace(" - .", ".")
}

fn music_root(cfg: &DeviceConfig) -> PathBuf {
    let root = PathBuf::from(&cfg.root);
    if cfg.music_dir.trim().is_empty() {
        root
    } else {
        root.join(cfg.music_dir.trim())
    }
}

fn read_manifest(dir: &Path) -> BTreeSet<String> {
    std::fs::read(dir.join(MANIFEST)).ok().and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok()).map(|v| v.into_iter().collect()).unwrap_or_default()
}

/// Works out what a sync would do, without touching the device.
pub fn plan(lib: &Library, cfg: &DeviceConfig, library_root: &Path) -> Result<Plan> {
    if cfg.root.is_empty() || !Path::new(&cfg.root).is_dir() {
        return Err(anyhow!("The device isn't connected (can't find {}).", cfg.root));
    }
    let dest = music_root(cfg);
    // Which tracks, and which playlists to write.
    let all_playlists = lib.playlists()?;
    let mut playlist_ids: Vec<i64> = if cfg.mode == "playlists" { cfg.playlists.clone() } else { all_playlists.iter().map(|p| p.id).collect() };
    playlist_ids.retain(|id| all_playlists.iter().any(|p| p.id == *id));
    let tracks: Vec<Track> = if cfg.mode == "playlists" {
        let mut seen = HashSet::new();
        playlist_ids.iter().flat_map(|id| lib.playlist_tracks(*id).unwrap_or_default()).filter(|t| seen.insert(t.id)).collect()
    } else {
        lib.all_tracks()?
    };

    let mut p = Plan { free: free_space(&dest).or_else(|| free_space(Path::new(&cfg.root))), ..Default::default() };
    let mut rels: HashMap<i64, String> = HashMap::new();
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    let mut add = |src: PathBuf, rel: String, p: &mut Plan| {
        if !wanted.insert(rel.clone()) {
            return;
        }
        let size = std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
        let existing = std::fs::metadata(dest.join(&rel)).map(|m| m.len()).ok();
        let copy = existing != Some(size);
        p.bytes_total += size;
        if copy {
            p.to_copy += 1;
            p.bytes_to_copy += size;
        }
        p.items.push(Item { src, rel, size, copy });
    };
    for t in &tracks {
        let src = PathBuf::from(&t.path);
        if !src.is_file() {
            continue;
        }
        let rel = device_rel(t, library_root);
        rels.insert(t.id, rel.clone());
        p.tracks += 1;
        add(src.clone(), rel.clone(), &mut p);
        // Cover art and lyrics travel with the music.
        let rel_dir = rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
        if let Some(dir) = src.parent() {
            for img in SIDECAR_IMAGES {
                let f = dir.join(img);
                if f.is_file() {
                    add(f, if rel_dir.is_empty() { img.to_string() } else { format!("{rel_dir}/{img}") }, &mut p);
                }
            }
        }
        let lrc = src.with_extension("lrc");
        if lrc.is_file() {
            let rel_lrc = match rel.rsplit_once('.') {
                Some((stem, _)) => format!("{stem}.lrc"),
                None => format!("{rel}.lrc"),
            };
            add(lrc, rel_lrc, &mut p);
        }
    }
    if cfg.podcasts {
        let shows = lib.podcasts().unwrap_or_default();
        for e in lib.downloaded_episodes().unwrap_or_default() {
            let Some(path) = e.download_path.as_deref() else { continue };
            let src = PathBuf::from(path);
            let show_sync = shows.iter().find(|s| s.id == e.podcast_id).map(|s| s.settings.sync.unwrap_or(true)).unwrap_or(true);
            if e.played || !show_sync || !src.is_file() {
                continue;
            }
            p.episodes += 1;
            add(src, episode_rel(&e, path), &mut p);
        }
    }
    if cfg.write_playlists {
        for id in &playlist_ids {
            let Some(pl) = all_playlists.iter().find(|x| x.id == *id) else { continue };
            let entries: Vec<String> = lib.playlist_tracks(*id)?.iter().filter_map(|t| rels.get(&t.id).cloned()).collect();
            p.playlist_files.push((format!("{}.m3u8", sanitize(&pl.name)), entries));
        }
        p.playlists = p.playlist_files.len() as u32;
    }
    if cfg.delete_removed {
        let playlist_names: HashSet<&String> = p.playlist_files.iter().map(|(n, _)| n).collect();
        for rel in read_manifest(&dest) {
            if !wanted.contains(&rel) && !playlist_names.contains(&rel) {
                p.bytes_to_remove += std::fs::metadata(dest.join(&rel)).map(|m| m.len()).unwrap_or(0);
                p.to_remove += 1;
                p.remove.push(rel);
            }
        }
    }
    Ok(p)
}

/// Carries out a plan. `progress` is called after each file; `cancel` stops
/// between files (the manifest still records what's on the device).
pub fn run(cfg: &DeviceConfig, plan: &Plan, cancel: &AtomicBool, mut progress: impl FnMut(Progress)) -> Result<Report> {
    let dest = music_root(cfg);
    std::fs::create_dir_all(&dest)?;
    if let Some(free) = plan.free {
        let need = plan.bytes_to_copy.saturating_sub(plan.bytes_to_remove);
        if need > free {
            return Err(anyhow!(
                "Not enough space on the device: this sync needs {} more and it has {} free. Choose fewer playlists or make room.",
                human(need),
                human(free)
            ));
        }
    }
    let mut report = Report::default();
    let mut manifest = read_manifest(&dest);

    // Removals first, to make room.
    for rel in &plan.remove {
        let f = dest.join(rel);
        if std::fs::remove_file(&f).is_ok() || !f.exists() {
            report.removed += 1;
            manifest.remove(rel);
            // Tidy now-empty folders up to the music folder.
            let mut dir = f.parent().map(Path::to_path_buf);
            while let Some(d) = dir {
                if d == dest || std::fs::remove_dir(&d).is_err() {
                    break;
                }
                dir = d.parent().map(Path::to_path_buf);
            }
        }
    }

    let total = plan.items.len() as u32;
    let bytes_total = plan.bytes_to_copy;
    let mut bytes_done = 0;
    for (i, item) in plan.items.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            report.cancelled = true;
            break;
        }
        if item.copy {
            let target = dest.join(&item.rel);
            let tmp = target.with_extension(format!("{}.part", target.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()));
            let r = target
                .parent()
                .map(std::fs::create_dir_all)
                .transpose()
                .and_then(|_| std::fs::copy(&item.src, &tmp))
                .and_then(|_| std::fs::rename(&tmp, &target));
            match r {
                Ok(_) => {
                    report.copied += 1;
                    bytes_done += item.size;
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    report.failed.push(format!("{}: {e}", item.rel));
                    if e.raw_os_error() == Some(28) || e.kind() == std::io::ErrorKind::StorageFull {
                        report.failed.push("The device is full.".into());
                        break;
                    }
                    continue;
                }
            }
        } else {
            report.skipped += 1;
        }
        manifest.insert(item.rel.clone());
        progress(Progress { done: i as u32 + 1, total, bytes_done, bytes_total, current: item.rel.clone() });
    }

    if !report.cancelled {
        for (name, entries) in &plan.playlist_files {
            let mut text = String::from("#EXTM3U\n");
            for e in entries {
                text.push_str(e);
                text.push('\n');
            }
            match std::fs::write(dest.join(name), text) {
                Ok(_) => {
                    report.playlists += 1;
                    manifest.insert(name.clone());
                }
                Err(e) => report.failed.push(format!("{name}: {e}")),
            }
        }
    }
    let list: Vec<&String> = manifest.iter().collect();
    std::fs::write(dest.join(MANIFEST), serde_json::to_vec_pretty(&list)?)?;
    Ok(report)
}

pub fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.0} KB", b / 1e3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syncs_all_then_playlists_and_cleans_up_only_its_own_files() {
        let root = Path::new("/home/claude/music");
        if !root.is_dir() {
            return;
        }
        let mut lib = Library::open_in_memory().unwrap();
        lib.scan(root, |_, _| {}).unwrap();
        let dev = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dev.path().join("Music")).unwrap();
        std::fs::write(dev.path().join("Music/mine.mp3"), b"the person's own file").unwrap();
        let mut cfg = DeviceConfig { root: dev.path().to_string_lossy().into(), ..Default::default() };

        // Everything.
        let p = plan(&lib, &cfg, root).unwrap();
        let n = lib.stats().unwrap().tracks;
        assert_eq!(p.tracks, n);
        assert_eq!(p.to_copy as usize, p.items.len());
        let cancel = AtomicBool::new(false);
        let r = run(&cfg, &p, &cancel, |_| {}).unwrap();
        assert_eq!(r.copied as usize, p.items.len());
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        let first = lib.all_tracks().unwrap()[0].clone();
        assert!(dev.path().join("Music").join(device_rel(&first, root)).is_file());

        // Nothing changed: nothing to copy.
        let p2 = plan(&lib, &cfg, root).unwrap();
        assert_eq!(p2.to_copy, 0);

        // Just one playlist: the rest of ryTunes' files go, the person's file stays.
        let pl = lib.create_playlist("Run", &[first.id]).unwrap();
        cfg.mode = "playlists".into();
        cfg.playlists = vec![pl];
        let p3 = plan(&lib, &cfg, root).unwrap();
        assert_eq!(p3.tracks, 1);
        assert!(p3.to_remove > 0);
        let r3 = run(&cfg, &p3, &cancel, |_| {}).unwrap();
        assert_eq!(r3.playlists, 1);
        assert!(dev.path().join("Music/mine.mp3").is_file(), "files ryTunes didn't copy are never removed");
        assert!(dev.path().join("Music").join(device_rel(&first, root)).is_file());
        let m3u = std::fs::read_to_string(dev.path().join("Music/Run.m3u8")).unwrap();
        assert_eq!(m3u, format!("#EXTM3U\n{}\n", device_rel(&first, root)));
        let remaining = walkdir::WalkDir::new(dev.path()).into_iter().flatten().filter(|e| e.file_type().is_file() && e.path().extension().map(|x| x == "mp3").unwrap_or(false)).count();
        assert_eq!(remaining, 2, "the playlist's track and the person's own file");
    }

    #[test]
    fn paths_fall_back_to_artist_album() {
        let t = Track {
            id: 1, path: "/elsewhere/x/02 Song?.flac".into(), title: "Song".into(), artist: "A".into(), album: "B: Live".into(),
            album_artist: "AC/DC".into(), year: None, track_no: None, disc_no: None, duration_ms: 0, format: String::new(),
            sample_rate: None, bitrate: None, added_at: 0, album_id: String::new(), play_count: 0, last_played: None,
            favourite: false, youtube_id: None, art_url: None, resume_ms: None, artist_link: None,
        };
        assert_eq!(device_rel(&t, Path::new("/music")), "AC_DC/B_ Live/02 Song_.flac");
        let mut inside = t.clone();
        inside.path = "/music/Artist/Album/01 a.flac".into();
        assert_eq!(device_rel(&inside, Path::new("/music")), "Artist/Album/01 a.flac");
    }
}
