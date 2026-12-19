//! Looking songs up on MusicBrainz to fill in their tags ("Auto tag").
//! MusicBrainz asks for at most one request a second and a descriptive
//! user agent; both are kept here.

use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;

use crate::library::Track;

fn base() -> String {
    if cfg!(debug_assertions) {
        if let Ok(u) = std::env::var("RYTUNES_MB_URL") {
            return u;
        }
    }
    "https://musicbrainz.org".into()
}

static LAST: Mutex<Option<Instant>> = Mutex::new(None);

async fn get(path_and_query: &str) -> Result<Value, String> {
    // One request a second, as MusicBrainz asks.
    let wait = {
        let mut last = LAST.lock();
        let now = Instant::now();
        let next = last.map(|l| l + Duration::from_millis(1100)).filter(|n| *n > now);
        *last = Some(next.unwrap_or(now));
        next.map(|n| n - now)
    };
    if let Some(w) = wait {
        tokio::time::sleep(w).await;
    }
    let client = reqwest::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION"), " ( https://github.com/ryanmah/strawberry )"))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let r = client.get(format!("{}{path_and_query}", base())).send().await.map_err(|e| format!("Couldn't reach MusicBrainz: {e}"))?;
    if r.status() == 503 {
        return Err("MusicBrainz is busy; try again in a moment.".into());
    }
    r.error_for_status().map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())
}

/// A MusicBrainz request (rate-limited like the rest).
pub async fn get_json(path_and_query: &str) -> Result<Value, String> {
    get(path_and_query).await
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub title: String,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub year: Option<u32>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub release_type: String,
    pub score: u32,
    pub length_sec: Option<u64>,
    /// Cover Art Archive front cover of the release group.
    pub cover: String,
}

fn credit(v: &Value) -> String {
    v.as_array()
        .map(|a| a.iter().map(|c| format!("{}{}", c["name"].as_str().unwrap_or_default(), c["joinphrase"].as_str().unwrap_or_default())).collect::<String>())
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn q(s: &str) -> String {
    s.replace(['"', '\\'], " ").trim().to_string()
}

/// Titles that are really file names: "03 - Angel" → "Angel".
pub fn clean_title(t: &str) -> String {
    let s = t.trim();
    let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
    // Only "03 - Angel", "03. Angel", "03_Angel": not "99 Problems".
    let after = &s[digits..];
    if digits > 0 && digits <= 3 && (after.starts_with(" - ") || after.starts_with(". ") || after.starts_with('_') || after.starts_with('-')) {
        let rest = after.trim_start_matches([' ', '.', '-', '_']).trim();
        if !rest.is_empty() {
            return rest.to_string();
        }
    }
    s.to_string()
}

pub fn parse(v: &Value) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = vec![];
    for rec in v["recordings"].as_array().into_iter().flatten() {
        let score = rec["score"].as_u64().unwrap_or(0) as u32;
        if score < 50 {
            continue;
        }
        let artist = credit(&rec["artist-credit"]);
        let length = rec["length"].as_u64().map(|ms| ms / 1000);
        let mut releases: Vec<&Value> = rec["releases"].as_array().into_iter().flatten().collect();
        // Official albums first, then singles/EPs, then the rest.
        releases.sort_by_key(|r| {
            let official = r["status"].as_str() == Some("Official");
            let kind = r["release-group"]["primary-type"].as_str().unwrap_or("");
            let secondary = r["release-group"]["secondary-types"].as_array().is_some_and(|a| !a.is_empty());
            (!official, secondary, match kind { "Album" => 0, "EP" => 1, "Single" => 2, _ => 3 }, r["date"].as_str().unwrap_or("9999").to_string())
        });
        for r in releases.into_iter().take(3) {
            let media = &r["media"][0];
            let c = Candidate {
                title: rec["title"].as_str().unwrap_or_default().to_string(),
                artist: artist.clone(),
                album_artist: Some(credit(&r["artist-credit"])).filter(|s| !s.is_empty()).unwrap_or_else(|| artist.clone()),
                album: r["title"].as_str().unwrap_or_default().to_string(),
                year: r["date"].as_str().and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()),
                track_no: media["track"][0]["number"].as_str().and_then(|n| n.parse().ok()).or_else(|| media["track-offset"].as_u64().map(|o| o as u32 + 1)),
                disc_no: media["position"].as_u64().map(|p| p as u32),
                release_type: r["release-group"]["primary-type"].as_str().unwrap_or_default().to_string(),
                score,
                length_sec: length,
                cover: r["release-group"]["id"].as_str().map(|id| format!("https://coverartarchive.org/release-group/{id}/front-500")).unwrap_or_default(),
            };
            if !out.iter().any(|o| o.title == c.title && o.album == c.album && o.year == c.year) {
                out.push(c);
            }
        }
    }
    out.truncate(12);
    out
}

/// Candidates for a library song, best first.
pub async fn lookup(t: &Track) -> Result<Vec<Candidate>, String> {
    let title = clean_title(&t.title);
    if title.is_empty() {
        return Err("This song has no title to look up.".into());
    }
    let mut query = format!("recording:\"{}\"", q(&title));
    let artist = if t.artist.is_empty() || t.artist.eq_ignore_ascii_case("unknown artist") { "" } else { t.artist.as_str() };
    if !artist.is_empty() {
        query.push_str(&format!(" AND artist:\"{}\"", q(artist)));
    }
    if t.duration_ms > 0 {
        let s = t.duration_ms;
        query.push_str(&format!(" AND dur:[{} TO {}]", s.saturating_sub(5000), s + 5000));
    }
    let v = get(&format!("/ws/2/recording?fmt=json&limit=8&query={}", urlencoding::encode(&query))).await?;
    let mut c = parse(&v);
    // A song's own album, when it has one, ranks first.
    let album = t.album.to_lowercase();
    if !album.is_empty() {
        c.sort_by_key(|x| (x.album.to_lowercase() != album, std::cmp::Reverse(x.score)));
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_recordings() {
        let v = json!({ "recordings": [
            { "score": 100, "title": "Angel", "length": 379000, "artist-credit": [{ "name": "Massive Attack", "joinphrase": "" }],
              "releases": [
                { "title": "Angel (remix)", "status": "Official", "date": "1998", "release-group": { "id": "rg2", "primary-type": "Single" }, "media": [{ "position": 1, "track": [{ "number": "1" }] }] },
                { "title": "Mezzanine", "status": "Official", "date": "1998-04-20", "release-group": { "id": "rg1", "primary-type": "Album" }, "media": [{ "position": 1, "track": [{ "number": "1" }] }] },
                { "title": "Best Of", "status": "Official", "date": "2006", "release-group": { "id": "rg3", "primary-type": "Album", "secondary-types": ["Compilation"] }, "media": [{ "position": 2, "track": [{ "number": "4" }] }] }
              ] },
            { "score": 20, "title": "Angel", "artist-credit": [{ "name": "Someone" }], "releases": [] }
        ]});
        let c = parse(&v);
        assert_eq!(c.len(), 3);
        assert_eq!((c[0].album.as_str(), c[0].year, c[0].track_no), ("Mezzanine", Some(1998), Some(1)), "the official album comes first");
        assert_eq!(c[0].cover, "https://coverartarchive.org/release-group/rg1/front-500");
        assert_eq!(c[2].disc_no, Some(2));
        assert_eq!(clean_title("03 - Angel"), "Angel");
        assert_eq!(clean_title("1999"), "1999", "a number-only title stays");
        assert_eq!(clean_title("99 Problems"), "99 Problems");
    }
}
