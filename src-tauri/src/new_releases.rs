//! New from your artists: recent and upcoming albums and EPs by the artists
//! you play most, have favourited or played lately, found on MusicBrainz (which
//! has exact release dates). Checked at most once a day in the background and
//! kept, so Home shows them straight away.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::mvp::{norm, Seed};
use crate::tagging;

/// How far back a release counts as new, and how far ahead an announced one shows.
pub const NEW_DAYS: i64 = 120;
pub const SOON_DAYS: i64 = 60;
/// Artists checked: the ones you play most.
const ARTISTS: usize = 40;
/// An artist's MusicBrainz id is looked up again after this many days.
const ID_DAYS: i64 = 90;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Release {
    /// MusicBrainz release group.
    pub id: String,
    pub title: String,
    pub artist: String,
    /// "Album" or "EP".
    pub kind: String,
    /// YYYY-MM-DD.
    pub date: String,
    /// Cover Art Archive front cover (may not exist).
    pub cover: String,
    /// "You play Daft Punk a lot"…
    pub why: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ArtistId {
    /// None: MusicBrainz has no confident match.
    mbid: Option<String>,
    checked_day: i64,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Store {
    /// Day number (days since 1970) of the last full check.
    pub checked_day: i64,
    pub releases: Vec<Release>,
    ids: HashMap<String, ArtistId>,
}

pub fn path(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("new_releases.json")
}

pub fn load(data_dir: &std::path::Path) -> Store {
    std::fs::read(path(data_dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(data_dir: &std::path::Path, s: &Store) {
    if let Ok(b) = serde_json::to_vec(s) {
        let _ = std::fs::write(path(data_dir), b);
    }
}

pub fn today() -> i64 {
    (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) / 86400) as i64
}

/// Day number of a MusicBrainz date. Only full dates count: "2025" or
/// "2025-03" can't say whether it's new.
fn day_of(date: &str) -> Option<i64> {
    let mut p = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

/// The shown releases: new (or due soon), not already in the library, newest first.
pub fn shown(s: &Store, owned: &HashSet<(String, String)>) -> Vec<Release> {
    let t = today();
    let mut v: Vec<Release> = s
        .releases
        .iter()
        .filter(|r| day_of(&r.date).is_some_and(|d| d >= t - NEW_DAYS && d <= t + SOON_DAYS))
        .filter(|r| !owned.contains(&(norm(&r.artist), norm(&r.title))))
        .cloned()
        .collect();
    // Out now (newest first), then coming soon (soonest first).
    let iso = today_iso();
    v.sort_by(|a, b| match (a.date <= iso, b.date <= iso) {
        (true, true) => b.date.cmp(&a.date),
        (false, false) => a.date.cmp(&b.date),
        (x, _) => x.cmp(&false).reverse(),
    });
    v
}

/// Today as YYYY-MM-DD (UTC).
fn today_iso() -> String {
    let z = today() + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// The artist's MusicBrainz id, if one result is a confident match by name.
async fn artist_id(name: &str) -> Result<Option<String>, String> {
    let q = format!("artist:\"{}\"", name.replace('"', ""));
    let v = tagging::get_json(&format!("/ws/2/artist?fmt=json&limit=5&query={}", urlencoding::encode(&q))).await?;
    let want = norm(name);
    Ok(v["artists"].as_array().into_iter().flatten().find(|a| {
        a["score"].as_u64().unwrap_or(0) >= 90
            && (norm(a["name"].as_str().unwrap_or("")) == want || a["aliases"].as_array().into_iter().flatten().any(|al| norm(al["name"].as_str().unwrap_or("")) == want))
    }).and_then(|a| a["id"].as_str().map(String::from)))
}

/// An artist's studio albums and EPs with a full date (no compilations,
/// live albums, remixes or soundtracks).
async fn releases_of(mbid: &str, artist: &str, why: &str) -> Result<Vec<Release>, String> {
    let v = tagging::get_json(&format!("/ws/2/release-group?fmt=json&limit=100&artist={mbid}&type=album|ep")).await?;
    Ok(parse_groups(&v, artist, why))
}

fn parse_groups(v: &Value, artist: &str, why: &str) -> Vec<Release> {
    v["release-groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| g["secondary-types"].as_array().is_none_or(|t| t.is_empty()))
        .filter_map(|g| {
            let date = g["first-release-date"].as_str().unwrap_or("");
            day_of(date)?;
            let id = g["id"].as_str()?.to_string();
            Some(Release {
                cover: format!("https://coverartarchive.org/release-group/{id}/front-250"),
                id,
                title: g["title"].as_str().unwrap_or("").to_string(),
                artist: artist.to_string(),
                kind: g["primary-type"].as_str().unwrap_or("Album").to_string(),
                date: date.to_string(),
                why: why.to_string(),
            })
        })
        .collect()
}

/// Checks the artists you listen to most for new releases. `on_found` gets the
/// list so far after each artist, so Home can fill in as it goes.
pub async fn refresh(mut store: Store, seeds: Vec<Seed>, mut on_found: impl FnMut(&Store)) -> Store {
    let t = today();
    let mut seeds = seeds;
    seeds.sort_by(|a, b| b.weight.partial_cmp(&a.weight).unwrap_or(std::cmp::Ordering::Equal));
    seeds.truncate(ARTISTS);
    let mut found: Vec<Release> = vec![];
    for seed in &seeds {
        let key = norm(&seed.name);
        let known = store.ids.get(&key).filter(|i| t - i.checked_day < ID_DAYS).map(|i| i.mbid.clone());
        let mbid = match known {
            Some(m) => m,
            None => match artist_id(&seed.name).await {
                Ok(m) => {
                    store.ids.insert(key.clone(), ArtistId { mbid: m.clone(), checked_day: t });
                    m
                }
                Err(e) => {
                    log::info!("new releases: {}: {e}", seed.name);
                    continue;
                }
            },
        };
        let Some(mbid) = mbid else { continue };
        match releases_of(&mbid, &seed.name, &seed.why).await {
            Ok(rs) => {
                found.extend(rs.into_iter().filter(|r| day_of(&r.date).is_some_and(|d| d >= t - NEW_DAYS && d <= t + SOON_DAYS)));
                // Shown as it fills in; the old list stays until this one's done.
                let mut partial = Store { checked_day: store.checked_day, releases: merge(&store.releases, &found), ids: HashMap::new() };
                std::mem::swap(&mut partial.ids, &mut store.ids);
                on_found(&partial);
                std::mem::swap(&mut partial.ids, &mut store.ids);
            }
            Err(e) => log::info!("new releases: {}: {e}", seed.name),
        }
    }
    store.releases = found;
    store.checked_day = t;
    store
}

/// The new list so far, plus the old one's entries not checked again yet.
fn merge(old: &[Release], new: &[Release]) -> Vec<Release> {
    let artists: HashSet<String> = new.iter().map(|r| norm(&r.artist)).collect();
    let mut v: Vec<Release> = old.iter().filter(|r| !artists.contains(&norm(&r.artist))).cloned().collect();
    v.extend(new.iter().cloned());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_to_days() {
        assert_eq!(day_of("1970-01-01"), Some(0));
        assert_eq!(day_of("2000-03-01"), Some(11017));
        assert_eq!(day_of("2026-12-28"), Some(20815));
        assert_eq!(day_of("2025"), None);
        assert_eq!(day_of("2025-06"), None);
    }

    #[test]
    fn keeps_studio_albums_and_eps_with_full_dates() {
        let v = serde_json::json!({ "release-groups": [
            { "id": "a", "title": "New One", "primary-type": "Album", "secondary-types": [], "first-release-date": "2026-11-20" },
            { "id": "b", "title": "Live!", "primary-type": "Album", "secondary-types": ["Live"], "first-release-date": "2026-11-01" },
            { "id": "c", "title": "Hits", "primary-type": "Album", "secondary-types": ["Compilation"], "first-release-date": "2026-10-01" },
            { "id": "d", "title": "Some Year", "primary-type": "Album", "first-release-date": "2026" },
            { "id": "e", "title": "Short", "primary-type": "EP", "first-release-date": "2026-12-01" }
        ]});
        let r = parse_groups(&v, "Kilo Mango", "You play Kilo Mango a lot");
        assert_eq!(r.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), ["New One", "Short"]);
        assert_eq!(r[0].cover, "https://coverartarchive.org/release-group/a/front-250");
        assert_eq!(r[1].kind, "EP");
    }

    #[test]
    fn shows_new_and_soon_but_not_owned_or_old() {
        let t = today();
        let date = |d: i64| {
            // Back from a day number to a date, by search (fine for a test).
            let mut y = 1970;
            while day_of(&format!("{}-01-01", y + 1)).unwrap() <= d { y += 1; }
            let mut m = 1;
            while m < 12 && day_of(&format!("{y}-{:02}-01", m + 1)).unwrap() <= d { m += 1; }
            let first = day_of(&format!("{y}-{m:02}-01")).unwrap();
            format!("{y}-{m:02}-{:02}", d - first + 1)
        };
        let r = |title: &str, d: i64| Release { title: title.into(), artist: "A".into(), date: date(d), ..Default::default() };
        let store = Store { releases: vec![r("Old", t - 400), r("Recent", t - 10), r("Owned", t - 5), r("Soon", t + 20), r("Far", t + 300)], ..Default::default() };
        let owned: HashSet<_> = [(norm("A"), norm("Owned"))].into_iter().collect();
        let got: Vec<_> = shown(&store, &owned).into_iter().map(|x| x.title).collect();
        assert_eq!(got, ["Recent", "Soon"]);
        assert_eq!(day_of(&today_iso()), Some(t));
    }
}
