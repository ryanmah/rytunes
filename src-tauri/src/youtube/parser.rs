//! Parses YouTube Music InnerTube (WEB_REMIX) JSON. Ported from the C++ fork's
//! YouTubeMusicParser; the requests use hl=en so labels are English.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct YtArtist {
    pub name: String,
    /// Browse id (UC… channel), empty for unlinked names.
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct YtTrack {
    pub video_id: String,
    pub title: String,
    pub artists: Vec<YtArtist>,
    pub album: String,
    pub album_id: String,
    pub duration_sec: u64,
    pub year: Option<i32>,
    pub track_no: Option<u32>,
    pub thumbnail: String,
    pub available: bool,
    /// YouTube Music's kind of video: MUSIC_VIDEO_TYPE_OMV (official music
    /// video), _ATV (song over its cover art), _UGC (uploaded by someone),
    /// _OFFICIAL_SOURCE_MUSIC… Empty when the result doesn't say.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub video_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct YtAlbum {
    pub browse_id: String,
    pub title: String,
    /// "Album", "Single", "EP"…
    pub kind: String,
    pub artists: Vec<YtArtist>,
    pub year: Option<i32>,
    pub thumbnail: String,
    pub tracks: Vec<YtTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct YtArtistResult {
    pub browse_id: String,
    pub name: String,
    pub thumbnail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct YtArtistPage {
    pub name: String,
    pub thumbnail: String,
    pub albums: Vec<YtAlbum>,
    /// "Fans might also like".
    pub related: Vec<YtArtistResult>,
    /// Browse endpoints (id, params) behind the shelves' "More" buttons, which
    /// list the full discography; fetched by the client.
    #[serde(skip)]
    pub more: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy)]
pub enum SearchFilter {
    Songs,
    Albums,
    Artists,
    /// Music videos.
    Videos,
}

/// `params` for a filtered search ("EgWKAQ" + filter + suffix, as ytmusicapi does).
pub fn search_params(f: SearchFilter) -> String {
    let p = match f {
        SearchFilter::Songs => "II",
        SearchFilter::Albums => "IY",
        SearchFilter::Artists => "Ig",
        SearchFilter::Videos => "IQ",
    };
    format!("EgWKAQ{p}AWoMEA4QChADEAQQCRAF")
}

/// Path element: object key or array index.
pub enum K<'a> {
    S(&'a str),
    I(usize),
}
impl<'a> From<&'a str> for K<'a> {
    fn from(s: &'a str) -> Self {
        K::S(s)
    }
}
impl From<usize> for K<'_> {
    fn from(i: usize) -> Self {
        K::I(i)
    }
}

macro_rules! nav {
    ($v:expr $(, $k:expr)* $(,)?) => { nav($v, &[$(K::from($k)),*]) };
}

pub fn nav<'v>(root: &'v Value, path: &[K]) -> Option<&'v Value> {
    let mut v = root;
    for k in path {
        v = match k {
            K::S(s) => v.get(*s)?,
            K::I(i) => v.get(*i)?,
        };
    }
    Some(v)
}

