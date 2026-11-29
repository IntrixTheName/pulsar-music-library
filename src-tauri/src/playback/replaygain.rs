//! ReplayGain: per-track volume leveling from tags.
//!
//! The engine computes one linear factor per track when it opens the track and
//! applies it to that track's decoded samples (not to the shared output
//! volume), so a gapless transition switches gain exactly at the boundary.
//!
//! Tags read (native keys, case-insensitive; MP4 freeform keys by their name):
//! `REPLAYGAIN_TRACK_GAIN`/`_PEAK`, `REPLAYGAIN_ALBUM_GAIN`/`_PEAK`, and for
//! Opus `R128_TRACK_GAIN`/`R128_ALBUM_GAIN` (Q7.8 fixed point dB relative to
//! −23 LUFS, so +5 dB brings them to the ReplayGain reference level).

use crate::config::{ReplayGainConfig, ReplayGainMode};

/// Gain applied to one track's samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackGain {
    pub factor: f32,
    /// Hard-limit samples to ±1.0 (prevent clipping without a peak tag).
    pub limit: bool,
}

impl TrackGain {
    pub const UNITY: Self = Self { factor: 1.0, limit: false };

    pub fn apply(&self, samples: &mut [f32]) {
        if self.limit {
            for s in samples {
                *s = (*s * self.factor).clamp(-1.0, 1.0);
            }
        } else if self.factor != 1.0 {
            for s in samples {
                *s *= self.factor;
            }
        }
    }
}

/// ReplayGain values found in a track's tags.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GainTags {
    pub track_gain: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain: Option<f32>,
    pub album_peak: Option<f32>,
}

/// "-6.54 dB" / "+1.2" / "-6.54dB" → dB.
fn parse_db(value: &str) -> Option<f32> {
    let v = value.trim();
    let v = v
        .strip_suffix("dB")
        .or_else(|| v.strip_suffix("DB"))
        .or_else(|| v.strip_suffix("db"))
        .unwrap_or(v)
        .trim();
    v.parse::<f32>().ok().filter(|g| g.is_finite() && g.abs() < 64.0)
}

fn parse_peak(value: &str) -> Option<f32> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|p| p.is_finite() && *p > 0.0)
}

/// Opus R128 gain: Q7.8 dB relative to −23 LUFS → ReplayGain dB (−18 LUFS).
fn parse_r128(value: &str) -> Option<f32> {
    value
        .trim()
        .parse::<i32>()
        .ok()
        .map(|q| q as f32 / 256.0 + 5.0)
}

impl GainTags {
    /// From (upper-case native key, value) pairs (see `db::get_replaygain_tags`).
    pub fn from_tags(tags: &[(String, String)]) -> Self {
        let mut out = Self::default();
        let mut r128_track = None;
        let mut r128_album = None;
        for (key, value) in tags {
            // MP4 freeform keys: "----:COM.APPLE.ITUNES:REPLAYGAIN_TRACK_GAIN".
            let name = key.rsplit(':').next().unwrap_or(key);
            match name {
                "REPLAYGAIN_TRACK_GAIN" => out.track_gain = out.track_gain.or(parse_db(value)),
                "REPLAYGAIN_TRACK_PEAK" => out.track_peak = out.track_peak.or(parse_peak(value)),
                "REPLAYGAIN_ALBUM_GAIN" => out.album_gain = out.album_gain.or(parse_db(value)),
                "REPLAYGAIN_ALBUM_PEAK" => out.album_peak = out.album_peak.or(parse_peak(value)),
                "R128_TRACK_GAIN" => r128_track = r128_track.or(parse_r128(value)),
                "R128_ALBUM_GAIN" => r128_album = r128_album.or(parse_r128(value)),
                _ => {}
            }
        }
        out.track_gain = out.track_gain.or(r128_track);
        out.album_gain = out.album_gain.or(r128_album);
        out
    }
}

/// The gain for a track. `album` selects album gain (falling back to track
/// gain, and vice versa); the engine decides it from the mode (see
/// [`wants_album_gain`]).
pub fn compute(config: &ReplayGainConfig, tags: &GainTags, album: bool) -> TrackGain {
    if config.mode == ReplayGainMode::Off {
        return TrackGain::UNITY;
    }
    let track = tags.track_gain.map(|g| (g, tags.track_peak));
    let album_pair = tags.album_gain.map(|g| (g, tags.album_peak));
    let chosen = if album { album_pair.or(track) } else { track.or(album_pair) };
    let (db, peak) = match chosen {
        Some((gain, peak)) => (gain + config.preamp_db, peak),
        None => (config.untagged_db, None),
    };
    let mut factor = 10f32.powf(db / 20.0);
    let mut limit = false;
    if config.prevent_clipping {
        match peak {
            Some(p) if p * factor > 1.0 => factor = 1.0 / p,
            Some(_) => {}
            None => limit = true,
        }
    }
    if !factor.is_finite() || factor <= 0.0 {
        return TrackGain::UNITY;
    }
    TrackGain { factor, limit }
}

/// Whether the mode calls for album gain. `single_album_queue`: the whole
/// queue is two or more tracks of one album (Auto mode). Album gain leaves a
/// track off the reference level by the gap between its album and track gains,
/// so tracks of different albums only match when each uses its track gain.
pub fn wants_album_gain(mode: ReplayGainMode, single_album_queue: bool) -> bool {
    match mode {
        ReplayGainMode::Album => true,
        ReplayGainMode::Auto => single_album_queue,
        ReplayGainMode::Track | ReplayGainMode::Off => false,
    }
}

