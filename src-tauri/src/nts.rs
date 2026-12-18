//! NTS Radio: the two live channels, the Infinite Mixtapes, every show and
//! its archived episodes, from NTS's public API (www.nts.live/api/v2).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const API: &str = "https://www.nts.live/api/v2";
pub const LIVE_STREAMS: [(&str, &str); 2] = [
    ("1", "https://stream-relay-geo.ntslive.net/stream"),
    ("2", "https://stream-relay-geo.ntslive.net/stream2"),
];

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Slot {
    pub title: String,
    pub start: String,
    pub end: String,
    pub show_alias: String,
    pub episode_alias: String,
    pub image: String,
    pub genres: Vec<String>,
    pub location: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Channel {
    pub channel: String,
    pub stream_url: String,
    pub now: Slot,
    pub next: Vec<Slot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Mixtape {
    pub alias: String,
    pub title: String,
    pub subtitle: String,
    pub description: String,
    pub stream_url: String,
    pub image: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Show {
    pub alias: String,
    pub name: String,
    pub description: String,
    pub image: String,
    pub genres: Vec<String>,
    pub location: String,
    pub frequency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Episode {
    pub alias: String,
    pub show_alias: String,
    pub name: String,
    pub broadcast: String,
    pub image: String,
    pub genres: Vec<String>,
    pub description: String,
    /// SoundCloud / Mixcloud page yt-dlp can play; None when NTS has no audio for it.
    pub audio_url: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EpisodePage {
    pub episodes: Vec<Episode>,
    pub total: u64,
    pub offset: u64,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().trim().to_string()
}

fn image(v: &Value) -> String {
    let m = &v["media"];
    for k in ["picture_medium", "background_medium", "picture_medium_large", "picture_small", "background_small"] {
        if let Some(u) = m.get(k).and_then(|x| x.as_str()).filter(|u| !u.is_empty()) {
            return u.to_string();
        }
    }
    String::new()
}

fn genres(v: &Value) -> Vec<String> {
    v["genres"]
        .as_array()
        .map(|a| a.iter().filter_map(|g| g.get("value").and_then(|x| x.as_str())).map(|x| x.trim().to_string()).collect())
        .unwrap_or_default()
}

fn location(v: &Value) -> String {
    let long = s(v, "location_long");
    if long.is_empty() {
        s(v, "location_short")
    } else {
        long
    }
}

fn parse_slot(v: &Value) -> Slot {
    let d = &v["embeds"]["details"];
    Slot {
        title: s(v, "broadcast_title"),
        start: s(v, "start_timestamp"),
        end: s(v, "end_timestamp"),
        show_alias: s(d, "show_alias"),
        episode_alias: s(d, "episode_alias"),
        image: image(d),
        genres: genres(d),
        location: location(d),
        description: s(d, "description"),
    }
}

pub fn parse_live(v: &Value) -> Vec<Channel> {
    let mut out = vec![];
    for c in v["results"].as_array().cloned().unwrap_or_default() {
        let name = s(&c, "channel_name");
        let stream = LIVE_STREAMS.iter().find(|(n, _)| *n == name).map(|(_, u)| u.to_string()).unwrap_or_default();
        let mut next = vec![];
        for k in std::iter::once("next".to_string()).chain((2..=17).map(|i| format!("next{i}"))) {
            if let Some(slot) = c.get(&k) {
                next.push(parse_slot(slot));
            }
        }
        next.truncate(6);
        out.push(Channel { channel: name, stream_url: stream, now: parse_slot(&c["now"]), next });
    }
    out
}

pub fn parse_mixtapes(v: &Value) -> Vec<Mixtape> {
    v["results"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| Mixtape {
                    alias: s(m, "mixtape_alias"),
                    title: s(m, "title"),
                    subtitle: s(m, "subtitle"),
                    description: s(m, "description"),
                    stream_url: s(m, "audio_stream_endpoint"),
                    image: {
                        let md = &m["media"];
                        ["picture_medium", "picture_medium_large", "picture_small", "picture_thumb"]
                            .iter()
                            .find_map(|k| md.get(*k).and_then(|x| x.as_str()).filter(|u| !u.is_empty()))
                            .unwrap_or_default()
                            .to_string()
                    },
                })
                .filter(|m| !m.stream_url.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_shows(v: &Value) -> Vec<Show> {
    v["results"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|x| Show {
                    alias: s(x, "show_alias"),
                    name: s(x, "name"),
                    description: s(x, "description"),
                    image: image(x),
                    genres: genres(x),
                    location: location(x),
                    frequency: s(x, "frequency"),
                })
                .filter(|x| !x.alias.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_episodes(v: &Value) -> EpisodePage {
    let rs = &v["metadata"]["resultset"];
    EpisodePage {
        total: rs["count"].as_u64().unwrap_or(0),
        offset: rs["offset"].as_u64().unwrap_or(0),
        episodes: v["results"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|e| {
                        let src = e["audio_sources"].as_array().and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
                        let url = s(&src, "url");
                        Episode {
                            alias: s(e, "episode_alias"),
                            show_alias: s(e, "show_alias"),
                            name: s(e, "name"),
                            broadcast: s(e, "broadcast"),
                            image: image(e),
                            genres: genres(e),
                            description: s(e, "description"),
                            audio_url: (!url.is_empty()).then_some(url),
                            source: s(&src, "source"),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Episodes from NTS's search (`/search?types[]=episode`).
pub fn parse_search_episodes(v: &Value) -> Vec<Episode> {
    v["results"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|e| e["article_type"] == "episode")
                .filter_map(|e| {
                    let path = e["article"]["path"].as_str()?;
                    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
                    let (show, ep) = match parts.as_slice() {
                        ["shows", show, "episodes", ep] => (show.to_string(), ep.to_string()),
                        _ => return None,
                    };
                    let src = e["audio_sources"].as_array().and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
                    let url = s(&src, "url");
                    let img = &e["image"];
                    let image = ["medium", "medium_large", "large", "small"].iter().find_map(|k| img[*k].as_str().filter(|u| !u.is_empty())).unwrap_or_default().to_string();
                    let date = s(e, "local_date");
                    let broadcast = chrono::NaiveDate::parse_from_str(&date, "%d %b %Y").map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or(date);
                    Some(Episode {
                        alias: ep,
                        show_alias: show,
                        name: s(e, "title"),
                        broadcast,
                        image,
                        genres: e["genres"].as_array().map(|g| g.iter().filter_map(|x| x["name"].as_str()).map(|x| x.trim().to_string()).collect()).unwrap_or_default(),
                        description: e["description"]["highlight_plain"].as_str().unwrap_or_default().trim().to_string(),
                        audio_url: (!url.is_empty()).then_some(url),
                        source: s(&src, "source"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RadioSearch {
    pub shows: Vec<Show>,
    pub episodes: Vec<Episode>,
}

pub struct Client {
    http: reqwest::Client,
    cache_dir: PathBuf,
}

const SHOWS_CACHE_DAYS: u64 = 7;

impl Client {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            http: reqwest::Client::builder()
                .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION"), " ( https://github.com/ryanmah/strawberry )"))
                .timeout(Duration::from_secs(20))
                .build()
                .expect("http client"),
            cache_dir,
        }
    }

    async fn get(&self, path: &str) -> Result<Value> {
        if let Some(v) = fixture(path) {
            return Ok(v);
        }
        let resp = self.http.get(format!("{API}{path}")).send().await.map_err(|e| anyhow!("Couldn't reach NTS: {e}"))?;
        if !resp.status().is_success() {
            return Err(anyhow!("NTS answered {}", resp.status()));
        }
        Ok(resp.json().await?)
    }

    /// Shows whose name, genres or description match (from the cached show
    /// list), plus matching episodes from NTS's search.
    pub async fn search(&self, q: &str) -> Result<RadioSearch> {
        let needle = q.trim().to_lowercase();
        let words: Vec<&str> = needle.split_whitespace().collect();
        let path = format!("/search?q={}&version=2&offset=0&limit=24&types[]=episode", urlencoding::encode(q.trim()));
        let (shows, episodes) = futures::join!(self.all_shows(false), self.get(&path));
        let mut shows: Vec<(u8, Show)> = shows
            .unwrap_or_default()
            .into_iter()
            .filter_map(|sh| {
                let name = sh.name.to_lowercase();
                let rank = if name == needle {
                    0
                } else if name.contains(&needle) {
                    1
                } else if words.iter().all(|w| name.contains(w) || sh.genres.iter().any(|g| g.to_lowercase().contains(w))) {
                    2
                } else if words.iter().all(|w| sh.description.to_lowercase().contains(w)) {
                    3
                } else {
                    return None;
                };
                Some((rank, sh))
            })
            .collect();
        shows.sort_by_key(|(r, _)| *r);
        Ok(RadioSearch {
            shows: shows.into_iter().take(18).map(|(_, s)| s).collect(),
            episodes: episodes.map(|v| parse_search_episodes(&v)).unwrap_or_default(),
        })
    }

    pub async fn live(&self) -> Result<Vec<Channel>> {
        Ok(parse_live(&self.get("/live").await?))
    }

    pub async fn mixtapes(&self) -> Result<Vec<Mixtape>> {
        Ok(parse_mixtapes(&self.get("/mixtapes").await?))
    }

    pub async fn episodes(&self, show: &str, offset: u64) -> Result<EpisodePage> {
        Ok(parse_episodes(&self.get(&format!("/shows/{show}/episodes?offset={offset}&limit=12")).await?))
    }

    pub async fn show(&self, alias: &str) -> Result<Show> {
        let v = self.get(&format!("/shows/{alias}")).await?;
        parse_shows(&serde_json::json!({ "results": [v] })).into_iter().next().ok_or_else(|| anyhow!("Show not found"))
    }

    fn cache_file(&self) -> PathBuf {
        self.cache_dir.join("nts-shows.json")
    }

    /// Every NTS show, A–Z. Read from a week-old cache when there is one; the
    /// API pages in small chunks, so a refresh fetches several pages at once.
    pub async fn all_shows(&self, refresh: bool) -> Result<Vec<Show>> {
        let file = self.cache_file();
        if !refresh {
            if let Some(shows) = read_cache(&file) {
                return Ok(shows);
            }
        }
        let first = self.get("/shows?offset=0&limit=50").await?;
        let rs = &first["metadata"]["resultset"];
        let total = rs["count"].as_u64().unwrap_or(0);
        let mut shows = parse_shows(&first);
        let step = (shows.len() as u64).max(1);
        let mut offsets: Vec<u64> = (1..).map(|i| i * step).take_while(|o| *o < total).collect();
        while !offsets.is_empty() {
            let batch: Vec<u64> = offsets.drain(..offsets.len().min(6)).collect();
            let mut set = tokio::task::JoinSet::new();
            for o in batch {
                let http = self.http.clone();
                set.spawn(async move {
                    let path = format!("/shows?offset={o}&limit=50");
                    let v = match fixture(&path) {
                        Some(v) => v,
                        None => http.get(format!("{API}{path}")).send().await.ok()?.json::<Value>().await.ok()?,
                    };
                    Some((o, parse_shows(&v)))
                });
            }
            let mut pages: Vec<(u64, Vec<Show>)> = vec![];
            while let Some(r) = set.join_next().await {
                if let Ok(Some(p)) = r {
                    pages.push(p);
                }
            }
            pages.sort_by_key(|(o, _)| *o);
            for (_, p) in pages {
                shows.extend(p);
            }
        }
        let mut seen = std::collections::HashSet::new();
        shows.retain(|s| seen.insert(s.alias.clone()));
        shows.sort_by_key(|s| s.name.to_lowercase());
        if !shows.is_empty() {
            let _ = std::fs::create_dir_all(&self.cache_dir);
            let _ = std::fs::write(&file, serde_json::to_vec(&shows)?);
        }
        Ok(shows)
    }
}

fn read_cache(file: &Path) -> Option<Vec<Show>> {
    let age = SystemTime::now().duration_since(std::fs::metadata(file).ok()?.modified().ok()?).ok()?;
    if age > Duration::from_secs(SHOWS_CACHE_DAYS * 86400) {
        return None;
    }
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Debug builds only: answer from RYTUNES_NTS_FIXTURES (keys live, mixtapes,
/// shows, episodes, show) so the Radio screens can be exercised offline.
fn fixture(path: &str) -> Option<Value> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let all: Value = serde_json::from_str(&std::fs::read_to_string(std::env::var("RYTUNES_NTS_FIXTURES").ok()?).ok()?).ok()?;
    let key = if path.starts_with("/search") {
        "search"
    } else if path.starts_with("/live") {
        "live"
    } else if path.starts_with("/mixtapes") {
        "mixtapes"
    } else if path.contains("/episodes") {
        "episodes"
    } else if path.starts_with("/shows?") {
        if !path.contains("offset=0&") {
            return Some(serde_json::json!({ "results": [] }));
        }
        "shows"
    } else {
        "show"
    };
    all.get(key).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx() -> Value {
        serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/nts_responses.json")).unwrap()).unwrap()
    }

    #[test]
    fn search_episodes() {
        let eps = parse_search_episodes(&fx()["search"]);
        assert_eq!(eps.len(), 2, "shows are skipped");
        assert_eq!(eps[0].show_alias, "floating-points");
        assert_eq!(eps[0].alias, "floating-points-21st-september-2026");
        assert_eq!(eps[0].broadcast, "2026-09-21");
        assert_eq!(eps[0].genres, vec!["House", "Soul"]);
        assert!(eps[0].audio_url.is_some() && eps[1].audio_url.is_none());
    }

    #[test]
    fn live_channels() {
        let c = parse_live(&fx()["live"]);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].channel, "1");
        assert_eq!(c[0].stream_url, "https://stream-relay-geo.ntslive.net/stream");
        assert_eq!(c[0].now.title, "AN1MA W/ MOLINARO (R)");
        assert_eq!(c[0].now.genres, vec!["Ambient"]);
        assert_eq!(c[0].now.show_alias, "anima");
        assert_eq!(c[0].next.len(), 2);
        assert_eq!(c[1].stream_url, "https://stream-relay-geo.ntslive.net/stream2");
    }

    #[test]
    fn mixtapes_and_shows() {
        let m = parse_mixtapes(&fx()["mixtapes"]);
        assert_eq!(m[0].alias, "poolside");
        assert_eq!(m[0].stream_url, "https://stream-mixtape-geo.ntslive.net/mixtape4");
        let s = parse_shows(&fx()["shows"]);
        assert_eq!(s[0].alias, "100-elements");
        assert_eq!(s[0].location, "New York");
        assert_eq!(s[0].genres, vec!["Beats", "Hip Hop"]);
        assert!(s[0].image.contains("400x400"));
    }

    #[test]
    fn episodes() {
        let p = parse_episodes(&fx()["episodes"]);
        assert_eq!(p.total, 68);
        assert_eq!(p.episodes[0].alias, "100-elements-9th-october-2026");
        assert!(p.episodes[0].audio_url.as_deref().unwrap().contains("soundcloud.com"));
        assert_eq!(p.episodes[1].audio_url, None);
    }
}
