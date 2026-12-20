// ryTunes addon: Tidal (protocol 2). Streams with the user's subscription.
// Tidal doesn't give playback keys to third parties, so (like tidalapi and
// tidal-dl) this uses the client ids of Tidal's own apps. Only the Android
// app's (PKCE) client is allowed hi-res; the TV app's device-code sign-in
// tops out at CD quality.

const API = "https://api.tidal.com/v1/";
const TOKEN_URL = "https://auth.tidal.com/v1/oauth2/token";
const DEVICE_URL = "https://auth.tidal.com/v1/oauth2/device_authorization";
const LOGIN_URL = "https://login.tidal.com/authorize";
const REDIRECT = "https://tidal.com/android/login/auth";
const CLIENTS = {
  device: { id: "fX2JxdmntZWK0ixT", secret: "1Nn9AfDAjxrgJFJbKNWLeAyKGVGmINuXPPLHVXAvxAg=" },
  pkce: { id: "6BDSRdpK9hqEBTgU", secret: "xeuPmY7nbpZ9IIbLAcQ93shka1VNheUAqN6IcszjTG8=" },
};
const QUALITY = { "Hi-Res up to 24-bit/192 kHz": "HI_RES_LOSSLESS", "CD quality (16-bit FLAC)": "LOSSLESS", "AAC 320 kbps": "HIGH" };

function safeJson(s) { try { return JSON.parse(s); } catch (e) { return {}; } }
const qs = (o) => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined && v !== null).map(([k, v]) => [k, String(v)]));

// ---- Session ---------------------------------------------------------------

function session() { return host.storage.get("session"); }

function saveTokens(t, kind) {
  const old = session() || {};
  host.storage.set("session", {
    kind,
    access: t.access_token,
    // Tidal may rotate the refresh token; keep the old one when it doesn't.
    refresh: t.refresh_token || old.refresh,
    expires: Date.now() + (t.expires_in || 3600) * 1000,
    userId: old.userId,
    country: old.country,
  });
}

function refresh() {
  const s = session();
  if (!s || !s.refresh) throw new Error("NOT_SIGNED_IN");
  const c = CLIENTS[s.kind] || CLIENTS.device;
  const r = host.http({ url: TOKEN_URL, method: "POST", form: { grant_type: "refresh_token", refresh_token: s.refresh, client_id: c.id, client_secret: c.secret } });
  if (!r.ok) {
    host.storage.remove("session");
    throw new Error("NOT_SIGNED_IN");
  }
  saveTokens(safeJson(r.body), s.kind);
}

function call(path, params, retried) {
  let s = session();
  if (!s) throw new Error("NOT_SIGNED_IN");
  if (Date.now() > s.expires - 60000) { refresh(); s = session(); }
  const r = host.http({ url: API + path, query: qs({ countryCode: s.country || "US", ...(params || {}) }), headers: { Authorization: `Bearer ${s.access}` } });
  if (r.status === 401 && !retried) { refresh(); return call(path, params, true); }
  const j = safeJson(r.body);
  if (r.status === 401) { host.storage.remove("session"); throw new Error("NOT_SIGNED_IN"); }
  if (!r.ok) {
    const e = new Error(j.userMessage || j.error_description || `Tidal error ${r.status}`);
    e.status = r.status;
    e.subStatus = j.subStatus;
    throw e;
  }
  return j;
}

// Who signed in, from Tidal's own record of the session.
function finishSignIn(kind) {
  const info = call("sessions");
  const s = session();
  s.userId = info.userId;
  s.country = info.countryCode;
  host.storage.set("session", s);
  let name = "";
  let plan = "";
  try { const u = call(`users/${info.userId}`); name = u.username || [u.firstName, u.lastName].filter(Boolean).join(" ") || u.email || ""; } catch (e) {}
  try { const sub = call(`users/${info.userId}/subscription`); plan = sub.highestSoundQuality || (sub.subscription && sub.subscription.type) || ""; } catch (e) {}
  host.storage.set("user", { name: name || "your Tidal account", plan, kind });
  const capped = kind === "device" ? " Signed in with a code, so songs play in CD quality at most." : "";
  return { message: `Signed in to Tidal as ${name || "your account"}.${capped}` };
}

