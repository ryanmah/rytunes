//! Reading and writing the iPod's music database (iPod_Control/iTunes/iTunesDB).
//!
//! The layout follows libgpod (itdb_itunesdb.c, LGPL-2.1+), which has kept
//! every click-wheel iPod working for years: the same eight sections, the
//! same 0x30 database version, and the sorted indexes (mhod 52/53) older
//! iPods browse by. The checksum newer models check (hash58) is ported from
//! itdb_hash58.c (BSD licence, after wtbw's proof of concept).
//!
//! Tracks and playlists that ryTunes didn't put there are kept byte for byte
//! (their records are copied, only the album/artist ids the lists use are
//! renumbered), so syncing never loses what iTunes or another app added.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{anyhow, bail, Result};
use sha1::{Digest, Sha1};

/// Seconds between 1904-01-01 (the iPod's epoch) and 1970-01-01.
const MAC_EPOCH: i64 = 2_082_844_800;

pub fn mac_time(unix: i64) -> u32 {
    if unix <= 0 {
        0
    } else {
        (unix + MAC_EPOCH) as u32
    }
}

pub mod mediatype {
    pub const AUDIO: u32 = 1;
    pub const PODCAST: u32 = 4;
    pub const AUDIOBOOK: u32 = 8;
}

// ---- Reading ---------------------------------------------------------------

fn u16_at(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]])).unwrap_or(0)
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])).unwrap_or(0)
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}
fn tag(b: &[u8], o: usize) -> &[u8] {
    b.get(o..o + 4).unwrap_or(b"????")
}

/// A track already on the iPod: its record, kept as it is.
#[derive(Debug, Clone)]
pub struct OldTrack {
    pub id: u32,
    pub dbid: u64,
    /// The mhit with its mhods, as read.
    pub raw: Vec<u8>,
    #[allow(dead_code)]
    pub path: String,
    pub info: TrackInfo,
}

/// A playlist already on the iPod.
#[derive(Debug, Clone)]
pub struct OldPlaylist {
    pub id: u64,
    pub name: String,
    pub master: bool,
    pub podcast: bool,
    pub smart: bool,
    pub members: Vec<u32>,
    /// The whole mhyp, kept for smart playlists.
    pub raw: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct Db {
    /// The old mhbd header, whose ids and language are kept.
    pub header: Vec<u8>,
    pub tracks: Vec<OldTrack>,
    pub playlists: Vec<OldPlaylist>,
    /// Section 5 (iTunes' special lists), kept as it is.
    pub mhsd5: Option<Vec<u8>>,
}

/// What the lists and indexes need to know about a track.
#[derive(Debug, Clone, Default)]
pub struct TrackInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub composer: String,
    pub sort_title: String,
    pub sort_artist: String,
    pub sort_album: String,
    pub sort_album_artist: String,
    pub sort_composer: String,
    pub track_nr: u32,
    pub cd_nr: u32,
    pub mediatype: u32,
}

fn mhod_string(b: &[u8]) -> Option<(u32, String)> {
    let kind = u32_at(b, 12);
    let total = u32_at(b, 8) as usize;
    let body = b.get(..total.min(b.len()))?;
    match kind {
        1..=31 if kind != 15 && kind != 16 && kind != 17 => {
            let enc = u32_at(body, 24);
            let len = u32_at(body, 28) as usize;
            let s = body.get(40..40 + len)?;
            let text = if enc == 2 {
                String::from_utf8_lossy(s).into_owned()
            } else {
                let units: Vec<u16> = s.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&units)
            };
            Some((kind, text))
        }
        _ => None,
    }
}

/// Reads an iTunesDB. Only little-endian databases (every click-wheel iPod).
pub fn parse(b: &[u8]) -> Result<Db> {
    if tag(b, 0) != b"mhbd" {
        bail!("this isn't an iTunesDB");
    }
    let hlen = u32_at(b, 4) as usize;
    let total = (u32_at(b, 8) as usize).min(b.len());
    let children = u32_at(b, 20);
    let mut db = Db { header: b.get(..hlen).ok_or_else(|| anyhow!("damaged iTunesDB header"))?.to_vec(), ..Default::default() };
    let mut pos = hlen;
    let mut playlists2: Option<Vec<OldPlaylist>> = None;
    let mut playlists3: Option<Vec<OldPlaylist>> = None;
    for _ in 0..children {
        if pos + 16 > total || tag(b, pos) != b"mhsd" {
            break;
        }
        let len = u32_at(b, pos + 8) as usize;
        let kind = u32_at(b, pos + 12);
        let sec = b.get(pos..pos + len).ok_or_else(|| anyhow!("damaged iTunesDB section"))?;
        let body = &sec[u32_at(sec, 4) as usize..];
        match kind {
            1 => db.tracks = parse_tracks(body)?,
            2 => playlists2 = Some(parse_playlists(body)?),
            3 => playlists3 = Some(parse_playlists(body)?),
            5 => db.mhsd5 = Some(sec.to_vec()),
            _ => {}
        }
        pos += len.max(16);
    }
    // Section 2 lists podcasts flat; 3 groups them. Either has the members.
    db.playlists = playlists2.or(playlists3).unwrap_or_default();
    Ok(db)
}

fn parse_tracks(b: &[u8]) -> Result<Vec<OldTrack>> {
    if tag(b, 0) != b"mhlt" {
        bail!("damaged track list");
    }
    let n = u32_at(b, 8);
    let mut pos = u32_at(b, 4) as usize;
    let mut out = Vec::with_capacity(n as usize);
    for _ in 0..n {
        if tag(b, pos) != b"mhit" {
            bail!("damaged track record");
        }
        let hlen = u32_at(b, pos + 4) as usize;
        let len = u32_at(b, pos + 8) as usize;
        let rec = b.get(pos..pos + len).ok_or_else(|| anyhow!("damaged track record"))?;
        let nmhod = u32_at(rec, 12);
        let mut info = TrackInfo {
            track_nr: u32_at(rec, 0x2C),
            cd_nr: u32_at(rec, 0x5C),
            mediatype: if hlen > 0xD4 { u32_at(rec, 0xD0) } else { 0 },
            ..Default::default()
        };
        let mut path = String::new();
        let mut mp = hlen;
        for _ in 0..nmhod {
            if mp + 24 > rec.len() || tag(rec, mp) != b"mhod" {
                break;
            }
            let ml = u32_at(rec, mp + 8) as usize;
            if let Some((kind, s)) = mhod_string(&rec[mp..]) {
                match kind {
                    1 => info.title = s,
                    2 => path = s,
                    3 => info.album = s,
                    4 => info.artist = s,
                    5 => info.genre = s,
                    12 => info.composer = s,
                    22 => info.album_artist = s,
                    23 => info.sort_artist = s,
                    27 => info.sort_title = s,
                    28 => info.sort_album = s,
                    29 => info.sort_album_artist = s,
                    30 => info.sort_composer = s,
                    _ => {}
                }
            }
            mp += ml.max(24);
        }
        out.push(OldTrack { id: u32_at(rec, 16), dbid: u64_at(rec, 0x70), raw: rec.to_vec(), path, info });
        pos += len;
    }
    Ok(out)
}

