//! Opus decoding (v0.4) for symphonia, which demuxes Ogg Opus but has no Opus
//! decoder. The decoder is `rusty-opus`, a pure-Rust implementation (no C
//! library, no build tools beyond cargo).
//!
//! - **Channels.** Mono and stereo (channel mapping family 0: practically
//!   every music file). Surround files (family 1) are refused: rusty-opus
//!   1.0.2's multistream decoder produced noise on a 5.1 test file that
//!   libopus decodes cleanly.
//! - **Pre-skip.** The first `pre_skip` samples (OpusHead) are encoder
//!   priming and are dropped. Symphonia's Ogg reader counts packet
//!   timestamps from the start of the stream including them, so the samples
//!   of a packet before timestamp `pre_skip` are trimmed; the end padding is
//!   trimmed through the packet's `trim_end` (gapless reading). A stream
//!   shorter than one Ogg page gets no usable timestamps from symphonia and
//!   keeps up to ~14 ms of priming and padding.
//! - **Output gain.** The header's gain (OpusHead, Q7.8 dB) is applied, as RFC
//!   7845 requires. `R128_*` tags are relative to the audio with it applied.
//! - **Seeking** is done by the caller with 80 ms of pre-roll (see
//!   [`PRE_ROLL_MS`]), as RFC 7845 recommends, so the decoder has converged
//!   by the seek target.

use symphonia::core::audio::{AsAudioBufferRef, AudioBuffer, AudioBufferRef, Channels, Signal, SignalSpec};
use symphonia::core::codecs::{
    CodecDescriptor, CodecParameters, CodecRegistry, Decoder, DecoderOptions, FinalizeResult, CODEC_TYPE_OPUS,
};
use symphonia::core::errors::{decode_error, unsupported_error, Result};
use symphonia::core::formats::Packet;
use symphonia::core::support_codec;

/// Decode this much audio before a seek target (RFC 7845 §4.6).
pub const PRE_ROLL_MS: u64 = 80;

/// Opus always decodes at 48 kHz here (the Ogg time base).
const RATE: u32 = 48_000;
/// The longest Opus packet: 120 ms.
const MAX_FRAME: usize = 5760;

pub struct OpusDecoder {
    params: CodecParameters,
    inner: rusty_opus::OpusDecoder,
    channels: usize,
    pre_skip: u64,
    /// The header's output gain, linear.
    gain: f32,
    pcm: Vec<f32>,
    buf: AudioBuffer<f32>,
}

/// (channels, pre-skip, channel mapping family) from an OpusHead packet.
fn parse_head(extra: &[u8]) -> Option<(usize, u16, u8)> {
    if extra.len() < 19 || &extra[..8] != b"OpusHead" {
        return None;
    }
    Some((extra[9] as usize, u16::from_le_bytes([extra[10], extra[11]]), extra[18]))
}

/// The output gain of a valid OpusHead packet, linear.
fn head_gain(extra: &[u8]) -> f32 {
    let q78 = i16::from_le_bytes([extra[16], extra[17]]);
    10f32.powf(f32::from(q78) / 256.0 / 20.0)
}

impl Decoder for OpusDecoder {
    fn try_new(params: &CodecParameters, _options: &DecoderOptions) -> Result<Self> {
        let Some((extra, (channels, pre_skip, family))) = params.extra_data.as_deref().and_then(|e| Some((e, parse_head(e)?))) else {
            return unsupported_error("this Opus file has no valid header (OpusHead)");
        };
        if family != 0 || !(1..=2).contains(&channels) {
            return unsupported_error("surround Opus files (more than two channels) can't be played yet");
        }
        let Ok(inner) = rusty_opus::OpusDecoder::new(RATE as i32, channels) else {
            return unsupported_error("the Opus decoder couldn't be set up");
        };
        let layout = if channels == 1 { Channels::FRONT_LEFT } else { Channels::FRONT_LEFT | Channels::FRONT_RIGHT };
        Ok(Self {
            params: params.clone(),
            inner,
            channels,
            pre_skip: u64::from(pre_skip),
            gain: head_gain(extra),
            pcm: vec![0.0; MAX_FRAME * channels],
            buf: AudioBuffer::new(MAX_FRAME as u64, SignalSpec::new(RATE, layout)),
        })
    }

    fn supported_codecs() -> &'static [CodecDescriptor] {
        &[support_codec!(CODEC_TYPE_OPUS, "opus", "Opus")]
    }

    fn reset(&mut self) {
        // rusty-opus has no reset: a fresh decoder is cheap.
        if let Ok(inner) = rusty_opus::OpusDecoder::new(RATE as i32, self.channels) {
            self.inner = inner;
        }
    }

    fn codec_params(&self) -> &CodecParameters {
        &self.params
    }

    fn decode(&mut self, packet: &Packet) -> Result<AudioBufferRef<'_>> {
        let n = match self.inner.decode(&packet.data, MAX_FRAME, &mut self.pcm) {
            Ok(n) => n.min(MAX_FRAME),
            Err(_) => return decode_error("Opus: invalid packet"),
        };
        self.buf.clear();
        self.buf.render_reserved(Some(n));
        for c in 0..self.channels {
            for (i, v) in self.buf.chan_mut(c).iter_mut().enumerate() {
                *v = self.pcm[i * self.channels + c] * self.gain;
            }
        }
        // Encoder priming, unless the reader already trims the start.
        let priming = if packet.trim_start > 0 { 0 } else { self.pre_skip.saturating_sub(packet.ts()) };
        let start = (u64::from(packet.trim_start) + priming).min(n as u64) as usize;
        let end = (packet.trim_end as usize).min(n - start);
        self.buf.trim(start, end);
        Ok(self.buf.as_audio_buffer_ref())
    }

    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }

    fn last_decoded(&self) -> AudioBufferRef<'_> {
        self.buf.as_audio_buffer_ref()
    }
}

/// Symphonia's codecs plus Opus.
pub fn codecs() -> &'static CodecRegistry {
    static REGISTRY: std::sync::OnceLock<CodecRegistry> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_all::<OpusDecoder>();
        registry
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opus_head_is_parsed() {
        let head = b"OpusHead\x01\x02\x38\x01\x80\xbb\x00\x00\x00\x00\x00";
        assert_eq!(parse_head(head), Some((2, 312, 0)));
        assert_eq!(parse_head(b"OpusTags"), None);
    }

    #[test]
    fn output_gain_comes_from_the_header() {
        let mut head = b"OpusHead\x01\x02\x38\x01\x80\xbb\x00\x00\x00\x00\x00".to_vec();
        assert_eq!(head_gain(&head), 1.0);
        // -6 dB in Q7.8.
        head[16..18].copy_from_slice(&(-6i16 * 256).to_le_bytes());
        assert!((head_gain(&head) - 0.501).abs() < 0.001);
    }

    #[test]
    fn surround_is_refused() {
        let mut head = b"OpusHead\x01\x06\x38\x01\x80\xbb\x00\x00\x00\x00\x01".to_vec();
        head.extend([4, 2, 0, 4, 1, 2, 3, 5]);
        let mut params = CodecParameters::new();
        params.for_codec(CODEC_TYPE_OPUS).with_extra_data(head.into_boxed_slice());
        let err = codecs().make(&params, &DecoderOptions::default()).err().expect("refused");
        assert!(err.to_string().contains("surround"), "{err}");
    }
}
