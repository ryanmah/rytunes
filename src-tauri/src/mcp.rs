//! ryTunes as an MCP server, so Claude can build playlists and
//! recommendations from your listening and from YouTube Music.
//!
//! Two halves:
//! * Inside the app, a server on 127.0.0.1 (random port, random key, both in
//!   `<app data>/mcp.json`, readable only by you) runs tools against the live
//!   library and player.
//! * `rytunes --mcp` is what Claude Desktop starts: an MCP server on stdio
//!   that forwards tool calls to the running app, opening it if needed.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::library::AiItem;
use crate::youtube::parser::{YtArtist, YtTrack};
use crate::{AppState, Command};

pub const SETTING_KEY: &str = "mcp_enabled";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Info {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

/// `<app data>/mcp.json`: the same folder Tauri uses for the app's data.
pub fn info_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("com.ryanmah.rytunes").join("mcp.json"))
}

pub fn read_info() -> Option<Info> {
    serde_json::from_str(&std::fs::read_to_string(info_path()?).ok()?).ok()
}

// ---- Tools --------------------------------------------------------------

pub const INSTRUCTIONS: &str = "ryTunes is the user's music player. Use these tools to make playlists and recommendations, and to help keep the library tidy.

Playlists and recommendations:
- Start with listening_profile to learn the user's taste (most-played artists and songs, favourites, recent plays) when a request depends on it (\"based on what I listen to\", \"more like my favourites\").
- For \"in the style of <artist>\": youtube_artist gives that artist's albums and YouTube Music's related artists; use your own knowledge of the scene too, then search_youtube_music for specific songs by the artists you pick. Prefer a varied, well-sequenced list over many songs by one artist.
- Check search_library first when the user's own collection may already have fitting songs.
- create_playlist saves your playlist under Playlists → Made by Claude, apart from the user's own playlists. Nothing is downloaded: YouTube Music songs stream when played. The user can press Keep to add it to their library (that downloads its YouTube songs). Don't promise downloads.
- play starts music right away.
- Aim for 15–30 songs unless asked otherwise. After creating, summarise briefly (title, a line on the mood, standout picks).

Library cleanup:
- library_issues lists albums missing cover art, songs with missing tags, likely duplicates and albums split across artist spellings.
- For missing covers: find_album_art gives candidates; pick the one whose title, artist and year match the album, then set_album_art. It only fills in missing covers. If nothing matches well, say so rather than guessing.
- Tag fixes and removing duplicates go through propose_cleanup: the user reviews each change in ryTunes and applies what they agree with. Nothing changes until they do. For duplicates, propose removing the lower-quality copy (lower bitrate or lossy when a lossless copy exists; YouTube downloads over local rips) and say why. Never propose removing both copies.";

fn track_schema() -> Value {
    json!({
        "type": "object",
        "description": "A song: either libraryId (from search_library/listening_profile) or videoId (from YouTube Music results; include title, artists and album when you have them).",
        "properties": {
            "libraryId": { "type": "integer" },
            "videoId": { "type": "string" },
            "title": { "type": "string" },
            "artists": { "type": "array", "items": { "type": "string" } },
            "album": { "type": "string" },
            "albumId": { "type": "string" },
            "durationSec": { "type": "integer" }
        }
    })
}

