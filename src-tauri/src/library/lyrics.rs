//! Lyrics as structured data (v0.4, `library.getLyrics`).
//!
//! The scanner stores unsynchronized lyrics as written (`USLT`, `LYRICS`,
//! `©lyr`…) and synchronized lyrics (`SYLT`) as LRC text. Either can carry
//! LRC timestamps: some taggers write LRC into the plain lyrics field, so
//! [`parse_lrc`] finds timed lines in any of them.

use serde::{Deserialize, Serialize};

/// One timed line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
    /// A section break follows this line: a blank line in LRC text, a trailing
    /// line break on a `SYLT` entry. Only on lines with text, never on the last.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub break_after: bool,
}

/// `[mm:ss]`, `[mm:ss.x]`, `[mm:ss.xx]`, `[mm:ss.xxx]` or `[mm:ss:xx]` → ms.
fn parse_stamp(stamp: &str) -> Option<u64> {
    let (min, rest) = stamp.split_once(':')?;
    let min: u64 = min.trim().parse().ok()?;
    let (sec, frac) = match rest.find(['.', ':']) {
        Some(i) => (&rest[..i], &rest[i + 1..]),
        None => (rest, ""),
    };
    let sec: u64 = sec.trim().parse().ok()?;
    if sec >= 60 || !frac.chars().all(|c| c.is_ascii_digit()) || frac.len() > 3 {
        return None;
    }
    let frac_ms = match frac.len() {
        0 => 0,
        1 => frac.parse::<u64>().ok()? * 100,
        2 => frac.parse::<u64>().ok()? * 10,
        _ => frac.parse::<u64>().ok()?,
    };
    Some(min * 60_000 + sec * 1000 + frac_ms)
}

/// The timed lines of LRC text, sorted by time, or `None` when the text isn't
/// LRC (fewer than half of its lines carry a timestamp). A line with several
/// stamps (`[00:12.00][01:30.00]Chorus`) appears once per stamp; metadata tags
/// (`[ar:…]`) are skipped and `[offset:±ms]` is applied. A blank line after a
/// timed line marks a section break on it.
pub fn parse_lrc(text: &str) -> Option<Vec<LyricLine>> {
    let mut lines: Vec<(u64, String, bool)> = Vec::new();
    // The entries of the last line read, when it was timed and had text.
    let mut last_timed = 0..0;
    let mut offset: i64 = 0;
    let mut plain = 0usize;
    let mut timed = 0usize;
    for raw in text.lines() {
        let mut rest = raw.trim();
        if rest.is_empty() {
            lines[last_timed.clone()].iter_mut().for_each(|l| l.2 = true);
            continue;
        }
        last_timed = 0..0;
        let mut stamps = Vec::new();
        let mut metadata = false;
        while let Some(body) = rest.strip_prefix('[') {
            let Some(end) = body.find(']') else { break };
            let tag = &body[..end];
            if let Some(ms) = parse_stamp(tag) {
                stamps.push(ms);
            } else if let Some((key, value)) = tag.split_once(':') {
                if key.trim().eq_ignore_ascii_case("offset") {
                    offset = value.trim().trim_start_matches('+').parse().unwrap_or(0);
                }
                metadata = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphabetic());
                if !metadata {
                    break;
                }
            } else {
                break;
            }
            rest = body[end + 1..].trim_start();
        }
        if stamps.is_empty() {
            if !metadata {
                plain += 1;
            }
            continue;
        }
        timed += 1;
        let start = lines.len();
        for ms in stamps {
            lines.push((ms, rest.trim_end().to_string(), false));
        }
        if !rest.is_empty() {
            last_timed = start..lines.len();
        }
    }
    if timed == 0 || timed < plain {
        return None;
    }
    // A positive offset shows the lyrics sooner.
    let mut out: Vec<LyricLine> = lines
        .into_iter()
        .map(|(ms, text, break_after)| LyricLine { time_ms: (ms as i64 - offset).max(0) as u64, text, break_after })
        .collect();
    out.sort_by_key(|l| l.time_ms);
    if let Some(last) = out.last_mut() {
        last.break_after = false;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(time_ms: u64, text: &str) -> LyricLine {
        LyricLine { time_ms, text: text.into(), break_after: false }
    }

    fn breaks(lines: &[LyricLine]) -> Vec<&str> {
        lines.iter().filter(|l| l.break_after).map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn parses_lrc_lines_stamps_and_offset() {
        let lrc = "[ar:Someone]\n[ti:Song]\n[00:01.50]One\n[00:03]Two\n\n[00:10.123][00:02.00]Again\n[00:12.00]";
        assert_eq!(
            parse_lrc(lrc).unwrap(),
            vec![line(1500, "One"), line(2000, "Again"), LyricLine { break_after: true, ..line(3000, "Two") }, line(10123, "Again"), line(12000, "")]
        );
        let shifted = parse_lrc("[offset:+500]\n[00:01.00]A\n[00:00.20]B").unwrap();
        assert_eq!(shifted, vec![line(0, "B"), line(500, "A")]);
    }

    #[test]
    fn blank_lines_are_section_breaks() {
        let lrc = "[00:01.00]One\n[00:02.00]Two\n\n\n[00:03.00]Three\n[00:04.00]\n\n[00:05.00]Last\n\n";
        let lines = parse_lrc(lrc).unwrap();
        assert_eq!(lines.len(), 5);
        // Not on a bare stamp (it is already a gap), nor at the end.
        assert_eq!(breaks(&lines), vec!["Two"]);

        // A repeated line carries the break to each of its places, in time order.
        let lines = parse_lrc("[00:30.00][00:01.00]Chorus\n\n[00:10.00]Verse\n[00:40.00]End").unwrap();
        assert_eq!(lines.iter().map(|l| l.break_after).collect::<Vec<_>>(), vec![true, false, true, false]);

        // Metadata between sections doesn't take a break.
        assert!(breaks(&parse_lrc("[ar:Someone]\n\n[00:01.00]One\n[00:02.00]Two").unwrap()).is_empty());
    }

    #[test]
    fn plain_text_is_not_lrc() {
        assert_eq!(parse_lrc("Just some words\nand more words"), None);
        assert_eq!(parse_lrc("[Chorus]\nLa la la\nLa la"), None);
        assert_eq!(parse_lrc(""), None);
        // Mostly plain text with one stamp-like line isn't LRC either.
        assert_eq!(parse_lrc("Verse\nmore\n[00:01.00]x\nlast"), None);
    }
}
