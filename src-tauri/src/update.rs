//! "Update ryTunes" in Settings: finds the newest `rust-build-N` release on
//! GitHub, downloads this platform's installer (checking GitHub's SHA-256
//! digest), and installs it.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

const REPO: &str = "ryanmah/rytunes";
const TAG_PREFIX: &str = "rust-build-";

/// This app's build number, stamped by CI (`RYTUNES_BUILD`); none for local builds.
pub fn current_build() -> Option<u32> {
    option_env!("RYTUNES_BUILD").and_then(|b| b.parse().ok())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub build: u32,
    pub tag: String,
    pub name: String,
    pub notes: String,
    pub published: String,
    pub page: String,
    pub asset: Option<Asset>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex SHA-256 from GitHub, when it provides one.
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub current: Option<u32>,
    pub latest: Option<Release>,
    pub available: bool,
    /// Why GitHub couldn't be checked, if it couldn't.
    pub error: Option<String>,
    /// How this platform installs: "installer", "appimage", "deb", "dmg" (Apple
    /// silicon) or "dmg-x64" (Intel Macs).
    pub method: &'static str,
}

/// What kind of file this install updates from.
pub fn method() -> &'static str {
    if cfg!(target_os = "windows") {
        "installer"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "x86_64") {
            "dmg-x64"
        } else {
            "dmg"
        }
    } else if std::env::var_os("APPIMAGE").is_some() {
        "appimage"
    } else {
        "deb"
    }
}

fn wants(method: &str, name: &str) -> bool {
    let n = name.to_lowercase();
    match method {
        "installer" => n.ends_with("-setup.exe"),
        // Each Mac takes the installer built for its chip.
        "dmg" => n.ends_with("_aarch64.dmg"),
        "dmg-x64" => n.ends_with("_x64.dmg"),
        "appimage" => n.ends_with(".appimage"),
        _ => n.ends_with(".deb"),
    }
}

/// The newest ryTunes build in a GitHub `/releases` listing.
pub fn newest(releases: &Value, method: &str) -> Option<Release> {
    releases
        .as_array()?
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let build: u32 = tag.strip_prefix(TAG_PREFIX)?.parse().ok()?;
            let asset = r["assets"].as_array().and_then(|a| {
                a.iter().find(|x| x["name"].as_str().is_some_and(|n| wants(method, n))).map(|x| Asset {
                    name: x["name"].as_str().unwrap_or_default().to_string(),
                    url: x["browser_download_url"].as_str().unwrap_or_default().to_string(),
                    size: x["size"].as_u64().unwrap_or(0),
                    sha256: x["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|d| d.to_lowercase()),
                })
            });
            Some(Release {
                build,
                tag: tag.to_string(),
                name: r["name"].as_str().unwrap_or(tag).to_string(),
                notes: r["body"].as_str().unwrap_or_default().trim().to_string(),
                published: r["published_at"].as_str().unwrap_or_default().to_string(),
                page: r["html_url"].as_str().unwrap_or_default().to_string(),
                asset,
            })
        })
        // A build without this platform's file yet (still building) doesn't count.
        .filter(|r| r.asset.is_some())
        .max_by_key(|r| r.build)
}

fn http() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
}

fn releases_url() -> String {
    // Debug builds can point at a stand-in for GitHub (testing the install flow).
    if cfg!(debug_assertions) {
        if let Ok(u) = std::env::var("RYTUNES_UPDATE_API") {
            return u;
        }
    }
    format!("https://api.github.com/repos/{REPO}/releases?per_page=30")
}

/// Never fails: a GitHub problem comes back in `error`.
pub fn check() -> UpdateCheck {
    let method = method();
    let current = current_build();
    match fetch_releases() {
        Ok(list) => {
            let latest = newest(&list, method);
            let available = match (&latest, current) {
                (Some(l), Some(c)) => l.build > c,
                (Some(_), None) => true, // a local build: any release counts as newer
                _ => false,
            };
            UpdateCheck { current, latest, available, error: None, method }
        }
        Err(e) => UpdateCheck { current, latest: None, available: false, error: Some(e), method },
    }
}

fn fetch_releases() -> Result<Value, String> {
    http()?
        .get(releases_url())
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|e| format!("Couldn't reach GitHub: {e}"))
}

