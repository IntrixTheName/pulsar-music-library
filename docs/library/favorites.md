# Favorites

Star the tracks you love. A star is stored **in the music file itself**, as a tag, so it survives a Force rescan or a new library database, and other players that read the same tag (for example MusicBee's "Love") see it too.

Favorites is the only feature of Pulsar itself that writes to your files; the official modules you turn on (the [Tag Editor](../modules/tag-editor.md), [Lyrics](../modules/lyrics.md), the [Artwork Manager](../modules/artwork-manager.md), and [Library Health](../modules/library-health.md)'s Quick Resolve) write too. Favorites is **off until you turn it on**, and every write follows the safety rules described under [How Pulsar writes to your files](#how-pulsar-writes-to-your-files).

## Turning favorites on

Open [Settings → Library → Tags](../settings/README.md#library--tags) and pick a **Favorites tag**:

| Choice | What a star writes |
|---|---|
| **Off** (default) | Nothing. No stars are shown and Pulsar never writes to files. |
| **Pulsar tag (FAVORITE = 1)** | A custom field `FAVORITE` with the value `1` |
| **A tag from my library…** | A custom field you already use, with the value you choose |

For **A tag from my library…**, choose the tag (the list shows the custom fields found in your files, such as "Love (LOVE RATING)"), check the **Value** that means "favorite" (it is filled in with the tag's most common value, e.g. `L`), and click **Apply**. Tracks that already have that value show up as starred right away.

Only **custom** fields can be used for favorites: never standard fields such as Title, Artist or Rating, and never an ID3 frame ID such as `TPE1` (four-letter custom names such as `TSER` are fine). Switching to another tag doesn't move existing stars: it only changes which tag is read and written.

The Pulsar tag is written the way each format stores custom fields:

| Format | Stored as |
|---|---|
| MP3, AAC, WAV, AIFF (ID3v2) | `TXXX` frame with the description `FAVORITE` |
| FLAC, Ogg Vorbis, Opus (Vorbis comments) | `FAVORITE=1` |
| M4A (MP4) | Freeform atom `----:com.apple.iTunes:FAVORITE` |
| APE tags | Item `FAVORITE` |

In the tag table it appears as **Favorite** (offered for sorting, not for grouping), so you can also use it as an auto-playlist rule, e.g. *Favorite is 1*. For a rule that follows any favorites tag, including a custom one, use **Favorite** under *File*: *Favorite is set* (see [Rules](../playlists/README.md#rules-simple-mode)).

## Starring tracks

- **Albums view:** the star at the start of each entry. Favorites show a filled star in your accent color; for other tracks an outline star appears when you point at the entry. Clicking the star stars or un-stars the track without changing the selection or starting playback. Turn the stars off with **Show favorites** in [Settings → Library → Library Views](../settings/README.md#albums).
- **Tracks view and playlists:** add the **Favorite** column (right-click a column header). It shows the same clickable star, and sorting by it lists favorites first.
- **Right-click menu:** **Add to favorites** / **Remove from favorites** act on every selected track (both appear when the selection is mixed).

What a star does to the tag:

- **Starring** sets the tag to the favorite value, replacing any other value it had (with MusicBee's Love tag, a `B` for "banned" becomes `L`).
- **Un-starring** removes the favorite value; when it was the only value, the tag is **removed from the file**, not left empty.
- A track counts as a favorite when the tag holds exactly the favorite value (upper/lower case matters).

Stars can't be changed while the library is being scanned (the star is disabled and says so); try again when the scan finishes. If a file can't be written, the status bar says why (for example "the file is in use by another program") and the file is left unchanged. Failures are also listed in the session log under Settings → Library → Last scan.

After a star changes, auto-playlists are refreshed, so a rule on the favorites tag updates at once.

## How Pulsar writes to your files

Your files are the source of truth, so a write either completes fully or doesn't happen at all:

1. **Check first.** The file must be exactly as Pulsar last scanned it (same size and modification time). If another program changed it in the meantime, Pulsar refuses, rescans, and asks you to try again. Read-only files are refused, and so are files next to a leftover backup (see below).
2. **Edit a copy.** Pulsar copies the file to `<name>.pulsar-tmp` in the same folder and changes only the copy.
   - **ID3v2 (MP3, AAC, WAV, AIFF):** every other frame is kept byte for byte and in order; only the favorites frame is added, replaced or removed. When it fits into the tag's existing padding, the file size doesn't even change. The ID3 version (2.3 or 2.4) is never changed. Tags Pulsar can't edit exactly (ID3v2.2, unsynchronisation, extended headers, footers) are refused.
   - **FLAC, Ogg, Opus, M4A:** the tag block is saved again with the field changed. Values, pictures and audio are kept, but the block's layout may change (for example its padding).
3. **Read the copy back and compare.** The field must have exactly the new value; every other tag value, every embedded picture and the audio properties must be unchanged; and the audio data must be byte-identical. Any difference cancels the write. (When the write changes pictures, as the [Artwork Manager](../modules/artwork-manager.md) does, the copy must hold exactly the new pictures instead, and every tag value must be unchanged.)
4. **Swap in one step.** The copy replaces the original in a single operation, and the original is kept as `<name>.pulsar-bak` for a moment. On Windows the original's creation date, attributes and permissions carry over.
5. **Update the library**, then delete the backup. If the library can't be updated, the backup is put back, so file and library never disagree.

The file's modification time becomes the time of the write, so backup and sync tools notice the change. Pulsar's own "Date Added" is not affected.

**Files in use.** A track Pulsar is playing can be starred; playback continues undisturbed. A file another program has open (another player, a tag editor) usually can't be replaced: the write fails cleanly and the original is untouched.

**Folder images.** The [Artwork Manager](../modules/artwork-manager.md) can also save an image such as `cover.jpg` next to your tracks. It is written to a temporary file in the folder and renamed into place; an existing image is only replaced after you confirm, and the old one goes to the recycle bin.

**Leftover files.** If Pulsar is closed in the middle of a write (power loss, crash), you may find:

- `<name>.pulsar-tmp`: an unfinished copy that never replaced anything. The next scan deletes it.
- `<name>.pulsar-bak`: the original file, kept during the instant between the swap and the library update. Pulsar never deletes it; the scan report lists it. Compare it with the file next to it, keep the one you want under the original name, and delete the other.

## For developers

The same safe write is what [add-on modules](../modules/README.md) use: `pulsar.library.setTag(trackId, key, values)`, `removeTag(trackId, key, index?)` and `setFavorite(trackIds, favorite)` in the [module API](../modules/api-reference.md#writing-tags). Like favorites, these write custom fields only; `writeTags` (standard fields, used by the [Tag Editor](../modules/tag-editor.md)), `setLyrics` ([Lyrics](../modules/lyrics.md)) and `writePictures` (the [Artwork Manager](../modules/artwork-manager.md)) use the same protocol. Each write by a module is added to the session log with the module's name. Internally, all of them go through `apply_edits` in `src-tauri/src/library/tag_writer.rs`.
