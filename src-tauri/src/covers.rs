//! Album covers: embedded art first, then common image files in the track's
//! folder. Covers are resized once and cached as JPEG under the cache dir, and
//! a two-colour palette is extracted for the album backdrop gradient.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView};
use lofty::picture::PictureType;
use lofty::prelude::*;
use serde::Serialize;

const FOLDER_NAMES: &[&str] = &["cover", "folder", "front", "album", "albumart", "albumartsmall"];
const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp"];
pub const COVER_SIZE: u32 = 600;

/// Raw image bytes for the cover of the given audio file, if any.
pub fn find_cover_bytes(track_path: &Path) -> Option<Vec<u8>> {
    if let Ok(tagged) = lofty::read_from_path(track_path) {
        for tag in tagged.tags() {
            let pics = tag.pictures();
            let front = pics.iter().find(|p| p.pic_type() == PictureType::CoverFront).or_else(|| pics.first());
            if let Some(p) = front {
                return Some(p.data().to_vec());
            }
        }
    }
    let dir = track_path.parent()?;
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .map(|e| IMAGE_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
                .unwrap_or(false)
        })
        .collect();
    // Prefer well-known names, then anything else in the folder.
    candidates.sort_by_key(|p| {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        FOLDER_NAMES.iter().position(|n| *n == stem).unwrap_or(FOLDER_NAMES.len())
    });
    candidates.first().and_then(|p| std::fs::read(p).ok())
}

pub struct CoverCache {
    dir: PathBuf,
}

impl CoverCache {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Self { dir }
    }

    fn path_for(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.jpg"))
    }

    /// JPEG bytes of the (resized) cover for `key`, decoding `track_path` on a
    /// cache miss. `Err` means the album has no cover.
    pub fn get(&self, key: &str, track_path: &Path) -> Result<Vec<u8>> {
        let cached = self.path_for(key);
        if let Ok(bytes) = std::fs::read(&cached) {
            return Ok(bytes);
        }
        let raw = find_cover_bytes(track_path).ok_or_else(|| anyhow!("no cover"))?;
        let img = image::load_from_memory(&raw)?;
        let img = if img.width() > COVER_SIZE || img.height() > COVER_SIZE {
            img.resize(COVER_SIZE, COVER_SIZE, FilterType::Lanczos3)
        } else {
            img
        };
        let mut out = Vec::new();
        DynamicImage::ImageRgb8(img.to_rgb8())
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Jpeg)?;
        let _ = std::fs::write(&cached, &out);
        Ok(out)
    }

    /// Drops one cached cover, e.g. after its art changed.
    pub fn forget(&self, key: &str) {
        let _ = std::fs::remove_file(self.path_for(key));
    }

    #[allow(dead_code)]
    pub fn clear(&self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        let _ = std::fs::create_dir_all(&self.dir);
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Palette {
    /// Main colour (most present, reasonably saturated), as #rrggbb.
    pub primary: String,
    /// A second, contrasting colour for the other end of the gradient.
    pub secondary: String,
}

fn hex(c: [f32; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0].round() as u8, c[1].round() as u8, c[2].round() as u8)
}

fn rgb_to_hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (c[0] / 255.0, c[1] / 255.0, c[2] / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [(r + m) * 255.0, (g + m) * 255.0, (b + m) * 255.0]
}

/// Keeps backdrop colours readable behind white text: bounded brightness and
/// a little saturation floor so grey covers still tint the page.
fn tame(c: [f32; 3]) -> [f32; 3] {
    let (h, s, v) = rgb_to_hsv(c);
    hsv_to_rgb(h, s.clamp(0.25, 0.85), v.clamp(0.30, 0.62))
}

/// Picks two colours from a cover: pixels are bucketed by hue and the two
/// heaviest buckets (weighted by saturation) win.
pub fn palette(jpeg: &[u8]) -> Result<Palette> {
    let img = image::load_from_memory(jpeg)?.resize_exact(32, 32, FilterType::Triangle);
    const BUCKETS: usize = 12;
    let mut weight = [0f32; BUCKETS];
    let mut sum = [[0f32; 3]; BUCKETS];
    let mut all = [0f32; 3];
    for (_, _, p) in img.pixels() {
        let c = [p[0] as f32, p[1] as f32, p[2] as f32];
        for i in 0..3 {
            all[i] += c[i];
        }
        let (h, s, v) = rgb_to_hsv(c);
        if v < 0.12 {
            continue;
        }
        let w = 0.15 + s * v;
        let b = ((h / 360.0) * BUCKETS as f32) as usize % BUCKETS;
        weight[b] += w;
        for i in 0..3 {
            sum[b][i] += c[i] * w;
        }
    }
    let n = (img.width() * img.height()) as f32;
    let avg = [all[0] / n, all[1] / n, all[2] / n];
    let mut order: Vec<usize> = (0..BUCKETS).collect();
    order.sort_by(|a, b| weight[*b].partial_cmp(&weight[*a]).unwrap());
    let mean = |b: usize| [sum[b][0] / weight[b], sum[b][1] / weight[b], sum[b][2] / weight[b]];
    let primary = if weight[order[0]] > 0.0 { mean(order[0]) } else { avg };
    // Second colour: next bucket at least 2 hue steps away, otherwise a hue-shifted
    // darker version of the primary.
    let secondary = order[1..]
        .iter()
        .find(|b| {
            let d = (**b as i32 - order[0] as i32).rem_euclid(BUCKETS as i32);
            weight[**b] > weight[order[0]] * 0.15 && d >= 2 && d <= BUCKETS as i32 - 2
        })
        .map(|b| mean(*b))
        .unwrap_or_else(|| {
            let (h, s, v) = rgb_to_hsv(primary);
            hsv_to_rgb((h + 330.0) % 360.0, s, v * 0.6)
        });
    Ok(Palette { primary: hex(tame(primary)), secondary: hex(tame(secondary)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg_of(f: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let img = image::RgbImage::from_fn(64, 64, |x, y| image::Rgb(f(x, y)));
        let mut out = Vec::new();
        DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Jpeg).unwrap();
        out
    }

    #[test]
    fn palette_of_two_colour_cover() {
        let jpeg = jpeg_of(|x, _| if x < 40 { [30, 90, 200] } else { [220, 120, 20] });
        let p = palette(&jpeg).unwrap();
        let (hp, ..) = rgb_to_hsv([
            u8::from_str_radix(&p.primary[1..3], 16).unwrap() as f32,
            u8::from_str_radix(&p.primary[3..5], 16).unwrap() as f32,
            u8::from_str_radix(&p.primary[5..7], 16).unwrap() as f32,
        ]);
        assert!((200.0..240.0).contains(&hp), "primary should be blue, got {p:?}");
        assert_ne!(p.primary, p.secondary);
    }

    #[test]
    fn palette_of_grey_cover_is_still_tinted() {
        let p = palette(&jpeg_of(|_, _| [128, 128, 128])).unwrap();
        assert_eq!(p.primary.len(), 7);
    }
}
