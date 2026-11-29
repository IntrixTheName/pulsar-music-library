//! Vanilla tag definitions: the colloquial name each native tag key is known
//! by, and whether that tag is offered in the library's "Group by" and
//! "Sort by" pickers by default.
//!
//! This is the one place to review or adjust the defaults. Each row is one
//! colloquial name followed by every native key (across tag formats) that maps
//! to it. The keys are what lofty's `ItemKey::map_key` yields for each format
//! (see `scanner::read_track`), plus a few non-standard keys seen in the wild:
//! - ID3v2: frame IDs (`TPE1`), or the description of a `TXXX` frame
//!   (`REPLAYGAIN_TRACK_GAIN`, `MusicBrainz Album Id`, ffmpeg's `album-sort`).
//! - Vorbis comments (FLAC, OGG, OPUS): field names (`ARTIST`).
//! - MP4 (M4A): atom names (`©ART`) or freeform `----:com.apple.iTunes:<name>`.
//! - APE, RIFF INFO (WAV) and AIFF text chunks.
//!
//! Keys missing from this list are added to the database the first time a
//! scan finds them, named after themselves and allowed in both pickers.
//!
//! Users can rename tags and toggle both flags in Settings → Library → Tags. Changing a
//! default here only affects rows the user hasn't customized (see
//! `db::seed_default_tags`), or every row after a "Force rescan".

use std::collections::HashMap;
use std::sync::OnceLock;

pub struct TagDefault {
    /// Permanent, format-neutral id used by the module API (`artist`, `year`,
    /// `track_number`). Never change one: modules store and compare them.
    /// `ids_are_frozen` below fails if an id changes.
    pub id: &'static str,
    /// Default colloquial name (users can rename it).
    pub name: &'static str,
    /// Offered in the sidebar's "Group by" picker.
    pub allow_group: bool,
    /// Offered in the main panel's "Sort by" picker.
    pub allow_sort: bool,
    pub keys: &'static [&'static str],
}

/// Offered for both grouping and sorting.
const fn both(id: &'static str, name: &'static str, keys: &'static [&'static str]) -> TagDefault {
    TagDefault { id, name, allow_group: true, allow_sort: true, keys }
}

/// Long text (lyrics, comments) and opaque values (IDs, URLs, ReplayGain),
/// which make poor groups and sort keys.
const fn neither(id: &'static str, name: &'static str, keys: &'static [&'static str]) -> TagDefault {
    TagDefault { id, name, allow_group: false, allow_sort: false, keys }
}

/// Offered for sorting but not grouping.
const fn sort_only(id: &'static str, name: &'static str, keys: &'static [&'static str]) -> TagDefault {
    TagDefault { id, name, allow_group: false, allow_sort: true, keys }
}

/// MP4 freeform atom key for an iTunes-namespaced field.
macro_rules! itunes {
    ($name:literal) => {
        concat!("----:com.apple.iTunes:", $name)
    };
}

