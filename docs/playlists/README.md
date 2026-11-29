# Playlists

Playlists is a built-in module: the **second icon** in the nav bar. It has the same layout as the Library:

| Area | Shows |
|---|---|
| Left sidebar | Your playlists and folders |
| Main panel | The open playlist's tracks, with the same columns as the Library's Tracks view |
| Right panel | The play queue |

There are two kinds of playlist:

- **Manual playlists** (list icon): tracks you add yourself, in the order you choose.
- **Auto-playlists** (list-with-spark icon): filled by a query over your library, built from simple rules or written in SQL. They update themselves.

## The sidebar

The sidebar mirrors the **playlist folder** on disk ([where it is](../reference/data-storage.md); you can choose another in [Settings → Playlists](../settings/README.md#playlists)). Sub-folders on disk are folders in the sidebar, and every change in the sidebar is the same change on disk:

| In the sidebar | On disk |
|---|---|
| New playlist / auto-playlist | A new `.m3u8` / `.toml` file, named after the title |
| New folder | A new sub-folder |
| Rename a playlist | The title inside the file changes and the file is renamed to match |
| Rename a folder | The folder is renamed |
| Drag a playlist or folder onto a folder (or onto empty space for the top level) | The file or folder is moved |
| Duplicate a playlist | A copy of the file next to the original, named after the new title |
| Delete | The file or folder (with everything in it) is moved to the **recycle bin / trash** |

Folders come first, then playlists, both A–Z. A folder's contents are indented below it, with a thin guide line running down from the folder's arrow (nested folders get their own line, one step further in). Click a folder to fold or unfold it; click a playlist to open it. A **•** after a playlist's name means it has unsaved changes (see [Changing the order](#changing-the-order-and-removing-tracks)).

**+** (sidebar header) creates a playlist, auto-playlist or folder at the top level. Right-click a folder to create one inside it. **↻** re-reads the playlist folder (for files you added or changed outside Pulsar) and refreshes all auto-playlists.

**Right-click menus:**

| On | Items |
|---|---|
| A manual playlist | Play, Play next, Add to queue · Edit…, Rename…, Duplicate…, Delete… |
| An auto-playlist | Play, Play next, Add to queue · Edit rules…, Refresh, Rename…, Duplicate…, Delete… · **Convert to manual playlist…** (red) |
| A folder | New playlist…, New auto-playlist…, New folder… · Rename…, Delete folder… |
| Empty space | New playlist…, New auto-playlist…, New folder… · Reload from disk |

**Duplicate…** asks for the copy's title (suggested: "*name* (copy)") and creates the copy in the same folder, then opens it. A manual playlist's copy has the same description, "Allow duplicates" setting and tracks (in the same order, missing files included); an auto-playlist's copy has the same description, rules (or SQL), sort order and limit, and stays an auto-playlist. Unsaved changes to the original aren't copied. To get a manual version of an auto-playlist while keeping the original, duplicate it and [convert](#convert-to-manual-playlist) the copy.

File names follow titles. Characters that file names can't contain (`< > : " / \ | ? *`) become `_` in the file name only; the title keeps them. When a name is taken, ` (2)`, ` (3)`, ... is added.

## Manual playlists

**Create** one with **+ → New playlist…**, or straight from the Library (below). A playlist has a **title**, a **description** (shown under the title in the main panel) and an **Allow duplicates** setting. Change them with **Edit…** (main panel or right-click).

**Allow duplicates** (on by default): adding a track that is already in the playlist adds it again. When it's off, tracks already in the playlist are skipped when adding (the status strip says so); duplicates already in the file stay.

### Adding tracks

- In the Library (or another playlist), right-click tracks → **Add to playlist ▸** and pick a playlist. Folders appear as sub-menus. **New playlist…** at the top creates a playlist that starts with those tracks.
- Drag tracks from the Library onto a manual playlist in the sidebar.
- Drag tracks from the Library into the open playlist's list to insert them where you drop them (this is an unsaved change, like reordering).

"Add to playlist ▸" sits below a divider, apart from the playback items (Play, Play next, Add to queue). That part of the menu is where modules offer to send tracks elsewhere; future modules add their own items there.

### Changing the order and removing tracks

In the open manual playlist:

- **Drag** selected rows to a new position (a line shows where they go).
- **Click a column header** to sort the playlist by that column (click again to reverse).
- **Remove** rows: right-click → **Remove from playlist**, or press **Delete**.

These changes are **not written to the file right away**. A bar above the list says there are unsaved changes, with **Save** (or **Ctrl+S**) to write the new order once and **Revert** to drop the changes. Unsaved changes are kept while you look at other playlists or modules (the sidebar marks the playlist with **•**), but not when Pulsar closes. Adding tracks through "Add to playlist" or by dropping on the sidebar is saved immediately, and also appears in unsaved changes you may have.

### Missing files

Each entry is a file path. When a playlist is opened, the paths are matched against your library. Entries whose file isn't in the library (moved, deleted, on an unplugged drive, not in a watched folder) are **shown greyed out** with their file name, and are **never dropped**: they stay in the file when you save, and come back to life when the file is in the library again (after a rescan). The header counts them ("· 2 not in library"). They are skipped when playing. When a scan recognizes a [moved or renamed file](../library/scanning.md#moved-and-renamed-files), playlists that list it are rewritten to the new path, so it stays in the playlist.

## Auto-playlists

**Create** one with **+ → New auto-playlist…**; change it with **Edit rules…**. The editor shows, at the bottom, how many tracks match right now, or why the definition doesn't work. A definition whose query fails can't be saved.

### Rules (simple mode)

Pick **all** (every rule must match) or **any** (at least one), then add rules of the form *field — operator — value*:

| Field | Operators | Value |
|---|---|---|
| Any tag (Artist, Genre, a custom tag, ...) | is, is not, contains, does not contain, starts with, ends with, matches, is any of, is empty, is not empty, is greater than, is less than | Text; numbers (e.g. Year, BPM) compare as numbers with greater/less than |
| Time | is, is not, is any of, is empty, is not empty, is greater than, is less than | `m:ss`, `h:mm:ss` or seconds |
| Bitrate | is, is not, is any of, is empty, is not empty, is greater than, is less than | kbps |
| Date Added | is, is not, is before, is after | A date (`YYYY-MM-DD`) |
| Format, File Name, Path | all text operators | Text |
| Favorite | is set, is not set | None |

- Text comparisons ignore letter case (for English letters).
- **Multi-value tags**: a rule matches when **any** of the track's values matches; *is not*, *does not contain* and *is empty* match only when **none** of them does. A track with Artist "A; B" matches *Artist is A* and doesn't match *Artist is not A*.
- **Letter case** is ignored for A–Z. For a case-sensitive rule, use SQL mode.
- **Matches** uses a SQL `LIKE` pattern: `%` is any text and `_` is one character, so `%live%` is the same as *contains live*, and `197_` finds 1970 to 1979.
- **Is any of** takes values separated by semicolons (`Rock; Pop`), the same as several *is* rules joined with *any*. Semicolons are used because commas are common inside tag values.
- **Is empty** matches a tag that doesn't exist or has only an empty value; **is not empty** is its opposite.
- [Sync](../modules/sync.md)'s conditions have the same operators and return the same results.
- **Favorite** (under File) follows the [favorites tag](../library/favorites.md) you chose, whichever it is: *is set* finds the tracks with a star. It uses the same match as the stars: the tag's name in any format, and exactly the favorite value. With favorites off, the rule matches nothing, and the editor says so. **Favorite** is also a sort field; *Descending* lists favorites first. Changing the favorites tag resolves auto-playlists again right away. SQL mode doesn't follow the setting, so query the tag itself ([example](sql-reference.md#examples)).
- No rules = the whole library.

**Sort by** orders the result by any field (empty values last), or **Random** for a shuffle that changes on every refresh. **Limit to** keeps only the first N tracks (0 = no limit), e.g. *Date Added, descending, limit 50* for the 50 newest tracks.

Each track appears at most once (the generated SQL uses `SELECT DISTINCT`).

A rule or sort field naming a tag that no track has is shown in red with "(unknown tag)": it matches nothing. That can happen after **Force rescan**, when the files with that tag were removed, or when a renamed tag's playlist file couldn't be updated (see below).

### When a tag is renamed

Rules and sort fields refer to tags by the name shown in [Settings → Library → Tags](../library/tags.md#changing-names). When you rename a tag there and no other key keeps the old name, every auto-playlist in **rules mode** that uses the old name is updated: its rules and sort field switch to the new name, the file is rewritten (with its SQL regenerated) and the playlist refreshes. Playlists that don't use the tag aren't touched.

Auto-playlists in **SQL mode** are never rewritten: update the `tag_name` values in your query yourself. If a rules-mode file can't be rewritten (for example, it is read-only), the Tags page says which one, and it keeps the old name until you edit it.

### Advanced: SQL mode

Check **Advanced: edit as SQL** to see and edit the query the rules generate. Any read-only SQLite `SELECT` that returns one column named `track_id` works; the [SQL reference](sql-reference.md) lists the views you can query and the safety limits. In SQL mode, rows are used exactly as returned: **duplicates and ORDER BY are kept**.

You can switch back to rules as long as the SQL is unchanged. Once you edit it, the rules editor isn't available any more for that auto-playlist (the SQL can't be turned back into rules).

### When auto-playlists update

An auto-playlist's tracks are the result of its query at the last refresh. Queries run:

- when Pulsar starts, and after every library scan (both can be turned off in [Settings → Playlists](../settings/README.md#playlists));
- when you save the definition;
- after you star or un-star tracks ([favorites](../library/favorites.md)), so a rule on the favorites tag updates at once;
- on request: **Refresh** (main panel or right-click), **Refresh all now** in Settings, or **↻** in the sidebar.

The header shows when the result was computed. Clicking a column header sorts the displayed result only (it is not saved); the order from the query comes back when you open the auto-playlist again.

### Convert to manual playlist

Right-click an auto-playlist → **Convert to manual playlist…** (red). After a confirmation, the query runs once more and the result is written as a manual playlist with the same title and description. The auto-playlist file is replaced (moved to the recycle bin / trash), so its rules are gone. Use it to freeze a snapshot you then edit by hand. To keep the auto-playlist as well, **Duplicate…** it first and convert the copy.

An auto-playlist can't use another playlist as a source.

## Playing

Playlists fill the queue like the Library does:

- **Double-click** a row (or select it and press **Enter**): the queue is replaced with the playlist, in the order shown, starting at that row.
- **Play** (main panel header): play the whole playlist from the top.
- Right-click rows → **Play**, **Play next**, **Add to queue**; or drag rows onto the queue.
- Right-click a playlist in the sidebar → **Play**, **Play next**, **Add to queue** for the whole playlist.

Missing files are skipped.

## Playlist files

Playlists are plain text files you can back up, sync, or edit with other tools (edit them while Pulsar isn't changing the same playlist, then use **↻** to reload).

**Manual playlists** are UTF-8 extended M3U files (`.m3u8`) that most players can read:

```
#EXTM3U
#PLAYLIST:Road trip
#PULSAR-DESCRIPTION:Songs for the drive.\nSecond line.
#PULSAR-ALLOW-DUPLICATES:false
#EXTINF:215,Artist - Title
C:\Music\Artist\Album\01 Title.mp3
```

- `#PLAYLIST:` is the title (without it, the file name is used). `#PULSAR-DESCRIPTION:` is the description (`\n` = line break). `#PULSAR-ALLOW-DUPLICATES:false` appears only when duplicates are off.
- Entries are absolute paths. `#EXTINF` lines (length in seconds, "Artist - Title") are written for other players; Pulsar doesn't need them.
- Playlists from other players work too: relative paths are resolved against the playlist's folder and `file://` URLs are decoded. When Pulsar saves such a playlist, entries are written back as absolute paths and unknown `#` lines are dropped.

**Auto-playlists** are TOML files (`.toml`):

```toml
title = "Recent rock"
description = ""
mode = "simple"        # simple | sql
match = "all"          # all | any
limit = 50             # 0 = no limit
sql = """
SELECT DISTINCT t.track_id
FROM track_info t
WHERE t.track_id IN (SELECT tv.track_id FROM tag_values tv WHERE tv.tag_name = 'Genre' AND value LIKE '%rock%' ESCAPE '\\')
ORDER BY t.date_added IS NULL, t.date_added DESC, t.track_id
LIMIT 50"""

[sort]
field = "<Date Added>" # "" = none, "<Random>" = shuffle, or any field
dir = "desc"

[[rules]]
field = "Genre"
op = "contains"        # is | is_not | contains | starts_with | less_than | greater_than | is_empty
value = "rock"
```

In simple mode the rules are what counts; `sql` is regenerated from them on every save and kept in the file for reference. In SQL mode (`mode = "sql"`), `sql` is the query and the rules are ignored. A hand-written file needs only `title`, `mode = "sql"` and `sql`.
