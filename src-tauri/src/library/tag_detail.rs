//! What a track's file holds, read on demand (v0.4, the Tag Editor's Detail
//! view). Read only: nothing here writes to a file or the database.
//!
//! Scan data can't serve this: it stores `TXXX:USLT` as `USLT` and `TYER` as
//! `TDRC`. For ID3v2 this reads the raw frames instead, one row per frame in
//! file order, so duplicates and hidden frames are visible. A tag the frame
//! parser refuses (ID3v2.2, tag-level unsynchronisation, extended headers) and
//! other tag formats fall back to what the scanner reads, with a notice for
//! the former.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use lofty::file::FileType;
use lofty::tag::TagType;
use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::library::id3_splice::{self, FrameContent};
use crate::library::{db, scanner, tag_writer, tags};
use crate::state::AppState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagRow {
    /// As stored: `TIT2`, `TXXX:USLT`, a Vorbis field, an MP4 atom.
    pub frame: String,
    /// The key the scan stores this under, for counting across the library.
    pub key: String,
    /// Pulsar's name for that key, when it has one.
    pub field: Option<String>,
    /// Stored as a custom tag: `TXXX`, an MP4 `----` field, or a Vorbis or APE
    /// key outside the standard table. Optional only for the API's sake: scans
    /// record it too (`track_tags.custom`), so it is always set.
    pub custom: Option<bool>,
    /// Empty for a frame that isn't text.
    pub values: Vec<String>,
    /// Bytes of a frame that isn't text (or that can't be read).
    pub size: Option<usize>,
    /// "language eng", "compressed or encrypted", …
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Id3v1Field {
    pub name: &'static str,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileTags {
    pub track_id: i64,
    pub path: String,
    /// "ID3v2.3", "Vorbis comments", …; null when the file has no tag.
    pub tag: Option<String>,
    /// The rows come from the file's frames, rather than what the scanner reads.
    pub frames: bool,
    /// Why the rows are limited.
    pub notice: Option<String>,
    pub rows: Vec<TagRow>,
    /// The fields of an ID3v1 tag, which other players may read.
    pub id3v1: Option<Vec<Id3v1Field>>,
}

/// Pulsar's name for a key, leaving out a name that only repeats the key.
fn field_name(key: &str, names: &HashMap<String, String>) -> Option<String> {
    let name = names.get(key).cloned().or_else(|| tags::lookup(key).map(|d| d.name.to_string()))?;
    (name != key).then_some(name)
}

/// One row per frame of a complete ID3v2 tag, in file order.
fn frame_rows(tag: &[u8], names: &HashMap<String, String>) -> Result<(String, Vec<TagRow>), String> {
    let (header, frames) = id3_splice::parse_frames(tag)?;
    let mut rows = Vec::with_capacity(frames.len());
    for frame in &frames {
        let id = String::from_utf8_lossy(frame.id).into_owned();
        let opaque = |note: Option<String>| TagRow {
            frame: id.clone(),
            key: id.clone(),
            field: field_name(&id, names),
            custom: Some(id == "TXXX"),
            values: Vec::new(),
            size: Some(frame.body.len()),
            note,
        };
        if !id3_splice::body_is_plain(header.major, frame.flags) {
            rows.push(opaque(Some("compressed or encrypted, so its content can't be read".into())));
            continue;
        }
        // ID3v2.4's data length indicator comes before the content.
        let body = if header.major == 4 && frame.flags[1] & 0x01 != 0 { frame.body.get(4..).unwrap_or(&[]) } else { frame.body };
        rows.push(match id3_splice::read_text_frame(frame.id, body) {
            None if frame.id[0] == b'T' || frame.id[0] == b'W' => opaque(Some("its text can't be decoded".into())),
            None => opaque(None),
            Some(FrameContent::User { description, values }) => {
                // The scan keys it by its description, or "TXXX" when it is empty.
                let key = if description.is_empty() { "TXXX".to_string() } else { description.clone() };
                TagRow {
                    frame: format!("TXXX:{description}"),
                    field: field_name(&key, names),
                    key,
                    custom: Some(true),
                    values,
                    size: None,
                    note: description.is_empty().then(|| "empty description".to_string()),
                }
            }
            Some(FrameContent::Text(values)) => TagRow { values, size: None, ..opaque(None) },
            Some(FrameContent::Url { description, url }) => TagRow {
                values: vec![url],
                size: None,
                note: description.filter(|d| !d.is_empty()).map(|d| format!("description “{d}”")),
                ..opaque(None)
            },
            Some(FrameContent::Described { language, description, text }) => {
                let mut about = Vec::new();
                if !language.is_empty() {
                    about.push(format!("language {language}"));
                }
                if !description.is_empty() {
                    about.push(format!("description “{description}”"));
                }
                TagRow { values: vec![text], size: None, note: (!about.is_empty()).then(|| about.join(", ")), ..opaque(None) }
            }
        });
    }
    Ok((format!("ID3v2.{}", header.major), rows))
}

fn tag_label(tag_type: Option<TagType>) -> Option<String> {
    tag_type.map(|t| {
        match t {
            TagType::Id3v2 => "ID3v2",
            TagType::Id3v1 => "ID3v1",
            TagType::VorbisComments => "Vorbis comments",
            TagType::Mp4Ilst => "MP4",
            TagType::Ape => "APE",
            TagType::RiffInfo => "RIFF INFO",
            TagType::AiffText => "AIFF text",
            _ => "Other",
        }
        .to_string()
    })
}

/// Rows from what the scanner reads: one per key, native keys.
fn scanner_rows(pairs: Vec<(String, String)>, custom: &[bool], names: &HashMap<String, String>) -> Vec<TagRow> {
    let mut rows: Vec<TagRow> = Vec::new();
    for (i, (key, value)) in pairs.into_iter().enumerate() {
        let is_custom = custom.get(i).copied().unwrap_or(false);
        if let Some(row) = rows.iter_mut().find(|r| r.frame == key) {
            row.values.push(value);
            // One row holds a key's values, which can be of both kinds.
            row.custom = row.custom.map(|c| c || is_custom);
            continue;
        }
        rows.push(TagRow {
            field: field_name(&key, names),
            key: key.clone(),
            frame: key,
            custom: Some(is_custom),
            values: vec![value],
            size: None,
            note: None,
        });
    }
    rows
}

/// A fixed-size ID3v1 field: Latin-1 up to the first NUL, without padding.
fn v1_text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes[..end].iter().map(|&b| b as char).collect::<String>().trim_end().to_string()
}

