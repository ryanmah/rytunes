# ryTunes addons

An addon adds a media source to ryTunes. Each enabled addon gets its own
sidebar entry and page, and, if it can search, a **Search ‹name›** button on
the search page. NTS Radio ships as the first, built-in addon.

Anyone can host an addon as a small web service. Add it in
**Settings → Addons** by pasting its manifest address.

## Manifest

A JSON file, e.g. `https://example.org/my-addon/manifest.json`:

```json
{
  "id": "my-addon",
  "name": "My Addon",
  "description": "What it plays, in one line.",
  "version": "1.0.0",
  "protocol": 1,
  "icon": "lucide:radio-tower",
  "searchHint": "Search My Addon",
  "capabilities": ["home", "search"],
  "endpoint": "https://example.org/my-addon/api"
}
```

| Field | |
|---|---|
| `id` | Unique; lowercase letters, digits and dashes. |
| `icon` | `lucide:<name>` (radio-tower, radio, podcast, music, globe, mic, headphones, disc, tv, waves, sparkles, library, audio-lines, guitar, piano, drum, speaker, satellite, rss, cloud, star, heart, flame, moon, sun) or an https image address. |
| `capabilities` | `home` (required) and `search` (adds the search box and button). |
| `endpoint` | Where the requests below go. Absolute, or relative to the manifest; defaults to the manifest's folder. |
| `protocol` | `1`. ryTunes refuses addons that need a newer protocol. |

## Requests

All are `GET` and return a **Page**.

| Request | When |
|---|---|
| `{endpoint}/home` | The addon's sidebar page. |
| `{endpoint}/browse?id=<id>` | An item's `browse` id, or a section's `more` id. |
| `{endpoint}/search?q=<text>` | The addon's search box, and its button on the search page. |

## Page

```json
{
  "title": "Show name",
  "subtitle": "London · Monthly",
  "description": "Shown on browse pages.",
  "image": "https://…/art.jpg",
  "sections": [
    {
      "title": "Episodes",
      "layout": "rows",
      "items": [ … ],
      "more": "show:abc@12",
      "moreLabel": "Load more"
    }
  ]
}
```

`layout` is `live` (big cards with a LIVE badge), `cards` (an artwork grid) or
`rows` (a list with descriptions). `more` is a browse id: on `rows` the next
page's first section is appended in place ("Load more"); on other layouts it
opens as its own page ("See all").

## Item

```json
{
  "id": "ep-123",
  "title": "Episode title",
  "subtitle": "Host name",
  "description": "Two lines are shown in rows.",
  "image": "https://…/ep.jpg",
  "date": "2026-12-01",
  "duration": 3600,
  "tags": ["jazz", "soul"],
  "live": false,
  "play": { "url": "https://soundcloud.com/…", "via": "ytdlp" },
  "browse": "show:abc"
}
```

- `play.via` is `direct` (an audio stream or file ryTunes can decode: MP3,
  AAC, Ogg Vorbis, FLAC) or `ytdlp` (a page yt-dlp can play: SoundCloud,
  Mixcloud, Bandcamp, YouTube…).
- Set `live: true` for endless streams: they play on their own instead of
  queueing the rest of the section.
- An item with `browse` opens that page when clicked; with only `play`, it plays.

ryTunes ignores any `play`, `image` or page address that isn't `http(s)://`.

## Example

`examples/addon-example/server.py` is a complete addon in ~60 lines of
Python. Run it and add `http://127.0.0.1:8770/manifest.json`.

# Zip addons (protocol 2)

An addon can also be a zip file that runs inside ryTunes: no server needed.
Install it from **Settings → Addons → Install from file**. Spotify and Qobuz
(in `addons/` in this repository, and attached to every release) are built
this way.

The zip holds a `manifest.json` (at the top, or inside one folder) and a
JavaScript file. Besides the fields above, the manifest has:

