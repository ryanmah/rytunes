// An example ryTunes zip addon: the Internet Archive's free audio.
// Docs: https://ryanmah.github.io/rytunes/extensions/
//
// ryTunes calls home(), search(q) and browse(id); each returns a Page
// ({ title, sections: [{ title, layout, items }] }). Items with `browse` open
// another page; items with `play` play.

const COLLECTIONS = {
  "Live concerts (etree)": "collection:etree",
  "Netlabels": "collection:netlabels",
  "All audio": "mediatype:audio",
};

// The collection chosen in Settings → Addons → Internet Archive.
function collection() {
  return COLLECTIONS[host.settings().collection] || COLLECTIONS["Live concerts (etree)"];
}

// Runs an archive.org search and returns its results as album cards.
function find(query, sort) {
  const r = host.http({
    url: "https://archive.org/advancedsearch.php",
    query: {
      q: query,
      "fl[]": "identifier,title,creator,date",
      "sort[]": sort || "downloads desc",
      rows: "24",
      output: "json",
    },
  });
  if (!r.ok) throw new Error(`The Internet Archive didn't answer (${r.status}).`);
  return r.json().response.docs.map((d) => ({
    id: d.identifier,
    title: d.title || d.identifier,
    subtitle: [first(d.creator), (d.date || "").slice(0, 4)].filter(Boolean).join(" · "),
    image: `https://archive.org/services/img/${d.identifier}`,
    browse: `item:${d.identifier}`,
    // Lets the right-click menu offer "Find in" for this album.
    meta: { artist: first(d.creator), album: d.title || d.identifier },
  }));
}

// Lengths come as seconds ("245.3") or as minutes and seconds ("4:05").
function seconds(v) {
  const parts = String(v || "0").split(":").map(Number);
  return Math.round(parts.reduce((t, n) => t * 60 + (n || 0), 0));
}

// Some fields are a string, some a list of strings.
function first(v) {
  return Array.isArray(v) ? v[0] || "" : v || "";
}

function home() {
  return {
    title: "Internet Archive",
    sections: [
      { title: "Most downloaded", layout: "cards", items: find(collection()) },
      { title: "Recently added", layout: "cards", items: find(collection(), "addeddate desc") },
    ],
  };
}

function search(q) {
  return {
    title: `“${q}”`,
    sections: [{ title: "Recordings", layout: "cards", items: find(`(${q}) AND ${collection()}`) }],
  };
}

// browse("item:<identifier>"): one recording, with its songs.
function browse(id) {
  const identifier = id.replace(/^item:/, "");
  const r = host.http({ url: `https://archive.org/metadata/${encodeURIComponent(identifier)}` });
  if (!r.ok) throw new Error(`Couldn't open that recording (${r.status}).`);
  const m = r.json();
  const meta = m.metadata || {};
  const artist = first(meta.creator);
  const album = first(meta.title) || identifier;
  const songs = (m.files || [])
    .filter((f) => /MP3/.test(f.format || "") && f.source === "original")
    .concat((m.files || []).filter((f) => f.format === "VBR MP3"))
    // Keep one copy of each song.
    .filter((f, i, all) => all.findIndex((g) => (g.title || g.name) === (f.title || f.name)) === i)
    .sort((a, b) => (Number(a.track) || 0) - (Number(b.track) || 0) || a.name.localeCompare(b.name))
    .map((f, i) => ({
      id: `${identifier}/${f.name}`,
      title: f.title || f.name.replace(/\.[^.]+$/, ""),
      subtitle: artist,
      duration: seconds(f.length),
      image: `https://archive.org/services/img/${identifier}`,
      play: { url: `https://archive.org/download/${encodeURIComponent(identifier)}/${encodeURIComponent(f.name)}`, via: "direct" },
      meta: { artist, album, trackNo: Number(f.track) || i + 1, durationMs: seconds(f.length) * 1000 },
    }));
  return {
    title: album,
    subtitle: [artist, (first(meta.date) || "").slice(0, 4)].filter(Boolean).join(" · "),
    description: first(meta.description).replace(/<[^>]+>/g, "").slice(0, 400),
    image: `https://archive.org/services/img/${identifier}`,
    sections: [{ title: "Songs", layout: "rows", items: songs }],
  };
}