fn s(v: Option<&Value>) -> String {
    v.and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

fn arr(v: Option<&Value>) -> Vec<Value> {
    v.and_then(|x| x.as_array()).cloned().unwrap_or_default()
}

fn flex_runs(item: &Value, i: usize) -> Vec<Value> {
    arr(nav!(item, "flexColumns", i, "musicResponsiveListItemFlexColumnRenderer", "text", "runs"))
}

fn flex_text(item: &Value, i: usize) -> String {
    flex_runs(item, i).first().map(|r| s(r.get("text"))).unwrap_or_default()
}

fn thumbnails(item: &Value) -> Vec<Value> {
    for path in [
        ["thumbnail", "musicThumbnailRenderer", "thumbnail", "thumbnails"],
        ["thumbnailRenderer", "musicThumbnailRenderer", "thumbnail", "thumbnails"],
        ["thumbnail", "croppedSquareThumbnailRenderer", "thumbnail", "thumbnails"],
    ] {
        let t = arr(nav!(item, path[0], path[1], path[2], path[3]));
        if !t.is_empty() {
            return t;
        }
    }
    vec![]
}

/// Largest thumbnail, with Google's size suffix rewritten to `size`px.
pub fn best_thumbnail(thumbs: &[Value], size: u32) -> String {
    let mut url = String::new();
    let mut width = -1i64;
    for t in thumbs {
        let w = t.get("width").and_then(|w| w.as_i64()).unwrap_or(0);
        if w >= width {
            width = w;
            url = s(t.get("url"));
        }
    }
    if (url.contains("googleusercontent.com") || url.contains("ggpht.com")) && url.contains("=w") {
        if let Some(pos) = url.rfind("=w") {
            let tail = &url[pos + 2..];
            if !tail.contains('/') && tail.split('-').next().map(|n| n.chars().all(|c| c.is_ascii_digit())).unwrap_or(false) {
                url = format!("{}=w{size}-h{size}-l90-rj", &url[..pos]);
            }
        }
    }
    url
}

fn thumb(item: &Value) -> String {
    best_thumbnail(&thumbnails(item), 544)
}

fn is_separator(run: &Value) -> bool {
    s(run.get("text")).trim() == "•"
}

fn is_duration(t: &str) -> bool {
    let parts: Vec<&str> = t.split(':').collect();
    parts.len() >= 2 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn is_year(t: &str) -> bool {
    t.len() == 4 && t.chars().all(|c| c.is_ascii_digit())
}

/// "1.2M plays", "345K views"…
fn is_views(t: &str) -> bool {
    let lower = t.to_lowercase();
    let mut parts = lower.split_whitespace();
    let (Some(n), Some(w), None) = (parts.next(), parts.next(), parts.next()) else { return false };
    let n = n.trim_end_matches(['k', 'm', 'b']);
    !n.is_empty()
        && n.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        && ["play", "plays", "view", "views", "stream", "streams"].contains(&w)
}

pub fn parse_duration(t: &str) -> u64 {
    let mut secs = 0u64;
    for p in t.trim().split(':') {
        match p.parse::<u64>() {
            Ok(v) => secs = secs * 60 + v,
            Err(_) => return 0,
        }
    }
    secs
}

fn browse_id(v: &Value) -> String {
    s(nav!(v, "navigationEndpoint", "browseEndpoint", "browseId"))
}

#[derive(Default)]
struct ParsedRuns {
    artists: Vec<YtArtist>,
    album: String,
    album_id: String,
    duration_sec: u64,
    year: Option<i32>,
}

const TYPE_LABELS: &[&str] = &["Song", "Video", "Album", "Single", "EP", "Playlist", "Artist", "Episode", "Podcast", "Profile", "Station"];

/// Runs like "Song • Artist • Album • 3:45": artists, album, duration and year.
fn parse_runs(mut runs: Vec<Value>, skip_type: bool) -> ParsedRuns {
    if skip_type && runs.len() > 2 {
        let first = &runs[0];
        if first.get("navigationEndpoint").is_none()
            && is_separator(&runs[1])
            && TYPE_LABELS.contains(&s(first.get("text")).as_str())
        {
            runs.drain(0..2);
        }
    }
    let mut p = ParsedRuns::default();
    for run in &runs {
        if is_separator(run) {
            continue;
        }
        let text = s(run.get("text"));
        if text.trim().is_empty() || text == ", " || text == " & " {
            continue;
        }
        if run.get("navigationEndpoint").is_some() {
            let id = browse_id(run);
            if id.starts_with("MPRE") || id.contains("release_detail") {
                p.album = text;
                p.album_id = id;
            } else {
                p.artists.push(YtArtist { name: text, id });
            }
        } else if is_duration(&text) {
            p.duration_sec = parse_duration(&text);
        } else if is_year(&text) {
            p.year = text.parse().ok();
        } else if is_views(&text) {
            continue;
        } else {
            p.artists.push(YtArtist { name: text, id: String::new() });
        }
    }
    p
}

fn parse_artist_runs(runs: &[Value]) -> Vec<YtArtist> {
    runs.iter()
        .filter(|r| {
            let t = s(r.get("text"));
            !is_separator(r) && !t.trim().is_empty() && t != ", " && t != " & "
        })
        .map(|r| YtArtist { name: s(r.get("text")), id: browse_id(r) })
        .collect()
}

pub fn join_artists(a: &[YtArtist]) -> String {
    a.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ")
}

fn play_button_video_id(item: &Value) -> String {
    s(nav!(item, "overlay", "musicItemThumbnailOverlayRenderer", "content", "musicPlayButtonRenderer", "playNavigationEndpoint", "watchEndpoint", "videoId"))
}

/// The kind of video a result plays (see `YtTrack::video_type`).
fn music_video_type(item: &Value) -> String {
    let cfg = |w: Option<&Value>| w.map(|w| s(nav!(w, "watchEndpointMusicSupportedConfigs", "watchEndpointMusicConfig", "musicVideoType"))).unwrap_or_default();
    let a = cfg(nav!(item, "overlay", "musicItemThumbnailOverlayRenderer", "content", "musicPlayButtonRenderer", "playNavigationEndpoint", "watchEndpoint"));
    if !a.is_empty() {
        return a;
    }
    cfg(nav!(item, "flexColumns", 0, "musicResponsiveListItemFlexColumnRenderer", "text", "runs", 0, "navigationEndpoint", "watchEndpoint"))
}

fn video_id(item: &Value) -> String {
    let id = play_button_video_id(item);
    if !id.is_empty() {
        return id;
    }
    flex_runs(item, 0).first().map(|r| s(nav!(r, "navigationEndpoint", "watchEndpoint", "videoId"))).unwrap_or_default()
}

fn greyed_out(item: &Value) -> bool {
    s(item.get("musicItemRendererDisplayPolicy")) == "MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT"
}

/// All `musicResponsiveListItemRenderer`s in a search response's shelves.
fn search_items(resp: &Value) -> Vec<Value> {
    let results = nav!(resp, "contents", "tabbedSearchResultsRenderer", "tabs", 0, "tabRenderer", "content")
        .or_else(|| resp.get("contents"));
    let Some(results) = results else { return vec![] };
    let mut items = vec![];
    for section in arr(nav!(results, "sectionListRenderer", "contents")) {
        let mut contents = arr(nav!(&section, "musicShelfRenderer", "contents"));
        if contents.is_empty() {
            contents = arr(nav!(&section, "itemSectionRenderer", "contents"));
        }
        for c in contents {
            if let Some(item) = c.get("musicResponsiveListItemRenderer") {
                items.push(item.clone());
            }
        }
    }
    items
}

pub fn parse_search_songs(resp: &Value) -> Vec<YtTrack> {
    let mut out = vec![];
    for item in search_items(resp) {
        let vid = video_id(&item);
        if vid.is_empty() {
            continue;
        }
        let mut runs = flex_runs(&item, 1);
        let runs2 = flex_runs(&item, 2);
        if !runs2.is_empty() {
            runs.push(serde_json::json!({ "text": " • " }));
            runs.extend(runs2);
        }
        let p = parse_runs(runs, true);
        out.push(YtTrack {
            video_id: vid,
            title: flex_text(&item, 0),
            artists: p.artists,
            album: p.album,
            album_id: p.album_id,
            duration_sec: p.duration_sec,
            year: p.year,
            track_no: None,
            thumbnail: thumb(&item),
            available: !greyed_out(&item),
            video_type: music_video_type(&item),
        });
    }
    out
}

pub fn parse_search_albums(resp: &Value) -> Vec<YtAlbum> {
    let mut out = vec![];
    for item in search_items(resp) {
        let id = browse_id(&item);
        if !id.starts_with("MPRE") {
            continue;
        }
        let p = parse_runs(flex_runs(&item, 1), true);
        out.push(YtAlbum {
            browse_id: id,
            title: flex_text(&item, 0),
            kind: flex_text(&item, 1),
            artists: p.artists,
            year: p.year,
            thumbnail: thumb(&item),
            tracks: vec![],
        });
    }
    out
}

pub fn parse_search_artists(resp: &Value) -> Vec<YtArtistResult> {
    search_items(resp)
        .into_iter()
        .filter_map(|item| {
            let id = browse_id(&item);
            (id.starts_with("UC") || id.starts_with("MPLA")).then(|| YtArtistResult {
                browse_id: id,
                name: flex_text(&item, 0),
                thumbnail: thumb(&item),
            })
        })
        .collect()
}

pub fn parse_album_page(resp: &Value, browse_id_: &str) -> YtAlbum {
    let empty = Value::Null;
    let two = nav!(resp, "contents", "twoColumnBrowseResultsRenderer").unwrap_or(&empty);
    let header = nav!(two, "tabs", 0, "tabRenderer", "content", "sectionListRenderer", "contents", 0, "musicResponsiveHeaderRenderer").unwrap_or(&empty);
    let mut album = YtAlbum {
        browse_id: browse_id_.to_string(),
        title: s(nav!(header, "title", "runs", 0, "text")),
        kind: s(nav!(header, "subtitle", "runs", 0, "text")),
        artists: parse_artist_runs(&arr(nav!(header, "straplineTextOne", "runs"))),
        thumbnail: thumb(header),
        ..Default::default()
    };
    let sub = arr(nav!(header, "subtitle", "runs"));
    if sub.len() > 2 {
        album.year = parse_runs(sub[2..].to_vec(), false).year;
    }
    let contents = arr(nav!(two, "secondaryContents", "sectionListRenderer", "contents", 0, "musicShelfRenderer", "contents"));
    let mut position = 0;
    for c in contents {
        let Some(item) = c.get("musicResponsiveListItemRenderer") else { continue };
        position += 1;
        let vid = video_id(item);
        if greyed_out(item) || vid.is_empty() {
            continue;
        }
        let mut artists = parse_artist_runs(&flex_runs(item, 1));
        if artists.is_empty() {
            artists = album.artists.clone();
        }
        let index: u32 = s(nav!(item, "index", "runs", 0, "text")).parse().unwrap_or(0);
        let mut dur = s(nav!(item, "fixedColumns", 0, "musicResponsiveListItemFixedColumnRenderer", "text", "runs", 0, "text"));
        if dur.is_empty() {
            dur = s(nav!(item, "fixedColumns", 0, "musicResponsiveListItemFixedColumnRenderer", "text", "simpleText"));
        }
        album.tracks.push(YtTrack {
            video_id: vid,
            title: flex_text(item, 0),
            artists,
            album: album.title.clone(),
            album_id: album.browse_id.clone(),
            duration_sec: parse_duration(&dur),
            year: album.year,
            track_no: Some(if index > 0 { index } else { position }),
            thumbnail: album.thumbnail.clone(),
            available: true,
            video_type: String::new(),
        });
    }
    album
}

/// Every `musicTwoRowItemRenderer` anywhere under `v` (carousels, grids…).
fn collect_two_row(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(m) => {
            if let Some(item) = m.get("musicTwoRowItemRenderer") {
                out.push(item.clone());
            }
            for (k, child) in m {
                if k != "musicTwoRowItemRenderer" {
                    collect_two_row(child, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|c| collect_two_row(c, out)),
        _ => {}
    }
}

fn two_row_id(item: &Value) -> String {
    let id = browse_id(item);
    if id.is_empty() {
        nav!(item, "title", "runs", 0).map(browse_id).unwrap_or_default()
    } else {
        id
    }
}

/// An album/single card. `artist_name` fills in when the card doesn't say
/// (on an artist's own page the subtitle is just "Album • 2013").
fn two_row_album(item: &Value, artist_name: &str) -> Option<YtAlbum> {
    let id = two_row_id(item);
    if !id.starts_with("MPRE") {
        return None;
    }
    let sub = arr(nav!(item, "subtitle", "runs"));
    let year = sub.iter().map(|r| s(r.get("text"))).find(|t| is_year(t)).and_then(|t| t.parse().ok());
    let first = sub.first().map(|r| s(r.get("text"))).unwrap_or_default();
    let kind = if TYPE_LABELS.contains(&first.as_str()) { first } else { "Album".into() };
    let mut artists: Vec<YtArtist> = sub
        .iter()
        .filter(|r| r.get("navigationEndpoint").is_some())
        .map(|r| YtArtist { name: s(r.get("text")), id: browse_id(r) })
        .filter(|a| a.id.starts_with("UC"))
        .collect();
    if artists.is_empty() && !artist_name.is_empty() {
        artists.push(YtArtist { name: artist_name.to_string(), id: String::new() });
    }
    Some(YtAlbum {
        browse_id: id,
        title: s(nav!(item, "title", "runs", 0, "text")),
        kind,
        artists,
        year,
        thumbnail: thumb(item),
        tracks: vec![],
    })
}

fn two_row_artist(item: &Value) -> Option<YtArtistResult> {
    let id = two_row_id(item);
    id.starts_with("UC").then(|| YtArtistResult { browse_id: id, name: s(nav!(item, "title", "runs", 0, "text")), thumbnail: thumb(item) })
}

pub fn parse_artist_page(resp: &Value) -> YtArtistPage {
    let name = nav!(resp, "header", "musicImmersiveHeaderRenderer", "title", "runs", 0, "text")
        .or_else(|| nav!(resp, "header", "musicVisualHeaderRenderer", "title", "runs", 0, "text"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let thumbnail = nav!(resp, "header", "musicImmersiveHeaderRenderer")
        .or_else(|| nav!(resp, "header", "musicVisualHeaderRenderer"))
        .map(thumb)
        .unwrap_or_default();
    let mut page = YtArtistPage { name, thumbnail, ..Default::default() };
    let mut seen = std::collections::HashSet::new();
    let sections = arr(nav!(resp, "contents", "singleColumnBrowseResultsRenderer", "tabs", 0, "tabRenderer", "content", "sectionListRenderer", "contents"));
    for section in sections {
        let Some(shelf) = section.get("musicCarouselShelfRenderer") else { continue };
        let header = nav!(shelf, "header", "musicCarouselShelfBasicHeaderRenderer");
        let title = header.map(|h| s(nav!(h, "title", "runs", 0, "text"))).unwrap_or_default();
        let is_releases = ["Albums", "Singles", "Singles & EPs", "EPs"].contains(&title.as_str());
        if is_releases {
            if let Some(ep) = header.and_then(|h| {
                nav!(h, "moreContentButton", "buttonRenderer", "navigationEndpoint", "browseEndpoint")
                    .or_else(|| nav!(h, "title", "runs", 0, "navigationEndpoint", "browseEndpoint"))
            }) {
                let id = s(ep.get("browseId"));
                if !id.is_empty() {
                    page.more.push((id, s(ep.get("params"))));
                }
            }
        }
        for c in arr(shelf.get("contents")) {
            let Some(item) = c.get("musicTwoRowItemRenderer") else { continue };
            if let Some(a) = two_row_album(item, &page.name) {
                if seen.insert(a.browse_id.clone()) {
                    page.albums.push(a);
                }
            } else if let Some(r) = two_row_artist(item) {
                if !page.related.iter().any(|x| x.browse_id == r.browse_id) {
                    page.related.push(r);
                }
            }
        }
    }
    page
}

/// Album cards from any browse response (an artist's full discography grid,
/// the New releases page…).
pub fn parse_album_cards(resp: &Value, artist_name: &str) -> Vec<YtAlbum> {
    let mut items = vec![];
    collect_two_row(resp, &mut items);
    let mut seen = std::collections::HashSet::new();
    items.iter().filter_map(|i| two_row_album(i, artist_name)).filter(|a| seen.insert(a.browse_id.clone())).collect()
}

/// Visitor id YouTube hands out, reused on later requests.
pub fn visitor_data(resp: &Value) -> Option<String> {
    nav!(resp, "responseContext", "visitorData").and_then(|v| v.as_str()).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/youtubemusic_responses.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn search_songs() {
        let t = parse_search_songs(&fixtures()["songs"]);
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].video_id, "4D7u5KF7SP8");
        assert_eq!(t[0].title, "Get Lucky (feat. Pharrell Williams and Nile Rodgers)");
        assert_eq!(join_artists(&t[0].artists), "Daft Punk, Pharrell Williams, Nile Rodgers");
        assert_eq!(t[0].album, "Random Access Memories");
        assert_eq!(t[0].album_id, "MPREb_K8qWMWVqXGi");
        assert_eq!(t[0].duration_sec, 370);
        assert_eq!(join_artists(&t[2].artists), "Franklin");
        assert_eq!(t[2].album, "Dance");
        assert_eq!(t[2].duration_sec, 221);
    }

    #[test]
    fn search_albums() {
        let a = parse_search_albums(&fixtures()["albums"]);
        assert_eq!(a.len(), 3);
        assert_eq!(a[0].browse_id, "MPREb_K8qWMWVqXGi");
        assert_eq!(a[0].title, "Random Access Memories");
        assert_eq!(a[0].kind, "Album");
        assert_eq!(join_artists(&a[0].artists), "Daft Punk");
        assert_eq!(a[0].year, Some(2013));
        assert_eq!((a[1].title.as_str(), a[1].year), ("Discovery", Some(2001)));
    }

    #[test]
    fn search_artists() {
        let a = parse_search_artists(&fixtures()["artists"]);
        assert_eq!(a.len(), 3);
        assert_eq!(a[0].browse_id, "UCRr1xG_2WIDs18a6cIiCxeA");
        assert_eq!(a[0].name, "Daft Punk");
    }

    #[test]
    fn album_page() {
        let a = parse_album_page(&fixtures()["album"], "MPREb_K8qWMWVqXGi");
        assert_eq!(a.title, "Random Access Memories");
        assert_eq!(a.kind, "Album");
        assert_eq!(join_artists(&a.artists), "Daft Punk");
        assert_eq!(a.year, Some(2013));
        assert_eq!(a.tracks.len(), 6);
        assert_eq!(a.tracks[0].track_no, Some(1));
        assert_eq!(a.tracks[0].video_id, "IluRBvnYMoY");
        assert_eq!(a.tracks[0].title, "Give Life Back to Music");
        assert_eq!(a.tracks[0].duration_sec, 276);
        assert_eq!(a.tracks[0].album, a.title);
        assert_eq!(a.tracks[4].track_no, Some(5));
        assert_eq!(join_artists(&a.tracks[4].artists), "Daft Punk, Julian Casablancas");
    }

    #[test]
    fn artist_page() {
        let p = parse_artist_page(&fixtures()["artist"]);
        assert_eq!(p.albums.len(), 6);
        assert_eq!(p.albums[1].browse_id, "MPREb_K8qWMWVqXGi");
        assert_eq!(p.albums[1].year, Some(2013));
        assert_eq!(p.albums[1].kind, "Album");
        assert_eq!(p.albums[3].kind, "Single");
        assert_eq!(join_artists(&p.albums[0].artists), "Daft Punk");
    }

    #[test]
    fn related_artists_and_more_buttons() {
        let item = |id: &str, title: &str, sub: serde_json::Value| serde_json::json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": title }] }, "subtitle": { "runs": sub },
            "navigationEndpoint": { "browseEndpoint": { "browseId": id } } } });
        let resp = serde_json::json!({
            "header": { "musicImmersiveHeaderRenderer": { "title": { "runs": [{ "text": "Daft Punk" }] } } },
            "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                { "musicCarouselShelfRenderer": {
                    "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Albums" }] },
                        "moreContentButton": { "buttonRenderer": { "navigationEndpoint": { "browseEndpoint": { "browseId": "MPADUCx", "params": "p1" } } } } } },
                    "contents": [ item("MPREb_1", "Homework", serde_json::json!([{ "text": "1997" }])) ] } },
                { "musicCarouselShelfRenderer": {
                    "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Fans might also like" }] } } },
                    "contents": [ item("UCjusti", "Justice", serde_json::json!([{ "text": "1.2M subscribers" }])), item("UCcass", "Cassius", serde_json::json!([])) ] } }
            ] } } } }] } }
        });
        let p = parse_artist_page(&resp);
        assert_eq!(p.albums.len(), 1);
        assert_eq!(join_artists(&p.albums[0].artists), "Daft Punk");
        assert_eq!(p.albums[0].year, Some(1997));
        assert_eq!(p.related.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["Justice", "Cassius"]);
        assert_eq!(p.more, vec![("MPADUCx".to_string(), "p1".to_string())]);

        let grid = serde_json::json!({ "contents": { "gridRenderer": { "items": [
            item("MPREb_9", "New One", serde_json::json!([{ "text": "Single" }, { "text": " • " },
                { "text": "Justice", "navigationEndpoint": { "browseEndpoint": { "browseId": "UCjusti" } } }])) ] } } });
        let cards = parse_album_cards(&grid, "");
        assert_eq!((cards[0].kind.as_str(), join_artists(&cards[0].artists).as_str()), ("Single", "Justice"));
    }

    #[test]
    fn durations_and_params() {
        assert_eq!(parse_duration("3:41"), 221);
        assert_eq!(parse_duration("1:02:03"), 3723);
        assert_eq!(parse_duration("abc"), 0);
        assert_eq!(search_params(SearchFilter::Songs), "EgWKAQIIAWoMEA4QChADEAQQCRAF");
        assert!(is_views("1.2M plays") && is_views("345K views") && !is_views("Franklin"));
    }

    #[test]
    fn thumbnail_resize() {
        let t = vec![
            serde_json::json!({"url": "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj", "width": 60}),
            serde_json::json!({"url": "https://lh3.googleusercontent.com/abc=w120-h120-l90-rj", "width": 120}),
        ];
        assert_eq!(best_thumbnail(&t, 544), "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj");
    }
}

