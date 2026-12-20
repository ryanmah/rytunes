//! The iPod device addon: finds click-wheel iPods, syncs music, playlists and
//! podcasts to them the way iTunes did (into the iPod's own database, so the
//! stock software shows them), and installs or updates Rockbox.

pub mod itunesdb;
mod models;
pub mod transcode;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

use crate::library::{Library, PodcastEpisode, Track};
use crate::sync::{DeviceConfig, Plan, Progress, Report};
use itunesdb::{mediatype, Db, NewPlaylist, NewTrack, TrackInfo};

const APPLE: u16 = 0x05AC;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ipod {
    pub root: String,
    pub name: String,
    /// "iPod classic 160 GB (2009)"
    pub model: String,
    pub generation: String,
    pub model_number: String,
    pub serial: String,
    pub firmware: String,
    pub total: u64,
    pub available: u64,
    /// Songs in the iPod's own database.
    pub songs: u32,
    pub rockbox: Option<Rockbox>,
    /// Rockbox's name for this model, when Rockbox runs on it.
    pub rockbox_target: Option<String>,
    /// Why ryTunes can't write this iPod's database (nano 5G and later).
    pub unsupported: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rockbox {
    pub version: String,
    pub target: String,
}

fn control(root: &Path) -> Option<PathBuf> {
    ["iPod_Control", "IPOD_CONTROL", "ipod_control"].iter().map(|n| root.join(n)).find(|p| p.is_dir())
}

/// Reads SysInfo ("Key: value" lines).
fn sysinfo(ctl: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(ctl.join("Device/SysInfo"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect()
}

/// A value from SysInfoExtended (an XML plist), when the iPod has one.
fn sysinfo_ext(ctl: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(ctl.join("Device/SysInfoExtended")).ok()?;
    let i = text.find(&format!("<key>{key}</key>"))?;
    let rest = &text[i..];
    let s = rest.find("<string>")? + 8;
    let e = rest[s..].find("</string>")?;
    Some(rest[s..s + e].trim().to_string())
}

fn generation_name(g: &str) -> &'static str {
    match g {
        "FIRST" => "iPod (1st generation)",
        "SECOND" => "iPod (2nd generation)",
        "THIRD" => "iPod (3rd generation)",
        "FOURTH" => "iPod (4th generation)",
        "PHOTO" => "iPod photo",
        "MINI_1" => "iPod mini (1st generation)",
        "MINI_2" => "iPod mini (2nd generation)",
        "NANO_1" => "iPod nano (1st generation)",
        "NANO_2" => "iPod nano (2nd generation)",
        "NANO_3" => "iPod nano (3rd generation)",
        "NANO_4" => "iPod nano (4th generation)",
        "NANO_5" => "iPod nano (5th generation)",
        "NANO_6" => "iPod nano (6th generation)",
        "VIDEO_1" => "iPod with video (5th generation)",
        "VIDEO_2" => "iPod with video (5.5th generation)",
        "CLASSIC_1" => "iPod classic (2007)",
        "CLASSIC_2" => "iPod classic (2008)",
        "CLASSIC_3" => "iPod classic (2009)",
        "SHUFFLE_1" | "SHUFFLE_2" | "SHUFFLE_3" | "SHUFFLE_4" => "iPod shuffle",
        g if g.starts_with("TOUCH") => "iPod touch",
        g if g.starts_with("IPHONE") => "iPhone",
        _ => "iPod",
    }
}

fn rockbox_target(g: &str) -> Option<&'static str> {
    Some(match g {
        "FIRST" | "SECOND" => "ipod1g2g",
        "THIRD" => "ipod3g",
        "FOURTH" => "ipod4g",
        "PHOTO" => "ipodcolor",
        "MINI_1" => "ipodmini1g",
        "MINI_2" => "ipodmini2g",
        "NANO_1" => "ipodnano1g",
        "NANO_2" => "ipodnano2g",
        "VIDEO_1" | "VIDEO_2" => "ipodvideo",
        "CLASSIC_1" | "CLASSIC_2" | "CLASSIC_3" => "ipod6g",
        _ => return None,
    })
}

/// The database checksum a generation wants: None (none), Some(true)
/// (hash58), or an error for ones ryTunes can't write.
fn checksum(g: &str) -> Result<bool, String> {
    match g {
        "CLASSIC_1" | "CLASSIC_2" | "CLASSIC_3" | "NANO_3" | "NANO_4" => Ok(true),
        "NANO_5" | "NANO_6" => Err("The iPod nano (5th generation) and later protect their music database with a key ryTunes can't make. Rockbox (where it runs) or iTunes can fill them.".into()),
        g if g.starts_with("SHUFFLE") => Err("iPod shuffles use a different music list that ryTunes doesn't write yet.".into()),
        g if g.starts_with("TOUCH") || g.starts_with("IPHONE") || g.starts_with("IPAD") => Err("iOS devices are synced by Finder or iTunes, not over USB storage.".into()),
        _ => Ok(false),
    }
}

/// The generation from the USB product id, for iPods without a SysInfo.
fn generation_from_usb(pid: u16) -> Option<&'static str> {
    Some(match pid {
        0x1201 => "THIRD",
        0x1203 => "FOURTH",
        0x1204 => "PHOTO",
        0x1205 => "MINI_1",
        0x1209 => "VIDEO_1",
        0x120A => "NANO_1",
        0x1260 => "NANO_2",
        0x1261 => "CLASSIC_1",
        0x1262 => "NANO_3",
        0x1263 => "NANO_4",
        0x1265 => "NANO_5",
        0x1266 => "NANO_6",
        _ => return None,
    })
}

