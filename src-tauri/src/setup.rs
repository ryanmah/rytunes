//! First-run setup: checks for the programs ryTunes uses for YouTube (yt-dlp,
//! Deno, ffmpeg) and, on request, installs them from their official builds
//! into ryTunes' own tools folder, so nobody needs Terminal or Homebrew.

use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::youtube::ytdlp;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    /// What it's for, in a line.
    pub purpose: &'static str,
    pub required: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    /// ryTunes can install it here (an official build exists for this computer).
    pub can_install: bool,
    /// What to run instead, where it can't.
    pub manual: &'static str,
}

const TOOLS: [&str; 3] = ["yt-dlp", "deno", "ffmpeg"];

/// Checks each tool: where it is and which version.
pub fn check(configured_ytdlp: Option<&str>) -> Vec<Tool> {
    TOOLS.iter().map(|id| describe(id, configured_ytdlp)).collect()
}

fn describe(id: &str, configured_ytdlp: Option<&str>) -> Tool {
    let (name, purpose, required, path, arg) = match id {
        "yt-dlp" => ("yt-dlp", "Plays and downloads songs and videos from YouTube Music.", true, ytdlp::find_ytdlp(configured_ytdlp), "--version"),
        "deno" => ("Deno", "Lets yt-dlp answer YouTube's checks. Without it, YouTube refuses most downloads.", true, ytdlp::find_js_runtime().map(|(_, p)| p), "--version"),
        _ => ("ffmpeg", "Converts downloads and joins video with sound (mVP in up to 1080p).", false, ytdlp::find("ffmpeg"), "-version"),
    };
    let mut version = path.as_deref().and_then(|p| run_version(p, arg));
    // Node, Bun or QuickJS work for yt-dlp too: say which was found.
    if id == "deno" {
        if let Some((rt, _)) = ytdlp::find_js_runtime().filter(|(n, _)| n != "deno") {
            let label = match rt.as_str() {
                "node" => "Node.js",
                "bun" => "Bun",
                _ => "QuickJS",
            };
            version = Some(format!("{label} {} (works in place of Deno)", version.unwrap_or_default()).replace("  ", " "));
        }
    }
    Tool {
        id: match id {
            "yt-dlp" => "yt-dlp",
            "deno" => "deno",
            _ => "ffmpeg",
        },
        name,
        purpose,
        required,
        path: path.map(|p| p.to_string_lossy().into()),
        version,
        can_install: source(id).is_some(),
        manual: manual(id),
    }
}

/// The first line a tool prints for its version, cut to the version itself.
fn run_version(exe: &Path, arg: &str) -> Option<String> {
    let out = ytdlp::output_within(exe, &[arg], Duration::from_secs(10))?;
    let line = out.lines().next()?.trim().to_string();
    // "deno 2.1.4 (stable, …)" → "2.1.4"; "ffmpeg version 7.1 Copyright…" → "7.1".
    let v = line.strip_prefix("deno ").or_else(|| line.strip_prefix("ffmpeg version ")).unwrap_or(&line);
    Some(v.split_whitespace().next().unwrap_or(v).to_string())
}

fn manual(id: &str) -> &'static str {
    match (id, std::env::consts::OS) {
        ("yt-dlp", "macos") => "brew install yt-dlp",
        ("deno", "macos") => "brew install deno",
        ("ffmpeg", "macos") => "brew install ffmpeg",
        ("yt-dlp", "windows") => "winget install yt-dlp.yt-dlp",
        ("deno", "windows") => "winget install DenoLand.Deno",
        ("ffmpeg", "windows") => "winget install Gyan.FFmpeg",
        ("yt-dlp", _) => "pipx install yt-dlp",
        ("deno", _) => "curl -fsSL https://deno.land/install.sh | sh",
        _ => "sudo apt install ffmpeg",
    }
}

/// Where an official build comes from: the download, and (for an archive) the
/// file to take out of it.
struct Source {
    url: String,
    in_zip: Option<&'static str>,
}

fn source(id: &str) -> Option<Source> {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    let gh = |repo: &str, file: &str| format!("https://github.com/{repo}/releases/latest/download/{file}");
    let exe = if os == "windows" { ".exe" } else { "" };
    match id {
        "yt-dlp" => {
            let file = match (os, arch) {
                ("macos", _) => "yt-dlp_macos",
                ("windows", "x86_64") => "yt-dlp.exe",
                ("linux", "x86_64") => "yt-dlp_linux",
                ("linux", "aarch64") => "yt-dlp_linux_aarch64",
                _ => return None,
            };
            Some(Source { url: gh("yt-dlp/yt-dlp", file), in_zip: None })
        }
        "deno" => {
            let target = match (os, arch) {
                ("macos", "x86_64") => "x86_64-apple-darwin",
                ("macos", "aarch64") => "aarch64-apple-darwin",
                ("windows", "x86_64") => "x86_64-pc-windows-msvc",
                ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
                ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
                _ => return None,
            };
            Some(Source { url: gh("denoland/deno", &format!("deno-{target}.zip")), in_zip: Some(if exe.is_empty() { "deno" } else { "deno.exe" }) })
        }
        "ffmpeg" => match (os, arch) {
            // Signed builds, for Intel and Apple silicon.
            ("macos", "x86_64") => Some(Source { url: "https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffmpeg.zip".into(), in_zip: Some("ffmpeg") }),
            ("macos", "aarch64") => Some(Source { url: "https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/release/ffmpeg.zip".into(), in_zip: Some("ffmpeg") }),
            ("windows", "x86_64") => Some(Source { url: "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip".into(), in_zip: Some("ffmpeg.exe") }),
            // Linux builds come as .tar.xz: the package manager is easier there.
            _ => None,
        },
        _ => None,
    }
}

