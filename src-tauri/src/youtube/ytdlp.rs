//! Finding and running yt-dlp (plus ffmpeg and a JavaScript runtime, which
//! yt-dlp needs for YouTube's player challenge).

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Where ryTunes installs yt-dlp, Deno and ffmpeg itself (Set up ryTunes):
/// its data folder's "tools". Always searched.
pub fn tools_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("com.ryanmah.rytunes").join("tools"))
}

/// Places GUI apps often miss because they don't get the shell's PATH.
fn extra_dirs() -> Vec<PathBuf> {
    let mut v = vec![];
    v.extend(tools_dir());
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            v.push(d.to_path_buf());
        }
    }
    if let Some(home) = dirs::home_dir() {
        if cfg!(target_os = "macos") {
            v.push("/opt/homebrew/bin".into());
            v.push("/usr/local/bin".into());
            // Homebrew's own folders (if a formula isn't linked) and MacPorts.
            for f in ["deno", "node", "ffmpeg", "yt-dlp"] {
                v.push(format!("/opt/homebrew/opt/{f}/bin").into());
                v.push(format!("/usr/local/opt/{f}/bin").into());
            }
            v.push("/opt/local/bin".into());
            for py in ["3.13", "3.12", "3.11"] {
                v.push(home.join(format!("Library/Python/{py}/bin")));
            }
        }
        if cfg!(unix) {
            v.push(home.join(".local/bin"));
        }
        if cfg!(windows) {
            v.push(home.join("AppData/Local/Microsoft/WinGet/Links"));
            v.push(home.join("scoop/shims"));
        }
        v.push(home.join(".deno/bin"));
        v.push(home.join(".bun/bin"));
        v.push(home.join(".volta/bin"));
        // nvm: the newest Node it has.
        if let Ok(rd) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            let mut nodes: Vec<PathBuf> = rd.flatten().map(|e| e.path().join("bin")).collect();
            nodes.sort();
            v.extend(nodes.into_iter().rev().take(1));
        }
    }
    v
}

/// On a Mac, apps opened from the Dock or Finder get a bare PATH
/// (/usr/bin:/bin:…), not the one Terminal has, so neither we nor yt-dlp
/// (which looks for Deno itself) would see what Homebrew, Deno's installer or
/// a shell profile set up. This asks the login shell for its PATH and adds it,
/// with the usual install folders, to ours, which yt-dlp then inherits. Call
/// once at start-up, before other threads start.
pub fn adopt_shell_path() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let before = dirs.len();
    let shell = login_shell_path();
    for d in shell.iter().flat_map(|p| std::env::split_paths(p).collect::<Vec<_>>()).chain(extra_dirs()) {
        if d.is_dir() && !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    if let Ok(joined) = std::env::join_paths(&dirs) {
        std::env::set_var("PATH", &joined);
    }
    log::info!("PATH: {} folders from the system, {} added{}", before, dirs.len() - before, if shell.is_some() { " (including your shell's)" } else { "" });
}

/// The PATH a login shell sets up (zsh's .zprofile and .zshrc), or None if
/// the shell doesn't answer within a few seconds.
fn login_shell_path() -> Option<String> {
    use std::io::Read;
    const MARK: &str = "__RYTUNES_PATH__";
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/zsh".into());
    let mut child = Command::new(&shell)
        .args(["-ilc", &format!("printf '{MARK}%s{MARK}' \"$PATH\"")])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                log::info!("{shell} didn't report its PATH in time");
                return None;
            }
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    let start = out.find(MARK)? + MARK.len();
    let end = start + out[start..].find(MARK)?;
    Some(out[start..end].to_string()).filter(|p| !p.is_empty())
}

