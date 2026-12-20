//! Audio the iPod's own software can't play (FLAC, Ogg, Opus, hi-res) becomes
//! Apple Lossless in an .m4a, which every click-wheel iPod plays. MP3, AAC,
//! ALAC, WAV and AIFF up to 48 kHz go across as they are.
//!
//! The iPod reads titles and artists from its database, not the file, so the
//! .m4a written here carries only the audio.

use std::path::Path;

use alac_encoder::{AlacEncoder, FormatDescription, DEFAULT_FRAMES_PER_PACKET};
use anyhow::{anyhow, bail, Result};
use rodio::Source;

/// What an encoded file needs in the database.
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub length_ms: u32,
    pub sample_rate: u32,
    pub bitrate_kbps: u32,
}

/// Whether the iPod plays this file as it is.
pub fn plays_natively(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "mp3" | "wav" | "aif" | "aiff" => true,
        // AAC or ALAC; Opus-in-MP4 and other rarities get converted.
        "m4a" | "m4b" | "mp4" => sample_rate_of(path).is_some_and(|r| r <= 48_000) && !crate::opus::is_opus(path),
        _ => false,
    }
}

fn sample_rate_of(path: &Path) -> Option<u32> {
    let f = std::fs::File::open(path).ok()?;
    rodio::Decoder::try_from(f).ok().map(|d| d.sample_rate())
}

/// Decodes any file ryTunes plays and encodes it as 16-bit ALAC (44.1 or
/// 48 kHz for hi-res sources).
pub fn to_alac(path: &Path) -> Result<Encoded> {
    let (channels, rate, samples): (u16, u32, Box<dyn Iterator<Item = f32>>) = if crate::opus::is_opus(path) {
        let s = crate::opus::OpusSource::open(path).map_err(|e| anyhow!(e))?;
        (s.channels(), s.sample_rate(), Box::new(s))
    } else {
        let f = std::fs::File::open(path)?;
        let d = rodio::Decoder::try_from(f).map_err(|e| anyhow!("can't decode it: {e}"))?;
        (d.channels(), d.sample_rate(), Box::new(d))
    };
    if channels == 0 || channels > 2 {
        bail!("only mono and stereo audio can go on an iPod");
    }
    // 88.2/176.4 kHz → 44.1, 96/192 → 48, by averaging (a simple low-pass).
    let factor = match rate {
        r if r <= 48_000 => 1,
        r if r % 44_100 == 0 || r % 48_000 == 0 => (r / if r % 44_100 == 0 { 44_100 } else { 48_000 }) as usize,
        _ => bail!("{rate} Hz audio can't go on an iPod"),
    };
    let out_rate = rate / factor as u32;
    let ch = channels as usize;
    let to_i16 = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;

    let input = FormatDescription::pcm::<i16>(out_rate as f64, ch as u32);
    let output = FormatDescription::alac(out_rate as f64, DEFAULT_FRAMES_PER_PACKET, ch as u32);
    let mut enc = AlacEncoder::new(&output);
    let mut packet = vec![0u8; output.max_packet_size()];
    let frame_bytes = 2 * ch;
    let mut pcm: Vec<u8> = Vec::with_capacity(DEFAULT_FRAMES_PER_PACKET as usize * frame_bytes);
    let mut packets: Vec<u8> = vec![];
    let mut sizes: Vec<u32> = vec![];
    let mut frames_total: u64 = 0;
    let mut last_frames = 0u32;
    let mut acc = vec![0f32; ch];
    let mut n_in = 0usize;
    let mut frame = vec![0f32; ch];
    let mut fi = 0usize;

    let mut flush = |pcm: &mut Vec<u8>, packets: &mut Vec<u8>, sizes: &mut Vec<u32>, last: &mut u32| {
        if pcm.is_empty() {
            return;
        }
        let n = enc.encode(&input, pcm, &mut packet);
        packets.extend_from_slice(&packet[..n]);
        sizes.push(n as u32);
        *last = (pcm.len() / frame_bytes) as u32;
        pcm.clear();
    };
    for s in samples {
        frame[fi] = s;
        fi += 1;
        if fi < ch {
            continue;
        }
        fi = 0;
        for c in 0..ch {
            acc[c] += frame[c];
        }
        n_in += 1;
        if n_in < factor {
            continue;
        }
        for c in 0..ch {
            pcm.extend_from_slice(&to_i16(acc[c] / factor as f32).to_le_bytes());
            acc[c] = 0.0;
        }
        n_in = 0;
        frames_total += 1;
        if pcm.len() == DEFAULT_FRAMES_PER_PACKET as usize * frame_bytes {
            flush(&mut pcm, &mut packets, &mut sizes, &mut last_frames);
        }
    }
    flush(&mut pcm, &mut packets, &mut sizes, &mut last_frames);
    if frames_total == 0 {
        bail!("there's no audio in it");
    }
    let cookie = enc.magic_cookie();
    let bytes = mp4(&packets, &sizes, last_frames, frames_total, out_rate, ch as u16, &cookie);
    let length_ms = (frames_total * 1000 / out_rate as u64) as u32;
    Ok(Encoded {
        bitrate_kbps: if length_ms > 0 { (packets.len() as u64 * 8 / length_ms as u64) as u32 } else { 0 },
        bytes,
        length_ms,
        sample_rate: out_rate,
    })
}


/// One MP4 box: size, type, body.
fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(body.len() + 8);
    b.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
    b.extend_from_slice(kind);
    b.extend_from_slice(body);
    b
}

