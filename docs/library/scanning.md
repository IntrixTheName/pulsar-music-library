# Scanning and watched folders

Pulsar builds its library by scanning **watched folders**. Your music files are the source of truth: Pulsar reads them, and only writes to them when you star a track with [favorites](favorites.md) turned on or use an official module that edits files (Tag Editor, Lyrics, Artwork Manager). There is no "delete track" button. To remove a track, delete or move the file, or remove its watched folder.

## Watched folders

Manage them in **Settings → Library → Watched folders**:

- **Add folder…** opens a folder picker. The folder and all of its subfolders are scanned right away.
- **Remove** takes a folder out of the library. Its tracks disappear from the library after the follow-up scan; the files are untouched.

The same folder can't be added twice. Trailing slashes are ignored.

## Supported files

Files are recognized by extension (case doesn't matter):

| Format | Extensions | Playback |
|---|---|---|
| MP3 | `.mp3` | Yes |
| AAC (MP4 container) | `.m4a`, `.mp4`, `.aac` | Yes |
| Ogg Vorbis | `.ogg`, `.oga` | Yes |
| FLAC | `.flac` | Yes |
| WAV | `.wav` | Yes |
| AIFF | `.aif`, `.aiff` | Yes |
| Opus | `.opus` | Yes (mono and stereo, see [Playback](../playback/README.md#formats)) |

## When Pulsar scans

- **On startup**, for changes made while Pulsar was closed.
- **When you add or remove a watched folder.**
- **While running**, Pulsar watches its folders for changes. After a change it waits until things have been quiet for **3 seconds** (so copying an album triggers one scan, not hundreds), then rescans.
- **Rescan now** (Settings → Library) on demand.

Only one scan runs at a time. Requests made while a scan is running are combined into a single follow-up scan.

## What a scan does

1. **Discover** every supported file under the watched folders.
2. **Compare** with the library. A file is re-read only if it is new, or its size or modification time changed. Unchanged files are skipped, so a rescan of an unchanged library is quick. After an update that reads more from your files, the first scan re-reads every file once, which takes longer.
3. **Follow moved files.** A file that disappeared from one path and appeared at another keeps its track (see [Moved and renamed files](#moved-and-renamed-files)).
4. **Read tags** (and embedded artwork) of new and changed files, several files in parallel. Folder artwork found during discovery is updated too (see [Artwork](#artwork)).
5. **Save** them in batches of 500. Each batch appears in the Library immediately, so a first scan of a large library is browsable before it finishes.
6. **Remove** tracks whose files are gone, and artwork no track uses any more. A watched folder that is missing or has no music files at all keeps its tracks, with a warning in the scan report, in case it is only offline: an unplugged drive's folder can look empty, and a removed track would lose its Date Added. If you emptied the folder on purpose, remove it in Settings. Removed tracks leave the queue; if one of them is the track that is playing or paused, playback stops ("Not playing"), so a file that is no longer in the library can't be resumed.
7. **Refresh auto-playlists**, unless turned off in [Settings → Playlists](../settings/README.md#playlists).

Progress shows in the status strip at the bottom of the window ("Scanning folders… N files found", then "Reading tags… N / total" with a progress bar).

### Moved and renamed files

When you move or rename files with another program (Explorer, Mp3Tag), the next scan recognizes them: a file that is gone is paired with a new file of the **same size, modification time and extension**. The track then simply gets its new path. It keeps its id, tags and date added, stays in the queue, and [manual playlists](../playlists/README.md#manual-playlists) that list it are rewritten to the new path. Auto-playlists refresh as usual, and a rule on Path may change their membership. The session log and the scan's totals count the moves.

To move files by their tags from inside Pulsar, see the [Library Manager](../modules/library-manager.md).

A match has to be unique on both sides, so otherwise the file counts as removed and added, as it always did, and gets a new id:

- Two identical files (same size, time and extension) moved at the same time.
- A file that was also edited in the same step, since its size or time changed.
- A move across drives that doesn't keep the modification time.

**Force rescan** still gives every track a new id. Tracks under an unreachable folder (below) never count as gone.

**Unreachable folders.** If a watched folder can't be reached (an unplugged drive, an offline network share), its tracks are **kept**, and the scan report notes it. They are only removed when the folder is reachable again and the files are really gone, or when you remove the folder.

**Leftovers from an interrupted favorites write.** A `*.pulsar-tmp` file (an unfinished copy) is deleted; a `*.pulsar-bak` file (the original kept during a write) is never deleted, only listed in the scan report as a warning. See [Favorites](favorites.md#how-pulsar-writes-to-your-files).

**Problem files.** A file that can't be read is skipped and reported; it never stops the scan. A file whose main tags are fine but has a damaged extra (for example unreadable synced lyrics) is imported without that part and reported as a warning.

## Artwork

Pulsar shows album artwork in the Albums view, the transport bar and the operating system's media overlay. It comes from two sources:

- **Embedded**: a picture stored in the file's tags (ID3 `APIC`, FLAC/Vorbis pictures, MP4 cover atoms, APE "Cover Art" items). When a file has several, the **front cover** is used, otherwise the first picture.
- **Folder image**: an image file in the same folder as the track whose name (without extension, any case) is one of the configured names: by default `cover`, `folder`, `front`, `album`, `albumart`, in that order of preference. JPG, JPEG, PNG, WebP, GIF and BMP files are recognized (JPG preferred when several exist).

[Settings → Library → Artwork](../settings/README.md#library) chooses which source wins when a track has both, or turns one or both off. Changing the order applies immediately; changing the folder image names starts a rescan. To find and fix missing or inconsistent artwork, use the [Artwork Manager](../modules/artwork-manager.md).

**The artwork cache.** Images are copied out of the music files and folders into Pulsar's own artwork cache ([where](../reference/data-storage.md)), one file per distinct image, named after a hash of its contents. An album whose twelve tracks embed the same cover is stored once, and the interface loads images straight from the cache instead of reading them out of music files over and over. Embedded artwork is read when a file is scanned (new or changed); folder images are checked on every scan and re-copied when they change. Images no track uses any more are deleted at the end of each scan. Pictures that aren't a supported image format are skipped and reported as a warning.

## The scan report

**Settings → Library → Last scan** lists the files the most recent scan **skipped** (not imported) and imported **with warnings**, each with the reason. When there were any, the status strip shows a link such as "· 3 skipped, 1 with warnings" that opens this page.

**Show session log** lists every problem reported since Pulsar started, including favorites that couldn't be written to their file, (most recent first, up to the last 300 shown). The report and the log are kept in memory only, up to 5,000 entries each, and start empty each time Pulsar starts.

## Force rescan

**Settings → Library → Force rescan…** (in red) resets the library database to its first-launch state and scans everything again. Use it after retagging many files in another program, or to see how Pulsar reads your files from scratch.

It asks for confirmation first, and:

- deletes every track and all tag information from the library database, and empties the artwork cache,
- **resets Date Added**: every track gets the date of this rescan, which can't be undone,
- **resets tag settings**: custom names and Group/Sort choices in Settings → Library → Tags go back to their defaults,
- **clears the play queue** and stops playback,
- keeps your watched folders, the rest of your settings (config.toml), and your music files,
- falls back to Album for Group by / Sort by if their tag no longer exists after the reset.

It is unavailable while a scan is running.

Force rescan is different from **Rebuild library**, which Pulsar offers only when the database file itself is damaged; see [Data storage](../reference/data-storage.md#damaged).

## Scale

The scanner reads files in parallel on all CPU cores, and the Library lists are virtualized (only visible rows are drawn), so libraries of tens of thousands of tracks stay responsive.