// ---- Signed-in library: playlists, liked music, account ----

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct YtPlaylistCard {
    /// "VL…" browse id.
    pub browse_id: String,
    pub title: String,
    pub subtitle: String,
    pub thumbnail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct YtAccount {
    pub name: String,
    pub handle: String,
    pub photo: String,
}

/// Playlist cards on the library page (skipping "New playlist" and similar).
pub fn parse_playlist_cards(resp: &Value) -> Vec<YtPlaylistCard> {
    let mut items = vec![];
    collect_two_row(resp, &mut items);
    let mut out: Vec<YtPlaylistCard> = vec![];
    for it in items {
        let id = two_row_id(&it);
        if !id.starts_with("VL") || out.iter().any(|p| p.browse_id == id) {
            continue;
        }
        let sub: Vec<String> = arr(nav!(&it, "subtitle", "runs")).iter().map(|r| s(r.get("text"))).collect();
        out.push(YtPlaylistCard {
            browse_id: id,
            title: s(nav!(&it, "title", "runs", 0, "text")),
            subtitle: sub.concat().trim().to_string(),
            thumbnail: thumb(&it),
        });
    }
    out
}

/// Every `musicResponsiveListItemRenderer` under `v`, in order.
fn collect_rows(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(m) => {
            if let Some(item) = m.get("musicResponsiveListItemRenderer") {
                out.push(item.clone());
                return;
            }
            m.values().for_each(|c| collect_rows(c, out));
        }
        Value::Array(a) => a.iter().for_each(|c| collect_rows(c, out)),
        _ => {}
    }
}