function signIn() {
  host.storage.remove("session");
  const verifier = host.random(64);
  const key = host.random(16);
  const url = LOGIN_URL + "?" + Object.entries({
    response_type: "code",
    redirect_uri: REDIRECT,
    client_id: CLIENTS.pkce.id,
    lang: "EN",
    appMode: "android",
    client_unique_key: key,
    code_challenge: host.sha256(verifier, "base64url"),
    code_challenge_method: "S256",
    restrict_signup: "true",
  }).map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join("&");
  const q = host.oauth({ url, redirect: REDIRECT });
  if (!q.code) throw new Error(q.error_description || "Tidal sign-in didn't finish.");
  const r = host.http({ url: TOKEN_URL, method: "POST", form: { code: q.code, client_id: CLIENTS.pkce.id, grant_type: "authorization_code", redirect_uri: REDIRECT, scope: "r_usr+w_usr+w_sub", code_verifier: verifier, client_unique_key: key } });
  const t = safeJson(r.body);
  if (!r.ok || !t.access_token) throw new Error(t.error_description || `Tidal sign-in failed (${r.status}).`);
  saveTokens(t, "pkce");
  return finishSignIn("pkce");
}

// The TV-style sign-in: approve ryTunes at link.tidal.com.
function signInCode() {
  host.storage.remove("session");
  const r = host.http({ url: DEVICE_URL, method: "POST", form: { client_id: CLIENTS.device.id, scope: "r_usr w_usr w_sub" } });
  const d = safeJson(r.body);
  if (!r.ok || !d.deviceCode) throw new Error(d.error_description || `Tidal didn't start the sign-in (${r.status}).`);
  host.open(`https://${String(d.verificationUriComplete).replace(/^https?:\/\//, "")}`);
  host.log(`Tidal sign-in code ${d.userCode}`);
  const until = Date.now() + Math.min(d.expiresIn || 300, 300) * 1000;
  while (Date.now() < until) {
    const t = host.http({ url: TOKEN_URL, method: "POST", form: { client_id: CLIENTS.device.id, client_secret: CLIENTS.device.secret, device_code: d.deviceCode, grant_type: "urn:ietf:params:oauth:grant-type:device_code", scope: "r_usr w_usr w_sub" } });
    const j = safeJson(t.body);
    if (t.ok && j.access_token) {
      saveTokens(j, "device");
      return finishSignIn("device");
    }
    if (j.error === "expired_token") break;
    host.sleep((d.interval || 2) * 1000);
  }
  throw new Error(`The sign-in code ${d.userCode} expired before it was approved. Try again.`);
}

function signOut() {
  host.storage.remove("session");
  host.storage.remove("user");
  return { message: "Signed out of Tidal" };
}

function status() {
  const u = host.storage.get("user");
  if (!u || !session()) return { signedIn: false, text: "Not signed in" };
  const plan = { HI_RES_LOSSLESS: "Hi-Res plan", HI_RES: "Hi-Res plan", LOSSLESS: "CD-quality plan" }[u.plan] || u.plan;
  return { signedIn: true, text: `Signed in as ${u.name}${plan ? ` (${plan})` : ""}${u.kind === "device" ? ". Signed in with a code, so songs play in CD quality at most." : ""}` };
}

// ---- Items -----------------------------------------------------------------

const img = (uuid, size) => (uuid ? `https://resources.tidal.com/images/${String(uuid).replace(/-/g, "/")}/${size}x${size}.jpg` : "");
const full = (t) => (t.version ? `${t.title} (${t.version})` : t.title);
const year = (a) => (a && a.releaseDate ? parseInt(String(a.releaseDate).slice(0, 4), 10) || null : null);
const tags = (x) => (x && x.mediaMetadata && x.mediaMetadata.tags) || [];
const badge = (x) => (tags(x).includes("HIRES_LOSSLESS") ? "Hi-Res" : x && x.audioQuality === "LOSSLESS" ? "CD" : "");
const streamDownloads = () => (host.settings().downloads || "Anything I can stream") === "Anything I can stream";

