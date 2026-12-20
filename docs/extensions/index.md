# Making addons

An addon adds a source of music to ryTunes: a radio network, an archive, a
streaming service, a friend's server. Each addon gets a sidebar entry and a
page, can search, and can play and download songs. NTS, Qobuz, Tidal and
Spotify are all addons.

There are two kinds:

| | Zip addon | Web addon |
|---|---|---|
| Runs | Inside ryTunes (JavaScript) | On your own web server (any language) |
| Installed with | **Install from file…** | **Add** + the manifest's address |
| Good for | Wrapping a service's API; sign-ins; downloads | Sharing a catalogue you host |
| Reference | [Zip addons](zip-addons.md) | [Web addons](web-addons.md) |

Both return the same kind of data, **Pages** of sections and items, described
in [Pages and items](pages.md).

## Your first addon

This walks through a complete zip addon for the
[Internet Archive](https://archive.org/details/audio)'s free live recordings.
The finished files are in
[`examples/zip-addon-example`](https://github.com/ryanmah/rytunes/tree/main/examples/zip-addon-example).

### 1. The manifest

Make a folder with a `manifest.json`:

```json
{
  "id": "internet-archive",
  "name": "Internet Archive",
  "description": "Live concerts and free music from the Internet Archive.",
  "version": "1.0.0",
  "protocol": 2,
  "main": "main.js",
  "icon": "lucide:library",
  "searchHint": "Search the Internet Archive",
  "capabilities": ["home", "search"],
  "permissions": ["archive.org"]
}
```

`permissions` lists the only hosts the script may contact; ryTunes refuses
anything else. `capabilities` says the addon has a home page and can search.

### 2. The home page

Make `main.js`. ryTunes calls `home()` when the addon's page opens, and shows
the **Page** it returns:

```js
function home() {
  const r = host.http({
    url: "https://archive.org/advancedsearch.php",
    query: { q: "collection:etree", "fl[]": "identifier,title,creator", "sort[]": "downloads desc", rows: "24", output: "json" },
  });
  const recordings = r.json().response.docs.map((d) => ({
    id: d.identifier,
    title: d.title,
    subtitle: d.creator,
    image: `https://archive.org/services/img/${d.identifier}`,
    browse: `item:${d.identifier}`,
  }));
  return { title: "Internet Archive", sections: [{ title: "Most downloaded", layout: "cards", items: recordings }] };
}
```

`host.http` makes the request; there's no `fetch` in an addon. Each item with
a `browse` id opens another page when clicked.

### 3. Opening an item

Clicking a card calls `browse(id)` with its `browse` id. Return the
recording's songs, each with `play`:

```js
function browse(id) {
  const identifier = id.replace(/^item:/, "");
  const m = host.http({ url: `https://archive.org/metadata/${identifier}` }).json();
  const songs = m.files
    .filter((f) => f.format === "VBR MP3")
    .map((f) => ({
      id: f.name,
      title: f.title || f.name,
      subtitle: m.metadata.creator,
      play: { url: `https://archive.org/download/${identifier}/${encodeURIComponent(f.name)}`, via: "direct" },
      meta: { artist: m.metadata.creator, album: m.metadata.title },
    }));
  return { title: m.metadata.title, sections: [{ title: "Songs", layout: "rows", items: songs }] };
}
```

`via: "direct"` means the address is an audio file ryTunes plays itself.
`meta` gives the player the song's artist and album.

### 4. Search

`search(q)` returns a Page too. With `"search"` in `capabilities`, the addon's
page gets a search box and the search results page gets a **Search Internet
Archive** button.

```js
function search(q) {
  // …the same request as home(), with q in the query
}
```

### 5. Install and try it

Zip the folder's contents (the manifest at the top of the zip, or inside one
folder):

```bash
cd zip-addon-example && zip -r ../internet-archive.zip .
```

In ryTunes, **Settings → Addons → Install from file…** and choose the zip.
**Internet Archive** appears in the sidebar.

To change it, edit the files, zip again and install again: the new version
replaces the old one and keeps its settings. `host.log(...)` writes to ryTunes'
log file (see [Troubleshooting](../troubleshooting.md#reporting-a-problem)),
and an `Error` you throw shows as a message in ryTunes.

### Going further

The finished example also has a setting (which collection to show), item
descriptions and song lengths. From there:

- [Zip addons](zip-addons.md): settings, sign-in buttons, OAuth, storage,
  and resolving addresses that expire.
- [Pages and items](pages.md): layouts, "Load more", links on artist and
  album names, and downloads.
- The Qobuz, Tidal, Spotify and NTS addons in
  [`addons/`](https://github.com/ryanmah/rytunes/tree/main/addons) are full
  examples.

## Sharing your addon

Attach the zip to a GitHub release or anywhere people can download it, and
tell them to install it with **Install from file…**. Say in your README which
websites it contacts and what it needs (an account, an API key).