struct UsbIpod {
    pid: u16,
    serial: String,
}

fn usb_ipods() -> Vec<UsbIpod> {
    use nusb::MaybeFuture;
    nusb::list_devices()
        .wait()
        .map(|it| {
            it.filter(|d| d.vendor_id() == APPLE && (0x1200..0x1300).contains(&d.product_id()))
                .map(|d| UsbIpod { pid: d.product_id(), serial: d.serial_number().unwrap_or_default().to_string() })
                .collect()
        })
        .unwrap_or_default()
}

/// An iPod plugged in over USB that isn't showing up as a drive (disk use
/// off, or still mounting).
pub fn plugged_in_not_mounted() -> bool {
    !usb_ipods().is_empty() && find().is_empty()
}

fn read_rockbox(root: &Path) -> Option<Rockbox> {
    let text = std::fs::read_to_string(root.join(".rockbox/rockbox-info.txt")).ok()?;
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k).map(|v| v.trim().to_string())).unwrap_or_default();
    Some(Rockbox { version: get("Version:"), target: get("Target:") })
}

/// Generation code ("CLASSIC_3") and model details for a mounted iPod.
fn identify(ctl: &Path) -> (String, String, String) {
    let info = sysinfo(ctl);
    let mut number = info.get("ModelNumStr").cloned().or_else(|| sysinfo_ext(ctl, "ModelNumStr")).unwrap_or_default();
    // "xA623" / "MA623LL" → "A623"
    let n = number.trim_start_matches(|c: char| c == 'x' || c == 'M' || c == 'P').chars().take(4).collect::<String>();
    let found = models::MODELS.iter().find(|m| m.0.eq_ignore_ascii_case(&n));
    if let Some(m) = found {
        let cap = if m.1 >= 1.0 { format!("{} GB", m.1) } else { format!("{} MB", (m.1 * 1024.0).round()) };
        number = format!("M{}", m.0);
        return (m.2.to_string(), format!("{} {cap}", generation_name(m.2)), number);
    }
    let usb = usb_ipods();
    if let [one] = usb.as_slice() {
        if let Some(g) = generation_from_usb(one.pid) {
            return (g.to_string(), generation_name(g).to_string(), number);
        }
    }
    ("UNKNOWN".into(), "iPod".into(), number)
}

