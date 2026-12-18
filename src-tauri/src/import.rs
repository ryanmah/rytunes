//! Importing dropped files and folders into the music folder.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::library::{read_track, AUDIO_EXTENSIONS};
use crate::youtube::ytdlp::sanitize;

const COVER_NAMES: &[&str] = &["cover", "folder", "front", "album", "albumart"];

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub added: usize,
    /// Already in the library (same file, or same size at the target).
    pub skipped: usize,
    pub failed: Vec<String>,
}

fn is_audio(p: &Path) -> bool {
    p.extension().map(|x| AUDIO_EXTENSIONS.contains(&x.to_string_lossy().to_lowercase().as_str())).unwrap_or(false)
}

/// Every audio file in `paths` (folders searched all the way down), in order.
pub fn collect(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = vec![];
    for p in paths {
        if p.is_dir() {
            let mut files: Vec<PathBuf> = walkdir::WalkDir::new(p)
                .follow_links(false)
                .into_iter()
                .flatten()
                .filter(|e| e.file_type().is_file())
                .map(|e| e.into_path())
                .filter(|f| is_audio(f))
                .collect();
            files.sort();
            out.extend(files);
        } else if p.is_file() && is_audio(p) {
            out.push(p.clone());
        }
    }
    out.dedup();
    out
}

/// Where a file goes in the music folder: Artist/Album/NN - Title.ext from
/// its tags, falling back to the file's own name.
pub fn target_for(src: &Path, root: &Path) -> PathBuf {
    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Track".into());
    let Ok(t) = read_track(src) else {
        return root.join("Unknown Artist").join("Unknown Album").join(format!("{}.{ext}", sanitize(&stem)));
    };
    let artist = [t.album_artist.as_str(), t.artist.as_str()].into_iter().find(|a| !a.trim().is_empty()).unwrap_or("Unknown Artist");
    let album = if t.album.trim().is_empty() { "Unknown Album" } else { t.album.as_str() };
    let title = if t.title.trim().is_empty() { stem.as_str() } else { t.title.as_str() };
    let name = match (t.disc_no.filter(|d| *d > 1), t.track_no) {
        (Some(d), Some(n)) => format!("{d}-{n:02} - {title}"),
        (None, Some(n)) => format!("{n:02} - {title}"),
        _ => title.to_string(),
    };
    root.join(sanitize(artist)).join(sanitize(album)).join(format!("{}.{ext}", sanitize(&name)))
}

/// Cover art and lyrics that travel with a song: same-named .lrc, and the
/// folder's cover image if the target folder has none yet.
fn copy_companions(src: &Path, dst: &Path) {
    if let (Some(sd), Some(dd)) = (src.parent(), dst.parent()) {
        let lrc = src.with_extension("lrc");
        if lrc.is_file() {
            let _ = std::fs::copy(&lrc, dst.with_extension("lrc"));
        }
        let has_cover = std::fs::read_dir(dd).into_iter().flatten().flatten().any(|e| is_cover(&e.path()));
        if !has_cover {
            if let Some(c) = std::fs::read_dir(sd).into_iter().flatten().flatten().map(|e| e.path()).find(|p| is_cover(p)) {
                let _ = std::fs::copy(&c, dd.join(c.file_name().unwrap()));
            }
        }
    }
}

fn is_cover(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "jpg" | "jpeg" | "png") && COVER_NAMES.contains(&stem.as_str())
}

pub enum Placed {
    /// Copied (or already inside the music folder): add this path.
    Add(PathBuf),
    /// The same file is already at its target.
    Skip(PathBuf),
}

/// Puts one file into the music folder.
pub fn place(src: &Path, root: &Path) -> Result<Placed, String> {
    if src.starts_with(root) {
        return Ok(Placed::Add(src.to_path_buf()));
    }
    let dst = target_for(src, root);
    let src_len = std::fs::metadata(src).map(|m| m.len()).map_err(|e| e.to_string())?;
    if let Ok(m) = std::fs::metadata(&dst) {
        if m.len() == src_len {
            return Ok(Placed::Skip(dst));
        }
    }
    // A different file with the same name: number it instead of overwriting.
    let mut dst = dst;
    let mut n = 2;
    while dst.exists() {
        let stem = target_for(src, root).file_stem().unwrap().to_string_lossy().to_string();
        let ext = dst.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        dst = dst.with_file_name(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    std::fs::create_dir_all(dst.parent().unwrap()).map_err(|e| e.to_string())?;
    let part = dst.with_extension("part");
    std::fs::copy(src, &part).and_then(|_| std::fs::rename(&part, &dst)).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        e.to_string()
    })?;
    copy_companions(src, &dst);
    Ok(Placed::Add(dst))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_and_places() {
        let src = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let album = src.path().join("Some Album");
        std::fs::create_dir_all(album.join("CD1")).unwrap();
        let music = std::env::var("RYTUNES_TEST_MUSIC").unwrap_or_else(|_| "/home/claude/music".into());
        let Some(sample) = collect(&[PathBuf::from(music)]).first().and_then(|f| std::fs::read(f).ok()) else {
            eprintln!("skipping: no sample library");
            return;
        };
        std::fs::write(album.join("CD1/a.mp3"), &sample).unwrap();
        std::fs::write(album.join("CD1/a.lrc"), "[00:01.00]hi").unwrap();
        std::fs::write(album.join("CD1/cover.jpg"), b"jpg").unwrap();
        std::fs::write(album.join("notes.txt"), "x").unwrap();
        let files = collect(&[album.clone()]);
        assert_eq!(files, vec![album.join("CD1/a.mp3")]);
        let Placed::Add(dst) = place(&files[0], root.path()).unwrap() else { panic!() };
        assert!(dst.starts_with(root.path()) && dst.is_file());
        assert!(dst.with_extension("lrc").is_file());
        assert!(dst.parent().unwrap().join("cover.jpg").is_file());
        assert!(matches!(place(&files[0], root.path()).unwrap(), Placed::Skip(_)), "second import skips");
        assert!(matches!(place(&dst, root.path()).unwrap(), Placed::Add(p) if p == dst), "files already inside stay put");
    }
}
