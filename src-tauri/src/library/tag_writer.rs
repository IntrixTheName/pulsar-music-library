//! Safe writes of one custom text field into music files (favorites, and the
//! `library_write_tag` / `library_remove_tag` commands a tag editor could reuse).
//!
//! Music files are the library's source of truth, so a write is all-or-nothing:
//!
//! 1. The file must be exactly as the library last read it (mtime + size),
//!    writable, and free of leftovers from an interrupted write.
//! 2. A temporary copy `<name>.pulsar-tmp` is made in the same folder and
//!    edited: ID3v2 tags through a byte-preserving frame splice
//!    ([`id3_splice`]), Vorbis comments / MP4 / APE through lofty.
//! 3. The copy is read back and compared with the original: the field has
//!    exactly the new values, every other tag value, every picture and the
//!    audio properties are unchanged, and every audio packet is byte-identical.
//! 4. The copy replaces the original in one step, which is kept as
//!    `<name>.pulsar-bak` (`ReplaceFileW` on Windows keeps the original's
//!    creation date, attributes, permissions and alternate data streams).
//! 5. The caller updates the database; if that fails the backup is swapped
//!    back. Otherwise the backup is deleted.
//!
//! Any failure before the swap leaves the original untouched. Two kinds of
//! edit exist ([`Edit`]): one custom text field (TXXX description, Vorbis
//! field, MP4 freeform name, APE item; standard fields like Title are
//! refused), and (v0.4) the file's lyrics as a whole: ID3v2 `USLT`/`SYLT`
//! frames (several, told apart by language and description), or the one
//! lyrics field of Vorbis comments, MP4 (`©lyr`) and APE tags. The Tag Editor
//! (v0.4) writes several fields at once, standard ones included
//! ([`Edit::Fields`], keys per format in [`tag_fields`]), and the Artwork
//! Manager (v0.4) the embedded pictures ([`Edit::Pictures`], see
//! [`pictures`]): ID3v2 `APIC` frames, FLAC/Ogg picture blocks, MP4 `covr`,
//! APE "Cover Art" items.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use lofty::ape::{ApeItem, ApeTag};
use lofty::config::{ParseOptions, ParsingMode, WriteOptions};
use lofty::file::{AudioFile, FileType};
use lofty::flac::FlacFile;
use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::{OggPictureStorage, OpusFile, VorbisComments, VorbisFile};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::{Accessor, ItemValue, TagExt, TagType};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{AppError, AppResult};
use crate::library::db::{self, NewTrack, TrackSummary};
use crate::library::favorites::FavoriteTag;
use crate::library::id3_splice::{self, LyricsFrame};
use crate::library::art;
use crate::library::lyrics::{self as lyrics_text, LyricLine};
use crate::library::pictures::{self, NewPicture, PictureAction};
use crate::library::tag_fields::{self, Id3, Mp4, WritableField};
use crate::library::scanner::{self, FileSnapshot, PictureKey};
use crate::library::tags;
use crate::state::AppState;

pub const TEMP_SUFFIX: &str = ".pulsar-tmp";
pub const BACKUP_SUFFIX: &str = ".pulsar-bak";

/// MP4 freeform namespace used for new fields (what most taggers use).
const ITUNES_MEAN: &str = "com.apple.iTunes";

/// Longest accepted field name / value, in characters.
const MAX_FIELD_CHARS: usize = 64;
const MAX_VALUE_CHARS: usize = 1000;

/// The custom field name of a native key: MP4 freeform keys
/// (`----:com.apple.iTunes:LOVE RATING`) lose their prefix, others are as-is.
pub fn field_name(key: &str) -> &str {
    match key.strip_prefix("----:") {
        Some(rest) => rest.rsplit_once(':').map_or(rest, |(_, name)| name),
        None => key,
    }
}

/// Frame IDs defined by ID3v2.3 and 2.4 (plus common iTunes ones). A custom
/// field can't be named after one: as a TXXX description it would read back
/// as that frame. Other four-letter names (a custom `TSER`) are fine; the
/// scanner reads them by their description.
const ID3_FRAME_IDS: &[&str] = &[
    "AENC", "APIC", "ASPI", "COMM", "COMR", "ENCR", "EQU2", "EQUA", "ETCO", "GEOB", "GRID", "GRP1", "IPLS", "LINK",
    "MCDI", "MLLT", "MVIN", "MVNM", "OWNE", "PCNT", "PCST", "POPM", "POSS", "PRIV", "RBUF", "RVA2", "RVAD", "RVRB",
    "SEEK", "SIGN", "SYLT", "SYTC", "TALB", "TBPM", "TCAT", "TCMP", "TCOM", "TCON", "TCOP", "TDAT", "TDEN", "TDES",
    "TDLY", "TDOR", "TDRC", "TDRL", "TDTG", "TENC", "TEXT", "TFLT", "TGID", "TIME", "TIPL", "TIT1", "TIT2", "TIT3",
    "TKEY", "TKWD", "TLAN", "TLEN", "TMCL", "TMED", "TMOO", "TOAL", "TOFN", "TOLY", "TOPE", "TORY", "TOWN", "TPE1",
    "TPE2", "TPE3", "TPE4", "TPOS", "TPRO", "TPUB", "TRCK", "TRDA", "TRSN", "TRSO", "TSIZ", "TSO2", "TSOA", "TSOC",
    "TSOP", "TSOT", "TSRC", "TSSE", "TSST", "TXXX", "TYER", "UFID", "USER", "USLT", "WCOM", "WCOP", "WFED", "WOAF",
    "WOAR", "WOAS", "WORS", "WPAY", "WPUB", "WXXX",
];

/// Whether `name` is a custom field Pulsar may write. Standard fields (every
/// vanilla tag except Favorite) and ID3v2 frame IDs are refused; the
/// characters are limited to what Vorbis comments allow.
pub fn validate_field_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("no field name".into());
    }
    if name.chars().count() > MAX_FIELD_CHARS {
        return Err(format!("field names are limited to {MAX_FIELD_CHARS} characters"));
    }
    if name != name.trim() || !name.chars().all(|c| (' '..='}').contains(&c) && c != '=') {
        return Err("field names may only use printable ASCII characters except '=' and '~'".into());
    }
    if ID3_FRAME_IDS.iter().any(|id| id.eq_ignore_ascii_case(name)) {
        return Err(format!("\"{name}\" is an ID3v2 frame ID"));
    }
    let candidates = [name.to_string(), name.to_ascii_uppercase(), format!("----:{ITUNES_MEAN}:{name}")];
    let standard = candidates
        .iter()
        .any(|k| tags::lookup(k).is_some_and(|d| d.name != "Favorite"));
    if standard {
        return Err(format!("\"{name}\" is a standard field, which Pulsar doesn't write"));
    }
    Ok(())
}

/// Trim values and reject ones a scan couldn't read back as written.
fn clean_values(values: &[String]) -> Result<Vec<String>, String> {
    values
        .iter()
        .map(|v| {
            let v = v.trim();
            if v.is_empty() {
                Err("empty values can't be written".to_string())
            } else if v.contains('\0') {
                Err("values can't contain NUL characters".to_string())
            } else if v.chars().count() > MAX_VALUE_CHARS {
                Err(format!("values are limited to {MAX_VALUE_CHARS} characters"))
            } else {
                Ok(v.to_string())
            }
        })
        .collect()
}

/// A file left behind by an interrupted write (temporary copy or backup).
pub fn is_leftover(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(TEMP_SUFFIX) || n.ends_with(BACKUP_SUFFIX))
}

pub fn is_backup(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(BACKUP_SUFFIX))
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Values of `field` in a snapshot's (key, value) pairs, in file order.
fn values_of(tags: &[(String, String)], field: &str) -> Vec<String> {
    tags.iter()
        .filter(|(k, _)| field_name(k).eq_ignore_ascii_case(field))
        .map(|(_, v)| v.clone())
        .collect()
}

// ---------------------------------------------------------------------------
// Edits
// ---------------------------------------------------------------------------

/// Longest lyrics text / description accepted, in characters.
const MAX_LYRICS_CHARS: usize = 200_000;
const MAX_DESCRIPTION_CHARS: usize = 200;

/// One lyrics text to write (see [`Edit::Lyrics`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsText {
    /// ISO 639-2 code ("eng"); ID3v2 only. Empty = "xxx" (unknown).
    #[serde(default)]
    pub language: String,
    /// Tells versions apart (e.g. "Romaji"); ID3v2 only.
    #[serde(default)]
    pub description: String,
    /// Synchronized: `lines` is used, else `text`.
    pub synced: bool,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub lines: Vec<LyricLine>,
}

/// What a write changes in a file.
#[derive(Debug, Clone)]
pub enum Edit {
    /// A custom text field set to these values (empty = the field is removed).
    Field { name: String, values: Vec<String> },
    /// Every lyrics text the library reads from the file (ID3v2 `USLT`,
    /// lyrics `SYLT`, `TXXX:LYRICS`; the lyrics field of other tags) replaced
    /// by these, in order (empty = all removed).
    Lyrics(Vec<LyricsText>),
    /// Several fields at once (the Tag Editor): standard fields by neutral id
    /// (`artist`, `year`) or by the native key the file uses (`TDRC`), custom
    /// fields by name. Empty values remove the field.
    Fields(BTreeMap<String, Vec<String>>),
    /// The embedded pictures of the tag the library reads (the Artwork Manager).
    Pictures(PictureEdit),
}

/// What [`Edit::Pictures`] writes.
#[derive(Debug, Clone)]
pub enum PictureEdit {
    /// Turned into a [`PictureEdit::List`] against the file's pictures once
    /// the tag to write is known; `image` is the content of the action's image.
    Action { action: PictureAction, image: Option<Arc<Vec<u8>>> },
    /// Every picture the tag holds afterwards, in order.
    List(Vec<NewPicture>),
}

/// Longest value of a standard field, in characters.
const MAX_STANDARD_VALUE_CHARS: usize = 10_000;

/// What one key of [`Edit::Fields`] writes to.
#[derive(Debug, Clone)]
enum Target {
    /// A standard field by neutral id.
    Standard(&'static WritableField),
    /// A standard field addressed by a native key, which must be the key this
    /// file uses for it (e.g. `TDRC` only in ID3v2.4 tags).
    Native(&'static WritableField, String),
    /// One of a field's [`tag_fields::id3_alternates`] frames, by name: only
    /// that frame changes. ID3v2 only.
    Frame(&'static WritableField, String),
    /// A custom field.
    Custom(String),
}

impl Target {
    fn parse(key: &str) -> Result<Target, String> {
        if key == "favorite" {
            return Ok(Target::Custom(crate::library::favorites::PULSAR_FIELD.to_string()));
        }
        if let Some(def) = tags::by_id(key) {
            return tag_fields::writable(def.id)
                .map(Target::Standard)
                .ok_or_else(|| format!("\"{}\" can't be written yet", def.name));
        }
        if let Some(def) = tags::lookup(key) {
            return match tag_fields::writable(def.id) {
                Some(w) if tag_fields::id3_alternates(w.id).contains(&key) => Ok(Target::Frame(w, key.to_string())),
                Some(w) => Ok(Target::Native(w, key.to_string())),
                None => Err(format!("\"{}\" can't be written yet", def.name)),
            };
        }
        let name = field_name(key);
        validate_field_name(name)?;
        Ok(Target::Custom(name.to_string()))
    }

    /// The neutral id of a standard field.
    fn id(&self) -> Option<&'static str> {
        match self {
            Target::Standard(w) | Target::Native(w, _) => Some(w.id),
            Target::Frame(..) | Target::Custom(_) => None,
        }
    }
}

/// Values a snapshot holds for a standard field: every key of the field
/// (`all`), or only the first key in the row's order, as the library shows it.
fn values_by_id(snapshot: &FileSnapshot, id: &str, all: bool) -> Vec<String> {
    let rank = |k: &str| tags::lookup(k).and_then(|d| d.keys.iter().position(|x| *x == k)).unwrap_or(usize::MAX);
    let keys: Vec<&String> = snapshot
        .tags
        .iter()
        .map(|(k, _)| k)
        .filter(|k| tags::lookup(k).is_some_and(|d| d.id == id))
        .collect();
    let first = keys.iter().min_by_key(|k| rank(k)).map(|k| k.as_str());
    snapshot
        .tags
        .iter()
        .filter(|(k, _)| if all { keys.contains(&k) } else { Some(k.as_str()) == first })
        .map(|(_, v)| v.clone())
        .collect()
}

/// "007" → "7"; other text as written (ID3 "A1").
fn normalize_position(value: &str) -> String {
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        let trimmed = value.trim_start_matches('0');
        if trimmed.is_empty() { "0".into() } else { trimmed.into() }
    } else {
        value.to_string()
    }
}

/// A lyrics value as the library stores it, for comparing what was asked
/// with what a file reads back: (ID3v2 frame kind, language, description,
/// content). Synchronized content is compared line by line.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct StoredLyrics {
    synced_frame: bool,
    language: String,
    description: String,
    text: String,
    /// Time, text, section break after.
    lines: Vec<(u64, String, bool)>,
}

/// What a file holds for the keys an edit touches.
enum ReadBack {
    Values(Vec<String>),
    Lyrics(Vec<StoredLyrics>),
    /// Per target of [`Edit::Fields`], in order.
    Fields(Vec<Vec<String>>),
    /// Every picture of the snapshot.
    Pictures(Vec<PictureKey>),
}

/// Every native key the library reads lyrics from.
fn lyrics_keys() -> impl Iterator<Item = &'static str> {
    ["lyrics", "synced_lyrics"]
        .into_iter()
        .filter_map(tags::by_id)
        .flat_map(|d| d.keys.iter().copied())
}

fn is_lyrics_key(key: &str) -> bool {
    lyrics_keys().any(|k| k.eq_ignore_ascii_case(key))
}

