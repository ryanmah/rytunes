//! Innioasis players (Y2 first, Y1 too): notices one plugged in over USB,
//! lists official and community firmware from the community catalogue that
//! Innioasis Updater CE uses (y1-community/innioasis-updater's
//! slidia_manifest.xml, with each project's GitHub releases), downloads a
//! release's package, and hands it to Updater CE to install. Flashing itself
//! stays with Updater CE: it carries the MediaTek flashing tools and the
//! device-specific safeguards.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

const RAW: &str = "https://raw.githubusercontent.com/y1-community/innioasis-updater/refs/heads/main/";
const SITE: &str = "https://innioasis.app/";
const RAW_FALLBACK: &str = "https://raw.githubusercontent.com/ryan-specter/innioasis-updater/refs/heads/main/";
pub const UPDATER_PAGE: &str = "https://innioasis.app";
/// The stock firmware's repository: "official", everything else "community".
const OFFICIAL_REPO: &str = "y1-community/y1-stock-rom";

const MEDIATEK: u16 = 0x0E8D;
/// MediaTek BROM / preloader / download-agent product ids: the player is
/// switched off and ready to install.
const FLASH_PIDS: &[u16] = &[0x0003, 0x2000, 0x2001, 0x20FF, 0x3000, 0x6000];

fn sources(path: &str) -> Vec<String> {
    let base = std::env::var("RYTUNES_INNIOASIS_BASE").ok().filter(|_| cfg!(debug_assertions));
    match base {
        Some(b) => vec![format!("{b}/{path}")],
        None => [RAW, SITE, RAW_FALLBACK].iter().map(|p| format!("{p}{path}")).collect(),
    }
}

fn client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION"), " (+https://github.com/ryanmah/rytunes)"))
        .timeout(Duration::from_secs(20))
        .build()
        .expect("http client")
}

fn fetch_text(c: &reqwest::blocking::Client, urls: &[String]) -> Result<String> {
    let mut last = anyhow!("no source");
    for u in urls {
        match c.get(u).send().and_then(|r| r.error_for_status()).and_then(|r| r.text()) {
            Ok(t) if !t.trim().is_empty() => return Ok(t),
            Ok(_) => last = anyhow!("{u} was empty"),
            Err(e) => last = anyhow!("{e}"),
        }
    }
    Err(last)
}

// ---- USB -------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    /// "none", "on" (running, connected for storage or charging) or "flash"
    /// (switched off and connected: ready to install).
    pub state: String,
    pub usb: String,
    pub product: String,
    /// "Y2 Reborn" when the player runs Reborn (Y2Linux), which shows up on
    /// USB as a Linux device rather than a MediaTek one.
    pub system: String,
}

/// Y2 Reborn's USB gadget (Linux Foundation's gadget vendor id, with its own
/// manufacturer string): see Y2Linux's usb/gadget.rs.
const REBORN: (u16, u16) = (0x0525, 0xA4AA);

fn is_reborn(d: &nusb::DeviceInfo) -> bool {
    (d.vendor_id(), d.product_id()) == REBORN
        && (d.manufacturer_string().is_some_and(|m| m.eq_ignore_ascii_case("Y2Linux"))
            || d.serial_number().is_some_and(|s| s.to_ascii_uppercase().starts_with("Y2LINUX"))
            || d.product_string().is_some_and(|p| p.eq_ignore_ascii_case("Y2")))
}

pub fn detect() -> Detected {
    use nusb::MaybeFuture;
    if cfg!(debug_assertions) {
        if let Ok(s) = std::env::var("RYTUNES_INNIOASIS_FAKE") {
            if s == "reborn" {
                return Detected { state: "on".into(), usb: "0525:A4AA".into(), product: "Y2".into(), system: "Y2 Reborn".into() };
            }
            return Detected { state: s, usb: "0E8D:2000".into(), product: "MT65xx Preloader".into(), system: String::new() };
        }
    }
    let Ok(list) = nusb::list_devices().wait() else { return Detected { state: "none".into(), ..Default::default() } };
    let mut found: Option<Detected> = None;
    for d in list {
        if is_reborn(&d) {
            if found.is_none() {
                found = Some(Detected { state: "on".into(), usb: format!("{:04X}:{:04X}", REBORN.0, REBORN.1), product: d.product_string().unwrap_or_default().to_string(), system: "Y2 Reborn".into() });
            }
            continue;
        }
        if d.vendor_id() != MEDIATEK {
            continue;
        }
        let flash = FLASH_PIDS.contains(&d.product_id());
        // MediaTek also makes the Wi-Fi/Bluetooth chips inside many laptops,
        // on USB with the same vendor id. A player running its software shows
        // up as storage, MTP or ADB (or with MediaTek's stock serial).
        if !flash && !looks_like_player(&d) {
            continue;
        }
        let this = Detected {
            state: if flash { "flash" } else { "on" }.into(),
            usb: format!("{:04X}:{:04X}", d.vendor_id(), d.product_id()),
            product: d.product_string().unwrap_or_default().to_string(),
            system: String::new(),
        };
        // A device in install mode wins over one that's merely on.
        if flash || found.is_none() {
            found = Some(this);
        }
    }
    found.unwrap_or(Detected { state: "none".into(), ..Default::default() })
}

