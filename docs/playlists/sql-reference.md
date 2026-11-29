# Auto-playlist SQL reference

In an auto-playlist's **Advanced: edit as SQL** mode, the playlist is defined by one SQLite query. This page lists what the query can read and the rules it must follow. For the simple rules editor and everything else about auto-playlists, see [Playlists](README.md#auto-playlists).

## Rules for a query

- **Exactly one `SELECT` statement** (a trailing `;` is fine; a `WITH ... SELECT` is fine).
- It returns **exactly one column, named `track_id`**, holding track ids (integers). `NULL` rows are ignored.
- **Rows are used as returned**: duplicate ids make the track appear several times, and `ORDER BY` sets the playlist order. Add `DISTINCT` if you don't want duplicates.
- It may only read the **three views** below. Raw tables (`tracks`, `track_tags`, ...), `PRAGMA`, `ATTACH` and anything that writes are refused.
- It must finish within **10 seconds** and return at most 1,000,000 rows.

These rules are enforced by SQLite itself: the query runs on a read-only connection, SQLite must report the statement as read-only, and an authorizer refuses every action except reading the views and calling functions, while the statement is prepared. A refused query shows its error in the editor (and the editor won't save it); a saved query that later fails shows its error above the playlist.

All of SQLite's built-in functions are available (`lower`, `substr`, `date`, `random`, `group_concat`, window functions, ...).

## The views

The views are a stable interface: columns may be added in later versions, but existing ones won't be renamed or removed.

### `track_info`: one row per track

| Column | Type | Meaning |
|---|---|---|
| `track_id` | integer | The track's id |
| `path` | text | Absolute file path |
| `file_name` | text | File name with extension (`01 Title.mp3`) |
| `format` | text | Lower-case extension: `mp3`, `flac`, `m4a`, ... |
| `bitrate` | integer | kbps (may be NULL) |
| `duration_ms` | integer | Length in milliseconds (may be NULL) |
| `file_size` | integer | Bytes |
| `date_added` | integer | When the track was first scanned, Unix seconds (`date(date_added, 'unixepoch', 'localtime')` gives `YYYY-MM-DD`) |
| `date_modified` | integer | File modification time, Unix **milliseconds** |

### `tag_values`: one row per tag value

| Column | Type | Meaning |
|---|---|---|
| `track_id` | integer | The track |
| `tag_name` | text | The tag's name as shown in Settings → Library → Tags (`Artist`, `Genre`, your custom names) |
| `tag_key` | text | The native key in the file (`TPE1`, `ARTIST`, `©ART`, a TXXX description, ...) |
| `value_index` | integer | Position of the value within a multi-value tag (0, 1, ...) |
| `value` | text | The value, exactly as stored |
| `custom` | integer | 1 if this value is stored as a custom tag: an ID3 `TXXX` frame, an MP4 `----` field, or a Vorbis or APE key outside Pulsar's standard table |

A track with two artists has two `Artist` rows. Several keys can share one name (ID3 `TPE1` and Vorbis `ARTIST` are both `Artist`), so filter by `tag_name` unless you need a specific key. Tags are compared case-sensitively by `=`; use `LIKE` or `COLLATE NOCASE` to ignore case. Renaming a tag in Settings changes its `tag_name`; SQL-mode queries aren't rewritten when that happens (rules-mode ones are), so update them yourself, or filter by `tag_key` if you'd rather not depend on the name.

### `tag_definitions`: one row per known tag key

| Column | Type | Meaning |
|---|---|---|
| `tag_key` | text | Native key |
| `tag_name` | text | Its name |
| `allow_group` | integer | 1 if offered in Group by (Settings → Library → Tags) |
| `allow_sort` | integer | 1 if offered in Sort by |

## Examples

Files with a `TXXX:USLT` frame, which looks like real lyrics under its key:

```sql
SELECT DISTINCT track_id FROM tag_values WHERE tag_key = 'USLT' AND custom = 1
```

Favorites, here with MusicBee's `LOVE RATING` tag and its value `L` (with Pulsar's own tag, `tag_name = 'Favorite' AND value = '1'`). SQL doesn't follow Settings › Library › Tags, so if you change the favorites tag, change the query:

```sql
SELECT track_id FROM tag_values WHERE tag_name = 'LOVE RATING' AND value = 'L'
```

Tracks by one artist, oldest year first (no duplicates):

```sql
SELECT DISTINCT t.track_id
FROM track_info t
JOIN tag_values a ON a.track_id = t.track_id AND a.tag_name = 'Artist' AND a.value = 'Hollywood Ending'
LEFT JOIN tag_values y ON y.track_id = t.track_id AND y.tag_name = 'Year'
ORDER BY CAST(y.value AS INTEGER), t.track_id
```

The 100 most recently added FLAC files:

```sql
SELECT track_id FROM track_info
WHERE format = 'flac'
ORDER BY date_added DESC
LIMIT 100
```

Tracks without ReplayGain tags:

```sql
SELECT track_id FROM track_info
WHERE track_id NOT IN (SELECT track_id FROM tag_values WHERE tag_name = 'ReplayGain Track Gain')
```

One random track per album (needs window functions):

```sql
SELECT track_id FROM (
  SELECT t.track_id,
         row_number() OVER (PARTITION BY al.value ORDER BY random()) AS n
  FROM track_info t
  JOIN tag_values al ON al.track_id = t.track_id AND al.tag_name = 'Album'
)
WHERE n = 1
```

A track twice in a row (duplicates are kept in SQL mode):

```sql
SELECT track_id FROM track_info WHERE file_name = 'Intro.mp3'
UNION ALL
SELECT track_id FROM track_info WHERE file_name = 'Intro.mp3'
```

## What the rules editor generates

Simple-mode rules become a query of this shape, which is also what **Advanced: edit as SQL** starts from:

```sql
SELECT DISTINCT t.track_id
FROM track_info t
WHERE <rule 1>
  AND <rule 2>          -- OR for "any"
ORDER BY <sort>
LIMIT <n>
```

A tag rule becomes `t.track_id IN (SELECT tv.track_id FROM tag_values tv WHERE tv.tag_name = '<tag>' AND <condition on value>)` (or `NOT IN` for *is not* and *is empty*); a file-field rule becomes a condition on the matching `track_info` column. A Favorite rule or sort becomes a condition on the favorites tag chosen when the query runs; **Advanced: edit as SQL** writes the tag chosen at that moment into the query, and it stays there.
