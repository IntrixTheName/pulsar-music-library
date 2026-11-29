# Tags

Tags are the information stored inside your music files: title, artist, album, and anything else a tagger wrote, including custom fields. Pulsar reads them during a [scan](scanning.md). Pulsar itself doesn't edit them, with exceptions you opt into: with [Favorites](favorites.md) turned on, starring a track writes (and un-starring removes) one custom tag, and modules you turn on can write tags the same safe way, most notably the official [Tag Editor](../modules/tag-editor.md) (standard and custom fields) and [Lyrics](../modules/lyrics.md).

## Keys and names

Each file format stores tags under its own **keys**. The artist, for example, is `TPE1` in an MP3 (ID3v2), `ARTIST` in a FLAC or Ogg file (Vorbis comments), `©ART` in an M4A file, and `Artist` in APE tags. Pulsar maps every key to a friendly **name**, and keys with the same name are treated as one tag everywhere in the app: grouping, sorting, columns and entry fields.

Pulsar ships with names for over 100 common tags across ID3v2.3/2.4, Vorbis, MP4, APE, RIFF INFO and AIFF, including iTunes extras (e.g. `GRP1` → Grouping, `TSO2` → Album Artist Sort Order), ReplayGain and MusicBrainz fields. A key Pulsar has no name for is shown under the key itself, for example a custom ID3 field `TXXX:Series` appears as **Series**.

You can see and change the mapping in [Settings → Library → Tags](../settings/README.md#library--tags): rename a key, or give two keys the same name to merge them.

Behind each built-in name is also a permanent, format-neutral **id** (`artist`, `year`, `track_number`, …) that [add-on modules](../modules/api-reference.md#tags-and-field-ids) use, so a module keeps working when you rename a tag. Custom fields use their own name as their id (`LOVE RATING`).

### Special cases

- **ID3 `TXXX` (user-defined text) frames** are stored under their description, e.g. `TXXX:MOOD` → `MOOD`. A `TXXX` frame with an empty description is shown as **Untitled Text (TXXX)**, which is hidden from Group by and Sort by by default.
- **Custom tags are marked**. Each stored value records whether it is a custom tag: an ID3 `TXXX` frame, an MP4 `----` field, or, in Vorbis and APE, which have no separate place for them, a key outside Pulsar's standard table. This says how a value is stored, not what it means: `TXXX:REPLAYGAIN_TRACK_GAIN` is marked, and a file with both `TXXX:USLT` and a real `USLT` has one marked and one unmarked value under `USLT`. Both still count as lyrics. Query it with the `custom` column of [`tag_values`](../playlists/sql-reference.md#tag_values-one-row-per-tag-value), or see it per file in the Tag Editor's [Detail view](../modules/tag-editor.md).
- **Track and disc totals** ("3/12") are stored separately as `TRACKTOTAL` and `DISCTOTAL`, because some formats pack them into the same field as the number. A track or disc number that isn't a number pair (ID3 allows any text, e.g. `A1` or `Disc A`) is stored whole under its own key (`TRCK` / `TPOS`), exactly as written.
- **Synced lyrics** (ID3 `SYLT`) are read by Pulsar's own tolerant reader; a damaged frame only loses the lyrics and is reported as a warning in the scan report. They are stored as LRC text with millisecond times. The language and description of ID3 lyrics frames (`USLT`, `SYLT`) are kept too, so several versions of a track's lyrics can be told apart (see [Lyrics](../modules/lyrics.md)).
- **Values are shown exactly as stored.** If another program wrote a strange value into a file, Pulsar shows it as-is.
- Which tag block is read: each file's main tag (e.g. ID3v2 for MP3), or its first tag if it has no main one.
- **Favorite** is Pulsar's own favorites tag (`TXXX:FAVORITE`, `FAVORITE`, `----:com.apple.iTunes:FAVORITE`), written when you star tracks with the Pulsar tag chosen; see [Favorites](favorites.md).

## Multi-value tags

A tag can hold several values, for example two artists. Pulsar keeps every value, in file order (ID3v2.4 values separated by NUL characters are split too). One rule applies everywhere:

| Where | Behavior |
|---|---|
| Sidebar grouping | The track is listed under **each** value |
| Display (columns, entries, now playing) | Values joined with `; `, e.g. `Artist A; Artist B` |
| Sorting | By the joined text, so by the first value, then the rest |

## Built-in fields

Eight names feed Pulsar's built-in track fields: **Title, Artist, Album, Album Artist, Genre, Year, Track Number, Disc Number**. They are always available without extra loading, and their keys can't be renamed in Settings → Library → Tags (renaming would empty those fields). A few are interpreted:

- **Year** keeps only the year of a full date (`2004-05-01` → `2004`); anything else is shown as written.
- **Track Number** and **Disc Number** use the number (`3/12` → 3, `07` → 7). Any other value (`A1`, `Disc A`, `2023 Final`) is kept as text: it is shown as written, sorts after the numbers, and in the Albums view a text disc number becomes the disc's header. Auto-playlist rules comparing a number (Track Number < 5) skip values that don't start with a number, such as `A1`.
- **Title**, **Album** and the numbers use the first value of a multi-value tag; Artist, Album Artist and Genre join all values.
- A track without a Title is shown by its file name. Tracks without an Album Artist are grouped into albums by album title and folder (see [Albums view](views.md#albums-view)).

## The Group and Sort switches

Every tag name has two switches in Settings → Library → Tags:

| Switch | Controls |
|---|---|
| **Group** | Whether the tag is offered in the sidebar's **Group by** list |
| **Sort** | Whether the tag is offered in the Albums view's **Sort by** list, and whether the Tracks view can be sorted by its column |

They apply to every key sharing the name. Lyrics, comments, descriptions, ReplayGain values, MusicBrainz IDs and URLs start with both switches off; everything else starts with both on.

## Changing names

In Settings → Library → Tags, click a name to edit it; Enter or clicking away saves, Escape cancels. Clear the name (or click **Reset**) to restore the default.

When a renamed tag was in use, Pulsar follows the rename: the Group by / Sort by choice, Tracks view columns, the Tracks view sort column, Albums view entry fields, and the rules and sort field of [auto-playlists](../playlists/README.md#when-a-tag-is-renamed) that used the old name switch to the new one. A key renamed into a name that already exists takes over that name's Group/Sort switches.

This only happens once **no key uses the old name any more**. If you rename one of several keys that share a name (say, give SYLT its own name while USLT stays "Lyrics"), everything keeps using the old name, which now covers only the remaining keys. Renaming a key *into* an existing name (merging) does update references; they then match both keys. Resetting a name to its default counts as a rename too.

Custom names and switches are stored in the library database, so **Force rescan resets them** to the defaults.