```json
{
  "protocol": 2,
  "main": "main.js",
  "permissions": ["api.example.com", "*.example.org"],
  "settings": [
    { "key": "clientId", "label": "Client ID", "type": "text", "placeholder": "…", "help": "…" },
    { "key": "password", "label": "Password", "type": "password" },
    { "key": "quality", "label": "Quality", "type": "select", "options": ["High", "Low"] }
  ],
  "actions": [{ "id": "signIn", "label": "Sign in" }],
  "help": "Shown in Settings under the addon.",
  "links": [{ "label": "Get an API key", "url": "https://example.com/keys" }]
}
```

| Field | |
|---|---|
| `permissions` | The only hosts the script can reach (https only). `*.example.org` covers example.org and its subdomains. |
| `settings` | Fields shown in Settings. Values are stored owner-only on this computer; saved passwords are never shown again. |
| `actions` | Buttons in Settings; each calls the script's function with that name and shows the `message` it returns. |

## The script

It runs in its own QuickJS engine (plain JavaScript, no DOM or `fetch`),
on its own thread, with about 20 seconds of computing time per call (time
waiting on the network doesn't count). It defines global functions:

| Function | Returns |
|---|---|
| `home()` | A Page (required). |
| `browse(id)`, `search(q)` | A Page. |
| `resolve(id, intent)` | `{ url, ext?, headers?, via? }` for an item whose `play.via` is `"resolve"`; `intent` is `"stream"` or `"download"`. Called each time the song plays, so expiring addresses are fine. For FLAC delivered as DASH segments (fragmented MP4), return `{ segments: [initUrl, mediaUrl…], ext: "flac", headers? }` instead: ryTunes fetches them and unwraps a plain .flac file. |
| `status()` | `{ signedIn, text }`, shown next to the action buttons. |
| *(each action id)* | `{ message }`. |

Throwing an `Error` shows its message to the user.

### `host`

| | |
|---|---|
| `host.http({ url, method, headers, query, body, form, json })` | Returns `{ status, ok, headers, body }` and `.json()`. |
| `host.storage.get(k)` / `.set(k, v)` / `.remove(k)` | A private store for tokens and caches. |
| `host.settings()` | The user's settings. `host.forgetSetting(k)` drops one (e.g. a password once you have a token). |
| `host.oauth({ url, port })` | Opens `url` in the browser and waits (up to 5 minutes) for the redirect to `http://127.0.0.1:<port>/…`; returns its query parameters. The url's host must be in `permissions`. |
| `host.oauth({ url, redirect })` | For services whose redirect is a fixed `https://` address of their own app: opens `url` in a ryTunes window (no access to ryTunes itself) and returns the query of the first navigation to `redirect`. |
| `host.open(url)` | Opens `url` (a host in `permissions`) in the browser, e.g. a device-code approval page. |
| `host.sleep(ms)` | Waits up to 10 seconds, e.g. between sign-in polls; not counted against the script's time limit. |
| `host.md5(s)`, `host.sha256(s, "hex" \| "base64url")`, `host.random(n)`, `host.base64(s, urlSafe)`, `host.unbase64(s)` | Helpers (PKCE, request signing). |
| `host.log(...)`, `console.log(...)` | Written to ryTunes' log. |

### Extra item fields

| Field | |
|---|---|
| `play.via` | Also `"resolve"` (then `play.url` is an id for `resolve`) and `"match"`: plays the YouTube Music song matching `meta` (title, artist, length). |
| `meta` | `{ artist, album, albumArtist, durationMs, trackNo, discNo, year, isrc }`: shown in the player, used for matching and as tags on download. |
| `download` | `true` shows **Download to library**. Matched songs download through YouTube Music with the item's tags; others through `resolve(id, "download")`. |

A Page with `"downloadable": true` gets a **Download** button for all its songs.

Names in subtitles can open pages. In an item's subtitle (parts separated by
` · `), the part equal to `meta.artist` opens `artistBrowse` and the part equal
to `meta.album` opens `albumBrowse`. For more than one link (several artists,
"A, B"), items and Pages take
`"subtitleLinks": [{ "text": "Massive Attack", "browse": "artist:7" }]`.
A song row's title opens its `albumBrowse` (unless that's the page shown).
Give artist cards `artistBrowse` equal to their `browse`, and album cards a
`meta` with `artist` and `album`, so their menus can offer Find in.