/// Installs a tool into ryTunes' tools folder and returns how it stands
/// afterwards. `progress` gets a percentage (when the size is known) and what's
/// happening.
pub fn install(id: &str, configured_ytdlp: Option<&str>, progress: &dyn Fn(Option<u8>, &str)) -> Result<Tool, String> {
    let src = source(id).ok_or("ryTunes can't install this one on this computer. Use the command shown instead.")?;
    let dir = ytdlp::tools_dir().ok_or("No folder to install into")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make {}: {e}", dir.display()))?;
    let name = if cfg!(windows) { format!("{id}.exe") } else { id.to_string() };
    let dest = dir.join(&name);
    let part = dir.join(format!("{name}.download"));
    progress(Some(0), "Downloading");
    download(&src.url, &part, progress)?;
    if let Some(entry) = src.in_zip {
        progress(None, "Unpacking");
        let r = unzip_one(&part, entry, &dest);
        let _ = std::fs::remove_file(&part);
        r?;
    } else {
        std::fs::rename(&part, &dest).map_err(|e| format!("Couldn't save {}: {e}", dest.display()))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    progress(None, "Checking it runs");
    let tool = describe(id, configured_ytdlp);
    // Ours is found only if nothing else was; either way it has to run.
    let arg = if id == "ffmpeg" { "-version" } else { "--version" };
    if run_version(&dest, arg).is_none() {
        return Err(format!("{} was downloaded but doesn't run on this computer.", tool.name));
    }
    log::info!("setup: installed {id} at {}", dest.display());
    Ok(tool)
}

fn download(url: &str, to: &Path, progress: &dyn Fn(Option<u8>, &str)) -> Result<(), String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(|e| e.to_string())?;
    let mut resp = client.get(url).send().and_then(|r| r.error_for_status()).map_err(|e| format!("Download failed: {e}"))?;
    let total = resp.content_length();
    let mut f = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 256 * 1024];
    let (mut got, mut last) = (0u64, 255u8);
    loop {
        let n = resp.read(&mut buf).map_err(|e| format!("Download failed: {e}"))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        got += n as u64;
        if let Some(t) = total.filter(|t| *t > 0) {
            let p = (got * 100 / t).min(100) as u8;
            if p != last {
                last = p;
                progress(Some(p), &format!("Downloading · {} of {} MB", got >> 20, t >> 20));
            }
        }
    }
    f.flush().map_err(|e| e.to_string())
}

/// Takes the file called `name` (in any folder of the archive) out to `to`.
fn unzip_one(zip_path: &Path, name: &str, to: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("The download isn't a valid archive: {e}"))?;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        let full = e.name().map(|n| n.to_string()).unwrap_or_default();
        let base = full.rsplit('/').next().unwrap_or("").to_string();
        if e.is_file() && base == name {
            let tmp = to.with_extension("unpacking");
            let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            std::io::copy(&mut e, &mut out).map_err(|e| e.to_string())?;
            drop(out);
            return std::fs::rename(&tmp, to).map_err(|e| e.to_string());
        }
    }
    Err(format!("{name} wasn't in the download."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_source_on_macs() {
        // The URLs are only built here; the build machines check they exist.
        assert!(source("yt-dlp").is_some());
        assert!(source("deno").is_some());
        if cfg!(target_os = "macos") || cfg!(windows) {
            assert!(source("ffmpeg").is_some());
        }
    }

    #[test]
    fn unpacks_the_named_file_from_any_folder() {
        let dir = tempfile::tempdir().unwrap();
        let zp = dir.path().join("a.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
        let o: zip::write::SimpleFileOptions = Default::default();
        w.start_file("readme.txt", o).unwrap();
        w.write_all(b"x").unwrap();
        w.start_file("ffmpeg-7/bin/ffmpeg", o).unwrap();
        w.write_all(b"binary").unwrap();
        w.finish().unwrap();
        let out = dir.path().join("ffmpeg");
        unzip_one(&zp, "ffmpeg", &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"binary");
        assert!(unzip_one(&zp, "deno", &dir.path().join("deno")).is_err());
    }
}

#[cfg(test)]
mod live {
    /// Downloads the real builds (network). cargo test live_install -- --ignored
    #[test]
    #[ignore]
    fn live_install() {
        for id in ["deno", "yt-dlp"] {
            let t = super::install(id, None, &|p, s| eprintln!("{id}: {p:?} {s}")).unwrap();
            eprintln!("{id}: {:?} {:?}", t.path, t.version);
            assert!(t.version.is_some());
        }
    }
}
