//! Podcasts: search (Apple's public podcast directory), RSS feeds, OPML import
//! and export (how Pocket Casts and other apps move subscriptions), and
//! remembering where each episode was left off.

use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::player::PlayerState;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FeedInfo {
    pub title: String,
    pub author: String,
    pub image: String,
    pub description: String,
    pub link: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FeedEpisode {
    pub guid: String,
    pub title: String,
    /// Unix seconds.
    pub published: i64,
    pub duration_sec: u64,
    pub audio_url: String,
    pub image: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchResult {
    pub title: String,
    pub author: String,
    pub image: String,
    pub feed_url: String,
    pub genre: String,
}

/// Text with tags removed and common entities decoded (feeds put HTML in descriptions).
pub fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#8217;", "’");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "1:02:03", "62:03", "3723" → seconds.
pub fn parse_duration(s: &str) -> u64 {
    let s = s.trim();
    if s.is_empty() {
        return 0;
    }
    let mut total = 0u64;
    for part in s.split(':') {
        match part.trim().split('.').next().unwrap_or("").parse::<u64>() {
            Ok(v) => total = total * 60 + v,
            Err(_) => return 0,
        }
    }
    total
}

fn child_text(node: roxmltree::Node, name: &str, ns: Option<&str>) -> String {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == name && ns.map(|n| c.tag_name().namespace() == Some(n)).unwrap_or(true))
        .and_then(|c| c.text())
        .unwrap_or_default()
        .trim()
        .to_string()
}

const ITUNES: &str = "http://www.itunes.com/dtds/podcast-1.0.dtd";

fn itunes_image(node: roxmltree::Node) -> Option<String> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == "image" && c.tag_name().namespace() == Some(ITUNES))
        .and_then(|c| c.attribute("href"))
        .map(String::from)
}

/// Parses an RSS podcast feed.
pub fn parse_feed(xml: &str) -> Result<(FeedInfo, Vec<FeedEpisode>)> {
    let doc = roxmltree::Document::parse_with_options(xml, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() })?;
    let channel = doc.descendants().find(|n| n.has_tag_name("channel")).ok_or_else(|| anyhow!("This isn't a podcast feed (no <channel>)."))?;
    let image = itunes_image(channel)
        .or_else(|| channel.children().find(|c| c.has_tag_name("image")).map(|i| child_text(i, "url", None)).filter(|u| !u.is_empty()))
        .unwrap_or_default();
    let mut author = child_text(channel, "author", Some(ITUNES));
    if author.is_empty() {
        author = child_text(channel, "managingEditor", None);
    }
    let info = FeedInfo {
        title: child_text(channel, "title", None),
        author,
        image: image.clone(),
        description: plain_text(&{
            let d = child_text(channel, "summary", Some(ITUNES));
            if d.is_empty() {
                child_text(channel, "description", None)
            } else {
                d
            }
        }),
        link: child_text(channel, "link", None),
    };
    let mut eps = vec![];
    for item in channel.children().filter(|c| c.has_tag_name("item")) {
        let Some(enc) = item.children().find(|c| c.has_tag_name("enclosure")) else { continue };
        let url = enc.attribute("url").unwrap_or_default().trim().to_string();
        if url.is_empty() {
            continue;
        }
        let mut guid = child_text(item, "guid", None);
        if guid.is_empty() {
            guid = url.clone();
        }
        let published = chrono::DateTime::parse_from_rfc2822(child_text(item, "pubDate", None).as_str())
            .or_else(|_| chrono::DateTime::parse_from_rfc3339(child_text(item, "pubDate", None).as_str()))
            .map(|d| d.timestamp())
            .unwrap_or(0);
        let desc = {
            let d = child_text(item, "summary", Some(ITUNES));
            if d.is_empty() {
                child_text(item, "description", None)
            } else {
                d
            }
        };
        eps.push(FeedEpisode {
            guid,
            title: child_text(item, "title", None),
            published,
            duration_sec: parse_duration(&child_text(item, "duration", Some(ITUNES))),
            audio_url: url,
            image: itunes_image(item).unwrap_or_else(|| image.clone()),
            description: plain_text(&desc).chars().take(600).collect(),
        });
    }
    if info.title.is_empty() && eps.is_empty() {
        return Err(anyhow!("This feed has no title and no episodes."));
    }
    Ok((info, eps))
}