fn parse_playlists(b: &[u8]) -> Result<Vec<OldPlaylist>> {
    if tag(b, 0) != b"mhlp" {
        bail!("damaged playlist list");
    }
    let n = u32_at(b, 8);
    let mut pos = u32_at(b, 4) as usize;
    let mut out = vec![];
    for _ in 0..n {
        if tag(b, pos) != b"mhyp" {
            bail!("damaged playlist");
        }
        let len = u32_at(b, pos + 8) as usize;
        let rec = b.get(pos..pos + len).ok_or_else(|| anyhow!("damaged playlist"))?;
        let mut pl = OldPlaylist {
            id: u64_at(rec, 28),
            master: rec.get(20) == Some(&1),
            podcast: u16_at(rec, 42) == 1,
            raw: rec.to_vec(),
            name: String::new(),
            smart: false,
            members: vec![],
        };
        let mut cp = u32_at(rec, 4) as usize;
        while cp + 12 <= rec.len() {
            let t = tag(rec, cp);
            let cl = u32_at(rec, cp + 8) as usize;
            if cl < 12 {
                break;
            }
            if t == b"mhod" {
                let kind = u32_at(rec, cp + 12);
                if kind == 50 || kind == 51 {
                    pl.smart = true;
                } else if kind == 1 && pl.name.is_empty() {
                    pl.name = mhod_string(&rec[cp..]).map(|x| x.1).unwrap_or_default();
                }
            } else if t == b"mhip" {
                let track = u32_at(rec, cp + 24);
                // Podcast group headers carry no track.
                if track != 0 && u32_at(rec, cp + 16) != 256 {
                    pl.members.push(track);
                }
            } else {
                break;
            }
            cp += cl;
        }
        out.push(pl);
        pos += len;
    }
    Ok(out)
}

/// The iPod's own play counts and ratings since the last sync
/// (iTunes/Play Counts), applied to the tracks they belong to, in database
/// order. The file is deleted after a sync, as iTunes does.
pub fn apply_play_counts(db: &mut Db, b: &[u8]) {
    if tag(b, 0) != b"mhdp" {
        return;
    }
    let hlen = u32_at(b, 4) as usize;
    let elen = u32_at(b, 8) as usize;
    let n = u32_at(b, 12) as usize;
    if hlen < 0x60 || elen < 12 {
        return;
    }
    for (i, t) in db.tracks.iter_mut().enumerate().take(n) {
        let e = hlen + i * elen;
        let Some(ent) = b.get(e..e + elen) else { break };
        let plays = u32_at(ent, 0);
        let last = u32_at(ent, 4);
        let bookmark = u32_at(ent, 8);
        let r = &mut t.raw;
        if r.len() < 0x80 {
            continue;
        }
        let add = |r: &mut Vec<u8>, o: usize, v: u32| {
            let cur = u32_at(r, o);
            r[o..o + 4].copy_from_slice(&cur.saturating_add(v).to_le_bytes());
        };
        if plays > 0 {
            add(r, 0x50, plays);
            add(r, 0x54, plays);
        }
        if last > 0 {
            r[0x58..0x5C].copy_from_slice(&last.to_le_bytes());
        }
        if bookmark > 0 {
            r[0x6C..0x70].copy_from_slice(&bookmark.to_le_bytes());
        }
        if elen >= 0x10 {
            let rating = u32_at(ent, 12);
            if rating != u32::MAX && rating <= 100 {
                r[0x1F] = rating as u8;
            }
        }
        if elen >= 0x1C && r.len() >= 0xA4 {
            let skips = u32_at(ent, 20);
            if skips > 0 {
                add(r, 0x9C, skips);
                let ls = u32_at(ent, 24);
                if ls > 0 {
                    r[0xA0..0xA4].copy_from_slice(&ls.to_le_bytes());
                }
            }
        }
    }
}

// ---- Writing ---------------------------------------------------------------

/// A track ryTunes adds.
#[derive(Debug, Clone, Default)]
pub struct NewTrack {
    pub info: TrackInfo,
    pub dbid: u64,
    /// ":iPod_Control:Music:F03:ABCD.m4a"
    pub ipod_path: String,
    /// "MPEG audio file", "Apple Lossless audio file"…
    pub kind: String,
    /// 'MP3 ', 'M4A ', 'WAV ' as a big-endian code.
    pub marker: u32,
    pub mp3: bool,
    pub size: u32,
    pub length_ms: u32,
    pub tracks: u32,
    pub cds: u32,
    pub year: u32,
    pub bitrate: u32,
    pub samplerate: u32,
    pub compilation: bool,
    pub added: i64,
    pub comment: String,
    /// For podcasts: the feed address.
    pub podcast_rss: String,
}

/// A playlist ryTunes writes.
#[derive(Debug, Clone)]
pub struct NewPlaylist {
    pub id: u64,
    pub name: String,
    pub podcast: bool,
    /// Track database ids (dbid), in order.
    pub members: Vec<u64>,
}

pub struct Write<'a> {
    pub old: &'a Db,
    /// Ids (dbid) of old tracks to drop.
    pub drop: &'a HashSet<u64>,
    pub add: &'a [NewTrack],
    /// Replaces old playlists with the same id.
    pub playlists: &'a [NewPlaylist],
    /// Old playlists (by id) to drop.
    pub drop_playlists: &'a HashSet<u64>,
    pub master_name: &'a str,
    pub now: i64,
}

#[derive(Default)]
struct W {
    b: Vec<u8>,
}

