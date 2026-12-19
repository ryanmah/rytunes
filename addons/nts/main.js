// ryTunes addon: NTS Radio (protocol 2), from NTS's public API.
const API = "https://www.nts.live/api/v2";
const LIVE_STREAMS = { "1": "https://stream-relay-geo.ntslive.net/stream", "2": "https://stream-relay-geo.ntslive.net/stream2" };
const SHOWS_MAX_AGE = 7 * 24 * 3600 * 1000;

function get(path) {
  const r = host.http({ url: API + path });
  if (!r.ok) throw new Error(`NTS didn't answer (${r.status}).`);
  return JSON.parse(r.body);
}

const s = (v, k) => (v && typeof v[k] === "string" ? v[k].trim() : "");
function image(v) {
  const m = (v && v.media) || {};
  for (const k of ["picture_medium", "background_medium", "picture_medium_large", "picture_small", "background_small"]) if (m[k]) return m[k];
  return "";
}
const genres = (v) => ((v && v.genres) || []).map((g) => (g && g.value ? String(g.value).trim() : "")).filter(Boolean);
const location = (v) => s(v, "location_long") || s(v, "location_short");

function parseShow(x) {
  return { alias: s(x, "show_alias"), name: s(x, "name"), description: s(x, "description").slice(0, 400), image: image(x), genres: genres(x), location: location(x), frequency: s(x, "frequency") };
}

function parseEpisode(e) {
  const src = (e.audio_sources || [])[0] || {};
  return { alias: s(e, "episode_alias"), show: s(e, "show_alias"), name: s(e, "name"), broadcast: s(e, "broadcast"), image: image(e), genres: genres(e), description: s(e, "description"), audio: s(src, "url") };
}

// Every show, A to Z; kept for a week.
function allShows(refresh) {
  const cached = host.storage.get("shows");
  if (!refresh && cached && Date.now() - cached.at < SHOWS_MAX_AGE && cached.list.length) return cached.list;
  const first = get("/shows?offset=0&limit=50");
  const total = (first.metadata && first.metadata.resultset && first.metadata.resultset.count) || 0;
  let shows = (first.results || []).map(parseShow);
  const step = Math.max(shows.length, 1);
  for (let o = step; o < total && o < 5000; o += step) {
    try { shows = shows.concat((get(`/shows?offset=${o}&limit=50`).results || []).map(parseShow)); } catch (e) { host.log(`NTS shows page ${o}: ${e.message}`); }
  }
  const seen = new Set();
  shows = shows.filter((x) => x.alias && !seen.has(x.alias) && seen.add(x.alias));
  shows.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
  if (shows.length) host.storage.set("shows", { at: Date.now(), list: shows });
  return shows;
}

const showItem = (x) => ({
  id: `show:${x.alias}`,
  title: x.name,
  subtitle: [x.location, x.genres.slice(0, 2).join(", ")].filter(Boolean).join(" · "),
  description: x.description,
  image: x.image,
  tags: x.genres,
  browse: `show:${x.alias}`,
  link: `https://www.nts.live/shows/${x.alias}`,
});

const episodeItem = (e, withShow) => ({
  id: `ep:${e.show}:${e.alias}`,
  title: e.name,
  description: e.description,
  image: e.image,
  date: e.broadcast,
  tags: e.genres,
  play: e.audio ? { url: e.audio, via: "ytdlp" } : null,
  browse: withShow ? `show:${e.show}` : null,
  artistBrowse: `show:${e.show}`,
  link: `https://www.nts.live/shows/${e.show}/episodes/${e.alias}`,
});

function home() {
  const sections = [];
  try {
    const live = (get("/live").results || []).map((c) => {
      const name = s(c, "channel_name");
      const now = c.now || {};
      const d = (now.embeds && now.embeds.details) || {};
      const next = c.next || {};
      return {
        id: `live:${name}`,
        title: `NTS ${name}`,
        subtitle: s(now, "broadcast_title"),
        description: s(next, "broadcast_title") ? `Next: ${s(next, "broadcast_title")}` : "",
        image: image(d),
        tags: genres(d),
        live: true,
        play: LIVE_STREAMS[name] ? { url: LIVE_STREAMS[name], via: "direct" } : null,
        browse: s(d, "show_alias") ? `show:${s(d, "show_alias")}` : null,
      };
    });
    if (live.length) sections.push({ title: "Live now", layout: "live", items: live });
  } catch (e) { host.log(`NTS live: ${e.message}`); }
  try {
    const mixtapes = (get("/mixtapes").results || []).filter((m) => s(m, "audio_stream_endpoint")).map((m) => {
      const md = m.media || {};
      return {
        id: `mixtape:${s(m, "mixtape_alias")}`,
        title: s(m, "title"),
        subtitle: s(m, "subtitle"),
        description: s(m, "description"),
        image: md.picture_medium || md.picture_medium_large || md.picture_small || md.picture_thumb || "",
        live: true,
        play: { url: s(m, "audio_stream_endpoint"), via: "direct" },
      };
    });
    if (mixtapes.length) sections.push({ title: "Infinite Mixtapes", layout: "cards", items: mixtapes });
  } catch (e) { host.log(`NTS mixtapes: ${e.message}`); }
  const shows = allShows(false);
  sections.push({ title: "Shows", layout: "cards", items: shows.slice(0, 24).map(showItem), more: "shows", moreLabel: `All ${shows.length} shows` });
  return { title: "NTS", subtitle: "Don't Assume", sections };
}