/// The token for the next page of a long list, in either of the shapes
/// YouTube uses (`continuationCommand` or the older `nextContinuationData`).
pub fn continuation_token(v: &Value) -> Option<String> {
    match v {
        Value::Object(m) => {
            if let Some(t) = nav!(v, "continuationItemRenderer", "continuationEndpoint", "continuationCommand", "token").and_then(|t| t.as_str()) {
                return Some(t.to_string());
            }
            if let Some(t) = nav!(v, "nextContinuationData", "continuation").and_then(|t| t.as_str()) {
                return Some(t.to_string());
            }
            m.values().find_map(continuation_token)
        }
        Value::Array(a) => a.iter().find_map(continuation_token),
        _ => None,
    }
}

/// A song row in a playlist: title, artists, album (with its id), duration.
fn playlist_row(item: &Value, fallback_thumb: &str) -> Option<YtTrack> {
    let vid = video_id(item);
    if vid.is_empty() || greyed_out(item) {
        return None;
    }
    let artists = parse_artist_runs(&flex_runs(item, 1));
    let album_run = flex_runs(item, 2).into_iter().next();
    let (album, album_id) = album_run
        .map(|r| (s(r.get("text")), browse_id(&r)))
        .filter(|(_, id)| id.starts_with("MPRE"))
        .unwrap_or_default();
    let mut dur = s(nav!(item, "fixedColumns", 0, "musicResponsiveListItemFixedColumnRenderer", "text", "runs", 0, "text"));
    if dur.is_empty() {
        dur = s(nav!(item, "fixedColumns", 0, "musicResponsiveListItemFixedColumnRenderer", "text", "simpleText"));
    }
    let t = thumb(item);
    Some(YtTrack {
        video_id: vid,
        title: flex_text(item, 0),
        artists,
        album,
        album_id,
        duration_sec: parse_duration(&dur),
        year: None,
        track_no: None,
        thumbnail: if t.is_empty() { fallback_thumb.to_string() } else { t },
        available: true,
        video_type: String::new(),
    })
}

