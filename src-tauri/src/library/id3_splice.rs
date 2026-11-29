//! Byte-preserving edits of one `TXXX` frame, of the lyrics frames
//! (`USLT`/`SYLT`, v0.4), or of any set of frames ([`replace_frames`], v0.4:
//! the Tag Editor's standard fields), in an ID3v2.3/2.4 tag.
//!
//! lofty rewrites a whole ID3v2 tag when saving it: every text frame is
//! re-encoded, frames are reordered, padding is reset, and frames it couldn't
//! parse are dropped. For writes that must not touch anything else (favorites,
//! see `tag_writer`), this module edits the raw tag instead: every other frame
//! is copied byte for byte, only `TXXX` frames with the target description are
//! removed, and the new frame is appended. The tag keeps its size when the new
//! frame fits in the existing padding.
//!
//! Tags this can't edit exactly are refused rather than approximated:
//! ID3v2.2, tag-level unsynchronisation, extended headers (they may carry a
//! CRC of the frames), footers, frames that overrun the tag, and `TXXX` frames
//! that are compressed or encrypted (their description can't be read).

/// Padding added when a tag has to grow, so later edits fit in place.
pub const GROWTH_PADDING: usize = 1024;

/// Largest tag size an ID3v2 header can express (28-bit syncsafe integer).
const MAX_TAG_SIZE: usize = (1 << 28) - 1;

/// A parsed ID3v2 header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// 3 or 4.
    pub major: u8,
    /// Tag size excluding the 10-byte header (frames + padding).
    pub size: usize,
}

/// Parse and check the 10-byte header at the start of `bytes`.
pub fn parse_header(bytes: &[u8]) -> Result<Header, String> {
    if bytes.len() < 10 || &bytes[..3] != b"ID3" {
        return Err("no ID3v2 header".into());
    }
    let major = bytes[3];
    let flags = bytes[5];
    match major {
        3 | 4 => {}
        2 => return Err("ID3v2.2 tags can't be edited".into()),
        v => return Err(format!("unknown ID3v2 version 2.{v}")),
    }
    if flags & 0x80 != 0 {
        return Err("the tag uses unsynchronisation, which Pulsar doesn't edit".into());
    }
    if flags & 0x40 != 0 {
        return Err("the tag has an extended header, which Pulsar doesn't edit".into());
    }
    if major == 4 && flags & 0x10 != 0 {
        return Err("the tag has a footer, which Pulsar doesn't edit".into());
    }
    let size = syncsafe(&bytes[6..10]).ok_or("the tag size is malformed")?;
    Ok(Header { major, size })
}

fn syncsafe(b: &[u8]) -> Option<usize> {
    if b.iter().any(|&x| x & 0x80 != 0) {
        return None;
    }
    Some(b.iter().fold(0usize, |acc, &x| (acc << 7) | x as usize))
}

fn to_syncsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7f) as u8,
        ((n >> 14) & 0x7f) as u8,
        ((n >> 7) & 0x7f) as u8,
        (n & 0x7f) as u8,
    ]
}

/// One frame, header included, as it appears in the tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFrame<'a> {
    pub id: &'a [u8],
    pub flags: [u8; 2],
    pub body: &'a [u8],
    /// Header + body.
    pub bytes: &'a [u8],
}