/// Logs where yt-dlp, ffmpeg and a JavaScript runtime were found, for
/// diagnosing a setup from the log.
pub fn log_tools(configured_ytdlp: Option<&str>) {
    let show = |p: Option<PathBuf>| p.map(|p| p.display().to_string()).unwrap_or_else(|| "not found".into());
    log::info!(
        "yt-dlp: {}; ffmpeg: {}; JavaScript runtime: {}",
        show(find_ytdlp(configured_ytdlp)),
        show(find("ffmpeg")),
        find_js_runtime().map(|(n, p)| format!("{n} at {}", p.display())).unwrap_or_else(|| "not found".into())
    );    if let Some(exe) = find_ytdlp(configured_ytdlp) {
        let _ = run_args(&exe);
    }
}

/// Extra arguments for this yt-dlp: since 2025.11 it needs a small solver
/// script (EJS) alongside the JavaScript runtime to get past YouTube's
/// checks. Installs that don't include it can fetch it from yt-dlp's own
/// GitHub releases; ones that do use their copy. Older versions don't know
/// the option, so it's only added for versions that do.
pub fn run_args(exe: &Path) -> Vec<String> {
    // Only matters with a JavaScript runtime to run the script.
    if find_js_runtime().is_none() {
        return vec![];
    }
    if remote_components_ok(exe) {
        vec!["--remote-components".into(), "ejs:github".into()]
    } else {
        vec![]
    }
}

/// Whether this yt-dlp has --remote-components. Asked once per yt-dlp, on
/// another thread, so a download never waits for it: until the answer is in,
/// the option is left out.
fn remote_components_ok(exe: &Path) -> bool {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static KNOWN: OnceLock<Mutex<HashMap<PathBuf, Option<bool>>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    let mut k = known.lock().unwrap();
    match k.get(exe) {
        Some(answer) => answer.unwrap_or(false),
        None => {
            k.insert(exe.to_path_buf(), None);
            let exe = exe.to_path_buf();
            std::thread::spawn(move || {
                let ok = version(&exe).is_some_and(|v| has_remote_components(&v));
                known.lock().unwrap().insert(exe, Some(ok));
            });
            false
        }
    }
}

/// yt-dlp 2025.11.12 and later have --remote-components.
fn has_remote_components(version: &str) -> bool {
    let n: Vec<u32> = version.split('.').take(3).filter_map(|x| x.trim().parse().ok()).collect();
    n.len() == 3 && (n[0], n[1], n[2]) >= (2025, 11, 12)
}

pub fn find(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let path_dirs = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    path_dirs.into_iter().chain(extra_dirs()).map(|d| d.join(&exe)).find(|p| p.is_file())
}

pub fn find_ytdlp(configured: Option<&str>) -> Option<PathBuf> {
    configured.filter(|p| !p.is_empty() && Path::new(p).is_file()).map(PathBuf::from).or_else(|| find("yt-dlp"))
}

/// (yt-dlp's name for it, path). Same priority as yt-dlp: deno, node, quickjs, bun.
pub fn find_js_runtime() -> Option<(String, PathBuf)> {
    for (exe, name) in [("deno", "deno"), ("node", "node"), ("qjs", "quickjs"), ("bun", "bun")] {
        if let Some(p) = find(exe) {
            return Some((name.to_string(), p));
        }
    }
    None
}

/// A Command that doesn't flash a console window on Windows.
pub fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    // Its own process group, so a stuck run can be stopped with everything it started.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c
}

/// Stops a process and everything it started (ffmpeg, a JavaScript runtime,
/// the second process a bundled yt-dlp.exe runs).
pub fn kill_tree(child: &mut std::process::Child) {
    let pid = child.id().to_string();
    #[cfg(windows)]
    {
        let _ = command(Path::new("taskkill")).args(["/T", "/F", "/PID", &pid]).output();
    }
    #[cfg(unix)]
    {
        let _ = Command::new("kill").args(["-s", "KILL", "--", &format!("-{pid}")]).output();
    }
    let _ = child.kill();
}