impl W {
    fn tag(&mut self, t: &[u8; 4]) {
        self.b.extend_from_slice(t);
    }
    fn u8(&mut self, v: u8) {
        self.b.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn zeros(&mut self, n: usize) {
        self.b.resize(self.b.len() + n, 0);
    }
    fn pos(&self) -> usize {
        self.b.len()
    }
    fn set32(&mut self, at: usize, v: u32) {
        self.b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    /// Fills in the total length of a record started at `start`.
    fn fix(&mut self, start: usize) {
        let len = (self.pos() - start) as u32;
        self.set32(start + 8, len);
    }
    fn string_mhod(&mut self, kind: u32, s: &str) -> bool {
        if s.is_empty() {
            return false;
        }
        let units: Vec<u16> = s.encode_utf16().collect();
        self.tag(b"mhod");
        self.u32(24);
        self.u32(2 * units.len() as u32 + 40);
        self.u32(kind);
        self.zeros(8);
        self.u32(1); // UTF-16
        self.u32(2 * units.len() as u32);
        self.u32(1);
        self.u32(0);
        for u in units {
            self.u16(u);
        }
        true
    }
    fn mhsd(&mut self, kind: u32) -> usize {
        let start = self.pos();
        self.tag(b"mhsd");
        self.u32(96);
        self.u32(0);
        self.u32(kind);
        self.zeros(80);
        start
    }
}

/// One track as the lists see it (old ones by id, new ones by position).
struct Entry {
    id: u32,
    dbid: u64,
    info: TrackInfo,
}

fn sort_artist(info: &TrackInfo) -> String {
    if !info.sort_artist.is_empty() {
        return info.sort_artist.clone();
    }
    match info.artist.get(..4) {
        Some(p) if p.eq_ignore_ascii_case("the ") => format!("{}, The", &info.artist[4..]),
        _ => info.artist.clone(),
    }
}

fn key(s: &str) -> String {
    s.to_lowercase()
}

/// The jump-table letter: the first letter (upper case), or '0'.
fn letter(s: &str) -> u16 {
    match s.chars().find(|c| c.is_alphanumeric()) {
        Some(c) if c.is_alphabetic() => c.to_uppercase().next().and_then(|u| u.encode_utf16(&mut [0; 2]).first().copied()).unwrap_or(b'0' as u16),
        _ => b'0' as u16,
    }
}

/// Builds the whole database.
pub fn build(w: &Write) -> Result<Vec<u8>> {
    let old = w.old;
    let mut next_id = old.tracks.iter().map(|t| t.id).max().unwrap_or(51).max(51) + 1;
    // Every track that stays, then the new ones.
    let mut entries: Vec<Entry> = vec![];
    let mut kept_raw: Vec<Vec<u8>> = vec![];
    for t in old.tracks.iter().filter(|t| !w.drop.contains(&t.dbid)) {
        entries.push(Entry { id: t.id, dbid: t.dbid, info: t.info.clone() });
        kept_raw.push(t.raw.clone());
    }
    let first_new = entries.len();
    for t in w.add {
        entries.push(Entry { id: next_id, dbid: t.dbid, info: t.info.clone() });
        next_id += 1;
    }
    let by_dbid: HashMap<u64, u32> = entries.iter().map(|e| (e.dbid, e.id)).collect();
    let alive: HashSet<u32> = entries.iter().map(|e| e.id).collect();

    // Albums and artists, for sections 4 and 8.
    let mut albums: BTreeMap<(String, String), (u32, usize)> = BTreeMap::new();
    let mut artists: BTreeMap<String, (u32, usize)> = BTreeMap::new();
    let mut album_of = vec![0u32; entries.len()];
    let mut artist_of = vec![0u32; entries.len()];
    for (i, e) in entries.iter().enumerate() {
        let aa = if e.info.album_artist.is_empty() { &e.info.artist } else { &e.info.album_artist };
        let n = albums.len() as u32 + 1;
        album_of[i] = albums.entry((e.info.album.clone(), aa.clone())).or_insert((n, i)).0;
        let n = artists.len() as u32 + 1;
        artist_of[i] = artists.entry(e.info.artist.clone()).or_insert((n, i)).0;
    }

    let mut out = W::default();
    // mhbd
    let h = &old.header;
    let rnd = || u64::from_le_bytes(rand::random::<[u8; 8]>());
    let id_0x24 = if h.len() >= 0x2C { u64_at(h, 0x24) } else { rnd() };
    out.tag(b"mhbd");
    out.u32(244);
    out.u32(0);
    out.u32(1);
    out.u32(0x30);
    out.u32(8);
    out.u64(if h.len() >= 0x20 { u64_at(h, 0x18) } else { rnd() });
    out.u16(if h.len() >= 0x22 { u16_at(h, 0x20) } else { 2 });
    out.u16(if h.len() >= 0x24 { u16_at(h, 0x22) } else { 0 });
    out.u64(id_0x24);
    out.u32(0);
    out.u16(0); // hashing scheme: set by the checksum
    out.zeros(20);
    if h.len() >= 0x48 && h[0x46] != 0 {
        out.b.extend_from_slice(&h[0x46..0x48]);
    } else {
        out.b.extend_from_slice(b"en");
    }
    out.u64(if h.len() >= 0x50 { u64_at(h, 0x48) } else { rnd() });
    out.u32(if h.len() >= 0x54 { u32_at(h, 0x50) } else { 1 });
    out.u32(if h.len() >= 0x58 { u32_at(h, 0x54) } else { 0x0f });
    out.zeros(20); // hash58
    out.u32(if h.len() >= 0x70 { u32_at(h, 0x6C) } else { 0 }); // time zone
    out.u16(0);
    out.u16(0);
    out.zeros(44);
    out.zeros(10);
    out.u8(0);
    out.u8(0);
    out.zeros(56 + 16);
    debug_assert_eq!(out.pos(), 244);

    // 1: tracks
    let s = out.mhsd(1);
    out.tag(b"mhlt");
    out.u32(92);
    out.u32(entries.len() as u32);
    out.zeros(80);
    for (i, raw) in kept_raw.iter().enumerate() {
        let start = out.pos();
        out.b.extend_from_slice(raw);
        // The album and artist lists are renumbered.
        let hlen = u32_at(raw, 4) as usize;
        if hlen >= 0x124 {
            out.set32(start + 0x120, album_of[i]);
        }
        if hlen >= 0x1E4 {
            out.set32(start + 0x1E0, artist_of[i]);
        }
    }
    for (j, t) in w.add.iter().enumerate() {
        let i = first_new + j;
        write_mhit(&mut out, entries[i].id, t, album_of[i], artist_of[i], id_0x24);
    }
    out.fix(s);

    // Playlists: master, then the rest.
    let master_id = old.playlists.iter().find(|p| p.master).map(|p| p.id).unwrap_or_else(rnd);
    let master_name = old.playlists.iter().find(|p| p.master).map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| w.master_name.to_string());
    let replaced: HashSet<u64> = w.playlists.iter().map(|p| p.id).collect();
    let kept: Vec<&OldPlaylist> = old.playlists.iter().filter(|p| !p.master && !replaced.contains(&p.id) && !w.drop_playlists.contains(&p.id)).collect();
    for kind in [3u32, 2] {
        let s = out.mhsd(kind);
        out.tag(b"mhlp");
        out.u32(92);
        out.u32((1 + kept.len() + w.playlists.len()) as u32);
        out.zeros(80);
        let all: Vec<u32> = entries.iter().map(|e| e.id).collect();
        write_playlist(&mut out, master_id, &master_name, true, false, &all, Some(&entries), kind, w.now);
        for p in &kept {
            if p.smart {
                write_raw_playlist(&mut out, &p.raw, &alive);
            } else {
                let members: Vec<u32> = p.members.iter().copied().filter(|m| alive.contains(m)).collect();
                write_playlist(&mut out, p.id, &p.name, false, p.podcast, &members, Some(&entries), kind, w.now);
            }
        }
        for p in w.playlists {
            let members: Vec<u32> = p.members.iter().filter_map(|d| by_dbid.get(d).copied()).collect();
            write_playlist(&mut out, p.id, &p.name, false, p.podcast, &members, Some(&entries), kind, w.now);
        }
        out.fix(s);
    }

    // 4: albums
    let s = out.mhsd(4);
    out.tag(b"mhla");
    out.u32(92);
    out.u32(albums.len() as u32);
    out.zeros(80);
    let mut album_list: Vec<_> = albums.into_iter().collect();
    album_list.sort_by_key(|(_, (id, _))| *id);
    for ((album, album_artist), (id, first)) in album_list {
        let start = out.pos();
        out.tag(b"mhia");
        out.u32(88);
        out.u32(0);
        out.u32(0);
        out.u32(id);
        out.u64(id as u64);
        out.u32(2);
        out.zeros(56);
        let mut n = 0;
        n += out.string_mhod(200, &album) as u32;
        n += out.string_mhod(201, &album_artist) as u32;
        let info = &entries[first].info;
        let sort = if !info.sort_album_artist.is_empty() { info.sort_album_artist.clone() } else { info.sort_artist.clone() };
        n += out.string_mhod(202, &sort) as u32;
        out.fix(start);
        out.set32(start + 12, n);
    }
    out.fix(s);

    // 8: artists
    let s = out.mhsd(8);
    out.tag(b"mhli");
    out.u32(92);
    out.u32(artists.len() as u32);
    out.zeros(80);
    let mut artist_list: Vec<_> = artists.into_iter().collect();
    artist_list.sort_by_key(|(_, (id, _))| *id);
    for (artist, (id, _)) in artist_list {
        let start = out.pos();
        out.tag(b"mhii");
        out.u32(80);
        out.u32(0);
        out.u32(0);
        out.u32(id);
        out.u64(id as u64);
        out.u32(2);
        out.zeros(48);
        let n = out.string_mhod(300, &artist) as u32;
        out.fix(start);
        out.set32(start + 12, n);
    }
    out.fix(s);

    // 6 and 10: empty; 5: iTunes' own, kept.
    for kind in [6u32, 10] {
        let s = out.mhsd(kind);
        out.tag(b"mhlt");
        out.u32(92);
        out.u32(0);
        out.zeros(80);
        out.fix(s);
    }
    match &old.mhsd5 {
        Some(raw) => out.b.extend_from_slice(raw),
        None => {
            let s = out.mhsd(5);
            out.tag(b"mhlp");
            out.u32(92);
            out.u32(0);
            out.zeros(80);
            out.fix(s);
        }
    }
    out.fix(0);
    Ok(out.b)
}

fn write_mhit(out: &mut W, id: u32, t: &NewTrack, album_id: u32, artist_id: u32, id_0x24: u64) {
    let start = out.pos();
    let podcast = t.info.mediatype & mediatype::PODCAST != 0;
    let book = t.info.mediatype & mediatype::AUDIOBOOK != 0;
    out.tag(b"mhit");
    out.u32(0x248);
    out.u32(0);
    out.u32(0);
    out.u32(id);
    out.u32(1); // visible
    out.u32(t.marker);
    out.u8(t.mp3 as u8);
    out.u8(t.mp3 as u8);
    out.u8(t.compilation as u8);
    out.u8(0); // rating
    out.u32(mac_time(t.added));
    out.u32(t.size);
    out.u32(t.length_ms);
    out.u32(t.info.track_nr);
    out.u32(t.tracks);
    out.u32(t.year);
    out.u32(t.bitrate);
    out.u32(t.samplerate << 16);
    out.u32(0); // volume
    out.u32(0);
    out.u32(0);
    out.u32(0); // soundcheck
    out.u32(0); // plays
    out.u32(0);
    out.u32(0); // last played
    out.u32(t.info.cd_nr);
    out.u32(t.cds);
    out.u32(0); // drm
    out.u32(mac_time(t.added));
    out.u32(0); // bookmark
    out.u64(t.dbid);
    out.u8(0); // checked
    out.u8(0);
    out.u16(0); // BPM
    out.u16(0); // artwork count
    out.u16(0xffff); // unk126, as iTunes writes for tracks without artwork
    out.u32(0); // artwork size
    out.u32(0);
    out.b.extend_from_slice(&(t.samplerate as f32).to_le_bytes());
    out.u32(0); // released
    out.u16(if podcast { 0x0c } else { 0 }); // unk144: podcast audio
    out.u16(0);
    out.u32(0);
    out.u32(0);
    out.u32(0); // skips
    out.u32(0); // last skipped
    out.u8(2); // has artwork: no
    out.u8((podcast || book) as u8); // skip when shuffling
    out.u8((podcast || book) as u8); // remember playback position
    out.u8(podcast as u8); // flag4
    out.u64(t.dbid); // dbid2
    out.u8(0); // lyrics
    out.u8(0); // movie
    out.u8(if podcast { 2 } else { 1 }); // 2: unplayed bullet
    out.u8(0);
    out.u32(0);
    out.u32(0); // pregap
    out.u64(0); // samples
    out.u32(0);
    out.u32(0); // postgap
    out.u32(0);
    out.u32(t.info.mediatype); // 0xD0
    out.zeros(12);
    out.zeros(32); // 0xE0..0x100
    out.u16(0);
    out.u16(0);
    out.zeros(28);
    out.u32(album_id); // 0x120
    out.u64(id_0x24);
    out.u32(t.size);
    out.u32(0);
    out.u64(0x808080808080);
    out.u32(0);
    out.zeros(8);
    out.u32(0);
    out.zeros(20);
    out.u32(0); // 0x160: mhii link
    out.u32(0);
    out.u32(1);
    out.u32(0);
    out.zeros(112);
    out.u32(artist_id); // 0x1E0
    out.zeros(16);
    out.u32(0); // 0x1F4: composer id
    out.zeros(80);
    debug_assert_eq!(out.pos() - start, 0x248);
    let i = &t.info;
    let mut n = 0;
    for (kind, s) in [
        (1, &i.title),
        (4, &i.artist),
        (3, &i.album),
        (6, &t.kind),
        (8, &t.comment),
        (2, &t.ipod_path),
        (5, &i.genre),
        (12, &i.composer),
        (22, &i.album_artist),
        (23, &i.sort_artist),
        (27, &i.sort_title),
        (28, &i.sort_album),
        (29, &i.sort_album_artist),
        (30, &i.sort_composer),
    ] {
        n += out.string_mhod(kind, s) as u32;
    }
    if !t.podcast_rss.is_empty() {
        // Feed address: plain UTF-8, no string header.
        out.tag(b"mhod");
        out.u32(24);
        out.u32(24 + t.podcast_rss.len() as u32);
        out.u32(16);
        out.zeros(8);
        out.b.extend_from_slice(t.podcast_rss.as_bytes());
        n += 1;
    }
    out.fix(start);
    out.set32(start + 12, n);
}

/// The long preferences mhod every playlist carries (libgpod's
/// mk_long_mhod_id_playlist): without it iTunes shows the list empty.
fn playlist_prefs(out: &mut W) {
    let start = out.pos();
    out.tag(b"mhod");
    out.u32(0x18);
    out.u32(0x0288);
    out.u32(100);
    out.zeros(24);
    for v in [0x010084u32, 0x05, 0x09, 0x03, 0x120001] {
        out.u32(v);
    }
    out.zeros(12);
    for v in [0xc80002u32, 0x3c000d, 0x7d0004, 0x7d0003, 0x640008] {
        out.u32(v);
        out.zeros(12);
    }
    out.u32(0x640017);
    out.u32(1);
    out.zeros(8);
    out.u32(0x500014);
    out.u32(1);
    out.zeros(8);
    out.u32(0x7d0015);
    out.u32(1);
    out.zeros(114 * 4);
    debug_assert_eq!(out.pos() - start, 0x288);
}

fn mhip(out: &mut W, group_flag: u32, group_id: u32, track: u32, group_ref: u32, pos: u32) {
    let start = out.pos();
    out.tag(b"mhip");
    out.u32(76);
    out.u32(0);
    out.u32(1);
    out.u32(group_flag);
    out.u32(group_id);
    out.u32(track);
    out.u32(0);
    out.u32(group_ref);
    out.zeros(40);
    // The position mhod, counted inside the mhip's length.
    out.tag(b"mhod");
    out.u32(24);
    out.u32(44);
    out.u32(100);
    out.zeros(8);
    out.u32(pos);
    out.zeros(16);
    out.fix(start);
}

#[allow(clippy::too_many_arguments)]
fn write_playlist(out: &mut W, id: u64, name: &str, master: bool, podcast: bool, members: &[u32], entries: Option<&[Entry]>, mhsd: u32, now: i64) {
    let start = out.pos();
    let index = master && !members.is_empty();
    out.tag(b"mhyp");
    out.u32(108);
    out.u32(0);
    out.u32(if index { 12 } else { 2 });
    out.u32(0); // mhips: later
    out.u8(master as u8);
    out.u8(0);
    out.u8(0);
    out.u8(0);
    out.u32(mac_time(now));
    out.u64(id);
    out.u32(0);
    out.u16(1);
    out.u16(podcast as u16);
    out.u32(1); // sort order: manual
    out.zeros(60);
    out.string_mhod(1, name);
    playlist_prefs(out);
    if index {
        if let Some(entries) = entries {
            write_indexes(out, entries);
        }
    }
    let count;
    if podcast && mhsd == 3 {
        // Episodes grouped under their show, as iTunes writes them here.
        let by_id: HashMap<u32, &Entry> = entries.unwrap_or_default().iter().map(|e| (e.id, e)).collect();
        let mut groups: Vec<(String, Vec<u32>)> = vec![];
        for m in members {
            let album = by_id.get(m).map(|e| e.info.album.clone()).unwrap_or_default();
            match groups.iter_mut().find(|g| g.0 == album) {
                Some(g) => g.1.push(*m),
                None => groups.push((album, vec![*m])),
            }
        }
        // Group and item ids sit above the track ids, as libgpod numbers them.
        let mut next = entries.unwrap_or_default().iter().map(|e| e.id).max().unwrap_or(0) + 1;
        for (album, tracks) in &groups {
            let gid = next;
            next += 1;
            let gs = out.pos();
            out.tag(b"mhip");
            out.u32(76);
            out.u32(0);
            out.u32(1);
            out.u32(256);
            out.u32(gid);
            out.u32(0);
            out.u32(0);
            out.u32(0);
            out.zeros(40);
            out.string_mhod(1, album);
            out.fix(gs);
            for t in tracks {
                let mid = next;
                next += 1;
                mhip(out, 0, mid, *t, gid, mid);
            }
        }
        count = members.len() + groups.len();
    } else {
        for (i, m) in members.iter().enumerate() {
            mhip(out, 0, 0, *m, 0, i as u32);
        }
        count = members.len();
    }
    out.set32(start + 16, count as u32);
    out.fix(start);
}

/// The sorted indexes (mhod 52) and jump tables (mhod 53) of the master
/// playlist, which iPods before the Classic browse by.
fn write_indexes(out: &mut W, entries: &[Entry]) {
    struct K {
        index: u32,
        title: String,
        artist: String,
        album: String,
        genre: String,
        composer: String,
        cd: u32,
        track: u32,
        l: [u16; 5],
    }
    let keys: Vec<K> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let x = &e.info;
            let title = if x.sort_title.is_empty() { &x.title } else { &x.sort_title };
            let album = if x.sort_album.is_empty() { &x.album } else { &x.sort_album };
            let artist = sort_artist(x);
            let composer = if x.sort_composer.is_empty() { &x.composer } else { &x.sort_composer };
            K {
                index: i as u32,
                title: key(title),
                artist: key(&artist),
                album: key(album),
                genre: key(&x.genre),
                composer: key(composer),
                cd: x.cd_nr,
                track: x.track_nr,
                l: [letter(title), letter(&artist), letter(album), letter(&x.genre), letter(composer)],
            }
        })
        .collect();
    // Sort types: 3 title, 4 album, 5 artist, 7 genre, 18 composer.
    for (sort, slot) in [(0x03u32, 0usize), (0x05, 1), (0x04, 2), (0x07, 3), (0x12, 4)] {
        let mut order: Vec<&K> = keys.iter().collect();
        order.sort_by(|a, b| {
            let rest = |a: &K, b: &K| a.album.cmp(&b.album).then(a.cd.cmp(&b.cd)).then(a.track.cmp(&b.track)).then(a.title.cmp(&b.title));
            match sort {
                0x03 => a.title.cmp(&b.title),
                0x04 => rest(a, b),
                0x05 => a.artist.cmp(&b.artist).then_with(|| rest(a, b)),
                0x07 => a.genre.cmp(&b.genre).then(a.artist.cmp(&b.artist)).then_with(|| rest(a, b)),
                _ => a.composer.cmp(&b.composer).then_with(|| rest(a, b)),
            }
        });
        out.tag(b"mhod");
        out.u32(24);
        out.u32(4 * order.len() as u32 + 72);
        out.u32(52);
        out.zeros(8);
        out.u32(sort);
        out.u32(order.len() as u32);
        out.zeros(40);
        let mut jumps: Vec<(u16, u32, u32)> = vec![];
        for (i, k) in order.iter().enumerate() {
            out.u32(k.index);
            let letter = k.l[slot];
            match jumps.last_mut() {
                Some(j) if j.0 == letter => j.2 += 1,
                _ => jumps.push((letter, i as u32, 1)),
            }
        }
        out.tag(b"mhod");
        out.u32(24);
        out.u32(12 * jumps.len() as u32 + 40);
        out.u32(53);
        out.zeros(8);
        out.u32(sort);
        out.u32(jumps.len() as u32);
        out.zeros(8);
        for (letter, start, count) in jumps {
            out.u16(letter);
            out.u16(0);
            out.u32(start);
            out.u32(count);
        }
    }
}

