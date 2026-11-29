# Sync

An official module (ships with Pulsar, off until you turn it on in **Settings → General → Modules**). It keeps copies of your library, or parts of it, in other folders: a phone's memory card, a USB stick, a car's drive, or a folder that another tool copies to your phone. Copies can be converted to another format, re-tagged and organized differently from your library.

It is **one-way**: your library is the source. Pulsar never reads anything back from a destination, and the copies' tags and formats are changed only on the copies.

## Profiles

Each **sync profile** is listed in the left sidebar of the Sync view; **New profile** adds one. A profile has a destination folder and three steps, edited in the main panel:

1. **Select**: which tracks.
2. **Transform**: what changes on the copies.
3. **Place**: where each copy goes.

A fourth step, **Reconcile**, happens when you sync: only new and changed tracks are copied, and copies of tracks that are no longer selected are deleted.

Profiles are saved as you edit them (in the module's data folder, `profiles.json`).

### Destination

**Choose folder…** opens a folder dialog; the folder you pick is the only place this module can write. It can't be inside one of your watched folders (the copies would be added to your library) or contain one, and it can't be Pulsar's own data or playlist folder. Several profiles can share a folder; each one only manages the files it wrote. A removable drive that isn't connected shows as *not available* and can't be synced until it is.

Phones that appear without a drive letter (MTP) can't be written to directly: sync to a folder that a phone tool copies, or use the phone's memory card in a card reader.

### 1 · Select

- **The whole library**, or
- the tracks of one or more **playlists** (manual or auto-playlists), and/or the tracks of a read-only **SQL query** returning a `track_id` column (the same SQL as [auto-playlists](../playlists/sql-reference.md), e.g. `SELECT track_id FROM tag_values WHERE tag_name = 'Genre' AND value = 'Jazz'`). `tag_name` is the name shown in Settings › Library › Tags, and `=` is case-sensitive, so the value must be spelled as in your tags.
- **Except** the tracks of other playlists or of another SQL query, for exceptions (for example "every Jazz track, except one album").

Auto-playlists are the simple way to build rules without SQL: make an auto-playlist in the Playlists view and select it here.

### 2 · Transform

An ordered list of steps, each applied to every selected track's copy, or only to tracks matching its **Only when** conditions: **all** or **any** of them, each a field, an operator and a value. Conditions see the values as changed by the steps before, not the original ones.

The operators are the same as [auto-playlist rules](../playlists/README.md) and return the same results: *is*, *is not*, *contains*, *does not contain*, *starts with*, *ends with*, *matches* (a pattern: `%` any text, `_` one character), *is any of* (values separated by `;`), *is empty*, *is not empty*, *is greater than* and *is less than* (as numbers when the value is a number, otherwise alphabetically). Letter case is ignored for A–Z. A field with several values matches when any of them does; *is not*, *does not contain* and *is empty* match only when none does.

| Step | What it does to the copy |
|---|---|
| Set a field | Sets a field to a value. `{album}` (any field id) inserts a field's value; `;` separates several values. |
| Clear a field | Removes a field. |
| Copy a field | Copies one field's values into another. |
| Renumber tracks | Numbers the tracks 1…n within each album, as the album is after the steps above (album artist + album), in their original disc and track order; sets the track total and clears the disc number. |
| Convert format | Copy as-is (default), MP3 V0 / V2 / 320 kbit/s, AAC 256 / 128 kbit/s (M4A), Opus 160 / 96 kbit/s, or **Custom…** (below). Needs ffmpeg (see Settings). |
| Lyrics | Keep (default) or remove. |
| Artwork | Keep (default), remove, or resize embedded pictures above a size (JPEG at a quality). |

Fields are named by their id: `album`, `album_artist`, `artist`, `title`, `year`, `genre`, `track_number`, `disc_number`, … (the field box suggests them), or a custom field's name (`LOVE RATING`, `TSER`).

**Example** (albums that share a Grouping become one album on the copy): *Set a field* `album` = `Space Saga`, only when `grouping` is `Space Saga`; *Set a field* `album_artist` = `Various Artists`, only when `album` is `Space Saga`; *Renumber tracks*, only when `album` is `Space Saga`. To merge three albums, one step is enough: *Set a field* `album` = `Space Saga`, only when `album` is any of `Part 1; Part 2; Part 3`. Later steps then see the new album.

**Custom formats.** *Custom…* in a Convert format step offers the encoders your ffmpeg has, from MP3, AAC, Opus, Ogg Vorbis, FLAC and ALAC. Choose constant or variable bitrate with a value (FLAC and ALAC are lossless), and optionally a sample rate and mono or stereo. Pulsar checks each value and builds the ffmpeg command itself; it is shown below the fields, read-only, and there is no free-text input. The extension comes from the encoder. Changing a format writes the affected tracks again on the next sync.

**Saved custom formats.** Formats you use again and again can be kept under **Saved custom formats** on the module's Settings page (**Settings → Sync**): a short name (up to 32 characters, unique) and the same fields as *Custom…*, with the generated command shown read-only, plus **Edit** and **Delete**. They are listed in the Convert format menu, below a divider. Editing a saved format changes every step that uses it, and those tracks are written again on the next sync; renaming one doesn't. Deleting one leaves the steps that used it on *Custom…* with the same settings, so nothing is written again. *Custom…* still works in place, and a format saved here is separate from the Library Manager's list.

When converting, ffmpeg carries the text tags over; Pulsar then writes the lyrics (synchronized lyrics included; one text in formats other than MP3) and the pictures from the source itself. Every tag change on a copy uses the same edit-and-check as Pulsar's library writes ([How Pulsar writes to your files](../library/favorites.md#how-pulsar-writes-to-your-files)): the edited copy is read back, and its audio must be unchanged.

### 3 · Place

**Path** is a template: folders separated by `/`, the extension is added from the format. Tokens: `{albumartist}` (the album artist, else the artist), `{artist}`, `{album}`, `{title}`, `{track}` (two digits), `{disc}`, `{year}`, `{genre}`, `{filename}` (the source file's name without extension), or any field id. A field can also be named as in Settings → Library → Tags. `{field|default}` uses the default when the field is empty: `{Grouping|_Ungrouped}`. A part in `[ ]` is left out when a token in it is empty: `[{disc}-]{track}` gives `1-03` or `03`. The default is `{albumartist}/{album}/[{disc}-]{track} {title}`.

Names are made safe for Windows, FAT32 and exFAT: `< > : " / \ | ? *` become `_`, trailing dots and spaces are dropped, reserved names (`CON`, `NUL`, …) get a `_`, and long names are shortened. A path longer than 260 characters, or two tracks landing on the same path (letter case doesn't count), is listed under **Not written** in the preview instead of being written; change the template (for example add `{filename}`).

**Playlists** you tick are also written to the destination as `.m3u8` files (in the **Playlist folder**, default `Playlists`), listing their tracks that are synced, with paths relative to the playlist file. Manual playlists and auto-playlists both work. The list updates when you add, rename or delete playlists while Pulsar is open.

**Path prefix** is for a player that wants its own paths rather than relative ones, such as a phone's. Each entry is then the prefix plus the track's path from the destination folder, not from the playlist's folder: `/storage/emulated/0/Music/` + `Artist/Album/01 Title.mp3`. Entries are joined with `/`, unless the prefix only uses `\`; a trailing separator doesn't matter. Empty (the default) keeps relative entries. The preview shows the first entry as it will be written, so you can check it against the player before syncing. Changing the prefix rewrites the playlists on the next sync, not the tracks. A prefix can't contain line breaks.

**Cut folders** (with a prefix) leaves out that many folders from the front of each track's path before the prefix is put on. It's for a player that sees the destination's top folder under another name, or not at all. With the path template `Top/{album}/{artist} - {title}`, the prefix `/storage/emulated/0/Music/` and 1 folder cut, an entry is `/storage/emulated/0/Music/Album/Artist - Title.mp3`. The file name is never cut, even when the number is larger than the number of folders. Without a prefix nothing is cut, since relative entries have to lead to the file. Like the prefix, changing it rewrites only the playlists.

## Syncing

- **Preview** shows what a sync would do without writing anything: how many tracks are selected, **New**, **Updated** (with the reason: source changed, settings changed, missing or changed at the destination), **To remove**, **Not written** (with the reason), the estimated size, an example path, and the first playlist entry.
- **Sync now** previews first. The **first sync** of a profile into a folder, and a sync that would delete more files than **Preview removals above** (default 20), stop at the preview and wait for **Confirm and sync**, in a box at the top of the preview. Otherwise the sync runs right away.
- **Full re-sync** writes every selected track again, even those that didn't change, after a preview you confirm. Use it when copies need rebuilding. Files Pulsar didn't write stay protected: one in the way of a copy is listed under *Not written*.
- If **no tracks are selected**, Pulsar shows a warning and doesn't sync. If the profile wrote files earlier, removing them all takes an explicit **Delete N files**, whatever the removal threshold is.
- Preview and sync are refused **while a scan runs**, since a scan can change or briefly empty the selection.
- The sync runs in the background with **Cancel** and progress: a bar and "57 of 221" in the run panel and beside the profile in the sidebar. Several files are copied or converted at once (CPU cores − 1 by default). Files written before you cancel are kept and not written again next time.
- **Remove synced files…** deletes every file the profile wrote into its folder (after confirming).
- **Delete profile** removes the profile; the files it synced stay in the folder.

### What Pulsar writes and deletes

- Pulsar records every file a profile wrote in `.pulsar-sync/state.json` in the destination folder: the source file, its size and date, a fingerprint of the settings used, and the copy's size and date. The next sync writes a file again only when one of these changed.
- **A file Pulsar didn't write is never replaced or deleted.** If one is in the way of a copy, that copy is listed under *Not written* and the file is left alone. A copy you changed at the destination is written again if its track is still selected; if not, it is left in place (and no longer tracked).
- Only files of the profile are deleted, and folders left empty by that.
- A copy is made under a temporary name (`.<name>.pulsar-part1.<ext>`) in its folder and renamed when it is complete, so a destination never holds a half-written copy. If a sync is interrupted, such a file may remain; the next sync of that track removes it, or delete it yourself.
- Deleting the `.pulsar-sync` folder makes Pulsar forget what it wrote: the next sync then treats the existing copies as files it didn't write.

## Settings

| Setting | Default | |
|---|---|---|
| ffmpeg | (empty) | The full path of `ffmpeg.exe`, needed to convert formats. Pulsar doesn't include ffmpeg (for licence and size reasons); download a build from ffmpeg.org. Copying as-is works without it. Only a program named `ffmpeg` is run, with arguments Pulsar builds itself. Custom formats only offer the encoders this ffmpeg has. |
| Parallel conversions | 0 | Files copied or converted at once; 0 = one less than the number of CPU cores. |
| Preview removals above | 20 files | A sync that would delete more files than this shows the preview first. |
| Saved custom formats | (none) | Formats listed in the Convert format menu; see [Saved custom formats](#2--transform). |