/// Mounted iPods.
pub fn find() -> Vec<Ipod> {
    crate::sync::drives()
        .into_iter()
        .filter_map(|d| {
            let root = PathBuf::from(&d.mount);
            let ctl = control(&root)?;
            let (gen, model, number) = identify(&ctl);
            let info = sysinfo(&ctl);
            let songs = std::fs::read(ctl.join("iTunes/iTunesDB")).ok().and_then(|b| itunesdb::parse(&b).ok()).map(|db| db.tracks.len() as u32).unwrap_or(0);
            Some(Ipod {
                name: d.name.clone(),
                root: d.mount.clone(),
                model,
                serial: info.get("pszSerialNumber").cloned().or_else(|| sysinfo_ext(&ctl, "SerialNumber")).unwrap_or_default(),
                firmware: info.get("visibleBuildID").or(info.get("buildID")).cloned().unwrap_or_default(),
                generation: gen.clone(),
                model_number: number,
                total: d.total,
                available: d.available,
                songs,
                rockbox: read_rockbox(&root),
                rockbox_target: rockbox_target(&gen).map(str::to_string),
                unsupported: checksum(&gen).err(),
            })
        })
        .collect()
}

pub fn is_ipod(root: &Path) -> bool {
    control(root).is_some()
}

// ---- Rockbox ----------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RockboxBuild {
    /// "release" or "daily"
    pub channel: String,
    pub version: String,
    pub url: String,
}

fn http() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION"), " (+https://github.com/ryanmah/rytunes)"))
        .connect_timeout(std::time::Duration::from_secs(20))
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .unwrap_or_default()
}

fn rockbox_base() -> String {
    std::env::var("RYTUNES_ROCKBOX_BASE").ok().filter(|_| cfg!(debug_assertions)).unwrap_or_else(|| "https://download.rockbox.org".into())
}

/// The Rockbox builds for a model, from the server list Rockbox Utility reads.
pub fn rockbox_builds(target: &str) -> Result<Vec<RockboxBuild>> {
    let text = http().get(format!("{}/build-info", rockbox_base())).send()?.error_for_status()?.text()?;
    Ok(parse_build_info(&text, target))
}

fn parse_build_info(text: &str, target: &str) -> Vec<RockboxBuild> {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut cur = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            cur = s.to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            sections.entry(cur.clone()).or_default().insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    ["release", "daily"]
        .iter()
        .filter_map(|ch| {
            let s = sections.get(*ch)?;
            let entry = s.get(target)?;
            let mut parts = entry.split(',').map(str::trim);
            let version = parts.next().filter(|v| !v.is_empty())?.to_string();
            let url = parts.next().map(str::to_string).or_else(|| s.get("build_url").cloned())?.replace("%TARGET%", target).replace("%VERSION%", &version);
            (url.starts_with("https://") || url.starts_with(&rockbox_base())).then(|| RockboxBuild { channel: ch.to_string(), version, url })
        })
        .collect()
}

/// Puts a Rockbox build on the iPod (its .rockbox folder; settings kept).
/// The bootloader that starts Rockbox is installed once with Rockbox
/// Utility.
pub fn install_rockbox(root: &Path, build: &RockboxBuild, mut progress: impl FnMut(u64, u64)) -> Result<()> {
    if !build.url.starts_with("https://download.rockbox.org/") && !build.url.starts_with("https://build.rockbox.org/") && !build.url.starts_with(&format!("{}/", rockbox_base())) {
        bail!("won't download Rockbox from {}", build.url);
    }
    use std::io::Read;
    let mut resp = http().get(&build.url).send()?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut data = Vec::with_capacity(total as usize);
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = resp.read(&mut buf)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        progress(data.len() as u64, total);
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| anyhow!("the Rockbox download isn't a zip"))?;
    if !(0..zip.len()).any(|i| zip.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.starts_with(".rockbox/"))).unwrap_or(false)) {
        bail!("that isn't a Rockbox build");
    }
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let Some(rel) = f.enclosed_name() else { continue };
        if !rel.starts_with(".rockbox") || f.is_dir() {
            continue;
        }
        let out = root.join(rel);
        std::fs::create_dir_all(out.parent().unwrap_or(root))?;
        std::io::copy(&mut f, &mut std::fs::File::create(&out)?)?;
    }
    Ok(())
}