#[rustfmt::skip]
pub const DEFAULT_TAGS: &[TagDefault] = &[
    // ---- Titles & people ----------------------------------------------------
    both("title",                       "Title",                        &["TIT2", "TITLE", "\u{a9}nam", "Title", "INAM", "NAME"]),
    both("subtitle",                    "Subtitle",                     &["TIT3", "SUBTITLE", itunes!("SUBTITLE"), "Subtitle"]),
    both("artist",                      "Artist",                       &["TPE1", "ARTIST", "\u{a9}ART", "Artist", "IART", "AUTH"]),
    both("artists",                     "Artists",                      &["ARTISTS", itunes!("ARTISTS"), "Artists"]),
    both("album_artist",                "Album Artist",                 &["TPE2", "ALBUMARTIST", "aART", "Album Artist"]),
    both("album",                       "Album",                        &["TALB", "ALBUM", "\u{a9}alb", "Album", "IPRD"]),
    both("disc_subtitle",               "Disc Subtitle",                &["TSST", "DISCSUBTITLE", itunes!("DISCSUBTITLE"), "DiscSubtitle"]),
    both("grouping",                    "Grouping",                     &["TIT1", "GRP1", "GROUPING", "\u{a9}grp", "Grouping"]),
    both("work",                        "Work",                         &["WORK", "\u{a9}wrk", "WORKTITLE"]),
    both("movement",                    "Movement",                     &["MVNM", "MOVEMENTNAME", "\u{a9}mvn"]),
    both("movement_number",             "Movement Number",              &["MVIN", "MOVEMENT", "\u{a9}mvi"]),
    both("movement_total",              "Movement Total",               &["MOVEMENTTOTAL", "\u{a9}mvc"]),
    both("composer",                    "Composer",                     &["TCOM", "COMPOSER", "\u{a9}wrt", "Composer", "IMUS"]),
    both("conductor",                   "Conductor",                    &["TPE3", "CONDUCTOR", itunes!("CONDUCTOR"), "Conductor"]),
    both("lyricist",                    "Lyricist",                     &["TEXT", "LYRICIST", itunes!("LYRICIST"), "Lyricist"]),
    both("writer",                      "Writer",                       &["AUTHOR", "Writer", "IWRI"]),
    both("arranger",                    "Arranger",                     &["ARRANGER", "Arranger"]),
    both("director",                    "Director",                     &["DIRECTOR", "\u{a9}dir", "Director"]),
    both("engineer",                    "Engineer",                     &["ENGINEER", itunes!("ENGINEER"), "Engineer"]),
    both("producer",                    "Producer",                     &["PRODUCER", itunes!("PRODUCER"), "Producer", "IPRO"]),
    both("dj_mixer",                    "DJ Mixer",                     &["DJMIXER", itunes!("DJMIXER"), "DjMixer"]),
    both("mix_engineer",                "Mix Engineer",                 &["MIXER", itunes!("MIXER"), "Mixer"]),
    both("remixer",                     "Remixer",                      &["TPE4", "REMIXER", itunes!("REMIXER"), "MixArtist"]),
    both("performer",                   "Performer",                    &["PERFORMER", "Performer"]),
    both("musician_credits",            "Musician Credits",             &["TMCL"]),
    both("involved_people",             "Involved People",              &["TIPL"]),
    both("original_album",              "Original Album",               &["TOAL"]),
    both("original_artist",             "Original Artist",              &["TOPE"]),
    both("original_lyricist",           "Original Lyricist",            &["TOLY"]),
    both("show_name",                   "Show Name",                    &["tvsh"]),

    // ---- Numbering & dates --------------------------------------------------
    both("track_number",                "Track Number",                 &["TRCK", "TRACKNUMBER", "trkn", "Track", "IPRT"]),
    // Synthetic keys: totals share a native key with their number in some
    // formats (ID3 "TRCK" = "3/12"), so the scanner stores them separately.
    both("track_total",                 "Track Total",                  &["TRACKTOTAL"]),
    both("disc_number",                 "Disc Number",                  &["TPOS", "DISCNUMBER", "disk", "Disc"]),
    both("disc_total",                  "Disc Total",                   &["DISCTOTAL"]),
    both("year",                        "Year",                         &["TDRC", "TYER", "DATE", "YEAR", "\u{a9}day", "Year", "ICRD"]),
    both("original_release_date",       "Original Release Date",        &["TDOR", "TORY", "ORIGINALDATE", itunes!("ORIGINALDATE"), "ORIGINALYEAR"]),
    both("release_date",                "Release Date",                 &["TDRL", "RELEASEDATE", itunes!("RELEASEDATE")]),
    both("tagging_time",                "Tagging Time",                 &["TDTG"]),
    both("encoding_time",               "Encoding Time",                &["TDEN"]),

    // ---- Classification -----------------------------------------------------
    both("genre",                       "Genre",                        &["TCON", "GENRE", "\u{a9}gen", "gnre", "Genre", "IGNR"]),
    both("mood",                        "Mood",                         &["TMOO", "MOOD", itunes!("MOOD"), "Mood"]),
    both("color",                       "Color",                        &["COLOR", itunes!("COLOR"), "Color"]),
    both("initial_key",                 "Initial Key",                  &["TKEY", "INITIALKEY", itunes!("initialkey")]),
    both("bpm",                         "BPM",                          &["TBPM", "BPM", "tmpo", itunes!("BPM")]),
    both("rating",                      "Rating",                       &["RATING", "rate", "IRTD"]),
    // Pulsar's own favorite tag (library::favorites): TXXX/Vorbis/APE `FAVORITE`.
    sort_only("favorite",               "Favorite",                     &["FAVORITE", itunes!("FAVORITE")]),
    both("content_advisory",            "Content Advisory",             &["ITUNESADVISORY", "rtng"]),
    both("compilation",                 "Compilation",                  &["TCMP", "COMPILATION", "cpil", "Compilation"]),
    both("language",                    "Language",                     &["TLAN", "LANGUAGE", itunes!("LANGUAGE"), "language", "ILNG"]),
    both("script",                      "Script",                       &["SCRIPT", itunes!("SCRIPT"), "Script"]),
    both("media_type",                  "Media Type",                   &["TMED", "MEDIA", itunes!("MEDIA"), "Media", "ISRF"]),

    // ---- Sort orders --------------------------------------------------------
    // `album-sort` etc. are what ffmpeg writes as TXXX frames in ID3v2.3.
    both("album_sort_order",            "Album Sort Order",             &["TSOA", "ALBUMSORT", "soal", "album-sort"]),
    both("album_artist_sort_order",     "Album Artist Sort Order",      &["TSO2", "ALBUMARTISTSORT", "soaa", "album_artist-sort"]),
    both("artist_sort_order",           "Artist Sort Order",            &["TSOP", "ARTISTSORT", "soar", "artist-sort"]),
    both("title_sort_order",            "Title Sort Order",             &["TSOT", "TITLESORT", "sonm", "title-sort"]),
    both("composer_sort_order",         "Composer Sort Order",          &["TSOC", "COMPOSERSORT", "soco", "composer-sort"]),
    both("show_name_sort_order",        "Show Name Sort Order",         &["sosn"]),

    // ---- Publishing & rights ------------------------------------------------
    both("publisher",                   "Publisher",                    &["TPUB", "PUBLISHER"]),
    both("label",                       "Label",                        &["LABEL", itunes!("LABEL"), "Label"]),
    both("copyright",                   "Copyright",                    &["TCOP", "COPYRIGHT", "cprt", "Copyright", "ICOP", "(c) "]),
    both("license",                     "License",                      &["LICENSE", itunes!("LICENSE")]),
    both("produced_notice",             "Produced Notice",              &["TPRO"]),
    both("isrc",                        "ISRC",                         &["TSRC", "ISRC", itunes!("ISRC")]),
    both("barcode",                     "Barcode",                      &["BARCODE", itunes!("BARCODE"), "Barcode"]),
    both("catalog_number",              "Catalog Number",               &["CATALOGNUMBER", itunes!("CATALOGNUMBER"), "CatalogNumber"]),
    both("radio_station",               "Radio Station",                &["TRSN"]),
    both("radio_station_owner",         "Radio Station Owner",          &["TRSO"]),

    // ---- Encoding & file ----------------------------------------------------
    both("encoded_by",                  "Encoded By",                   &["TENC", "ENCODEDBY", "\u{a9}enc", "EncodedBy", "ITCH"]),
    both("encoder",                     "Encoder",                      &["TSSE", "ENCODER", "\u{a9}too", "ISFT"]),
    both("encoder_settings",            "Encoder Settings",             &["ENCODING"]),
    both("file_type",                   "File Type",                    &["TFLT"]),
    both("file_owner",                  "File Owner",                   &["TOWN"]),
    neither("original_filename",        "Original Filename",            &["TOFN"]),
    neither("length",                   "Length",                       &["TLEN"]),
    neither("playlist_delay",           "Playlist Delay",               &["TDLY"]),

    // ---- Podcasts -----------------------------------------------------------
    both("podcast",                     "Podcast",                      &["PCST", "pcst"]),
    both("podcast_category",            "Podcast Category",             &["TCAT", "catg"]),
    neither("podcast_keywords",         "Podcast Keywords",             &["TKWD", "keyw"]),
    neither("podcast_description",      "Podcast Description",          &["TDES", "ldes"]),
    neither("podcast_url",              "Podcast URL",                  &["WFED", "purl"]),
    neither("podcast_id",               "Podcast ID",                   &["TGID", "egid"]),

    // ---- Long text ----------------------------------------------------------
    neither("comment",                  "Comment",                      &["COMM", "COMMENT", "\u{a9}cmt", "Comment", "ICMT"]),
    neither("description",              "Description",                  &["DESCRIPTION", "desc"]),
    neither("lyrics",                   "Lyrics",                       &["USLT", "LYRICS", "UNSYNCEDLYRICS", "\u{a9}lyr", "Lyrics"]),
    // Synchronized lyrics, stored as LRC text (see scanner::sylt_to_lrc).
    neither("synced_lyrics",            "Synced Lyrics",                &["SYLT"]),
    // TXXX frames with an empty description (or ffmpeg's literal "TXXX").
    neither("untitled_txxx",            "Untitled Text (TXXX)",         &["TXXX"]),

    // ---- Identifiers, URLs, loudness ----------------------------------------
    neither("replaygain_track_gain",    "ReplayGain Track Gain",        &["REPLAYGAIN_TRACK_GAIN", itunes!("replaygain_track_gain")]),
    neither("replaygain_track_peak",    "ReplayGain Track Peak",        &["REPLAYGAIN_TRACK_PEAK", itunes!("replaygain_track_peak")]),
    neither("replaygain_album_gain",    "ReplayGain Album Gain",        &["REPLAYGAIN_ALBUM_GAIN", itunes!("replaygain_album_gain")]),
    neither("replaygain_album_peak",    "ReplayGain Album Peak",        &["REPLAYGAIN_ALBUM_PEAK", itunes!("replaygain_album_peak")]),
    // Opus gain relative to -23 LUFS (Q7.8 fixed point); read by ReplayGain.
    neither("r128_track_gain",          "R128 Track Gain",              &["R128_TRACK_GAIN"]),
    neither("r128_album_gain",          "R128 Album Gain",              &["R128_ALBUM_GAIN"]),
    neither("musicbrainz_recording_id", "MusicBrainz Recording ID",     &["MUSICBRAINZ_TRACKID", itunes!("MusicBrainz Track Id")]),
    neither("musicbrainz_track_id",     "MusicBrainz Track ID",         &["MusicBrainz Release Track Id", "MUSICBRAINZ_RELEASETRACKID", itunes!("MusicBrainz Release Track Id")]),
    neither("musicbrainz_album_id",     "MusicBrainz Album ID",         &["MusicBrainz Album Id", "MUSICBRAINZ_ALBUMID", itunes!("MusicBrainz Album Id")]),
    neither("musicbrainz_release_group_id","MusicBrainz Release Group ID", &["MusicBrainz Release Group Id", "MUSICBRAINZ_RELEASEGROUPID", itunes!("MusicBrainz Release Group Id")]),
    neither("musicbrainz_artist_id",    "MusicBrainz Artist ID",        &["MusicBrainz Artist Id", "MUSICBRAINZ_ARTISTID", itunes!("MusicBrainz Artist Id")]),
    neither("musicbrainz_album_artist_id","MusicBrainz Album Artist ID",  &["MusicBrainz Album Artist Id", "MUSICBRAINZ_ALBUMARTISTID", itunes!("MusicBrainz Album Artist Id")]),
    neither("musicbrainz_work_id",      "MusicBrainz Work ID",          &["MusicBrainz Work Id", "MUSICBRAINZ_WORKID", itunes!("MusicBrainz Work Id")]),
    neither("apple_id",                 "Apple ID",                     &["xid "]),
    neither("audio_file_url",           "Audio File URL",               &["WOAF"]),
    neither("audio_source_url",         "Audio Source URL",             &["WOAS"]),
    neither("artist_url",               "Artist URL",                   &["WOAR"]),
    neither("commercial_url",           "Commercial URL",               &["WCOM"]),
    neither("copyright_url",            "Copyright URL",                &["WCOP"]),
    neither("payment_url",              "Payment URL",                  &["WPAY"]),
    neither("publisher_url",            "Publisher URL",                &["WPUB"]),
    neither("radio_station_url",        "Radio Station URL",            &["WORS"]),
];

