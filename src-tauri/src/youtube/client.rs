//! InnerTube client for music.youtube.com (the WEB_REMIX client, no sign-in).

use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use serde_json::{json, Value};

use super::parser::{self, SearchFilter, YtAlbum, YtArtistPage, YtArtistResult, YtTrack};

const API: &str = "https://music.youtube.com/youtubei/v1";
const ORIGIN: &str = "https://music.youtube.com";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";

pub struct Client {
    http: reqwest::Client,
    visitor: Mutex<Option<String>>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub songs: Vec<YtTrack>,
    pub albums: Vec<YtAlbum>,
    pub artists: Vec<YtArtistResult>,
}

impl Client {
    pub fn new() -> Self {
        Self {
            http: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(std::time::Duration::from_secs(20))
                .build()
                .expect("http client"),
            visitor: Mutex::new(None),
        }
    }

    fn context(&self) -> Value {
        // Any plausible recent client version works (ytmusicapi does the same).
        let version = format!("1.{}.01.00", chrono::Utc::now().format("%Y%m%d"));
        let mut client = json!({ "clientName": "WEB_REMIX", "clientVersion": version, "hl": "en", "gl": "US" });
        if let Some(v) = self.visitor.lock().clone() {
            client["visitorData"] = json!(v);
        }
        json!({ "client": client, "user": {} })
    }

    async fn post(&self, endpoint: &str, mut body: Value) -> Result<Value> {
        if let Some(v) = fixture(endpoint, &body) {
            return Ok(v);
        }
        body["context"] = self.context();
        let mut req = self
            .http
            .post(format!("{API}/{endpoint}?prettyPrint=false"))
            .header("Origin", ORIGIN)
            .header("Referer", format!("{ORIGIN}/"))
            .json(&body);
        if let Some(v) = self.visitor.lock().clone() {
            req = req.header("X-Goog-Visitor-Id", v);
        }
        let resp = req.send().await.map_err(|e| anyhow!("Couldn't reach YouTube Music: {e}"))?;
        let status = resp.status();
        let json: Value = resp.json().await.map_err(|e| anyhow!("YouTube Music sent an unreadable reply ({status}): {e}"))?;
        if let Some(err) = json.get("error") {
            return Err(anyhow!(
                "YouTube Music error {}: {}",
                err.get("code").and_then(|c| c.as_i64()).unwrap_or(0),
                err.get("message").and_then(|m| m.as_str()).unwrap_or("")
            ));
        }
        if let Some(v) = parser::visitor_data(&json) {
            *self.visitor.lock() = Some(v);
        }
        Ok(json)
    }

    async fn search_filtered(&self, query: &str, f: SearchFilter) -> Result<Value> {
        self.post("search", json!({ "query": query, "params": parser::search_params(f) })).await
    }

    /// Songs, albums and artists for a query, fetched in parallel.
    pub async fn search(&self, query: &str) -> Result<SearchResults> {
        let (s, a, r) = tokio::join!(
            self.search_filtered(query, SearchFilter::Songs),
            self.search_filtered(query, SearchFilter::Albums),
            self.search_filtered(query, SearchFilter::Artists),
        );
        // Show whatever came back; fail only if everything did.
        if let (Err(e), Err(_), Err(_)) = (&s, &a, &r) {
            return Err(anyhow!("{e}"));
        }
        Ok(SearchResults {
            songs: s.map(|v| parser::parse_search_songs(&v).into_iter().filter(|t| t.available).collect()).unwrap_or_default(),
            albums: a.map(|v| parser::parse_search_albums(&v)).unwrap_or_default(),
            artists: r.map(|v| parser::parse_search_artists(&v)).unwrap_or_default(),
        })
    }

    pub async fn album(&self, browse_id: &str) -> Result<YtAlbum> {
        let v = self.post("browse", json!({ "browseId": browse_id })).await?;
        let album = parser::parse_album_page(&v, browse_id);
        if album.title.is_empty() && album.tracks.is_empty() {
            return Err(anyhow!("YouTube Music didn't return this album."));
        }
        Ok(album)
    }

    /// An artist page with the whole discography: the page's carousels only
    /// show the latest ten or so, so the "More" lists are fetched too.
    pub async fn artist(&self, browse_id: &str) -> Result<YtArtistPage> {
        let v = self.post("browse", json!({ "browseId": browse_id })).await?;
        let mut page = parser::parse_artist_page(&v);
        let more = std::mem::take(&mut page.more);
        let lists = futures::future::join_all(more.iter().map(|(id, params)| {
            let mut body = json!({ "browseId": id });
            if !params.is_empty() {
                body["params"] = json!(params);
            }
            self.post("browse", body)
        }))
        .await;
        for v in lists.into_iter().flatten() {
            for a in parser::parse_album_cards(&v, &page.name) {
                if !page.albums.iter().any(|x| x.browse_id == a.browse_id) {
                    page.albums.push(a);
                }
            }
        }
        Ok(page)
    }

    /// Best matching artist for a name (exact name first).
    pub async fn find_artist(&self, name: &str) -> Result<Option<YtArtistResult>> {
        let v = self.search_filtered(name, SearchFilter::Artists).await?;
        let found = parser::parse_search_artists(&v);
        Ok(found.iter().find(|a| a.name.eq_ignore_ascii_case(name)).cloned().or_else(|| found.into_iter().next()))
    }

    /// YouTube Music's New releases page (albums and singles).
    pub async fn new_releases(&self) -> Result<Vec<YtAlbum>> {
        let v = self.post("browse", json!({ "browseId": "FEmusic_new_releases_albums" })).await?;
        Ok(parser::parse_album_cards(&v, ""))
    }
}

/// Debug builds only: with RYTUNES_YT_FIXTURES pointing at a JSON file of
/// recorded responses (keys songs/albums/artists/album/artist), answer from it
/// instead of the network, so the UI can be exercised offline.
fn fixture(endpoint: &str, body: &Value) -> Option<Value> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let path = std::env::var("RYTUNES_YT_FIXTURES").ok()?;
    let all: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let key = match endpoint {
        "search" => match body["params"].as_str()? {
            p if p == parser::search_params(SearchFilter::Albums) => "albums",
            p if p == parser::search_params(SearchFilter::Artists) => "artists",
            _ => "songs",
        },
        _ if body["browseId"].as_str()?.starts_with("MPRE") => "album",
        _ if body["browseId"].as_str()? == "FEmusic_new_releases_albums" => "artist",
        _ if body["browseId"].as_str()?.starts_with("MPAD") => return Some(json!({})),
        _ => "artist",
    };
    all.get(key).cloned()
}