// ---- Sync -------------------------------------------------------------------

/// What ryTunes put on the iPod, kept on the iPod (iPod_Control/iTunes/rytunes.json).
#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    /// Source file → the track it became.
    tracks: HashMap<String, Synced>,
    /// Library playlist id → the iPod playlist's id.
    playlists: HashMap<i64, u64>,
    podcasts: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Synced {
    dbid: u64,
    /// Size of the source when copied, to notice changed files.
    src_size: u64,
    path: String,
}

fn state_path(ctl: &Path) -> PathBuf {
    ctl.join("iTunes/rytunes.json")
}

fn load_state(ctl: &Path) -> State {
    std::fs::read(state_path(ctl)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// What goes on the iPod: tracks, playlists (library id, name, tracks) and
/// podcast episodes.
struct Selection {
    tracks: Vec<Track>,
    playlists: Vec<(i64, String, Vec<i64>)>,
    episodes: Vec<PodcastEpisode>,
}

fn select(lib: &Library, cfg: &DeviceConfig) -> Result<Selection> {
    let all = lib.playlists()?;
    let ids: Vec<i64> = if cfg.mode == "playlists" { cfg.playlists.iter().copied().filter(|id| all.iter().any(|p| p.id == *id)).collect() } else { all.iter().map(|p| p.id).collect() };
    let mut playlists = vec![];
    let mut seen = HashSet::new();
    let mut tracks = vec![];
    for id in &ids {
        let ts = lib.playlist_tracks(*id).unwrap_or_default();
        if cfg.write_playlists {
            let name = all.iter().find(|p| p.id == *id).map(|p| p.name.clone()).unwrap_or_default();
            playlists.push((*id, name, ts.iter().map(|t| t.id).collect()));
        }
        if cfg.mode == "playlists" {
            tracks.extend(ts.into_iter().filter(|t| seen.insert(t.id)));
        }
    }
    if cfg.mode != "playlists" {
        tracks = lib.all_tracks()?;
    }
    tracks.retain(|t| Path::new(&t.path).is_file());
    let episodes = if cfg.podcasts {
        let shows = lib.podcasts().unwrap_or_default();
        lib.downloaded_episodes()
            .unwrap_or_default()
            .into_iter()
            .filter(|e| !e.played && e.download_path.as_deref().is_some_and(|p| Path::new(p).is_file()))
            .filter(|e| shows.iter().find(|s| s.id == e.podcast_id).map(|s| s.settings.sync.unwrap_or(true)).unwrap_or(true))
            .collect()
    } else {
        vec![]
    };
    Ok(Selection { tracks, playlists, episodes })
}

fn size_of(p: &str) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// Counts what a sync would do.
pub fn plan(lib: &Library, cfg: &DeviceConfig) -> Result<Plan> {
    let root = Path::new(&cfg.root);
    let ctl = control(root).ok_or_else(|| anyhow!("That isn't an iPod (no iPod_Control folder)."))?;
    let (gen, _, _) = identify(&ctl);
    if let Err(why) = checksum(&gen) {
        bail!("{why}");
    }
    let sel = select(lib, cfg)?;
    let state = load_state(&ctl);
    let mut p = Plan { free: crate::sync::free_space(root), tracks: sel.tracks.len() as u32, episodes: sel.episodes.len() as u32, playlists: sel.playlists.len() as u32, ..Default::default() };
    let mut wanted = HashSet::new();
    let sources = sel.tracks.iter().map(|t| t.path.clone()).chain(sel.episodes.iter().filter_map(|e| e.download_path.clone()));
    for src in sources {
        let size = size_of(&src);
        p.bytes_total += size;
        if state.tracks.get(&src).is_none_or(|s| s.src_size != size) {
            p.to_copy += 1;
            p.bytes_to_copy += size;
        }
        wanted.insert(src);
    }
    if cfg.delete_removed {
        for (src, s) in &state.tracks {
            if !wanted.contains(src) {
                p.to_remove += 1;
                p.bytes_to_remove += size_of(&path_on(root, &s.path).to_string_lossy());
            }
        }
    }
    Ok(p)
}

/// ":iPod_Control:Music:F01:ABCD.m4a" → the file on the mounted iPod.
fn path_on(root: &Path, ipod_path: &str) -> PathBuf {
    let ctl = control(root).unwrap_or_else(|| root.join("iPod_Control"));
    let rel: Vec<&str> = ipod_path.trim_start_matches(':').split(':').skip(1).collect();
    rel.iter().fold(ctl, |p, s| p.join(s))
}

fn music_dirs(ctl: &Path) -> Result<Vec<String>> {
    let music = ctl.join("Music");
    std::fs::create_dir_all(&music)?;
    let mut dirs: Vec<String> = std::fs::read_dir(&music)?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.len() == 3 && n.starts_with(['F', 'f']) && n[1..].chars().all(|c| c.is_ascii_digit()))
        .collect();
    if dirs.is_empty() {
        for i in 0..20 {
            let n = format!("F{i:02}");
            std::fs::create_dir_all(music.join(&n))?;
            dirs.push(n);
        }
    }
    dirs.sort();
    Ok(dirs)
}

fn file_kind(ext: &str) -> (&'static str, u32, bool) {
    match ext {
        "mp3" => ("MPEG audio file", u32::from_be_bytes(*b"MP3 "), true),
        "wav" => ("WAV audio file", u32::from_be_bytes(*b"WAV "), false),
        "aif" | "aiff" => ("AIFF audio file", u32::from_be_bytes(*b"AIFF"), false),
        "m4b" => ("AAC audio book file", u32::from_be_bytes(*b"M4B "), false),
        _ => ("AAC audio file", u32::from_be_bytes(*b"M4A "), false),
    }
}

/// Genre and composer aren't in the library, so they come from the file.
fn file_tags(path: &Path) -> (String, String) {
    use lofty::prelude::*;
    let Ok(t) = lofty::read_from_path(path) else { return Default::default() };
    let Some(tag) = t.primary_tag().or(t.first_tag()) else { return Default::default() };
    (tag.genre().map(|s| s.to_string()).unwrap_or_default(), tag.get_string(&lofty::tag::ItemKey::Composer).unwrap_or_default().to_string())
}

/// Syncs to the iPod's own database. Tracks other apps put on the iPod are
/// kept; ryTunes' own come off when they leave the selection.
pub fn run(lib_snapshot: &Selection2, cfg: &DeviceConfig, cancel: &AtomicBool, mut progress: impl FnMut(Progress)) -> Result<Report> {
    let root = Path::new(&cfg.root);
    let ctl = control(root).ok_or_else(|| anyhow!("That isn't an iPod (no iPod_Control folder)."))?;
    let (gen, _, _) = identify(&ctl);
    let hash = checksum(&gen).map_err(|e| anyhow!(e))?;
    let guid = if hash { Some(firewire_id(&ctl).ok_or_else(|| anyhow!("ryTunes couldn't read this iPod's FireWire ID, which its music database is locked to. Unplug it and plug it in again."))?) } else { None };
    let itunes = ctl.join("iTunes");
    std::fs::create_dir_all(&itunes)?;
    let db_path = itunes.join("iTunesDB");
    let mut db = match std::fs::read(&db_path) {
        Ok(b) => itunesdb::parse(&b).map_err(|e| anyhow!("The iPod's music database can't be read ({e}). Restore the iPod with iTunes or Finder, then sync again."))?,
        Err(_) => Db::default(),
    };
    // Keep a copy of the database as it was.
    if db_path.is_file() {
        let _ = std::fs::copy(&db_path, itunes.join("iTunesDB.rytunes-backup"));
    }
    if let Ok(pc) = std::fs::read(itunes.join("Play Counts")) {
        itunesdb::apply_play_counts(&mut db, &pc);
    }
    // On-The-Go playlists made on the iPod become ordinary playlists.
    let mut otg: Vec<NewPlaylist> = vec![];
    let mut otg_files = vec![];
    for i in 0..16 {
        let f = itunes.join(if i == 0 { "OTGPlaylistInfo".to_string() } else { format!("OTGPlaylistInfo_{i}") });
        let Ok(b) = std::fs::read(&f) else { continue };
        otg_files.push(f);
        if b.len() < 16 || &b[..4] != b"mhpo" {
            continue;
        }
        let (h, e, n) = (u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize, u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize, u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize);
        let members: Vec<u64> = (0..n).filter_map(|k| b.get(h + k * e..h + k * e + 4)).filter_map(|x| db.tracks.get(u32::from_le_bytes(x.try_into().unwrap()) as usize).map(|t| t.dbid)).collect();
        if !members.is_empty() {
            otg.push(NewPlaylist { id: rand::random(), name: if otg.is_empty() { "On-The-Go".into() } else { format!("On-The-Go {}", otg.len() + 1) }, podcast: false, members });
        }
    }

    let mut state = load_state(&ctl);
    let sel = &lib_snapshot.0;
    let mut report = Report::default();
    let present: HashSet<u64> = db.tracks.iter().map(|t| t.dbid).collect();
    // Forget tracks the database no longer has (the iPod was restored).
    state.tracks.retain(|_, s| present.contains(&s.dbid));

    // What leaves.
    let mut wanted: HashMap<String, u64> = HashMap::new();
    for t in &sel.tracks {
        wanted.insert(t.path.clone(), size_of(&t.path));
    }
    for e in &sel.episodes {
        if let Some(p) = &e.download_path {
            wanted.insert(p.clone(), size_of(p));
        }
    }
    let mut drop: HashSet<u64> = HashSet::new();
    let mut gone = vec![];
    for (src, s) in &state.tracks {
        let changed = wanted.get(src).is_some_and(|size| *size != s.src_size);
        if changed || (cfg.delete_removed && !wanted.contains_key(src)) {
            drop.insert(s.dbid);
            gone.push(src.clone());
        }
    }
    for src in &gone {
        if let Some(s) = state.tracks.remove(src) {
            let _ = std::fs::remove_file(path_on(root, &s.path));
            report.removed += 1;
        }
    }

    // What arrives.
    let dirs = music_dirs(&ctl)?;
    let now = chrono::Utc::now().timestamp();
    let mut add: Vec<NewTrack> = vec![];
    struct Job<'a> {
        src: &'a str,
        track: Option<&'a Track>,
        episode: Option<&'a PodcastEpisode>,
    }
    let jobs: Vec<Job> = sel
        .tracks
        .iter()
        .map(|t| Job { src: &t.path, track: Some(t), episode: None })
        .chain(sel.episodes.iter().filter_map(|e| e.download_path.as_deref().map(|p| Job { src: p, track: None, episode: Some(e) })))
        .filter(|j| !state.tracks.contains_key(j.src))
        .collect();
    let bytes_total: u64 = jobs.iter().map(|j| size_of(j.src)).sum();
    let (mut bytes_done, total) = (0u64, jobs.len() as u32);
    for (i, job) in jobs.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            report.cancelled = true;
            break;
        }
        let src = Path::new(job.src);
        let label = job.track.map(|t| format!("{} - {}", t.artist, t.title)).or_else(|| job.episode.map(|e| e.title.clone())).unwrap_or_default();
        progress(Progress { done: i as u32, total, bytes_done, bytes_total, current: label.clone() });
        let native = transcode::plays_natively(src);
        let ext = if native { src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "mp3".into()) } else { "m4a".into() };
        let dir = &dirs[rand::random::<usize>() % dirs.len()];
        let name = loop {
            let n: String = (0..4).map(|_| (b'A' + rand::random::<u8>() % 26) as char).collect();
            if !ctl.join("Music").join(dir).join(format!("{n}.{ext}")).exists() {
                break format!("{n}.{ext}");
            }
        };
        let dest = ctl.join("Music").join(dir).join(&name);
        let encoded = if native {
            std::fs::copy(src, &dest).map(|_| None).map_err(|e| anyhow!(e))
        } else {
            transcode::to_alac(src).and_then(|e| std::fs::write(&dest, &e.bytes).map(|_| Some(e)).map_err(|e| anyhow!(e)))
        };
        let encoded = match encoded {
            Ok(e) => e,
            Err(e) => {
                let _ = std::fs::remove_file(&dest);
                let msg = format!("{e:#}");
                report.failed.push(format!("{label}: {msg}"));
                if msg.contains("No space") || msg.contains("os error 28") {
                    report.failed.push("The iPod is full.".into());
                    break;
                }
                continue;
            }
        };
        let size = size_of(&dest.to_string_lossy());
        let (kind, marker, mp3) = file_kind(&ext);
        let kind = if ext == "m4a" && encoded.is_some() { "Apple Lossless audio file" } else { kind };
        let (genre, composer) = file_tags(src);
        let dbid: u64 = rand::random::<u64>() | 1;
        let ipod_path = format!(":{}:Music:{dir}:{name}", ctl.file_name().unwrap_or_default().to_string_lossy());
        let mut t = NewTrack { dbid, ipod_path: ipod_path.clone(), kind: kind.into(), marker, mp3, size: size as u32, added: now, ..Default::default() };
        if let Some(tr) = job.track {
            t.info = TrackInfo { title: tr.title.clone(), artist: tr.artist.clone(), album: tr.album.clone(), album_artist: tr.album_artist.clone(), genre, composer, track_nr: tr.track_no.unwrap_or(0), cd_nr: tr.disc_no.unwrap_or(0), mediatype: mediatype::AUDIO, ..Default::default() };
            t.year = tr.year.unwrap_or(0).max(0) as u32;
            t.length_ms = tr.duration_ms as u32;
            t.bitrate = tr.bitrate.unwrap_or(0);
            t.samplerate = tr.sample_rate.unwrap_or(44100);
            t.compilation = tr.album_artist.eq_ignore_ascii_case("various artists");
        } else if let Some(e) = job.episode {
            t.info = TrackInfo { title: e.title.clone(), artist: e.podcast_title.clone(), album: e.podcast_title.clone(), genre: "Podcast".into(), mediatype: mediatype::PODCAST, ..Default::default() };
            t.length_ms = e.duration_sec.saturating_mul(1000) as u32;
            t.samplerate = 44100;
            t.added = if e.published > 0 { e.published } else { now };
        }
        if let Some(e) = &encoded {
            t.length_ms = e.length_ms;
            t.samplerate = e.sample_rate;
            t.bitrate = e.bitrate_kbps;
        }
        state.tracks.insert(job.src.to_string(), Synced { dbid, src_size: wanted.get(job.src).copied().unwrap_or(0), path: ipod_path });
        add.push(t);
        report.copied += 1;
        bytes_done += size_of(job.src);
    }

    // Playlists.
    let dbid_of = |src: &str| state.tracks.get(src).map(|s| s.dbid);
    let mut playlists: Vec<NewPlaylist> = vec![];
    let by_id: HashMap<i64, &Track> = sel.tracks.iter().map(|t| (t.id, t)).collect();
    for (id, name, members) in &sel.playlists {
        let pid = *state.playlists.entry(*id).or_insert_with(|| rand::random::<u64>() | 1);
        let members = members.iter().filter_map(|m| by_id.get(m)).filter_map(|t| dbid_of(&t.path)).collect();
        playlists.push(NewPlaylist { id: pid, name: name.clone(), podcast: false, members });
    }
    let wanted_lists: HashSet<i64> = sel.playlists.iter().map(|p| p.0).collect();
    let mut drop_playlists: HashSet<u64> = HashSet::new();
    state.playlists.retain(|lib_id, pid| {
        let keep = wanted_lists.contains(lib_id);
        if !keep {
            drop_playlists.insert(*pid);
        }
        keep
    });
    if !sel.episodes.is_empty() {
        let pid = *state.podcasts.get_or_insert_with(|| rand::random::<u64>() | 1);
        let members = sel.episodes.iter().filter_map(|e| e.download_path.as_deref()).filter_map(dbid_of).collect();
        playlists.push(NewPlaylist { id: pid, name: "Podcasts".into(), podcast: true, members });
    } else if let Some(pid) = state.podcasts.take() {
        drop_playlists.insert(pid);
    }
    playlists.extend(otg);
    report.playlists = playlists.len() as u32;

    let mut bytes = itunesdb::build(&itunesdb::Write { old: &db, drop: &drop, add: &add, playlists: &playlists, drop_playlists: &drop_playlists, master_name: "iPod", now })?;
    if let Some(guid) = &guid {
        itunesdb::hash58(&mut bytes, guid)?;
    }
    let tmp = itunes.join("iTunesDB.rytunes-new");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &db_path)?;
    // These describe the old database's order; iTunes deletes them too.
    let _ = std::fs::remove_file(itunes.join("Play Counts"));
    for f in otg_files {
        let _ = std::fs::remove_file(f);
    }
    std::fs::write(state_path(&ctl), serde_json::to_vec(&state)?)?;
    progress(Progress { done: total, total, bytes_done, bytes_total, current: String::new() });
    Ok(report)
}