function trackItem(t, album) {
  album = t.album || album || {};
  const artist = (t.artists && t.artists.length ? t.artists.map((a) => a.name).join(", ") : t.artist && t.artist.name) || "";
  const playable = t.streamReady !== false && t.allowStreaming !== false;
  return {
    id: String(t.id),
    title: full(t),
    subtitle: [artist, album.title, badge(t)].filter(Boolean).join(" · "),
    image: img(album.cover, 640),
    duration: t.duration || 0,
    play: playable ? { via: "resolve", url: String(t.id) } : null,
    download: playable && streamDownloads(),
    albumBrowse: album.id ? `album:${album.id}` : null,
    artistBrowse: (t.artist && t.artist.id) || (t.artists && t.artists[0] && t.artists[0].id) ? `artist:${(t.artist && t.artist.id) || t.artists[0].id}` : null,
    link: `https://tidal.com/browse/track/${t.id}`,
    subtitleLinks: artistLinks(t.artists && t.artists.length ? t.artists : t.artist ? [t.artist] : []),
    meta: {
      artist,
      album: album.title || "",
      albumArtist: (album.artist && album.artist.name) || (t.artist && t.artist.name) || artist,
      durationMs: (t.duration || 0) * 1000,
      trackNo: t.trackNumber || null,
      discNo: t.volumeNumber || null,
      year: year(album) || year(t),
      isrc: t.isrc || "",
    },
  };
}

// Each artist's name opens their page.
const artistLinks = (artists) => (artists || []).filter((a) => a && a.id).map((a) => ({ text: a.name, browse: `artist:${a.id}` }));
const albumCard = (a) => ({
  id: String(a.id),
  title: a.version ? `${a.title} (${a.version})` : a.title,
  subtitle: [a.artist && a.artist.name, year(a), badge(a)].filter(Boolean).join(" · "),
  image: img(a.cover, 640),
  browse: `album:${a.id}`,
  artistBrowse: a.artist && a.artist.id ? `artist:${a.artist.id}` : null,
  subtitleLinks: artistLinks(a.artist ? [a.artist] : a.artists),
  meta: a.artist ? { artist: a.artist.name, album: a.title, albumArtist: a.artist.name } : null,
});
const playlistCard = (p) => ({ id: String(p.uuid), title: p.title, subtitle: [p.creator && p.creator.name, p.numberOfTracks ? `${p.numberOfTracks} songs` : ""].filter(Boolean).join(" · "), image: p.squareImage ? img(p.squareImage, 480) : p.image ? `https://resources.tidal.com/images/${p.image.replace(/-/g, "/")}/480x320.jpg` : "", browse: `playlist:${p.uuid}` });
const artistCard = (a) => ({ id: String(a.id), title: a.name, subtitle: "Artist", image: img(a.picture, 320), browse: `artist:${a.id}`, artistBrowse: `artist:${a.id}` });

function parse(id) {
  const [base, off] = id.split("@");
  const i = base.indexOf(":");
  return { kind: i < 0 ? base : base.slice(0, i), key: i < 0 ? "" : base.slice(i + 1), offset: parseInt(off || "0", 10) };
}
const moreOf = (r, kind, key, offset, limit) => (r && (r.totalNumberOfItems || 0) > offset + limit ? `${kind}${key ? ":" + key : ""}@${offset + limit}` : null);
const items = (r) => ((r && r.items) || []).map((x) => (x && x.item ? x.item : x));

function signInPage() {
  return { title: "Tidal", subtitle: "Not signed in", sections: [{ title: "", layout: "rows", items: [{ id: "signin", title: "Sign in to Tidal in Settings → Addons", subtitle: "Full-length streams need a paid Tidal plan." }] }] };
}

function guard(fn) {
  if (!session()) return signInPage();
  try { return fn(); } catch (e) { if (String(e.message) === "NOT_SIGNED_IN") return signInPage(); throw e; }
}

// ---- Pages -----------------------------------------------------------------