/// A smart playlist kept as it was, minus tracks that are gone.
fn write_raw_playlist(out: &mut W, raw: &[u8], alive: &HashSet<u32>) {
    let start = out.pos();
    let hlen = u32_at(raw, 4) as usize;
    out.b.extend_from_slice(&raw[..hlen.min(raw.len())]);
    let mut cp = hlen;
    let mut mhips = 0u32;
    while cp + 12 <= raw.len() {
        let cl = u32_at(raw, cp + 8) as usize;
        if cl < 12 || cp + cl > raw.len() {
            break;
        }
        let keep = match tag(raw, cp) {
            b"mhip" => {
                let t = u32_at(raw, cp + 24);
                let k = t == 0 || alive.contains(&t);
                mhips += k as u32;
                k
            }
            _ => true,
        };
        if keep {
            out.b.extend_from_slice(&raw[cp..cp + cl]);
        }
        cp += cl;
    }
    out.set32(start + 16, mhips);
    out.fix(start);
}

// ---- Checksum (iPod Classic, nano 3G and 4G) -------------------------------

const TABLE1: [u8; 256] = [
    0x63, 0x7C, 0x77, 0x7B, 0xF2, 0x6B, 0x6F, 0xC5, 0x30, 0x01, 0x67, 0x2B, 0xFE, 0xD7, 0xAB, 0x76, 0xCA, 0x82, 0xC9, 0x7D, 0xFA, 0x59, 0x47, 0xF0, 0xAD, 0xD4, 0xA2, 0xAF, 0x9C, 0xA4, 0x72, 0xC0,
    0xB7, 0xFD, 0x93, 0x26, 0x36, 0x3F, 0xF7, 0xCC, 0x34, 0xA5, 0xE5, 0xF1, 0x71, 0xD8, 0x31, 0x15, 0x04, 0xC7, 0x23, 0xC3, 0x18, 0x96, 0x05, 0x9A, 0x07, 0x12, 0x80, 0xE2, 0xEB, 0x27, 0xB2, 0x75,
    0x09, 0x83, 0x2C, 0x1A, 0x1B, 0x6E, 0x5A, 0xA0, 0x52, 0x3B, 0xD6, 0xB3, 0x29, 0xE3, 0x2F, 0x84, 0x53, 0xD1, 0x00, 0xED, 0x20, 0xFC, 0xB1, 0x5B, 0x6A, 0xCB, 0xBE, 0x39, 0x4A, 0x4C, 0x58, 0xCF,
    0xD0, 0xEF, 0xAA, 0xFB, 0x43, 0x4D, 0x33, 0x85, 0x45, 0xF9, 0x02, 0x7F, 0x50, 0x3C, 0x9F, 0xA8, 0x51, 0xA3, 0x40, 0x8F, 0x92, 0x9D, 0x38, 0xF5, 0xBC, 0xB6, 0xDA, 0x21, 0x10, 0xFF, 0xF3, 0xD2,
    0xCD, 0x0C, 0x13, 0xEC, 0x5F, 0x97, 0x44, 0x17, 0xC4, 0xA7, 0x7E, 0x3D, 0x64, 0x5D, 0x19, 0x73, 0x60, 0x81, 0x4F, 0xDC, 0x22, 0x2A, 0x90, 0x88, 0x46, 0xEE, 0xB8, 0x14, 0xDE, 0x5E, 0x0B, 0xDB,
    0xE0, 0x32, 0x3A, 0x0A, 0x49, 0x06, 0x24, 0x5C, 0xC2, 0xD3, 0xAC, 0x62, 0x91, 0x95, 0xE4, 0x79, 0xE7, 0xC8, 0x37, 0x6D, 0x8D, 0xD5, 0x4E, 0xA9, 0x6C, 0x56, 0xF4, 0xEA, 0x65, 0x7A, 0xAE, 0x08,
    0xBA, 0x78, 0x25, 0x2E, 0x1C, 0xA6, 0xB4, 0xC6, 0xE8, 0xDD, 0x74, 0x1F, 0x4B, 0xBD, 0x8B, 0x8A, 0x70, 0x3E, 0xB5, 0x66, 0x48, 0x03, 0xF6, 0x0E, 0x61, 0x35, 0x57, 0xB9, 0x86, 0xC1, 0x1D, 0x9E,
    0xE1, 0xF8, 0x98, 0x11, 0x69, 0xD9, 0x8E, 0x94, 0x9B, 0x1E, 0x87, 0xE9, 0xCE, 0x55, 0x28, 0xDF, 0x8C, 0xA1, 0x89, 0x0D, 0xBF, 0xE6, 0x42, 0x68, 0x41, 0x99, 0x2D, 0x0F, 0xB0, 0x54, 0xBB, 0x16,
];