/// Downloads the file, reporting (done, total), and checks its digest.
pub fn download(asset: &Asset, dir: &Path, progress: impl Fn(u64, u64)) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(&asset.name);
    let part = dir.join(format!("{}.part", asset.name));
    let mut resp = http()?
        .get(&asset.url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Download failed: {e}"))?;
    let total = resp.content_length().unwrap_or(asset.size);
    let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    let mut last = std::time::Instant::now();
    loop {
        let n = resp.read(&mut buf).map_err(|e| format!("Download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        hash.update(&buf[..n]);
        done += n as u64;
        if last.elapsed() > Duration::from_millis(150) {
            progress(done, total);
            last = std::time::Instant::now();
        }
    }
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    progress(done, total);
    if total > 0 && done != total {
        let _ = std::fs::remove_file(&part);
        return Err("The download was cut short. Try again.".into());
    }
    if let Some(want) = &asset.sha256 {
        let got = format!("{:x}", hash.finalize());
        if &got != want {
            let _ = std::fs::remove_file(&part);
            return Err("The downloaded file doesn't match GitHub's checksum, so it wasn't installed. Try again.".into());
        }
    }
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Starts installing. Returns true when ryTunes should quit (the installer or
/// the new copy takes over), false when the user finishes it (macOS disk image).
pub fn install(file: &Path, method: &str) -> Result<bool, String> {
    use std::process::Command;
    match method {
        // Passive install with a progress bar; it closes ryTunes and (/R) restarts it.
        "installer" => Command::new(file).args(["/P", "/R"]).spawn().map(|_| true).map_err(|e| format!("Couldn't start the installer: {e}")),
        "appimage" => {
            let target = PathBuf::from(std::env::var_os("APPIMAGE").ok_or("Not running from an AppImage")?);
            let staged = target.with_extension("new");
            std::fs::copy(file, &staged).map_err(|e| format!("Couldn't write next to {}: {e}", target.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
            }
            std::fs::rename(&staged, &target).map_err(|e| e.to_string())?;
            Command::new(&target).spawn().map_err(|e| e.to_string())?;
            Ok(true)
        }
        "deb" => {
            // Asks for the password with the desktop's own prompt.
            let ok = Command::new("pkexec").args(["apt-get", "install", "-y", "--allow-downgrades"]).arg(file).status().map(|s| s.success()).unwrap_or(false);
            if ok {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                Command::new(exe).spawn().map_err(|e| e.to_string())?;
                return Ok(true);
            }
            // No pkexec or cancelled: hand the package to the software installer.
            Command::new("xdg-open").arg(file).spawn().map(|_| false).map_err(|e| format!("Couldn't open the package: {e}"))
        }
        _ => Command::new("open").arg(file).spawn().map(|_| false).map_err(|e| format!("Couldn't open the disk image: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn listing() -> Value {
        json!([
            {"tag_name": "rust-build-21", "draft": false, "name": "ryTunes build 21", "body": "Still building", "html_url": "u21", "published_at": "2026-12-18T09:00:00Z",
             "assets": [{"name": "ryTunes_0.1.0_amd64.deb", "browser_download_url": "d21", "size": 1}]},
            {"tag_name": "rust-build-20", "draft": false, "name": "ryTunes build 20", "body": "Updater\n", "html_url": "u20", "published_at": "2026-12-18T08:00:00Z",
             "assets": [
                {"name": "ryTunes_0.1.0_x64-setup.exe", "browser_download_url": "w20", "size": 5, "digest": "sha256:ABC"},
                {"name": "ryTunes_0.1.0_amd64.deb", "browser_download_url": "d20", "size": 4}]},
            {"tag_name": "build-11", "draft": false, "assets": [{"name": "ryTunes-setup.exe", "browser_download_url": "x"}]},
            {"tag_name": "rust-build-99", "draft": true, "assets": [{"name": "ryTunes_0.1.0_x64-setup.exe", "browser_download_url": "x"}]}
        ])
    }

    #[test]
    fn picks_newest_build_with_this_platforms_file() {
        let w = newest(&listing(), "installer").unwrap();
        assert_eq!((w.build, w.notes.as_str()), (20, "Updater"), "skips drafts, C++ builds and builds without an installer");
        let a = w.asset.unwrap();
        assert_eq!((a.url.as_str(), a.sha256.as_deref()), ("w20", Some("abc")));
        assert_eq!(newest(&listing(), "deb").unwrap().build, 21);
        assert!(newest(&listing(), "dmg").is_none());
    }

    #[test]
    fn each_mac_gets_its_own_installer() {
        let l = json!([{"tag_name": "rust-build-60", "draft": false, "assets": [
            {"name": "ryTunes_0.1.60_aarch64.dmg", "browser_download_url": "arm"},
            {"name": "ryTunes_0.1.60_x64.dmg", "browser_download_url": "intel"}]}]);
        assert_eq!(newest(&l, "dmg").unwrap().asset.unwrap().url, "arm");
        assert_eq!(newest(&l, "dmg-x64").unwrap().asset.unwrap().url, "intel");
    }

    #[test]
    fn download_checks_the_digest() {
        use std::io::{BufRead, BufReader};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in server.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                while r.read_line(&mut line).map(|n| n > 2).unwrap_or(false) {
                    line.clear();
                }
                let mut s = s;
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let good = Asset {
            name: "a.deb".into(),
            url: format!("http://{addr}/a"),
            size: 5,
            sha256: Some("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".into()),
        };
        let p = download(&good, dir.path(), |_, _| {}).unwrap();
        assert_eq!(std::fs::read(p).unwrap(), b"hello");
        let bad = Asset { sha256: Some("00".into()), name: "b.deb".into(), ..good };
        assert!(download(&bad, dir.path(), |_, _| {}).unwrap_err().contains("checksum"));
        assert!(!dir.path().join("b.deb").exists() && !dir.path().join("b.deb.part").exists());
    }
}
