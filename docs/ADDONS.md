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