/// The vanilla definition a native key belongs to, if any.
pub fn lookup(key: &str) -> Option<&'static TagDefault> {
    static MAP: OnceLock<HashMap<&'static str, &'static TagDefault>> = OnceLock::new();
    MAP.get_or_init(|| {
        DEFAULT_TAGS
            .iter()
            .flat_map(|def| def.keys.iter().map(move |k| (*k, def)))
            .collect()
    })
    .get(key)
    .copied()
}

/// The vanilla definition with neutral id `id` (module API), if any.
pub fn by_id(id: &str) -> Option<&'static TagDefault> {
    DEFAULT_TAGS.iter().find(|def| def.id == id)
}

/// Every (native key, definition) pair, in table order.
pub fn all_keys() -> impl Iterator<Item = (&'static str, &'static TagDefault)> {
    DEFAULT_TAGS
        .iter()
        .flat_map(|def| def.keys.iter().map(move |k| (*k, def)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_and_names_are_unique() {
        let mut keys = HashSet::new();
        for (key, _) in all_keys() {
            assert!(keys.insert(key), "native key {key:?} is listed twice");
        }
        let mut names = HashSet::new();
        for def in DEFAULT_TAGS {
            assert!(names.insert(def.name), "name {:?} has two rows", def.name);
            assert!(!def.keys.is_empty(), "{:?} has no keys", def.name);
        }
    }

    /// The neutral ids are a public interface (module API 1): modules store
    /// and compare them, so they must never change. Add new rows at will, but
    /// never edit or remove an id in this list.
    #[test]
    fn ids_are_frozen() {
        const FROZEN: &[&str] = &[
            "title", "subtitle", "artist", "artists", "album_artist", "album", "disc_subtitle",
            "grouping", "work", "movement", "movement_number", "movement_total", "composer",
            "conductor", "lyricist", "writer", "arranger", "director", "engineer", "producer",
            "dj_mixer", "mix_engineer", "remixer", "performer", "musician_credits",
            "involved_people", "original_album", "original_artist", "original_lyricist",
            "show_name", "track_number", "track_total", "disc_number", "disc_total", "year",
            "original_release_date", "release_date", "tagging_time", "encoding_time", "genre",
            "mood", "color", "initial_key", "bpm", "rating", "favorite", "content_advisory",
            "compilation", "language", "script", "media_type", "album_sort_order",
            "album_artist_sort_order", "artist_sort_order", "title_sort_order",
            "composer_sort_order", "show_name_sort_order", "publisher", "label", "copyright",
            "license", "produced_notice", "isrc", "barcode", "catalog_number", "radio_station",
            "radio_station_owner", "encoded_by", "encoder", "encoder_settings", "file_type",
            "file_owner", "original_filename", "length", "playlist_delay", "podcast",
            "podcast_category", "podcast_keywords", "podcast_description", "podcast_url",
            "podcast_id", "comment", "description", "lyrics", "synced_lyrics", "untitled_txxx",
            "replaygain_track_gain", "replaygain_track_peak", "replaygain_album_gain",
            "replaygain_album_peak", "r128_track_gain", "r128_album_gain",
            "musicbrainz_recording_id", "musicbrainz_track_id", "musicbrainz_album_id",
            "musicbrainz_release_group_id", "musicbrainz_artist_id", "musicbrainz_album_artist_id",
            "musicbrainz_work_id", "apple_id", "audio_file_url", "audio_source_url", "artist_url",
            "commercial_url", "copyright_url", "payment_url", "publisher_url", "radio_station_url",
        ];
        for id in FROZEN {
            assert!(by_id(id).is_some(), "frozen tag id {id:?} is missing from DEFAULT_TAGS");
        }
        let mut ids = HashSet::new();
        for def in DEFAULT_TAGS {
            assert!(ids.insert(def.id), "tag id {:?} has two rows", def.id);
            assert!(
                !def.id.is_empty() && def.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "tag id {:?} must be lower_snake_case",
                def.id
            );
        }
        // The first key in a row's order wins when a file has several (TDRC before TYER).
        assert_eq!(by_id("year").unwrap().keys[..2], ["TDRC", "TYER"]);
    }

    #[test]
    fn long_text_is_not_offered_for_grouping_or_sorting() {
        for key in ["USLT", "SYLT", "COMM", "LYRICS"] {
            let def = lookup(key).unwrap();
            assert!(!def.allow_group && !def.allow_sort, "{key}");
        }
        let artist = lookup("TPE1").unwrap();
        assert!(artist.allow_group && artist.allow_sort);
    }
}