/// The fields of the 128-byte block at the end of a file, if it is a tag.
fn parse_id3v1(block: &[u8]) -> Option<Vec<Id3v1Field>> {
    if block.len() != 128 || &block[..3] != b"TAG" {
        return None;
    }
    let mut out = vec![
        Id3v1Field { name: "Title", value: v1_text(&block[3..33]) },
        Id3v1Field { name: "Artist", value: v1_text(&block[33..63]) },
        Id3v1Field { name: "Album", value: v1_text(&block[63..93]) },
        Id3v1Field { name: "Year", value: v1_text(&block[93..97]) },
    ];
    // ID3v1.1: a zero byte before the last comment byte makes that byte the track.
    let v11 = block[125] == 0 && block[126] != 0;
    out.push(Id3v1Field { name: "Comment", value: v1_text(&block[97..if v11 { 125 } else { 127 }]) });
    if v11 {
        out.push(Id3v1Field { name: "Track", value: block[126].to_string() });
    }
    if block[127] != 255 {
        let genre = lofty::id3::v1::GENRES.get(block[127] as usize).map_or_else(|| format!("#{}", block[127]), |g| g.to_string());
        out.push(Id3v1Field { name: "Genre", value: genre });
    }
    Some(out)
}

fn read_id3v1(path: &Path) -> Option<Vec<Id3v1Field>> {
    let mut file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() < 128 {
        return None;
    }
    file.seek(SeekFrom::End(-128)).ok()?;
    let mut block = [0u8; 128];
    file.read_exact(&mut block).ok()?;
    parse_id3v1(&block)
}

/// The tag type whose frames can be read here, by extension.
fn id3_file_type(path: &Path) -> Option<FileType> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "mp3" => Some(FileType::Mpeg),
        "aac" => Some(FileType::Aac),
        "wav" => Some(FileType::Wav),
        "aif" | "aiff" => Some(FileType::Aiff),
        _ => None,
    }
}

/// Read one file. `names` is key → Pulsar's name.
pub fn read_file(track_id: i64, path: &Path, names: &HashMap<String, String>) -> AppResult<FileTags> {
    if !path.is_file() {
        return Err(AppError::Other(format!("{} isn't there any more", path.display())));
    }
    let id3v1 = id3_file_type(path).and_then(|_| read_id3v1(path));
    let mut out = FileTags {
        track_id,
        path: path.to_string_lossy().into_owned(),
        tag: None,
        frames: false,
        notice: None,
        rows: Vec::new(),
        id3v1,
    };
    if let Some(file_type) = id3_file_type(path) {
        let frames = tag_writer::read_id3_tag(path, file_type).and_then(|tag| match tag {
            Some(tag) => frame_rows(&tag, names).map(Some),
            None => Ok(None),
        });
        match frames {
            Ok(Some((label, rows))) => {
                out.tag = Some(label);
                out.frames = true;
                out.rows = rows;
                return Ok(out);
            }
            Ok(None) => {}
            Err(reason) => out.notice = Some(format!("This tag's frames can't be listed ({reason}), so this shows what the scanner reads.")),
        }
    }
    let snapshot = scanner::snapshot_file(path, None).map_err(AppError::Other)?;
    out.tag = tag_label(snapshot.tag_type);
    out.rows = scanner_rows(snapshot.tags, &snapshot.custom, names);
    Ok(out)
}

