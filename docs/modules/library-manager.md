# Library Manager

An official module (ships with Pulsar, off until you turn it on in **Settings → General → Modules**). It works with the music files themselves, in two views:

- **Organize** moves library files to the folders a path template says.
- **Inbox** brings new files from a folder outside the library into it.

Choose between them with the **View** menu at the top. Neither runs on its own: you preview, you press the button, and Pulsar itself asks you to confirm. This confirmation comes from Pulsar's core rather than the module, and the rules below are enforced there too, whatever a module asks for.

## Path template

Both views share one template, also on the module's Settings page. Paths are relative to a watched folder, `/` separates folders, and the extension is added for you.

| In the template | Means |
|---|---|
| `{album}`, `{Album Artist}` | A field, by its id or its name in Settings → Library → Tags, in any letter case. `{albumartist}` falls back to the artist, `{title}` to the file name. `{track}` has two digits. `{filename}` is the file's name without its extension. |
| `{Grouping\|_Ungrouped}` | A default: `_Ungrouped` when the field is empty. |
| `[{disc}-]` | A part that disappears when a field in it is empty. |

The default is `{albumartist}/{album}/[{disc}-]{track} {title}`. To file albums in a folder per Grouping: `{Grouping|_Ungrouped}/{album}/{track} {title}`.

A field with no value and no default, outside `[ ]`, means the file can't be placed. It is listed with the reason and left where it is, rather than losing a folder level from its path. Names are made safe for Windows the same way as in [Sync](sync.md), and a value holding `/` never makes a folder.

## Organize

1. Set the **Path template**.
2. Choose the **Tracks**: the whole library, one watched folder (when you have several), the selected tracks, or the last import.
3. **Preview** lists each file's old and new path, what can't move and why, and the folder images that will follow.
4. **Move**, then confirm in Pulsar's dialog. It runs as a job with progress and **Cancel**. Files moved before you cancel stay moved.

**Undo last move** moves the files of the last run back through the same call, with the same rules and confirmation.

### The rules

- A file stays inside its own watched folder.
- The extension is kept and nothing is overwritten. Two tracks landing on one path are both reported, ignoring letter case.
- A file that changed since the last scan isn't moved, and neither is the playing track.
- Files are only renamed, never copied and deleted, so a rename that fails (the file is in use, or the target is on another drive) leaves the file where it is and is reported.
- A preview is refused while a scan is running, and so is starting a move. Once a move has started it waits for any scan, including the one its own moves wake up.

### What follows a file

The track keeps its id, tags, date added and place in the queue, and manual playlists follow the new path. See [Moved and renamed files](../library/scanning.md#moved-and-renamed-files), which is also the safety net: if Pulsar is interrupted between a rename and its database update, the next scan pairs the file up again.

A **folder image** (a name from Settings → Library → Artwork) moves only when every music file leaves its folder and they all land in one other folder, and it never replaces a file. Only folders left empty are removed, so a folder holding anything else stays.

## Inbox

The Inbox is any folder you choose with **Choose folder…**. It can't be inside a watched folder, Pulsar's data folder or the playlist folder, the same check as Sync's destinations. It isn't watched or scanned: **Refresh** reads it again. Files there can't have their tags edited yet, because the tag tools only work on scanned tracks, so the flow is:

**Inbox folder → choose a format → strip junk → Import → Tag Editor → re-file with Organize**

1. Choose the **Inbox folder** and the **Library folder** the files go to.
2. Check the files to import. Each row shows its format, bitrate, basic tags and where it would go.
3. Pick a format in **Convert to** for a file, or in **Format of checked files** for all the checked ones. **Keep** is the default. Formats are Sync's presets, **Custom…** or a saved format (below), and converting needs ffmpeg (the module's Settings page). Converting a lossy format to another lossy one shows a warning, but is allowed.
4. **Strip tags** removes the listed tags from the imported copy. It is on by default, with `major_brand`, `minor_version` and `compatible_brands`, which ffmpeg leaves behind when converting from M4A. Pulsar refuses a key it can't remove, such as `TSSE`, when you preview.
5. **Preview**, then **Import**, then confirm in Pulsar's dialog.

**Custom formats.** **Custom…** uses one profile, shown above the file list while a file uses it, and remembered between runs. Its fields are the same as a [custom format in Sync](sync.md): an encoder your ffmpeg has (MP3, AAC, Opus, Ogg Vorbis, FLAC or ALAC), constant or variable bitrate with a value, sample rate and channels. Pulsar checks every field and generates the ffmpeg command, which is shown read-only; there is no free-text input. The file's extension comes from the encoder. Organize never converts, since it only renames.

There is no filename parsing, ID3 normalizing or ID3v1 removal: processing stays minimal, just enough to hand the files to the [Tag Editor](tag-editor.md).

### What happens to a file

| The file | What happens | The original |
|---|---|---|
| Keeps its format, nothing to strip | Moved. Across drives: copied under a temporary name, compared, then renamed. | Moved on one drive. Across drives, to the recycle bin after the comparison. |
| Keeps its format, tags to strip | A new file is made, with the same checked tag edit as library writes. | To the recycle bin once the new file is in place. |
| Converted | A new file is made with ffmpeg, then read back, and its length is compared with the original's. Lyrics and pictures come from the original. | To the recycle bin once the new file is in place. |

Nothing is overwritten, and collisions are listed ignoring letter case. A file that fails stays in the Inbox and is listed with the reason. If the recycle bin refuses an original (some network and removable drives do), it stays in the Inbox and is reported, so you may have both copies. The folder image and empty folders follow the same rule as in Organize; the Inbox folder itself stays. A conversion's work files are in a `.pulsar-inbox` folder inside the Inbox while the job runs.

### After the import

A scan gives the new tracks their ids. **Imported tracks…** opens Pulsar's track menu for them, where **Edit tags…** appears when the Tag Editor is on. Once they are tagged, choose **The last import** in Organize to file them properly: they keep their ids through that move.

## Settings

**Settings → Library Manager**: the path template, **Strip junk tags on import** and its list, the path of ffmpeg, **Parallel conversions** (0: one less than the number of CPU cores), and **Saved custom formats**.

## Data

In the module's data folder (`module-data/library-manager/`): `last-move.json` (the last Organize run, for Undo), `last-import.json` (the last import's track ids) and `inbox.json` (the folders you chose and the custom format). Saved custom formats are in the module's `settings.json`. The Inbox folder itself is listed under `[modules.export_roots]` in `config.toml`.
