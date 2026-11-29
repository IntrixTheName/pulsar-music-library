//! Standard fields Pulsar can write (v0.4, the Tag Editor), and where each
//! one lives in every tag format.
//!
//! Reading uses [`tags::DEFAULT_TAGS`], whose rows mix the keys of every
//! format. Writing needs one exact key per format (and, for ID3v2, per
//! version), so this table lists them explicitly. A field missing for a
//! format can't be written to files of that format; the write is refused
//! with a reason instead of being approximated. Every write is still checked
//! by reading the copy back (see `tag_writer`), so a wrong entry here fails
//! safely.
//!
//! Multi-value fields: ID3v2 joins values with NUL (the v2.4 convention, also
//! used in v2.3 by common taggers and read by Pulsar's scanner), Vorbis
//! comments repeat the field, MP4 atoms hold several data items, APE joins
//! with NUL.

use super::tags;

/// Where a field lives in an ID3v2 tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Id3 {
    /// A text frame valid in ID3v2.3 and 2.4.
    Text(&'static str),
    /// A text frame that only exists in ID3v2.4.
    TextV24(&'static str),
    /// A date: `TDRC`/`TDOR` in v2.4; in v2.3 `TYER`/`TORY` (four-digit years only).
    Date { v24: &'static str, v23: &'static str },
    /// `TRCK`/`TPOS`: "number/total" in one frame.
    Position { frame: &'static str, total: bool },
    /// `COMM` (language "eng", empty description).
    Comment,
    /// A `TXXX` frame with this description.
    Txxx(&'static str),
    None,
}

/// Where a field lives in an MP4 `ilst`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mp4 {
    /// A text atom (`©nam`, `aART`, …).
    Atom(&'static str),
    /// A freeform `----:com.apple.iTunes:<name>` atom.
    Freeform(&'static str),
    /// `trkn` / `disk`: numbers only.
    Position { disc: bool, total: bool },
    None,
}

#[derive(Debug, Clone, Copy)]
pub struct WritableField {
    /// Neutral id (see `tags::DEFAULT_TAGS`).
    pub id: &'static str,
    pub id3: Id3,
    /// Vorbis comment field name; "" = not writable.
    pub vorbis: &'static str,
    pub mp4: Mp4,
    /// APE item key; "" = not writable.
    pub ape: &'static str,
    /// Usually holds several values (artists, genres…); editors split input on ";".
    pub multi: bool,
}

const fn f(id: &'static str, id3: Id3, vorbis: &'static str, mp4: Mp4, ape: &'static str, multi: bool) -> WritableField {
    WritableField { id, id3, vorbis, mp4, ape, multi }
}

use Id3::{Comment, Date, Position as Id3Pos, Text, TextV24, Txxx};
use Mp4::{Atom, Freeform, Position as Mp4Pos};

#[rustfmt::skip]
pub const WRITABLE: &[WritableField] = &[
    f("title",                   Text("TIT2"),  "TITLE",          Atom("\u{a9}nam"),          "Title",          false),
    f("subtitle",                Text("TIT3"),  "SUBTITLE",       Freeform("SUBTITLE"),       "Subtitle",       false),
    f("artist",                  Text("TPE1"),  "ARTIST",         Atom("\u{a9}ART"),          "Artist",         true),
    f("artists",                 Txxx("ARTISTS"), "ARTISTS",      Freeform("ARTISTS"),        "Artists",        true),
    f("album_artist",            Text("TPE2"),  "ALBUMARTIST",    Atom("aART"),               "Album Artist",   true),
    f("album",                   Text("TALB"),  "ALBUM",          Atom("\u{a9}alb"),          "Album",          false),
    f("disc_subtitle",           TextV24("TSST"), "DISCSUBTITLE", Freeform("DISCSUBTITLE"),   "DiscSubtitle",   false),
    f("grouping",                Text("TIT1"),  "GROUPING",       Atom("\u{a9}grp"),          "Grouping",       false),
    f("composer",                Text("TCOM"),  "COMPOSER",       Atom("\u{a9}wrt"),          "Composer",       true),
    f("conductor",               Text("TPE3"),  "CONDUCTOR",      Freeform("CONDUCTOR"),      "Conductor",      true),
    f("lyricist",                Text("TEXT"),  "LYRICIST",       Freeform("LYRICIST"),       "Lyricist",       true),
    f("remixer",                 Text("TPE4"),  "REMIXER",        Freeform("REMIXER"),        "MixArtist",      true),
    f("track_number",            Id3Pos { frame: "TRCK", total: false }, "TRACKNUMBER", Mp4Pos { disc: false, total: false }, "Track", false),
    f("track_total",             Id3Pos { frame: "TRCK", total: true },  "TRACKTOTAL",  Mp4Pos { disc: false, total: true },  "Track", false),
    f("disc_number",             Id3Pos { frame: "TPOS", total: false }, "DISCNUMBER",  Mp4Pos { disc: true, total: false },  "Disc",  false),
    f("disc_total",              Id3Pos { frame: "TPOS", total: true },  "DISCTOTAL",   Mp4Pos { disc: true, total: true },   "Disc",  false),
    f("year",                    Date { v24: "TDRC", v23: "TYER" }, "DATE", Atom("\u{a9}day"),     "Year",           false),
    f("original_release_date",   Date { v24: "TDOR", v23: "TORY" }, "ORIGINALDATE", Freeform("ORIGINALDATE"), "", false),
    f("genre",                   Text("TCON"),  "GENRE",          Atom("\u{a9}gen"),          "Genre",          true),
    f("mood",                    TextV24("TMOO"), "MOOD",         Freeform("MOOD"),           "Mood",           true),
    f("initial_key",             Text("TKEY"),  "INITIALKEY",     Freeform("initialkey"),     "",               false),
    f("bpm",                     Text("TBPM"),  "BPM",            Mp4::None,                  "",               false),
    f("compilation",             Text("TCMP"),  "COMPILATION",    Mp4::None,                  "Compilation",    false),
    f("language",                Text("TLAN"),  "LANGUAGE",       Freeform("LANGUAGE"),       "Language",       true),
    f("media_type",              Text("TMED"),  "MEDIA",          Freeform("MEDIA"),          "Media",          false),
    f("album_sort_order",        Text("TSOA"),  "ALBUMSORT",      Atom("soal"),               "ALBUMSORT",      false),
    f("album_artist_sort_order", Text("TSO2"),  "ALBUMARTISTSORT", Atom("soaa"),              "ALBUMARTISTSORT", false),
    f("artist_sort_order",       Text("TSOP"),  "ARTISTSORT",     Atom("soar"),               "ARTISTSORT",     false),
    f("title_sort_order",        Text("TSOT"),  "TITLESORT",      Atom("sonm"),               "TITLESORT",      false),
    f("composer_sort_order",     Text("TSOC"),  "COMPOSERSORT",   Atom("soco"),               "COMPOSERSORT",   false),
    f("publisher",               Text("TPUB"),  "PUBLISHER",      Mp4::None,                  "Publisher",      false),
    f("label",                   Txxx("LABEL"), "LABEL",          Freeform("LABEL"),          "Label",          false),
    f("copyright",               Text("TCOP"),  "COPYRIGHT",      Atom("cprt"),               "Copyright",      false),
    f("isrc",                    Text("TSRC"),  "ISRC",           Freeform("ISRC"),           "ISRC",           false),
    f("barcode",                 Txxx("BARCODE"), "BARCODE",      Freeform("BARCODE"),        "Barcode",        false),
    f("catalog_number",          Txxx("CATALOGNUMBER"), "CATALOGNUMBER", Freeform("CATALOGNUMBER"), "CatalogNumber", false),
    f("encoded_by",              Text("TENC"),  "ENCODEDBY",      Atom("\u{a9}enc"),          "EncodedBy",      false),
    f("comment",                 Comment,       "COMMENT",        Atom("\u{a9}cmt"),          "Comment",        false),
    f("replaygain_track_gain",   Txxx("REPLAYGAIN_TRACK_GAIN"), "REPLAYGAIN_TRACK_GAIN", Freeform("replaygain_track_gain"), "REPLAYGAIN_TRACK_GAIN", false),
    f("replaygain_track_peak",   Txxx("REPLAYGAIN_TRACK_PEAK"), "REPLAYGAIN_TRACK_PEAK", Freeform("replaygain_track_peak"), "REPLAYGAIN_TRACK_PEAK", false),
    f("replaygain_album_gain",   Txxx("REPLAYGAIN_ALBUM_GAIN"), "REPLAYGAIN_ALBUM_GAIN", Freeform("replaygain_album_gain"), "REPLAYGAIN_ALBUM_GAIN", false),
    f("replaygain_album_peak",   Txxx("REPLAYGAIN_ALBUM_PEAK"), "REPLAYGAIN_ALBUM_PEAK", Freeform("replaygain_album_peak"), "REPLAYGAIN_ALBUM_PEAK", false),
    // Opus gain (Q7.8 dB, relative to -23 LUFS). Opus has no other standard
    // place for it. MP4 has none at all, and nothing reads it there.
    f("r128_track_gain",         Txxx("R128_TRACK_GAIN"), "R128_TRACK_GAIN", Mp4::None, "R128_TRACK_GAIN", false),
    f("r128_album_gain",         Txxx("R128_ALBUM_GAIN"), "R128_ALBUM_GAIN", Mp4::None, "R128_ALBUM_GAIN", false),
    f("musicbrainz_track_id",    Txxx("MusicBrainz Release Track Id"), "MUSICBRAINZ_RELEASETRACKID", Freeform("MusicBrainz Release Track Id"), "MUSICBRAINZ_RELEASETRACKID", false),
    f("musicbrainz_album_id",    Txxx("MusicBrainz Album Id"), "MUSICBRAINZ_ALBUMID", Freeform("MusicBrainz Album Id"), "MUSICBRAINZ_ALBUMID", false),
    f("musicbrainz_release_group_id", Txxx("MusicBrainz Release Group Id"), "MUSICBRAINZ_RELEASEGROUPID", Freeform("MusicBrainz Release Group Id"), "MUSICBRAINZ_RELEASEGROUPID", false),
    f("musicbrainz_artist_id",   Txxx("MusicBrainz Artist Id"), "MUSICBRAINZ_ARTISTID", Freeform("MusicBrainz Artist Id"), "MUSICBRAINZ_ARTISTID", true),
    f("musicbrainz_album_artist_id", Txxx("MusicBrainz Album Artist Id"), "MUSICBRAINZ_ALBUMARTISTID", Freeform("MusicBrainz Album Artist Id"), "MUSICBRAINZ_ALBUMARTISTID", true),
    f("musicbrainz_work_id",     Txxx("MusicBrainz Work Id"), "MUSICBRAINZ_WORKID", Freeform("MusicBrainz Work Id"), "MUSICBRAINZ_WORKID", false),
];

/// The writable standard field with this neutral id.
pub fn writable(id: &str) -> Option<&'static WritableField> {
    WRITABLE.iter().find(|w| w.id == id)
}

/// Native keys to remove from a file before writing `id`: every key the
/// library reads for that field, plus aliases the scanner folds into it
/// (Vorbis `TOTALTRACKS`, `YEAR`).
pub fn keys_to_clear(id: &str) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = tags::by_id(id).map(|d| d.keys.to_vec()).unwrap_or_default();
    match id {
        "track_total" => keys.push("TOTALTRACKS"),
        "disc_total" => keys.push("TOTALDISCS"),
        _ => {}
    }
    keys
}

/// ID3v2 frames that both hold one field, most standard first. Writing the
/// field by its id keeps the frame the file already uses; writing a frame by
/// name touches only that frame, which is how one is converted into the other.
pub fn id3_alternates(id: &str) -> &'static [&'static str] {
    match id {
        "grouping" => &["TIT1", "GRP1"],
        _ => &[],
    }
}

/// The field that shares a native key with `id` ("3/12" in one `TRCK`).
pub fn position_partner(id: &str) -> Option<&'static str> {
    match id {
        "track_number" => Some("track_total"),
        "track_total" => Some("track_number"),
        "disc_number" => Some("disc_total"),
        "disc_total" => Some("disc_number"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_writable_field_is_a_known_field() {
        for w in WRITABLE {
            assert!(tags::by_id(w.id).is_some(), "{} is not in DEFAULT_TAGS", w.id);
        }
        let mut ids: Vec<&str> = WRITABLE.iter().map(|w| w.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), WRITABLE.len(), "duplicate ids");
    }
}
