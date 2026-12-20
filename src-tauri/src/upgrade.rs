//! Upgrading library songs from a streaming addon (Qobuz, Tidal): finding the
//! album, matching each library song to the addon's, and deciding whether a
//! downloaded file is actually better than the one it would replace.

use crate::addons::Item;
use crate::library::Track;
use std::path::Path;

/// Lowercase letters and digits only, without bracketed parts ("(2019
/// Remaster)", "[Deluxe Edition]") or a leading "the".
pub fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = (depth - 1).max(0),
            _ if depth > 0 => {}
            c if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            '&' => out.push_str(" and "),
            _ => out.push(' '),
        }
    }
    let words: Vec<&str> = out.split_whitespace().collect();
    let words = if words.first() == Some(&"the") && words.len() > 1 { &words[1..] } else { &words[..] };
    words.join(" ")
}

/// How alike two names are: 2 the same, 1 one inside the other, 0 neither.
fn alike(a: &str, b: &str) -> u8 {
    let (a, b) = (norm(a), norm(b));
    if a.is_empty() || b.is_empty() {
        0
    } else if a == b {
        2
    } else if a.contains(&b) || b.contains(&a) {
        1
    } else {
        0
    }
}

/// Whether an addon's album card is the album `title` by `artist`. Cards put
/// the artist in the subtitle ("Massive Attack · 1998 · Hi-Res").
pub fn album_card_score(card: &Item, title: &str, artist: &str) -> u8 {
    let t = alike(&card.title, title);
    if t == 0 {
        return 0;
    }
    let who = card.meta.as_ref().map(|m| if m.album_artist.is_empty() { m.artist.clone() } else { m.album_artist.clone() }).unwrap_or_default();
    let a = if !who.is_empty() {
        alike(&who, artist)
    } else {
        let sub = norm(&card.subtitle);
        let want = norm(artist);
        u8::from(!want.is_empty() && sub.contains(&want)) * 2
    };
    if a == 0 && artist_known(artist) {
        return 0;
    }
    t * 2 + a
}

fn artist_known(a: &str) -> bool {
    let n = norm(a);
    !n.is_empty() && n != "unknown artist" && n != "various artists"
}

/// Pairs each library song with the addon song it is, by disc and track
/// number, title and length. Songs that aren't found are left out.
pub fn match_tracks<'a>(lib: &[Track], items: &'a [Item]) -> Vec<(Track, &'a Item)> {
    let mut used = vec![false; items.len()];
    let mut out = vec![];
    for t in lib {
        let mut best: Option<(i32, usize)> = None;
        for (n, i) in items.iter().enumerate() {
            if used[n] || i.play.is_none() {
                continue;
            }
            let m = i.meta.clone().unwrap_or_default();
            let title = alike(&i.title, &t.title);
            let same_no = t.track_no.is_some() && m.track_no == t.track_no && m.disc_no.unwrap_or(1) == t.disc_no.unwrap_or(1);
            let len = if t.duration_ms > 0 && (m.duration_ms > 0 || i.duration > 0) {
                let theirs = if m.duration_ms > 0 { m.duration_ms } else { i.duration * 1000 };
                Some(t.duration_ms.abs_diff(theirs))
            } else {
                None
            };
            // A song must look like the same song: its title, or its place
            // on the album and its length.
            let ok = title > 0 || (same_no && len.is_some_and(|d| d <= 3000));
            if !ok || len.is_some_and(|d| d > 20_000) {
                continue;
            }
            let score = title as i32 * 3 + if same_no { 2 } else { 0 } + match len {
                Some(d) if d <= 5000 => 1,
                Some(_) => -1,
                None => 0,
            };
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, n));
            }
        }
        if let Some((_, n)) = best {
            used[n] = true;
            out.push((t.clone(), &items[n]));
        }
    }
    out
}

/// The addon song that's the same recording as one library song, from a
/// song search: same title and length (as `match_tracks`), and by the same
/// artist, so a cover version doesn't count.
pub fn match_song<'a>(t: &Track, items: &'a [Item]) -> Option<&'a Item> {
    let names: Vec<&String> = [&t.artist, &t.album_artist].into_iter().filter(|a| artist_known(a)).collect();
    let by_artist: Vec<Item> = items
        .iter()
        .filter(|i| {
            let m = i.meta.clone().unwrap_or_default();
            names.is_empty() || names.iter().any(|a| alike(&m.artist, a) > 0 || alike(&m.album_artist, a) > 0)
        })
        .cloned()
        .collect();
    let mut solo = t.clone();
    // Track numbers mean nothing across albums.
    solo.track_no = None;
    let found = match_tracks(std::slice::from_ref(&solo), &by_artist).into_iter().next()?.1.id.clone();
    items.iter().find(|i| i.id == found)
}

/// A file's audio quality, best last when compared: lossless beats lossy,
/// then bit depth, sample rate and bitrate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Quality {
    pub lossless: bool,
    pub bits: u8,
    pub rate: u32,
    pub kbps: u32,
}