fn looks_like_player(d: &nusb::DeviceInfo) -> bool {
    if d.serial_number() == Some("0123456789ABCDEF") {
        return true;
    }
    if d.class() == 0xE0 {
        return false; // wireless controller (Bluetooth)
    }
    d.interfaces().any(|i| {
        let mtp = i.interface_string().is_some_and(|s| s.eq_ignore_ascii_case("MTP"));
        match (i.class(), i.subclass(), i.protocol()) {
            (0x08, _, _) => true,          // USB storage
            (0x06, 0x01, 0x01) => true,    // MTP / PTP
            (0xFF, 0x42, 0x01) => true,    // ADB
            (0xFF, _, _) => mtp,
            _ => false,
        }
    })
}

// ---- Catalogue -------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub tag: String,
    pub name: String,
    pub published: String,
    pub prerelease: bool,
    pub notes: String,
    pub url: String,
    pub size: u64,
    pub asset: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub name: String,
    pub repo: String,
    pub official: bool,
    pub homepage: String,
    pub icon: String,
    pub description: String,
    /// The repos that must be replaced by stock first ("install the original
    /// software before this one if the player has one of these").
    pub install_first: Option<String>,
    pub install_first_when: Vec<String>,
    pub post_install: Option<String>,
    pub wipes_data: bool,
    /// ryTunes can install it itself (packages needing Updater CE's special
    /// steps, such as repartitioning, go through Updater CE).
    pub direct: bool,
    pub releases: Vec<Release>,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// The model part of a catalogue device entry ("Y2", "Timmkoo/Q3" → "Q3").
fn model_of(entry: &str) -> String {
    entry.rsplit(['/', ':']).next().unwrap_or(entry).trim().to_uppercase()
}

struct Entry {
    attrs: HashMap<String, String>,
}

impl Entry {
    fn get(&self, k: &str) -> Option<&str> {
        self.attrs.get(&k.to_lowercase()).map(String::as_str).filter(|v| !v.trim().is_empty())
    }
    fn models(&self) -> Vec<String> {
        let mut out = vec![];
        for k in ["device", "model", "devices"] {
            if let Some(v) = self.get(k) {
                out.extend(v.split(',').map(model_of).filter(|m| !m.is_empty()));
            }
        }
        out
    }
    /// The package file for `model`: package_name_<model>, then
    /// package_name, then rom.zip (Y1) or rom_<model>.zip.
    fn package_file(&self, model: &str) -> String {
        let m = model.to_lowercase();
        self.get(&format!("package_name_{m}"))
            .or_else(|| self.get("package_name"))
            .or_else(|| self.get("package"))
            .map(str::to_string)
            .unwrap_or_else(|| if m == "y1" { "rom.zip".into() } else { format!("rom_{m}.zip") })
    }
}

fn parse_manifest(xml: &str) -> Result<Vec<Entry>> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| anyhow!("the firmware catalogue couldn't be read: {e}"))?;
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name("package"))
        .map(|n| Entry { attrs: n.attributes().map(|a| (a.name().to_lowercase(), a.value().to_string())).collect() })
        .collect())
}

/// release_blocklist.csv: software,model,type,version,except,reason.
fn blocked(rows: &[Vec<String>], package: &str, repo: &str, model: &str, tag: &str) -> bool {
    rows.iter().any(|r| {
        let f = |i: usize| r.get(i).map(|s| s.trim().to_lowercase()).unwrap_or_default();
        let sw = f(0);
        let matches_sw = !sw.is_empty() && (sw == package.to_lowercase() || sw == repo.to_lowercase());
        let matches_model = f(1).is_empty() || f(1) == model.to_lowercase();
        let matches_version = !f(3).is_empty() && f(3) == tag.to_lowercase();
        matches_sw && matches_model && matches_version
    })
}

fn releases_for(c: &reqwest::blocking::Client, repo: &str) -> Result<Vec<GhRelease>> {
    let lower = repo.to_lowercase();
    let mut urls = sources(&format!("feeds/{lower}/releases.json"));
    if std::env::var("RYTUNES_INNIOASIS_BASE").is_err() {
        urls.push(format!("https://api.github.com/repos/{repo}/releases?per_page=30"));
    }
    let text = fetch_text(c, &urls)?;
    serde_json::from_str(&text).map_err(|e| anyhow!("{repo}'s release list couldn't be read: {e}"))
}

fn plain_notes(body: &str) -> String {
    let mut s = body.replace("\r\n", "\n");
    // Markdown images and HTML tags read badly as plain text.
    while let Some(i) = s.find("![") {
        let Some(j) = s[i..].find(')') else { break };
        s.replace_range(i..i + j + 1, "");
    }
    let mut out = String::new();
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let t = out.trim();
    if t.chars().count() > 1500 { format!("{}…", t.chars().take(1500).collect::<String>()) } else { t.to_string() }
}

static CACHE: Mutex<Option<(String, Instant, Vec<Package>)>> = Mutex::new(None);