/// yt-dlp's version, or None if it can't say within a few seconds.
pub fn version(ytdlp: &Path) -> Option<String> {
    output_within(ytdlp, &["--version"], std::time::Duration::from_secs(8)).map(|o| o.trim().to_string())
}

/// Runs a program and returns what it printed, if it finishes successfully
/// within `limit` (a stuck one is stopped).
pub fn output_within(exe: &Path, args: &[&str], limit: std::time::Duration) -> Option<String> {
    use std::io::Read;
    let mut child = command(exe).args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    // Read as it runs, so a chatty program can't fill the pipe and stall.
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let deadline = std::time::Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(25)),
            _ => {
                kill_tree(&mut child);
                return None;
            }
        }
    };
    let text = reader.join().ok()?;
    status.success().then_some(text)
}

/// What to try in turn when YouTube refuses: yt-dlp's default, then
/// clients that need no proof-of-origin token, all without the account; the
/// signed-in session (or browser cookies) only last. With cookies yt-dlp
/// drops the token-free clients and needs a JavaScript runtime for the rest,
/// so the account goes last rather than first.
pub const FALLBACK_CLIENTS: &[(Option<&str>, bool)] = &[
    (None, false),
    (Some("visionos"), false),
    (Some("tv_samsung"), false),
    (Some("web_safari"), false),
    (Some("tv"), false),
    (None, true),
];

pub fn client_args(attempt: usize) -> Vec<String> {
    match FALLBACK_CLIENTS.get(attempt).and_then(|(c, _)| *c) {
        Some(c) => vec!["--extractor-args".into(), format!("youtube:player_client={c}")],
        None => vec![],
    }
}

/// How many attempts make sense: the account attempt only when there are cookies to use.
pub fn attempts(cookies_from_browser: &str) -> usize {
    if super::account::has_session() || !cookies_from_browser.is_empty() {
        FALLBACK_CLIENTS.len()
    } else {
        FALLBACK_CLIENTS.len() - 1
    }
}

/// Whether another client might succeed where this one failed.
pub fn is_refused(err: &str) -> bool {
    let l = err.to_lowercase();
    err.contains("403")
        || l.contains("forbidden")
        || l.contains("requested format is not available")
        || l.contains("only images are available")
        || l.contains("no player clients")
        || l.contains("sign in to confirm")
        || l.contains("po token")
        || l.contains("javascript")
        || l.contains("challenge")
        || l.contains("stopped responding")
        || l.contains("http error 5")
        || l.contains("timed out")
}

/// The download URL uses www.youtube.com: the music.youtube.com (web_music)
/// client needs a PO token and gets 403s without one.
pub fn download_url(video_id: &str) -> String {
    format!("https://www.youtube.com/watch?v={video_id}")
}

pub fn watch_url(video_id: &str) -> String {
    format!("https://music.youtube.com/watch?v={video_id}")
}

/// Arguments every run gets; cookies only on the attempts that use the account.
pub fn common_args(cookies_from_browser: &str, attempt: usize) -> Vec<String> {
    let mut a: Vec<String> = ["--no-playlist", "--no-warnings", "--encoding", "utf-8", "--socket-timeout", "20"].map(String::from).to_vec();
    if FALLBACK_CLIENTS.get(attempt).is_some_and(|(_, account)| *account) {
        // The signed-in session wins over reading a browser's cookies.
        if let Some(file) = super::account::cookie_copy_for_run() {
            a.extend(["--cookies".into(), file.to_string_lossy().to_string()]);
        } else if !cookies_from_browser.is_empty() {
            a.extend(["--cookies-from-browser".into(), cookies_from_browser.to_string()]);
        }
    }
    if let Some(ff) = find("ffmpeg") {
        a.extend(["--ffmpeg-location".into(), ff.to_string_lossy().to_string()]);
    }
    if let Some((name, path)) = find_js_runtime() {
        a.extend(["--js-runtimes".into(), format!("{name}:{}", path.to_string_lossy())]);
    }
    a
}

