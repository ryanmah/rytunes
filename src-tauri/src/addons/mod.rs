//! Addons: media sources that plug into ryTunes. Each one gets a sidebar
//! entry, its own pages, and a "Search <name>" button on the search page.
//!
//! The protocol (docs/extensions/web-addons.md) is three requests that each return a
//! [`Page`]: `home`, `browse(id)` and `search(q)`. A page is sections of
//! items; an item either opens another page (`browse`) or plays (`play`).
//! Built-in addons (NTS) implement it in Rust; anyone can host an addon as a
//! small web service and add it by its manifest address.


pub mod script;

use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

/// Protocol version this app speaks.
pub const PROTOCOL: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Manifest {
    /// Unique, lowercase, e.g. "nts".
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    /// "lucide:<icon-name>" or an https image address.
    pub icon: String,
    /// Placeholder for the addon's search box, e.g. "Search NTS shows and episodes".
    pub search_hint: String,
    /// Which requests it answers: "home", "search".
    pub capabilities: Vec<String>,
    pub protocol: u32,
    /// Web addons: where `home`, `browse` and `search` live. Empty for built-ins.
    pub endpoint: String,
    #[serde(skip_deserializing)]
    pub builtin: bool,
    /// "web" (a service at `endpoint`) or "script" (a zip with a JavaScript file).
    pub kind: String,
    /// Script addons: the JavaScript file to run, relative to the zip's root.
    pub main: String,
    /// Script addons: the hosts it may contact ("api.example.com", "*.example.com").
    pub permissions: Vec<String>,
    /// Fields shown in Settings → Addons (client ids, preferences…).
    pub settings: Vec<SettingField>,
    /// Buttons in Settings → Addons that call the addon's function of that name ("signIn").
    pub actions: Vec<Action>,
    /// Shown under the addon's settings: how to get keys etc. (plain text).
    pub help: String,
    /// Links shown with the help ("Open the Spotify dashboard").
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingField {
    pub key: String,
    pub label: String,
    /// "text", "password" or "select".
    #[serde(rename = "type")]
    pub kind: String,
    pub placeholder: String,
    pub help: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Action {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Link {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    pub title: String,
    pub subtitle: String,
    pub description: String,
    pub image: String,
    pub sections: Vec<Section>,
    /// Shows a Download button that downloads every playable song on the page.
    pub downloadable: bool,
    /// Parts of the subtitle that open other pages (an album page's artist).
    pub subtitle_links: Vec<SubtitleLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleLink {
    pub text: String,
    pub browse: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Section {
    pub title: String,
    /// "live" (big cards with a LIVE badge), "cards" (artwork grid) or "rows" (a list).
    pub layout: String,
    pub items: Vec<Item>,
    /// A browse id for "See all" / "Load more".
    pub more: Option<String>,
    pub more_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub description: String,
    pub image: String,
    /// ISO date (YYYY-MM-DD) or date-time.
    pub date: String,
    pub duration: u64,
    pub tags: Vec<String>,
    pub live: bool,
    pub play: Option<Play>,
    pub browse: Option<String>,
    /// Song details: used for YouTube Music matching, downloads and tags.
    pub meta: Option<Meta>,
    /// Whether the song can be downloaded into the library.
    pub download: bool,
    /// The addon's page for the song's album and artist (browse ids).
    pub album_browse: Option<String>,
    pub artist_browse: Option<String>,
    /// The song or item on the service's own website.
    pub link: Option<String>,
    /// Names in the subtitle that open pages: each of several artists.
    pub subtitle_links: Vec<SubtitleLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Meta {
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub duration_ms: u64,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<i32>,
    pub isrc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Play {
    pub url: String,
    /// "direct" (an audio stream or file), "ytdlp" (a page yt-dlp can play:
    /// SoundCloud, Mixcloud, Bandcamp, YouTube…), "resolve" (script addons:
    /// `url` is an id passed to the addon's `resolve(id, intent)` when played)
    /// or "match" (play the YouTube Music song matching the item's `meta`).
    pub via: String,
}

/// An installed web addon, as stored in settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub manifest_url: String,
    pub manifest: Manifest,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonInfo {
    pub manifest: Manifest,
    pub enabled: bool,
    pub manifest_url: String,
}

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION"), " addons/1"))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .build()
        .expect("http client")
}

fn is_web(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("http://")
}

/// Checks a manifest fetched from `from` and fills in its endpoint.
pub fn validate(mut m: Manifest, from: &str) -> Result<Manifest> {
    if m.id.is_empty() || !m.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        bail!("The addon's id must be lowercase letters, digits and dashes.");
    }
    if m.name.trim().is_empty() {
        bail!("The addon has no name.");
    }
    if m.protocol > PROTOCOL {
        bail!("This addon needs a newer ryTunes (addon protocol {}).", m.protocol);
    }
    if m.endpoint.is_empty() {
        // Default: the folder the manifest is in.
        m.endpoint = from.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default();
    } else if !is_web(&m.endpoint) {
        m.endpoint = reqwest::Url::parse(from).and_then(|b| b.join(&m.endpoint)).map(|u| u.to_string()).map_err(|e| anyhow!("Bad endpoint: {e}"))?;
    }
    if !is_web(&m.endpoint) {
        bail!("The addon's endpoint must be a web address.");
    }
    m.endpoint = m.endpoint.trim_end_matches('/').to_string();
    if m.capabilities.is_empty() {
        m.capabilities = vec!["home".into()];
    }
    m.builtin = false;
    Ok(m)
}

pub async fn fetch_manifest(url: &str) -> Result<Manifest> {
    if !is_web(url) {
        bail!("Enter the addon's web address (https://…).");
    }
    let m: Manifest = http().get(url).send().await?.error_for_status()?.json().await.map_err(|e| anyhow!("That address isn't an addon manifest: {e}"))?;
    validate(m, url)
}

/// Keeps only what ryTunes can safely act on: web addresses for play, art and links.
pub fn sanitize(page: Page) -> Page {
    sanitize_for(page, false)
}

/// `script`: script addons may also use "resolve" and "match".
pub fn sanitize_for(mut page: Page, script: bool) -> Page {
    let clean = |s: &mut String| {
        if !s.is_empty() && !is_web(s) {
            s.clear();
        }
    };
    clean(&mut page.image);
    for sec in &mut page.sections {
        if !matches!(sec.layout.as_str(), "live" | "cards" | "rows") {
            sec.layout = "rows".into();
        }
        for it in &mut sec.items {
            clean(&mut it.image);
            if it.link.as_deref().is_some_and(|l| !l.starts_with("https://")) {
                it.link = None;
            }
            let ok = |p: &Play| match p.via.as_str() {
                "direct" | "ytdlp" => is_web(&p.url),
                "resolve" => script && !p.url.is_empty(),
                "match" => script && it.meta.as_ref().is_some_and(|m| !m.artist.is_empty()),
                _ => false,
            };
            if it.play.as_ref().is_some_and(|p| !ok(p)) {
                it.play = None;
            }
            if it.play.is_none() {
                it.download = false;
            }
        }
    }
    page
}

/// Asks a web addon for a page.
pub async fn web_page(m: &Manifest, path: &str, query: &[(&str, &str)]) -> Result<Page> {
    let page: Page = http()
        .get(format!("{}/{path}", m.endpoint))
        .query(query)
        .send()
        .await?
        .error_for_status()
        .map_err(|e| anyhow!("{} answered with an error: {e}", m.name))?
        .json()
        .await
        .map_err(|e| anyhow!("{} sent something that isn't an addon page: {e}", m.name))?;
    Ok(sanitize(page))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn manifest_defaults_and_checks() {
        let m: Manifest = serde_json::from_value(json!({"id": "kexp", "name": "KEXP", "protocol": 1})).unwrap();
        let m = validate(m, "https://example.org/addons/kexp/manifest.json").unwrap();
        assert_eq!(m.endpoint, "https://example.org/addons/kexp");
        assert_eq!(m.capabilities, vec!["home"]);
        let rel: Manifest = serde_json::from_value(json!({"id": "a", "name": "A", "endpoint": "../api/"})).unwrap();
        assert_eq!(validate(rel, "https://x.org/a/manifest.json").unwrap().endpoint, "https://x.org/api");
        let bad: Manifest = serde_json::from_value(json!({"id": "Bad Id", "name": "X"})).unwrap();
        assert!(validate(bad, "https://x.org/m.json").is_err());
        let future: Manifest = serde_json::from_value(json!({"id": "f", "name": "F", "protocol": 9})).unwrap();
        assert!(validate(future, "https://x.org/m.json").is_err());
    }

    #[test]
    fn sanitize_drops_unsafe_addresses() {
        let p: Page = serde_json::from_value(json!({"title": "T", "image": "file:///etc/passwd", "sections": [
            {"title": "S", "layout": "weird", "items": [
                {"id": "1", "title": "ok", "play": {"url": "https://a/b.mp3", "via": "direct"}},
                {"id": "2", "title": "bad", "image": "javascript:x", "play": {"url": "file:///c", "via": "direct"}},
                {"id": "3", "title": "bad via", "play": {"url": "https://a", "via": "shell"}}
            ]}
        ]})).unwrap();
        let p = sanitize(p);
        assert_eq!(p.image, "");
        assert_eq!(p.sections[0].layout, "rows");
        let items = &p.sections[0].items;
        assert!(items[0].play.is_some() && items[1].play.is_none() && items[2].play.is_none());
        assert_eq!(items[1].image, "");
    }
}