/// Official and community firmware for `model`, newest releases first.
pub fn catalogue(model: &str, refresh: bool) -> Result<Vec<Package>> {
    let model = model.trim().to_uppercase();
    if !refresh {
        if let Some((m, at, list)) = CACHE.lock().as_ref() {
            if *m == model && at.elapsed() < Duration::from_secs(600) {
                return Ok(list.clone());
            }
        }
    }
    let c = client();
    let xml = fetch_text(&c, &sources("slidia_manifest.xml")).map_err(|e| anyhow!("Couldn't get the firmware list ({e})."))?;
    let entries = parse_manifest(&xml)?;
    let blocklist: Vec<Vec<String>> = fetch_text(&c, &sources("release_blocklist.csv"))
        .map(|t| t.lines().skip(1).map(|l| l.split(',').map(str::to_string).collect()).collect())
        .unwrap_or_default();
    let wanted: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.get("type").unwrap_or("img").eq_ignore_ascii_case("img") && e.get("repo").is_some() && e.models().contains(&model))
        .collect();
    // Release lists in parallel.
    let mut packages: Vec<Package> = std::thread::scope(|s| {
        let handles: Vec<_> = wanted
            .iter()
            .map(|e| {
                let c = &c;
                let blocklist = &blocklist;
                let model = &model;
                // A project made for this one player may name its package its
                // own way (Reborn's Y2Linux-…-first-install.zip).
                let repo_l = e.get("repo").unwrap_or_default().to_lowercase();
                let single_model = entries.iter().filter(|x| x.get("repo").is_some_and(|r| r.to_lowercase() == repo_l)).flat_map(|x| x.models()).collect::<std::collections::HashSet<_>>().len() == 1;
                s.spawn(move || {
                    let repo = e.get("repo").unwrap_or_default().to_string();
                    let name = e.get("name").unwrap_or(&repo).to_string();
                    let file = e.package_file(model);
                    let mut p = Package {
                        official: repo.eq_ignore_ascii_case(OFFICIAL_REPO),
                        homepage: e.get("url").map(str::to_string).unwrap_or_else(|| format!("https://github.com/{repo}")),
                        icon: e.get("icon").unwrap_or_default().to_string(),
                        description: e.get("description").unwrap_or_default().to_string(),
                        install_first: e.get("install_first").map(str::to_string),
                        install_first_when: e.get("install_first_when").map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default(),
                        post_install: e.get("post_install").filter(|u| u.starts_with("https://")).map(str::to_string),
                        wipes_data: e.get("do_not_keep_data").is_some_and(|v| matches!(v.to_lowercase().as_str(), "true" | "1" | "yes"))
                            || e.get("pmt_format_needed").is_some_and(|v| v.eq_ignore_ascii_case("true")),
                        direct: !e.get("pmt_format_needed").is_some_and(|v| v.eq_ignore_ascii_case("true"))
                            && !e.get("is_rockbox_android_port").is_some_and(|v| v.eq_ignore_ascii_case("true"))
                            && e.get("handler").is_none_or(|h| h.eq_ignore_ascii_case("Custom Firmware")),
                        name: name.clone(),
                        repo: repo.clone(),
                        releases: vec![],
                        error: None,
                    };
                    match releases_for(c, &repo) {
                        Ok(rels) => {
                            for r in rels.into_iter().filter(|r| !r.draft) {
                                let asset = r.assets.iter().find(|a| a.name.eq_ignore_ascii_case(&file)).or_else(|| {
                                    // A package named for this model even if the catalogue didn't say so.
                                    let tag = format!("_{}", model.to_lowercase());
                                    r.assets.iter().find(|a| {
                                        let n = a.name.to_lowercase();
                                        n.ends_with(".zip") && n.contains(&tag)
                                    })
                                }).or_else(|| {
                                    if !single_model || r.assets.iter().any(|a| a.name.to_lowercase().starts_with("rom")) {
                                        return None;
                                    }
                                    let zips: Vec<&GhAsset> = r.assets.iter().filter(|a| {
                                        let n = a.name.to_lowercase();
                                        n.ends_with(".zip") && !["update", "ota", "sources", "theme", "skin", "portable"].iter().any(|w| n.contains(w))
                                    }).collect();
                                    zips.iter().find(|a| a.name.to_lowercase().ends_with("first-install.zip")).copied().or_else(|| (zips.len() == 1).then(|| zips[0]))
                                });
                                let Some(a) = asset else { continue };
                                if !allowed_download(&a.browser_download_url) || blocked(blocklist, &name, &repo, model, &r.tag_name) {
                                    continue;
                                }
                                p.releases.push(Release {
                                    name: r.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| r.tag_name.clone()),
                                    tag: r.tag_name,
                                    published: r.published_at.unwrap_or_default(),
                                    prerelease: r.prerelease,
                                    notes: plain_notes(r.body.as_deref().unwrap_or_default()),
                                    url: a.browser_download_url.clone(),
                                    size: a.size,
                                    asset: a.name.clone(),
                                });
                            }
                            p.releases.sort_by(|a, b| b.published.cmp(&a.published));
                            p.releases.truncate(12);
                        }
                        Err(e) => p.error = Some(format!("{e:#}")),
                    }
                    p
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    // Official first, then the catalogue's order.
    packages.sort_by_key(|p| !p.official);
    // Projects without a plain package (Reborn's own installers) stay listed:
    // Updater CE installs those itself.
    *CACHE.lock() = Some((model, Instant::now(), packages.clone()));
    Ok(packages)
}

// ---- Downloads -------------------------------------------------------------

pub fn firmware_dir() -> PathBuf {
    dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir).join("ryTunes Firmware")
}

fn safe(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { '_' }).collect();
    t.trim().trim_matches('.').to_string()
}

fn allowed_download(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    let local = cfg!(debug_assertions) && u.scheme() == "http" && u.host_str() == Some("127.0.0.1");
    local || (u.scheme() == "https" && u.host_str().is_some())
}

/// Downloads a release's package into ryTunes Firmware/<package> <tag>/,
/// keeping the asset's own name (Updater CE recognises the model from it).
pub fn download(url: &str, package: &str, tag: &str, asset: &str, size: u64, mut progress: impl FnMut(u64, u64)) -> Result<PathBuf> {
    if !allowed_download(url) {
        bail!("won't download {url}");
    }
    let name = safe(asset);
    if name.is_empty() || !name.to_lowercase().ends_with(".zip") {
        bail!("unexpected package name {asset}");
    }
    let dir = firmware_dir().join(safe(&format!("{package} {tag}")));
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(&name);
    if size > 0 && std::fs::metadata(&out).is_ok_and(|m| m.len() == size) {
        progress(size, size);
        return Ok(out);
    }
    let c = reqwest::blocking::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(3600))
        .build()?;
    let mut resp = c.get(url).send()?.error_for_status()?;
    let total = resp.content_length().unwrap_or(size);
    let part = out.with_extension("zip.part");
    {
        use std::io::{Read, Write};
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
            if last.elapsed() > Duration::from_millis(250) {
                progress(done, total);
                last = Instant::now();
            }
        }
        f.flush()?;
        if total > 0 && done != total {
            bail!("the download stopped early ({done} of {total} bytes)");
        }
        progress(done, total.max(done));
    }
    // A broken zip would only fail later inside Updater CE.
    zip::ZipArchive::new(std::fs::File::open(&part)?).map_err(|e| anyhow!("the downloaded package isn't a valid zip: {e}"))?;
    std::fs::rename(&part, &out)?;
    Ok(out)
}

