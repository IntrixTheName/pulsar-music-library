# Data storage and recovery

Pulsar is local-only: no accounts and no cloud. The only network request it ever makes is the opt-in [update check](../settings/README.md#general--updates), which is off unless you turn it on. Everything it stores is in two places. (Add-on modules you install are JavaScript running inside Pulsar; Pulsar itself gives them no network features, but a module's own code is up to its author.)

| File | Windows | Linux | Contents |
|---|---|---|---|
| `config.toml` | `%APPDATA%\Pulsar\` | `~/.config/Pulsar/` | Your settings ([reference](config-file.md)) |
| `library.db` (+ `-wal`, `-shm`) | `%APPDATA%\Pulsar\` | `~/.local/share/Pulsar/` | The library database |
| `library.db.before-v<N>` | `%APPDATA%\Pulsar\` | `~/.local/share/Pulsar/` | Copies of the database from before an upgrade (the newest two) |
| `art\` | `%APPDATA%\Pulsar\` | `~/.local/share/Pulsar/` | The artwork cache |
| `playlists\` | `%APPDATA%\Pulsar\` | `~/.local/share/Pulsar/` | Your playlists (unless [Settings → Playlists](../settings/README.md#playlists) names another folder) |
| `modules\` | `%APPDATA%\Pulsar\` | `~/.config/Pulsar/` | Installed [add-on modules](../modules/README.md), one folder each (the [official modules](../modules/README.md#official-modules) are in Pulsar's own installation folder, read-only) |
| `module-data\` | `%APPDATA%\Pulsar\` | `~/.local/share/Pulsar/` | Each module's settings (`settings.json`) and files, one folder per module id |

Your music files are only ever read, with two opt-in exceptions: with [favorites](../library/favorites.md) turned on, starring or un-starring a track writes one tag into its file; and an [add-on module](../modules/README.md) you turned on (such as the [Tag Editor](../modules/tag-editor.md) or [Lyrics](../modules/lyrics.md)) may write tags or lyrics through the same protocol, each write noted in the session log with the module's name. The [Library Manager](../modules/library-manager.md) can also move music files inside their watched folder and import new ones, after Pulsar confirms each run. A module can also save a text file (such as an exported `.lrc`) where you choose in a save dialog, and [Sync](../modules/sync.md) writes copies of tracks into destination folders you pick (never inside your watched folders); your library files are only read for that. While that happens, two short-lived files appear next to it: `<name>.pulsar-tmp` (the edited copy) and `<name>.pulsar-bak` (the original, deleted once the library is updated). If either is left behind after a crash, see [Troubleshooting](troubleshooting.md#a-pulsar-tmp-or-pulsar-bak-file-is-next-to-a-track).

## The library database

`library.db` is a SQLite database. It holds:

| Table | Contents |
|---|---|
| `tracks` | One row per file: path, size, format, bitrate, length, date added, modification time |
| `track_tags` | Every tag value of every track (one row per value, so multi-value tags keep all values in order), and whether it is stored as a custom tag |
| `track_tags_val` | Every tag key, its name, and its Group/Sort switches (Settings → Library → Tags) |
| `queue` | The play queue |
| `folder_art` | Per folder: the folder-artwork image found there, its size and modification time, and its cache file |
| `salvaged_date_added` | Date Added values recovered by Rebuild library, waiting for their files to be scanned |
| `config` | Internal state only: database schema version, scanner version, current queue item and position |

`tracks.art_hash` holds the cache file name of the track's embedded artwork (empty when it has none).

The database also has three read-only **views**, a stable interface for auto-playlist SQL and your own queries: `track_info`, `tag_values` and `tag_definitions`. They are documented in the [auto-playlist SQL reference](../playlists/sql-reference.md); unlike the tables above, their columns won't be renamed in future versions.

It is safe to open with any SQLite tool **read-only** (for example to run your own queries). Don't modify it while Pulsar is running.

Everything in it except **Date Added**, your tag names, Group/Sort switches and the queue can be rebuilt from your files by scanning. Date Added is when Pulsar first found a file, so it can't be read back from the file. Playlists are not stored in the database. When a new Pulsar version reads tags differently, it re-reads all files once on its own.

## Force rescan vs. Rebuild library

| | Force rescan | Rebuild library |
|---|---|---|
| Where | Settings → Library (any time) | Offered automatically when the database is damaged |
| Database file | Kept, emptied | Moved aside, a new one is created |
| Date Added | Reset to the date of the rescan | Carried over as far as the old file can be read |
| Tag names and Group/Sort switches | Reset to defaults | Carried over as far as the old file can be read |
| Queue | Cleared | Cleared |
| Artwork cache | Emptied, refilled by the scan | Refilled by the scan |
| Playlists | Kept | Kept |
| config.toml | Kept | Kept |

## If the library database can't be used

Pulsar doesn't crash when it can't use `library.db`. It shows the error and offers the way out that fits. **Not now** closes the dialog; the Library stays empty until the problem is fixed, and Pulsar asks again on the next start. A database in any of these states is not written to, and your music files are not touched.

### Damaged

**Library database damaged** appears when `library.db` can't be read, can't be upgraded, or fails the check Pulsar runs in the background after starting. It can also appear later, if a scan or the Library runs into damage. **Rebuild library**:

- **Renames** the damaged files, never deletes them: `library.db.corrupt-<timestamp>` (plus `-wal` / `-shm` copies if present).
- Creates a fresh database, and carries over what the old file still gives: Date Added, tag names and Group/Sort switches. How much depends on where the damage is. A file with a damaged beginning, or a cut-off one, gives nothing. A status bar message says what was recovered. The queue starts empty.
- Scans your watched folders again.

### From a newer Pulsar

**Library database is from a newer Pulsar** means the file is fine, but this version can't read it, usually because you went back to an older Pulsar. Install the newer version, or use a copy from before the upgrade (see [below](#copies-from-before-an-upgrade)). **Start over** renames the file to `library.db.newer-<timestamp>` and rebuilds the library for this version, the same way as Rebuild library.

### Can't be used right now

**Library database can't be used right now** means Pulsar couldn't open or write to the file, for example because another program has it locked, it is read-only, or the disk is full. Nothing suggests the file is damaged, so it is not moved. Fix the cause and choose **Try again**.

### Copies from before an upgrade

When an update changes the database's structure, Pulsar first copies it to `library.db.before-v<N>`, where `<N>` is the version being upgraded to. It keeps the newest two. To go back to one, close Pulsar, delete `library.db` and any `library.db-wal` and `library.db-shm` next to it, and rename the copy to `library.db`. Use it with the older Pulsar, or let the newer one upgrade it again. Tracks added since the copy are found by the next scan, with a new Date Added.

## If config.toml is damaged

An unreadable `config.toml` is copied to `config.toml.bak` and Pulsar starts with default settings (you will need to add your music folder again). Fix the backup and copy it back while Pulsar is closed to restore your settings.

## The artwork cache

`art\` holds one image file per distinct artwork, named `<hash>.<jpg|png|...>` after its contents. It is rebuilt from your music files whenever needed: deleting it while Pulsar is closed is safe (folder images come back on the next scan; embedded artwork after a Force rescan). Pulsar removes images no track uses at the end of every scan, except images a module is working with this session (every picture the [Artwork Manager](../modules/artwork-manager.md) has shown, images you imported into it); those go at the first scan after you restart Pulsar.

## Playlists

The playlist folder holds plain files you can back up, sync or edit: `.m3u8` manual playlists and `.toml` auto-playlists, in sub-folders matching the Playlists sidebar. See [Playlists](../playlists/README.md#playlist-files). Deleting a playlist in Pulsar moves its file to the recycle bin / trash.

## Modules

`modules\` holds the add-on modules you installed; each is a folder you can copy, update or delete (choose Reload modules in Settings → General → Modules afterwards). Official modules aren't there: they are part of Pulsar's installation and update with it. While **Install from zip** waits for you to confirm, the zip's files are in `modules\.installing\`; anything left there is removed at the next start. `module-data\<id>\` belongs to that module: its settings in `settings.json` and whatever files it keeps (Listen Log's `listens.jsonl`, for example). Updating or deleting a module folder never touches its data folder; delete the data folder yourself if you don't want it any more.

## Sync destinations

The [ReplayGain](../modules/replaygain.md) module measures tracks and writes tags through that same protocol; it keeps only its settings.

[Sync](../modules/sync.md)'s profiles are in `module-data\sync\profiles.json`, and its saved custom formats in that folder's `settings.json`; the destination folders you picked are listed in `config.toml` (`[modules.export_roots]`). Each destination folder holds `.pulsar-sync\state.json`: the list of files each profile wrote there, which is how Pulsar knows what it may update or delete. Deleting it makes Pulsar treat the existing copies as files it didn't write (they are then never replaced or deleted).

## Backing up

Close Pulsar, then copy `config.toml`, `library.db`, the `playlists` folder and, if you use add-on modules, `module-data` (and `modules` if you don't have the module files elsewhere). The database is the only place your Date Added values, custom tag names and Group/Sort switches are kept; the artwork cache doesn't need a backup.

If `library.db-wal` is there and not empty, Pulsar didn't close normally: open and close Pulsar once before copying. When you restore `library.db`, close Pulsar first and delete any `library.db-wal` and `library.db-shm` next to it. Left in place, they don't belong to the restored file and it is reported as damaged.

## Removing Pulsar's data

Close Pulsar and delete the two `Pulsar` folders above (this includes your playlists unless you keep them in another folder). Your music files are not affected.

On Windows the web view that draws Pulsar's window also keeps its own cache in `%LOCALAPPDATA%\pulsar-music-library\`. Pulsar stores none of your data there, and the folder can be deleted too. It is the only folder the Windows uninstaller's **Delete the application data** box removes: uninstalling never deletes the two `Pulsar` folders.