pub fn tools() -> Value {
    let read_only = json!({ "readOnlyHint": true, "openWorldHint": false });
    json!([
        {
            "name": "listening_profile",
            "title": "Listening profile",
            "description": "The user's taste: library size, most-played artists and songs, recently played songs, favourites and existing playlists.",
            "inputSchema": { "type": "object", "properties": { "limit": { "type": "integer", "description": "Items per list (default 25, max 100)." } } },
            "annotations": read_only
        },
        {
            "name": "search_library",
            "title": "Search my library",
            "description": "Songs in the user's own library matching words in title, artist or album. Every word must match.",
            "inputSchema": { "type": "object", "properties": { "query": { "type": "string" }, "limit": { "type": "integer", "description": "Default 50." } }, "required": ["query"] },
            "annotations": read_only
        },
        {
            "name": "search_youtube_music",
            "title": "Search YouTube Music",
            "description": "Songs, albums and artists on YouTube Music. Songs come with videoId, artists, album and duration, ready for create_playlist or play.",
            "inputSchema": { "type": "object", "properties": { "query": { "type": "string" }, "limit": { "type": "integer", "description": "Songs to return (default 15)." } }, "required": ["query"] },
            "annotations": { "readOnlyHint": true, "openWorldHint": true }
        },
        {
            "name": "youtube_artist",
            "title": "YouTube Music artist",
            "description": "An artist on YouTube Music by name or id: their albums and singles, and related artists (\"fans might also like\").",
            "inputSchema": { "type": "object", "properties": { "name": { "type": "string" }, "id": { "type": "string", "description": "Artist browse id (UC…), if known." } } },
            "annotations": { "readOnlyHint": true, "openWorldHint": true }
        },
        {
            "name": "youtube_album",
            "title": "YouTube Music album",
            "description": "The songs on a YouTube Music album (id from search or youtube_artist, starting MPRE).",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
            "annotations": { "readOnlyHint": true, "openWorldHint": true }
        },
        {
            "name": "list_playlists",
            "title": "List playlists",
            "description": "The user's own playlists (read only for you) and the playlists you made (aiPlaylists), with ids and sizes.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only
        },
        {
            "name": "create_playlist",
            "title": "Create a playlist",
            "description": "Saves a playlist under Playlists → Made by Claude, in the given order: library songs and YouTube Music songs (which stream; nothing is downloaded). The user can keep it in their library later.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "note": { "type": "string", "description": "One line on the idea or mood, shown under the title." },
                    "tracks": { "type": "array", "items": track_schema() },
                    "play": { "type": "boolean", "description": "Start playing it right away (default false)." }
                },
                "required": ["name", "tracks"]
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        },
        {
            "name": "add_to_playlist",
            "title": "Add to a playlist you made",
            "description": "Appends songs to one of your playlists (an id from aiPlaylists in list_playlists).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "playlistId": { "type": "integer" },
                    "tracks": { "type": "array", "items": track_schema() }
                },
                "required": ["playlistId", "tracks"]
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        },
        {
            "name": "library_issues",
            "title": "Library issues",
            "description": "What needs tidying in the user's library: albums without cover art, songs with missing tags, likely duplicate songs, and albums split across artist spellings.",
            "inputSchema": { "type": "object", "properties": { "limit": { "type": "integer", "description": "Items per list (default 40, max 200)." } } },
            "annotations": read_only
        },
        {
            "name": "find_album_art",
            "title": "Find album art",
            "description": "Cover art candidates for a library album (albumId from library_issues), from Apple Music and the Cover Art Archive, with each candidate's title, artist and year so you can pick the right one.",
            "inputSchema": { "type": "object", "properties": { "albumId": { "type": "string" } }, "required": ["albumId"] },
            "annotations": { "readOnlyHint": true, "openWorldHint": true }
        },
        {
            "name": "set_album_art",
            "title": "Save album art",
            "description": "Downloads a cover (url from find_album_art) and saves it as cover.jpg in the album's folder. Only for albums with no cover; the user can undo it.",
            "inputSchema": { "type": "object", "properties": { "albumId": { "type": "string" }, "url": { "type": "string" } }, "required": ["albumId", "url"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true }
        },
        {
            "name": "propose_cleanup",
            "title": "Propose library fixes",
            "description": "Suggests tag fixes and removals for the user to review in ryTunes. Nothing changes until they apply it. Each change: { kind: \"retag\", trackIds, set: { title?, artist?, albumArtist?, album?, year?, trackNo? }, reason } or { kind: \"remove\", trackIds, reason } (moves the files to the trash).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "A short name for this set of fixes." },
                    "changes": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["title", "changes"]
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        },
        {
            "name": "play",
            "title": "Play now",
            "description": "Plays songs in ryTunes right away, replacing the queue (YouTube songs stream without downloading). Or pass playlistId (the user's) or aiPlaylistId (yours) to play a playlist.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tracks": { "type": "array", "items": track_schema() },
                    "playlistId": { "type": "integer" },
                    "aiPlaylistId": { "type": "integer" },
                    "shuffle": { "type": "boolean" }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true }
        },
        {
            "name": "now_playing",
            "title": "Now playing",
            "description": "The song playing in ryTunes and what's queued next.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only
        }
    ])
}