// ---- Innioasis Updater CE --------------------------------------------------

/// Where Updater CE is usually installed (its Windows installer, Linux
/// install script and macOS app).
fn updater_candidates() -> Vec<PathBuf> {
    let mut c = vec![];
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(var).map(PathBuf::from) {
                c.push(base.join("UpdaterCE").join("InnioasisUpdater.exe"));
                c.push(base.join("Programs").join("UpdaterCE").join("InnioasisUpdater.exe"));
            }
        }
    } else if cfg!(target_os = "macos") {
        c.push(PathBuf::from("/Applications/Innioasis Updater.app"));
        if let Some(h) = dirs::home_dir() {
            c.push(h.join("Applications/Innioasis Updater.app"));
        }
    } else {
        if let Some(h) = dirs::home_dir() {
            c.push(h.join(".local/bin/innioasis-updater"));
            if let Ok(rd) = std::fs::read_dir(h.join(".local/opt/innioasis-updater")) {
                c.extend(rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage"))));
            }
        }
        if let Some(p) = std::env::var_os("PATH") {
            c.extend(std::env::split_paths(&p).map(|d| d.join("innioasis-updater")));
        }
    }
    c
}

pub fn find_updater(configured: Option<&str>) -> Option<PathBuf> {
    configured
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(|| updater_candidates().into_iter().find(|p| p.exists()))
}

/// Opens Updater CE with the package, which takes it straight to installing.
/// Without a package it just opens Updater CE.
pub fn launch(updater: &Path, package: Option<&Path>) -> Result<()> {
    if package.is_some_and(|p| !p.is_file()) {
        bail!("the firmware package is missing");
    }
    let mut cmd = if cfg!(target_os = "macos") && updater.extension().is_some_and(|e| e == "app") {
        let mut c = std::process::Command::new("open");
        c.arg("-a").arg(updater);
        c.args(package);
        c
    } else {
        let mut c = std::process::Command::new(updater);
        c.args(package);
        if let Some(dir) = updater.parent() {
            c.current_dir(dir);
        }
        c
    };
    cmd.spawn().map_err(|e| anyhow!("Couldn't start Innioasis Updater: {e}"))?;
    Ok(())
}

// ---- Installing from ryTunes ----------------------------------------------
//
// Updater CE has a headless installer (`--flash-cli`): given an unpacked
// package and its scatter file it brings the player up over USB with
// mtkclient and writes the partitions the scatter selects, printing
// [STEP]/[PROGRESS]/[LOG]/[RESULT] lines. ryTunes unpacks the package, picks
// the scatter the way Updater CE does and runs that, so the flashing itself
// is Updater CE's own proven code.

/// Unpacks a firmware zip next to it (once) and checks its SHA256SUMS.
pub fn unpack(zip_path: &Path) -> Result<PathBuf> {
    let dest = zip_path.with_extension("unpacked");
    let done = dest.join(".rytunes-unpacked");
    if done.is_file() {
        return Ok(dest);
    }
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::create_dir_all(&dest)?;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(zip_path)?).map_err(|_| anyhow!("the package isn't a zip file"))?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let Some(rel) = f.enclosed_name() else { continue };
        if f.is_dir() {
            continue;
        }
        let out = dest.join(rel);
        std::fs::create_dir_all(out.parent().unwrap_or(&dest))?;
        std::io::copy(&mut f, &mut std::fs::File::create(&out)?)?;
    }
    verify_sums(&dest)?;
    std::fs::write(&done, b"")?;
    Ok(dest)
}

/// Checks the files a SHA256SUMS lists, when the package has one.
fn verify_sums(dir: &Path) -> Result<()> {
    use sha2::{Digest, Sha256};
    let Some(sums) = walk(dir).into_iter().find(|p| p.file_name().is_some_and(|n| n == "SHA256SUMS")) else { return Ok(()) };
    let base = sums.parent().unwrap_or(dir).to_path_buf();
    for line in std::fs::read_to_string(&sums)?.lines() {
        let Some((hash, name)) = line.split_once("  ").or_else(|| line.split_once(" *")) else { continue };
        let rel = Path::new(name.trim());
        if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            continue;
        }
        let mut h = Sha256::new();
        let mut f = std::fs::File::open(base.join(rel)).map_err(|_| anyhow!("the package is missing {name}"))?;
        std::io::copy(&mut f, &mut h)?;
        if !format!("{:x}", h.finalize()).eq_ignore_ascii_case(hash.trim()) {
            bail!("{name} in the package is damaged (its checksum doesn't match); download it again");
        }
    }
    Ok(())
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            if p.is_dir() {
                if !name.starts_with('.') && !name.starts_with("__macosx") && !name.ends_with(".app") {
                    stack.push(p);
                }
            } else {
                out.push(p);
            }
        }
    }
    out
}

