//! Opus playback. rodio's decoder only knows Symphonia's built-in codecs,
//! and Symphonia has no Opus decoder, so Opus files (`.opus`, Opus in
//! `.ogg`/`.webm`/`.mka`) play through this source instead: Symphonia
//! demuxes, libopus decodes.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CodecRegistry, Decoder, DecoderOptions, CODEC_TYPE_OPUS};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use symphonia_adapter_libopus::OpusDecoder;

fn registry() -> &'static CodecRegistry {
    static R: std::sync::OnceLock<CodecRegistry> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        let mut r = CodecRegistry::new();
        r.register_all::<OpusDecoder>();
        r
    })
}

fn probe(path: &Path) -> Result<Box<dyn FormatReader>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let fmt = FormatOptions { enable_gapless: true, ..Default::default() };
    symphonia::default::get_probe()
        .format(&hint, mss, &fmt, &MetadataOptions::default())
        .map(|p| p.format)
        .map_err(|e| e.to_string())
}

/// Whether the file's audio is Opus (cheap: reads only the headers).
pub fn is_opus(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !["opus", "ogg", "oga", "webm", "mka", "mkv"].contains(&ext.as_str()) {
        return false;
    }
    probe(path).is_ok_and(|f| f.default_track().is_some_and(|t| t.codec_params.codec == CODEC_TYPE_OPUS))
}

pub struct OpusSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    channels: u16,
    rate: u32,
    duration: Option<Duration>,
    buf: Vec<f32>,
    pos: usize,
}

impl OpusSource {
    pub fn open(path: &Path) -> Result<Self, String> {
        let format = probe(path)?;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec == CODEC_TYPE_OPUS)
            .ok_or("No Opus audio in this file")?;
        let params = track.codec_params.clone();
        let track_id = track.id;
        let decoder = registry().make(&params, &DecoderOptions::default()).map_err(|e| e.to_string())?;
        let rate = params.sample_rate.unwrap_or(48_000);
        let duration = params.n_frames.map(|n| Duration::from_secs_f64(n as f64 / rate as f64));
        let channels = params.channels.map_or(2, |c| c.count() as u16);
        let mut s = Self { format, decoder, track_id, channels, rate, duration, buf: vec![], pos: 0 };
        s.refill();
        Ok(s)
    }

    /// Decodes the next packet into `buf`. Returns false at the end.
    fn refill(&mut self) -> bool {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(Error::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(_) => return false,
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(audio) => {
                    let spec = *audio.spec();
                    if audio.frames() == 0 {
                        continue;
                    }
                    self.channels = spec.channels.count() as u16;
                    self.rate = spec.rate;
                    let mut sb = SampleBuffer::<f32>::new(audio.capacity() as u64, spec);
                    sb.copy_interleaved_ref(audio);
                    self.buf.clear();
                    self.buf.extend_from_slice(sb.samples());
                    self.pos = 0;
                    if !self.buf.is_empty() {
                        return true;
                    }
                }
                // A damaged packet: skip it rather than stopping the song.
                Err(Error::DecodeError(_)) => continue,
                Err(_) => return false,
            }
        }
    }
}

impl Iterator for OpusSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.pos >= self.buf.len() && !self.refill() {
            return None;
        }
        let s = self.buf[self.pos];
        self.pos += 1;
        // Decode ahead: rodio reads a span length of 0 as the end of the song.
        if self.pos >= self.buf.len() && !self.refill() {
            self.buf.clear();
            self.pos = 0;
        }
        Some(s)
    }
}

impl rodio::Source for OpusSource {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.buf.len() - self.pos)
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        let time = Time::new(pos.as_secs(), pos.subsec_nanos() as f64 / 1e9);
        self.format
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track_id) })
            .map_err(|e| rodio::source::SeekError::Other(Box::new(e)))?;
        self.decoder.reset();
        self.buf.clear();
        self.pos = 0;
        self.refill();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
    }

    #[test]
    fn plays_and_seeks_opus() {
        for name in ["sine.opus", "sine.webm"] {
            let p = fixture(name);
            assert!(is_opus(&p), "{name} is recognised as Opus");
            let mut s = OpusSource::open(&p).unwrap();
            assert_eq!((s.channels(), s.sample_rate()), (2, 48_000));
            // A 440 Hz tone: not silence.
            let first: Vec<f32> = s.by_ref().take(48_000).collect();
            let peak = first.iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.05, "{name} decodes to sound: {} samples, peak {peak}", first.len());
            // rodio treats a span length of 0 as the end of the song.
            for _ in 0..20_000 {
                assert_ne!(s.current_span_len(), Some(0), "{name}: span ended early");
                s.next();
            }
            s.try_seek(Duration::from_secs(2)).unwrap();
            let rest = s.count();
            // About one second (x2 channels) left after seeking to 2s of 3s.
            assert!((80_000..=112_000).contains(&rest), "{name}: {rest} samples after seeking to 2s");
        }
        assert!(!is_opus(&fixture("missing.mp3")));
    }

    #[test]
    fn survives_rodio_resampling() {
        let s = OpusSource::open(&fixture("sine.opus")).unwrap();
        let u = rodio::source::UniformSourceIterator::new(s, 2, 44_100);
        let n = u.count();
        // 3 s of stereo at 44.1 kHz.
        assert!(n > 250_000, "only {n} samples came through");
    }
}
