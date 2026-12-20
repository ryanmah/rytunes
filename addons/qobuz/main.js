// ryTunes addon: Qobuz (protocol 2). Streams with the user's subscription.
// Qobuz only issues API keys to partners, so the app id and secret come
// from the Qobuz web player's bundle (as Strawberry and qobuz-dl do).

const API = "https://www.qobuz.com/api.json/0.2/";
const PLAYER = "https://play.qobuz.com";
const QUALITY = { "Hi-Res up to 192 kHz": 27, "Hi-Res up to 96 kHz": 7, "CD quality (16-bit FLAC)": 6, "MP3 320 kbps": 5 };
const TEST_TRACK = 5966783;

function safeJson(s) { try { return JSON.parse(s); } catch (e) { return {}; } }

// ---- App credentials -------------------------------------------------------

// The web player's app id and its candidate secrets.
function scrapeCredentials() {
  const login = host.http(`${PLAYER}/login`);
  if (!login.ok) throw new Error(`Couldn't reach the Qobuz web player (${login.status}).`);
  const m = login.body.match(/<script src="(\/resources\/\d+\.\d+\.\d+-[a-z]\d{3}\/bundle\.js)"><\/script>/);
  if (!m) throw new Error("The Qobuz web player changed; ryTunes couldn't find its keys. Enter an App ID and secret in Settings if you have them.");
  const bundle = host.http(PLAYER + m[1]).body;
  const app = bundle.match(/production:\{api:\{appId:"(\d{9})",appSecret:"\w{32}"/);
  if (!app) throw new Error("Couldn't find the web player's app id.");
  // Each secret is a seed plus an info and an extras string, per timezone.
  const parts = {};
  const order = [];
  for (const s of bundle.matchAll(/[a-z]\.initialSeed\("([\w=]+)",window\.utimezone\.([a-z]+)\)/g)) {
    parts[s[2]] = [s[1]];
    order.push(s[2]);
  }
  if (order.length > 1) order.unshift(order.splice(1, 1)[0]);
  const names = order.map((t) => t[0].toUpperCase() + t.slice(1)).join("|");
  for (const x of bundle.matchAll(new RegExp(`name:"\\w+/(${names})",info:"([\\w=]+)",extras:"([\\w=]+)"`, "g"))) {
    const tz = x[1].toLowerCase();
    if (parts[tz]) parts[tz].push(x[2], x[3]);
  }
  const secrets = order.map((tz) => { const j = parts[tz].join(""); return host.unbase64(j.slice(0, j.length - 44)); }).filter(Boolean);
  // The key Qobuz's sign-in page needs to hand back a session.
  let privateKey = "";
  for (const re of [/privateKey:\s*"([A-Za-z0-9+\/=_-]{6,128})"/, /private_key:\s*"([A-Za-z0-9+\/=_-]{6,128})"/, /oauthKey:\s*"([A-Za-z0-9+\/=_-]{6,128})"/, /clientSecret:\s*"([A-Za-z0-9+\/=_-]{6,128})"/]) {
    const k = bundle.match(re);
    if (k) { privateKey = k[1]; break; }
  }
  return { appId: app[1], secrets, privateKey };
}

function app() {
  const s = host.settings();
  if ((s.appId || "").trim() && (s.appSecret || "").trim()) return { appId: s.appId.trim(), secret: s.appSecret.trim(), privateKey: "" };
  let c = host.storage.get("app");
  if (!c || !c.appId || c.privateKey === undefined) {
    c = scrapeCredentials();
    host.storage.set("app", c);
  }
  return c;
}

// ---- Requests --------------------------------------------------------------

function call(endpoint, params, opts) {
  opts = opts || {};
  const a = app();
  const headers = { "X-App-Id": a.appId };
  const token = host.storage.get("token");
  if (token) headers["X-User-Auth-Token"] = token;
  const fields = Object.fromEntries(Object.entries(params || {}).map(([k, v]) => [k, String(v)]));
  const r = opts.post ? host.http({ url: API + endpoint, method: "POST", form: fields, headers }) : host.http({ url: API + endpoint, query: fields, headers });
  const j = safeJson(r.body);
  if (r.status === 401 && endpoint !== "user/login") {
    host.storage.remove("token");
    throw new Error("NOT_SIGNED_IN");
  }
  if (!r.ok && !opts.raw) throw new Error(j.message || `Qobuz error ${r.status}`);
  return opts.raw ? { status: r.status, json: j } : j;
}

const ts = () => String(Math.floor(Date.now() / 1000));

function fileUrl(trackId, format, intent, secret) {
  const t = ts();
  const sig = host.md5(`trackgetFileUrlformat_id${format}intent${intent}track_id${trackId}${t}${secret}`);
  return call("track/getFileUrl", { track_id: trackId, format_id: format, intent, request_ts: t, request_sig: sig }, { raw: true });
}

// The secret that Qobuz accepts (found once, after sign-in).
function secret() {
  const a = app();
  if (a.secret) return a.secret;
  const cached = host.storage.get("secret");
  if (cached) return cached;
  for (const s of a.secrets || []) {
    if (fileUrl(TEST_TRACK, 5, "stream", s).status !== 400) {
      host.storage.set("secret", s);
      return s;
    }
  }
  throw new Error("None of the Qobuz web player's keys work any more. Enter an App ID and secret in Settings if you have them.");
}

// ---- Sign-in ---------------------------------------------------------------

// Qobuz stopped accepting email and password from other apps in 2026, so
// sign-in goes through its own page in the browser, which redirects back to
// ryTunes with a one-time code (the flow qobuz-dl and others now use).
const PORT = 43051;

function finishSignIn(token) {
  host.storage.set("token", token);
  const r = call("user/login", { extra: "partner" }, { raw: true, post: true });
  if (r.status >= 300 || !r.json.user) {
    host.storage.remove("token");
    throw new Error(r.status === 401 ? "Qobuz didn't accept that session. Try signing in again." : r.json.message || `Qobuz sign-in failed (${r.status}).`);
  }
  if (r.json.user_auth_token) host.storage.set("token", r.json.user_auth_token);
  const u = r.json.user;
  const params = (u.credential && u.credential.parameters) || null;
  host.storage.set("user", { name: u.display_name || u.login || "", plan: params ? params.short_label || "" : "" });
  if (!params) return { message: "Signed in, but this Qobuz account has no streaming subscription: only 30-second previews will play." };
  secret();
  return { message: `Signed in to Qobuz${u.display_name ? ` as ${u.display_name}` : ""}` };
}

// Trades the code from the redirect for a session token. Qobuz has taken it
// as "code" or "code_autorisation", by GET or POST, so try each.
function exchange(code, a) {
  let last = "";
  for (const post of [false, true]) {
    for (const name of ["code", "code_autorisation"]) {
      const q = { [name]: code, app_id: a.appId };
      if (a.privateKey) q.private_key = a.privateKey;
      const r = call("oauth/callback", q, { raw: true, post });
      if (r.status < 300 && r.json.token) return r.json.token;
      if (r.status < 300 && r.json.user_auth_token) return r.json.user_auth_token;
      last = r.json.message || `Qobuz error ${r.status}`;
    }
  }
  throw new Error(`Qobuz didn't finish the sign-in (${last}). Try again, or paste a session token in Settings.`);
}

function signIn() {
  const s = host.settings();
  ["token", "secret", "app", "user", "bought"].forEach((k) => host.storage.remove(k));
  // Advanced: a token copied from the web player.
  const pasted = (s.token || "").trim();
  if (pasted) {
    // Used once either way, so a stale token can't block the browser sign-in.
    host.forgetSetting("token");
    return finishSignIn(pasted);
  }
  const a = app();
  const back = host.oauth({ url: `https://www.qobuz.com/signin/oauth?ext_app_id=${a.appId}&redirect_url=${encodeURIComponent(`http://localhost:${PORT}`)}`, port: PORT });
  if (back.error) throw new Error("Qobuz sign-in was cancelled.");
  const token = back.user_auth_token || back.token;
  const code = back.code_autorisation || back.code;
  if (token) return finishSignIn(token);
  if (!code) throw new Error("Qobuz's sign-in page didn't send ryTunes a code. Try again, or paste a session token in Settings.");
  return finishSignIn(exchange(code, a));
}

function signOut() {
  ["token", "user", "secret", "bought"].forEach((k) => host.storage.remove(k));
  return { message: "Signed out of Qobuz" };
}

function status() {
  const u = host.storage.get("user");
  return u && host.storage.get("token") ? { signedIn: true, text: `Signed in as ${u.name}${u.plan ? ` (${u.plan})` : ""}` } : { signedIn: false, text: "Not signed in" };
}

// ---- Items -----------------------------------------------------------------

const cover = (album) => (album && album.image ? album.image.large || album.image.small || "" : "");
const full = (t) => (t.version ? `${t.title} (${t.version})` : t.title);
const year = (a) => (a && (a.release_date_original || a.released_at) ? parseInt(String(a.release_date_original || new Date(a.released_at * 1000).toISOString()).slice(0, 4), 10) : null);
const hires = (a) => (a && a.maximum_bit_depth > 16 ? `${a.maximum_bit_depth}-bit/${a.maximum_sampling_rate} kHz` : "");

// Whether streamed (not bought) songs may be downloaded.
const streamDownloads = () => (host.settings().downloads || "Anything I can stream") === "Anything I can stream";

function trackItem(t, album, bought) {
  album = t.album || album || {};
  // In bought-albums-only mode, a song from an album the account bought
  // (found by search, in a playlist…) downloads as bought.
  if (!bought && !streamDownloads() && album.id) bought = boughtAlbums().includes(String(album.id));
  const canDownload = t.streamable !== false && (bought || streamDownloads());
  const artist = (t.performer && t.performer.name) || (album.artist && album.artist.name) || "";
  return {
    id: String(t.id),
    title: full(t),
    subtitle: [artist, album.title, hires(album)].filter(Boolean).join(" · "),
    image: cover(album),
    duration: t.duration || 0,
    // "b:" marks a bought song: its download uses Qobuz's download intent.
    play: t.streamable === false ? null : { via: "resolve", url: (bought ? "b:" : "") + t.id },
    download: canDownload,
    albumBrowse: album.id ? `${bought ? "bought" : "album"}:${album.id}` : null,
    artistBrowse: (t.performer && t.performer.id) || (album.artist && album.artist.id) ? `artist:${(t.performer && t.performer.id) || album.artist.id}` : null,
    link: `https://open.qobuz.com/track/${t.id}`,
    meta: {
      artist,
      album: album.title || "",
      albumArtist: (album.artist && album.artist.name) || artist,
      durationMs: (t.duration || 0) * 1000,
      trackNo: t.track_number || null,
      discNo: t.media_number || null,
      year: year(album),
      isrc: t.isrc || "",
    },
  };
}

const albumCard = (a, bought) => ({
  id: String(a.id),
  title: a.version ? `${a.title} (${a.version})` : a.title,
  subtitle: [a.artist && a.artist.name, year(a), hires(a)].filter(Boolean).join(" · "),
  image: cover(a),
  browse: `${bought ? "bought" : "album"}:${a.id}`,
  // The artist's name in the subtitle opens their page.
  artistBrowse: a.artist && a.artist.id ? `artist:${a.artist.id}` : null,
  meta: a.artist ? { artist: a.artist.name, album: a.title, albumArtist: a.artist.name } : null,
});
const playlistCard = (p) => ({ id: String(p.id), title: p.name, subtitle: [p.owner && p.owner.name, p.tracks_count ? `${p.tracks_count} songs` : ""].filter(Boolean).join(" · "), image: (p.images300 && p.images300[0]) || (p.images && p.images[0]) || p.image_rectangle_mini && p.image_rectangle_mini[0] || "", browse: `playlist:${p.id}` });
const artistCard = (a) => ({ id: String(a.id), title: a.name, subtitle: a.albums_count ? `${a.albums_count} albums` : "Artist", image: (a.image && (a.image.large || a.image.medium)) || "", browse: `artist:${a.id}`, artistBrowse: `artist:${a.id}` });

function parse(id) {
  const [base, off] = id.split("@");
  const i = base.indexOf(":");
  return { kind: i < 0 ? base : base.slice(0, i), key: i < 0 ? "" : base.slice(i + 1), offset: parseInt(off || "0", 10) };
}
const moreOf = (list, kind, key, offset, limit) => (list && list.total > offset + limit ? `${kind}${key ? ":" + key : ""}@${offset + limit}` : null);

function signInPage() {
  return { title: "Qobuz", subtitle: "Not signed in", sections: [{ title: "", layout: "rows", items: [{ id: "signin", title: "Sign in to Qobuz in Settings → Addons", subtitle: "Full-length streams need a paid Qobuz subscription." }] }] };
}

function guard(fn) {
  if (!host.storage.get("token")) return signInPage();
  try { return fn(); } catch (e) { if (String(e.message) === "NOT_SIGNED_IN") return signInPage(); throw e; }
}

// ---- Pages -----------------------------------------------------------------

// Qobuz's Discover lists (album/getFeatured types), in the web player's order.
const DISCOVER = [
  ["new-releases-full", "New releases"],
  ["playlists", "Qobuz playlists"],
  ["album-of-the-week", "Album of the week"],
  ["qobuzissims", "Qobuzissime"],
  ["press-awards", "Awards"],
  ["ideal-discography", "Ideal discography"],
  ["most-streamed", "Most streamed"],
];
const discoverTitle = (type) => (DISCOVER.find((d) => d[0] === type) || [type, "Discover"])[1];

// One Discover list: albums, or Qobuz's own playlists.
function featured(type, limit, offset) {
  if (type === "playlists") {
    const r = call("playlist/getFeatured", { type: "editor-picks", limit, offset });
    return { list: r.playlists, items: ((r.playlists && r.playlists.items) || []).map(playlistCard) };
  }
  const r = call("album/getFeatured", { type, limit, offset });
  return { list: r.albums, items: ((r.albums && r.albums.items) || []).map((a) => albumCard(a)) };
}

// The home page is Qobuz's Discover; the account's own music is one click away.
function home() {
  return guard(() => {
    const sections = [{ title: "", layout: "rows", items: [{ id: "library", title: "Your library", subtitle: "Favourite songs and albums, your playlists and purchases", browse: "library" }] }];
    for (const [type, title] of DISCOVER) {
      try {
        const f = featured(type, 6, 0);
        if (f.items.length) sections.push({ title, layout: "cards", items: f.items, more: moreOf(f.list, "featured", type, 0, 6), moreLabel: "See all" });
      } catch (e) {
        host.log(`Qobuz Discover: ${type} failed: ${e.message}`);
      }
    }
    // If Qobuz's Discover lists can't be had, the library is the next best home.
    if (sections.length === 1) return libraryPage();
    return { title: "Qobuz", subtitle: status().text, sections };
  });
}

function libraryPage() {
  const pl = call("playlist/getUserPlaylists", { limit: 50 });
  const fa = call("favorite/getUserFavorites", { type: "albums", limit: 50 });
  let bought = { albums: { items: [] } };
  try { bought = call("purchase/getUserPurchases", { limit: 50 }); } catch (e) {}
  const sections = [{ title: "", layout: "rows", items: [{ id: "favtracks", title: "Favourite songs", subtitle: "Your favourite songs on Qobuz", browse: "favtracks" }] }];
  if (pl.playlists && pl.playlists.items.length) sections.push({ title: "Your playlists", layout: "cards", items: pl.playlists.items.map(playlistCard) });
  if (fa.albums && fa.albums.items.length) sections.push({ title: "Favourite albums", layout: "cards", items: fa.albums.items.map((a) => albumCard(a)), more: moreOf(fa.albums, "favalbums", "", 0, 50), moreLabel: "See all" });
  if (bought.albums && bought.albums.items.length) sections.push({ title: "Purchases", layout: "cards", items: bought.albums.items.map((a) => albumCard(a, true)) });
  return { title: "Your library", subtitle: status().text, sections };
}

// Ids of the albums the account bought (checked every 10 minutes), so an
// album found by search downloads as bought when it is.
function boughtAlbums() {
  const c = host.storage.get("bought");
  if (c && Date.now() - c.at < 600000) return c.ids;
  let ids = [];
  try {
    const r = call("purchase/getUserPurchases", { limit: 500 });
    ids = ((r.albums && r.albums.items) || []).map((a) => String(a.id));
  } catch (e) {
    if (String(e.message) === "NOT_SIGNED_IN") throw e;
    host.log(`Qobuz: couldn't list purchases: ${e.message}`);
  }
  host.storage.set("bought", { at: Date.now(), ids });
  return ids;
}

function albumPage(key, bought) {
  if (!bought && !streamDownloads()) bought = boughtAlbums().includes(String(key));
  const a = call("album/get", { album_id: key, limit: 500 });
  return {
    title: a.version ? `${a.title} (${a.version})` : a.title,
    subtitle: [a.artist && a.artist.name, year(a), hires(a), `${a.tracks_count} songs`].filter(Boolean).join(" · "),
    subtitleLinks: a.artist && a.artist.id ? [{ text: a.artist.name, browse: `artist:${a.artist.id}` }] : [],
    description: (a.description || "").replace(/<[^>]+>/g, "").slice(0, 600),
    image: cover(a),
    downloadable: bought || streamDownloads(),
    sections: [
      { title: "", layout: "rows", items: (a.tracks ? a.tracks.items : []).map((t) => trackItem(t, a, bought)) },
      ...(a.artist ? [{ title: "", layout: "rows", items: [{ id: "artist", title: `More by ${a.artist.name}`, browse: `artist:${a.artist.id}` }] }] : []),
    ],
  };
}

function browse(id) {
  return guard(() => {
    const { kind, key, offset } = parse(id);
    if (kind === "album") return albumPage(key, false);
    if (kind === "bought") return albumPage(key, true);
    if (kind === "library") return libraryPage();
    if (kind === "featured") {
      const f = featured(key, 50, offset);
      return { title: discoverTitle(key), sections: [{ title: "", layout: "cards", items: f.items, more: moreOf(f.list, "featured", key, offset, 50), moreLabel: "Load more" }] };
    }
    if (kind === "favtracks") {
      const r = call("favorite/getUserFavorites", { type: "tracks", limit: 100, offset });
      return { title: "Favourite songs", downloadable: streamDownloads(), sections: [{ title: "", layout: "rows", items: r.tracks.items.map((t) => trackItem(t)), more: moreOf(r.tracks, "favtracks", "", offset, 100), moreLabel: "Load more" }] };
    }
    if (kind === "favalbums") {
      const r = call("favorite/getUserFavorites", { type: "albums", limit: 100, offset });
      return { title: "Favourite albums", sections: [{ title: "", layout: "cards", items: r.albums.items.map((a) => albumCard(a)), more: moreOf(r.albums, "favalbums", "", offset, 100), moreLabel: "Load more" }] };
    }
    if (kind === "playlist") {
      const p = call("playlist/get", { playlist_id: key, extra: "tracks", limit: 500, offset });
      const sec = { title: offset ? "" : "Songs", layout: "rows", items: p.tracks.items.map((t) => trackItem(t)), more: moreOf(p.tracks, "playlist", key, offset, 500), moreLabel: "Load more" };
      return { title: p.name, downloadable: streamDownloads(), subtitle: [p.owner && p.owner.name, `${p.tracks_count} songs`].filter(Boolean).join(" · "), description: p.description || "", image: (p.images300 && p.images300[0]) || "", sections: [sec] };
    }
    if (kind === "artist") {
      const a = call("artist/get", { artist_id: key, extra: "albums", limit: 100, offset });
      return { title: a.name, image: (a.image && a.image.large) || "", sections: [{ title: "Albums", layout: "cards", items: (a.albums ? a.albums.items : []).map((x) => albumCard(x)), more: moreOf(a.albums, "artist", key, offset, 100), moreLabel: "Load more" }] };
    }
    throw new Error("Unknown Qobuz page");
  });
}

function search(q) {
  return guard(() => {
    const r = call("catalog/search", { query: q, limit: 12 });
    const sections = [];
    if (r.tracks && r.tracks.items.length) sections.push({ title: "Songs", layout: "rows", items: r.tracks.items.map((t) => trackItem(t)) });
    if (r.albums && r.albums.items.length) sections.push({ title: "Albums", layout: "cards", items: r.albums.items.map((a) => albumCard(a)) });
    if (r.artists && r.artists.items.length) sections.push({ title: "Artists", layout: "cards", items: r.artists.items.map(artistCard) });
    if (r.playlists && r.playlists.items.length) sections.push({ title: "Playlists", layout: "cards", items: r.playlists.items.map(playlistCard) });
    return { title: `“${q}” on Qobuz`, sections };
  });
}

// ---- Audio -----------------------------------------------------------------

function resolve(id, intent) {
  if (!host.storage.get("token")) throw new Error("Sign in to Qobuz in Settings → Addons first.");
  const bought = id.startsWith("b:");
  id = id.replace(/^b:/, "");
  if (intent === "download" && !bought && !streamDownloads()) throw new Error("Downloading streamed songs is off in Settings → Addons → Qobuz.");
  const format = QUALITY[host.settings().quality] || 27;
  // Streamed songs download through the same request a stream uses.
  const r = fileUrl(id, format, intent === "download" && bought ? "download" : "stream", secret());
  if (r.status === 400) { host.storage.remove("secret"); throw new Error("Qobuz refused the request signature; try again (ryTunes will look for a new key)."); }
  if (r.status === 401) throw new Error("Your Qobuz session ended; sign in again in Settings → Addons.");
  if (r.status >= 300 || !r.json.url) throw new Error(r.json.message || "Qobuz didn't give an address for this song.");
  if (r.json.sample) throw new Error("Qobuz only allows a 30-second preview of this song on your account.");
  return { url: r.json.url, ext: /mpeg|mp3/.test(r.json.mime_type || "") ? "mp3" : "flac" };
}