/// The scatter that decides the install, ranked as Updater CE ranks them: the
/// package's own `*_Android_scatter.txt`, then a keep-data variant, then any
/// other `*scatter*.txt`. Two equally good ones are an error.
pub fn find_scatter(dir: &Path, keep_data: bool) -> Result<PathBuf> {
    const PRESERVE: &[&str] = &["preserve", "keep_data", "keepdata", "nodata"];
    let scatters: Vec<PathBuf> = walk(dir)
        .into_iter()
        .filter(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).is_some_and(|n| n.contains("scatter") && n.ends_with(".txt")))
        .collect();
    let rank = |p: &PathBuf| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let preserve = PRESERVE.iter().any(|t| n.contains(t));
        match (n.ends_with("_android_scatter.txt"), preserve) {
            (true, false) => if keep_data { 1 } else { 0 },
            (_, true) => if keep_data { 0 } else { 1 },
            _ => 2,
        }
    };
    let best = scatters.iter().map(rank).min().ok_or_else(|| anyhow!("the package has no scatter file, so it can't be installed from here"))?;
    let top: Vec<&PathBuf> = scatters.iter().filter(|p| rank(p) == best).collect();
    if top.len() > 1 {
        bail!("the package holds more than one firmware ({}); install it with Innioasis Updater", top.iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy()).collect::<Vec<_>>().join(", "));
    }
    Ok(top[0].clone())
}

/// The chip a scatter file is for ("MT6582").
pub fn scatter_platform(scatter: &Path) -> String {
    std::fs::read_to_string(scatter)
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            let l = l.trim().trim_start_matches('-').trim();
            let v = l.strip_prefix("platform:").or_else(|| l.strip_prefix("platform :"))?;
            let v = v.trim().to_uppercase();
            v.starts_with("MT").then_some(v)
        })
        .unwrap_or_default()
}

/// The partitions a scatter writes.
pub fn scatter_partitions(scatter: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(scatter).unwrap_or_default();
    let mut out = vec![];
    let (mut name, mut file) = (String::new(), String::new());
    for line in text.lines() {
        let l = line.trim().trim_start_matches('-').trim();
        if let Some(v) = l.strip_prefix("partition_name:") {
            name = v.trim().to_string();
            file.clear();
        } else if let Some(v) = l.strip_prefix("file_name:") {
            file = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("is_download:") {
            if v.trim().eq_ignore_ascii_case("true") && !file.is_empty() && !file.eq_ignore_ascii_case("NONE") && !name.is_empty() {
                out.push(name.clone());
            }
        }
    }
    out
}

/// The program to run for the headless installer (inside the macOS app).
fn updater_program(updater: &Path) -> PathBuf {
    if updater.extension().is_some_and(|e| e == "app") {
        let dir = updater.join("Contents/MacOS");
        if let Some(exe) = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.is_file()) {
            return exe;
        }
    }
    updater.to_path_buf()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum FlashEvent {
    Step { text: String },
    Action { text: String },
    Progress { percent: f64 },
    Log { text: String },
}

static FLASHING: Mutex<Option<u32>> = Mutex::new(None);

/// Installs an unpacked package with Updater CE's headless installer. Blocks
/// until it finishes; the player must be switched off and plugged in (or be
/// plugged in once asked).
pub fn flash(updater: &Path, package_zip: &Path, model: &str, keep_data: bool, mut on: impl FnMut(FlashEvent)) -> Result<()> {
    use std::io::BufRead;
    if FLASHING.lock().is_some() {
        bail!("an install is already running");
    }
    on(FlashEvent::Step { text: "EXTRACTING".into() });
    let dir = unpack(package_zip)?;
    let scatter = find_scatter(&dir, keep_data)?;
    let platform = scatter_platform(&scatter);
    let parts = scatter_partitions(&scatter);
    if parts.is_empty() {
        bail!("the package's scatter file selects nothing to write");
    }
    on(FlashEvent::Log { text: format!("Writing {} with {}", parts.join(", "), scatter.file_name().unwrap_or_default().to_string_lossy()) });
    let program = updater_program(updater);
    let mut cmd = std::process::Command::new(&program);
    cmd.arg("--flash-cli").arg(&dir).arg(&scatter).arg(&platform).arg(package_zip).arg(model.to_uppercase());
    if keep_data {
        cmd.arg("--keep-data");
    }
    if let Some(d) = program.parent() {
        cmd.current_dir(d);
    }
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| anyhow!("Couldn't start Innioasis Updater's installer: {e}"))?;
    *FLASHING.lock() = Some(child.id());
    // Errors go to stderr; keep the last few for the message.
    let stderr = child.stderr.take();
    let tail = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
    let t2 = tail.clone();
    let errs = std::thread::spawn(move || {
        if let Some(e) = stderr {
            for line in std::io::BufReader::new(e).lines().map_while(|l| l.ok()) {
                let mut t = t2.lock();
                t.push(line);
                if t.len() > 8 {
                    t.remove(0);
                }
            }
        }
    });
    let mut result: Option<(bool, String)> = None;
    if let Some(out) = child.stdout.take() {
        for line in std::io::BufReader::new(out).lines().map_while(|l| l.ok()) {
            let line = line.trim_end();
            if let Some(v) = line.strip_prefix("[PROGRESS] ") {
                if let Ok(p) = v.trim().parse::<f64>() {
                    on(FlashEvent::Progress { percent: p.clamp(0.0, 100.0) });
                }
            } else if let Some(v) = line.strip_prefix("[STEP] ") {
                on(FlashEvent::Step { text: v.to_string() });
            } else if let Some(v) = line.strip_prefix("[ACTION] ") {
                on(FlashEvent::Action { text: v.to_string() });
            } else if let Some(v) = line.strip_prefix("[RESULT] ") {
                let (ok, msg) = v.split_once(' ').unwrap_or((v, ""));
                result = Some((ok.trim() == "1", msg.trim().to_string()));
            } else if let Some(v) = line.strip_prefix("[LOG] ") {
                on(FlashEvent::Log { text: v.to_string() });
            } else if !line.is_empty() && !line.starts_with('[') {
                on(FlashEvent::Log { text: line.to_string() });
            }
        }
    }
    let status = child.wait();
    let _ = errs.join();
    *FLASHING.lock() = None;
    match result {
        Some((true, _)) => Ok(()),
        Some((false, msg)) => bail!("{}", flash_error(&msg)),
        None => {
            let detail = tail.lock().join(" ");
            bail!(
                "the installer stopped without a result ({}){}",
                status.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string()),
                if detail.is_empty() { String::new() } else { format!(": {detail}") }
            )
        }
    }
}