pub fn quality(path: &Path) -> Option<Quality> {
    let t = crate::library::read_track(path).ok()?;
    let bits = lofty::read_from_path(path).ok().and_then(|f| lofty::file::AudioFile::properties(&f).bit_depth()).unwrap_or(0);
    let lossless = crate::library::LOSSLESS_FORMATS.contains(&t.format.as_str());
    Some(Quality { lossless, bits: if lossless { bits } else { 0 }, rate: t.sample_rate.unwrap_or(0), kbps: if lossless { 0 } else { t.bitrate.unwrap_or(0) } })
}

impl Quality {
    pub fn label(&self) -> String {
        if self.lossless {
            format!("{}-bit/{} kHz", self.bits, (self.rate as f64 / 1000.0 * 10.0).round() / 10.0)
        } else {
            format!("{} kbps", self.kbps)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addons::{Meta, Play};

    fn track(title: &str, no: u32, secs: u64) -> Track {
        Track { title: title.into(), track_no: Some(no), duration_ms: secs * 1000, ..Default::default() }
    }
    fn item(id: &str, title: &str, no: u32, secs: u64) -> Item {
        Item {
            id: id.into(),
            title: title.into(),
            play: Some(Play { url: id.into(), via: "resolve".into(), ..Default::default() }),
            meta: Some(Meta { track_no: Some(no), disc_no: Some(1), duration_ms: secs * 1000, ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn names_compare_without_editions() {
        assert_eq!(norm("The Teardrop (2019 Remaster)"), "teardrop");
        assert_eq!(norm("Mezzanine [Deluxe Edition]"), "mezzanine");
        assert_eq!(norm("Simon & Garfunkel"), "simon and garfunkel");
        assert_eq!(alike("Angel", "angel!"), 2);
    }

    #[test]
    fn matches_songs_by_title_number_and_length() {
        let lib = vec![track("Angel", 1, 379), track("Teardrop", 3, 330), track("Bonus Mix", 12, 200)];
        let items = vec![item("a", "Teardrop (2019 Remaster)", 3, 331), item("b", "Angel", 1, 378), item("c", "Risingson", 2, 298)];
        let m = match_tracks(&lib, &items);
        let got: Vec<(&str, &str)> = m.iter().map(|(t, i)| (t.title.as_str(), i.id.as_str())).collect();
        assert_eq!(got, vec![("Angel", "b"), ("Teardrop", "a")]);
    }

    #[test]
    fn a_retitled_song_matches_by_place_and_length_only() {
        let lib = vec![track("Track 01", 1, 200)];
        assert_eq!(match_tracks(&lib, &[item("x", "Opening", 1, 201)]).len(), 1);
        // Same place, very different length: a different song.
        assert!(match_tracks(&lib, &[item("y", "Opening", 1, 260)]).is_empty());
        // Same title, far too long: probably a different version.
        assert!(match_tracks(&[track("Angel", 1, 200)], &[item("z", "Angel", 1, 400)]).is_empty());
    }

    #[test]
    fn a_song_search_needs_the_same_artist() {
        let mut t = track("Teardrop", 3, 330);
        t.artist = "Massive Attack".into();
        let mut cover = item("c", "Teardrop", 1, 330);
        cover.meta.as_mut().unwrap().artist = "Newton Faulkner".into();
        let mut real = item("r", "Teardrop (2019 Remaster)", 7, 331);
        real.meta.as_mut().unwrap().artist = "Massive Attack".into();
        assert_eq!(match_song(&t, &[cover.clone(), real]).map(|i| i.id.as_str()), Some("r"));
        assert!(match_song(&t, &[cover]).is_none());
    }

    #[test]
    fn picks_the_right_album_card() {
        let card = |t: &str, sub: &str| Item { title: t.into(), subtitle: sub.into(), browse: Some("album:1".into()), ..Default::default() };
        assert!(album_card_score(&card("Mezzanine (Deluxe)", "Massive Attack · 1998"), "Mezzanine", "Massive Attack") > 0);
        assert_eq!(album_card_score(&card("Mezzanine", "Some Covers Band"), "Mezzanine", "Massive Attack"), 0);
        assert!(album_card_score(&card("Mezzanine", "Massive Attack"), "Mezzanine", "Massive Attack") > album_card_score(&card("Mezzanine Remixed", "Massive Attack"), "Mezzanine", "Massive Attack"));
    }

    #[test]
    fn lossless_beats_lossy_and_more_bits_beat_fewer() {
        let mp3 = Quality { lossless: false, bits: 0, rate: 44100, kbps: 320 };
        let cd = Quality { lossless: true, bits: 16, rate: 44100, kbps: 0 };
        let hires = Quality { lossless: true, bits: 24, rate: 96000, kbps: 0 };
        assert!(cd > mp3 && hires > cd);
        assert!(!(cd > cd));
    }
}