/// A playlist page (including Liked Music, "VLLM"): header plus first rows.
pub fn parse_playlist_page(resp: &Value, browse_id_: &str) -> (YtAlbum, Option<String>) {
    let empty = Value::Null;
    let mut headers = vec![];
    find_key(resp, "musicResponsiveHeaderRenderer", &mut headers);
    if headers.is_empty() {
        find_key(resp, "musicDetailHeaderRenderer", &mut headers);
    }
    let header = headers.first().unwrap_or(&empty);
    let mut pl = YtAlbum {
        browse_id: browse_id_.to_string(),
        title: s(nav!(header, "title", "runs", 0, "text")),
        kind: "Playlist".into(),
        artists: parse_artist_runs(&arr(nav!(header, "straplineTextOne", "runs"))),
        thumbnail: thumb(header),
        ..Default::default()
    };
    if pl.title.is_empty() && browse_id_ == "VLLM" {
        pl.title = "Liked music".into();
    }
    let scope = nav!(resp, "contents", "twoColumnBrowseResultsRenderer", "secondaryContents").unwrap_or(resp);
    let mut rows = vec![];
    collect_rows(scope, &mut rows);
    pl.tracks = rows.iter().filter_map(|r| playlist_row(r, &pl.thumbnail)).collect();
    (pl, continuation_token(scope))
}