/// Split a complete tag (header included) into its frames. Parsing must end
/// exactly at the padding (a zero byte) or the end of the tag, otherwise the
/// tag is refused: a size misread would make any edit unsafe.
pub fn parse_frames(tag: &[u8]) -> Result<(Header, Vec<RawFrame<'_>>), String> {
    let header = parse_header(tag)?;
    let end = 10 + header.size;
    if tag.len() < end {
        return Err("the tag is truncated".into());
    }
    let mut frames = Vec::new();
    let mut pos = 10;
    while pos < end && tag[pos] != 0 {
        if pos + 10 > end {
            return Err("a frame header overruns the tag".into());
        }
        let id = &tag[pos..pos + 4];
        if !id.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
            return Err(format!("unreadable frame at byte {pos}"));
        }
        let size_bytes = &tag[pos + 4..pos + 8];
        let size = if header.major == 4 {
            syncsafe(size_bytes).ok_or_else(|| {
                format!("frame {} has a non-standard size", String::from_utf8_lossy(id))
            })?
        } else {
            u32::from_be_bytes([size_bytes[0], size_bytes[1], size_bytes[2], size_bytes[3]]) as usize
        };
        let body_start = pos + 10;
        let body_end = body_start
            .checked_add(size)
            .filter(|&e| e <= end)
            .ok_or_else(|| format!("frame {} overruns the tag", String::from_utf8_lossy(id)))?;
        frames.push(RawFrame {
            id,
            flags: [tag[pos + 8], tag[pos + 9]],
            body: &tag[body_start..body_end],
            bytes: &tag[pos..body_end],
        });
        pos = body_end;
    }
    Ok((header, frames))
}

/// Whether a frame's body is stored as-is (not compressed, encrypted or
/// unsynchronised), so its content can be read.
pub fn body_is_plain(major: u8, flags: [u8; 2]) -> bool {
    match major {
        3 => flags[1] & 0xc0 == 0,  // compression, encryption
        _ => flags[1] & 0x0e == 0,  // compression, encryption, unsynchronisation
    }
}

/// The description of a `TXXX` frame body.
pub fn txxx_description(body: &[u8]) -> Option<String> {
    let (&encoding, rest) = body.split_first()?;
    let (text, _) = split_terminated(encoding, rest)?;
    decode(encoding, text)
}

/// Split `data` at the first terminator for `encoding`; returns (text, rest).
fn split_terminated(encoding: u8, data: &[u8]) -> Option<(&[u8], &[u8])> {
    match encoding {
        0 | 3 => {
            let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
            Some((&data[..end], data.get(end + 1..).unwrap_or(&[])))
        }
        1 | 2 => {
            let mut i = 0;
            while i + 1 < data.len() {
                if data[i] == 0 && data[i + 1] == 0 {
                    return Some((&data[..i], &data[i + 2..]));
                }
                i += 2;
            }
            Some((data, &[]))
        }
        _ => None,
    }
}