/// YouTube songs seen in results, so a call can pass just a videoId.
static SEEN: Mutex<Option<HashMap<String, YtTrack>>> = Mutex::new(None);

fn remember(tracks: &[YtTrack]) {
    let mut g = SEEN.lock();
    let m = g.get_or_insert_with(HashMap::new);
    if m.len() > 5000 {
        m.clear();
    }
    for t in tracks {
        m.insert(t.video_id.clone(), t.clone());
    }
}

fn yt_json(t: &YtTrack) -> Value {
    json!({
        "videoId": t.video_id,
        "title": t.title,
        "artists": t.artists.iter().map(|a| a.name.clone()).collect::<Vec<_>>(),
        "album": t.album,
        "albumId": t.album_id,
        "durationSec": t.duration_sec,
        "year": t.year,
    })
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TrackArg {
    library_id: Option<i64>,
    video_id: Option<String>,
    title: String,
    artists: Vec<String>,
    album: String,
    album_id: String,
    duration_sec: u64,
}

impl TrackArg {
    fn yt(&self) -> Option<YtTrack> {
        let id = self.video_id.clone()?;
        let seen = SEEN.lock().as_ref().and_then(|m| m.get(&id).cloned());
        let mut t = seen.unwrap_or(YtTrack { video_id: id, available: true, ..Default::default() });
        if !self.title.is_empty() {
            t.title = self.title.clone();
        }
        if !self.artists.is_empty() {
            t.artists = self.artists.iter().map(|n| YtArtist { name: n.clone(), id: String::new() }).collect();
        }
        if !self.album.is_empty() {
            t.album = self.album.clone();
        }
        if !self.album_id.is_empty() {
            t.album_id = self.album_id.clone();
        }
        if self.duration_sec > 0 {
            t.duration_sec = self.duration_sec;
        }
        Some(t)
    }
}

fn arg<T: for<'de> Deserialize<'de>>(args: &Value, key: &str) -> Option<T> {
    args.get(key).and_then(|v| serde_json::from_value(v.clone()).ok())
}

fn lib_json(t: &crate::library::Track) -> Value {
    json!({ "libraryId": t.id, "title": t.title, "artist": t.artist, "album": t.album, "year": t.year, "durationSec": t.duration_ms / 1000, "plays": t.play_count, "favourite": t.favourite })
}

/// Turns tool arguments into AI playlist items. Returns (items, skipped).
fn ai_items(app: &AppHandle, tracks: &[TrackArg]) -> (Vec<AiItem>, Vec<String>) {
    let state = app.state::<AppState>();
    let lib = state.library.lock();
    let (mut items, mut skipped) = (vec![], vec![]);
    for t in tracks {
        if let Some(id) = t.library_id {
            match lib.track(id) {
                Ok(Some(_)) => items.push(AiItem::Library(id)),
                _ => skipped.push(format!("library song {id} wasn't found")),
            }
        } else if let Some(yt) = t.yt() {
            match lib.track_by_youtube_id(&yt.video_id) {
                Ok(Some(have)) => items.push(AiItem::Library(have.id)),
                _ => items.push(AiItem::Youtube(yt)),
            }
        } else {
            skipped.push("a song with neither libraryId nor videoId".into());
        }
    }
    (items, skipped)
}

/// An AI playlist's songs as queue entries: library tracks, or YouTube songs
/// that stream (or the library copy, if it's been downloaded since).
pub fn ai_queue(lib: &crate::library::Library, id: i64) -> anyhow::Result<Vec<crate::library::Track>> {
    Ok(lib
        .ai_playlist_items(id)?
        .into_iter()
        .filter_map(|it| match it {
            AiItem::Library(t) => lib.track(t).ok().flatten(),
            AiItem::Youtube(y) => Some(lib.track_by_youtube_id(&y.video_id).ok().flatten().unwrap_or_else(|| crate::yt_queue_track(&y, ""))),
        })
        .collect())
}

/// Keeps an AI playlist: it becomes one of the user's playlists, and its
/// YouTube songs download into the library, filling their places as they finish.
pub fn keep_ai_playlist(app: &AppHandle, id: i64) -> Result<i64, String> {
    let state = app.state::<AppState>();
    let e = |e: anyhow::Error| format!("{e:#}");
    let mut to_download = vec![];
    let new_id = {
        let lib = state.library.lock();
        let pl = lib.ai_playlists().map_err(e)?.into_iter().find(|p| p.id == id).ok_or("That playlist wasn't found.")?;
        let items = lib.ai_playlist_items(id).map_err(e)?;
        let new_id = lib.create_playlist(&pl.name, &[]).map_err(e)?;
        for (pos, it) in items.iter().enumerate() {
            let pos = pos as i64;
            match it {
                AiItem::Library(t) => lib.insert_playlist_item(new_id, pos, *t).map_err(e)?,
                AiItem::Youtube(y) => match lib.track_by_youtube_id(&y.video_id).map_err(e)? {
                    Some(have) => lib.insert_playlist_item(new_id, pos, have.id).map_err(e)?,
                    None => {
                        lib.add_pending(new_id, pos, &y.video_id).map_err(e)?;
                        to_download.push(y.clone());
                    }
                },
            }
        }
        lib.delete_ai_playlist(id).map_err(e)?;
        new_id
    };
    if !to_download.is_empty() {
        state.downloader.enqueue(to_download, "").map_err(|e| format!("{e:#}"))?;
    }
    let _ = app.emit("library-changed", ());
    Ok(new_id)
}

fn queue_tracks(app: &AppHandle, tracks: &[TrackArg]) -> Vec<crate::library::Track> {
    let state = app.state::<AppState>();
    let lib = state.library.lock();
    tracks
        .iter()
        .filter_map(|t| {
            if let Some(id) = t.library_id {
                lib.track(id).ok().flatten()
            } else {
                let yt = t.yt()?;
                Some(lib.track_by_youtube_id(&yt.video_id).ok().flatten().unwrap_or_else(|| crate::yt_queue_track(&yt, "")))
            }
        })
        .collect()
}

/// Runs one tool against the live app.
pub async fn call(app: &AppHandle, name: &str, args: Value) -> Result<Value, String> {
    let state = app.state::<AppState>();
    let e = |e: anyhow::Error| format!("{e:#}");
    match name {
        "listening_profile" => {
            let limit = arg::<usize>(&args, "limit").unwrap_or(25).clamp(1, 100);
            state.library.lock().listening_profile(limit).map_err(e)
        }
        "search_library" => {
            let q: String = arg(&args, "query").ok_or("query is required")?;
            let limit = arg::<usize>(&args, "limit").unwrap_or(50).clamp(1, 200);
            let (_, _, tracks) = state.library.lock().search(&q, limit).map_err(e)?;
            Ok(json!({ "songs": tracks.iter().take(limit).map(lib_json).collect::<Vec<_>>() }))
        }
        "search_youtube_music" => {
            let q: String = arg(&args, "query").ok_or("query is required")?;
            let limit = arg::<usize>(&args, "limit").unwrap_or(15).clamp(1, 50);
            let r = state.yt.search(&q).await.map_err(e)?;
            remember(&r.songs);
            Ok(json!({
                "songs": r.songs.iter().take(limit).map(yt_json).collect::<Vec<_>>(),
                "albums": r.albums.iter().take(8).map(|a| json!({ "id": a.browse_id, "title": a.title, "artists": a.artists.iter().map(|x| x.name.clone()).collect::<Vec<_>>(), "year": a.year, "kind": a.kind })).collect::<Vec<_>>(),
                "artists": r.artists.iter().take(6).map(|a| json!({ "id": a.browse_id, "name": a.name })).collect::<Vec<_>>(),
            }))
        }
        "youtube_artist" => {
            let id = match arg::<String>(&args, "id").filter(|s| !s.is_empty()) {
                Some(id) => id,
                None => {
                    let n: String = arg(&args, "name").ok_or("name or id is required")?;
                    state.yt.find_artist(&n).await.map_err(e)?.ok_or_else(|| format!("No artist called {n} on YouTube Music."))?.browse_id
                }
            };
            let a = state.yt.artist(&id).await.map_err(e)?;
            Ok(json!({
                "id": id,
                "name": a.name,
                "albums": a.albums.iter().take(40).map(|x| json!({ "id": x.browse_id, "title": x.title, "year": x.year, "kind": x.kind })).collect::<Vec<_>>(),
                "relatedArtists": a.related.iter().map(|r| json!({ "id": r.browse_id, "name": r.name })).collect::<Vec<_>>(),
            }))
        }
        "youtube_album" => {
            let id: String = arg(&args, "id").ok_or("id is required")?;
            let a = state.yt.album(&id).await.map_err(e)?;
            remember(&a.tracks);
            Ok(json!({ "id": id, "title": a.title, "artists": a.artists.iter().map(|x| x.name.clone()).collect::<Vec<_>>(), "year": a.year, "songs": a.tracks.iter().map(yt_json).collect::<Vec<_>>() }))
        }
        "list_playlists" => {
            let lib = state.library.lock();
            let p = lib.playlists().map_err(e)?;
            let ai = lib.ai_playlists().map_err(e)?;
            Ok(json!({
                "playlists": p.iter().map(|p| json!({ "id": p.id, "name": p.name, "tracks": p.track_count })).collect::<Vec<_>>(),
                "aiPlaylists": ai.iter().map(|p| json!({ "id": p.id, "name": p.name, "note": p.note, "tracks": p.track_count })).collect::<Vec<_>>(),
            }))
        }
        "create_playlist" | "add_to_playlist" => {
            let tracks: Vec<TrackArg> = arg(&args, "tracks").ok_or("tracks is required")?;
            let (items, skipped) = ai_items(app, &tracks);
            let (id, pl_name) = {
                let lib = state.library.lock();
                if name == "create_playlist" {
                    let n: String = arg::<String>(&args, "name").filter(|s| !s.trim().is_empty()).ok_or("name is required")?;
                    let note = arg::<String>(&args, "note").unwrap_or_default();
                    let id = lib.create_ai_playlist(n.trim(), note.trim()).map_err(e)?;
                    lib.set_ai_playlist_items(id, &items).map_err(e)?;
                    (id, n.trim().to_string())
                } else {
                    let id: i64 = arg(&args, "playlistId").ok_or("playlistId is required")?;
                    let pl = lib.ai_playlists().map_err(e)?.into_iter().find(|p| p.id == id).ok_or("No playlist of yours with that id (you can only add to aiPlaylists).")?;
                    lib.add_ai_playlist_items(id, &items).map_err(e)?;
                    (id, pl.name)
                }
            };
            let _ = app.emit("library-changed", ());
            if name == "create_playlist" && arg::<bool>(&args, "play").unwrap_or(false) {
                let q = ai_queue(&state.library.lock(), id).map_err(e)?;
                if !q.is_empty() {
                    state.player.send(Command::Load { queue: q, start: 0 });
                }
            }
            let streaming = items.iter().filter(|i| matches!(i, AiItem::Youtube(_))).count();
            Ok(json!({
                "aiPlaylistId": id,
                "name": pl_name,
                "added": items.len(),
                "fromLibrary": items.len() - streaming,
                "streaming": streaming,
                "skipped": skipped,
                "note": "Saved under Playlists → Made by Claude. YouTube Music songs stream; nothing was downloaded. The user can press Keep to add it to their library.",
            }))
        }
        "library_issues" => {
            let limit = arg::<usize>(&args, "limit").unwrap_or(40).clamp(1, 200);
            crate::cleanup::library_issues(&state.library.lock(), limit).map_err(e)
        }
        "find_album_art" => {
            let id: String = arg(&args, "albumId").ok_or("albumId is required")?;
            let a = state.library.lock().album(&id).map_err(e)?.ok_or("No album with that id.")?;
            let found = crate::cleanup::find_art(&a.artist, &a.title).await;
            Ok(json!({ "album": { "albumId": a.id, "title": a.title, "artist": a.artist, "year": a.year }, "candidates": found }))
        }
        "set_album_art" => {
            let id: String = arg(&args, "albumId").ok_or("albumId is required")?;
            let url: String = arg(&args, "url").ok_or("url is required")?;
            crate::cleanup::set_art(app, &id, &url).await
        }
        "propose_cleanup" => {
            let title = arg::<String>(&args, "title").unwrap_or_else(|| "Library fixes".into());
            let changes: Vec<crate::cleanup::Change> = serde_json::from_value(args.get("changes").cloned().unwrap_or_default()).map_err(|err| format!("changes: {err}"))?;
            crate::cleanup::propose(app, &title, changes)
        }
        "play" => {
            let shuffle = arg::<bool>(&args, "shuffle").unwrap_or(false);
            let mut q = if let Some(id) = arg::<i64>(&args, "aiPlaylistId") {
                ai_queue(&state.library.lock(), id).map_err(e)?
            } else if let Some(id) = arg::<i64>(&args, "playlistId") {
                state.library.lock().playlist_tracks(id).map_err(e)?
            } else {
                let tracks: Vec<TrackArg> = arg(&args, "tracks").ok_or("tracks or playlistId is required")?;
                queue_tracks(app, &tracks)
            };
            if q.is_empty() {
                return Err("Nothing to play.".into());
            }
            if shuffle {
                let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
                let mut x = seed | 1;
                for i in (1..q.len()).rev() {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    q.swap(i, (x % (i as u64 + 1)) as usize);
                }
            }
            let n = q.len();
            let first = q[0].title.clone();
            state.player.send(Command::Load { queue: q, start: 0 });
            Ok(json!({ "playing": first, "queued": n }))
        }
        "now_playing" => {
            let p = state.player.state();
            let cur = p.index.and_then(|i| p.queue.get(i));
            Ok(json!({
                "playing": p.playing,
                "current": cur.map(|t| json!({ "title": t.title, "artist": t.artist, "album": t.album })),
                "positionSec": p.position_ms / 1000,
                "upNext": p.index.map(|i| p.queue.iter().skip(i + 1).take(10).map(|t| json!({ "title": t.title, "artist": t.artist })).collect::<Vec<_>>()).unwrap_or_default(),
            }))
        }
        _ => Err(format!("Unknown tool {name}")),
    }
}

// ---- In-app server -----------------------------------------------------

static SERVER: Mutex<Option<(u16, std::sync::Arc<std::sync::atomic::AtomicBool>)>> = Mutex::new(None);

fn new_token() -> String {
    let mut b = [0u8; 24];
    getrandom::getrandom(&mut b).expect("random");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Starts the local server (if not running) and writes mcp.json.
pub fn start(app: &AppHandle) -> Result<u16, String> {
    if let Some((port, _)) = SERVER.lock().as_ref() {
        return Ok(*port);
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = new_token();
    let path = info_path().ok_or("No app data folder")?;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&path, serde_json::to_string(&Info { port, token: token.clone(), pid: std::process::id() }).unwrap()).map_err(|e| e.to_string())?;
    crate::youtube::account::restrict(&path);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    *SERVER.lock() = Some((port, stop.clone()));
    let app = app.clone();
    std::thread::Builder::new()
        .name("rytunes-mcp".into())
        .spawn(move || {
            for conn in listener.incoming() {
                if stop.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let Ok(conn) = conn else { continue };
                let (app, token) = (app.clone(), token.clone());
                std::thread::spawn(move || {
                    if let Err(e) = serve(conn, &app, &token) {
                        log::warn!("mcp connection: {e}");
                    }
                });
            }
        })
        .map_err(|e| e.to_string())?;
    log::info!("assistant (MCP) server on 127.0.0.1:{port}");
    Ok(port)
}

pub fn stop() {
    if let Some((port, flag)) = SERVER.lock().take() {
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", port)); // wake the accept loop
    }
    if let Some(p) = info_path() {
        let _ = std::fs::remove_file(p);
    }
}

pub fn running_port() -> Option<u16> {
    SERVER.lock().as_ref().map(|(p, _)| *p)
}

/// One HTTP request: POST /call {"name","arguments"} with the key as a bearer token.
fn serve(mut conn: TcpStream, app: &AppHandle, token: &str) -> std::io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(conn.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let (mut len, mut auth) = (0usize, String::new());
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        let (k, v) = h.split_once(':').unwrap_or((&h, ""));
        match k.trim().to_ascii_lowercase().as_str() {
            "content-length" => len = v.trim().parse().unwrap_or(0),
            "authorization" => auth = v.trim().to_string(),
            _ => {}
        }
    }
    let respond = |conn: &mut TcpStream, code: &str, body: &Value| {
        let b = body.to_string();
        write!(conn, "HTTP/1.1 {code}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len())
    };
    if !request_line.starts_with("POST /call ") {
        return respond(&mut conn, "404 Not Found", &json!({ "error": "not found" }));
    }
    if !constant_eq(auth.strip_prefix("Bearer ").unwrap_or(""), token) {
        return respond(&mut conn, "401 Unauthorized", &json!({ "error": "bad key" }));
    }
    if len > 4 * 1024 * 1024 {
        return respond(&mut conn, "413 Payload Too Large", &json!({ "error": "too large" }));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let name = req["name"].as_str().unwrap_or("").to_string();
    let args = req.get("arguments").cloned().unwrap_or(json!({}));
    log::info!("assistant tool: {name}");
    let result = tauri::async_runtime::block_on(call(app, &name, args));
    let out = match result {
        Ok(v) => json!({ "ok": true, "result": v }),
        Err(e) => json!({ "ok": false, "error": e }),
    };
    respond(&mut conn, "200 OK", &out)
}

fn constant_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ---- Claude Desktop setup ------------------------------------------------

/// The command Claude should run: this app with `--mcp`. (An AppImage's own
/// path, not the temporary mount it runs from.)
pub fn launch_command() -> Option<String> {
    if let Some(a) = std::env::var_os("APPIMAGE") {
        return Some(a.to_string_lossy().into());
    }
    std::env::current_exe().ok().map(|p| p.to_string_lossy().into())
}

pub fn claude_desktop_config() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(dirs::home_dir()?.join("Library/Application Support/Claude/claude_desktop_config.json"))
    } else if cfg!(windows) {
        Some(dirs::config_dir()?.join("Claude").join("claude_desktop_config.json"))
    } else {
        Some(dirs::config_dir()?.join("Claude").join("claude_desktop_config.json"))
    }
}

/// Whether Claude Desktop's config already points at this app.
pub fn claude_desktop_configured() -> bool {
    let (Some(path), Some(cmd)) = (claude_desktop_config(), launch_command()) else { return false };
    let Ok(v) = std::fs::read_to_string(path).map(|t| serde_json::from_str::<Value>(&t).unwrap_or(Value::Null)) else { return false };
    v["mcpServers"]["rytunes"]["command"].as_str() == Some(cmd.as_str())
}

/// Adds ryTunes to Claude Desktop's MCP servers, keeping everything else
/// (and a .bak copy of the old file).
pub fn add_to_claude_desktop() -> Result<PathBuf, String> {
    let path = claude_desktop_config().ok_or("Couldn't find where Claude Desktop keeps its settings.")?;
    let cmd = launch_command().ok_or("Couldn't find ryTunes' own location.")?;
    let mut v: Value = match std::fs::read_to_string(&path) {
        Ok(t) if !t.trim().is_empty() => serde_json::from_str(&t).map_err(|e| format!("Claude Desktop's settings file isn't valid JSON, so it was left alone ({e}). Fix it or add ryTunes by hand."))?,
        _ => json!({}),
    };
    if !v.is_object() {
        return Err("Claude Desktop's settings file has an unexpected shape; add ryTunes by hand.".into());
    }
    if path.exists() {
        let _ = std::fs::copy(&path, path.with_extension("json.bak"));
    }
    if !v["mcpServers"].is_object() {
        v["mcpServers"] = json!({});
    }
    v["mcpServers"]["rytunes"] = json!({ "command": cmd, "args": ["--mcp"] });
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap()).map_err(|e| e.to_string())?;
    Ok(path)
}