/// Lines as LRC text (how formats without synchronized frames keep them); a
/// blank line marks a section break.
fn lines_to_lrc(lines: &[LyricLine]) -> String {
    lines
        .iter()
        .map(|l| {
            let gap = if l.break_after { "\n" } else { "" };
            format!("{}{}{gap}", scanner::lrc_stamp(l.time_ms.min(u32::MAX as u64) as u32), l.text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Edit {
    /// Check and normalize what is asked (trimmed text, lower-case language,
    /// lines sorted by time).
    fn cleaned(&self) -> Result<Edit, String> {
        match self {
            Edit::Field { name, values } => {
                validate_field_name(name)?;
                Ok(Edit::Field { name: name.clone(), values: clean_values(values)? })
            }
            Edit::Lyrics(list) => {
                let mut out = Vec::with_capacity(list.len());
                for l in list {
                    let language = match l.language.trim() {
                        "" => "xxx".to_string(),
                        code if code.len() == 3 && code.chars().all(|c| c.is_ascii_alphabetic()) => code.to_ascii_lowercase(),
                        code => return Err(format!("\"{code}\" is not a three-letter language code (e.g. eng)")),
                    };
                    let description = l.description.trim().to_string();
                    if description.contains('\0') || description.chars().count() > MAX_DESCRIPTION_CHARS {
                        return Err(format!("descriptions are limited to {MAX_DESCRIPTION_CHARS} characters without NUL"));
                    }
                    let (text, lines) = if l.synced {
                        let mut lines: Vec<LyricLine> = l
                            .lines
                            .iter()
                            .map(|line| {
                                let text = line.text.split(['\r', '\n']).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
                                LyricLine {
                                    time_ms: line.time_ms.min(u32::MAX as u64),
                                    break_after: line.break_after && !text.is_empty(),
                                    text,
                                }
                            })
                            .collect();
                        lines.sort_by_key(|line| line.time_ms);
                        if let Some(last) = lines.last_mut() {
                            last.break_after = false;
                        }
                        if lines.iter().all(|line| line.text.is_empty()) {
                            return Err("synchronized lyrics need at least one line with text".into());
                        }
                        (String::new(), lines)
                    } else {
                        let text = l.text.trim().replace("\r\n", "\n");
                        if text.is_empty() {
                            return Err("lyrics can't be empty (remove the version instead)".into());
                        }
                        (text, Vec::new())
                    };
                    if text.contains('\0') || lines.iter().any(|line| line.text.contains('\0')) {
                        return Err("lyrics can't contain NUL characters".into());
                    }
                    let size = text.chars().count() + lines.iter().map(|line| line.text.chars().count() + 12).sum::<usize>();
                    if size > MAX_LYRICS_CHARS {
                        return Err(format!("lyrics are limited to {MAX_LYRICS_CHARS} characters"));
                    }
                    out.push(LyricsText { language, description, synced: l.synced, text, lines });
                }
                Ok(Edit::Lyrics(out))
            }
            Edit::Fields(changes) => {
                if changes.is_empty() {
                    return Err("no fields to write".into());
                }
                let mut out = BTreeMap::new();
                for (key, values) in changes {
                    let target = Target::parse(key)?;
                    let values = match &target {
                        Target::Custom(_) => clean_values(values)?,
                        Target::Standard(w) | Target::Native(w, _) | Target::Frame(w, _) => {
                            let mut cleaned = Vec::new();
                            for v in values {
                                let v = v.trim();
                                if v.is_empty() {
                                    continue;
                                }
                                if v.contains('\0') {
                                    return Err("values can't contain NUL characters".into());
                                }
                                if v.chars().count() > MAX_STANDARD_VALUE_CHARS {
                                    return Err(format!("values are limited to {MAX_STANDARD_VALUE_CHARS} characters"));
                                }
                                cleaned.push(if tag_fields::position_partner(w.id).is_some() { normalize_position(v) } else { v.replace("\r\n", "\n") });
                            }
                            if tag_fields::position_partner(w.id).is_some() && cleaned.len() > 1 {
                                return Err("track and disc numbers hold one value".into());
                            }
                            cleaned
                        }
                    };
                    let canonical = match &target {
                        Target::Standard(w) => w.id.to_string(),
                        Target::Native(_, key) | Target::Frame(_, key) => key.clone(),
                        Target::Custom(name) => name.clone(),
                    };
                    if out.insert(canonical.clone(), values).is_some() {
                        return Err(format!("\"{canonical}\" is listed twice"));
                    }
                }
                let ids: Vec<&str> = out.keys().filter_map(|k| Target::parse(k).ok()?.id()).collect();
                if ids.len() != ids.iter().collect::<std::collections::HashSet<_>>().len() {
                    return Err("a field is listed twice (by its id and by a native key)".into());
                }
                Ok(Edit::Fields(out))
            }
            Edit::Pictures(PictureEdit::Action { action, image }) => {
                if matches!(action, PictureAction::Set { .. }) && image.is_none() {
                    return Err("the image wasn't loaded".into());
                }
                Ok(self.clone())
            }
            Edit::Pictures(PictureEdit::List(list)) => {
                for p in list {
                    if art::sniff(&p.data).is_none() {
                        return Err("a picture isn't a supported image".into());
                    }
                    if p.data.len() > pictures::MAX_PICTURE_BYTES {
                        return Err("pictures are limited to 16 MB".into());
                    }
                    if p.description.contains('\0') {
                        return Err("picture descriptions can't contain NUL characters".into());
                    }
                }
                Ok(self.clone())
            }
        }
    }

    /// Track/disc number and total share one native key in most formats:
    /// add the partner of a changed one with its current values.
    fn with_partners(&self, before: &FileSnapshot) -> Edit {
        let Edit::Fields(changes) = self else { return self.clone() };
        let mut out = changes.clone();
        for key in changes.keys() {
            let Some(id) = Target::parse(key).ok().and_then(|t| t.id()) else { continue };
            if let Some(partner) = tag_fields::position_partner(id) {
                let present = out.keys().any(|k| Target::parse(k).ok().and_then(|t| t.id()) == Some(partner));
                if !present {
                    out.insert(partner.to_string(), values_by_id(before, partner, false));
                }
            }
        }
        Edit::Fields(out)
    }

    /// The parsed targets of a [`Edit::Fields`] edit with their values.
    fn targets(&self) -> Vec<(Target, Vec<String>)> {
        let Edit::Fields(changes) = self else { return Vec::new() };
        changes.iter().filter_map(|(k, v)| Target::parse(k).ok().map(|t| (t, v.clone()))).collect()
    }

    /// Whether the edit changes values of this native key.
    fn touches(&self, key: &str) -> bool {
        match self {
            Edit::Field { name, .. } => field_name(key).eq_ignore_ascii_case(name),
            Edit::Lyrics(_) => is_lyrics_key(key),
            Edit::Pictures(_) => false,
            Edit::Fields(_) => self.targets().iter().any(|(t, _)| match t {
                Target::Custom(name) => field_name(key).eq_ignore_ascii_case(name),
                Target::Frame(_, frame) => frame == key,
                Target::Standard(w) | Target::Native(w, _) => {
                    tags::lookup(key).is_some_and(|d| d.id == w.id)
                        || tag_fields::keys_to_clear(w.id).iter().any(|k| k.eq_ignore_ascii_case(key))
                }
            }),
        }
    }

    /// Format rules that depend on the file's tag type.
    fn check_method(&self, method: Method) -> Result<(), String> {
        if let Edit::Pictures(PictureEdit::List(list)) = self {
            let formats_ok = |allowed: &[&str]| list.iter().all(|p| art::sniff(&p.data).is_some_and(|f| allowed.contains(&f)));
            match method {
                Method::Mp4 if !formats_ok(&["jpg", "png", "gif", "bmp"]) => {
                    return Err("MP4 files hold JPEG, PNG, GIF or BMP pictures".into())
                }
                Method::Ape if !formats_ok(&["jpg", "png", "gif", "bmp"]) => {
                    return Err("APE tags hold JPEG, PNG, GIF or BMP pictures".into())
                }
                Method::Ape => {
                    let mut seen = std::collections::HashSet::new();
                    if list.iter().any(|p| !seen.insert(p.pic_type)) {
                        return Err("APE tags hold one picture per type".into());
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        if let Edit::Fields(_) = self {
            for (target, _) in self.targets() {
                if let Target::Frame(_, frame) = &target {
                    if method != Method::Id3 {
                        return Err(format!("{frame} is an ID3v2 frame; this file has a {} tag", method.label()));
                    }
                    continue;
                }
                let Some(w) = (match &target {
                    Target::Standard(w) | Target::Native(w, _) => Some(*w),
                    Target::Frame(..) | Target::Custom(_) => None,
                }) else {
                    continue;
                };
                let supported = match method {
                    Method::Id3 => w.id3 != Id3::None,
                    Method::Vorbis => !w.vorbis.is_empty(),
                    Method::Mp4 => w.mp4 != Mp4::None,
                    Method::Ape => !w.ape.is_empty(),
                };
                if !supported {
                    let name = tags::by_id(w.id).map_or(w.id, |d| d.name);
                    return Err(format!("{name} can't be stored in this file's {} tag", method.label()));
                }
                if let Target::Native(_, key) = &target {
                    if method != Method::Id3 && !native_key(w, method).iter().any(|k| k.eq_ignore_ascii_case(key)) {
                        return Err(format!("\"{key}\" isn't the key this file's {} tag uses for this field", method.label()));
                    }
                }
            }
            return Ok(());
        }
        let Edit::Lyrics(list) = self else { return Ok(()) };
        if method != Method::Id3 && list.len() > 1 {
            return Err("this file format holds a single lyrics text; keep one version".into());
        }
        let mut seen = std::collections::HashSet::new();
        for l in list {
            if !seen.insert((l.synced, l.language.clone(), l.description.to_lowercase())) {
                return Err(format!(
                    "two {} lyrics share the language \"{}\" and description \"{}\"; give one a different description",
                    if l.synced { "synchronized" } else { "unsynchronized" },
                    l.language,
                    l.description
                ));
            }
        }
        Ok(())
    }

    /// What the library will read for the touched keys once written, in a
    /// comparable form.
    fn expected(&self, method: Method) -> Vec<StoredLyrics> {
        let Edit::Lyrics(list) = self else { return Vec::new() };
        let mut out: Vec<StoredLyrics> = list
            .iter()
            .map(|l| match (method, l.synced) {
                (Method::Id3, true) => StoredLyrics {
                    synced_frame: true,
                    language: l.language.clone(),
                    description: l.description.clone(),
                    text: String::new(),
                    lines: l.lines.iter().map(|x| (x.time_ms, x.text.clone(), x.break_after)).collect(),
                },
                (Method::Id3, false) => StoredLyrics {
                    synced_frame: false,
                    language: l.language.clone(),
                    description: l.description.clone(),
                    text: l.text.clone(),
                    lines: Vec::new(),
                },
                (_, synced) => StoredLyrics {
                    synced_frame: false,
                    language: String::new(),
                    description: String::new(),
                    text: if synced { lines_to_lrc(&l.lines) } else { l.text.clone() },
                    lines: Vec::new(),
                },
            })
            .collect();
        out.sort();
        out
    }

    /// The touched values a snapshot holds, comparable with [`Edit::expected`].
    fn read_back(&self, snapshot: &FileSnapshot) -> ReadBack {
        match self {
            Edit::Pictures(_) => ReadBack::Pictures(snapshot.pictures.clone()),
            Edit::Field { name, .. } => ReadBack::Values(values_of(&snapshot.tags, name)),
            Edit::Fields(_) => ReadBack::Fields(
                self.targets()
                    .into_iter()
                    .map(|(t, _)| match t {
                        Target::Custom(name) => values_of(&snapshot.tags, &name),
                        Target::Frame(_, frame) => snapshot.tags.iter().filter(|(k, _)| *k == frame).map(|(_, v)| v.clone()).collect(),
                        Target::Standard(w) | Target::Native(w, _) => values_by_id(snapshot, w.id, true),
                    })
                    .collect(),
            ),
            Edit::Lyrics(_) => {
                let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
                let mut out = Vec::new();
                for (key, value) in &snapshot.tags {
                    let index = counts.entry(key.as_str()).or_insert(0);
                    let i = *index;
                    *index += 1;
                    if !is_lyrics_key(key) {
                        continue;
                    }
                    let meta = snapshot.lyrics_meta.iter().find(|m| m.key == *key && m.index == i);
                    let (language, description) = meta.map(|m| (m.language.clone(), m.description.clone())).unwrap_or_default();
                    let synced_frame = key == "SYLT";
                    out.push(StoredLyrics {
                        synced_frame,
                        language,
                        description,
                        text: if synced_frame { String::new() } else { value.clone() },
                        lines: if synced_frame {
                            lyrics_text::parse_lrc(value)
                                .unwrap_or_default()
                                .into_iter()
                                .map(|l| (l.time_ms, l.text, l.break_after))
                                .collect()
                        } else {
                            Vec::new()
                        },
                    });
                }
                out.sort();
                ReadBack::Lyrics(out)
            }
        }
    }

    /// Whether the snapshot already holds exactly what the edit asks.
    fn satisfied_by(&self, snapshot: &FileSnapshot, method: Method) -> bool {
        match (self, self.read_back(snapshot)) {
            (Edit::Field { values, .. }, ReadBack::Values(current)) => current == *values,
            (Edit::Lyrics(_), ReadBack::Lyrics(current)) => current == self.expected(method),
            (Edit::Fields(_), ReadBack::Fields(current)) => {
                current == self.targets().into_iter().map(|(_, v)| v).collect::<Vec<_>>()
            }
            (Edit::Pictures(PictureEdit::List(list)), ReadBack::Pictures(current)) => {
                let tag = format!("{:?}", method.tag_type());
                let mut current: Vec<PictureKey> = current.into_iter().filter(|p| p.0 == tag).collect();
                current.sort();
                current == expected_pictures(list, method)
            }
            _ => false,
        }
    }

    /// For logs: "LOVE RATING = [\"L\"]", "lyrics (2 versions)".
    pub fn describe(&self) -> String {
        match self {
            Edit::Field { name, values } => format!("{name} = {values:?}"),
            Edit::Lyrics(list) if list.is_empty() => "lyrics removed".into(),
            Edit::Lyrics(list) => format!("lyrics ({} version{})", list.len(), if list.len() == 1 { "" } else { "s" }),
            Edit::Pictures(PictureEdit::Action { action, .. }) => action.describe(),
            Edit::Pictures(PictureEdit::List(list)) => format!("pictures ({})", list.len()),
            Edit::Fields(changes) => {
                let names: Vec<String> = changes
                    .keys()
                    .map(|k| tags::by_id(k).map_or(k.clone(), |d| d.name.to_string()))
                    .collect();
                names.join(", ")
            }
        }
    }

    fn id3_frames(&self) -> Vec<LyricsFrame> {
        let Edit::Lyrics(list) = self else { return Vec::new() };
        list.iter()
            .map(|l| LyricsFrame {
                language: l.language.clone(),
                description: l.description.clone(),
                // A section break is a trailing line break on the entry, as taggers write it.
                lines: l.synced.then(|| {
                    l.lines
                        .iter()
                        .map(|x| (x.time_ms as u32, if x.break_after { format!("{}\r\n", x.text) } else { x.text.clone() }))
                        .collect()
                }),
                text: l.text.clone(),
            })
            .collect()
    }

    /// The one value formats without lyrics frames store (None = none).
    fn single_lyrics_value(&self) -> Option<String> {
        let Edit::Lyrics(list) = self else { return None };
        list.first().map(|l| if l.synced { lines_to_lrc(&l.lines) } else { l.text.clone() })
    }
}

/// How the library will read `list` back from a tag written by `method`
/// (sorted [`PictureKey`]s): MP4 pictures have no type, APE ones get their
/// MIME type from the data, others keep the MIME type as written.
fn expected_pictures(list: &[NewPicture], method: Method) -> Vec<PictureKey> {
    let tag = format!("{:?}", method.tag_type());
    let mut out: Vec<PictureKey> = list
        .iter()
        .map(|p| {
            let pic_type = if method == Method::Mp4 { PictureType::Other } else { p.pic_type };
            let mime = match method {
                Method::Ape => art::sniff(&p.data).map(art::mime_type).unwrap_or_default().to_string(),
                _ => MimeType::from_str(&p.mime).as_str().to_string(),
            };
            (tag.clone(), format!("{pic_type:?}"), mime, *blake3::hash(&p.data).as_bytes())
        })
        .collect();
    out.sort();
    out
}

fn lofty_picture(p: &NewPicture) -> Picture {
    let description = (!p.description.is_empty()).then(|| p.description.clone());
    Picture::new_unchecked(p.pic_type, Some(MimeType::from_str(&p.mime)), description, p.data.to_vec())
}

/// Replace every picture of a FLAC file or Ogg tag with `list`.
fn set_ogg_pictures(storage: &mut impl OggPictureStorage, list: &[NewPicture]) -> Result<(), String> {
    storage.remove_pictures();
    for p in list {
        storage.insert_picture(lofty_picture(p), None).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The pictures [`Edit::Pictures`] writes, once resolved.
fn picture_list(edit: &Edit) -> Option<&[NewPicture]> {
    match edit {
        Edit::Pictures(PictureEdit::List(list)) => Some(list),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Errors and results
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub enum WriteError {
    /// The file isn't what the library last read; a rescan is needed first.
    ChangedOnDisk,
    /// The file can't be written safely; nothing was attempted.
    Refused(String),
    /// A step failed. Unless `message` says otherwise, the original is untouched.
    Failed { step: &'static str, message: String },
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChangedOnDisk => {
                write!(f, "the file changed on disk since the last scan; Pulsar is rescanning it, try again afterwards")
            }
            Self::Refused(m) => write!(f, "{m}"),
            Self::Failed { step, message } => write!(f, "{message} (while {step})"),
        }
    }
}

fn failed(step: &'static str, message: impl fmt::Display) -> WriteError {
    WriteError::Failed { step, message: message.to_string() }
}

/// A user-facing reason for an I/O error, naming files held by other programs.
fn io_reason(e: &io::Error) -> String {
    match e.raw_os_error() {
        Some(32) if cfg!(windows) => "the file is in use by another program".into(),
        Some(5) if cfg!(windows) => "access was denied (the file may be open in another program)".into(),
        _ => e.to_string(),
    }
}

/// A file after a successful swap, before the database is updated.
pub struct Written {
    /// What the library reads from the new file.
    pub snapshot: FileSnapshot,
    /// New mtime (ms) and size, for change detection.
    pub mtime: i64,
    pub file_size: i64,
}

pub enum Outcome {
    /// The field already had these values; nothing was written.
    Unchanged,
    /// Written and committed.
    Written,
}

// ---------------------------------------------------------------------------
// The protocol
// ---------------------------------------------------------------------------

/// How a file's field is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Method {
    /// Byte-preserving splice of the ID3v2 tag (at the file start, or in a
    /// WAV/AIFF `ID3 ` chunk).
    Id3,
    Vorbis,
    Mp4,
    Ape,
}

impl Method {
    fn label(self) -> &'static str {
        match self {
            Method::Id3 => "ID3v2",
            Method::Vorbis => "Vorbis comment",
            Method::Mp4 => "MP4",
            Method::Ape => "APE",
        }
    }

    fn tag_type(self) -> TagType {
        match self {
            Method::Id3 => TagType::Id3v2,
            Method::Vorbis => TagType::VorbisComments,
            Method::Mp4 => TagType::Mp4Ilst,
            Method::Ape => TagType::Ape,
        }
    }
}

/// The method for writing into the tag the library reads. Writing into any
/// other tag would change what the library reads from the file, so that is
/// refused.
fn method_for(file_type: FileType, tag_type: Option<TagType>) -> Result<Method, String> {
    use FileType as F;
    match (file_type, tag_type) {
        (F::Mpeg | F::Aac | F::Wav | F::Aiff, Some(TagType::Id3v2)) | (F::Mpeg | F::Aac, None) => Ok(Method::Id3),
        (F::Flac | F::Vorbis | F::Opus, Some(TagType::VorbisComments) | None) => Ok(Method::Vorbis),
        (F::Mp4, Some(TagType::Mp4Ilst) | None) => Ok(Method::Mp4),
        (F::Mpeg, Some(TagType::Ape)) => Ok(Method::Ape),
        (_, Some(TagType::Id3v1)) => Err("the file only has an ID3v1 tag, which can't hold custom fields".into()),
        (_, Some(TagType::RiffInfo)) => Err("the file's tags are RIFF INFO, which can't hold custom fields".into()),
        (_, Some(TagType::AiffText)) => Err("the file's tags are AIFF text chunks, which can't hold custom fields".into()),
        (F::Wav | F::Aiff, None) => Err("the file has no ID3v2 chunk to write into".into()),
        (t, _) => Err(format!("writing tags to {t:?} files isn't supported")),
    }
}

/// Set `field` of the file at `path` to `values` (empty = remove the field);
/// see [`write_file`].
#[cfg(test)]
pub fn write_field(
    path: &Path,
    expected: (i64, i64),
    field: &str,
    values: &[String],
    commit: impl FnOnce(&Written) -> AppResult<()>,
) -> Result<Outcome, WriteError> {
    let edit = Edit::Field { name: field.to_string(), values: values.to_vec() };
    write_file(path, expected, &edit, commit)
}

/// Apply `edit` to the file at `path`, following the protocol in the module
/// docs. `expected` is the (mtime ms, size) the library has for the file.
/// `commit` updates the database after the swap; if it fails, the original
/// file is restored.
pub fn write_file(
    path: &Path,
    expected: (i64, i64),
    edit: &Edit,
    commit: impl FnOnce(&Written) -> AppResult<()>,
) -> Result<Outcome, WriteError> {
    let edit = edit.cleaned().map_err(WriteError::Refused)?;

    // 1. Preconditions.
    let meta = fs::metadata(path).map_err(|e| failed("checking the file", io_reason(&e)))?;
    if (scanner::mtime_ms(&meta), meta.len() as i64) != expected {
        return Err(WriteError::ChangedOnDisk);
    }
    if meta.permissions().readonly() {
        return Err(WriteError::Refused("the file is read-only".into()));
    }
    let tmp = sibling(path, TEMP_SUFFIX);
    let bak = sibling(path, BACKUP_SUFFIX);
    if bak.exists() {
        return Err(WriteError::Refused(format!(
            "a backup from an interrupted write is next to the file ({}); compare the two and delete one first",
            bak.display()
        )));
    }
    let Some(prepared) = prepare(path, edit)? else {
        return Ok(Outcome::Unchanged);
    };

    // 2–3. Edit a temporary copy and check it.
    let _ = fs::remove_file(&tmp); // a stale copy never replaced anything
    let after = match prepared.write_to(path, &tmp) {
        Ok(after) => after,
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    };

    // 4. Swap it in, keeping the original as the backup.
    if let Err(e) = platform::replace(path, &tmp, Some(&bak)) {
        let _ = fs::remove_file(&tmp);
        return Err(failed("replacing the file", io_reason(&e)));
    }

    // 5. Database, then commit or roll back.
    let written = fs::metadata(path)
        .map_err(|e| e.to_string())
        .map(|m| Written { snapshot: after, mtime: scanner::mtime_ms(&m), file_size: m.len() as i64 });
    let outcome = match written {
        Ok(written) => commit(&written).map_err(|e| e.to_string()),
        Err(e) => Err(e),
    };
    match outcome {
        Ok(()) => {
            if let Err(e) = fs::remove_file(&bak) {
                log::warn!("tag write: could not delete the backup {}: {e}", bak.display());
            }
            Ok(Outcome::Written)
        }
        Err(reason) => match restore(path, &bak) {
            Ok(()) => Err(failed("updating the library", format!("{reason}; the original file was restored"))),
            Err(e) => {
                log::error!(
                    "tag write: could not restore {} from {}: {e}",
                    path.display(),
                    bak.display()
                );
                Err(failed(
                    "updating the library",
                    format!(
                        "{reason}; the original could not be put back ({e}) and is kept as {}",
                        bak.display()
                    ),
                ))
            }
        },
    }
}

/// An edit checked against the file it will be applied to.
struct Prepared {
    before: FileSnapshot,
    file_type: FileType,
    method: Method,
    edit: Edit,
}

impl Prepared {
    /// Write the edited copy of `src` to `dst` and check it.
    fn write_to(&self, src: &Path, dst: &Path) -> Result<FileSnapshot, WriteError> {
        edit_copy(src, dst, self.file_type, self.method, &self.edit)
            .and_then(|()| verify(src, dst, &self.before, self.method, &self.edit))
    }
}

/// Read the file, pick the tag to write, resolve and check the edit. `None`
/// when the file already holds what the edit asks.
fn prepare(path: &Path, edit: Edit) -> Result<Option<Prepared>, WriteError> {
    let before = scanner::snapshot_file(path, None)
        .map_err(|e| WriteError::Refused(format!("the file can't be read: {e}")))?;
    let file_type = before
        .file_type
        .ok_or_else(|| WriteError::Refused("unknown file type".into()))?;
    let method = method_for(file_type, before.tag_type).map_err(WriteError::Refused)?;
    let edit = edit.with_partners(&before);
    let edit = match edit {
        Edit::Pictures(PictureEdit::Action { action, image }) => {
            let current: Vec<Picture> = scanner::file_pictures(path)
                .map_err(|e| WriteError::Refused(format!("the file can't be read: {e}")))?
                .into_iter()
                .filter(|(t, _)| *t == method.tag_type())
                .map(|(_, p)| p)
                .collect();
            let list = pictures::resolve(&action, &current, method != Method::Mp4, image.as_ref()).map_err(WriteError::Refused)?;
            Edit::Pictures(PictureEdit::List(list)).cleaned().map_err(WriteError::Refused)?
        }
        edit => edit,
    };
    edit.check_method(method).map_err(WriteError::Refused)?;
    if edit.satisfied_by(&before, method) {
        return Ok(None);
    }
    Ok(Some(Prepared { before, file_type, method, edit }))
}

/// Write an edited copy of `src` to `dst`, with the same edit and read-back
/// check as [`write_file`] but no swap and no database: for files outside the
/// library (Sync's copies, which `src` is one of). `Unchanged`: `src`
/// already holds what the edit asks, and nothing was written.
pub fn edit_into(src: &Path, dst: &Path, edit: &Edit) -> Result<Outcome, WriteError> {
    let edit = edit.cleaned().map_err(WriteError::Refused)?;
    let Some(prepared) = prepare(src, edit)? else {
        return Ok(Outcome::Unchanged);
    };
    let _ = fs::remove_file(dst);
    match prepared.write_to(src, dst) {
        Ok(_) => Ok(Outcome::Written),
        Err(e) => {
            let _ = fs::remove_file(dst);
            Err(e)
        }
    }
}

/// Every lyrics text of a file, to write into another file (Sync's
/// converted copies). ID3v2 frames keep their language and description.
pub fn lyrics_of(snapshot: &FileSnapshot) -> Vec<LyricsText> {
    let ReadBack::Lyrics(list) = Edit::Lyrics(Vec::new()).read_back(snapshot) else {
        return Vec::new();
    };
    list.into_iter()
        .filter(|l| !l.text.trim().is_empty() || !l.lines.is_empty())
        .map(|l| LyricsText {
            language: if l.language == "xxx" { String::new() } else { l.language },
            description: l.description,
            synced: l.synced_frame,
            text: l.text,
            lines: l.lines.into_iter().map(|(time_ms, text, break_after)| LyricLine { time_ms, text, break_after }).collect(),
        })
        .collect()
}

/// Every picture of the tag the library reads from `path`, to write into
/// another file (Sync's converted copies).
pub fn pictures_of(path: &Path) -> Result<Vec<NewPicture>, String> {
    let snapshot = scanner::snapshot_file(path, None)?;
    let tag = snapshot.tag_type;
    Ok(scanner::file_pictures(path)?
        .into_iter()
        .filter(|(t, _)| tag.is_none() || Some(*t) == tag)
        .map(|(_, p)| NewPicture {
            pic_type: p.pic_type(),
            mime: p.mime_type().map(|m| m.as_str().to_string()).unwrap_or_default(),
            description: p.description().unwrap_or_default().to_string(),
            data: Arc::new(p.data().to_vec()),
        })
        .collect())
}

/// Swap the backup back over the new file.
fn restore(path: &Path, bak: &Path) -> io::Result<()> {
    platform::replace(path, bak, None).or_else(|_| fs::rename(bak, path))
}

fn edit_copy(src: &Path, tmp: &Path, file_type: FileType, method: Method, edit: &Edit) -> Result<(), WriteError> {
    let result = match method {
        Method::Id3 => write_id3_copy(src, tmp, file_type, edit),
        _ => write_lofty_copy(src, tmp, file_type, method, edit),
    };
    result.map_err(|e| failed("editing a temporary copy", e))
}

/// Read the copy back and compare it with the original. Returns the copy's snapshot.
fn verify(src: &Path, tmp: &Path, before: &FileSnapshot, method: Method, edit: &Edit) -> Result<FileSnapshot, WriteError> {
    let check = |m: String| failed("checking the edited copy", m);
    let after = scanner::snapshot_file(tmp, before.file_type).map_err(check)?;
    if after.tag_type.is_some_and(|t| t != method.tag_type()) {
        return Err(check(format!("the library would read a different tag ({:?})", after.tag_type)));
    }
    if !edit.satisfied_by(&after, method) {
        let got = match edit.read_back(&after) {
            ReadBack::Values(values) => format!("{values:?}"),
            ReadBack::Fields(fields) => format!("{fields:?}"),
            ReadBack::Lyrics(lyrics) => format!("{} lyrics value(s) that differ from what was written", lyrics.len()),
            ReadBack::Pictures(p) => format!("{} picture(s) that differ from what was written", p.len()),
        };
        return Err(check(format!("{} reads back as {got}", edit.describe())));
    }
    let others = |s: &FileSnapshot| -> BTreeMap<String, Vec<String>> {
        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (k, v) in s.tags.iter().filter(|(k, _)| !edit.touches(k)) {
            map.entry(k.clone()).or_default().push(v.clone());
        }
        map
    };
    if others(before) != others(&after) {
        return Err(check("other tag values would change".into()));
    }
    // A picture edit was checked above for the tag it writes; pictures in any
    // other tag must stay as they are.
    let tag = format!("{:?}", method.tag_type());
    let other_pictures = |s: &FileSnapshot| -> Vec<PictureKey> {
        s.pictures.iter().filter(|p| picture_list(edit).is_none() || p.0 != tag).cloned().collect()
    };
    if other_pictures(before) != other_pictures(&after) {
        return Err(check("embedded pictures would change".into()));
    }
    if (before.duration_ms, before.sample_rate, before.channels) != (after.duration_ms, after.sample_rate, after.channels) {
        return Err(check("the audio properties would change".into()));
    }
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or_default();
    let original = audio_identity(src, before.file_type, ext)
        .map_err(|e| check(format!("the original's audio can't be read: {e}")))?;
    let copy = audio_identity(tmp, before.file_type, ext)
        .map_err(|e| check(format!("the copy's audio can't be read: {e}")))?;
    if original != copy {
        return Err(check("the audio data would change".into()));
    }
    Ok(after)
}

/// A hash that is equal for two files exactly when their audio is byte-identical.
/// `ext` is the original file's extension (a hint for the demuxer).
fn audio_identity(path: &Path, file_type: Option<FileType>, ext: &str) -> Result<[u8; 32], String> {
    match file_type {
        Some(FileType::Wav) => pcm_fingerprint(path, true),
        Some(FileType::Aiff) => pcm_fingerprint(path, false),
        _ => audio_fingerprint(path, ext),
    }
}

/// BLAKE3 of every audio packet (track, timestamp, bytes) in a file, as
/// demuxed by symphonia: equal fingerprints mean byte-identical audio.
fn audio_fingerprint(path: &Path, ext: &str) -> Result<[u8; 32], String> {
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = File::open(path).map_err(|e| io_reason(&e))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let mut format = symphonia::default::get_probe()
        .format(&hint, stream, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| e.to_string())?
        .format;
    let mut hasher = blake3::Hasher::new();
    let mut packets = 0u64;
    loop {
        match format.next_packet() {
            Ok(p) => {
                hasher.update(&p.track_id().to_le_bytes());
                hasher.update(&p.ts().to_le_bytes());
                hasher.update(&(p.data.len() as u64).to_le_bytes());
                hasher.update(&p.data);
                packets += 1;
            }
            Err(Error::IoError(e)) if e.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.to_string()),
        }
    }
    if packets == 0 {
        return Err("no audio packets".into());
    }
    Ok(*hasher.finalize().as_bytes())
}

/// BLAKE3 of the sample data chunk of a WAV (`data`) or AIFF (`SSND`) file.
/// Used instead of [`audio_fingerprint`] for these: symphonia's AIFF reader
/// reads 8 bytes past `SSND` into the next chunk's header, which an edited
/// `ID3 ` chunk after it legitimately changes.
fn pcm_fingerprint(path: &Path, little_endian: bool) -> Result<[u8; 32], String> {
    let mut file = File::open(path).map_err(|e| io_reason(&e))?;
    let len = file.metadata().map_err(|e| io_reason(&e))?.len();
    let wanted: &[u8; 4] = if little_endian { b"data" } else { b"SSND" };
    let (chunk, _, size) = find_chunk(&mut file, len, little_endian, wanted)?.ok_or("no sample data chunk")?;
    file.seek(SeekFrom::Start(chunk + 8)).map_err(|e| e.to_string())?;
    let mut hasher = blake3::Hasher::new();
    io::copy(&mut (&mut file).take(size), &mut hasher).map_err(|e| e.to_string())?;
    Ok(*hasher.finalize().as_bytes())
}

// ---------------------------------------------------------------------------
// ID3v2 (byte-preserving)
// ---------------------------------------------------------------------------

fn read_at(file: &mut File, offset: u64, len: u64) -> io::Result<Vec<u8>> {
    let mut buf = vec![0u8; len as usize];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut buf)?;
    Ok(buf)
}

/// A top-level chunk `wanted` (ASCII case-insensitive) in a RIFF (WAV,
/// little-endian sizes) or IFF (AIFF, big-endian) file: (chunk header offset,
/// chunk id as spelled in the file, data length).
fn find_chunk(
    file: &mut File,
    len: u64,
    little_endian: bool,
    wanted: &[u8; 4],
) -> Result<Option<(u64, [u8; 4], u64)>, String> {
    let head = read_at(file, 0, 12).map_err(|e| e.to_string())?;
    let valid = if little_endian {
        &head[..4] == b"RIFF" && &head[8..12] == b"WAVE"
    } else {
        &head[..4] == b"FORM" && (&head[8..12] == b"AIFF" || &head[8..12] == b"AIFC")
    };
    if !valid {
        return Err("unexpected container header".into());
    }
    let mut pos = 12u64;
    while pos + 8 <= len {
        let h = read_at(file, pos, 8).map_err(|e| e.to_string())?;
        let id = [h[0], h[1], h[2], h[3]];
        let size = [h[4], h[5], h[6], h[7]];
        let size = if little_endian { u32::from_le_bytes(size) } else { u32::from_be_bytes(size) } as u64;
        if id.eq_ignore_ascii_case(wanted) {
            if pos + 8 + size > len {
                return Err(format!("the {} chunk is truncated", String::from_utf8_lossy(wanted).trim()));
            }
            return Ok(Some((pos, id, size)));
        }
        pos += 8 + size + (size & 1);
    }
    Ok(None)
}

/// The complete ID3v2 tag of a file, read only (the Tag Editor's Detail view).
/// `None`: the file has none. An error: a tag Pulsar's frame parser refuses.
pub(crate) fn read_id3_tag(path: &Path, file_type: FileType) -> Result<Option<Vec<u8>>, String> {
    let io_err = |e: io::Error| io_reason(&e);
    let mut input = File::open(path).map_err(io_err)?;
    let len = input.metadata().map_err(io_err)?.len();
    match file_type {
        FileType::Wav | FileType::Aiff => {
            let Some((chunk, _, data_len)) = find_chunk(&mut input, len, file_type == FileType::Wav, b"ID3 ")? else {
                return Ok(None);
            };
            let header = id3_splice::parse_header(&read_at(&mut input, chunk + 8, 10.min(data_len)).map_err(io_err)?)?;
            let tag_len = 10 + header.size as u64;
            if tag_len > data_len {
                return Err("the ID3 tag overruns its chunk".into());
            }
            read_at(&mut input, chunk + 8, tag_len).map(Some).map_err(io_err)
        }
        _ => {
            if len < 10 {
                return Ok(None);
            }
            let head = read_at(&mut input, 0, 10).map_err(io_err)?;
            if !head.starts_with(b"ID3") {
                return Ok(None);
            }
            let tag_len = 10 + id3_splice::parse_header(&head)?.size as u64;
            if tag_len > len {
                return Err("the ID3 tag is truncated".into());
            }
            read_at(&mut input, 0, tag_len).map(Some).map_err(io_err)
        }
    }
}

/// Why `key` can't be removed from a file, if it can't: the same rule as
/// writing it. An ID3v2 frame id or a standard field Pulsar can't write yet
/// (`TSSE`) is refused.
pub fn check_removable(key: &str) -> Result<(), String> {
    Target::parse(key).map(|_| ())
}

/// The edited ID3v2 tag for `edit`.
fn id3_edit(tag: &[u8], edit: &Edit) -> Result<id3_splice::Edited, String> {
    match edit {
        Edit::Field { name, values } => id3_splice::set_txxx(tag, name, values),
        Edit::Lyrics(_) => id3_splice::set_lyrics(tag, &edit.id3_frames()),
        Edit::Fields(_) => id3_fields(tag, &edit.targets()),
        Edit::Pictures(PictureEdit::List(list)) => id3_pictures(tag, list),
        Edit::Pictures(PictureEdit::Action { .. }) => Err("internal error: unresolved picture edit".into()),
    }
}

/// Every `APIC` frame replaced by `list`, in order.
fn id3_pictures(tag: &[u8], list: &[NewPicture]) -> Result<id3_splice::Edited, String> {
    id3_splice::replace_frames(
        tag,
        |_, frame| Ok(frame.id == b"APIC"),
        |major, frames| {
            // Latin-1 descriptions (usually empty) need no Unicode encoding.
            let text: String = list.iter().map(|p| p.description.as_str()).collect();
            let latin1 = text.chars().all(|c| (c as u32) <= 0xff);
            let encoding = if latin1 { 0 } else { id3_splice::encoding_for(major, frames, &text) };
            let mut out = Vec::new();
            for p in list {
                out.extend(id3_splice::picture_frame(major, encoding, &p.mime, p.pic_type.as_u8(), &p.description, &p.data));
            }
            Ok(out)
        },
    )
}

/// A new ID3v2 tag for a file without one; `None` when there is nothing to write.
fn id3_new(edit: &Edit) -> Result<Option<Vec<u8>>, String> {
    match edit {
        Edit::Field { values, .. } if values.is_empty() => Ok(None),
        Edit::Field { name, values } => Ok(Some(id3_splice::new_tag(name, values))),
        Edit::Lyrics(list) if list.is_empty() => Ok(None),
        Edit::Lyrics(_) => id3_splice::new_lyrics_tag(&edit.id3_frames()).map(Some),
        Edit::Fields(changes) if changes.values().all(Vec::is_empty) => Ok(None),
        Edit::Fields(_) => id3_fields(&id3_splice::empty_tag(), &edit.targets()).map(|e| Some(e.tag)),
        Edit::Pictures(PictureEdit::List(list)) if list.is_empty() => Ok(None),
        Edit::Pictures(_) => id3_edit(&id3_splice::empty_tag(), edit).map(|e| Some(e.tag)),
    }
}

/// The key a standard field is written under in a non-ID3 tag (MP4 freeform
/// fields as their full `----:mean:name` key), for checking native keys.
fn native_key(w: &WritableField, method: Method) -> Vec<String> {
    match method {
        Method::Vorbis => vec![w.vorbis.to_string()],
        Method::Ape => vec![w.ape.to_string()],
        Method::Mp4 => match w.mp4 {
            Mp4::Atom(code) => vec![code.to_string()],
            Mp4::Freeform(name) => vec![format!("----:{ITUNES_MEAN}:{name}"), name.to_string()],
            Mp4::Position { disc: false, .. } => vec!["trkn".into()],
            Mp4::Position { disc: true, .. } => vec!["disk".into()],
            Mp4::None => Vec::new(),
        },
        Method::Id3 => Vec::new(),
    }
}

/// The ID3v2 frame (or TXXX description) a standard field uses in a tag of
/// this major version, or why it can't be stored there.
fn id3_key(w: &WritableField, major: u8) -> Result<String, String> {
    let name = || tags::by_id(w.id).map_or(w.id, |d| d.name);
    match w.id3 {
        Id3::Text(id) => Ok(id.into()),
        Id3::TextV24(id) if major >= 4 => Ok(id.into()),
        Id3::TextV24(_) => Err(format!("{} can't be stored in ID3v2.3 tags", name())),
        Id3::Date { v24, v23 } => Ok(if major >= 4 { v24 } else { v23 }.into()),
        Id3::Position { frame, .. } => Ok(frame.into()),
        Id3::Comment => Ok("COMM".into()),
        Id3::Txxx(desc) => Ok(desc.into()),
        Id3::None => Err(format!("{} can't be stored in ID3v2 tags", name())),
    }
}

/// Whether an ID3v2 frame holds one of `keys`: a frame with that id, or a
/// `TXXX` frame with that description (any case).
fn frame_has_key(major: u8, frame: &id3_splice::RawFrame<'_>, keys: &[&str]) -> Result<bool, String> {
    if frame.id == b"TXXX" {
        if !id3_splice::body_is_plain(major, frame.flags) {
            return Err("a TXXX frame is compressed or encrypted, so it can't be checked".into());
        }
        let desc = id3_splice::txxx_description(frame.body).ok_or("a TXXX frame is malformed")?;
        return Ok(keys.iter().any(|k| k.eq_ignore_ascii_case(&desc)));
    }
    Ok(keys.iter().any(|k| k.len() == 4 && k.as_bytes() == frame.id))
}

/// Several fields of an ID3v2 tag: every frame of a changed field is removed
/// and one new frame per field appended (nothing for removed fields).
fn id3_fields(tag: &[u8], targets: &[(Target, Vec<String>)]) -> Result<id3_splice::Edited, String> {
    // Keys whose frames go (per target, the field's keys or the custom name).
    let clear: Vec<Vec<String>> = targets
        .iter()
        .map(|(t, _)| match t {
            Target::Custom(name) => vec![name.clone()],
            Target::Frame(_, frame) => vec![frame.clone()],
            Target::Standard(w) | Target::Native(w, _) => tag_fields::keys_to_clear(w.id).iter().map(|k| k.to_string()).collect(),
        })
        .collect();
    let remove = |major: u8, frame: &id3_splice::RawFrame<'_>| -> Result<bool, String> {
        for keys in &clear {
            let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
            if frame_has_key(major, frame, &keys)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let add = |major: u8, frames: &[id3_splice::RawFrame<'_>]| -> Result<Vec<u8>, String> {
        // An existing TXXX description keeps its spelling.
        let existing_desc = |name: &str| -> String {
            frames
                .iter()
                .filter(|f| f.id == b"TXXX" && id3_splice::body_is_plain(major, f.flags))
                .filter_map(|f| id3_splice::txxx_description(f.body))
                .find(|d| d.eq_ignore_ascii_case(name))
                .unwrap_or_else(|| name.to_string())
        };
        let text: String = targets.iter().flat_map(|(_, v)| v.iter().map(String::as_str)).collect();
        let encoding = id3_splice::encoding_for(major, frames, &text);
        let mut out = Vec::new();
        let mut positions_done: Vec<&str> = Vec::new();
        for (target, values) in targets {
            let w = match target {
                Target::Custom(name) => {
                    if !values.is_empty() {
                        out.extend(id3_splice::txxx_frame(major, encoding, &existing_desc(name), values));
                    }
                    continue;
                }
                Target::Frame(_, frame) => {
                    if !values.is_empty() {
                        out.extend(id3_splice::text_frame(major, encoding, frame, values)?);
                    }
                    continue;
                }
                Target::Standard(w) | Target::Native(w, _) => *w,
            };
            // A field held in one of several frames stays in the one the file uses.
            let in_use = tag_fields::id3_alternates(w.id).iter().find(|k| frames.iter().any(|f| f.id == k.as_bytes()));
            let key = match in_use {
                Some(frame) => frame.to_string(),
                None => id3_key(w, major)?,
            };
            if let Target::Native(_, given) = target {
                let ok = if matches!(w.id3, Id3::Txxx(_)) { given.eq_ignore_ascii_case(&key) } else { *given == key };
                if !ok {
                    return Err(format!("\"{given}\" isn't valid in this ID3v2.{major} tag (it uses {key})"));
                }
            }
            match w.id3 {
                Id3::Position { frame, .. } => {
                    if positions_done.contains(&frame) {
                        continue;
                    }
                    positions_done.push(frame);
                    let pair = |total: bool| {
                        targets
                            .iter()
                            .find(|(t, _)| matches!(t.id().and_then(tag_fields::writable).map(|x| x.id3), Some(Id3::Position { frame: f, total: tt }) if f == frame && tt == total))
                            .map(|(_, v)| v.first().cloned())
                            .flatten()
                    };
                    match (pair(false), pair(true)) {
                        (None, None) => {}
                        (None, Some(_)) => return Err("a track or disc total needs a number".into()),
                        (Some(n), total) => {
                            let value = match total {
                                Some(t) => format!("{n}/{t}"),
                                None => n,
                            };
                            out.extend(id3_splice::text_frame(major, encoding, frame, &[value])?);
                        }
                    }
                }
                _ if values.is_empty() => {}
                Id3::Date { .. } if major < 4 => {
                    if let Some(bad) = values.iter().find(|v| v.len() != 4 || !v.bytes().all(|b| b.is_ascii_digit())) {
                        return Err(format!("ID3v2.3 tags only store a four-digit year, not \"{bad}\""));
                    }
                    out.extend(id3_splice::text_frame(major, encoding, &key, values)?);
                }
                Id3::Comment => out.extend(id3_splice::comment_frame(major, encoding, &values.join("\0"))),
                Id3::Txxx(_) => out.extend(id3_splice::txxx_frame(major, encoding, &existing_desc(&key), values)),
                _ => out.extend(id3_splice::text_frame(major, encoding, &key, values)?),
            }
        }
        Ok(out)
    };
    id3_splice::replace_frames(tag, remove, add)
}

fn write_id3_copy(src: &Path, tmp: &Path, file_type: FileType, edit: &Edit) -> Result<(), String> {
    let io_err = |e: io::Error| io_reason(&e);
    let mut input = File::open(src).map_err(io_err)?;
    let len = input.metadata().map_err(io_err)?.len();
    let created = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(tmp);
    let mut out = BufWriter::new(created.map_err(io_err)?);

    match file_type {
        FileType::Wav | FileType::Aiff => {
            let le = file_type == FileType::Wav;
            let (chunk, id, data_len) = find_chunk(&mut input, len, le, b"ID3 ")?.ok_or("the file has no ID3v2 chunk")?;
            let data_start = chunk + 8;
            let header = id3_splice::parse_header(&read_at(&mut input, data_start, 10.min(data_len)).map_err(io_err)?)?;
            let tag_len = 10 + header.size as u64;
            if tag_len > data_len {
                return Err("the ID3 tag overruns its chunk".into());
            }
            let tag = read_at(&mut input, data_start, tag_len).map_err(io_err)?;
            let edited = id3_edit(&tag, edit)?;
            let remainder = data_len - tag_len;
            let new_len = edited.tag.len() as u64 + remainder;
            let new_len32 = u32::try_from(new_len).map_err(|_| "the ID3 chunk would be too large")?;

            input.seek(SeekFrom::Start(0)).map_err(io_err)?;
            io::copy(&mut (&mut input).take(chunk), &mut out).map_err(io_err)?;
            out.write_all(&id).map_err(io_err)?;
            out.write_all(&if le { new_len32.to_le_bytes() } else { new_len32.to_be_bytes() }).map_err(io_err)?;
            out.write_all(&edited.tag).map_err(io_err)?;
            input.seek(SeekFrom::Start(data_start + tag_len)).map_err(io_err)?;
            io::copy(&mut (&mut input).take(remainder), &mut out).map_err(io_err)?;
            if new_len % 2 == 1 {
                out.write_all(&[0]).map_err(io_err)?;
            }
            let old_end = (data_start + data_len + (data_len & 1)).min(len);
            input.seek(SeekFrom::Start(old_end)).map_err(io_err)?;
            io::copy(&mut input, &mut out).map_err(io_err)?;

            // The container size covers every chunk.
            let delta = (new_len + (new_len & 1)) as i64 - (data_len + (data_len & 1)) as i64;
            let mut file = out.into_inner().map_err(|e| e.to_string())?;
            if delta != 0 {
                let raw = read_at(&mut file, 4, 4).map_err(io_err)?;
                let raw = [raw[0], raw[1], raw[2], raw[3]];
                let size = if le { u32::from_le_bytes(raw) } else { u32::from_be_bytes(raw) } as i64 + delta;
                let size = u32::try_from(size).map_err(|_| "the file would be too large")?;
                file.seek(SeekFrom::Start(4)).map_err(io_err)?;
                file.write_all(&if le { size.to_le_bytes() } else { size.to_be_bytes() }).map_err(io_err)?;
            }
            file.sync_all().map_err(io_err)?;
        }
        _ => {
            let head = if len >= 10 { read_at(&mut input, 0, 10).map_err(io_err)? } else { Vec::new() };
            if head.starts_with(b"ID3") {
                let header = id3_splice::parse_header(&head)?;
                let tag_len = 10 + header.size as u64;
                if tag_len > len {
                    return Err("the ID3 tag is truncated".into());
                }
                let tag = read_at(&mut input, 0, tag_len).map_err(io_err)?;
                let edited = id3_edit(&tag, edit)?;
                out.write_all(&edited.tag).map_err(io_err)?;
                input.seek(SeekFrom::Start(tag_len)).map_err(io_err)?;
            } else {
                let tag = id3_new(edit)?.ok_or("the file has no ID3v2 tag")?;
                out.write_all(&tag).map_err(io_err)?;
                input.seek(SeekFrom::Start(0)).map_err(io_err)?;
            }
            io::copy(&mut input, &mut out).map_err(io_err)?;
            out.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(io_err)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Vorbis comments, MP4, APE (through lofty)
// ---------------------------------------------------------------------------

/// Vorbis comment fields that hold lyrics.
const VORBIS_LYRICS: &[&str] = &["LYRICS", "UNSYNCEDLYRICS"];

fn edit_vorbis_with(tag: &mut VorbisComments, edit: &Edit) {
    match edit {
        Edit::Field { name, values } => edit_vorbis(tag, name, values),
        Edit::Fields(_) => {
            for (target, values) in edit.targets() {
                match target {
                    // Refused for this tag type by check_method.
                    Target::Frame(..) => {}
                    Target::Custom(name) => edit_vorbis(tag, &name, &values),
                    Target::Standard(w) | Target::Native(w, _) => {
                        let clear: Vec<&str> = tag_fields::keys_to_clear(w.id).into_iter().chain([w.vorbis]).collect();
                        let keys: Vec<String> = tag
                            .items()
                            .filter(|(k, _)| clear.iter().any(|c| c.eq_ignore_ascii_case(k)))
                            .map(|(k, _)| k.to_string())
                            .collect();
                        // Keep the spelling of an existing field.
                        let key = keys.iter().find(|k| k.eq_ignore_ascii_case(w.vorbis)).cloned().unwrap_or_else(|| w.vorbis.to_string());
                        for k in &keys {
                            tag.remove(k).for_each(drop);
                        }
                        for v in &values {
                            tag.push(key.clone(), v.clone());
                        }
                    }
                }
            }
        }
        Edit::Lyrics(_) => {
            let keys: Vec<String> = tag
                .items()
                .filter(|(k, _)| VORBIS_LYRICS.iter().any(|l| l.eq_ignore_ascii_case(k)))
                .map(|(k, _)| k.to_string())
                .collect();
            let key = keys.first().cloned().unwrap_or_else(|| "LYRICS".to_string());
            for k in &keys {
                tag.remove(k).for_each(drop);
            }
            if let Some(value) = edit.single_lyrics_value() {
                tag.push(key, value);
            }
        }
        Edit::Pictures(_) => {} // see `set_ogg_pictures`
    }
}

/// A four-character MP4 atom code ("©nam" → 0xA9 'n' 'a' 'm').
fn fourcc(code: &str) -> [u8; 4] {
    let mut out = [0u8; 4];
    for (i, c) in code.chars().take(4).enumerate() {
        out[i] = c as u32 as u8;
    }
    out
}

fn edit_ilst_with(ilst: &mut Ilst, edit: &Edit) -> Result<(), String> {
    match edit {
        Edit::Field { name, values } => {
            edit_ilst(ilst, name, values);
            Ok(())
        }
        Edit::Fields(_) => {
            let targets = edit.targets();
            for (target, values) in &targets {
                let w = match target {
                    Target::Frame(..) => continue, // refused by check_method
                    Target::Custom(name) => {
                        edit_ilst(ilst, name, values);
                        continue;
                    }
                    Target::Standard(w) | Target::Native(w, _) => *w,
                };
                if values.len() > 1 {
                    let name = tags::by_id(w.id).map_or(w.id, |d| d.name);
                    return Err(format!("MP4 tags hold one value per field; write {name} as one value (e.g. \"{}\")", values.join("; ")));
                }
                // Freeform atoms the library reads as this field (any mean).
                let freeform_names: Vec<&str> = tag_fields::keys_to_clear(w.id)
                    .into_iter()
                    .filter(|k| k.starts_with("----:"))
                    .map(field_name)
                    .collect();
                ilst.retain(|a| !matches!(a.ident(), AtomIdent::Freeform { name, .. } if freeform_names.iter().any(|n| n.eq_ignore_ascii_case(name))));
                match w.mp4 {
                    Mp4::Atom(code) => {
                        let ident = AtomIdent::Fourcc(fourcc(code));
                        ilst.retain(|a| a.ident() != &ident);
                        if w.id == "genre" {
                            ilst.retain(|a| a.ident() != &AtomIdent::Fourcc(*b"gnre"));
                        }
                        let data: Vec<AtomData> = values.iter().map(|v| AtomData::UTF8(v.clone())).collect();
                        if let Some(atom) = Atom::from_collection(ident, data) {
                            ilst.insert(atom);
                        }
                    }
                    Mp4::Freeform(name) => edit_ilst(ilst, name, values),
                    Mp4::Position { disc, total } => {
                        let number = |v: &Vec<String>| -> Result<Option<u32>, String> {
                            v.first()
                                .map(|s| s.parse::<u32>().map_err(|_| format!("MP4 files store track and disc numbers as numbers, not \"{s}\"")))
                                .transpose()
                        };
                        // Both halves are in `targets` (see `with_partners`); write once.
                        if total {
                            continue;
                        }
                        let find = |want_total: bool| {
                            targets.iter().find(|(t, _)| {
                                matches!(t.id().and_then(tag_fields::writable).map(|x| x.mp4), Some(Mp4::Position { disc: d, total: tt }) if d == disc && tt == want_total)
                            })
                        };
                        let n = number(&find(false).map(|(_, v)| v.clone()).unwrap_or_default())?;
                        let t = number(&find(true).map(|(_, v)| v.clone()).unwrap_or_default())?;
                        if disc {
                            ilst.remove_disk();
                            if let Some(n) = n { ilst.set_disk(n); }
                            if let Some(t) = t { ilst.set_disk_total(t); }
                        } else {
                            ilst.remove_track();
                            if let Some(n) = n { ilst.set_track(n); }
                            if let Some(t) = t { ilst.set_track_total(t); }
                        }
                    }
                    Mp4::None => return Err("this field can't be stored in MP4 files".into()),
                }
            }
            Ok(())
        }
        Edit::Lyrics(_) => {
            let lyr = AtomIdent::Fourcc(*b"\xa9lyr");
            ilst.retain(|a| a.ident() != &lyr);
            if let Some(value) = edit.single_lyrics_value() {
                ilst.insert(Atom::new(lyr, AtomData::UTF8(value)));
            }
            Ok(())
        }
        Edit::Pictures(_) => {
            ilst.remove_pictures();
            for p in picture_list(edit).unwrap_or_default() {
                ilst.insert_picture(lofty_picture(p));
            }
            Ok(())
        }
    }
}

fn edit_ape_with(tag: &mut ApeTag, edit: &Edit) -> Result<(), String> {
    match edit {
        Edit::Field { name, values } => edit_ape(tag, name, values),
        Edit::Fields(_) => {
            let targets = edit.targets();
            for (target, values) in &targets {
                let w = match target {
                    Target::Frame(..) => continue, // refused by check_method
                    Target::Custom(name) => {
                        edit_ape(tag, name, values)?;
                        continue;
                    }
                    Target::Standard(w) | Target::Native(w, _) => *w,
                };
                let clear: Vec<&str> = tag_fields::keys_to_clear(w.id).into_iter().chain([w.ape]).collect();
                let keys: Vec<String> = (&*tag)
                    .into_iter()
                    .filter(|i| clear.iter().any(|c| c.eq_ignore_ascii_case(i.key())))
                    .map(|i| i.key().to_string())
                    .collect();
                for k in &keys {
                    tag.remove(k);
                }
                let value = match tag_fields::position_partner(w.id) {
                    // "Track" / "Disc" hold "number/total": written once, from the number.
                    Some(_) if w.id.ends_with("_total") => continue,
                    Some(partner) => {
                        let total = targets.iter().find(|(t, _)| t.id() == Some(partner)).and_then(|(_, v)| v.first().cloned());
                        match (values.first(), total) {
                            (None, None) => None,
                            (None, Some(_)) => return Err("a track or disc total needs a number".into()),
                            (Some(n), Some(t)) => Some(format!("{n}/{t}")),
                            (Some(n), None) => Some(n.clone()),
                        }
                    }
                    None => (!values.is_empty()).then(|| values.join("\0")),
                };
                if let Some(value) = value {
                    let item = ApeItem::new(w.ape.to_string(), ItemValue::Text(value)).map_err(|e| e.to_string())?;
                    tag.insert(item);
                }
            }
            Ok(())
        }
        Edit::Lyrics(_) => {
            let value = edit.single_lyrics_value();
            edit_ape(tag, "Lyrics", &value.into_iter().collect::<Vec<_>>())
        }
        Edit::Pictures(_) => {
            let keys: Vec<String> = (&*tag)
                .into_iter()
                .filter(|i| i.key().to_ascii_lowercase().starts_with("cover art ("))
                .map(|i| i.key().to_string())
                .collect();
            for k in &keys {
                tag.remove(k);
            }
            for p in picture_list(edit).unwrap_or_default() {
                let key = p.pic_type.as_ape_key().ok_or("this picture type can't be stored in APE tags")?;
                let item = ApeItem::new(key.to_string(), ItemValue::Binary(lofty_picture(p).as_ape_bytes())).map_err(|e| e.to_string())?;
                tag.insert(item);
            }
            Ok(())
        }
    }
}

fn edit_vorbis(tag: &mut VorbisComments, field: &str, values: &[String]) {
    let keys: Vec<String> = tag
        .items()
        .filter(|(k, _)| k.eq_ignore_ascii_case(field))
        .map(|(k, _)| k.to_string())
        .collect();
    // Keep an existing key's spelling, so only the value changes.
    let key = keys.first().cloned().unwrap_or_else(|| field.to_string());
    for k in &keys {
        tag.remove(k).for_each(drop);
    }
    for v in values {
        tag.push(key.clone(), v.clone());
    }
}

fn edit_ilst(ilst: &mut Ilst, field: &str, values: &[String]) {
    let matches = |a: &Atom<'_>| matches!(a.ident(), AtomIdent::Freeform { name, .. } if name.eq_ignore_ascii_case(field));
    // Keep an existing atom's mean and name spelling, so only the value changes.
    let ident = (&*ilst)
        .into_iter()
        .find(|a| matches(a))
        .map(|a| a.ident().clone().into_owned())
        .unwrap_or_else(|| AtomIdent::Freeform {
            mean: ITUNES_MEAN.into(),
            name: field.to_string().into(),
        });
    ilst.retain(|a| !matches(a));
    let data: Vec<AtomData> = values.iter().map(|v| AtomData::UTF8(v.clone())).collect();
    if let Some(atom) = Atom::from_collection(ident, data) {
        ilst.insert(atom);
    }
}

fn edit_ape(tag: &mut ApeTag, field: &str, values: &[String]) -> Result<(), String> {
    let keys: Vec<String> = (&*tag)
        .into_iter()
        .filter(|i| i.key().eq_ignore_ascii_case(field))
        .map(|i| i.key().to_string())
        .collect();
    let key = keys.first().cloned().unwrap_or_else(|| field.to_string());
    for k in &keys {
        tag.remove(k);
    }
    if !values.is_empty() {
        let item = ApeItem::new(key, ItemValue::Text(values.join(" "))).map_err(|e| e.to_string())?;
        tag.insert(item);
    }
    Ok(())
}

fn write_lofty_copy(src: &Path, tmp: &Path, file_type: FileType, method: Method, edit: &Edit) -> Result<(), String> {
    fs::copy(src, tmp).map_err(|e| io_reason(&e))?;
    let mut file = OpenOptions::new().read(true).write(true).open(tmp).map_err(|e| io_reason(&e))?;
    // Strict: anything lofty can't parse fails the write instead of being
    // dropped when the tag is saved again. Pictures must be read to be kept.
    let options = ParseOptions::new().read_cover_art(true).parsing_mode(ParsingMode::Strict);
    let lofty_err = |e: lofty::error::LoftyError| e.to_string();
    let write = WriteOptions::default();

    match (method, file_type) {
        (Method::Vorbis, FileType::Flac) => {
            let mut flac = FlacFile::read_from(&mut file, options).map_err(lofty_err)?;
            if flac.id3v2().is_some() {
                return Err("the FLAC file also has an ID3v2 tag, which Pulsar doesn't rewrite".into());
            }
            if flac.vorbis_comments().is_none() {
                flac.set_vorbis_comments(VorbisComments::default());
            }
            edit_vorbis_with(flac.vorbis_comments_mut().ok_or("no Vorbis comments")?, edit);
            if let Some(list) = picture_list(edit) {
                // Pictures can also sit in the comments (METADATA_BLOCK_PICTURE).
                if let Some(vc) = flac.vorbis_comments_mut() {
                    vc.remove_pictures();
                }
                set_ogg_pictures(&mut flac, list)?;
            }
            file.rewind().map_err(|e| e.to_string())?;
            flac.save_to(&mut file, write).map_err(lofty_err)?;
        }
        (Method::Vorbis, FileType::Vorbis) => {
            let mut ogg = VorbisFile::read_from(&mut file, options).map_err(lofty_err)?;
            edit_vorbis_with(ogg.vorbis_comments_mut(), edit);
            if let Some(list) = picture_list(edit) {
                set_ogg_pictures(ogg.vorbis_comments_mut(), list)?;
            }
            file.rewind().map_err(|e| e.to_string())?;
            ogg.save_to(&mut file, write).map_err(lofty_err)?;
        }
        (Method::Vorbis, FileType::Opus) => {
            let mut opus = OpusFile::read_from(&mut file, options).map_err(lofty_err)?;
            edit_vorbis_with(opus.vorbis_comments_mut(), edit);
            if let Some(list) = picture_list(edit) {
                set_ogg_pictures(opus.vorbis_comments_mut(), list)?;
            }
            file.rewind().map_err(|e| e.to_string())?;
            opus.save_to(&mut file, write).map_err(lofty_err)?;
        }
        (Method::Mp4, _) => {
            let mut mp4 = Mp4File::read_from(&mut file, options).map_err(lofty_err)?;
            if mp4.ilst().is_none() {
                mp4.set_ilst(Ilst::default());
            }
            edit_ilst_with(mp4.ilst_mut().ok_or("no MP4 tag")?, edit)?;
            file.rewind().map_err(|e| e.to_string())?;
            mp4.save_to(&mut file, write).map_err(lofty_err)?;
        }
        (Method::Ape, FileType::Mpeg) => {
            let mpeg = MpegFile::read_from(&mut file, options).map_err(lofty_err)?;
            let mut ape = mpeg.ape().cloned().ok_or("no APE tag")?;
            edit_ape_with(&mut ape, edit)?;
            file.rewind().map_err(|e| e.to_string())?;
            ape.save_to(&mut file, write).map_err(lofty_err)?;
        }
        _ => return Err("unsupported combination of file and tag type".into()),
    }
    file.sync_all().map_err(|e| io_reason(&e))
}

// ---------------------------------------------------------------------------
// Replacing files
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod platform {
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;

    /// The original was moved to the backup name but the replacement couldn't
    /// take its place.
    const ERROR_UNABLE_TO_MOVE_REPLACEMENT_2: i32 = 1177;

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    /// Replace `target` with `replacement` in one step; the original becomes
    /// `backup` when given. Keeps the original's creation time, attributes,
    /// permissions and alternate data streams.
    pub fn replace(target: &Path, replacement: &Path, backup: Option<&Path>) -> io::Result<()> {
        let (t, r) = (wide(target), wide(replacement));
        let b = backup.map(wide);
        // SAFETY: every pointer is a NUL-terminated UTF-16 string that outlives the call.
        let ok = unsafe {
            ReplaceFileW(
                t.as_ptr(),
                r.as_ptr(),
                b.as_ref().map_or(std::ptr::null(), |b| b.as_ptr()),
                0,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if ok != 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(ERROR_UNABLE_TO_MOVE_REPLACEMENT_2) {
            if let Some(b) = backup {
                if let Err(e) = std::fs::rename(b, target) {
                    log::error!("tag write: could not move {} back to {}: {e}", b.display(), target.display());
                }
            }
        }
        Err(err)
    }
}

#[cfg(not(windows))]
mod platform {
    use std::fs;
    use std::io;
    use std::path::Path;

    /// Replace `target` with `replacement` atomically (rename); the original
    /// stays reachable as `backup` (a hard link) when given.
    pub fn replace(target: &Path, replacement: &Path, backup: Option<&Path>) -> io::Result<()> {
        if let Some(b) = backup {
            fs::hard_link(target, b)?;
        }
        if let Ok(meta) = fs::metadata(target) {
            let _ = fs::set_permissions(replacement, meta.permissions());
        }
        fs::rename(replacement, target).inspect_err(|_| {
            if let Some(b) = backup {
                let _ = fs::remove_file(b);
            }
        })
    }
}

// ---------------------------------------------------------------------------
// Library operations
// ---------------------------------------------------------------------------

/// Writers wait for each other (quick), but never for a scan.
static WRITERS: Mutex<()> = Mutex::new(());

/// Hold the writers' lock (folder image writes take it too).
pub(crate) fn lock_writers() -> MutexGuard<'static, ()> {
    WRITERS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Result of [`edit_tracks`].
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagWriteResult {
    /// New summaries of the tracks whose files were written.
    pub updated: Vec<TrackSummary>,
    /// `[trackId, reason]` for every track that couldn't be written.
    pub failed: Vec<(i64, String)>,
}

/// Set `field` on each track to `edit(current values)` (empty = remove the
/// field), file by file, keeping file and database in step. Tracks whose
/// values wouldn't change are skipped. Updated summaries are emitted
/// (`library:tracks_upserted`) and auto-playlists refreshed afterwards.
pub fn edit_tracks(
    app: &AppHandle,
    ids: &[i64],
    field: &str,
    edit: impl Fn(&[String]) -> Vec<String>,
) -> AppResult<TagWriteResult> {
    validate_field_name(field).map_err(AppError::Other)?;
    apply_edits(app, ids, |conn, id| {
        let current = values_of(&db::get_track_tags(conn, id)?, field);
        let wanted = edit(&current);
        Ok((wanted != current).then(|| Edit::Field { name: field.to_string(), values: wanted }))
    })
}

/// Write several fields of one track (v0.4, `library.writeTags`): standard
/// fields by neutral id or native key, custom fields by name.
pub fn write_tags(app: &AppHandle, id: i64, changes: BTreeMap<String, Vec<String>>) -> AppResult<TagWriteResult> {
    let edit = Edit::Fields(changes).cleaned().map_err(AppError::Other)?;
    apply_edits(app, &[id], |_, _| Ok(Some(edit.clone())))
}

/// Replace the lyrics of one track (v0.4, `library.setLyrics`).
pub fn set_lyrics(app: &AppHandle, id: i64, lyrics: Vec<LyricsText>) -> AppResult<TagWriteResult> {
    let edit = Edit::Lyrics(lyrics);
    edit.cleaned().map_err(AppError::Other)?;
    apply_edits(app, &[id], |_, _| Ok(Some(edit.clone())))
}

/// Apply a picture action to one track's file (v0.4; `library.writePictures`
/// runs it file by file).
pub fn write_pictures(app: &AppHandle, id: i64, action: &PictureAction, image: Option<Arc<Vec<u8>>>) -> AppResult<TagWriteResult> {
    let edit = Edit::Pictures(PictureEdit::Action { action: action.clone(), image });
    edit.cleaned().map_err(AppError::Other)?;
    apply_edits(app, &[id], |_, _| Ok(Some(edit.clone())))
}

/// Write `make(conn, id)` (None = nothing to change) to each track's file,
/// keeping file and database in step; see [`edit_tracks`].
fn apply_edits(
    app: &AppHandle,
    ids: &[i64],
    make: impl Fn(&rusqlite::Connection, i64) -> AppResult<Option<Edit>>,
) -> AppResult<TagWriteResult> {
    let state = app.state::<AppState>();
    state.ensure_db()?;

    let _writers = lock_writers();
    if state.scanner.is_running() {
        return Err(AppError::Other(
            "Pulsar is scanning the library; try again when the scan finishes".into(),
        ));
    }
    let library = state.scanner.lock_library();
    let (favorite, art_sources) = {
        let config = state.config.read();
        (FavoriteTag::from_config(&config.library.favorites), config.library.art_sources.clone())
    };
    let mut conn = state.db.open()?;
    let mut result = TagWriteResult::default();
    let mut rescan = false;

    for &id in ids {
        let Some(track) = db::get_track_file(&conn, id)? else {
            result.failed.push((id, "the track is no longer in the library".into()));
            continue;
        };
        let Some(edit) = make(&conn, id)? else {
            continue;
        };
        let path = PathBuf::from(&track.path);
        let commit = |w: &Written| -> AppResult<()> {
            // A picture write changes the cover the library shows.
            let art = match edit {
                Edit::Pictures(_) => scanner::embedded_art(&path, &state.art).map_err(AppError::Other)?,
                _ => track.art_hash.clone(),
            };
            let tx = conn.transaction()?;
            let new = NewTrack {
                path: track.path.clone(),
                file_size: w.file_size,
                format: track.format.clone(),
                bitrate: w.snapshot.bitrate,
                duration_ms: (w.snapshot.duration_ms > 0).then_some(w.snapshot.duration_ms),
                mtime: w.mtime,
                tags: w.snapshot.tags.clone(),
                custom: w.snapshot.custom.clone(),
                lyrics_meta: w.snapshot.lyrics_meta.clone(),
                art,
            };
            db::write_track(&tx, &new, db::unix_now())?;
            tx.commit()?;
            Ok(())
        };
        match write_file(&path, (track.mtime, track.file_size), &edit, commit) {
            Ok(Outcome::Written) => {
                log::info!("tag write: {} in {}", edit.describe(), track.path);
                if let Some(summary) = db::get_track_summary(&conn, id, &art_sources)? {
                    let mut one = [summary];
                    db::mark_favorites(&conn, &mut one, favorite.as_ref())?;
                    let [summary] = one;
                    result.updated.push(summary);
                }
            }
            Ok(Outcome::Unchanged) => {}
            Err(e) => {
                if matches!(e, WriteError::ChangedOnDisk) {
                    rescan = true;
                }
                log::error!("tag write failed: {}: {e}", track.path);
                state
                    .scanner
                    .log_event(track.path.clone(), format!("Tag write failed, file left unchanged unless noted: {e}"));
                result.failed.push((id, e.to_string()));
            }
        }
    }
    drop(library);

    if rescan {
        state.scanner.request_scan(app.clone());
    }
    if !result.updated.is_empty() {
        let _ = app.emit("library:tracks_upserted", &result.updated);
        crate::commands::playlists::refresh_all_in_background(app.clone());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("test-fixtures/tag-writer").join(name)
    }

    /// A copy of a fixture in its own temp folder.
    struct Scratch {
        dir: PathBuf,
        path: PathBuf,
    }

    impl Scratch {
        fn new(fixture_name: &str) -> Self {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let dir = std::env::temp_dir().join(format!("pulsar-tag-writer-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join(fixture_name);
            fs::copy(fixture(fixture_name), &path).unwrap();
            Self { dir, path }
        }

        fn stamp(&self) -> (i64, i64) {
            let m = fs::metadata(&self.path).unwrap();
            (scanner::mtime_ms(&m), m.len() as i64)
        }

        fn write(&self, field: &str, values: &[&str]) -> Result<Outcome, WriteError> {
            let values: Vec<String> = values.iter().map(|v| v.to_string()).collect();
            write_field(&self.path, self.stamp(), field, &values, |_| Ok(()))
        }

        fn values(&self, field: &str) -> Vec<String> {
            values_of(&scanner::snapshot_file(&self.path, None).unwrap().tags, field)
        }

        fn leftovers(&self) -> Vec<String> {
            fs::read_dir(&self.dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| is_leftover(Path::new(n)))
                .collect()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn field_names() {
        assert_eq!(field_name("----:com.apple.iTunes:LOVE RATING"), "LOVE RATING");
        assert_eq!(field_name("LOVE RATING"), "LOVE RATING");
        assert!(validate_field_name("LOVE RATING").is_ok());
        assert!(validate_field_name("FAVORITE").is_ok());
        assert!(validate_field_name("TSER").is_ok(), "a custom four-letter name");
        assert!(validate_field_name("TPE1").is_err(), "a frame ID");
        assert!(validate_field_name("APIC").is_err(), "a frame ID");
        assert!(validate_field_name("TITLE").is_err(), "standard field");
        assert!(validate_field_name("Title").is_err(), "standard field");
        assert!(validate_field_name("REPLAYGAIN_TRACK_GAIN").is_err());
        assert!(validate_field_name("A=B").is_err());
        assert!(validate_field_name(" X").is_err());
        assert!(validate_field_name("").is_err());
    }

    /// Star, re-star (no-op), un-star: every other value, picture and audio
    /// packet survives, and nothing is left next to the file.
    fn round_trip(fixture_name: &str) {
        let s = Scratch::new(fixture_name);
        let before = scanner::snapshot_file(&s.path, None).unwrap();

        let starred = s.write("FAVORITE", &["1"]);
        assert!(matches!(starred, Ok(Outcome::Written)), "{fixture_name}: star: {:?}", starred.err());
        assert_eq!(s.values("FAVORITE"), vec!["1"], "{fixture_name}");
        assert!(matches!(s.write("FAVORITE", &["1"]), Ok(Outcome::Unchanged)), "{fixture_name}: no-op");
        assert!(matches!(s.write("FAVORITE", &[]), Ok(Outcome::Written)), "{fixture_name}: unstar");
        assert!(s.values("FAVORITE").is_empty(), "{fixture_name}");

        let after = scanner::snapshot_file(&s.path, None).unwrap();
        // lofty's generic tag lists some fields in a fixed order (Vorbis
        // TITLE last after a save) although the file keeps its order, so
        // compare values per key, as `verify` does.
        let by_key = |tags: &[(String, String)]| {
            let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for (k, v) in tags {
                map.entry(k.clone()).or_default().push(v.clone());
            }
            map
        };
        assert_eq!(by_key(&before.tags), by_key(&after.tags), "{fixture_name}: other tags");
        assert_eq!(before.pictures, after.pictures, "{fixture_name}: pictures");
        let ext = s.path.extension().unwrap().to_str().unwrap();
        assert_eq!(
            audio_identity(&fixture(fixture_name), before.file_type, ext).unwrap(),
            audio_identity(&s.path, before.file_type, ext).unwrap(),
            "{fixture_name}: audio"
        );
        assert!(s.leftovers().is_empty(), "{fixture_name}: {:?}", s.leftovers());
    }

    #[test]
    fn round_trips_in_every_writable_format() {
        for f in ["mp3v23.mp3", "mp3v24.mp3", "flac.flac", "vorbis.ogg", "opus.opus", "m4a.m4a", "wav.wav", "aiff.aiff"] {
            round_trip(f);
        }
    }

    fn synced(language: &str, description: &str, lines: &[(u64, &str)]) -> LyricsText {
        LyricsText {
            language: language.into(),
            description: description.into(),
            synced: true,
            text: String::new(),
            lines: lines.iter().map(|(t, s)| LyricLine { time_ms: *t, text: s.to_string(), break_after: false }).collect(),
        }
    }

    fn unsynced(language: &str, description: &str, text: &str) -> LyricsText {
        LyricsText { language: language.into(), description: description.into(), synced: false, text: text.into(), lines: Vec::new() }
    }

    fn write_lyrics(s: &Scratch, lyrics: Vec<LyricsText>) -> Result<Outcome, WriteError> {
        write_file(&s.path, s.stamp(), &Edit::Lyrics(lyrics), |_| Ok(()))
    }

    #[test]
    fn section_breaks_round_trip_in_every_writable_format() {
        for f in ["mp3v23.mp3", "mp3v24.mp3", "flac.flac", "vorbis.ogg", "opus.opus", "m4a.m4a", "wav.wav", "aiff.aiff"] {
            let s = Scratch::new(f);
            let mut version = synced("eng", "", &[(1_000, "Verse"), (2_000, "End of verse"), (3_000, "Chorus"), (4_000, "Last")]);
            version.lines[1].break_after = true;
            // A break can't sit on the last line or a bare stamp; it is dropped, not refused.
            version.lines[3].break_after = true;
            let r = write_lyrics(&s, vec![version.clone()]);
            assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
            assert!(matches!(write_lyrics(&s, vec![version]), Ok(Outcome::Unchanged)), "{f}: no-op");
            let after = scanner::snapshot_file(&s.path, None).unwrap();
            let value = &after.tags.iter().find(|(k, _)| is_lyrics_key(k)).unwrap().1;
            let parsed = lyrics_text::parse_lrc(value).unwrap();
            let broken: Vec<&str> = parsed.iter().filter(|l| l.break_after).map(|l| l.text.as_str()).collect();
            assert_eq!(broken, vec!["End of verse"], "{f}: {value:?}");
            assert_eq!(parsed.len(), 4, "{f}");
        }
    }

    #[test]
    fn lyrics_round_trip_in_every_writable_format() {
        let lines = [(1_000, "First line"), (2_345, ""), (61_007, "Wörds ünicode ♪")];
        for f in ["mp3v23.mp3", "mp3v24.mp3", "flac.flac", "vorbis.ogg", "opus.opus", "m4a.m4a", "wav.wav", "aiff.aiff"] {
            let s = Scratch::new(f);
            let before = scanner::snapshot_file(&s.path, None).unwrap();
            let id3 = matches!(f, "mp3v23.mp3" | "mp3v24.mp3" | "wav.wav" | "aiff.aiff");
            let wanted = if id3 {
                vec![synced("eng", "", &lines), unsynced("jpn", "Romaji", "Kimi no koe\nmou ichido")]
            } else {
                vec![synced("eng", "", &lines)]
            };
            let r = write_lyrics(&s, wanted.clone());
            assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
            assert!(matches!(write_lyrics(&s, wanted.clone()), Ok(Outcome::Unchanged)), "{f}: no-op");
            let after = scanner::snapshot_file(&s.path, None).unwrap();
            let lyrics: Vec<&(String, String)> = after.tags.iter().filter(|(k, _)| is_lyrics_key(k)).collect();
            assert_eq!(lyrics.len(), wanted.len(), "{f}: {lyrics:?}");
            if id3 {
                let sylt = &lyrics.iter().find(|(k, _)| k == "SYLT").unwrap().1;
                let parsed = lyrics_text::parse_lrc(sylt).unwrap();
                assert_eq!(parsed.iter().map(|l| (l.time_ms, l.text.as_str())).collect::<Vec<_>>(), lines.to_vec(), "{f}");
                assert!(after.lyrics_meta.iter().any(|m| m.language == "jpn" && m.description == "Romaji"), "{f}");
            } else {
                assert!(lyrics[0].1.starts_with("[00:01.00]First line"), "{f}: {:?}", lyrics[0].1);
                // A second version doesn't fit these formats.
                let two = vec![synced("eng", "", &lines), unsynced("eng", "", "x")];
                assert!(matches!(write_lyrics(&s, two), Err(WriteError::Refused(_))), "{f}");
            }
            // Removing them all leaves every other tag as before.
            assert!(matches!(write_lyrics(&s, Vec::new()), Ok(Outcome::Written)), "{f}: remove");
            let cleared = scanner::snapshot_file(&s.path, None).unwrap();
            assert!(!cleared.tags.iter().any(|(k, _)| is_lyrics_key(k)), "{f}");
            let others = |tags: &[(String, String)]| {
                let mut v: Vec<(String, String)> = tags.iter().filter(|(k, _)| !is_lyrics_key(k)).cloned().collect();
                v.sort();
                v
            };
            assert_eq!(others(&before.tags), others(&cleared.tags), "{f}: other tags");
            assert!(s.leftovers().is_empty(), "{f}");
        }
    }

    fn write_fields(s: &Scratch, changes: &[(&str, &[&str])]) -> Result<Outcome, WriteError> {
        let map: BTreeMap<String, Vec<String>> = changes
            .iter()
            .map(|(k, v)| (k.to_string(), v.iter().map(|x| x.to_string()).collect()))
            .collect();
        write_file(&s.path, s.stamp(), &Edit::Fields(map), |_| Ok(()))
    }

    fn frames_of(s: &Scratch, key: &str) -> Vec<String> {
        scanner::snapshot_file(&s.path, None).unwrap().tags.iter().filter(|(k, _)| k == key).map(|(_, v)| v.clone()).collect()
    }

    #[test]
    fn grouping_stays_in_the_frame_the_file_uses() {
        for f in ["mp3v23.mp3", "mp3v24.mp3"] {
            let s = Scratch::new(f);
            // A file with neither gets the standard frame.
            assert!(matches!(write_fields(&s, &[("grouping", &["One"])]), Ok(Outcome::Written)), "{f}");
            assert_eq!(frames_of(&s, "TIT1"), vec!["One"], "{f}");

            // Convert TIT1 to GRP1: both frames by name in one write.
            assert!(matches!(write_fields(&s, &[("TIT1", &[]), ("GRP1", &["One"])]), Ok(Outcome::Written)), "{f}");
            assert!(frames_of(&s, "TIT1").is_empty(), "{f}");
            assert_eq!(frames_of(&s, "GRP1"), vec!["One"], "{f}");

            // Editing Grouping now keeps GRP1 instead of undoing the conversion.
            assert!(matches!(write_fields(&s, &[("grouping", &["Two"])]), Ok(Outcome::Written)), "{f}");
            assert!(frames_of(&s, "TIT1").is_empty(), "{f}");
            assert_eq!(frames_of(&s, "GRP1"), vec!["Two"], "{f}");

            // Copy: a frame by name leaves the other alone.
            assert!(matches!(write_fields(&s, &[("TIT1", &["Two"])]), Ok(Outcome::Written)), "{f}");
            assert_eq!(frames_of(&s, "GRP1"), vec!["Two"], "{f}");
            assert_eq!(frames_of(&s, "TIT1"), vec!["Two"], "{f}");

            // With both, the field by its id ends in one frame, the one the library shows.
            assert!(matches!(write_fields(&s, &[("grouping", &["Three"])]), Ok(Outcome::Written)), "{f}");
            assert_eq!(frames_of(&s, "TIT1"), vec!["Three"], "{f}");
            assert!(frames_of(&s, "GRP1").is_empty(), "{f}");
        }
        // These are ID3v2 frames.
        let s = Scratch::new("flac.flac");
        assert!(matches!(write_fields(&s, &[("GRP1", &["x"])]), Err(WriteError::Refused(_))));
        assert!(matches!(write_fields(&s, &[("grouping", &["x"])]), Ok(Outcome::Written)));
    }

    #[test]
    fn standard_fields_round_trip_in_every_writable_format() {
        let changes: &[(&str, &[&str])] = &[
            ("title", &["Nouveau Titre ♪"]),
            ("artist", &["Alpha", "Beta"]),
            ("album", &["Album X"]),
            ("album_artist", &["Various"]),
            ("year", &["2004"]),
            ("genre", &["Rock", "Pop"]),
            ("track_number", &["3"]),
            ("track_total", &["12"]),
            ("disc_number", &["1"]),
            ("composer", &["Composer C"]),
            ("comment", &["A comment"]),
            ("isrc", &["USXXX0400001"]),
            ("replaygain_track_gain", &["-6.50 dB"]),
            ("SUPER ALBUM", &["Saga"]),
        ];
        for f in ["mp3v23.mp3", "mp3v24.mp3", "flac.flac", "vorbis.ogg", "opus.opus", "m4a.m4a", "wav.wav", "aiff.aiff"] {
            let s = Scratch::new(f);
            let before = scanner::snapshot_file(&s.path, None).unwrap();
            // MP4 holds one value per field.
            let single: Vec<(&str, &[&str])> = changes.iter().map(|(k, v)| (*k, &v[..1])).collect();
            if f == "m4a.m4a" {
                assert!(write_fields(&s, changes).is_err(), "m4a: several values");
            }
            let changes: &[(&str, &[&str])] = if f == "m4a.m4a" { &single } else { changes };
            let r = write_fields(&s, changes);
            assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
            assert!(matches!(write_fields(&s, changes), Ok(Outcome::Unchanged)), "{f}: no-op");
            let after = scanner::snapshot_file(&s.path, None).unwrap();
            for (id, values) in changes {
                let got = if tags::by_id(id).is_some() { values_by_id(&after, id, true) } else { values_of(&after.tags, id) };
                assert_eq!(got, values.to_vec(), "{f}: {id}");
            }
            // Only the total changes: the number is kept.
            assert!(matches!(write_fields(&s, &[("track_total", &["14"])]), Ok(Outcome::Written)), "{f}: total");
            let after = scanner::snapshot_file(&s.path, None).unwrap();
            assert_eq!(values_by_id(&after, "track_number", true), vec!["3"], "{f}");
            assert_eq!(values_by_id(&after, "track_total", true), vec!["14"], "{f}");
            // Removing fields; the other tags are as before the first write.
            let removed: Vec<(&str, &[&str])> = changes.iter().map(|(k, _)| (*k, &[][..])).collect();
            let r = write_fields(&s, &removed);
            assert!(matches!(r, Ok(Outcome::Written)), "{f}: remove: {:?}", r.err());
            let cleared = scanner::snapshot_file(&s.path, None).unwrap();
            let touched = Edit::Fields(changes.iter().map(|(k, _)| (k.to_string(), Vec::new())).collect());
            let others = |snap: &FileSnapshot| {
                let mut v: Vec<(String, String)> = snap.tags.iter().filter(|(k, _)| !touched.touches(k)).cloned().collect();
                v.sort();
                v
            };
            assert_eq!(others(&before), others(&cleared), "{f}: other tags");
            for (id, _) in changes {
                let got = if tags::by_id(id).is_some() { values_by_id(&cleared, id, true) } else { values_of(&cleared.tags, id) };
                assert!(got.is_empty(), "{f}: {id} left {got:?}");
            }
            assert!(s.leftovers().is_empty(), "{f}");
        }
    }

    #[test]
    fn id3_versions_decide_frames() {
        let v23 = Scratch::new("mp3v23.mp3");
        let v24 = Scratch::new("mp3v24.mp3");
        // Year: TYER in v2.3 (four digits only), TDRC in v2.4 (any date).
        assert!(matches!(write_fields(&v23, &[("year", &["2004-05-01"])]), Err(WriteError::Failed { .. })));
        assert!(matches!(write_fields(&v24, &[("year", &["2004-05-01"])]), Ok(Outcome::Written)));
        assert!(matches!(write_fields(&v23, &[("year", &["1999"])]), Ok(Outcome::Written)));
        // lofty shows v2.3's TYER as TDRC when reading; the file has TYER.
        let bytes = fs::read(&v23.path).unwrap();
        let (_, frames) = id3_splice::parse_frames(&bytes[..10 + id3_splice::parse_header(&bytes).unwrap().size]).unwrap();
        let ids: Vec<&[u8]> = frames.iter().map(|f| f.id).collect();
        assert!(ids.contains(&&b"TYER"[..]) && !ids.contains(&&b"TDRC"[..]), "{ids:?}");
        assert_eq!(values_by_id(&scanner::snapshot_file(&v23.path, None).unwrap(), "year", true), vec!["1999"]);
        // v2.4-only frames are refused in v2.3; native keys must match the version.
        assert!(write_fields(&v23, &[("disc_subtitle", &["Bonus"])]).is_err());
        assert!(matches!(write_fields(&v24, &[("disc_subtitle", &["Bonus"])]), Ok(Outcome::Written)));
        assert!(write_fields(&v23, &[("TDRC", &["2001"])]).is_err());
        assert!(matches!(write_fields(&v24, &[("TDRC", &["2001"])]), Ok(Outcome::Written)));
        // Text track numbers stay text in ID3; MP4 needs numbers.
        assert!(matches!(write_fields(&v24, &[("track_number", &["A1"])]), Ok(Outcome::Written)));
        let m4a = Scratch::new("m4a.m4a");
        assert!(write_fields(&m4a, &[("track_number", &["A1"])]).is_err());
        assert!(write_fields(&m4a, &[("bpm", &["120"])]).is_err(), "no MP4 key for BPM");
        // Four-letter custom fields (TXXX/TSER) round-trip.
        assert!(matches!(write_fields(&v23, &[("TSER", &["Saga"])]), Ok(Outcome::Written)));
        assert_eq!(values_of(&scanner::snapshot_file(&v23.path, None).unwrap().tags, "TSER"), vec!["Saga"]);
        // Fields that can't be written yet, and leading zeros.
        assert!(write_fields(&v24, &[("musician_credits", &["x"])]).is_err());
        assert!(matches!(write_fields(&v24, &[("track_number", &["007"])]), Ok(Outcome::Written)));
        assert_eq!(values_by_id(&scanner::snapshot_file(&v24.path, None).unwrap(), "track_number", true), vec!["7"]);
    }

    #[test]
    fn lyrics_are_checked_before_writing() {
        let s = Scratch::new("mp3v24.mp3");
        let dup = vec![unsynced("eng", "", "a"), unsynced("ENG", "", "b")];
        assert!(matches!(write_lyrics(&s, dup), Err(WriteError::Refused(_))));
        assert!(matches!(write_lyrics(&s, vec![unsynced("english", "", "a")]), Err(WriteError::Refused(_))));
        assert!(matches!(write_lyrics(&s, vec![synced("eng", "", &[(0, " ")])]), Err(WriteError::Refused(_))));
        assert!(matches!(write_lyrics(&s, vec![unsynced("eng", "", "  ")]), Err(WriteError::Refused(_))));
        // Same language, different description: two versions are fine.
        let two = vec![unsynced("eng", "", "a"), unsynced("eng", "Clean", "b")];
        assert!(matches!(write_lyrics(&s, two), Ok(Outcome::Written)));
    }

    #[test]
    fn existing_custom_fields_keep_their_spelling() {
        // ffmpeg wrote "love rating" in lower case; MusicBee-style "B" → "L".
        for f in ["flac.flac", "vorbis.ogg"] {
            let s = Scratch::new(f);
            assert_eq!(s.values("LOVE RATING"), vec!["L"]);
            s.write("LOVE RATING", &["B"]).unwrap();
            let snap = scanner::snapshot_file(&s.path, None).unwrap();
            let keys: Vec<&str> = snap.tags.iter().map(|(k, _)| k.as_str()).filter(|k| k.eq_ignore_ascii_case("love rating")).collect();
            assert_eq!(keys.len(), 1, "{f}: {keys:?}");
            assert_eq!(s.values("LOVE RATING"), vec!["B"], "{f}");
        }
    }

    #[test]
    fn mp3_frames_stay_byte_identical() {
        let s = Scratch::new("mp3v23.mp3");
        let original = fs::read(&s.path).unwrap();
        s.write("FAVORITE", &["1"]).unwrap();
        let new = fs::read(&s.path).unwrap();
        let (_, old_frames) = id3_splice::parse_frames(&original).unwrap();
        let (_, new_frames) = id3_splice::parse_frames(&new).unwrap();
        for f in &old_frames {
            assert!(new_frames.iter().any(|n| n.bytes == f.bytes), "frame {:?} changed", f.id);
        }
        let old_tag = 10 + id3_splice::parse_header(&original).unwrap().size;
        let new_tag = 10 + id3_splice::parse_header(&new).unwrap().size;
        assert_eq!(original[old_tag..], new[new_tag..], "audio after the tag");
    }

    #[test]
    fn refuses_files_it_must_not_write() {
        let s = Scratch::new("wav_info.wav");
        assert!(matches!(s.write("FAVORITE", &["1"]), Err(WriteError::Refused(_))));
        let s = Scratch::new("mp3v23.mp3");
        assert!(matches!(s.write("TITLE", &["x"]), Err(WriteError::Refused(_))));
        // Changed on disk since the library read it.
        let values = vec!["1".to_string()];
        let (mtime, size) = s.stamp();
        assert!(matches!(
            write_field(&s.path, (mtime - 1000, size), "FAVORITE", &values, |_| Ok(())),
            Err(WriteError::ChangedOnDisk)
        ));
        // A leftover backup must be resolved by the user first.
        fs::write(sibling(&s.path, BACKUP_SUFFIX), b"x").unwrap();
        assert!(matches!(s.write("FAVORITE", &["1"]), Err(WriteError::Refused(_))));
    }

    #[test]
    fn read_only_files_are_refused() {
        let s = Scratch::new("mp3v24.mp3");
        let mut perms = fs::metadata(&s.path).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&s.path, perms.clone()).unwrap();
        assert!(matches!(s.write("FAVORITE", &["1"]), Err(WriteError::Refused(_))));
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&s.path, perms).unwrap();
    }

    #[test]
    fn database_failure_restores_the_original() {
        let s = Scratch::new("flac.flac");
        let original = fs::read(&s.path).unwrap();
        let values = vec!["1".to_string()];
        let result = write_field(&s.path, s.stamp(), "FAVORITE", &values, |_| {
            Err(AppError::Other("disk full".into()))
        });
        assert!(matches!(result, Err(WriteError::Failed { .. })));
        assert_eq!(fs::read(&s.path).unwrap(), original, "byte-identical original");
        assert!(s.leftovers().is_empty(), "{:?}", s.leftovers());
    }

    #[test]
    fn a_playing_file_can_be_replaced() {
        // The decoder opens files with Rust's default sharing; it keeps
        // reading the old content while the new file takes its place.
        let s = Scratch::new("mp3v23.mp3");
        let original = fs::read(&s.path).unwrap();
        let mut held = File::open(&s.path).unwrap();
        s.write("FAVORITE", &["1"]).unwrap();
        let mut still = Vec::new();
        held.read_to_end(&mut still).unwrap();
        assert_eq!(still, original);
        assert_eq!(s.values("FAVORITE"), vec!["1"]);
    }

    /// A solid-colour image: JPEG or PNG.
    fn image_bytes(w: u32, h: u32, png: bool) -> Vec<u8> {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([20, 120, 220])));
        let mut out = Vec::new();
        let format = if png { image::ImageFormat::Png } else { image::ImageFormat::Jpeg };
        img.write_to(&mut io::Cursor::new(&mut out), format).unwrap();
        out
    }

    /// The art cache name of an image.
    fn cache_name(data: &[u8]) -> String {
        format!("{}.{}", &blake3::hash(data).to_hex().as_str()[..32], art::sniff(data).unwrap())
    }

    fn write_pictures_to(s: &Scratch, action: PictureAction, image: Option<&[u8]>) -> Result<Outcome, WriteError> {
        let edit = Edit::Pictures(PictureEdit::Action { action, image: image.map(|d| Arc::new(d.to_vec())) });
        write_file(&s.path, s.stamp(), &edit, |_| Ok(()))
    }

    fn set_picture(image: &[u8], pic_type: &str, description: &str) -> PictureAction {
        PictureAction::Set { image: cache_name(image), pic_type: pic_type.into(), description: description.into(), replace_all: false }
    }

    /// (picture type, BLAKE3) of the pictures a scan would see.
    fn pictures_of(s: &Scratch) -> Vec<(String, [u8; 32])> {
        scanner::snapshot_file(&s.path, None).unwrap().pictures.into_iter().map(|p| (p.1, p.3)).collect()
    }

    #[test]
    fn pictures_round_trip_in_every_writable_format() {
        let front = image_bytes(64, 48, false);
        let back = image_bytes(20, 20, true);
        let hash = |d: &[u8]| *blake3::hash(d).as_bytes();
        let cache = art::ArtCache::new(std::env::temp_dir().join(format!("pulsar-tw-pictures-{}", std::process::id())));
        for f in ["mp3v23.mp3", "mp3v24.mp3", "flac.flac", "vorbis.ogg", "opus.opus", "m4a.m4a", "wav.wav", "aiff.aiff"] {
            let s = Scratch::new(f);
            let mp4 = f == "m4a.m4a";
            let typed = |t: &str| if mp4 { "Other".to_string() } else { t.to_string() };
            // Start without pictures (the FLAC fixture has one).
            if !pictures_of(&s).is_empty() {
                assert!(matches!(write_pictures_to(&s, PictureAction::Remove { types: None, images: None }, None), Ok(Outcome::Written)), "{f}");
            }
            let before = scanner::snapshot_file(&s.path, None).unwrap();

            // A front cover, with a Unicode description (UTF-16 in ID3v2.3).
            let r = write_pictures_to(&s, set_picture(&front, "front", "Cover ♪"), Some(&front));
            assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
            assert!(matches!(write_pictures_to(&s, set_picture(&front, "front", "Cover ♪"), Some(&front)), Ok(Outcome::Unchanged)), "{f}: no-op");
            assert_eq!(pictures_of(&s), vec![(typed("CoverFront"), hash(&front))], "{f}");
            let after = scanner::snapshot_file(&s.path, None).unwrap();
            assert_eq!(after.tags, before.tags, "{f}: other tags unchanged");
            assert_eq!(scanner::embedded_art(&s.path, &cache).unwrap(), Some(cache_name(&front)), "{f}: the cover a scan stores");

            // A back cover (PNG) goes after it.
            let r = write_pictures_to(&s, set_picture(&back, "back", ""), Some(&back));
            assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
            let pics = pictures_of(&s);
            assert_eq!(pics.len(), 2, "{f}: {pics:?}");
            assert!(pics.contains(&(typed("CoverBack"), hash(&back))), "{f}: {pics:?}");
            assert_eq!(scanner::embedded_art(&s.path, &cache).unwrap(), Some(cache_name(&front)), "{f}: still the front cover");

            // Types: the back cover becomes the front cover (not in MP4).
            let r = write_pictures_to(&s, PictureAction::SetType { image: Some(cache_name(&back)), pic_type: "front".into() }, None);
            if mp4 {
                assert!(matches!(r, Ok(Outcome::Unchanged)), "m4a has no picture types");
            } else {
                assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
                let pics = pictures_of(&s);
                assert!(pics.contains(&("CoverFront".into(), hash(&back))) && pics.contains(&("Other".into(), hash(&front))), "{f}: {pics:?}");
                let r = write_pictures_to(&s, PictureAction::SetType { image: Some(cache_name(&front)), pic_type: "front".into() }, None);
                assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
            }

            // Resize: the 64 px front cover shrinks to 32 px, the 20 px PNG stays.
            let r = write_pictures_to(&s, PictureAction::Resize { max_size: 32, quality: 80, images: None }, None);
            assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
            let pics = pictures_of(&s);
            assert_eq!(pics.len(), 2, "{f}");
            assert!(!pics.iter().any(|p| p.1 == hash(&front)), "{f}: resized");
            assert!(pics.iter().any(|p| p.1 == hash(&back)), "{f}: kept");

            // Remove one picture by content, then all.
            let r = write_pictures_to(&s, PictureAction::Remove { types: None, images: Some(vec![cache_name(&back)]) }, None);
            assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
            assert_eq!(pictures_of(&s).len(), 1, "{f}");
            let r = write_pictures_to(&s, PictureAction::Remove { types: None, images: None }, None);
            assert!(matches!(r, Ok(Outcome::Written)), "{f}: {:?}", r.err());
            assert!(pictures_of(&s).is_empty(), "{f}");
            assert_eq!(scanner::embedded_art(&s.path, &cache).unwrap(), None, "{f}");
            assert_eq!(scanner::snapshot_file(&s.path, None).unwrap().tags, before.tags, "{f}: other tags unchanged");
            assert!(s.leftovers().is_empty(), "{f}: {:?}", s.leftovers());
        }
        cache.clear();
    }

    #[test]
    fn pictures_in_an_ape_tag() {
        // An MP3 whose only tag is APE: the ID3v2 tag stripped, an APE tag added.
        let s = Scratch::new("mp3v24.mp3");
        let bytes = fs::read(&s.path).unwrap();
        let header = id3_splice::parse_header(&bytes).unwrap();
        fs::write(&s.path, &bytes[10 + header.size..]).unwrap();
        let mut ape = ApeTag::default();
        ape.insert(ApeItem::new("Title".into(), ItemValue::Text("Ape title".into())).unwrap());
        let mut file = OpenOptions::new().read(true).write(true).open(&s.path).unwrap();
        ape.save_to(&mut file, WriteOptions::default()).unwrap();
        drop(file);
        assert_eq!(scanner::snapshot_file(&s.path, None).unwrap().tag_type, Some(TagType::Ape));

        let front = image_bytes(24, 24, false);
        let back = image_bytes(12, 12, true);
        let r = write_pictures_to(&s, set_picture(&front, "front", "cover"), Some(&front));
        assert!(matches!(r, Ok(Outcome::Written)), "{:?}", r.err());
        let r = write_pictures_to(&s, set_picture(&back, "back", ""), Some(&back));
        assert!(matches!(r, Ok(Outcome::Written)), "{:?}", r.err());
        let hash = |d: &[u8]| *blake3::hash(d).as_bytes();
        let mut pics = pictures_of(&s);
        pics.sort();
        assert_eq!(pics, vec![("CoverBack".to_string(), hash(&back)), ("CoverFront".to_string(), hash(&front))]);
        // One picture per type: a second back cover would replace the first.
        let r = write_pictures_to(&s, PictureAction::SetType { image: Some(cache_name(&front)), pic_type: "back".into() }, None);
        assert!(matches!(r, Err(WriteError::Refused(_))), "two back covers");
        let r = write_pictures_to(&s, PictureAction::Remove { types: None, images: None }, None);
        assert!(matches!(r, Ok(Outcome::Written)), "{:?}", r.err());
        assert!(pictures_of(&s).is_empty());
        assert_eq!(s.values("Title"), vec!["Ape title"]);
    }

    #[test]
    fn picture_writes_keep_other_frames_and_refuse_bad_input() {
        let s = Scratch::new("mp3v24.mp3");
        s.write("LOVE RATING", &["L"]).unwrap();
        let front = image_bytes(16, 16, false);
        write_pictures_to(&s, set_picture(&front, "front", ""), Some(&front)).unwrap();
        assert_eq!(s.values("LOVE RATING"), vec!["L"]);
        // The image must be loaded; a picture list must hold images.
        assert!(write_pictures_to(&s, set_picture(&front, "front", ""), None).is_err());
        let bad = Edit::Pictures(PictureEdit::List(vec![NewPicture {
            pic_type: PictureType::CoverFront,
            mime: "image/jpeg".into(),
            description: String::new(),
            data: Arc::new(b"not an image".to_vec()),
        }]));
        assert!(matches!(write_file(&s.path, s.stamp(), &bad, |_| Ok(())), Err(WriteError::Refused(_))));
        // APE-like rule checks happen per format: MP4 refuses WebP data.
        let m4a = Scratch::new("m4a.m4a");
        let webp = Edit::Pictures(PictureEdit::List(vec![NewPicture {
            pic_type: PictureType::Other,
            mime: "image/webp".into(),
            description: String::new(),
            data: Arc::new(b"RIFF    WEBPVP8 ".to_vec()),
        }]));
        assert!(matches!(write_file(&m4a.path, m4a.stamp(), &webp, |_| Ok(())), Err(WriteError::Refused(_))));
    }

    #[cfg(windows)]
    #[test]
    fn a_file_locked_by_another_program_is_left_alone() {
        use std::os::windows::fs::OpenOptionsExt;
        let s = Scratch::new("mp3v23.mp3");
        let original = fs::read(&s.path).unwrap();
        // Read sharing only, as many players and editors open files.
        let _held = OpenOptions::new().read(true).share_mode(1).open(&s.path).unwrap();
        let err = s.write("FAVORITE", &["1"]).err().expect("must fail");
        assert!(err.to_string().contains("in use"), "{err}");
        assert_eq!(fs::read(&s.path).unwrap(), original);
        assert!(s.leftovers().is_empty(), "{:?}", s.leftovers());
    }

    #[test]
    fn opus_gain_tags_can_be_written_and_removed() {
        let changes = |pairs: &[(&str, &[&str])]| -> BTreeMap<String, Vec<String>> {
            pairs.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect()
        };
        let s = Scratch::new("opus.opus");
        let out = s.dir.join("out.opus");
        let edit = Edit::Fields(changes(&[("r128_track_gain", &["-2560"]), ("r128_album_gain", &["256"]), ("replaygain_track_gain", &["+1.00 dB"])]));
        edit_into(&s.path, &out, &edit).unwrap();
        let tags = scanner::snapshot_file(&out, None).unwrap().tags;
        assert!(tags.contains(&("R128_TRACK_GAIN".to_string(), "-2560".to_string())), "{tags:?}");
        assert!(tags.contains(&("R128_ALBUM_GAIN".to_string(), "256".to_string())), "{tags:?}");
        // Overwriting clears the ReplayGain tag playback would otherwise prefer.
        let cleared = s.dir.join("cleared.opus");
        edit_into(&out, &cleared, &Edit::Fields(changes(&[("r128_track_gain", &["0"]), ("replaygain_track_gain", &[])]))).unwrap();
        let tags = scanner::snapshot_file(&cleared, None).unwrap().tags;
        assert!(tags.contains(&("R128_TRACK_GAIN".to_string(), "0".to_string())), "{tags:?}");
        assert!(!tags.iter().any(|(k, _)| k.eq_ignore_ascii_case("REPLAYGAIN_TRACK_GAIN")), "{tags:?}");
    }

    #[test]
    fn a_write_keeps_the_custom_flags() {
        // write_track stores the snapshot's flags, so they must survive a tag
        // write as well as a scan.
        for name in ["mp3v23.mp3", "flac.flac", "m4a.m4a"] {
            let s = Scratch::new(name);
            assert!(matches!(s.write("MY FIELD", &["Mine"]).unwrap(), Outcome::Written));
            let snapshot = scanner::snapshot_file(&s.path, None).unwrap();
            assert_eq!(snapshot.tags.len(), snapshot.custom.len(), "{name}");
            let flag = snapshot.tags.iter().zip(&snapshot.custom).find(|((k, _), _)| field_name(k) == "MY FIELD");
            assert_eq!(flag.map(|(_, c)| *c), Some(true), "{name}: {:?}", snapshot.tags);
        }
    }
}