/// (title, feed URL) for every feed in an OPML file.
pub fn parse_opml(xml: &str) -> Result<Vec<(String, String)>> {
    let doc = roxmltree::Document::parse(xml)?;
    let feeds: Vec<(String, String)> = doc
        .descendants()
        .filter(|n| n.has_tag_name("outline"))
        .filter_map(|n| {
            let url = n.attribute("xmlUrl").or_else(|| n.attribute("xmlurl"))?.trim().to_string();
            let title = n.attribute("title").or_else(|| n.attribute("text")).unwrap_or_default().to_string();
            (!url.is_empty()).then_some((title, url))
        })
        .collect();
    if feeds.is_empty() {
        return Err(anyhow!("No podcast feeds were found in this file."));
    }
    Ok(feeds)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn write_opml(feeds: &[(String, String)]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n  <head><title>ryTunes podcasts</title></head>\n  <body>\n");
    for (title, url) in feeds {
        out.push_str(&format!("    <outline type=\"rss\" text=\"{0}\" title=\"{0}\" xmlUrl=\"{1}\"/>\n", xml_escape(title), xml_escape(url)));
    }
    out.push_str("  </body>\n</opml>\n");
    out
}

/// File extension for an episode's cache file, from its URL.
pub fn audio_ext(url: &str) -> &'static str {
    let path = url.split(['?', '#']).next().unwrap_or("").to_lowercase();
    for (ext, out) in [(".m4a", "m4a"), (".mp4", "m4a"), (".aac", "aac"), (".ogg", "ogg"), (".mp3", "mp3")] {
        if path.ends_with(ext) {
            return out;
        }
    }
    "mp3"
}

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION"), " ( https://github.com/ryanmah/strawberry )"))
        .timeout(Duration::from_secs(25))
        .build()
        .expect("http client")
}

pub async fn fetch_feed(url: &str) -> Result<(FeedInfo, Vec<FeedEpisode>)> {
    if let Some(xml) = fixture_feed(url) {
        return parse_feed(&xml);
    }
    let resp = http().get(url).send().await.map_err(|e| anyhow!("Couldn't reach the feed: {e}"))?;
    if !resp.status().is_success() {
        return Err(anyhow!("The feed answered {}", resp.status()));
    }
    parse_feed(&resp.text().await?)
}

/// Searches Apple's podcast directory (free, no account needed).
pub async fn search(term: &str) -> Result<Vec<SearchResult>> {
    if let Some(r) = fixture_search() {
        return Ok(r);
    }
    let url = format!("https://itunes.apple.com/search?media=podcast&entity=podcast&limit=30&term={}", urlencoding::encode(term));
    let v: serde_json::Value = http().get(url).send().await.map_err(|e| anyhow!("Couldn't search podcasts: {e}"))?.json().await?;
    Ok(parse_search(&v))
}

