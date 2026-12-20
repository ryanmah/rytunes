# Pages and items

Every addon request (`home`, `browse`, `search`) returns a **Page**.

## Page

```json
{
  "title": "Show name",
  "subtitle": "London · Monthly",
  "description": "Shown on browse pages.",
  "image": "https://…/art.jpg",
  "downloadable": false,
  "subtitleLinks": [{ "text": "London", "browse": "city:london" }],
  "sections": [
    {
      "title": "Episodes",
      "layout": "rows",
      "items": [],
      "more": "show:abc@12",
      "moreLabel": "Load more"
    }
  ]
}
```

| Field | |
|---|---|
| `title`, `subtitle`, `description`, `image` | The page's header. |
| `downloadable` | Adds a **Download** button for all the page's downloadable songs (zip addons). |
| `subtitleLinks` | Parts of the subtitle that open pages (see [Links](#links)). |
| `sections` | What's on the page, in order. |

## Section

| Field | |
|---|---|
| `title` | Heading. Can be empty. |
| `layout` | `cards` (an artwork grid), `rows` (a list with descriptions) or `live` (big cards with a LIVE badge). |
| `items` | The items. |
| `more` | A browse id for more. On `rows`, the next page's first section is added in place; on other layouts it opens as its own page. |
| `moreLabel` | The button's text, e.g. "Load more" or "See all". |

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
  "browse": "show:abc",
  "meta": { "artist": "…", "album": "…", "albumArtist": "…", "durationMs": 0, "trackNo": 1, "discNo": 1, "year": 2026, "isrc": "…" },
  "albumBrowse": "album:1",
  "artistBrowse": "artist:7",
  "download": false,
  "link": "https://example.com/ep-123"
}
```

| Field | |
|---|---|
| `id` | Unique within the page. |
| `title`, `subtitle`, `description`, `image` | What's shown. |
| `date`, `duration` (seconds), `tags` | Shown in rows. |
| `play` | How to play it (below). An item with only `play` plays when clicked. |
| `browse` | Opens that page when clicked. |
| `live` | `true` for endless streams: they play on their own instead of queueing the rest of the section. |
| `meta` | Song details: shown in the player and Now playing, used to match it to YouTube Music, and written as tags on download. |
| `albumBrowse`, `artistBrowse` | The song's album and artist pages: **Go to album** and **Go to artist** in its menu, and links on its names. |
| `download` | `true` adds **Download to library** (zip addons). |
| `link` | A web page for it: **Open on ‹addon›** and **Copy link** in its menu. |
| `subtitleLinks` | Parts of its subtitle that open pages (see [Links](#links)). |

### `play.via`

| Value | `play.url` is |
|---|---|
| `direct` | An audio stream or file ryTunes can decode: MP3, AAC, Ogg Vorbis, FLAC. |
| `ytdlp` | A page yt-dlp can play: SoundCloud, Mixcloud, Bandcamp, YouTube and more. |
| `resolve` | An id for the addon's `resolve` function (zip addons). |
| `match` | Not used: ryTunes plays the YouTube Music song that matches the item's title and `meta` (artist, length). Spotify works this way. |

## Links

Names in subtitles can open pages:

- In an item's subtitle (parts separated by ` · `), the part equal to
  `meta.artist` opens `artistBrowse`, and the part equal to `meta.album` opens
  `albumBrowse`.
- For anything else, or several artists ("A, B"), list each name in
  `subtitleLinks`: `[{ "text": "Massive Attack", "browse": "artist:7" }]`.
  Pages take `subtitleLinks` too.
- A song row's title opens its `albumBrowse` (unless that's the page shown).

So that right-click menus can offer **Find in** (search for the same thing in
the library, YouTube Music and other addons):

- give artist cards `artistBrowse` equal to their `browse`;
- give album cards a `meta` with `artist` and `album`;
- give songs a `meta` with `artist`.
