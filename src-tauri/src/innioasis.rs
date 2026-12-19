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
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION"), " (+https://github.com/ryanmah/strawberry)"))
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
}

pub fn detect() -> Detected {
    use nusb::MaybeFuture;
    if cfg!(debug_assertions) {
        if let Ok(s) = std::env::var("RYTUNES_INNIOASIS_FAKE") {
            return Detected { state: s, usb: "0E8D:2000".into(), product: "MT65xx Preloader".into() };
        }
    }
    let Ok(list) = nusb::list_devices().wait() else { return Detected { state: "none".into(), ..Default::default() } };
    let mut found: Option<Detected> = None;
    for d in list.filter(|d| d.vendor_id() == MEDIATEK) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
    /// Reads the real catalogue (network): `cargo test innioasis_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn innioasis_live() {
        for p in super::catalogue("Y2", true).unwrap() {
            let r = p.releases.first();
            println!("{:<22} {:<10} {:<34} {} {:?}", p.name, if p.official { "official" } else { "community" }, p.repo, r.map(|r| format!("{} ({}) {} {}MB", r.tag, &r.published[..10.min(r.published.len())], r.asset, r.size / 1_000_000)).unwrap_or_default(), p.error);
        }
    }
}
