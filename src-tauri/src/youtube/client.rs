//! InnerTube client for music.youtube.com (the WEB_REMIX client, no sign-in).

use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use serde_json::{json, Value};

use super::account::Auth;
use super::parser::{self, SearchFilter, YtAccount, YtAlbum, YtArtistPage, YtArtistResult, YtPlaylistCard, YtTrack};

const API: &str = "https://music.youtube.com/youtubei/v1";
const ORIGIN: &str = "https://music.youtube.com";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";

pub struct Client {
    http: reqwest::Client,
    visitor: Mutex<Option<String>>,
    /// The signed-in session, used only for the person's own library.
    auth: Mutex<Option<Auth>>,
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
            auth: Mutex::new(None),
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

    pub fn set_auth(&self, auth: Option<Auth>) {
        *self.auth.lock() = auth;
    }

    pub fn signed_in(&self) -> bool {
        self.auth.lock().is_some()
    }

    async fn post(&self, endpoint: &str, body: Value) -> Result<Value> {
        self.request(endpoint, body, false).await
    }

    /// A request as the signed-in account.
    async fn post_auth(&self, endpoint: &str, body: Value) -> Result<Value> {
        if !self.signed_in() && fixture(endpoint, &body).is_none() {
            return Err(anyhow!("Sign in to YouTube Music first (Settings → YouTube Music)."));
        }
        self.request(endpoint, body, true).await
    }

    async fn request(&self, endpoint: &str, mut body: Value, signed_in: bool) -> Result<Value> {
        if let Some(v) = fixture(endpoint, &body) {
            return Ok(v);
        }
        body["context"] = self.context();
        let mut req = self
            .http
            .post(format!("{API}/{endpoint}{}prettyPrint=false", if endpoint.contains('?') { "&" } else { "?" }))
            .header("Origin", ORIGIN)
            .header("Referer", format!("{ORIGIN}/"))
            .json(&body);
        if let Some(v) = self.visitor.lock().clone() {
            req = req.header("X-Goog-Visitor-Id", v);
        }
        if signed_in {
            let auth = self.auth.lock().clone().ok_or_else(|| anyhow!("Sign in to YouTube Music first."))?;
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            req = req
                .header("Cookie", auth.cookie_header())
                .header("Authorization", auth.authorization(now))
                .header("X-Goog-AuthUser", "0")
                .header("X-Origin", ORIGIN);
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

    /// Songs only.
    pub async fn search_songs(&self, query: &str) -> Result<Vec<YtTrack>> {
        let v = self.search_filtered(query, SearchFilter::Songs).await?;
        Ok(parser::parse_search_songs(&v).into_iter().filter(|t| t.available).collect())
    }

    /// Music videos (official videos first, as YouTube Music ranks them).
    pub async fn search_videos(&self, query: &str) -> Result<Vec<YtTrack>> {
        let v = self.search_filtered(query, SearchFilter::Videos).await?;
        Ok(parser::parse_search_songs(&v).into_iter().filter(|t| t.available).collect())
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

    /// Who is signed in.
    pub async fn account(&self) -> Result<YtAccount> {
        let a = parser::parse_account(&self.post_auth("account/account_menu", json!({})).await?);
        if a.name.is_empty() {
            return Err(anyhow!("YouTube didn't recognise the session. It may have expired: sign in again."));
        }
        Ok(a)
    }

    /// The account's playlists (Liked Music first, as YouTube Music lists it).
    pub async fn library_playlists(&self) -> Result<Vec<YtPlaylistCard>> {
        let first = self.post_auth("browse", json!({ "browseId": "FEmusic_liked_playlists" })).await?;
        let mut cards = parser::parse_playlist_cards(&first);
        let mut token = parser::continuation_token(&first);
        for _ in 0..10 {
            let Some(t) = token.take() else { break };
            let more = self.post_auth("browse", json!({ "continuation": t })).await?;
            let next = parser::parse_playlist_cards(&more);
            if next.is_empty() {
                break;
            }
            cards.extend(next.into_iter().filter(|c| !cards.iter().any(|x| x.browse_id == c.browse_id)).collect::<Vec<_>>());
            token = parser::continuation_token(&more);
        }
        if !cards.iter().any(|c| c.browse_id == "VLLM") {
            cards.insert(0, YtPlaylistCard { browse_id: "VLLM".into(), title: "Liked music".into(), subtitle: "Auto playlist".into(), thumbnail: String::new() });
        }
        Ok(cards)
    }

    /// A whole playlist (up to ~2,500 songs), following its pages.
    pub async fn playlist(&self, browse_id: &str) -> Result<YtAlbum> {
        let first = self.post_auth("browse", json!({ "browseId": browse_id })).await?;
        let (mut pl, mut token) = parser::parse_playlist_page(&first, browse_id);
        for _ in 0..25 {
            let Some(t) = token.take() else { break };
            let mut more = self.post_auth("browse", json!({ "continuation": t })).await?;
            let (mut tracks, mut next) = parser::parse_playlist_continuation(&more);
            if tracks.is_empty() {
                // Older style: the token goes in the address.
                more = self.post_auth(&format!("browse?ctoken={t}&continuation={t}&type=next"), json!({})).await?;
                (tracks, next) = parser::parse_playlist_continuation(&more);
            }
            if tracks.is_empty() {
                break;
            }
            pl.tracks.extend(tracks);
            token = next;
        }
        for (i, t) in pl.tracks.iter_mut().enumerate() {
            t.track_no = Some(i as u32 + 1);
        }
        Ok(pl)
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
        "account/account_menu" => "account",
        e if e.starts_with("browse") && (body.get("continuation").is_some() || e.contains("ctoken=")) => "continuation",
        _ if body["browseId"].as_str() == Some("FEmusic_liked_playlists") => "library",
        _ if body["browseId"].as_str().is_some_and(|b| b.starts_with("VL")) => "playlist",
        "search" => match body["params"].as_str()? {
            p if p == parser::search_params(SearchFilter::Albums) => "albums",
            p if p == parser::search_params(SearchFilter::Artists) => "artists",
            p if p == parser::search_params(SearchFilter::Videos) => {
                let q = body["query"].as_str().unwrap_or("").to_lowercase();
                return all.get(format!("videos:{q}")).or_else(|| all.get("videos")).cloned();
            }
            _ => "songs",
        },
        _ if body["browseId"].as_str()?.starts_with("MPRE") => "album",
        _ if body["browseId"].as_str()? == "FEmusic_new_releases_albums" => "artist",
        _ if body["browseId"].as_str()?.starts_with("MPAD") => return Some(json!({})),
        _ => "artist",
    };
    all.get(key).cloned()
}