function browse(id) {
  if (id === "shows") {
    const shows = allShows(false);
    return { title: "All shows", subtitle: `${shows.length} shows, A to Z`, sections: [{ title: "", layout: "cards", items: shows.map(showItem) }] };
  }
  const m = /^show:([^@]+)(?:@(\d+))?$/.exec(id);
  if (!m) throw new Error(`Unknown NTS page ${id}`);
  const alias = m[1];
  const offset = parseInt(m[2] || "0", 10);
  const show = parseShow(get(`/shows/${encodeURIComponent(alias)}`));
  const page = get(`/shows/${encodeURIComponent(alias)}/episodes?offset=${offset}&limit=12`);
  const rs = (page.metadata && page.metadata.resultset) || {};
  const eps = (page.results || []).map(parseEpisode);
  const total = rs.count || 0;
  const next = (rs.offset || offset) + eps.length;
  return {
    title: show.name,
    subtitle: [show.location, show.frequency, `${total} episodes`].filter(Boolean).join(" · "),
    description: show.description,
    image: show.image,
    sections: [{ title: offset ? "" : "Episodes", layout: "rows", items: eps.map((e) => episodeItem(e, false)), more: next < total ? `show:${alias}@${next}` : null, moreLabel: "Load more" }],
  };
}

const MONTHS = { jan: "01", feb: "02", mar: "03", apr: "04", may: "05", jun: "06", jul: "07", aug: "08", sep: "09", oct: "10", nov: "11", dec: "12" };
// "04 Mar 2024" → "2024-03-04"
function isoDate(d) {
  const m = /^(\d{1,2}) (\w{3}) (\d{4})$/.exec(d || "");
  return m && MONTHS[m[2].toLowerCase()] ? `${m[3]}-${MONTHS[m[2].toLowerCase()]}-${m[1].padStart(2, "0")}` : d || "";
}

function search(q) {
  const needle = q.trim().toLowerCase();
  const words = needle.split(/\s+/).filter(Boolean);
  const ranked = [];
  for (const x of allShows(false)) {
    const name = x.name.toLowerCase();
    const rank = name === needle ? 0 : name.includes(needle) ? 1
      : words.every((w) => name.includes(w) || x.genres.some((g) => g.toLowerCase().includes(w))) ? 2
      : words.every((w) => x.description.toLowerCase().includes(w)) ? 3 : -1;
    if (rank >= 0) ranked.push([rank, x]);
  }
  ranked.sort((a, b) => a[0] - b[0]);
  let episodes = [];
  try {
    const r = get(`/search?q=${encodeURIComponent(q.trim())}&version=2&offset=0&limit=24&types[]=episode`);
    episodes = (r.results || []).filter((e) => e.article_type === "episode").map((e) => {
      const parts = String((e.article && e.article.path) || "").replace(/^\/|\/$/g, "").split("/");
      if (parts.length !== 4 || parts[0] !== "shows" || parts[2] !== "episodes") return null;
      const src = (e.audio_sources || [])[0] || {};
      const img = e.image || {};
      return {
        alias: parts[3], show: parts[1], name: s(e, "title"), broadcast: isoDate(s(e, "local_date")),
        image: img.medium || img.medium_large || img.large || img.small || "",
        genres: (e.genres || []).map((g) => (g && g.name ? String(g.name).trim() : "")).filter(Boolean),
        description: ((e.description && e.description.highlight_plain) || "").trim(),
        audio: s(src, "url"),
      };
    }).filter(Boolean);
  } catch (err) { host.log(`NTS search: ${err.message}`); }
  const sections = [];
  if (ranked.length) sections.push({ title: "Shows", layout: "cards", items: ranked.slice(0, 18).map(([, x]) => showItem(x)) });
  if (episodes.length) sections.push({ title: "Episodes", layout: "rows", items: episodes.map((e) => episodeItem(e, true)) });
  return { title: `“${q.trim()}” on NTS`, sections };
}

function refreshShows() {
  return { message: `Fetched ${allShows(true).length} NTS shows` };
}