/// `library.getFileTags`: the selected track's file, read now.
pub fn get_file_tags(state: &AppState, track_id: i64) -> AppResult<FileTags> {
    state.ensure_db()?;
    let conn = state.db.open()?;
    let track = db::get_track_file(&conn, track_id)?.ok_or_else(|| AppError::Other(format!("there is no track {track_id}")))?;
    let names: HashMap<String, String> = db::get_tag_definitions(&conn)?.into_iter().map(|d| (d.tag, d.colloquial_name)).collect();
    drop(conn);
    read_file(track_id, Path::new(&track.path), &names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: &str, body: &[u8]) -> Vec<u8> {
        let mut out = id.as_bytes().to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend([0, 0]);
        out.extend(body);
        out
    }

    fn text(id: &str, value: &str) -> Vec<u8> {
        let mut body = vec![3];
        body.extend(value.as_bytes());
        frame(id, &body)
    }

    fn txxx(description: &str, value: &str) -> Vec<u8> {
        let mut body = vec![3];
        body.extend(description.as_bytes());
        body.push(0);
        body.extend(value.as_bytes());
        frame("TXXX", &body)
    }

    fn tag(major: u8, frames: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = frames.concat();
        let n = body.len() + 16;
        let mut out = vec![b'I', b'D', b'3', major, 0, 0];
        out.extend([((n >> 21) & 0x7f) as u8, ((n >> 14) & 0x7f) as u8, ((n >> 7) & 0x7f) as u8, (n & 0x7f) as u8]);
        out.extend(body);
        out.resize(10 + n, 0);
        out
    }

    fn rows(frames: &[Vec<u8>]) -> Vec<TagRow> {
        frame_rows(&tag(3, frames), &HashMap::new()).unwrap().1
    }

    #[test]
    fn a_custom_uslt_is_told_apart_from_a_real_one() {
        let mut uslt = vec![3];
        uslt.extend(b"eng");
        uslt.extend(b"\0Real words");
        let rows = rows(&[txxx("USLT", "Custom words"), frame("USLT", &uslt), text("TYER", "1999")]);
        assert_eq!(rows.iter().map(|r| r.frame.as_str()).collect::<Vec<_>>(), ["TXXX:USLT", "USLT", "TYER"], "file order");
        assert_eq!(rows[0].custom, Some(true));
        assert_eq!(rows[0].key, "USLT", "the scan stores it under its description");
        assert_eq!(rows[1].custom, Some(false));
        assert_eq!(rows[1].values, ["Real words"]);
        assert_eq!(rows[1].note.as_deref(), Some("language eng"));
        assert_eq!(rows[2].key, "TYER");
        assert_eq!(rows[2].values, ["1999"]);
    }

    #[test]
    fn duplicates_stay_separate_rows() {
        let rows = rows(&[text("TIT2", "One"), text("TIT2", "Two"), txxx("X", "a"), txxx("x", "b")]);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[1].values, ["Two"]);
    }

    #[test]
    fn txxx_descriptions_keep_their_form() {
        let rows = rows(&[txxx("", "empty"), txxx("TXXX", "literal"), txxx("TSER", "Saga"), txxx("LOVE RATING", "L")]);
        assert_eq!(rows[0].frame, "TXXX:");
        assert_eq!(rows[0].key, "TXXX");
        assert_eq!(rows[0].note.as_deref(), Some("empty description"));
        assert_eq!(rows[1].frame, "TXXX:TXXX");
        assert_eq!(rows[1].key, "TXXX");
        assert_eq!(rows[1].note, None);
        assert_eq!(rows[2].key, "TSER");
        assert_eq!(rows[3].key, "LOVE RATING");
    }

    #[test]
    fn names_follow_the_library() {
        let names = HashMap::from([("TSER".to_string(), "Series".to_string()), ("TIT2".to_string(), "Title".to_string()), ("ODD".to_string(), "ODD".to_string())]);
        let (_, rows) = frame_rows(&tag(3, &[txxx("TSER", "x"), text("TIT2", "y"), txxx("ODD", "z")]), &names).unwrap();
        assert_eq!(rows[0].field.as_deref(), Some("Series"));
        assert_eq!(rows[1].field.as_deref(), Some("Title"));
        assert_eq!(rows[2].field, None, "a name that repeats the key says nothing");
    }

    #[test]
    fn non_text_frames_show_their_size_only() {
        let rows = rows(&[frame("CHAP", &[1, 2, 3, 4, 5]), frame("APIC", &[0; 9]), frame("SYLT", &[0; 7])]);
        assert_eq!(rows[0].frame, "CHAP");
        assert!(rows[0].values.is_empty());
        assert_eq!(rows[0].size, Some(5));
        assert_eq!(rows[1].size, Some(9));
        assert_eq!(rows[2].size, Some(7));
    }

    #[test]
    fn compressed_frames_say_so() {
        let mut compressed = text("TIT2", "hidden");
        compressed[9] = 0x80; // ID3v2.3: compression
        let rows = rows(&[compressed]);
        assert!(rows[0].values.is_empty());
        assert!(rows[0].note.as_deref().unwrap().contains("compressed"));
    }

    #[test]
    fn multiple_values_and_utf16_are_read() {
        let mut body = vec![1];
        for (i, v) in ["Ä", "B"].iter().enumerate() {
            if i > 0 {
                body.extend([0, 0]);
            }
            body.extend([0xff, 0xfe]);
            body.extend(v.encode_utf16().flat_map(u16::to_le_bytes));
        }
        let rows = rows(&[frame("TPE1", &body), text("TCON", "Pop\0Dance")]);
        assert_eq!(rows[0].values, ["Ä", "B"]);
        assert_eq!(rows[1].values, ["Pop", "Dance"]);
    }

    #[test]
    fn id3v1_is_read() {
        let mut block = vec![0u8; 128];
        block[..3].copy_from_slice(b"TAG");
        block[3..8].copy_from_slice(b"Title");
        block[93..97].copy_from_slice(b"1999");
        block[97..101].copy_from_slice(b"Note");
        block[126] = 7;
        block[127] = 17;
        let fields = parse_id3v1(&block).unwrap();
        let get = |name: &str| fields.iter().find(|f| f.name == name).map(|f| f.value.as_str());
        assert_eq!(get("Title"), Some("Title"));
        assert_eq!(get("Comment"), Some("Note"));
        assert_eq!(get("Track"), Some("7"));
        assert_eq!(get("Genre"), Some("Rock"));
        assert!(parse_id3v1(&[0u8; 128]).is_none());
    }

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("test-fixtures/tag-writer").join(name)
    }

    fn scratch(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pulsar-detail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_tag_the_parser_refuses_falls_back_to_the_scanner() {
        // The real file behind a tag with the unsynchronisation flag set.
        let mut bytes = std::fs::read(fixture("mp3v23.mp3")).unwrap();
        bytes[5] |= 0x80;
        let path = scratch("refused.mp3", &bytes);
        let tags = read_file(1, &path, &HashMap::new());
        let _ = std::fs::remove_file(&path);
        let tags = tags.unwrap();
        assert!(!tags.frames);
        assert!(tags.notice.unwrap().contains("unsynchronisation"));
        assert!(tags.rows.iter().all(|r| r.custom.is_some()), "the scan records what is custom");
    }

    #[test]
    fn id3_files_list_frames_and_others_use_scanner_keys() {
        let mp3 = read_file(1, &fixture("mp3v23.mp3"), &HashMap::new()).unwrap();
        assert!(mp3.frames);
        assert_eq!(mp3.tag.as_deref(), Some("ID3v2.3"));
        assert!(mp3.rows.iter().any(|r| r.frame == "TALB" && r.values == ["Tests"]));

        let wav = read_file(1, &fixture("wav.wav"), &HashMap::new()).unwrap();
        assert!(wav.frames, "an ID3 chunk holds frames too");

        let flac = read_file(1, &fixture("flac.flac"), &HashMap::new()).unwrap();
        assert!(!flac.frames);
        assert_eq!(flac.notice, None, "the normal case for this format");
        assert_eq!(flac.tag.as_deref(), Some("Vorbis comments"));
        let album = flac.rows.iter().find(|r| r.frame == "ALBUM").unwrap();
        assert_eq!(album.values, ["Tests"]);
        assert_eq!(album.custom, Some(false));

        let m4a = read_file(1, &fixture("m4a.m4a"), &HashMap::new()).unwrap();
        assert_eq!(m4a.tag.as_deref(), Some("MP4"));
        assert!(m4a.rows.iter().all(|r| r.custom == Some(r.frame.starts_with("----"))));
    }

    #[test]
    fn a_missing_file_is_an_error() {
        assert!(read_file(1, Path::new("Z:/no/such/file.mp3"), &HashMap::new()).is_err());
    }
}
