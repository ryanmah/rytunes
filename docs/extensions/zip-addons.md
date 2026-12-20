# Zip addons

A zip addon runs inside ryTunes: no server needed. It's a zip file holding a
`manifest.json` (at the top, or inside one folder) and a JavaScript file.
Users install it from **Settings → Addons → Install from file…**.

## Manifest

```json
{
  "id": "my-addon",
  "name": "My Addon",
  "description": "What it plays, in one line.",
  "version": "1.0.0",
  "protocol": 2,
  "main": "main.js",
  "icon": "lucide:radio-tower",
  "searchHint": "Search My Addon",
  "capabilities": ["home", "search"],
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
| `id` | Unique; lowercase letters, digits and dashes. Installing a zip with the same `id` replaces that addon and keeps its settings. |
| `version` | Shown in Settings. |
| `protocol` | `2` for zip addons. |
| `main` | The script file. |
| `icon` | `lucide:<name>` (radio-tower, radio, podcast, music, globe, mic, headphones, disc, tv, waves, sparkles, library, audio-lines, guitar, piano, drum, speaker, satellite, rss, cloud, star, heart, flame, moon, sun) or an https image address. |
| `capabilities` | `home` (required) and `search` (adds the search box, the button on the search page and the **Find in** entry). |
| `searchHint` | Placeholder text in the addon's search box. |
| `permissions` | The only hosts the script can reach (https only). `*.example.org` covers example.org and its subdomains. |
| `settings` | Fields shown in Settings. Values are stored owner-only on the user's computer; saved passwords are never shown again. |
| `actions` | Buttons in Settings; each calls the script's function with that name and shows the `message` it returns. |
| `help`, `links` | Text and links shown in the addon's settings. |

## The script

It runs in its own [QuickJS](https://bellard.org/quickjs/) engine: plain
modern JavaScript, with no DOM, `fetch` or modules. Each call gets its own
thread and about 20 seconds of computing time (time spent waiting on the
network doesn't count).

It defines global functions:

| Function | Returns |
|---|---|
| `home()` | A [Page](pages.md). Required. |
| `browse(id)` | A Page for an item's or section's browse id. |
| `search(q)` | A Page of results. |
| `resolve(id, intent)` | Where to get an item's audio, for items whose `play.via` is `"resolve"` (below). |
| `status()` | `{ signedIn, text }`, shown next to the action buttons. |
| *(each action id)* | `{ message }`, shown after the button is pressed. |

Throwing an `Error` shows its message to the user.

## The `host` object

| | |
|---|---|
| `host.http({ url, method, headers, query, body, form, json })` | Makes a request. Returns `{ status, ok, headers, body }` and `.json()`. |
| `host.storage.get(k)` / `.set(k, v)` / `.remove(k)` | A private store for tokens and caches; values can be any JSON. |
| `host.settings()` | The user's settings, by `key`. |
| `host.forgetSetting(k)` | Drops a setting, e.g. a password once you have a token. |
| `host.oauth({ url, port })` | Opens `url` in the browser and waits (up to 5 minutes) for the redirect to `http://127.0.0.1:<port>/…` (or `localhost`); returns its query parameters. The url's host must be in `permissions`. |
| `host.oauth({ url, redirect })` | For services whose redirect is a fixed `https://` address of their own: opens `url` in a ryTunes window (with no access to ryTunes itself) and returns the query of the first navigation to `redirect`. |
| `host.open(url)` | Opens `url` (a host in `permissions`) in the browser, e.g. a device-code approval page. |
| `host.sleep(ms)` | Waits up to 10 seconds, e.g. between sign-in polls; not counted against the time limit. |
| `host.md5(s)`, `host.sha256(s, "hex" \| "base64url")`, `host.random(n)`, `host.base64(s, urlSafe)`, `host.unbase64(s)` | Helpers for PKCE and request signing. |
| `host.log(...)`, `console.log(...)` | Written to ryTunes' log file. |

## Signing in

A typical sign-in is an action button that stores a token:

```js
// manifest: "actions": [{ "id": "signIn", "label": "Sign in" }, { "id": "signOut", "label": "Sign out" }]

function signIn() {
  const back = host.oauth({
    url: `https://accounts.example.com/authorize?client_id=${host.settings().clientId}&redirect_uri=http://127.0.0.1:43900/cb`,
    port: 43900,
  });
  const r = host.http({ url: "https://accounts.example.com/token", method: "POST", form: { code: back.code } });
  host.storage.set("token", r.json().access_token);
  return { message: "Signed in" };
}

function signOut() {
  host.storage.remove("token");
  return { message: "Signed out" };
}

function status() {
  return host.storage.get("token") ? { signedIn: true, text: "Signed in" } : { signedIn: false, text: "Not signed in" };
}
```

Never ask users to paste a password if the service has a browser sign-in.
If you must take one, use it once and drop it with `host.forgetSetting`.

## Addresses that expire

Many services give out audio addresses that only work for a while. Give such
items `play: { url: "<your id>", via: "resolve" }`; when the song plays,
ryTunes calls `resolve(id, intent)` and plays what it returns:

| Return | |
|---|---|
| `{ url, ext?, headers? }` | An audio file or stream. `ext` names the format for downloads (`"flac"`, `"mp3"`). `headers` are sent with the request. |
| `{ url, via: "ytdlp" }` | A page yt-dlp can play. |
| `{ segments: [initUrl, mediaUrl…], ext: "flac", headers? }` | FLAC delivered as DASH segments (fragmented MP4): ryTunes fetches them and unwraps a plain `.flac`. |

`intent` is `"stream"` when playing and `"download"` when saving, so you can
ask the service for the right kind of address.

## Downloads

Give an item `download: true` and it gets **Download to library** in its menu;
a Page with `"downloadable": true` gets a **Download** button for all its
songs. ryTunes calls `resolve(id, "download")`, saves the file, tags it from
the item's `meta`, adds cover art from its `image`, and shows progress in the
Downloads menu. Only offer downloads the service allows.

## Limits

- Only `https://` addresses on hosts in `permissions` can be reached.
- About 20 seconds of computing per call; network waiting doesn't count.
- No file system access: use `host.storage` for anything you keep.
- ryTunes ignores `play`, `image` and page addresses that aren't `http(s)://`.