/// The selection, taken while the library is locked; the copying happens
/// after.
pub struct Selection2(Selection);

pub fn snapshot(lib: &Library, cfg: &DeviceConfig) -> Result<Selection2> {
    select(lib, cfg).map(Selection2)
}

/// The FireWire GUID the Classic's and nano 3G/4G's checksum needs: from
/// SysInfo, SysInfoExtended, or the iPod's USB serial number (which is the
/// same id).
fn firewire_id(ctl: &Path) -> Option<Vec<u8>> {
    sysinfo(ctl)
        .get("FirewireGuid")
        .cloned()
        .or_else(|| sysinfo_ext(ctl, "FireWireGUID"))
        .and_then(|s| itunesdb::parse_guid(&s))
        .or_else(|| {
            let usb = usb_ipods();
            let candidates: Vec<&UsbIpod> = usb.iter().filter(|u| u.serial.len() == 16 && u.serial.chars().all(|c| c.is_ascii_hexdigit())).collect();
            match candidates.as_slice() {
                [one] => itunesdb::parse_guid(&one.serial),
                _ => None,
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rockbox_build_info() {
        let text = "[release]\nbuild_url=https://download.rockbox.org/release/%VERSION%/rockbox-%TARGET%-%VERSION%.zip\nipodvideo=4.0\n[daily]\nbuild_url=https://download.rockbox.org/daily/%TARGET%/rockbox-%TARGET%.zip\nipodvideo=abc123-251219\nipod6g=abc123-251219\n";
        let b = parse_build_info(text, "ipodvideo");
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].url, "https://download.rockbox.org/release/4.0/rockbox-ipodvideo-4.0.zip");
        assert_eq!(b[1].channel, "daily");
        assert_eq!(parse_build_info(text, "ipod6g").len(), 1);
    }

    #[test]
    fn knows_models() {
        assert!(models::MODELS.iter().any(|m| m.0 == "C297" && m.2 == "CLASSIC_3"));
        assert_eq!(checksum("CLASSIC_3"), Ok(true));
        assert_eq!(checksum("VIDEO_1"), Ok(false));
        assert!(checksum("NANO_5").is_err());
        assert_eq!(path_on(Path::new("/media/IPOD"), ":iPod_Control:Music:F01:ABCD.m4a"), PathBuf::from("/media/IPOD/iPod_Control/Music/F01/ABCD.m4a"));
    }
}