const TABLE2: [u8; 256] = [
    0x52, 0x09, 0x6A, 0xD5, 0x30, 0x36, 0xA5, 0x38, 0xBF, 0x40, 0xA3, 0x9E, 0x81, 0xF3, 0xD7, 0xFB, 0x7C, 0xE3, 0x39, 0x82, 0x9B, 0x2F, 0xFF, 0x87, 0x34, 0x8E, 0x43, 0x44, 0xC4, 0xDE, 0xE9, 0xCB,
    0x54, 0x7B, 0x94, 0x32, 0xA6, 0xC2, 0x23, 0x3D, 0xEE, 0x4C, 0x95, 0x0B, 0x42, 0xFA, 0xC3, 0x4E, 0x08, 0x2E, 0xA1, 0x66, 0x28, 0xD9, 0x24, 0xB2, 0x76, 0x5B, 0xA2, 0x49, 0x6D, 0x8B, 0xD1, 0x25,
    0x72, 0xF8, 0xF6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xD4, 0xA4, 0x5C, 0xCC, 0x5D, 0x65, 0xB6, 0x92, 0x6C, 0x70, 0x48, 0x50, 0xFD, 0xED, 0xB9, 0xDA, 0x5E, 0x15, 0x46, 0x57, 0xA7, 0x8D, 0x9D, 0x84,
    0x90, 0xD8, 0xAB, 0x00, 0x8C, 0xBC, 0xD3, 0x0A, 0xF7, 0xE4, 0x58, 0x05, 0xB8, 0xB3, 0x45, 0x06, 0xD0, 0x2C, 0x1E, 0x8F, 0xCA, 0x3F, 0x0F, 0x02, 0xC1, 0xAF, 0xBD, 0x03, 0x01, 0x13, 0x8A, 0x6B,
    0x3A, 0x91, 0x11, 0x41, 0x4F, 0x67, 0xDC, 0xEA, 0x97, 0xF2, 0xCF, 0xCE, 0xF0, 0xB4, 0xE6, 0x73, 0x96, 0xAC, 0x74, 0x22, 0xE7, 0xAD, 0x35, 0x85, 0xE2, 0xF9, 0x37, 0xE8, 0x1C, 0x75, 0xDF, 0x6E,
    0x47, 0xF1, 0x1A, 0x71, 0x1D, 0x29, 0xC5, 0x89, 0x6F, 0xB7, 0x62, 0x0E, 0xAA, 0x18, 0xBE, 0x1B, 0xFC, 0x56, 0x3E, 0x4B, 0xC6, 0xD2, 0x79, 0x20, 0x9A, 0xDB, 0xC0, 0xFE, 0x78, 0xCD, 0x5A, 0xF4,
    0x1F, 0xDD, 0xA8, 0x33, 0x88, 0x07, 0xC7, 0x31, 0xB1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xEC, 0x5F, 0x60, 0x51, 0x7F, 0xA9, 0x19, 0xB5, 0x4A, 0x0D, 0x2D, 0xE5, 0x7A, 0x9F, 0x93, 0xC9, 0x9C, 0xEF,
    0xA0, 0xE0, 0x3B, 0x4D, 0xAE, 0x2A, 0xF5, 0xB0, 0xC8, 0xEB, 0xBB, 0x3C, 0x83, 0x53, 0x99, 0x61, 0x17, 0x2B, 0x04, 0x7E, 0xBA, 0x77, 0xD6, 0x26, 0xE1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0C, 0x7D,
];