function home() {
  return guard(() => {
    const uid = session().userId;
    const sections = [{ title: "", layout: "rows", items: [{ id: "favtracks", title: "Favourite songs", subtitle: "Your favourite songs on Tidal", browse: "favtracks" }] }];
    const pl = call(`users/${uid}/playlists`, { limit: 50 });
    if (items(pl).length) sections.push({ title: "Your playlists", layout: "cards", items: items(pl).map(playlistCard) });
    const fa = call(`users/${uid}/favorites/albums`, { limit: 50, order: "DATE", orderDirection: "DESC" });
    if (items(fa).length) sections.push({ title: "Favourite albums", layout: "cards", items: items(fa).map(albumCard), more: moreOf(fa, "favalbums", "", 0, 50), moreLabel: "See all" });
    try {
      const fr = call(`users/${uid}/favorites/artists`, { limit: 50 });
      if (items(fr).length) sections.push({ title: "Favourite artists", layout: "cards", items: items(fr).map(artistCard) });
    } catch (e) {}
    return { title: "Tidal", subtitle: status().text, sections };
  });
}

function albumPage(key) {
  const a = call(`albums/${key}`);
  const t = call(`albums/${key}/tracks`, { limit: 500 });
  return {
    title: a.version ? `${a.title} (${a.version})` : a.title,
    subtitle: [a.artist && a.artist.name, year(a), badge(a), a.numberOfTracks ? `${a.numberOfTracks} songs` : ""].filter(Boolean).join(" · "),
    subtitleLinks: artistLinks(a.artist ? [a.artist] : a.artists),
    image: img(a.cover, 1280),
    downloadable: streamDownloads(),
    sections: [
      { title: "", layout: "rows", items: items(t).map((x) => trackItem(x, a)) },
      ...(a.artist ? [{ title: "", layout: "rows", items: [{ id: "artist", title: `More by ${a.artist.name}`, browse: `artist:${a.artist.id}` }] }] : []),
    ],
  };
}

function browse(id) {
  return guard(() => {
    const { kind, key, offset } = parse(id);
    const uid = session().userId;
    if (kind === "album") return albumPage(key);
    if (kind === "favtracks") {
      const r = call(`users/${uid}/favorites/tracks`, { limit: 100, offset, order: "DATE", orderDirection: "DESC" });
      return { title: "Favourite songs", downloadable: streamDownloads(), sections: [{ title: "", layout: "rows", items: items(r).map((t) => trackItem(t)), more: moreOf(r, "favtracks", "", offset, 100), moreLabel: "Load more" }] };
    }
    if (kind === "favalbums") {
      const r = call(`users/${uid}/favorites/albums`, { limit: 100, offset, order: "DATE", orderDirection: "DESC" });
      return { title: "Favourite albums", sections: [{ title: "", layout: "cards", items: items(r).map(albumCard), more: moreOf(r, "favalbums", "", offset, 100), moreLabel: "Load more" }] };
    }
    if (kind === "playlist") {
      const p = offset ? null : call(`playlists/${key}`);
      const r = call(`playlists/${key}/tracks`, { limit: 100, offset });
      const sec = { title: offset ? "" : "Songs", layout: "rows", items: items(r).map((t) => trackItem(t)), more: moreOf(r, "playlist", key, offset, 100), moreLabel: "Load more" };
      if (!p) return { title: "More songs", downloadable: streamDownloads(), sections: [sec] };
      return { title: p.title, downloadable: streamDownloads(), subtitle: [p.creator && p.creator.name, `${p.numberOfTracks} songs`].filter(Boolean).join(" · "), description: p.description || "", image: playlistCard(p).image, sections: [sec] };
    }
    if (kind === "artist") {
      const a = offset ? { name: "More albums" } : call(`artists/${key}`);
      const r = call(`artists/${key}/albums`, { limit: 50, offset });
      const sections = [];
      if (!offset) {
        try {
          const top = call(`artists/${key}/toptracks`, { limit: 10 });
          if (items(top).length) sections.push({ title: "Popular", layout: "rows", items: items(top).map((t) => trackItem(t)) });
        } catch (e) {}
      }
      sections.push({ title: "Albums", layout: "cards", items: items(r).map(albumCard), more: moreOf(r, "artist", key, offset, 50), moreLabel: "Load more" });
      return { title: a.name, image: img(a.picture, 750), sections };
    }
    throw new Error("Unknown Tidal page");
  });
}