pub fn parse_search(v: &serde_json::Value) -> Vec<SearchResult> {
    v["results"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let feed = r["feedUrl"].as_str()?.to_string();
                    Some(SearchResult {
                        title: r["collectionName"].as_str().unwrap_or_default().to_string(),
                        author: r["artistName"].as_str().unwrap_or_default().to_string(),
                        image: r["artworkUrl600"].as_str().or(r["artworkUrl100"].as_str()).unwrap_or_default().to_string(),
                        feed_url: feed,
                        genre: r["primaryGenreName"].as_str().unwrap_or_default().to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Debug builds only: RYTUNES_PODCAST_FIXTURE (an RSS file) answers every
/// feed, and search returns it as the one result, so the screens can be
/// exercised offline.
fn fixture_feed(_url: &str) -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::fs::read_to_string(std::env::var("RYTUNES_PODCAST_FIXTURE").ok()?).ok()
}

fn fixture_search() -> Option<Vec<SearchResult>> {
    let xml = fixture_feed("")?;
    let (info, _) = parse_feed(&xml).ok()?;
    Some(vec![SearchResult { title: info.title, author: info.author, image: info.image, feed_url: "fixture://feed".into(), genre: "Music".into() }])
}

/// Track id for a podcast episode in the play queue (negative: not a library track).
pub fn queue_id(episode_id: i64) -> i64 {
    -(2_000_000_000 + episode_id)
}

static LAST_SAVE: Mutex<Option<(i64, Instant, u64, bool)>> = Mutex::new(None);

/// Called with every player update: saves the current podcast episode's place
/// every 10 seconds, on pause and when the episode changes, and marks it
/// played near the end.
pub fn remember_position(app: &AppHandle, s: &PlayerState) {
    let Some(t) = s.current() else { return };
    let Some(id) = t.path.strip_prefix("podcast:").and_then(|x| x.parse::<i64>().ok()) else { return };
    if s.loading {
        return;
    }
    let pos = s.position_ms;
    let mut last = LAST_SAVE.lock();
    let due = match *last {
        Some((lid, at, lpos, was_playing)) => lid != id || at.elapsed() > Duration::from_secs(10) || (was_playing && !s.playing) || pos + 5000 < lpos,
        None => true,
    };
    if !due {
        return;
    }
    *last = Some((id, Instant::now(), pos, s.playing));
    drop(last);
    let dur = s.duration_ms;
    let played = dur > 0 && pos + 60_000 >= dur && pos > dur / 2;
    let state = app.state::<crate::AppState>();
    let result = state.library.lock().set_episode_position(id, pos, played);
    if let Err(e) = result {
        log::warn!("saving podcast position: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
<channel>
  <title>Song Exploder</title>
  <itunes:author>Hrishikesh Hirway</itunes:author>
  <itunes:image href="https://example.com/show.jpg"/>
  <description><![CDATA[<p>Musicians take apart their songs &amp; tell the story.</p>]]></description>
  <item>
    <title>Daft Punk - Touch</title>
    <guid isPermaLink="false">ep-2</guid>
    <pubDate>Tue, 08 Dec 2026 08:00:00 GMT</pubDate>
    <itunes:duration>1:02:03</itunes:duration>
    <enclosure url="https://cdn.example.com/ep2.mp3?x=1" type="audio/mpeg" length="123"/>
  </item>
  <item>
    <title>No audio</title>
  </item>
  <item>
    <title>Björk - Stonemilker</title>
    <pubDate>Mon, 01 Dec 2026 08:00:00 +0000</pubDate>
    <itunes:duration>1500</itunes:duration>
    <itunes:image href="https://example.com/ep1.jpg"/>
    <enclosure url="https://cdn.example.com/ep1.m4a" type="audio/x-m4a"/>
  </item>
</channel>
</rss>"#;

    #[test]
    fn feeds() {
        let (info, eps) = parse_feed(FEED).unwrap();
        assert_eq!(info.title, "Song Exploder");
        assert_eq!(info.author, "Hrishikesh Hirway");
        assert_eq!(info.image, "https://example.com/show.jpg");
        assert_eq!(info.description, "Musicians take apart their songs & tell the story.");
        assert_eq!(eps.len(), 2, "items without audio are skipped");
        assert_eq!(eps[0].guid, "ep-2");
        assert_eq!(eps[0].duration_sec, 3723);
        assert_eq!(eps[0].image, "https://example.com/show.jpg", "falls back to the show art");
        assert!(eps[0].published > 0);
        assert_eq!(eps[1].guid, "https://cdn.example.com/ep1.m4a", "no guid: the audio URL stands in");
        assert_eq!(eps[1].duration_sec, 1500);
        assert_eq!(audio_ext(&eps[0].audio_url), "mp3");
        assert_eq!(audio_ext(&eps[1].audio_url), "m4a");
    }

    #[test]
    fn opml_round_trip() {
        let pocketcasts = r#"<?xml version="1.0" encoding="utf-8"?><opml version="1.0"><head><title>Pocket Casts Feeds</title></head>
            <body><outline text="feeds"><outline type="rss" text="Song Exploder" xmlUrl="https://feeds.example.com/song" />
            <outline type="rss" text="A &amp; B" xmlUrl="https://feeds.example.com/ab" /></outline></body></opml>"#;
        let feeds = parse_opml(pocketcasts).unwrap();
        assert_eq!(feeds, vec![("Song Exploder".into(), "https://feeds.example.com/song".into()), ("A & B".into(), "https://feeds.example.com/ab".into())]);
        assert_eq!(parse_opml(&write_opml(&feeds)).unwrap(), feeds);
        assert!(parse_opml("<opml><body/></opml>").is_err());
    }

    #[test]
    fn durations_and_text() {
        assert_eq!(parse_duration("45:10"), 2710);
        assert_eq!(parse_duration("90.5"), 90);
        assert_eq!(parse_duration("soon"), 0);
        assert_eq!(plain_text("<b>Hi</b>&nbsp;there<br/>you"), "Hi there you");
    }
}
