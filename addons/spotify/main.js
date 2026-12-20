// ryTunes addon: Spotify (protocol 2). Browses your Spotify library through
// the Web API; songs play and download through YouTube Music ("match").

const PORT = 43827;
const REDIRECT = `http://127.0.0.1:${PORT}/callback`;
const SCOPES = "user-library-read playlist-read-private playlist-read-collaborative user-read-private";
const API = "https://api.spotify.com/v1";

function clientId() {
  const id = (host.settings().clientId || "").trim();
  if (!id) throw new Error("Add your Spotify app's Client ID in Settings → Addons → Spotify first.");
  return id;
}

// ---- Sign-in (Authorization Code with PKCE) ----

function signIn() {
  const id = clientId();
  const verifier = host.random(64);
  const state = host.random(16);
  const url = "https://accounts.spotify.com/authorize?" + [
    ["response_type", "code"], ["client_id", id], ["scope", SCOPES], ["redirect_uri", REDIRECT],
    ["code_challenge_method", "S256"], ["code_challenge", host.sha256(verifier, "base64url")], ["state", state],
  ].map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join("&");
  const back = host.oauth({ url, port: PORT });
  if (back.error) throw new Error(back.error === "access_denied" ? "Sign-in was cancelled." : `Spotify said: ${back.error}`);
  if (back.state !== state || !back.code) throw new Error("The sign-in reply didn't match; try again.");
  saveTokens(tokenRequest({ grant_type: "authorization_code", code: back.code, redirect_uri: REDIRECT, client_id: id, code_verifier: verifier }));
  const me = api("/me");
  host.storage.set("user", me.display_name || me.id);
  return { message: `Signed in as ${me.display_name || me.id}` };
}

function signOut() {
  host.storage.remove("tokens");
  host.storage.remove("user");
  return { message: "Signed out of Spotify" };
}

function status() {
  const u = host.storage.get("user");
  return u ? { signedIn: true, text: `Signed in as ${u}` } : { signedIn: false, text: "Not signed in" };
}

function tokenRequest(form) {
  const r = host.http({ url: "https://accounts.spotify.com/api/token", method: "POST", form });
  const j = safeJson(r.body);
  if (!r.ok) throw new Error(j.error_description || j.error || `Spotify sign-in failed (${r.status}).`);
  return j;
}

function saveTokens(j) {
  const old = host.storage.get("tokens") || {};
  host.storage.set("tokens", {
    access: j.access_token,
    refresh: j.refresh_token || old.refresh,
    expires: Date.now() + (j.expires_in || 3600) * 1000 - 60000,
  });
}

function accessToken(force) {
  const t = host.storage.get("tokens");
  if (!t || !t.refresh) throw new Error("NOT_SIGNED_IN");
  if (!force && t.access && Date.now() < t.expires) return t.access;
  saveTokens(tokenRequest({ grant_type: "refresh_token", refresh_token: t.refresh, client_id: clientId() }));
  return host.storage.get("tokens").access;
}

function safeJson(s) { try { return JSON.parse(s); } catch (e) { return {}; } }

function api(path, query) {
  const url = path.startsWith("http") ? path : API + path;
  for (let attempt = 0; attempt < 2; attempt++) {
    const r = host.http({ url, query: query || {}, headers: { Authorization: `Bearer ${accessToken(attempt > 0)}` } });
    if (r.status === 401 && attempt === 0) continue;
    if (r.status === 429) throw new Error(`Spotify is limiting requests; try again in ${r.headers["retry-after"] || "a few"} seconds.`);
    const j = safeJson(r.body);
    if (!r.ok) throw new Error((j.error && j.error.message) || `Spotify error ${r.status}`);
    return j;
  }
}

// ---- Turning Spotify objects into ryTunes items ----

const img = (images) => (images && images.length ? images[0].url : "");
const names = (artists) => (artists || []).map((a) => a.name).join(", ");
// Each artist's name opens their page.
const artistLinks = (artists) => (artists || []).filter((a) => a.id).map((a) => ({ text: a.name, browse: `artist:${a.id}` }));