#[cfg(test)]
mod path_tests {
    #[test]
    fn remote_components_by_version() {
        assert!(super::has_remote_components("2025.11.12"));
        assert!(super::has_remote_components("2025.12.08.233116"));
        assert!(super::has_remote_components("2026.1.3"));
        assert!(!super::has_remote_components("2025.10.22"));
        assert!(!super::has_remote_components("nightly"));
    }

    #[cfg(unix)]
    #[test]
    fn asks_the_login_shell_for_its_path() {
        let p = super::login_shell_path().expect("the shell answered");
        assert!(p.contains("/bin"), "{p}");
        assert!(!p.contains("__RYTUNES_PATH__"));
    }
}

/// Adds a hint about what to do for the errors people actually hit.
pub fn explain(err: &str) -> String {
    let lower = err.to_lowercase();
    if !lower.contains("javascript runtime") && !err.contains("403") {
        return err.to_string();
    }
    let hint = if find_js_runtime().is_none() {
        let install = if cfg!(windows) {
            "winget install DenoLand.Deno"
        } else if cfg!(target_os = "macos") {
            "brew install deno"
        } else {
            "curl -fsSL https://deno.land/install.sh | sh"
        };
        format!("YouTube needs yt-dlp to run JavaScript, and no JavaScript runtime was found. Install Deno ({install}), then restart ryTunes.")
    } else {
        "YouTube refused the download. Update yt-dlp (yt-dlp -U, or winget upgrade yt-dlp), or set \"Cookies from browser\" in Settings → YouTube Music.".to_string()
    };
    format!("{err}\n\n{hint}")
}

/// Makes a string safe as a file or folder name on every platform.
pub fn sanitize(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20 { '_' } else { c })
        .collect();
    s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    while s.ends_with('.') || s.ends_with(' ') {
        s.pop();
    }
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect::<String>().trim().to_string();
    }
    if s.is_empty() {
        "_".into()
    } else {
        s
    }
}

/// "Artist/Album/05 - Title" or "Artist/Singles/Title", without extension.
pub fn relative_base_path(album_artist: &str, album: &str, track_no: Option<u32>, title: &str) -> PathBuf {
    let artist = sanitize(if album_artist.is_empty() { "Unknown Artist" } else { album_artist });
    let title = sanitize(title);
    if album.is_empty() {
        return Path::new(&artist).join("Singles").join(title);
    }
    let file = match track_no {
        Some(n) if n > 0 => format!("{n:02} - {title}"),
        _ => title,
    };
    Path::new(&artist).join(sanitize(album)).join(file)
}

pub const AUDIO_EXTS: &[&str] = &["m4a", "opus", "mp3", "webm", "ogg", "aac", "flac"];

/// A finished download for `base` (any audio extension), skipping partial files.
pub fn existing_file(base: &Path) -> Option<PathBuf> {
    AUDIO_EXTS.iter().map(|e| base.with_extension(e)).find(|p| std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_match_the_cpp_version() {
        assert_eq!(
            relative_base_path("Daft Punk", "Random Access Memories", Some(5), "Instant Crush: Live?"),
            Path::new("Daft Punk/Random Access Memories/05 - Instant Crush_ Live_")
        );
        assert_eq!(relative_base_path("Daft Punk", "", Some(5), "Instant Crush: Live?"), Path::new("Daft Punk/Singles/Instant Crush_ Live_"));
        assert_eq!(sanitize("AC/DC..."), "AC_DC");
    }

    #[test]
    fn fallback_clients() {
        assert!(client_args(0).is_empty());
        assert_eq!(client_args(1), vec!["--extractor-args", "youtube:player_client=visionos"]);
        assert!(client_args(9).is_empty());
        assert!(is_refused("ERROR: unable to download video data: HTTP Error 403: Forbidden"));
    }
}
