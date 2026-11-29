# Tag Editor

An official module (ships with Pulsar, off until you turn it on in **Settings → General → Modules**). It edits your tracks' tags, standard fields (Title, Artist, Year, Track Number, …) and custom fields alike, in three ways, with a fourth view for looking closer:

- **Track**: the fields of the tracks you select, laid out in groups. It is a **Tags** tab beside the Queue in the right sidebar (Library and Playlists), and the **Track** view of the Tag Editor in the nav bar.
- **Batch**: a grid of many tracks with one column per field, for edits across an album or a playlist.
- **Convert**: move or copy values from one tag key to another across the library, for example `TIT1` to `GRP1`.
- **Detail**: a read-only list of every tag in the selected track's file, for finding what the other views don't show clearly.

Every change is written through Pulsar's safe-write protocol ([How Pulsar writes to your files](../library/favorites.md#how-pulsar-writes-to-your-files)): a copy of the file is edited, read back and checked (the new values are there, every other tag, the pictures and the audio are unchanged), then swapped in. A file that can't be written safely is left alone and listed with the reason. Each saved file is noted in the session log as `Module "Tag Editor" set Album, Genre`.

## Track editor

Select one or more tracks in the Library or a playlist; the **Tags** tab shows their fields.

- With several tracks, a field whose values differ shows **‹keep›**: it stays as it is in every track unless you type a value, which then goes to all of them. The **×** next to it clears that field in every selected track.
- A field holding several values (Artist, Genre, Composer, …, marked with **;**) takes them separated by `;`: `Pop; Dance`.
- Changed fields are highlighted. **Save** writes them; **Revert** drops them. Only tracks whose values actually change are written.
- While you have unsaved changes the editor keeps the tracks you were editing, even if the selection changes; save or revert to follow it.
- **Custom fields** lists the custom fields the selected tracks have (e.g. `LOVE RATING` for MusicBee's Love); type a name in **Add a custom field…** and press Enter to add one.
- A field that can't be stored in one of the selected files' formats is greyed out (its tooltip says which format).
- The cover is shown for reference; click it for the track menu, where **Open in Artwork Manager** edits the pictures (when the [Artwork Manager](artwork-manager.md) is turned on).

### Layout

The groups and fields are set on the module's Settings page (**Settings → Tag Editor**): rename, add, remove and reorder groups; add, remove and reorder fields; make a field **Half** or **Full** width and **Multi-line** (a text box for long text such as Comment). **Reset to default** restores the built-in layout. Turn off **Tags tab beside the queue** if you only want the full view.

## Batch

Right-click tracks (Library or playlist) and choose **Edit tags…**, an album header and choose **Edit album tags…**, or a playlist in the sidebar and choose **Edit tags…**. The Tag Editor opens in **Batch** view with those tracks (switch views with the **View** menu at the top).

- **Edit a cell**: double-click it, press Enter or F2, or just start typing. Enter saves the cell and moves down, Shift+Enter moves up, Escape cancels. Delete clears the selected cells.
- **Select** a cell with a click; Shift+click (or Shift+↑/↓) extends the selection down the column.
- **Fill down** (Ctrl+D) copies the first selected cell into the selected cells below it.
- **Find and replace** works in one column: pick it, type what to find and the replacement; **Match case** and **Regular expression** (JavaScript syntax, `$1` for groups) are optional. With several cells of that column selected, only those change.
- **Columns…** picks the columns (remembered), listed A to Z.
- **Drag the right edge of a column header** to resize it (remembered). The grid scrolls sideways when the columns are wider than the panel.
- Changed cells are highlighted and counted ("8 unsaved changes"). **Save** writes them all, one file at a time, in the background with progress and **Cancel** (files written before you cancel keep their new tags). **Revert** drops the changes. Rows that failed keep their changes so you can fix the problem and save again.
- Hatched cells can't be stored in that file's format.
- Right-click a row for Pulsar's track menu.

## Convert

The **Convert** view (from the **View** menu at the top) changes the key a value is stored under and keeps the value. It works on native keys, as stored in the file, because one field can be held under several keys.

1. **From key**: a key found in your library, with how many tracks have it.
2. **To key**: any key, for example `GRP1` or a custom field's name. A field's name or id also works (`Grouping`). Enter `favorite` to star tracks instead (below).
3. **Action**: **Move** removes the source key, **Copy** keeps it.
4. **If the target has a value**: **Skip the track**, **Overwrite it** or **Add to it**.
5. **Tracks**: all tracks with the key, or only those opened in Batch.
6. **Change values** (optional): one `from = to` per line, such as `L = 1`. Other values stay as they are.

**Preview** lists every track with the source value and the target before and after. **Write** then runs as a job with progress and **Cancel**, and **Undo last save** reverses it. Changing a setting after the preview asks for a new preview.

- **Favorites.** With `favorite` as the target, tracks are starred through Pulsar's favorites, using whatever tag is chosen as the [Favorites tag](../library/favorites.md), rather than a fixed key. A value that maps to `0` or to nothing doesn't star. For MusicBee's love rating: from `LOVE RATING`, to `favorite`, with `L = 1`. Undo un-stars the tracks this run starred.
- **Grouping** is held in `TIT1` or `GRP1` in ID3 tags, and Pulsar shows `TIT1` when a file has both. Converting between them leaves the file with the key you chose, and editing Grouping in the Track or Batch view afterwards keeps that key. A file with neither gets `TIT1`. These two keys are ID3 frames, so a FLAC or M4A file is reported as not written.

## Detail

The **Detail** view (from the **View** menu at the top) reads the selected track's file when you open it, and lists what is in it. With several tracks selected, a **Track** menu picks which one. It changes nothing: fix what you find in Track, Batch or Convert, or outside Pulsar. **Refresh** reads the file again.

| Column | Meaning |
|---|---|
| Frame | As stored in the file: `TIT2`, `USLT`, `TXXX:USLT`. `TXXX:` is a custom frame with an empty description. |
| Field | Pulsar's name for that key, if it has one. It follows your names in Settings → Library → Tags. |
| Custom | **Yes** for a custom tag: a `TXXX` frame, an MP4 `----` field, or a Vorbis or APE key outside Pulsar's standard table. |
| Value | The value. Several values are separated by ` ; `. **Show all** expands a long value, and **Copy** copies it. |
| Tracks | How many tracks in the library have that key. |

There is one row per frame, in file order, so a duplicate shows as a second row. Frames that aren't text (`APIC`, `SYLT`, `CHAP`, `CTOC` and similar) show their size only, and a compressed or encrypted frame says so. An **ID3v1 tag** at the end of the file is listed separately, since other players may read it.

Its limits:

- **Full detail is ID3 only** (MP3, AAC, WAV, AIFF). Other formats show what the scanner reads, under their native keys.
- **Tags Pulsar's frame parser refuses** (ID3v2.2, tag-level unsynchronisation, extended headers) also show what the scanner reads, with a notice saying why. Custom says **Yes** there if any value of that key is a custom tag, since those rows combine a key's values.
- **Tracks counts scan data**, not the files. `TXXX:USLT` counts under `USLT`, and a frame the scan doesn't store, such as `TYER` (stored as `TDRC`), has no count.

## Undo

Every save is recorded with the values from before it. **Undo last save** (Track, Batch and Convert) writes those values back, newest save first; the last 20 saves are kept. A track that moved since is found again by its path. Undo writes the old values even if the file was changed again since, so use it soon after the save you want to undo.

## What can be written

| Format | Notes |
|---|---|
| MP3, AAC, WAV, AIFF (ID3v2) | The tested target. Frames follow the tag's version: in ID3v2.3 the year is `TYER` (four digits only; a full date needs ID3v2.4's `TDRC`), and fields that only exist in v2.4 (Disc Subtitle, Mood) are refused there. Several values are separated by NUL, as in v2.4. Track and disc numbers keep their total in one frame (`3/12`); text numbers like `A1` are kept. Editing Comment replaces every comment frame. |
| FLAC, Ogg, Opus (Vorbis comments) | Several values are written as repeated fields; totals as `TRACKTOTAL` / `DISCTOTAL`. Less tested by hand (covered by Pulsar's automatic tests). |
| M4A (MP4) | One value per field (write `A; B` as one value); track and disc numbers must be numbers; BPM, Compilation and Publisher can't be written. Less tested by hand. |
| APE tags | Less tested by hand. |

The standard fields that can be written are listed by the module API's `library.getEditableFields()`: titles and people (Title, Subtitle, Artist, Artists, Album, Album Artist, Disc Subtitle, Grouping, Composer, Conductor, Lyricist, Remixer), numbering and dates (Track/Disc Number and Total, Year, Original Release Date), classification (Genre, Mood, Initial Key, BPM, Compilation, Language, Media Type), sort orders, release information (Publisher, Label, Catalog Number, Barcode, ISRC, Copyright, Encoded By), Comment, ReplayGain and Opus R128 gain values and MusicBrainz ids. Lyrics are edited with [Lyrics](lyrics.md). Not part of this module: artwork (see the [Artwork Manager](artwork-manager.md)), tags from file names and online lookups. Moving files from their tags is in the [Library Manager](library-manager.md).

## Data

The undo journal is `journal.json` in the module's data folder (`module-data/tag-editor/`); the layout, Batch columns and their widths are in its `settings.json`.