function trackItem(t, album) {
  album = t.album || album || {};
  return {
    id: t.id || `${t.name}-${t.duration_ms}`,
    title: t.name,
    subtitle: [names(t.artists), album.name].filter(Boolean).join(" · "),
    image: img(album.images),
    duration: Math.round((t.duration_ms || 0) / 1000),
    play: { via: "match" },
    download: true,
    albumBrowse: album.id ? `album:${album.id}` : null,
    artistBrowse: t.artists && t.artists[0] && t.artists[0].id ? `artist:${t.artists[0].id}` : null,
    link: t.id ? `https://open.spotify.com/track/${t.id}` : null,
    subtitleLinks: artistLinks(t.artists),
    meta: {
      artist: names(t.artists),
      album: album.name || "",
      albumArtist: names(album.artists),
      durationMs: t.duration_ms || 0,
      trackNo: t.track_number || null,
      discNo: t.disc_number || null,
      year: album.release_date ? parseInt(album.release_date.slice(0, 4), 10) : null,
      isrc: (t.external_ids && t.external_ids.isrc) || "",
    },
  };
}

const albumCard = (a) => ({
  id: a.id,
  title: a.name,
  subtitle: [names(a.artists), (a.release_date || "").slice(0, 4)].filter(Boolean).join(" · "),
  image: img(a.images),
  browse: `album:${a.id}`,
  artistBrowse: a.artists && a.artists[0] && a.artists[0].id ? `artist:${a.artists[0].id}` : null,
  subtitleLinks: artistLinks(a.artists),
  meta: { artist: names(a.artists), album: a.name, albumArtist: names(a.artists) },
});
const playlistCard = (p) => ({ id: p.id, title: p.name, subtitle: [p.owner && p.owner.display_name, p.items ? `${p.items.total} songs` : p.tracks ? `${p.tracks.total} songs` : ""].filter(Boolean).join(" · "), image: img(p.images), browse: `playlist:${p.id}` });
const artistCard = (a) => ({ id: a.id, title: a.name, subtitle: "Artist", image: img(a.images), browse: `artist:${a.id}`, artistBrowse: `artist:${a.id}` });

// Pages "kind:id@offset".
function parse(id) {
  const [base, off] = id.split("@");
  const i = base.indexOf(":");
  return { kind: i < 0 ? base : base.slice(0, i), key: i < 0 ? "" : base.slice(i + 1), offset: parseInt(off || "0", 10) };
}
const more = (page, kind, key, next) => (page.next ? `${kind}${key ? ":" + key : ""}@${next}` : null);

function signInPage() {
  return {
    title: "Spotify",
    subtitle: "Not signed in",
    sections: [{ title: "", layout: "rows", items: [{ id: "signin", title: "Sign in to Spotify in Settings → Addons", subtitle: "You'll need your own free Spotify developer app (Spotify Premium is required); the steps are there." }] }],
  };
}

function guard(fn) {
  try { return fn(); } catch (e) { if (String(e.message) === "NOT_SIGNED_IN") return signInPage(); throw e; }
}

// ---- Pages ----

function home() {
  return guard(() => {
    const pl = api("/me/playlists", { limit: "50" });
    const al = api("/me/albums", { limit: "50" });
    return {
      title: "Spotify",
      subtitle: status().text,
      sections: [
        { title: "", layout: "rows", items: [{ id: "liked", title: "Liked Songs", subtitle: "Your liked songs on Spotify", browse: "liked" }] },
        { title: "Your playlists", layout: "cards", items: pl.items.filter(Boolean).map(playlistCard), more: more(pl, "playlists", "", 50), moreLabel: "More playlists" },
        { title: "Saved albums", layout: "cards", items: al.items.map((x) => albumCard(x.album)), more: more(al, "albums", "", 50), moreLabel: "More albums" },
      ],
    };
  });
}