/// Whether `ids` are two or more tracks of one album. A track without an album
/// makes it false, and the first track of another album ends the walk early.
pub fn is_single_album<K: PartialEq, E>(
    ids: &[i64],
    mut identity: impl FnMut(i64) -> Result<Option<K>, E>,
) -> Result<bool, E> {
    let [first, rest @ ..] = ids else { return Ok(false) };
    if rest.is_empty() {
        return Ok(false);
    }
    let Some(album) = identity(*first)? else { return Ok(false) };
    for id in rest {
        if identity(*id)?.as_ref() != Some(&album) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> GainTags {
        GainTags::from_tags(
            &pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<Vec<_>>(),
        )
    }

    fn cfg(mode: ReplayGainMode) -> ReplayGainConfig {
        ReplayGainConfig { mode, ..Default::default() }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn parses_common_spellings() {
        let t = tags(&[
            ("REPLAYGAIN_TRACK_GAIN", "-6.02 dB"),
            ("REPLAYGAIN_TRACK_PEAK", "0.988"),
            ("----:COM.APPLE.ITUNES:REPLAYGAIN_ALBUM_GAIN", "+1.5dB"),
            ("REPLAYGAIN_ALBUM_PEAK", "nonsense"),
        ]);
        assert_eq!(t.track_gain, Some(-6.02));
        assert_eq!(t.track_peak, Some(0.988));
        assert_eq!(t.album_gain, Some(1.5));
        assert_eq!(t.album_peak, None);
    }

    #[test]
    fn r128_is_converted_to_the_replaygain_reference() {
        // -2560 / 256 = -10 dB at -23 LUFS → -5 dB at the ReplayGain level.
        let t = tags(&[("R128_TRACK_GAIN", "-2560")]);
        assert_eq!(t.track_gain, Some(-5.0));
        // Proper ReplayGain tags win.
        let t = tags(&[("R128_TRACK_GAIN", "0"), ("REPLAYGAIN_TRACK_GAIN", "-1 dB")]);
        assert_eq!(t.track_gain, Some(-1.0));
    }

    #[test]
    fn track_and_album_gain_fall_back_to_each_other() {
        let t = tags(&[("REPLAYGAIN_TRACK_GAIN", "-6.0206 dB"), ("REPLAYGAIN_ALBUM_GAIN", "-12.0412 dB")]);
        let c = ReplayGainConfig { prevent_clipping: false, ..cfg(ReplayGainMode::Track) };
        assert!(close(compute(&c, &t, false).factor, 0.5));
        assert!(close(compute(&c, &t, true).factor, 0.25));

        let only_track = tags(&[("REPLAYGAIN_TRACK_GAIN", "-6.0206 dB")]);
        assert!(close(compute(&c, &only_track, true).factor, 0.5));
    }

    #[test]
    fn off_and_untagged() {
        let t = tags(&[("REPLAYGAIN_TRACK_GAIN", "-6 dB")]);
        assert_eq!(compute(&cfg(ReplayGainMode::Off), &t, false), TrackGain::UNITY);

        let c = ReplayGainConfig { untagged_db: -6.0206, preamp_db: 10.0, ..cfg(ReplayGainMode::Track) };
        let g = compute(&c, &GainTags::default(), false);
        // Pre-amp applies to tagged tracks only; no peak → limiter on.
        assert!(close(g.factor, 0.5));
        assert!(g.limit);
    }

    #[test]
    fn clipping_prevention_uses_the_peak() {
        let t = tags(&[("REPLAYGAIN_TRACK_GAIN", "+6.0206 dB"), ("REPLAYGAIN_TRACK_PEAK", "0.8")]);
        let g = compute(&cfg(ReplayGainMode::Track), &t, false);
        assert!(close(g.factor, 1.25));
        assert!(!g.limit);

        let off = ReplayGainConfig { prevent_clipping: false, ..cfg(ReplayGainMode::Track) };
        assert!(close(compute(&off, &t, false).factor, 2.0));
    }

    #[test]
    fn auto_mode_picks_album_gain_for_a_single_album_queue() {
        assert!(wants_album_gain(ReplayGainMode::Auto, true));
        assert!(!wants_album_gain(ReplayGainMode::Auto, false));
        assert!(wants_album_gain(ReplayGainMode::Album, false));
        assert!(!wants_album_gain(ReplayGainMode::Track, true));
    }

    #[test]
    fn single_album_needs_two_tracks_of_the_same_album() {
        let album = |id: i64| -> Result<Option<i64>, ()> { Ok(if id == 0 { None } else { Some(id / 10) }) };
        assert_eq!(is_single_album(&[11, 12, 13], album), Ok(true));
        assert_eq!(is_single_album(&[11, 12, 21], album), Ok(false), "a playlist across albums");
        assert_eq!(is_single_album(&[11], album), Ok(false), "one track has no album to keep together");
        assert_eq!(is_single_album(&[], album), Ok(false));
        assert_eq!(is_single_album(&[0, 11], album), Ok(false));
        assert_eq!(is_single_album(&[11, 0], album), Ok(false));
    }

    #[test]
    fn apply_scales_and_limits() {
        let mut s = [0.5, -0.9, 0.2];
        TrackGain { factor: 2.0, limit: true }.apply(&mut s);
        assert_eq!(s, [1.0, -1.0, 0.4]);
        let mut s = [0.5];
        TrackGain { factor: 0.5, limit: false }.apply(&mut s);
        assert_eq!(s, [0.25]);
    }
}
