//! Radio stations from the Radio Browser directory (radio-browser.info):
//! a free, community-run list of ~50,000 internet radio stations.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const SERVERS: &[&str] = &[
    "https://de1.api.radio-browser.info",
    "https://de2.api.radio-browser.info",
    "https://fi1.api.radio-browser.info",
    "https://nl1.api.radio-browser.info",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Station {
    pub uuid: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub favicon: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub country_code: String,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub bitrate: u32,
    #[serde(default)]
    pub votes: u64,
    #[serde(default)]
    pub clicks: u64,
}

/// Browse categories (Radio Browser tags), with the label shown for each.
pub const CATEGORIES: &[(&str, &str)] = &[
    ("Pop", "pop"), ("Rock", "rock"), ("Jazz", "jazz"), ("Classical", "classical"), ("Electronic", "electronic"),
    ("Hip-hop", "hip hop"), ("Dance", "dance"), ("House", "house"), ("Techno", "techno"), ("Ambient", "ambient"),
    ("Chillout", "chillout"), ("Lo-fi", "lofi"), ("Soul", "soul"), ("Funk", "funk"), ("R&B", "rnb"), ("Reggae", "reggae"),
    ("Blues", "blues"), ("Country", "country"), ("Folk", "folk"), ("Indie", "indie"), ("Metal", "metal"), ("Punk", "punk"),
    ("Latin", "latin"), ("World", "world music"), ("80s", "80s"), ("90s", "90s"), ("Oldies", "oldies"),
    ("News", "news"), ("Talk", "talk"), ("Sports", "sports"), ("College", "college radio"), ("Community", "community radio"),
];

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().trim().to_string()
}

/// One station from the API, or None when ryTunes can't play it (HLS,
/// HE-AAC, Opus and other codecs the decoder doesn't have).
pub fn parse_station(v: &Value) -> Option<Station> {
    if v["hls"].as_i64() == Some(1) || v["lastcheckok"].as_i64() == Some(0) {
        return None;
    }
    let codec = s(v, "codec").to_uppercase();
    if !matches!(codec.as_str(), "MP3" | "AAC" | "OGG" | "FLAC") {
        return None;
    }
    let url = Some(s(v, "url_resolved")).filter(|u| !u.is_empty()).unwrap_or_else(|| s(v, "url"));
    if !url.starts_with("http") || url.contains(".m3u8") {
        return None;
    }
    let name = s(v, "name");
    if name.is_empty() {
        return None;
    }
    Some(Station {
        uuid: s(v, "stationuuid"),
        name,
        url,
        favicon: s(v, "favicon"),
        homepage: s(v, "homepage"),
        tags: s(v, "tags").split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).take(8).collect(),
        country: s(v, "country"),
        country_code: s(v, "countrycode"),
        codec,
        bitrate: v["bitrate"].as_u64().unwrap_or(0) as u32,
        votes: v["votes"].as_u64().unwrap_or(0),
        clicks: v["clickcount"].as_u64().unwrap_or(0),
    })
}