fn decode(encoding: u8, text: &[u8]) -> Option<String> {
    match encoding {
        0 => Some(text.iter().map(|&b| b as char).collect()),
        3 => String::from_utf8(text.to_vec()).ok(),
        1 | 2 => {
            let (big_endian, text) = match text {
                [0xfe, 0xff, rest @ ..] => (true, rest),
                [0xff, 0xfe, rest @ ..] => (false, rest),
                _ => (encoding == 2, text),
            };
            let units: Vec<u16> = text
                .chunks_exact(2)
                .map(|c| if big_endian { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
                .collect();
            String::from_utf16(&units).ok()
        }
        _ => None,
    }
}

/// The readable content of a text-like frame (the Tag Editor's Detail view).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameContent {
    /// `T???`: the values of a text frame.
    Text(Vec<String>),
    /// `TXXX`: a description and its values.
    User { description: String, values: Vec<String> },
    /// `COMM`, `USLT`: language, description, text.
    Described { language: String, description: String, text: String },
    /// `W???`, `WXXX`.
    Url { description: Option<String>, url: String },
}

/// One decoded string split into its NUL-separated values. A UTF-16 value may
/// repeat the byte-order mark.
fn split_values(text: &str) -> Vec<String> {
    let mut values: Vec<String> = text.split('\0').map(|v| v.trim_start_matches('\u{feff}').to_string()).collect();
    if values.len() > 1 && values.last().is_some_and(String::is_empty) {
        values.pop();
    }
    values
}

/// Decode a text-like frame's plain body. `None`: not a text-like frame (or its
/// text can't be decoded), so only its id and size can be shown.
pub fn read_text_frame(id: &[u8], body: &[u8]) -> Option<FrameContent> {
    match id {
        b"TXXX" => {
            let (&encoding, rest) = body.split_first()?;
            let (description, value) = split_terminated(encoding, rest)?;
            Some(FrameContent::User { description: decode(encoding, description)?, values: split_values(&decode(encoding, value)?) })
        }
        b"WXXX" => {
            let (&encoding, rest) = body.split_first()?;
            let (description, url) = split_terminated(encoding, rest)?;
            Some(FrameContent::Url { description: Some(decode(encoding, description)?), url: decode(0, url)?.trim_end_matches('\0').to_string() })
        }
        b"COMM" | b"USLT" => {
            let (&encoding, rest) = body.split_first()?;
            let language = rest.get(..3)?.iter().map(|&b| if b.is_ascii_graphic() { b as char } else { ' ' }).collect::<String>();
            let (description, text) = split_terminated(encoding, rest.get(3..)?)?;
            Some(FrameContent::Described {
                language: language.trim().to_string(),
                description: decode(encoding, description)?,
                text: decode(encoding, text)?.trim_end_matches('\0').to_string(),
            })
        }
        [b'T', ..] => {
            let (&encoding, rest) = body.split_first()?;
            Some(FrameContent::Text(split_values(&decode(encoding, rest)?)))
        }
        [b'W', ..] => Some(FrameContent::Url { description: None, url: decode(0, body)?.trim_end_matches('\0').to_string() }),
        _ => None,
    }
}

/// Encode `text` with `encoding`, including the BOM for UTF-16 (1).
fn encode(encoding: u8, text: &str, out: &mut Vec<u8>) {
    match encoding {
        0 => out.extend(text.chars().map(|c| c as u8)),
        1 => {
            out.extend([0xff, 0xfe]);
            out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        }
        2 => out.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
        _ => out.extend(text.as_bytes()),
    }
}

/// The text encoding for a new frame: the one the tag's text frames already
/// use when it can represent the text, else UTF-16 (v2.3) / UTF-8 (v2.4).
fn pick_encoding(major: u8, frames: &[RawFrame<'_>], text: &str) -> u8 {
    let latin1 = text.chars().all(|c| (c as u32) <= 0xff);
    let existing = frames
        .iter()
        .filter(|f| f.id[0] == b'T' && body_is_plain(major, f.flags))
        .find_map(|f| f.body.first().copied());
    match (major, existing) {
        (_, Some(0)) if latin1 => 0,
        (3, _) => 1,
        (_, Some(e @ 1..=3)) => e,
        _ => 3,
    }
}

/// A complete `TXXX` frame (header + body). Several values are stored as one
/// string separated by NUL, the ID3v2.4 multi-value convention (which the
/// scanner also splits ID3v2.3 values on).
pub fn txxx_frame(major: u8, encoding: u8, description: &str, values: &[String]) -> Vec<u8> {
    let mut body = vec![encoding];
    encode(encoding, description, &mut body);
    terminate(encoding, &mut body);
    encode(encoding, &values.join("\0"), &mut body);
    frame_bytes(major, b"TXXX", &body)
}

fn terminate(encoding: u8, out: &mut Vec<u8>) {
    out.extend(if matches!(encoding, 1 | 2) { &[0u8, 0][..] } else { &[0u8][..] });
}

/// Header (no flags) + body.
fn frame_bytes(major: u8, id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut frame = id.to_vec();
    if major == 4 {
        frame.extend(to_syncsafe(body.len()));
    } else {
        frame.extend((body.len() as u32).to_be_bytes());
    }
    frame.extend([0, 0]);
    frame.extend(body);
    frame
}

/// A tag with the same header as `old` (or a new v2.4 header) around
/// `frames_bytes`: the old size when they fit in it, else grown with padding.
fn rebuild(old: Option<&[u8]>, size: usize, frames_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let size = if frames_bytes.len() <= size { size } else { frames_bytes.len() + GROWTH_PADDING };
    if size > MAX_TAG_SIZE {
        return Err("the tag would be too large".into());
    }
    let mut out = Vec::with_capacity(10 + size);
    match old {
        Some(tag) => out.extend(&tag[..6]), // "ID3", version, flags
        None => out.extend(b"ID3\x04\x00\x00"),
    }
    out.extend(to_syncsafe(size));
    out.extend(frames_bytes);
    out.resize(10 + size, 0);
    Ok(out)
}

/// Result of [`set_txxx`].
#[derive(Debug)]
pub struct Edited {
    /// The complete new tag (header + frames + padding). Same size as the old
    /// tag when the new frame fit in its padding.
    pub tag: Vec<u8>,
}

/// Replace the `TXXX` frame(s) described `name` (ASCII case-insensitive) with
/// one holding `values`, or remove them when `values` is empty. `tag` is the
/// complete old tag. Every other frame is kept byte for byte, in order.
pub fn set_txxx(tag: &[u8], name: &str, values: &[String]) -> Result<Edited, String> {
    let (header, frames) = parse_frames(tag)?;
    let mut kept: Vec<&RawFrame<'_>> = Vec::with_capacity(frames.len());
    // Keep the spelling of an existing description, so only the value changes.
    let mut description: Option<String> = None;
    for frame in &frames {
        if frame.id == b"TXXX" {
            if !body_is_plain(header.major, frame.flags) {
                return Err("a TXXX frame is compressed or encrypted, so it can't be checked".into());
            }
            let desc = txxx_description(frame.body).ok_or("a TXXX frame is malformed")?;
            if desc.eq_ignore_ascii_case(name) {
                description.get_or_insert(desc);
                continue;
            }
        }
        kept.push(frame);
    }

    let mut frames_bytes: Vec<u8> = kept.iter().flat_map(|f| f.bytes.iter().copied()).collect();
    if !values.is_empty() {
        let description = description.as_deref().unwrap_or(name);
        let text = format!("{description}{}", values.join(""));
        let encoding = pick_encoding(header.major, &frames, &text);
        frames_bytes.extend(txxx_frame(header.major, encoding, description, values));
    }
    let out = rebuild(Some(tag), header.size, &frames_bytes)?;

    // Self-check: the other frames came through unchanged and in order.
    let (_, new_frames) = parse_frames(&out)?;
    let others: Vec<&[u8]> = new_frames
        .iter()
        .filter(|f| {
            f.id != b"TXXX"
                || !txxx_description(f.body).is_some_and(|d| d.eq_ignore_ascii_case(name))
        })
        .map(|f| f.bytes)
        .collect();
    let expected: Vec<&[u8]> = kept.iter().map(|f| f.bytes).collect();
    if others != expected {
        return Err("internal check failed: other frames would change".into());
    }
    Ok(Edited { tag: out })
}

/// The text encoding for new frames holding `text` (see `pick_encoding`).
pub fn encoding_for(major: u8, frames: &[RawFrame<'_>], text: &str) -> u8 {
    pick_encoding(major, frames, text)
}

/// A text frame (`TIT2`, …): values joined with NUL.
pub fn text_frame(major: u8, encoding: u8, id: &str, values: &[String]) -> Result<Vec<u8>, String> {
    let id: [u8; 4] = id.as_bytes().try_into().map_err(|_| format!("\"{id}\" is not a frame id"))?;
    let mut body = vec![encoding];
    encode(encoding, &values.join("\0"), &mut body);
    Ok(frame_bytes(major, &id, &body))
}

/// A `COMM` frame: language "eng", empty description.
pub fn comment_frame(major: u8, encoding: u8, text: &str) -> Vec<u8> {
    let mut body = vec![encoding];
    body.extend(b"eng");
    terminate(encoding, &mut body);
    encode(encoding, text, &mut body);
    frame_bytes(major, b"COMM", &body)
}

/// An `APIC` frame: MIME type, picture type (the ID3v2 byte), description
/// and the image data.
pub fn picture_frame(major: u8, encoding: u8, mime: &str, pic_type: u8, description: &str, data: &[u8]) -> Vec<u8> {
    let mut body = vec![encoding];
    body.extend(mime.bytes().filter(|b| b.is_ascii() && *b != 0));
    body.push(0);
    body.push(pic_type);
    encode(encoding, description, &mut body);
    terminate(encoding, &mut body);
    body.extend(data);
    frame_bytes(major, b"APIC", &body)
}

/// An empty ID3v2.4 tag, to add frames to a file that has none.
pub fn empty_tag() -> Vec<u8> {
    b"ID3\x04\x00\x00\x00\x00\x00\x00".to_vec()
}

/// Remove every frame `remove` picks and append what `add` builds (given the
/// tag's major version and its frames). Every other frame is kept byte for
/// byte, in order; the tag keeps its size when the result fits.
pub fn replace_frames(
    tag: &[u8],
    remove: impl Fn(u8, &RawFrame<'_>) -> Result<bool, String>,
    add: impl FnOnce(u8, &[RawFrame<'_>]) -> Result<Vec<u8>, String>,
) -> Result<Edited, String> {
    let (header, frames) = parse_frames(tag)?;
    let mut kept: Vec<&RawFrame<'_>> = Vec::with_capacity(frames.len());
    for frame in &frames {
        if !remove(header.major, frame)? {
            kept.push(frame);
        }
    }
    let mut frames_bytes: Vec<u8> = kept.iter().flat_map(|f| f.bytes.iter().copied()).collect();
    frames_bytes.extend(add(header.major, &frames)?);
    let out = rebuild(Some(tag), header.size, &frames_bytes)?;

    // Self-check: the other frames came through unchanged and in order.
    let (_, new_frames) = parse_frames(&out)?;
    let mut others = Vec::new();
    for f in &new_frames {
        if !remove(header.major, f)? {
            others.push(f.bytes);
        }
    }
    let expected: Vec<&[u8]> = kept.iter().map(|f| f.bytes).collect();
    if !others.starts_with(&expected) {
        return Err("internal check failed: other frames would change".into());
    }
    Ok(Edited { tag: out })
}

/// A new ID3v2.4 tag holding only one `TXXX` frame (for files without a tag).
pub fn new_tag(name: &str, values: &[String]) -> Vec<u8> {
    let frame = txxx_frame(4, 3, name, values);
    rebuild(None, 0, &frame).expect("a single frame fits")
}

// ---- Lyrics frames (v0.4) --------------------------------------------------------

/// One lyrics frame to write: `USLT` (unsynchronized) or `SYLT` (lines with
/// millisecond stamps, content type "lyrics").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsFrame {
    /// Three ASCII letters ("eng").
    pub language: String,
    pub description: String,
    /// `None`: a `USLT` frame holding `text`.
    pub lines: Option<Vec<(u32, String)>>,
    pub text: String,
}

/// `TXXX` descriptions that hold lyrics (some taggers write them instead of `USLT`).
const LYRICS_TXXX: &[&str] = &["LYRICS", "UNSYNCEDLYRICS"];

/// Whether a frame is lyrics that [`set_lyrics`] replaces: `USLT`, `SYLT`
/// with a lyrics/transcription content type (chords, events, … are kept),
/// and `TXXX:LYRICS` / `TXXX:UNSYNCEDLYRICS`.
fn is_lyrics_frame(major: u8, frame: &RawFrame<'_>) -> Result<bool, String> {
    let readable = || -> Result<(), String> {
        if body_is_plain(major, frame.flags) {
            Ok(())
        } else {
            Err(format!("a {} frame is compressed or encrypted, so it can't be checked", String::from_utf8_lossy(frame.id)))
        }
    };
    match frame.id {
        b"USLT" => Ok(true),
        b"SYLT" => {
            readable()?;
            Ok(frame.body.get(5).is_some_and(|&content| content <= 2))
        }
        b"TXXX" => {
            readable()?;
            let desc = txxx_description(frame.body).ok_or("a TXXX frame is malformed")?;
            Ok(LYRICS_TXXX.iter().any(|d| d.eq_ignore_ascii_case(&desc)))
        }
        _ => Ok(false),
    }
}

fn lyrics_frame_bytes(major: u8, encoding: u8, lyrics: &LyricsFrame) -> Vec<u8> {
    let mut body = vec![encoding];
    let lang = lyrics.language.as_bytes();
    body.extend(if lang.len() == 3 { lang } else { b"XXX" });
    match &lyrics.lines {
        None => {
            encode(encoding, &lyrics.description, &mut body);
            terminate(encoding, &mut body);
            encode(encoding, &lyrics.text, &mut body);
            frame_bytes(major, b"USLT", &body)
        }
        Some(lines) => {
            body.extend([2, 1]); // millisecond stamps, lyrics
            encode(encoding, &lyrics.description, &mut body);
            terminate(encoding, &mut body);
            for (ms, text) in lines {
                encode(encoding, text, &mut body);
                terminate(encoding, &mut body);
                body.extend(ms.to_be_bytes());
            }
            frame_bytes(major, b"SYLT", &body)
        }
    }
}

fn lyrics_text(frames: &[LyricsFrame]) -> String {
    frames
        .iter()
        .flat_map(|f| {
            let lines = f.lines.iter().flatten().map(|(_, t)| t.as_str());
            [f.description.as_str(), f.text.as_str()].into_iter().chain(lines)
        })
        .collect()
}

/// Replace every lyrics frame (see [`is_lyrics_frame`]) with `lyrics`, in
/// order. Every other frame is kept byte for byte, in order.
pub fn set_lyrics(tag: &[u8], lyrics: &[LyricsFrame]) -> Result<Edited, String> {
    let (header, frames) = parse_frames(tag)?;
    let mut kept: Vec<&RawFrame<'_>> = Vec::with_capacity(frames.len());
    for frame in &frames {
        if !is_lyrics_frame(header.major, frame)? {
            kept.push(frame);
        }
    }
    let mut frames_bytes: Vec<u8> = kept.iter().flat_map(|f| f.bytes.iter().copied()).collect();
    let encoding = pick_encoding(header.major, &frames, &lyrics_text(lyrics));
    for l in lyrics {
        frames_bytes.extend(lyrics_frame_bytes(header.major, encoding, l));
    }
    let out = rebuild(Some(tag), header.size, &frames_bytes)?;

    // Self-check: the other frames came through unchanged and in order.
    let (_, new_frames) = parse_frames(&out)?;
    let mut others = Vec::new();
    for f in &new_frames {
        if !is_lyrics_frame(header.major, f)? {
            others.push(f.bytes);
        }
    }
    let expected: Vec<&[u8]> = kept.iter().map(|f| f.bytes).collect();
    if others != expected {
        return Err("internal check failed: other frames would change".into());
    }
    Ok(Edited { tag: out })
}

/// A new ID3v2.4 tag holding only lyrics frames (for files without a tag).
pub fn new_lyrics_tag(lyrics: &[LyricsFrame]) -> Result<Vec<u8>, String> {
    let frames: Vec<u8> = lyrics.iter().flat_map(|l| lyrics_frame_bytes(4, 3, l)).collect();
    rebuild(None, 0, &frames)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A v2.3/2.4 frame with the given body.
    pub fn frame(major: u8, id: &str, body: &[u8]) -> Vec<u8> {
        let mut f = id.as_bytes().to_vec();
        if major == 4 {
            f.extend(to_syncsafe(body.len()));
        } else {
            f.extend((body.len() as u32).to_be_bytes());
        }
        f.extend([0, 0]);
        f.extend(body);
        f
    }

    pub fn tag(major: u8, frames: &[Vec<u8>], padding: usize) -> Vec<u8> {
        let body: Vec<u8> = frames.concat();
        let mut t = vec![b'I', b'D', b'3', major, 0, 0];
        t.extend(to_syncsafe(body.len() + padding));
        t.extend(body);
        t.resize(t.len() + padding, 0);
        t
    }

    fn utf16_txxx(desc: &str, value: &str) -> Vec<u8> {
        let mut body = vec![1u8];
        encode(1, desc, &mut body);
        body.extend([0, 0]);
        encode(1, value, &mut body);
        body.extend([0, 0]); // MusicBee terminates values too
        body
    }

    fn txxx_values(tag: &[u8], name: &str) -> Vec<String> {
        let (_, frames) = parse_frames(tag).unwrap();
        frames
            .iter()
            .filter(|f| f.id == b"TXXX" && txxx_description(f.body).unwrap().eq_ignore_ascii_case(name))
            .map(|f| {
                let (text, rest) = split_terminated(f.body[0], &f.body[1..]).unwrap();
                let _ = text;
                decode(f.body[0], rest).unwrap()
            })
            .collect()
    }

    #[test]
    fn replaces_in_place_and_keeps_other_frames() {
        let title = frame(3, "TIT2", b"\x01\xff\xfeA\x00\x00\x00");
        let love = frame(3, "TXXX", &utf16_txxx("LOVE RATING", "B"));
        let sylt = frame(3, "SYLT", b"\x00engxx\x00junk that lofty might not parse");
        let old = tag(3, &[title.clone(), love, sylt.clone()], 200);
        let edited = set_txxx(&old, "love rating", &["L".into()]).unwrap();
        assert_eq!(edited.tag.len(), old.len(), "fits in the padding");
        let (_, frames) = parse_frames(&edited.tag).unwrap();
        assert_eq!(frames[0].bytes, &title[..]);
        assert_eq!(frames[1].bytes, &sylt[..]);
        // The existing description's spelling and UTF-16 encoding are kept.
        assert_eq!(txxx_description(frames[2].body).unwrap(), "LOVE RATING");
        assert_eq!(frames[2].body[0], 1);
        assert_eq!(txxx_values(&edited.tag, "LOVE RATING"), vec!["L"]);
    }

    #[test]
    fn grows_when_padding_is_too_small() {
        let title = frame(4, "TIT2", b"\x03A");
        let old = tag(4, &[title.clone()], 0);
        let edited = set_txxx(&old, "FAVORITE", &["1".into()]).unwrap();
        assert!(edited.tag.len() > old.len());
        let header = parse_header(&edited.tag).unwrap();
        assert_eq!(header.major, 4);
        assert_eq!(edited.tag.len(), 10 + header.size);
        let (_, frames) = parse_frames(&edited.tag).unwrap();
        assert_eq!(frames[0].bytes, &title[..]);
        assert_eq!(frames[1].body[0], 3, "v2.4 tag with UTF-8 text keeps UTF-8");
        assert_eq!(txxx_values(&edited.tag, "FAVORITE"), vec!["1"]);
    }

    #[test]
    fn removes_every_matching_frame() {
        let a = frame(3, "TXXX", b"\x00FAVORITE\x001");
        let b = frame(3, "TXXX", b"\x00favorite\x001");
        let other = frame(3, "TXXX", b"\x00TSER\x00Space Saga");
        let old = tag(3, &[a, other.clone(), b], 10);
        let edited = set_txxx(&old, "FAVORITE", &[]).unwrap();
        assert_eq!(edited.tag.len(), old.len());
        let (_, frames) = parse_frames(&edited.tag).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].bytes, &other[..]);
    }

    #[test]
    fn latin1_tags_stay_latin1_in_v23() {
        let old = tag(3, &[frame(3, "TIT2", b"\x00Title")], 100);
        let edited = set_txxx(&old, "FAVORITE", &["1".into()]).unwrap();
        let (_, frames) = parse_frames(&edited.tag).unwrap();
        assert_eq!(frames[1].body, b"\x00FAVORITE\x001");
        // Text Latin-1 can't hold switches to UTF-16 (v2.3 has no UTF-8).
        let edited = set_txxx(&old, "FAVORITE", &["★".into()]).unwrap();
        let (_, frames) = parse_frames(&edited.tag).unwrap();
        assert_eq!(frames[1].body[0], 1);
    }

    #[test]
    fn refuses_tags_it_cannot_edit_exactly() {
        let mut unsync = tag(3, &[frame(3, "TIT2", b"\x00A")], 10);
        unsync[5] = 0x80;
        assert!(set_txxx(&unsync, "X", &["1".into()]).is_err());
        let mut ext = tag(3, &[frame(3, "TIT2", b"\x00A")], 10);
        ext[5] = 0x40;
        assert!(set_txxx(&ext, "X", &["1".into()]).is_err());
        let mut v22 = tag(3, &[], 10);
        v22[3] = 2;
        assert!(set_txxx(&v22, "X", &["1".into()]).is_err());
        // A frame claiming more bytes than the tag has.
        let mut overrun = tag(3, &[frame(3, "TIT2", b"\x00A")], 0);
        overrun[17] = 0x7f;
        assert!(set_txxx(&overrun, "X", &["1".into()]).is_err());
        // A compressed TXXX: its description can't be read.
        let mut compressed = frame(3, "TXXX", b"\x00\x00\x00\x00\x05xx");
        compressed[9] = 0x80;
        assert!(set_txxx(&tag(3, &[compressed], 10), "X", &["1".into()]).is_err());
    }

    #[test]
    fn lyrics_frames_are_replaced_and_others_kept() {
        let mut chords = vec![0u8, b'e', b'n', b'g', 2, 4, 0]; // content type 4: chords
        chords.extend(b"Am\0\0\0\0\x10");
        let old_uslt = {
            let mut b = vec![0u8, b'e', b'n', b'g', 0];
            b.extend(b"old words");
            b
        };
        let t = tag(
            3,
            &[
                frame(3, "TIT2", b"\0Song"),
                frame(3, "USLT", &old_uslt),
                frame(3, "TXXX", b"\0LYRICS\0old"),
                frame(3, "SYLT", &chords),
            ],
            64,
        );
        let lyrics = vec![
            LyricsFrame { language: "jpn".into(), description: "Romaji".into(), lines: None, text: "Kimi".into() },
            LyricsFrame {
                language: "eng".into(),
                description: String::new(),
                lines: Some(vec![(1000, "A".into()), (2500, String::new())]),
                text: String::new(),
            },
        ];
        let edited = set_lyrics(&t, &lyrics).unwrap();
        let (_, frames) = parse_frames(&edited.tag).unwrap();
        let ids: Vec<&[u8]> = frames.iter().map(|f| f.id).collect();
        assert_eq!(ids, vec![&b"TIT2"[..], b"SYLT", b"USLT", b"SYLT"]);
        assert_eq!(frames[1].body, &chords[..], "the chords frame is kept as-is");
        assert_eq!(&frames[2].body[..4], b"\0jpn");
        assert_eq!(&frames[3].body[..8], b"\0eng\x02\x01\0A");
        // Removing everything keeps only the other frames.
        let cleared = set_lyrics(&t, &[]).unwrap();
        assert_eq!(parse_frames(&cleared.tag).unwrap().1.len(), 2);
        assert!(new_lyrics_tag(&lyrics).is_ok());
    }

    #[test]
    fn new_tag_is_readable() {
        let t = new_tag("FAVORITE", &["1".into()]);
        assert_eq!(parse_header(&t).unwrap().major, 4);
        assert_eq!(txxx_values(&t, "FAVORITE"), vec!["1"]);
    }
}
