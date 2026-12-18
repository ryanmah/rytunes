//! The YouTube Music landing page: artists and new releases picked from what
//! the person listens to. Seeds are their most played library artists; from
//! each we take recent releases and "Fans might also like" artists, then the
//! recent releases of the closest of those. Cached for a day.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use chrono::Datelike;
use serde::{Deserialize, Serialize};

use super::client::Client;
use super::parser::{YtAlbum, YtArtistResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecArtist {
    pub artist: YtArtistResult,
    /// The library artist that led here ("Because you listen to …").
    pub because: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct YtHome {
    pub generated_at: i64,
    pub seeds: Vec<String>,
    /// Recent releases by artists already in the library.
    pub new_from_your_artists: Vec<YtAlbum>,
    /// Related artists who aren't in the library yet.
    pub artists_for_you: Vec<RecArtist>,
    /// Recent releases by those related artists.
    pub new_for_you: Vec<YtAlbum>,
    /// YouTube Music's own New releases, for when there's little to go on.
    pub new_releases: Vec<YtAlbum>,
}

const SEEDS: usize = 6;
const RELATED_PAGES: usize = 8;

fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn read_cache(file: &Path) -> Option<YtHome> {
    let age = SystemTime::now().duration_since(std::fs::metadata(file).ok()?.modified().ok()?).ok()?;
    (age < Duration::from_secs(86400)).then(|| serde_json::from_slice(&std::fs::read(file).ok()?).ok())?
}

/// Picks seeds: the top few by plays, then a daily rotation through the rest
/// so the page changes from day to day.
pub fn pick_seeds(top: &[String]) -> Vec<String> {
    let fixed = top.len().min(3);
    let mut seeds: Vec<String> = top[..fixed].to_vec();
    let rest = &top[fixed..];
    if !rest.is_empty() {
        let day = (now() / 86400) as usize;
        for k in 0..(SEEDS - fixed).min(rest.len()) {
            seeds.push(rest[(day * 7 + k * 5) % rest.len()].clone());
        }
    }
    seeds.dedup();
    seeds
}

pub async fn build(client: &Client, top_artists: &[String], library_artists: &HashSet<String>) -> Result<YtHome> {
    let this_year = chrono::Utc::now().year();
    let recent = |a: &YtAlbum| a.year.map(|y| y >= this_year - 1).unwrap_or(false);
    let seeds = pick_seeds(top_artists);

    // Seed artists → their YouTube Music pages.
    let found = futures::future::join_all(seeds.iter().map(|n| client.find_artist(n))).await;
    let ids: Vec<(String, String)> = seeds
        .iter()
        .zip(found)
        .filter_map(|(name, r)| r.ok().flatten().map(|a| (name.clone(), a.browse_id)))
        .collect();
    let pages = futures::future::join_all(ids.iter().map(|(_, id)| client.artist(id))).await;

    let mut home = YtHome { generated_at: now(), seeds: seeds.clone(), ..Default::default() };
    let mut seen_albums = HashSet::new();
    let mut related: Vec<Vec<RecArtist>> = vec![];
    for ((seed, _), page) in ids.iter().zip(pages) {
        let Ok(page) = page else { continue };
        for a in page.albums.iter().filter(|a| recent(a)) {
            if seen_albums.insert(a.browse_id.clone()) {
                home.new_from_your_artists.push(a.clone());
            }
        }
        related.push(
            page.related
                .into_iter()
                .filter(|r| !library_artists.contains(&r.name.to_lowercase()))
                .map(|r| RecArtist { artist: r, because: seed.clone() })
                .collect(),
        );
    }
    // Interleave so every seed gets a say near the top.
    let mut seen_artists = HashSet::new();
    let longest = related.iter().map(|r| r.len()).max().unwrap_or(0);
    for i in 0..longest {
        for list in &related {
            if let Some(r) = list.get(i) {
                if seen_artists.insert(r.artist.browse_id.clone()) {
                    home.artists_for_you.push(r.clone());
                }
            }
        }
    }
    home.artists_for_you.truncate(24);

    // Recent releases by the closest related artists.
    let near: Vec<&RecArtist> = home.artists_for_you.iter().take(RELATED_PAGES).collect();
    let pages = futures::future::join_all(near.iter().map(|r| client.artist(&r.artist.browse_id))).await;
    for page in pages.into_iter().flatten() {
        for a in page.albums.iter().filter(|a| recent(a)).take(2) {
            if seen_albums.insert(a.browse_id.clone()) {
                home.new_for_you.push(a.clone());
            }
        }
    }
    let newest = |v: &mut Vec<YtAlbum>| v.sort_by(|a, b| b.year.cmp(&a.year));
    newest(&mut home.new_from_your_artists);
    newest(&mut home.new_for_you);
    home.new_from_your_artists.truncate(18);
    home.new_for_you.truncate(18);

    if let Ok(list) = client.new_releases().await {
        home.new_releases = list.into_iter().filter(|a| !seen_albums.contains(&a.browse_id)).take(18).collect();
    }
    Ok(home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_keep_the_top_three_and_rotate_the_rest() {
        let top: Vec<String> = (0..12).map(|i| format!("A{i}")).collect();
        let s = pick_seeds(&top);
        assert_eq!(&s[..3], &["A0", "A1", "A2"]);
        assert_eq!(s.len(), SEEDS);
        assert!(s[3..].iter().all(|x| top[3..].contains(x)));
        assert_eq!(pick_seeds(&top[..2]), vec!["A0", "A1"]);
        assert!(pick_seeds(&[]).is_empty());
    }
}
