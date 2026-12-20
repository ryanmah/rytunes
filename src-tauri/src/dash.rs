//! Segmented (DASH) audio from addons: an initialization segment plus media
//! segments of fragmented MP4. FLAC inside MP4 (Tidal's lossless and hi-res)
//! is unwrapped into a plain .flac file: the `dfLa` box holds FLAC's metadata
//! blocks and each `mdat` holds whole FLAC frames, so the file is "fLaC", the
//! metadata, then every frame in order. The total sample count (often zero in
//! a fragmented file) is filled in from the fragments' sample durations so
//! players know the length and can seek.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

use anyhow::{anyhow, bail, Result};

/// Each box at the top of `data`: (type, payload).
fn boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 8 <= data.len() {
        let mut size = u32::from_be_bytes(data[i..i + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = data[i + 4..i + 8].try_into().unwrap();
        let mut head = 8;
        if size == 1 {
            if i + 16 > data.len() {
                break;
            }
            size = u64::from_be_bytes(data[i + 8..i + 16].try_into().unwrap()) as usize;
            head = 16;
        } else if size == 0 {
            size = data.len() - i;
        }
        if size < head || i + size > data.len() {
            break;
        }
        out.push((kind, &data[i + head..i + size]));
        i += size;
    }
    out
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).into_iter().find(|(k, _)| k == kind).map(|(_, p)| p)
}

fn path<'a>(data: &'a [u8], kinds: &[&[u8; 4]]) -> Option<&'a [u8]> {
    kinds.iter().try_fold(data, |d, k| child(d, k))
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_be_bytes(s.try_into().unwrap()))
}

/// What the initialization segment says about the FLAC stream.
pub struct Init {
    /// FLAC metadata blocks, as in a .flac file after "fLaC".
    pub metadata: Vec<u8>,
    pub timescale: u32,
    pub sample_rate: u32,
    /// From `trex`, used when a fragment gives no durations of its own.
    pub default_duration: u32,
}

pub fn parse_init(data: &[u8]) -> Result<Init> {
    let moov = child(data, b"moov").ok_or_else(|| anyhow!("no moov box"))?;
    let trak = child(moov, b"trak").ok_or_else(|| anyhow!("no trak box"))?;
    let mdhd = path(trak, &[b"mdia", b"mdhd"]).ok_or_else(|| anyhow!("no mdhd box"))?;
    let timescale = match mdhd.first() {
        Some(1) => be32(mdhd, 20),
        _ => be32(mdhd, 12),
    }
    .ok_or_else(|| anyhow!("bad mdhd box"))?;
    let stsd = path(trak, &[b"mdia", b"minf", b"stbl", b"stsd"]).ok_or_else(|| anyhow!("no stsd box"))?;
    // stsd: version/flags, entry count, then sample entries.
    let entry = boxes(stsd.get(8..).unwrap_or_default());
    let (kind, flac) = entry.first().ok_or_else(|| anyhow!("no sample entry"))?;
    if kind != b"fLaC" {
        bail!("not FLAC audio ({})", String::from_utf8_lossy(kind));
    }
    // An audio sample entry has 28 bytes of fields before its child boxes.
    let dfla = child(flac.get(28..).unwrap_or_default(), b"dfLa").ok_or_else(|| anyhow!("no dfLa box"))?;
    let metadata = dfla.get(4..).unwrap_or_default().to_vec();
    // STREAMINFO is first: its 18th–20th bytes hold the sample rate (20 bits).
    if metadata.len() < 4 + 34 || metadata[0] & 0x7f != 0 {
        bail!("no FLAC STREAMINFO");
    }
    let si = &metadata[4..];
    let sample_rate = (u32::from(si[10]) << 12) | (u32::from(si[11]) << 4) | (u32::from(si[12]) >> 4);
    let default_duration = path(moov, &[b"mvex", b"trex"]).and_then(|t| be32(t, 12)).unwrap_or(0);
    Ok(Init { metadata, timescale, sample_rate, default_duration })
}