/// The next page of rows after a continuation request.
pub fn parse_playlist_continuation(resp: &Value) -> (Vec<YtTrack>, Option<String>) {
    let mut rows = vec![];
    collect_rows(resp, &mut rows);
    (rows.iter().filter_map(|r| playlist_row(r, "")).collect(), continuation_token(resp))
}

/// Name, handle and photo from `account/account_menu`.
pub fn parse_account(resp: &Value) -> YtAccount {
    let mut found = vec![];
    find_key(resp, "activeAccountHeaderRenderer", &mut found);
    let Some(h) = found.first() else { return YtAccount::default() };
    YtAccount {
        name: s(nav!(h, "accountName", "runs", 0, "text")),
        handle: s(nav!(h, "channelHandle", "runs", 0, "text")),
        photo: arr(nav!(h, "accountPhoto", "thumbnails")).last().map(|t| s(t.get("url"))).unwrap_or_default(),
    }
}

fn find_key(v: &Value, key: &str, out: &mut Vec<Value>) {
    match v {
        Value::Object(m) => {
            if let Some(x) = m.get(key) {
                out.push(x.clone());
            }
            m.values().for_each(|c| find_key(c, key, out));
        }
        Value::Array(a) => a.iter().for_each(|c| find_key(c, key, out)),
        _ => {}
    }
}