function browse(id) {
  return guard(() => {
    const { kind, key, offset } = parse(id);
    if (kind === "playlists") {
      const pl = api("/me/playlists", { limit: "50", offset: String(offset) });
      return { title: "Your playlists", sections: [{ title: "", layout: "cards", items: pl.items.filter(Boolean).map(playlistCard), more: more(pl, "playlists", "", offset + 50), moreLabel: "Load more" }] };
    }
    if (kind === "albums") {
      const al = api("/me/albums", { limit: "50", offset: String(offset) });
      return { title: "Saved albums", sections: [{ title: "", layout: "cards", items: al.items.map((x) => albumCard(x.album)), more: more(al, "albums", "", offset + 50), moreLabel: "Load more" }] };
    }
    if (kind === "liked") {
      const r = api("/me/tracks", { limit: "50", offset: String(offset) });
      const items = r.items.map((x) => x.track || x.item).filter((t) => t && t.id).map((t) => trackItem(t));
      return { title: "Liked Songs", subtitle: `${r.total} songs`, downloadable: true, sections: [{ title: "", layout: "rows", items, more: more(r, "liked", "", offset + 50), moreLabel: "Load more" }] };
    }
    if (kind === "playlist") {
      const p = offset ? null : api(`/playlists/${key}`, { fields: "name,description,images,owner(display_name)" });
      const r = api(`/playlists/${key}/items`, { limit: "100", offset: String(offset) });
      const items = r.items.map((x) => x.item || x.track).filter((t) => t && t.id && t.type !== "episode").map((t) => trackItem(t));
      const sec = { title: offset ? "" : "Songs", layout: "rows", items, more: more(r, "playlist", key, offset + 100), moreLabel: "Load more" };
      if (!p) return { title: "", sections: [sec], downloadable: true };
      return { title: p.name, subtitle: [p.owner && p.owner.display_name, `${r.total} songs`].filter(Boolean).join(" · "), description: (p.description || "").replace(/<[^>]+>/g, ""), image: img(p.images), downloadable: true, sections: [sec] };
    }
    if (kind === "album") {
      const a = api(`/albums/${key}`);
      let tracks = a.tracks.items;
      let next = a.tracks.next;
      while (next && tracks.length < 300) {
        const r = api(next);
        tracks = tracks.concat(r.items);
        next = r.next;
      }
      return {
        title: a.name,
        subtitle: [names(a.artists), (a.release_date || "").slice(0, 4), `${a.total_tracks} songs`].filter(Boolean).join(" · "),
        subtitleLinks: artistLinks(a.artists),
        image: img(a.images),
        downloadable: true,
        sections: [
          { title: "", layout: "rows", items: tracks.map((t) => trackItem(t, a)) },
          ...(a.artists && a.artists[0] ? [{ title: "", layout: "rows", items: [{ id: "artist", title: `More by ${a.artists[0].name}`, browse: `artist:${a.artists[0].id}` }] }] : []),
        ],
      };
    }
    if (kind === "artist") {
      const r = api(`/artists/${key}/albums`, { include_groups: "album,single,compilation", limit: "50", offset: String(offset) });
      let name = "";
      try { name = api(`/artists/${key}`).name; } catch (e) {}
      return { title: name || "Artist", sections: [{ title: "Albums and singles", layout: "cards", items: r.items.map(albumCard), more: more(r, "artist", key, offset + 50), moreLabel: "Load more" }] };
    }
    throw new Error("Unknown Spotify page");
  });
}

function search(q) {
  return guard(() => {
    const r = api("/search", { q, type: "track,album,artist,playlist", limit: "10" });
    const sections = [];
    if (r.tracks && r.tracks.items.length) sections.push({ title: "Songs", layout: "rows", items: r.tracks.items.filter(Boolean).map((t) => trackItem(t)) });
    if (r.albums && r.albums.items.length) sections.push({ title: "Albums", layout: "cards", items: r.albums.items.filter(Boolean).map(albumCard) });
    if (r.artists && r.artists.items.length) sections.push({ title: "Artists", layout: "cards", items: r.artists.items.filter(Boolean).map(artistCard) });
    if (r.playlists && r.playlists.items.length) sections.push({ title: "Playlists", layout: "cards", items: r.playlists.items.filter(Boolean).map(playlistCard) });
    return { title: `“${q}” on Spotify`, sections };
  });
}