/// The FLAC frames in a media segment, and how many ticks they last.
pub fn parse_media(data: &[u8], init: &Init) -> (Vec<u8>, u64) {
    let mut frames = Vec::new();
    let mut ticks = 0u64;
    for (kind, payload) in boxes(data) {
        match &kind {
            b"mdat" => frames.extend_from_slice(payload),
            b"moof" => {
                for (k, traf) in boxes(payload) {
                    if &k != b"traf" {
                        continue;
                    }
                    let mut default = init.default_duration;
                    if let Some(tfhd) = child(traf, b"tfhd") {
                        let flags = be32(tfhd, 0).unwrap_or(0) & 0xff_ffff;
                        let mut at = 8; // version/flags, track id
                        if flags & 0x01 != 0 {
                            at += 8;
                        }
                        if flags & 0x02 != 0 {
                            at += 4;
                        }
                        if flags & 0x08 != 0 {
                            default = be32(tfhd, at).unwrap_or(default);
                        }
                    }
                    for (k, trun) in boxes(traf) {
                        if &k != b"trun" {
                            continue;
                        }
                        let flags = be32(trun, 0).unwrap_or(0) & 0xff_ffff;
                        let count = be32(trun, 4).unwrap_or(0) as usize;
                        let mut at = 8;
                        if flags & 0x01 != 0 {
                            at += 4;
                        }
                        if flags & 0x04 != 0 {
                            at += 4;
                        }
                        if flags & 0x100 == 0 {
                            ticks += default as u64 * count as u64;
                            continue;
                        }
                        let per = 4 * [0x100, 0x200, 0x400, 0x800].iter().filter(|f| flags & **f != 0).count();
                        for n in 0..count {
                            ticks += be32(trun, at + n * per).unwrap_or(0) as u64;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    (frames, ticks)
}

/// Rebuilds the metadata so it ends in a (empty) Vorbis comment block and
/// padding: a fragmented file's metadata is often just STREAMINFO flagged as
/// the last block, and tag writers then add tags that readers never see.
fn with_tag_room(metadata: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(metadata.len() + 8192);
    let mut has_comments = false;
    let mut i = 0;
    while i + 4 <= metadata.len() {
        let kind = metadata[i] & 0x7f;
        let len = u32::from_be_bytes([0, metadata[i + 1], metadata[i + 2], metadata[i + 3]]) as usize;
        let Some(body) = metadata.get(i + 4..i + 4 + len) else { break };
        let last = metadata[i] & 0x80 != 0;
        // Old padding is dropped; fresh padding goes at the end.
        if kind != 1 {
            has_comments |= kind == 4;
            out.push(kind);
            out.extend_from_slice(&metadata[i + 1..i + 4]);
            out.extend_from_slice(body);
        }
        i += 4 + len;
        if last {
            break;
        }
    }
    if !has_comments {
        let vendor = b"ryTunes";
        let mut body = (vendor.len() as u32).to_le_bytes().to_vec();
        body.extend_from_slice(vendor);
        body.extend_from_slice(&0u32.to_le_bytes());
        out.push(4);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
        out.extend_from_slice(&body);
    }
    const PAD: usize = 8192;
    out.push(0x80 | 1);
    out.extend_from_slice(&(PAD as u32).to_be_bytes()[1..]);
    out.extend(std::iter::repeat(0).take(PAD));
    out
}

/// Sets STREAMINFO's total-sample count (36 bits) when it's missing.
fn set_total_samples(metadata: &mut [u8], total: u64) {
    let si = &mut metadata[4..4 + 34];
    let current = (u64::from(si[13] & 0x0f) << 32) | u64::from(u32::from_be_bytes(si[14..18].try_into().unwrap()));
    if current != 0 || total == 0 || total >= 1 << 36 {
        return;
    }
    si[13] = (si[13] & 0xf0) | ((total >> 32) as u8 & 0x0f);
    si[14..18].copy_from_slice(&(total as u32).to_be_bytes());
}

fn allowed(url: &str) -> bool {
    url.starts_with("https://") || (cfg!(debug_assertions) && url.starts_with("http://127.0.0.1:"))
}

/// Downloads `urls` (initialization segment first) a few at a time and writes
/// the FLAC inside them to `out`.
/// `progress` gets the percentage of segments fetched.
pub fn fetch_flac(urls: &[String], headers: &HashMap<String, String>, out: &Path, progress: &(dyn Fn(u8) + Sync)) -> Result<()> {
    if urls.len() < 2 {
        bail!("no audio segments");
    }
    if let Some(bad) = urls.iter().find(|u| !allowed(u)) {
        bail!("won't fetch {bad}");
    }
    let client = reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(120)).build()?;
    let get = |url: &str| -> Result<Vec<u8>> {
        let mut last = None;
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(500 * attempt));
            }
            let mut req = client.get(url);
            for (k, v) in headers {
                req = req.header(k, v);
            }
            match req.send().and_then(|r| r.error_for_status()).and_then(|r| r.bytes()) {
                Ok(b) => return Ok(b.to_vec()),
                Err(e) => last = Some(e),
            }
        }
        Err(anyhow!("segment download failed: {}", last.map(|e| e.to_string()).unwrap_or_default()))
    };
    let init = parse_init(&get(&urls[0])?)?;
    // Four segments at a time, kept in order.
    let media = &urls[1..];
    let mut parts: Vec<Option<(Vec<u8>, u64)>> = vec![None; media.len()];
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4.min(media.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= media.len() {
                    break;
                }
                let r = get(&media[i]).map(|b| parse_media(&b, &init));
                let failed = r.is_err();
                let n = {
                    let mut all = results.lock().unwrap();
                    all.push((i, r));
                    all.len()
                };
                progress((n * 100 / media.len()).min(99) as u8);
                if failed {
                    next.store(media.len(), std::sync::atomic::Ordering::Relaxed);
                }
            });
        }
    });
    for (i, r) in results.into_inner().unwrap() {
        parts[i] = Some(r?);
    }
    let ticks: u64 = parts.iter().flatten().map(|(_, t)| *t).sum();
    let mut metadata = init.metadata.clone();
    if init.timescale > 0 && init.sample_rate > 0 {
        set_total_samples(&mut metadata, ticks * init.sample_rate as u64 / init.timescale as u64);
    }
    let tmp = out.with_extension("part");
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        f.write_all(b"fLaC")?;
        f.write_all(&with_tag_room(&metadata))?;
        for (i, p) in parts.into_iter().enumerate() {
            let (frames, _) = p.ok_or_else(|| anyhow!("segment {} is missing", i + 1))?;
            f.write_all(&frames)?;
        }
        f.flush()?;
    }
    std::fs::rename(&tmp, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tests/fixtures/dash: a FLAC sine (2 s, 48 kHz, 24-bit) split by
    /// ffmpeg's DASH muxer into init.mp4 and seg-1…n.m4s.
    #[test]
    fn unwraps_flac_from_dash_segments() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dash");
        let init = parse_init(&std::fs::read(dir.join("init.mp4")).unwrap()).unwrap();
        assert_eq!(init.sample_rate, 48000);
        let mut segs: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "m4s")).collect();
        segs.sort_by_key(|p| p.file_stem().unwrap().to_string_lossy().trim_start_matches("seg-").parse::<u32>().unwrap());
        assert!(segs.len() >= 2);
        let mut flac = b"fLaC".to_vec();
        let mut meta = init.metadata.clone();
        let mut ticks = 0;
        let mut frames = Vec::new();
        for s in &segs {
            let (f, t) = parse_media(&std::fs::read(s).unwrap(), &init);
            frames.extend(f);
            ticks += t;
        }
        set_total_samples(&mut meta, ticks * init.sample_rate as u64 / init.timescale as u64);
        flac.extend(with_tag_room(&meta));
        flac.extend(frames);
        let out = std::env::temp_dir().join("rytunes-dash-test.flac");
        std::fs::write(&out, &flac).unwrap();
        // Tags written afterwards can be read back.
        let set = crate::cleanup::TagSet { title: Some("Xtal".into()), artist: Some("Aphex Twin".into()), album: Some("Selected Ambient Works".into()), track_no: Some(1), ..Default::default() };
        crate::cleanup::write_tags(&out, &set).unwrap();
        {
            use lofty::prelude::*;
            let tagged = lofty::read_from_path(&out).unwrap();
            let tag = tagged.primary_tag().unwrap();
            assert_eq!(tag.title().as_deref(), Some("Xtal"));
            assert_eq!(tag.album().as_deref(), Some("Selected Ambient Works"));
        }
        // Decodes all the way through, and is 2 seconds long.
        use symphonia::core::{formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};
        let mss = MediaSourceStream::new(Box::new(std::fs::File::open(&out).unwrap()), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("flac");
        let probed = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()).unwrap();
        let mut format = probed.format;
        let track = format.default_track().unwrap().clone();
        assert_eq!(track.codec_params.n_frames, Some(96000));
        let mut dec = symphonia::default::get_codecs().make(&track.codec_params, &Default::default()).unwrap();
        let mut samples = 0u64;
        while let Ok(p) = format.next_packet() {
            samples += dec.decode(&p).unwrap().frames() as u64;
        }
        assert_eq!(samples, 96000);
    }
}