// ---- stdio bridge (rytunes --mcp) ----------------------------------------

fn post_call(info: &Info, name: &str, args: &Value) -> Result<Value, String> {
    let body = json!({ "name": name, "arguments": args }).to_string();
    let mut s = TcpStream::connect(("127.0.0.1", info.port)).map_err(|e| format!("connect: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(120))).ok();
    write!(
        s,
        "POST /call HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        info.token,
        body.len()
    )
    .map_err(|e| e.to_string())?;
    let mut resp = String::new();
    s.read_to_string(&mut resp).map_err(|e| e.to_string())?;
    let (head, body) = resp.split_once("\r\n\r\n").ok_or("bad response")?;
    if !head.starts_with("HTTP/1.1 200") {
        return Err(format!("ryTunes refused the request ({})", head.lines().next().unwrap_or("")));
    }
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if v["ok"].as_bool() == Some(true) {
        Ok(v["result"].clone())
    } else {
        Err(v["error"].as_str().unwrap_or("failed").to_string())
    }
}

/// Finds the running app, starting it if it isn't open.
fn connect() -> Result<Info, String> {
    if let Some(i) = read_info().filter(|i| TcpStream::connect_timeout(&([127, 0, 0, 1], i.port).into(), Duration::from_millis(500)).is_ok()) {
        return Ok(i);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Detached, so ryTunes keeps running when Claude closes its MCP servers.
    let spawn = |breakaway: bool| {
        let mut c = std::process::Command::new(&exe);
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
            c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | if breakaway { CREATE_BREAKAWAY_FROM_JOB } else { 0 });
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
        let _ = breakaway;
        c.spawn()
    };
    // Breaking away from Claude's job is refused if the job doesn't allow it: then start it normally.
    spawn(true).or_else(|_| spawn(false)).map_err(|e| format!("Couldn't open ryTunes: {e}"))?;
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(500));
        if let Some(i) = read_info().filter(|i| TcpStream::connect_timeout(&([127, 0, 0, 1], i.port).into(), Duration::from_millis(300)).is_ok()) {
            return Ok(i);
        }
    }
    Err("ryTunes didn't answer. Open ryTunes, and check Settings → Addons → Claude assistant is on.".into())
}