/// Stops a running install (only while it is still waiting for the player is
/// this safe; the panel says so).
pub fn cancel_flash() {
    if let Some(pid) = *FLASHING.lock() {
        #[cfg(unix)]
        let _ = std::process::Command::new("kill").arg("-TERM").arg(pid.to_string()).status();
        #[cfg(windows)]
        let _ = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).status();
    }
}

fn flash_error(code: &str) -> String {
    match code {
        "USER_CANCELLED" => "the install was stopped".into(),
        c if c.contains("NO_DEVICE") || c.contains("TIMEOUT") => "the player wasn't found. Switch it off, then plug it in while the install waits".into(),
        "" => "the install failed".into(),
        c => format!("the install failed ({c})"),
    }
}

/// Where Y2 Reborn gets its Wi-Fi and Bluetooth files: system.img from the
/// stock Y2 package 3.2.0-fm (the only version it accepts).
pub const REBORN_RADIO_URL: &str = "https://github.com/y1-community/y1-stock-rom/releases/download/3.2.0-fm/rom_y2.zip";

/// Downloads the stock package Reborn needs and takes system.img out of it.
pub fn reborn_radio_firmware(mut progress: impl FnMut(u64, u64)) -> Result<PathBuf> {
    let url = std::env::var("RYTUNES_REBORN_RADIO_URL").ok().filter(|_| cfg!(debug_assertions)).unwrap_or_else(|| REBORN_RADIO_URL.to_string());
    let zip = download(&url, "Original Software", "3.2.0-fm", "rom_y2.zip", 0, &mut progress)?;
    let out = zip.with_file_name("system.img");
    if out.is_file() {
        return Ok(out);
    }
    let mut z = zip::ZipArchive::new(std::fs::File::open(&zip)?)?;
    let name = (0..z.len())
        .filter_map(|i| z.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
        .find(|n| n.rsplit('/').next().is_some_and(|b| b.eq_ignore_ascii_case("system.img")))
        .ok_or_else(|| anyhow!("system.img isn't in the stock package"))?;
    let part = out.with_extension("img.part");
    std::io::copy(&mut z.by_name(&name)?, &mut std::fs::File::create(&part)?)?;
    std::fs::rename(&part, &out)?;
    Ok(out)
}

/// How copying the Wi-Fi and Bluetooth files went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RadioOutcome {
    /// Reborn took the file (it deletes it once the firmware is installed).
    Installed,
    /// Copied; Reborn hadn't taken it yet when we stopped watching.
    Copied,
}

/// Opens the Y2 running Reborn over MTP. On a Mac, the system's camera service
/// (ptpcamerad) grabs MTP players as they connect; it's stopped for a moment so
/// ryTunes can open the player (macOS starts it again by itself).
async fn open_reborn_mtp() -> Result<mtp_rs::mtp::MtpDevice> {
    use mtp_rs::mtp::MtpDevice;
    let info = MtpDevice::list_devices_with_known(&[REBORN])
        .map_err(|e| anyhow!("couldn't look for the player: {e}"))?
        .into_iter()
        .find(|d| (d.vendor_id, d.product_id) == REBORN)
        .ok_or_else(|| anyhow!("the player isn't connected. Turn it on, let Reborn start, then plug it in"))?;
    let mut last = None;
    for attempt in 0..8 {
        match MtpDevice::open_by_location(info.location_id).await {
            Ok(d) => return Ok(d),
            Err(e) if e.is_exclusive_access() && cfg!(target_os = "macos") => {
                if attempt == 0 {
                    log::info!("innioasis: macOS's camera service has the player; stopping it for a moment");
                }
                let _ = std::process::Command::new("pkill").args(["-x", "ptpcamerad"]).status();
                last = Some(e);
                futures_timer::Delay::new(std::time::Duration::from_millis(400)).await;
            }
            Err(e) => {
                last = Some(e);
                futures_timer::Delay::new(std::time::Duration::from_millis(800)).await;
            }
        }
    }
    let e = last.map(|e| e.to_string()).unwrap_or_default();
    if cfg!(target_os = "macos") {
        bail!("another app is using the player ({e}). Quit OpenMTP or Android File Transfer if they're open, then try again");
    }
    bail!("couldn't open the player ({e})")
}