#[cfg(test)]
mod library_tests {
    use super::*;
    use serde_json::json;

    fn text(t: &str) -> Value {
        json!({ "runs": [{ "text": t }] })
    }
    fn row(vid: &str, title: &str, artist: (&str, &str), album: (&str, &str), dur: &str) -> Value {
        json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": vid },
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": title, "navigationEndpoint": { "watchEndpoint": { "videoId": vid } } }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": artist.0, "navigationEndpoint": { "browseEndpoint": { "browseId": artist.1 } } }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": album.0, "navigationEndpoint": { "browseEndpoint": { "browseId": album.1 } } }] } } }
            ],
            "fixedColumns": [{ "musicResponsiveListItemFixedColumnRenderer": { "text": text(dur) } }]
        } })
    }

    #[test]
    fn library_playlists() {
        let resp = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [{ "gridRenderer": { "items": [
            { "musicTwoRowItemRenderer": { "title": text("New playlist"), "navigationEndpoint": { "createPlaylistEndpoint": {} } } },
            { "musicTwoRowItemRenderer": { "title": text("Liked music"), "subtitle": { "runs": [{ "text": "Auto playlist" }] },
              "navigationEndpoint": { "browseEndpoint": { "browseId": "VLLM" } } } },
            { "musicTwoRowItemRenderer": { "title": text("Road trip"), "subtitle": { "runs": [{ "text": "Ryan" }, { "text": " • " }, { "text": "42 songs" }] },
              "navigationEndpoint": { "browseEndpoint": { "browseId": "VLPLabc" } } } }
        ] } }] } } } }] } } });
        let p = parse_playlist_cards(&resp);
        assert_eq!(p.iter().map(|x| x.browse_id.as_str()).collect::<Vec<_>>(), vec!["VLLM", "VLPLabc"]);
        assert_eq!(p[1].subtitle, "Ryan • 42 songs");
    }

    #[test]
    fn playlist_page_and_continuation() {
        let resp = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [{ "musicResponsiveHeaderRenderer": {
                "title": text("Road trip"), "straplineTextOne": { "runs": [{ "text": "Ryan", "navigationEndpoint": { "browseEndpoint": { "browseId": "UCme" } } }] } } }] } } } }],
            "secondaryContents": { "sectionListRenderer": { "contents": [{ "musicPlaylistShelfRenderer": { "contents": [
                row("v1", "Digital Love", ("Daft Punk", "UCdp"), ("Discovery", "MPREdisc"), "4:58"),
                row("v2", "Midnight City", ("M83", "UCm83"), ("Hurry Up", "MPREhurry"), "4:03"),
                { "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "TOKEN1" } } } }
            ] } }] } }
        } } });
        let (pl, next) = parse_playlist_page(&resp, "VLPLabc");
        assert_eq!(pl.title, "Road trip");
        assert_eq!(pl.tracks.len(), 2);
        assert_eq!((pl.tracks[0].album.as_str(), pl.tracks[0].album_id.as_str()), ("Discovery", "MPREdisc"));
        assert_eq!(pl.tracks[1].artists[0].name, "M83");
        assert_eq!(pl.tracks[0].duration_sec, 298);
        assert_eq!(next.as_deref(), Some("TOKEN1"));

        let more = json!({ "onResponseReceivedActions": [{ "appendContinuationItemsAction": { "continuationItems": [
            row("v3", "Kids", ("MGMT", "UCmgmt"), ("Oracular", "MPREor"), "5:02")
        ] } }] });
        let (tracks, next) = parse_playlist_continuation(&more);
        assert_eq!(tracks.len(), 1);
        assert!(next.is_none());

        let liked = json!({ "contents": { "twoColumnBrowseResultsRenderer": { "secondaryContents": {} } } });
        assert_eq!(parse_playlist_page(&liked, "VLLM").0.title, "Liked music");
    }

    #[test]
    fn account_menu() {
        let resp = json!({ "actions": [{ "openPopupAction": { "popup": { "multiPageMenuRenderer": { "header": { "activeAccountHeaderRenderer": {
            "accountName": text("Ryan Mah"), "channelHandle": text("@ryanmah"),
            "accountPhoto": { "thumbnails": [{ "url": "https://a/s48" }, { "url": "https://a/s88" }] }
        } } } } } }] });
        assert_eq!(parse_account(&resp), YtAccount { name: "Ryan Mah".into(), handle: "@ryanmah".into(), photo: "https://a/s88".into() });
    }
}
