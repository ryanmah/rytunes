//! Signing in to YouTube Music with the browser session's cookies.
//!
//! Google doesn't allow its sign-in page inside apps, so ryTunes borrows the
//! session from a browser where the person is signed in (exported by
//! yt-dlp) or from a cookies.txt file they export. The cookies are kept in
//! ryTunes' data folder and deleted on sign-out.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{anyhow, bail, Result};
use parking_lot::Mutex;
use sha1::{Digest, Sha1};

const ORIGIN: &str = "https://music.youtube.com";

#[derive(Debug, Clone, PartialEq)]
pub struct Cookie {
    pub domain: String,
    pub name: String,
    pub value: String,
}

/// Cookies from a Netscape cookies.txt (what yt-dlp and browser extensions write).
pub fn parse_netscape(text: &str) -> Vec<Cookie> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    text.lines()
        .filter_map(|line| {
            // "#HttpOnly_" prefixed lines are real cookies; other # lines are comments.
            let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
            if line.starts_with('#') || line.trim().is_empty() {
                return None;
            }
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 7 {
                return None;
            }
            let expires: u64 = f[4].parse().unwrap_or(0);
            if expires != 0 && expires < now {
                return None;
            }
            Some(Cookie { domain: f[0].trim_start_matches('.').to_lowercase(), name: f[5].to_string(), value: f[6].trim_end().to_string() })
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct Auth {
    cookie_header: String,
    sapisid: String,
    p1: Option<String>,
    p3: Option<String>,
}

impl Auth {
    /// The signed-in session in `cookies`, if there is one.
    pub fn from_cookies(cookies: &[Cookie]) -> Option<Auth> {
        let yt: Vec<&Cookie> = cookies.iter().filter(|c| c.domain == "youtube.com" || c.domain.ends_with(".youtube.com")).collect();
        let get = |n: &str| yt.iter().find(|c| c.name == n).map(|c| c.value.clone());
        let p3 = get("__Secure-3PAPISID");
        let sapisid = get("SAPISID").or_else(|| p3.clone())?;
        // Without a session id cookie the account isn't really signed in.
        if get("SID").is_none() && get("__Secure-3PSID").is_none() && get("__Secure-1PSID").is_none() {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        let cookie_header = yt.iter().filter(|c| seen.insert(c.name.clone())).map(|c| format!("{}={}", c.name, c.value)).collect::<Vec<_>>().join("; ");
        Some(Auth { cookie_header, sapisid, p1: get("__Secure-1PAPISID"), p3 })
    }

    pub fn load(path: &Path) -> Option<Auth> {
        Self::from_cookies(&parse_netscape(&std::fs::read_to_string(path).ok()?))
    }

    pub fn cookie_header(&self) -> &str {
        &self.cookie_header
    }

    /// The Authorization header YouTube's web client sends: a SHA-1 of the
    /// time, the APISID cookie and the origin, for each APISID cookie it has.
    pub fn authorization(&self, now: u64) -> String {
        let hash = |id: &str| {
            let digest = Sha1::digest(format!("{now} {id} {ORIGIN}").as_bytes());
            format!("{now}_{digest:x}")
        };
        let mut parts = vec![format!("SAPISIDHASH {}", hash(&self.sapisid))];
        if let Some(p1) = &self.p1 {
            parts.push(format!("SAPISID1PHASH {}", hash(p1)));
        }
        if let Some(p3) = &self.p3 {
            parts.push(format!("SAPISID3PHASH {}", hash(p3)));
        }
        parts.join(" ")
    }
}

/// Where the signed-in session lives, shared with yt-dlp runs.
static COOKIE_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
static RUN: AtomicU64 = AtomicU64::new(0);

pub fn has_session() -> bool {
    COOKIE_FILE.lock().as_ref().is_some_and(|p| p.exists())
}

pub fn set_cookie_file(path: Option<PathBuf>) {
    *COOKIE_FILE.lock() = path;
}

/// A private copy of the session for one yt-dlp run (yt-dlp writes its
/// cookies back on exit, and runs overlap).
pub fn cookie_copy_for_run() -> Option<PathBuf> {
    let src = COOKIE_FILE.lock().clone()?;
    if !src.exists() {
        return None;
    }
    let dir = src.parent()?.join("cookie-runs");
    std::fs::create_dir_all(&dir).ok()?;
    let dst = dir.join(format!("{}-{}.txt", std::process::id(), RUN.fetch_add(1, Ordering::Relaxed)));
    std::fs::copy(&src, &dst).ok()?;
    restrict(&dst);
    Some(dst)
}

/// Clears copies left by earlier runs.
pub fn clean_run_copies(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(data_dir.join("cookie-runs"));
}

/// Owner-only permissions where the platform has them.
pub fn restrict(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Checks a cookies.txt the person picked and stores it as the session.
pub fn import_file(from: &Path, to: &Path) -> Result<()> {
    let text = std::fs::read_to_string(from).map_err(|e| anyhow!("Couldn't read that file: {e}"))?;
    if Auth::from_cookies(&parse_netscape(&text)).is_none() {
        bail!("That file doesn't hold a signed-in YouTube session. Export cookies while signed in to music.youtube.com (Netscape cookies.txt format).");
    }
    // Keep only YouTube and Google cookies.
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| {
            let d = l.strip_prefix("#HttpOnly_").unwrap_or(l).split('\t').next().unwrap_or("").trim_start_matches('.').to_lowercase();
            l.starts_with("# Netscape") || d.ends_with("youtube.com") || d.ends_with("google.com")
        })
        .collect();
    std::fs::write(to, kept.join("\n") + "\n")?;
    restrict(to);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "# Netscape HTTP Cookie File\n\
        .youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\tabc123\n\
        #HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tsid1\n\
        .youtube.com\tTRUE\t/\tTRUE\t0\t__Secure-3PAPISID\tp3val\n\
        .youtube.com\tTRUE\t/\tTRUE\t1000\tOLD\texpired\n\
        .example.com\tTRUE\t/\tTRUE\t0\tSAPISID\tnope\n";

    #[test]
    fn reads_session_and_signs() {
        let c = parse_netscape(FILE);
        assert!(c.iter().all(|c| c.name != "OLD"), "expired cookies are dropped");
        let a = Auth::from_cookies(&c).unwrap();
        assert_eq!(a.cookie_header(), "SAPISID=abc123; SID=sid1; __Secure-3PAPISID=p3val");
        // sha1("1700000000 abc123 https://music.youtube.com")
        let h = a.authorization(1_700_000_000);
        assert!(h.starts_with("SAPISIDHASH 1700000000_"));
        assert!(h.contains(" SAPISID3PHASH 1700000000_"));
        let expected = format!("{:x}", Sha1::digest(b"1700000000 abc123 https://music.youtube.com"));
        assert!(h.contains(&expected));
    }

    #[test]
    fn rejects_signed_out_files() {
        assert!(Auth::from_cookies(&parse_netscape(".youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\tx\n")).is_none(), "no session id");
        assert!(Auth::from_cookies(&parse_netscape(".example.com\tTRUE\t/\tTRUE\t0\tSAPISID\tx\n")).is_none());
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.txt");
        std::fs::write(&bad, "nothing").unwrap();
        assert!(import_file(&bad, &dir.path().join("out.txt")).is_err());
        let good = dir.path().join("good.txt");
        std::fs::write(&good, format!("{FILE}.google.com\tTRUE\t/\tTRUE\t0\tNID\tg\n.facebook.com\tTRUE\t/\tTRUE\t0\tc_user\tz\n")).unwrap();
        let out = dir.path().join("out.txt");
        import_file(&good, &out).unwrap();
        let kept = std::fs::read_to_string(&out).unwrap();
        assert!(kept.contains("SAPISID") && kept.contains("NID") && !kept.contains("facebook"));
    }
}