fn full(kind: &[u8; 4], version_flags: u32, body: &[u8]) -> Vec<u8> {
    let mut b = version_flags.to_be_bytes().to_vec();
    b.extend_from_slice(body);
    boxed(kind, &b)
}

fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

/// A one-track .m4a holding ALAC packets in a single chunk.
fn mp4(data: &[u8], sizes: &[u32], last_frames: u32, frames: u64, rate: u32, channels: u16, cookie: &[u8]) -> Vec<u8> {
    let be32 = |v: u32| v.to_be_bytes().to_vec();
    let be16 = |v: u16| v.to_be_bytes().to_vec();
    let dur = frames.min(u32::MAX as u64) as u32;
    let ftyp = boxed(b"ftyp", &cat(&[b"M4A ".to_vec(), be32(0), b"M4A mp42isom".to_vec(), vec![0; 4]]));
    let matrix: Vec<u8> = [0x10000u32, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000].iter().flat_map(|v| v.to_be_bytes()).collect();
    let mvhd = full(b"mvhd", 0, &cat(&[be32(0), be32(0), be32(rate), be32(dur), be32(0x10000), be16(0x100), vec![0; 10], matrix.clone(), vec![0; 24], be32(2)]));
    let tkhd = full(b"tkhd", 7, &cat(&[be32(0), be32(0), be32(1), be32(0), be32(dur), vec![0; 8], be16(0), be16(0), be16(0x100), be16(0), matrix, be32(0), be32(0)]));
    let mdhd = full(b"mdhd", 0, &cat(&[be32(0), be32(0), be32(rate), be32(dur), be16(0x55C4), be16(0)]));
    let hdlr = full(b"hdlr", 0, &cat(&[be32(0), b"soun".to_vec(), vec![0; 12], b"SoundHandler\0".to_vec()]));
    let smhd = full(b"smhd", 0, &[0; 4]);
    let dinf = boxed(b"dinf", &full(b"dref", 0, &cat(&[be32(1), full(b"url ", 1, &[])])));
    let alac_cfg = full(b"alac", 0, cookie);
    let entry = boxed(
        b"alac",
        &cat(&[vec![0; 6], be16(1), vec![0; 8], be16(channels), be16(16), be16(0), be16(0), be32(rate << 16), alac_cfg]),
    );
    let stsd = full(b"stsd", 0, &cat(&[be32(1), entry]));
    let n = sizes.len() as u32;
    let full_frames = DEFAULT_FRAMES_PER_PACKET;
    let stts_entries: Vec<(u32, u32)> = if last_frames == full_frames || n == 1 {
        vec![(n, if n == 1 { last_frames } else { full_frames })]
    } else {
        vec![(n - 1, full_frames), (1, last_frames)]
    };
    let stts = full(b"stts", 0, &cat(&[be32(stts_entries.len() as u32), stts_entries.iter().flat_map(|(c, d)| [c.to_be_bytes(), d.to_be_bytes()].concat()).collect()]));
    let stsc = full(b"stsc", 0, &cat(&[be32(1), be32(1), be32(n), be32(1)]));
    let stsz = full(b"stsz", 0, &cat(&[be32(0), be32(n), sizes.iter().flat_map(|s| s.to_be_bytes()).collect()]));
    // The chunk offset depends on the moov's size, which doesn't depend on it.
    let build = |offset: u32| {
        let stco = full(b"stco", 0, &cat(&[be32(1), be32(offset)]));
        let stbl = boxed(b"stbl", &cat(&[stsd.clone(), stts.clone(), stsc.clone(), stsz.clone(), stco]));
        let minf = boxed(b"minf", &cat(&[smhd.clone(), dinf.clone(), stbl]));
        let mdia = boxed(b"mdia", &cat(&[mdhd.clone(), hdlr.clone(), minf]));
        let trak = boxed(b"trak", &cat(&[tkhd.clone(), mdia]));
        boxed(b"moov", &cat(&[mvhd.clone(), trak]))
    };
    let moov_len = build(0).len();
    let offset = (ftyp.len() + moov_len + 8) as u32;
    let moov = build(offset);
    let mut out = Vec::with_capacity(offset as usize + data.len());
    out.extend_from_slice(&ftyp);
    out.extend_from_slice(&moov);
    out.extend_from_slice(&(data.len() as u32 + 8).to_be_bytes());
    out.extend_from_slice(b"mdat");
    out.extend_from_slice(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flac_becomes_alac_that_plays_back() {
        let flac = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ipod/sine96k.flac");
        assert!(!plays_natively(&flac));
        let e = to_alac(&flac).unwrap();
        assert_eq!(e.sample_rate, 48_000, "96 kHz comes down to 48");
        assert!((1450..1550).contains(&e.length_ms), "{}", e.length_ms);
        let out = std::env::temp_dir().join("rytunes-alac-test.m4a");
        std::fs::write(&out, &e.bytes).unwrap();
        let d = rodio::Decoder::try_from(std::fs::File::open(&out).unwrap()).unwrap();
        assert_eq!(d.sample_rate(), 48_000);
        assert_eq!(d.channels(), 2);
        let samples: Vec<f32> = d.collect();
        assert_eq!(samples.len(), 2 * 72_000);
        // A 440 Hz sine survives: loud, and crossing zero ~880 times a second.
        let peak = samples.iter().step_by(2).fold(0f32, |m, v| m.max(v.abs()));
        let crossings = samples.iter().step_by(2).collect::<Vec<_>>().windows(2).filter(|w| (*w[0] < 0.0) != (*w[1] < 0.0)).count();
        assert!(peak > 0.05, "peak {peak}");
        assert!((1250..1400).contains(&crossings), "crossings {crossings}");
    }
}
