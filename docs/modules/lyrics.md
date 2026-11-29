# Lyrics

An official module (ships with Pulsar, off until you turn it on in **Settings → General → Modules**). It adds a **Lyrics** view to the nav bar where you can read and edit a track's lyrics, sync them line by line while the song plays, keep several versions of them, and import or export `.lrc` files.

Changes are written to the music file only when you press **Save**, through the same safe-write protocol Pulsar uses for favorites ([How Pulsar writes to your files](../library/favorites.md#how-pulsar-writes-to-your-files)): a checked copy replaces the file, nothing else in it changes, and every write is noted in the session log as `Module "Lyrics" set the lyrics`.

## Which track

The view follows the **playing track** (turn off **Follow the playing track** in the sidebar to keep the one you have open). To edit any other track, right-click it in the Library, a playlist or the queue and choose **Edit lyrics…**; the editor then stays on that track. While you have unsaved changes it doesn't switch tracks: save or **Revert** first.

## Versions

The sidebar lists the track's lyrics **versions**. Each is either **synced** (lines with times) or **unsynced** (plain text).

- **MP3, AAC, WAV and AIFF** (ID3v2 tags) can hold several versions, told apart by a three-letter **language** code (`eng`, `jpn`, `deu`, …) and a **description**, e.g. the original lyrics (`jpn`, no description) and a romanization (`jpn`, "Romaji"), or a translation (`eng`). Two versions of the same kind can't share both language and description.
- **FLAC, Ogg, Opus, M4A and APE-tagged** files have no standard for several versions or for synced lyrics, so they hold **one** lyrics text, without language or description. Synced lyrics are stored there as LRC text, which most players that show synced lyrics read. The sidebar says so for these files.

**+ Synced** and **+ Unsynced** add a version (the language starts as **Language for new versions** in the module's settings); **Delete** removes the selected one. Nothing is written until you save.

When a file holds the same lyrics twice (a synced `SYLT` frame plus an LRC copy in `USLT` or `TXXX:LYRICS`, as some taggers write), the editor shows them once. **Saving rewrites all of a file's lyrics**: such extra copies are replaced by the versions you see (in MP3s, `USLT`/`SYLT` frames), unless you turn on **Also save synced lyrics as text** (below). Synchronized frames that aren't lyrics (chords, events) are left alone.

## Editing

The main panel edits the selected version:

- **Text** (unsynced versions): type or paste the lyrics. **Create a synced version** makes a synced copy of these lines, ready to stamp (in FLAC/M4A/Ogg files: **Convert to synced**).
- **Text (LRC)** (synced versions): the lines as LRC text, `[mm:ss.xx]line` per line. Paste lyrics here; lines without a time stay in the list to be stamped. **Create an unsynced version** copies the lines without times.
- The **language** and **description** boxes in the toolbar (ID3v2 files only).

### Sync tool

The **Sync** tab lists the lines with their times. The highlighted line (the **cursor**) is the one the next stamp goes to; the line playing now is shown in the accent color.

1. Play the track (if another track is playing, the tab says so and offers **Play it**, which plays it where it is in the queue, or inserts it after the current track if it isn't there; the rest of the queue stays). **Play from line** jumps to a little before the line at the cursor.
2. Press **Space** as each line starts: the line gets the current time and the cursor moves to the next line. (While the Sync tab is open, Space stamps instead of play/pause; change the key with **Stamp key** in the settings.)
3. Made a mistake? **↑** (or Backspace) moves the cursor back to re-stamp; **↓** moves forward. Click a line to put the cursor there, or click its time to play from it.
4. Fine-tune: **[** and **]** (or the **−** / **+** buttons) move the line at the cursor earlier or later by the **Nudge step** (100 ms by default). **Shift all** adds an offset (in milliseconds; negative = earlier) to every stamped line, for lyrics that are early or late as a whole.

Times are kept to the millisecond. Lines are line-level only (no word-by-word timing). Lines with text but no time can't be saved: stamp them or delete them in the Text (LRC) tab.

**Blank lines.** A blank line in the lyrics marks the end of a section, and saving keeps it: in MP3s as a trailing line break on the section's last synced line, in other formats as a blank line in the LRC text. **Auto-skip blank lines** (on the Sync tab's bar, on by default and remembered) moves the cursor past blank lines, so you only stamp lines with words. Turn it off to stamp a blank line too, for example at a long instrumental break, so the display doesn't stay on the last line during it. A stamped blank line is saved as a timed gap, and clicking a blank line puts the cursor on it either way.

### Preview

Plays the version like a karaoke display: the current line is highlighted and kept in view as the song plays. Click a line to jump there.

## Import and export

- **Import .lrc** loads an `.lrc` (or `.txt`) file you pick: into the selected synced version (replacing its lines, after asking), into an empty unsynced version, or as a new synced version. Metadata tags such as `[ar:…]` are skipped and `[offset:…]` is applied.
- **Export .lrc** saves the selected version: synced versions as LRC with title, artist, album and language tags, unsynced ones as a `.txt` file.

Files are chosen in your system's file dialog; the module only reads or writes the file you pick (and never a music file).

## Settings

| Setting | |
|---|---|
| Follow the playing track | Open the editor on whatever is playing (on by default). |
| Auto-skip blank lines | The Sync tool's cursor passes over blank lines without a time (on by default; also on the Sync tab). |
| Stamp key | Space (default), Enter, J or F8. |
| Nudge step | How far − / + and [ / ] move a line (10–1000 ms, default 100). |
| Language for new versions | A three-letter code (default `eng`). |
| Also save synced lyrics as text | MP3 files: saving also writes each synced version as LRC text into the unsynchronized lyrics with the same language and description (unless an unsynced version already uses them), for players that only read those. Off by default. |

## Elsewhere

The [Now Playing](now-playing.md) module shows these lyrics, and when a track has several versions its Lyrics tab offers a **version** choice.