function search(q) {
  return guard(() => {
    const r = call("search", { query: q, limit: 12, types: "ARTISTS,ALBUMS,TRACKS,PLAYLISTS" });
    const sections = [];
    if (items(r.tracks).length) sections.push({ title: "Songs", layout: "rows", items: items(r.tracks).map((t) => trackItem(t)) });
    if (items(r.albums).length) sections.push({ title: "Albums", layout: "cards", items: items(r.albums).map(albumCard) });
    if (items(r.artists).length) sections.push({ title: "Artists", layout: "cards", items: items(r.artists).map(artistCard) });
    if (items(r.playlists).length) sections.push({ title: "Playlists", layout: "cards", items: items(r.playlists).map(playlistCard) });
    return { title: `“${q}” on Tidal`, sections };
  });
}

// ---- Audio -----------------------------------------------------------------

const unxml = (s) => s.replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&apos;/g, "'");
const attr = (tag, name) => { const m = tag.match(new RegExp(`\\s${name}="([^"]*)"`)); return m ? unxml(m[1]) : null; };

// Tidal's DASH manifest: one SegmentTemplate with a SegmentTimeline.
function dashSegments(mpd) {
  if (/<ContentProtection/i.test(mpd)) throw new Error("Tidal sent this song encrypted, which ryTunes can't play.");
  const rep = mpd.match(/<Representation\b[^>]*>/);
  const codecs = (rep && attr(rep[0], "codecs")) || "";
  const tmpl = mpd.match(/<SegmentTemplate\b[^>]*>/);
  if (!tmpl) throw new Error("Tidal's stream manifest has no segments.");
  const init = attr(tmpl[0], "initialization");
  const media = attr(tmpl[0], "media");
  const start = parseInt(attr(tmpl[0], "startNumber") || "1", 10);
  let count = 0;
  for (const s of mpd.matchAll(/<S\b[^>]*\/?>/g)) count += parseInt(attr(s[0], "r") || "0", 10) + 1;
  if (!init || !media || !count) throw new Error("Tidal's stream manifest couldn't be read.");
  const urls = [init];
  for (let n = start; n < start + count; n++) urls.push(media.replace("$Number$", String(n)));
  return { codecs, urls };
}

function quality() {
  const q = QUALITY[host.settings().quality] || "HI_RES_LOSSLESS";
  const s = session();
  // The code sign-in's client isn't allowed hi-res.
  return q === "HI_RES_LOSSLESS" && s && s.kind !== "pkce" ? "LOSSLESS" : q;
}

function resolve(id, intent) {
  if (!session()) throw new Error("Sign in to Tidal in Settings → Addons first.");
  if (intent === "download" && !streamDownloads()) throw new Error("Downloads are off in Settings → Addons → Tidal.");
  let info;
  try {
    info = call(`tracks/${id}/playbackinfopostpaywall`, { audioquality: quality(), playbackmode: "STREAM", assetpresentation: "FULL" });
  } catch (e) {
    if (String(e.message) === "NOT_SIGNED_IN") throw new Error("Your Tidal session ended; sign in again in Settings → Addons.");
    if (e.status === 401 || e.status === 403) throw new Error(`Tidal won't play this song on your account: ${e.message}`);
    throw e;
  }
  if (info.assetPresentation === "PREVIEW") throw new Error("Tidal only allows a preview of this song on your account.");
  const manifest = host.unbase64(info.manifest || "");
  const mime = info.manifestMimeType || "";
  if (mime.includes("vnd.tidal.bts")) {
    const m = safeJson(manifest);
    if (m.encryptionType && m.encryptionType !== "NONE") throw new Error("Tidal sent this song encrypted, which ryTunes can't play.");
    if (!m.urls || !m.urls[0]) throw new Error("Tidal didn't give an address for this song.");
    const c = String(m.codecs || "").toLowerCase();
    return { url: m.urls[0], ext: c.startsWith("flac") ? "flac" : c.startsWith("mp3") ? "mp3" : "m4a" };
  }
  if (mime.includes("dash+xml")) {
    const d = dashSegments(manifest);
    if (!/flac/i.test(d.codecs)) throw new Error("This song came in a format ryTunes can't join yet; choose CD quality or Hi-Res in Settings → Addons → Tidal.");
    return { segments: d.urls, ext: "flac" };
  }
  throw new Error(`Tidal sent a stream type ryTunes doesn't know (${mime || "none"}).`);
}