const PROTOCOLS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Handles one JSON-RPC message; None for notifications.
pub fn handle(msg: &Value, call_tool: &mut dyn FnMut(&str, &Value) -> Result<Value, String>) -> Option<Value> {
    let id = msg.get("id").cloned()?;
    let method = msg["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => {
            let asked = msg["params"]["protocolVersion"].as_str().unwrap_or("");
            let version = if PROTOCOLS.contains(&asked) { asked } else { PROTOCOLS[1] };
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "rytunes", "title": "ryTunes", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            let args = msg["params"].get("arguments").cloned().unwrap_or(json!({}));
            Ok(match call_tool(name, &args) {
                Ok(v) => json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap() }], "structuredContent": v, "isError": false }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            })
        }
        _ => Err(json!({ "code": -32601, "message": format!("Method not found: {method}") })),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
    })
}

/// `rytunes --mcp`: MCP over stdio, forwarding tool calls to the app.
pub fn bridge() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut info: Option<Info> = None;
    let mut call_tool = |name: &str, args: &Value| -> Result<Value, String> {
        if info.is_none() {
            info = Some(connect()?);
        }
        match post_call(info.as_ref().unwrap(), name, args) {
            Err(e) if e.starts_with("connect") => {
                // The app restarted (new port): find it again once.
                info = Some(connect()?);
                post_call(info.as_ref().unwrap(), name, args)
            }
            r => r,
        }
    };
    for line in stdin.lock().lines().map_while(|l| l.ok()) {
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(&msg, &mut call_tool),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
        };
        if let Some(r) = reply {
            let _ = writeln!(out, "{r}");
            let _ = out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_rpc_flow() {
        let mut calls = vec![];
        let mut tool = |n: &str, a: &Value| -> Result<Value, String> {
            calls.push(n.to_string());
            if n == "fail" { Err("nope".into()) } else { Ok(json!({ "echo": a })) }
        };
        let init = handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } }), &mut tool).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(init["result"]["capabilities"]["tools"].is_object());
        assert!(handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), &mut tool).is_none());
        let list = handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }), &mut tool).unwrap();
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"create_playlist") && names.contains(&"listening_profile"));
        for t in list["result"]["tools"].as_array().unwrap() {
            assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        }
        let ok = handle(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "x", "arguments": { "a": 1 } } }), &mut tool).unwrap();
        assert_eq!(ok["result"]["isError"], false);
        assert_eq!(ok["result"]["structuredContent"]["echo"]["a"], 1);
        let bad = handle(&json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "fail" } }), &mut tool).unwrap();
        assert_eq!(bad["result"]["isError"], true);
        let unknown = handle(&json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/list" }), &mut tool).unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
        let old = handle(&json!({ "jsonrpc": "2.0", "id": 6, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } }), &mut tool).unwrap();
        assert_eq!(old["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(calls, vec!["x", "fail"]);
    }

    #[test]
    fn keys_compare_safely() {
        assert!(constant_eq("abc", "abc"));
        assert!(!constant_eq("abc", "abd") && !constant_eq("ab", "abc"));
        assert_eq!(new_token().len(), 48);
    }
}