/// Copies system.img into Firmware/ on the Y2's Internal Storage over MTP,
/// as Reborn wants for its Wi-Fi and Bluetooth, then watches for Reborn to take
/// it (up to two minutes). `progress` gets bytes sent and the total.
pub async fn push_radio_firmware(img: &Path, progress: impl FnMut(u64, u64) + Send) -> Result<RadioOutcome> {
    std::fs::metadata(img).map_err(|e| anyhow!("system.img is missing ({e})"))?;
    let dev = open_reborn_mtp().await?;
    push_radio_to(&dev, img, Duration::from_secs(120), progress).await
}

/// The copy itself, to an open player; then up to `watch` for Reborn to take it.
async fn push_radio_to(dev: &mtp_rs::mtp::MtpDevice, img: &Path, watch: Duration, mut progress: impl FnMut(u64, u64) + Send) -> Result<RadioOutcome> {
    use std::io::Read;
    use std::ops::ControlFlow;
    let size = std::fs::metadata(img).map_err(|e| anyhow!("system.img is missing ({e})"))?.len();
    let storages = dev.storages().await.map_err(|e| anyhow!("couldn't read the player's storage: {e}"))?;
    // Internal Storage, not the SD card.
    let storage = storages
        .iter()
        .find(|s| s.info().description.to_lowercase().contains("internal"))
        .or_else(|| storages.first())
        .ok_or_else(|| anyhow!("the player shows no storage yet. Wait for \"Setting up storage\" to finish, restart it, then try again"))?;
    let root = storage.list_objects(None).await.map_err(|e| anyhow!("couldn't list the player's files: {e}"))?;
    let folder = match root.iter().find(|o| o.is_folder() && o.filename.eq_ignore_ascii_case("Firmware")) {
        Some(f) => f.handle,
        None => storage.create_folder(None, "Firmware").await.map_err(|e| anyhow!("couldn't make the Firmware folder: {e}"))?,
    };
    // A half-copied file from an earlier try would stop Reborn reading it.
    for o in storage.list_objects(Some(folder)).await.unwrap_or_default() {
        if !o.is_folder() && o.filename.eq_ignore_ascii_case("system.img") {
            let _ = storage.delete(o.handle).await;
        }
    }
    let mut file = std::fs::File::open(img)?;
    let chunks = futures::stream::poll_fn(move |_| {
        let mut buf = vec![0u8; 1 << 20];
        std::task::Poll::Ready(match file.read(&mut buf) {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some(Ok(bytes::Bytes::from(buf)))
            }
            Err(e) => Some(Err(e)),
        })
    });
    storage
        .upload_with_progress(Some(folder), mtp_rs::NewObjectInfo::file("system.img", size), Box::pin(chunks), |p| {
            progress(p.bytes_transferred, size);
            ControlFlow::Continue(())
        })
        .await
        .map_err(|e| anyhow!("copying stopped partway: {e}"))?;
    log::info!("innioasis: copied system.img to the player's Firmware folder");
    // Reborn installs the firmware and deletes the file, usually in 10–20 s.
    let until = Instant::now() + watch;
    while Instant::now() < until {
        futures_timer::Delay::new(Duration::from_millis(if watch < Duration::from_secs(30) { 300 } else { 3000 })).await;
        match storage.list_objects(Some(folder)).await {
            Ok(items) if !items.iter().any(|o| o.filename.eq_ignore_ascii_case("system.img")) => return Ok(RadioOutcome::Installed),
            Ok(_) => {}
            // The player busy or reconnecting: keep looking.
            Err(_) => {}
        }
    }
    Ok(RadioOutcome::Copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Copies to a virtual player's Internal Storage, makes the Firmware
    /// folder, replaces a half-copied file, and sees a stand-in Reborn take it.
    #[test]
    fn copies_radio_firmware_over_mtp() {
        use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
        let dir = tempfile::tempdir().unwrap();
        let (card, internal) = (dir.path().join("card"), dir.path().join("internal"));
        std::fs::create_dir_all(&card).unwrap();
        std::fs::create_dir_all(internal.join("Music")).unwrap();
        let img = dir.path().join("system.img");
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&img, &data).unwrap();
        let config = VirtualDeviceConfig {
            storages: vec![
                VirtualStorageConfig { description: "SD card".into(), capacity: 1 << 30, backing_dir: card.clone(), read_only: false },
                VirtualStorageConfig { description: "Internal Storage".into(), capacity: 1 << 30, backing_dir: internal.clone(), read_only: false },
            ],
            ..Default::default()
        };
        // Reborn: takes system.img once it's all there.
        let target = internal.join("Firmware").join("system.img");
        let (t2, want) = (target.clone(), data.len() as u64);
        let reborn = std::thread::spawn(move || {
            for _ in 0..400 {
                if std::fs::metadata(&t2).map(|m| m.len() == want).unwrap_or(false) {
                    let got = std::fs::read(&t2).unwrap();
                    std::fs::remove_file(&t2).unwrap();
                    return Some(got);
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            None
        });
        let mut seen = 0;
        let outcome = tauri::async_runtime::block_on(async {
            let dev = mtp_rs::mtp::MtpDevice::builder().open_virtual(config).await.unwrap();
            push_radio_to(&dev, &img, Duration::from_secs(8), |done, _| seen = done).await.unwrap()
        });
        assert_eq!(outcome, RadioOutcome::Installed);
        assert_eq!(reborn.join().unwrap().as_deref(), Some(&data[..]), "the whole file arrived intact");
        assert_eq!(seen, data.len() as u64);
        assert!(!card.join("Firmware").exists(), "not on the SD card");
    }

    const XML: &str = r#"<?xml version="1.0"?><slidia>
      <!-- <package name="Hidden" repo="x/hidden" device="Y2" type="img" /> -->
      <package name="Original Software" repo="y1-community/y1-stock-rom" device="Y2" type="img" />
      <package name="Original Software" repo="y1-community/y1-stock-rom" device="Y1" type="img" />
      <package name="Multi" repo="a/multi" devices="Y1,Timmkoo/Q3, y2" package_name_Y2="multi_y2.zip" type="img" PMT_format_needed="true" />
      <package name="App" repo="a/app" device="Y2" type="apk" />
    </slidia>"#;

    #[test]
    fn reads_the_catalogue() {
        let e = parse_manifest(XML).unwrap();
        let y2: Vec<_> = e.iter().filter(|e| e.models().contains(&"Y2".to_string()) && e.get("type") == Some("img")).collect();
        assert_eq!(y2.len(), 2, "the commented-out and apk entries are skipped");
        assert_eq!(y2[0].package_file("Y2"), "rom_y2.zip");
        assert_eq!(y2[1].package_file("Y2"), "multi_y2.zip");
        assert_eq!(e[1].package_file("Y1"), "rom.zip");
        assert!(e[2].models().contains(&"Q3".to_string()));
        assert!(blocked(&[vec!["Rockbox".into(), "y2".into(), "".into(), "v1".into()]], "Rockbox", "a/b", "Y2", "v1"));
        assert!(!blocked(&[vec!["Rockbox".into(), "y1".into(), "".into(), "v1".into()]], "Rockbox", "a/b", "Y2", "v1"));
        assert_eq!(plain_notes("Hi <b>there</b>\r\n![img](https://x/y.png)ok"), "Hi there\nok");
    }
}

#[cfg(test)]
mod live {
    use super::*;
    /// Reads the real catalogue (network): `cargo test innioasis_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn innioasis_live() {
        for p in super::catalogue("Y2", true).unwrap() {
            let r = p.releases.first();
            println!("{:<22} {:<10} {:<34} {} {:?}", p.name, if p.official { "official" } else { "community" }, p.repo, r.map(|r| format!("{} ({}) {} {}MB", r.tag, &r.published[..10.min(r.published.len())], r.asset, r.size / 1_000_000)).unwrap_or_default(), p.error);
        }
    }

    #[test]
    fn picks_the_scatter_updater_ce_would() {
        let d = std::env::temp_dir().join("rytunes-scatter-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        let scatter = "############\n- general: MTK_PLATFORM_CFG\n  info:\n    - platform: MT6582\n- partition_index: SYS6\n  partition_name: BOOTIMG\n  file_name: BOOTIMG.img\n  is_download: true\n- partition_index: SYS7\n  partition_name: RECOVERY\n  file_name: RECOVERY.img\n  is_download: true\n- partition_index: SYS8\n  partition_name: SECCFG\n  file_name: NONE\n  is_download: false\n- partition_index: SYS9\n  partition_name: USRDATA\n  file_name: Y2DATA.img\n  is_download: true\n";
        std::fs::write(d.join("sub/MT6582_Android_scatter.txt"), scatter).unwrap();
        std::fs::write(d.join("sub/MT6582_preserve_data_scatter.txt"), scatter.replace("Y2DATA.img\n  is_download: true", "Y2DATA.img\n  is_download: false")).unwrap();
        let s = find_scatter(&d, false).unwrap();
        assert!(s.ends_with("MT6582_Android_scatter.txt"));
        assert!(find_scatter(&d, true).unwrap().ends_with("MT6582_preserve_data_scatter.txt"));
        assert_eq!(scatter_platform(&s), "MT6582");
        assert_eq!(scatter_partitions(&s), vec!["BOOTIMG", "RECOVERY", "USRDATA"]);
        std::fs::write(d.join("other_scatter_two_Android_scatter.txt"), scatter).unwrap();
        assert!(find_scatter(&d, false).is_err(), "two firmwares in one package");
    }

    /// The real Y2 Reborn package (RYTUNES_REBORN_ZIP=…-first-install.zip):
    /// checksums verify, and the full-install scatter writes exactly the four
    /// rows its install guide lists.
    #[test]
    #[ignore]
    fn real_reborn_package() {
        let zip = PathBuf::from(std::env::var("RYTUNES_REBORN_ZIP").unwrap());
        let dir = unpack(&zip).unwrap();
        let s = find_scatter(&dir, false).unwrap();
        println!("{}", s.display());
        assert_eq!(scatter_platform(&s), "MT6582");
        assert_eq!(scatter_partitions(&s), vec!["BOOTIMG", "RECOVERY", "ANDROID", "USRDATA"]);
        let keep = find_scatter(&dir, true).unwrap();
        assert_eq!(scatter_partitions(&keep), vec!["BOOTIMG", "ANDROID"]);
    }

    #[test]
    fn finds_rebornss_own_package_name() {
        let names = ["SHA256SUMS", "Y2Linux-1.0.0-beta.9.3.71-first-install.zip", "Y2Linux-1.0.0-beta.9.3.71-sources-buildroot-legal-info.tar", "Y2Linux-sources-third-party-8b306cd5181e.tar"];
        let zips: Vec<&str> = names.iter().copied().filter(|n| {
            let n = n.to_lowercase();
            n.ends_with(".zip") && !["update", "ota", "sources", "theme", "skin", "portable"].iter().any(|w| n.contains(w))
        }).collect();
        assert_eq!(zips, vec!["Y2Linux-1.0.0-beta.9.3.71-first-install.zip"]);
    }
}