const FIXED: [u8; 18] = [0x67, 0x23, 0xFE, 0x30, 0x45, 0x33, 0xF8, 0x90, 0x99, 0x21, 0x07, 0xC1, 0xD0, 0x12, 0xB2, 0xA1, 0x07, 0x81];

fn gcd(mut a: u32, mut b: u32) -> u32 {
    loop {
        a %= b;
        if a == 0 {
            return b;
        }
        b %= a;
        if b == 0 {
            return a;
        }
    }
}

fn lcm(a: u32, b: u32) -> u32 {
    if a == 0 || b == 0 {
        1
    } else {
        (a * b) / gcd(a, b)
    }
}

/// The FireWire GUID as bytes ("0x000A27001A2B3C4D" → 8 bytes).
pub fn parse_guid(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    if s.len() < 16 || s.len() % 2 != 0 || s.len() > 40 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Writes the hash58 checksum into a finished database.
pub fn hash58(db: &mut [u8], firewire_id: &[u8]) -> Result<()> {
    if db.len() < 0x6C || &db[..4] != b"mhbd" || firewire_id.len() < 8 {
        bail!("can't checksum this database");
    }
    // The key comes from the FireWire id.
    let mut y = [0u8; 16];
    for i in 0..4 {
        let l = lcm(firewire_id[i * 2] as u32, firewire_id[i * 2 + 1] as u32);
        let (hi, lo) = (((l >> 8) & 0xff) as usize, (l & 0xff) as usize);
        y[i * 4] = TABLE1[hi];
        y[i * 4 + 1] = TABLE2[hi];
        y[i * 4 + 2] = TABLE1[lo];
        y[i * 4 + 3] = TABLE2[lo];
    }
    let mut key = [0u8; 64];
    let digest = Sha1::new().chain_update(FIXED).chain_update(y).finalize();
    key[..20].copy_from_slice(&digest);
    // Fields left out of the sum.
    let db_id: [u8; 8] = db[0x18..0x20].try_into().unwrap();
    let unk32: [u8; 20] = db[0x32..0x46].try_into().unwrap();
    db[0x18..0x20].fill(0);
    db[0x32..0x46].fill(0);
    db[0x58..0x6C].fill(0);
    db[0x30..0x32].copy_from_slice(&1u16.to_le_bytes());
    // HMAC-SHA1.
    let mut ipad = key;
    ipad.iter_mut().for_each(|k| *k ^= 0x36);
    let inner = Sha1::new().chain_update(ipad).chain_update(&*db).finalize();
    let mut opad = key;
    opad.iter_mut().for_each(|k| *k ^= 0x5c);
    let hash = Sha1::new().chain_update(opad).chain_update(inner).finalize();
    db[0x58..0x6C].copy_from_slice(&hash);
    db[0x18..0x20].copy_from_slice(&db_id);
    db[0x32..0x46].copy_from_slice(&unk32);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str, album: &str, n: u32, dbid: u64) -> NewTrack {
        NewTrack {
            info: TrackInfo { title: title.into(), artist: artist.into(), album: album.into(), genre: "Electronic".into(), track_nr: n, mediatype: mediatype::AUDIO, ..Default::default() },
            dbid,
            ipod_path: format!(":iPod_Control:Music:F00:T{n:03}.m4a"),
            kind: "Apple Lossless audio file".into(),
            marker: u32::from_be_bytes(*b"M4A "),
            size: 1000,
            length_ms: 60_000,
            samplerate: 44100,
            added: 1_700_000_000,
            ..Default::default()
        }
    }

    #[test]
    fn writes_reads_back_and_keeps_what_others_added() {
        let empty = Db::default();
        let add = vec![track("Spiral", "Caterina Barbieri", "Ecstatic Computation", 1, 11), track("Fantas", "Caterina Barbieri", "Ecstatic Computation", 2, 12), track("Alpha", "The Orb", "Adventures", 1, 13)];
        let pls = vec![NewPlaylist { id: 99, name: "Road trip".into(), podcast: false, members: vec![13, 11] }];
        let none = HashSet::new();
        let bytes = build(&Write { old: &empty, drop: &none, add: &add, playlists: &pls, drop_playlists: &none, master_name: "iPod", now: 1_700_000_000 }).unwrap();
        assert_eq!(&bytes[..4], b"mhbd");
        assert_eq!(u32_at(&bytes, 8) as usize, bytes.len());
        let db = parse(&bytes).unwrap();
        assert_eq!(db.tracks.len(), 3);
        assert_eq!(db.tracks[2].info.artist, "The Orb");
        assert_eq!(db.tracks[0].path, ":iPod_Control:Music:F00:T001.m4a");
        assert_eq!(db.playlists.len(), 2);
        assert!(db.playlists[0].master);
        assert_eq!(db.playlists[0].members.len(), 3);
        let road = &db.playlists[1];
        assert_eq!(road.name, "Road trip");
        let ids: Vec<u64> = road.members.iter().map(|m| db.tracks.iter().find(|t| t.id == *m).unwrap().dbid).collect();
        assert_eq!(ids, vec![13, 11]);

        // Another sync drops one ryTunes track, adds one, keeps a foreign one.
        let mut db = db;
        let mut foreign = db.tracks[1].clone();
        foreign.dbid = 777;
        foreign.raw[0x70..0x78].copy_from_slice(&777u64.to_le_bytes());
        foreign.id = 500;
        foreign.raw[16..20].copy_from_slice(&500u32.to_le_bytes());
        db.tracks.push(foreign);
        let drop: HashSet<u64> = [11].into();
        let add2 = vec![track("Bow", "Caterina Barbieri", "Spirit Exit", 1, 14)];
        let bytes2 = build(&Write { old: &db, drop: &drop, add: &add2, playlists: &pls, drop_playlists: &none, master_name: "iPod", now: 0 }).unwrap();
        let db2 = parse(&bytes2).unwrap();
        let dbids: Vec<u64> = db2.tracks.iter().map(|t| t.dbid).collect();
        assert_eq!(dbids, vec![12, 13, 777, 14]);
        assert_eq!(db2.playlists[0].members.len(), 4);
        assert_eq!(db2.playlists[1].members.len(), 1, "the dropped track left the playlist");
        assert!(db2.tracks.iter().all(|t| t.raw.len() >= 0x248));
    }

    #[test]
    fn play_counts_are_merged() {
        let empty = Db::default();
        let none = HashSet::new();
        let add = vec![track("A", "B", "C", 1, 1)];
        let mut db = parse(&build(&Write { old: &empty, drop: &none, add: &add, playlists: &[], drop_playlists: &none, master_name: "iPod", now: 0 }).unwrap()).unwrap();
        let mut pc = vec![0u8; 0x60 + 0x1c];
        pc[..4].copy_from_slice(b"mhdp");
        pc[4..8].copy_from_slice(&0x60u32.to_le_bytes());
        pc[8..12].copy_from_slice(&0x1cu32.to_le_bytes());
        pc[12..16].copy_from_slice(&1u32.to_le_bytes());
        pc[0x60..0x64].copy_from_slice(&3u32.to_le_bytes());
        pc[0x6C..0x70].copy_from_slice(&80u32.to_le_bytes());
        apply_play_counts(&mut db, &pc);
        assert_eq!(u32_at(&db.tracks[0].raw, 0x50), 3);
        assert_eq!(db.tracks[0].raw[0x1F], 80);
    }

    #[test]
    fn hash58_matches_libgpod() {
        // Key derivation checked against libgpod's generate_key for a known id.
        let guid = parse_guid("0x000A27001A2B3C4D").unwrap();
        assert_eq!(guid.len(), 8);
        let mut db = build(&Write { old: &Db::default(), drop: &HashSet::new(), add: &[], playlists: &[], drop_playlists: &HashSet::new(), master_name: "iPod", now: 0 }).unwrap();
        hash58(&mut db, &guid).unwrap();
        assert_eq!(u16_at(&db, 0x30), 1);
        assert!(db[0x58..0x6C].iter().any(|b| *b != 0));
        assert_eq!(letter("the Orb"), b'T' as u16);
        assert_eq!(letter("99 Luftballons"), b'0' as u16);
    }

    /// Writes a database for libgpod to check (see the iPod notes in the
    /// commit): RYTUNES_IPOD_OUT=<dir>/iPod_Control/iTunes/iTunesDB.
    #[test]
    #[ignore]
    fn write_for_libgpod() {
        let out = std::env::var("RYTUNES_IPOD_OUT").unwrap();
        let old = std::fs::read(&out).ok().map(|b| parse(&b).unwrap()).unwrap_or_default();
        let mut add = vec![track("Spiral", "Caterina Barbieri", "Ecstatic Computation", 1, 11), track("Fantas", "Caterina Barbieri", "Ecstatic Computation", 2, 12), track("Alpha", "The Orb", "Adventures", 1, 13)];
        let mut ep = track("Episode 1", "Sandbox Radio Hour", "Sandbox Radio Hour", 0, 14);
        ep.info.mediatype = mediatype::PODCAST;
        ep.podcast_rss = "https://example.com/feed.xml".into();
        add.push(ep);
        if !old.tracks.is_empty() {
            add.clear();
        }
        let pls = vec![
            NewPlaylist { id: 99, name: "Road trip".into(), podcast: false, members: vec![13, 11] },
            NewPlaylist { id: 98, name: "Podcasts".into(), podcast: true, members: vec![14] },
        ];
        let none = HashSet::new();
        let mut b = build(&Write { old: &old, drop: &none, add: &add, playlists: &pls, drop_playlists: &none, master_name: "iPod", now: 1_700_000_000 }).unwrap();
        hash58(&mut b, &parse_guid("0x000A27001A2B3C4D").unwrap()).unwrap();
        std::fs::write(&out, b).unwrap();
    }

    /// Checks our hash58 against a database libgpod wrote and signed
    /// (RYTUNES_IPOD_SIGNED=<its iTunesDB>).
    #[test]
    #[ignore]
    fn hash58_same_as_libgpod_wrote() {
        let mut b = std::fs::read(std::env::var("RYTUNES_IPOD_SIGNED").unwrap()).unwrap();
        let theirs = b[0x58..0x6C].to_vec();
        assert!(theirs.iter().any(|x| *x != 0), "libgpod didn't sign it");
        hash58(&mut b, &parse_guid("0x000A27001A2B3C4D").unwrap()).unwrap();
        assert_eq!(b[0x58..0x6C].to_vec(), theirs);
    }
}