/// Playable stations, without the directory's many duplicate entries.
pub fn parse_stations(v: &Value) -> Vec<Station> {
    let mut seen = std::collections::HashSet::new();
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(parse_station)
                .filter(|st| seen.insert(st.name.to_lowercase().split_whitespace().collect::<String>()) && seen.insert(st.url.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The tags a listener seems to like, most frequent first, from their
/// presets (counted double) and recently played stations.
pub fn favourite_tags(presets: &[Station], recent: &[Station]) -> Vec<String> {
    let mut counts: std::collections::HashMap<String, usize> = Default::default();
    for (list, weight) in [(presets, 2), (recent, 1)] {
        for st in list {
            for t in st.tags.iter().take(4) {
                let t = t.to_lowercase();
                if t.len() > 1 && !matches!(t.as_str(), "radio" | "music" | "fm" | "am" | "various" | "public radio") {
                    *counts.entry(t).or_default() += weight;
                }
            }
        }
    }
    let mut v: Vec<(String, usize)> = counts.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.into_iter().map(|(t, _)| t).take(4).collect()
}

pub struct Client {
    http: reqwest::Client,
    server: AtomicUsize,
    fixtures: Option<Value>,
}

impl Client {
    pub fn new() -> Self {
        let fixtures = if cfg!(debug_assertions) {
            std::env::var("RYTUNES_RADIO_FIXTURES").ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok())
        } else {
            None
        };
        Self {
            http: reqwest::Client::builder()
                .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION"), " (github.com/ryanmah/strawberry)"))
                .connect_timeout(Duration::from_secs(6))
                .timeout(Duration::from_secs(15))
                .build()
                .expect("http client"),
            server: AtomicUsize::new(0),
            fixtures,
        }
    }

    /// GETs `path` from the first directory server that answers.
    async fn get(&self, path: &str) -> Result<Value> {
        if let Some(fx) = &self.fixtures {
            let key = path.split('?').next().unwrap_or(path).trim_start_matches("/json/");
            let key = if key.starts_with("stations/search") {
                if path.contains("tag=") { "tag" } else if path.contains("countrycode=") { "local" } else { "search" }
            } else if key.starts_with("stations/topclick") {
                "world"
            } else {
                key
            };
            return fx.get(key).cloned().ok_or_else(|| anyhow!("no fixture for {key}"));
        }
        let start = self.server.load(Ordering::Relaxed);
        let mut last = anyhow!("no radio directory server answered");
        for i in 0..SERVERS.len() {
            let idx = (start + i) % SERVERS.len();
            match self.http.get(format!("{}{}", SERVERS[idx], path)).send().await.and_then(|r| r.error_for_status()) {
                Ok(r) => {
                    self.server.store(idx, Ordering::Relaxed);
                    return Ok(r.json().await?);
                }
                Err(e) => last = anyhow!("The radio directory didn't answer: {e}"),
            }
        }
        Err(last)
    }

    async fn stations(&self, path: &str) -> Result<Vec<Station>> {
        Ok(parse_stations(&self.get(path).await?))
    }

    pub async fn search(&self, q: &str) -> Result<Vec<Station>> {
        let q = urlencoding::encode(q.trim());
        let name_path = format!("/json/stations/search?name={q}&order=clickcount&reverse=true&hidebroken=true&limit=80");
        let tag_path = format!("/json/stations/search?tag={q}&order=clickcount&reverse=true&hidebroken=true&limit=30");
        let (by_name, by_tag) = futures::join!(self.stations(&name_path), self.stations(&tag_path));
        let mut out = by_name?;
        for st in by_tag.unwrap_or_default() {
            if !out.iter().any(|o| o.uuid == st.uuid || o.name.eq_ignore_ascii_case(&st.name)) {
                out.push(st);
            }
        }
        Ok(out)
    }

    pub async fn by_tag(&self, tag: &str, limit: usize) -> Result<Vec<Station>> {
        self.stations(&format!(
            "/json/stations/search?tag={}&tagExact=true&order=clickcount&reverse=true&hidebroken=true&limit={limit}",
            urlencoding::encode(tag)
        ))
        .await
    }

    pub async fn popular_in(&self, country_code: &str, limit: usize) -> Result<Vec<Station>> {
        self.stations(&format!("/json/stations/search?countrycode={}&order=clickcount&reverse=true&hidebroken=true&limit={limit}", urlencoding::encode(country_code)))
            .await
    }

    pub async fn popular(&self, limit: usize) -> Result<Vec<Station>> {
        self.stations(&format!("/json/stations/topclick?hidebroken=true&limit={limit}")).await
    }

    /// Stations matching the listener's favourite tags, best known first,
    /// leaving out ones they already have.
    pub async fn for_you(&self, tags: &[String], exclude: &[String]) -> Vec<Station> {
        let lists = futures::future::join_all(tags.iter().map(|t| self.by_tag(t, 16))).await;
        let lists: Vec<Vec<Station>> = lists.into_iter().map(|l| l.unwrap_or_default()).collect();
        // Interleave so every tag is represented near the top.
        let mut out: Vec<Station> = vec![];
        for i in 0..16 {
            for l in &lists {
                if let Some(st) = l.get(i) {
                    if !exclude.contains(&st.uuid) && !out.iter().any(|o| o.uuid == st.uuid || o.name.eq_ignore_ascii_case(&st.name)) {
                        out.push(st.clone());
                    }
                }
            }
        }
        out.truncate(24);
        out
    }

    /// Tells the directory a station was played (its popularity ranking).
    pub async fn count_click(&self, uuid: &str) {
        if self.fixtures.is_none() && !uuid.is_empty() {
            let _ = self.get(&format!("/json/url/{uuid}")).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_playable_unique_stations() {
        let v = json!([
            {"stationuuid": "a", "name": "Jazz FM", "url": "http://x/jazz.pls", "url_resolved": "http://x/jazz", "codec": "MP3", "bitrate": 128, "tags": "jazz, smooth jazz,", "countrycode": "GB", "clickcount": 900, "lastcheckok": 1},
            {"stationuuid": "b", "name": "Jazz  FM", "url_resolved": "http://y/jazz", "codec": "MP3", "lastcheckok": 1},
            {"stationuuid": "c", "name": "HLS One", "url_resolved": "http://x/a.m3u8", "codec": "AAC", "hls": 1},
            {"stationuuid": "d", "name": "HE-AAC", "url_resolved": "http://x/he", "codec": "AAC+", "lastcheckok": 1},
            {"stationuuid": "e", "name": "Broken", "url_resolved": "http://x/b", "codec": "MP3", "lastcheckok": 0},
            {"stationuuid": "f", "name": "Opus", "url_resolved": "http://x/o", "codec": "OPUS"},
            {"stationuuid": "g", "name": "Classic", "url_resolved": "https://x/c", "codec": "ogg", "tags": ""}
        ]);
        let st = parse_stations(&v);
        assert_eq!(st.iter().map(|s| s.uuid.as_str()).collect::<Vec<_>>(), vec!["a", "g"]);
        assert_eq!(st[0].url, "http://x/jazz");
        assert_eq!(st[0].tags, vec!["jazz", "smooth jazz"]);
        assert_eq!(st[1].codec, "OGG");
    }

    #[test]
    fn favourite_tags_weigh_presets() {
        let mk = |tags: &[&str]| Station { tags: tags.iter().map(|t| t.to_string()).collect(), ..Default::default() };
        let presets = vec![mk(&["jazz", "radio"]), mk(&["Jazz", "soul"])];
        let recent = vec![mk(&["house"]), mk(&["house"]), mk(&["soul"])];
        assert_eq!(favourite_tags(&presets, &recent), vec!["jazz", "soul", "house"]);
    }
}
