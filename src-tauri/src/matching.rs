//! Finding the YouTube Music song that matches a song from elsewhere (Spotify,
//! ListenBrainz…), by title, artist and length.

use std::collections::HashMap;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::youtube::parser::{YtArtist, YtTrack};

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Wanted {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub track_no: Option<u32>,
    pub year: Option<i32>,
    pub image: String,
}

impl Wanted {
    pub fn key(&self) -> String {
        format!("{}|{}|{}", norm(&self.artist), norm(&self.title), self.duration_ms / 1000)
    }
}

/// Lowercase letters and digits only, without "(feat. …)", "- Remastered" and the like.
pub fn norm(s: &str) -> String {
    let s = s.to_lowercase();
    let mut cut = s.as_str();
    for marker in [" (feat", " [feat", " feat.", " ft.", " - remaster", " (remaster", " [remaster", " - single", " (single", " - radio edit"] {
        if let Some(i) = cut.find(marker) {
            cut = &cut[..i];
        }
    }
    cut.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Scores a candidate: higher is better; None when it's clearly a different song.
pub fn score(w: &Wanted, c: &YtTrack) -> Option<i32> {
    if !c.available || c.video_id.is_empty() {
        return None;
    }
    let (wt, ct) = (norm(&w.title), norm(&c.title));
    let title = if wt == ct {
        40
    } else if !wt.is_empty() && (ct.contains(&wt) || wt.contains(&ct)) && !ct.is_empty() {
        20
    } else {
        return None;
    };
    // Every credited artist counts; the first one wanted must be there.
    let first = norm(w.artist.split([',', '&']).next().unwrap_or(&w.artist));
    let artists: Vec<String> = c.artists.iter().map(|a| norm(&a.name)).collect();
    let artist = if artists.iter().any(|a| *a == first) {
        30
    } else if artists.iter().any(|a| !a.is_empty() && (a.contains(&first) || first.contains(a.as_str()))) {
        15
    } else {
        return None;
    };
    let dur = if w.duration_ms == 0 || c.duration_sec == 0 {
        0
    } else {
        let diff = (w.duration_ms / 1000).abs_diff(c.duration_sec);
        match diff {
            0..=2 => 30,
            3..=6 => 15,
            7..=15 => 0,
            _ => return None,
        }
    };
    let album = if !w.album.is_empty() && norm(&w.album) == norm(&c.album) { 10 } else { 0 };
    Some(title + artist + dur + album)
}

pub fn best(w: &Wanted, candidates: &[YtTrack]) -> Option<YtTrack> {
    candidates.iter().filter_map(|c| score(w, c).map(|s| (s, c))).max_by_key(|(s, _)| *s).map(|(_, c)| c.clone())
}

static FOUND: Mutex<Option<HashMap<String, YtTrack>>> = Mutex::new(None);

/// Searches YouTube Music for `w` (remembering what it found).
pub async fn find(yt: &crate::youtube::client::Client, w: &Wanted) -> Result<YtTrack, String> {
    let key = w.key();
    if let Some(t) = FOUND.lock().get_or_insert_with(HashMap::new).get(&key) {
        return Ok(t.clone());
    }
    let first_artist = w.artist.split([',', '&']).next().unwrap_or(&w.artist).trim();
    let songs = yt.search_songs(&format!("{first_artist} {}", w.title)).await.map_err(|e| format!("{e:#}"))?;
    let found = best(w, &songs).ok_or_else(|| format!("“{}” by {} wasn't found on YouTube Music.", w.title, w.artist))?;
    log::info!("matched “{}” by {} → {} ({})", w.title, w.artist, found.video_id, found.artists.first().map(|a| a.name.as_str()).unwrap_or(""));
    FOUND.lock().get_or_insert_with(HashMap::new).insert(key, found.clone());
    Ok(found)
}

/// The match, carrying the wanted song's own details (for tags when downloaded).
pub fn as_download(w: &Wanted, found: &YtTrack) -> YtTrack {
    let mut t = found.clone();
    t.title = w.title.clone();
    t.artists = w.artist.split(", ").map(|n| YtArtist { name: n.trim().to_string(), ..Default::default() }).collect();
    if !w.album.is_empty() {
        t.album = w.album.clone();
    }
    if w.year.is_some() {
        t.year = w.year;
    }
    if w.track_no.is_some() {
        t.track_no = w.track_no;
    }
    if w.image.starts_with("https://") {
        t.thumbnail = w.image.clone();
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yt(id: &str, title: &str, artist: &str, secs: u64) -> YtTrack {
        YtTrack { video_id: id.into(), title: title.into(), artists: vec![YtArtist { name: artist.into(), ..Default::default() }], duration_sec: secs, available: true, ..Default::default() }
    }

    #[test]
    fn picks_the_right_version() {
        let w = Wanted { title: "Teardrop".into(), artist: "Massive Attack".into(), duration_ms: 330_000, ..Default::default() };
        let c = vec![
            yt("cover", "Teardrop", "Newton Faulkner", 330),
            yt("live", "Teardrop (Live)", "Massive Attack", 410),
            yt("orig", "Teardrop", "Massive Attack", 331),
            yt("edit", "Teardrop", "Massive Attack", 290),
        ];
        assert_eq!(best(&w, &c).unwrap().video_id, "orig");
        // Featured artists and remaster labels don't stop a match.
        let w2 = Wanted { title: "Glory Box - Remastered 2008".into(), artist: "Portishead".into(), duration_ms: 306_000, ..Default::default() };
        assert_eq!(best(&w2, &[yt("g", "Glory Box", "Portishead", 305)]).unwrap().video_id, "g");
        // No match is better than a wrong one.
        assert!(best(&w, &[yt("x", "Angel", "Massive Attack", 330)]).is_none());
    }
}
