# Module API reference (API 1)

Everything needed to write a Pulsar module. A module is a folder with a manifest (`module.toml`) and ES-module JavaScript that Pulsar loads into its window and hands a `pulsar` object. Installing and managing modules is covered in [Add-on modules](README.md).

- Type declarations for editors: [`examples/modules/pulsar.d.ts`](../../examples/modules/pulsar.d.ts) (also attached to each release).
- Working examples: [`examples/modules/listen-log`](../../examples/modules/listen-log) (events, settings, data, no UI) and [`examples/modules/now-playing-basic`](../../examples/modules/now-playing-basic) (a view, menu item, shortcut). The official modules in [`modules/`](../../modules) are larger examples in TypeScript (see [Building modules with TypeScript](#building-modules-with-typescript)).
- Styling: [Module styling](styling.md) lists the stable `pulsar-*` classes and theme variables.

## Contents

- [Quick start](#quick-start)
- [The manifest: module.toml](#the-manifest-moduletoml)
- [Lifecycle](#lifecycle)
- [Conventions](#conventions)
- [pulsar.library](#pulsarlibrary) · [Tags and field ids](#tags-and-field-ids)
- [pulsar.playback](#pulsarplayback) · [pulsar.queue](#pulsarqueue)
- [pulsar.settings](#pulsarsettings) · [pulsar.data](#pulsardata)
- [pulsar.events](#pulsarevents) · [pulsar.jobs](#pulsarjobs) · [pulsar.files](#pulsarfiles) · [pulsar.playlists](#pulsarplaylists) · [pulsar.images](#pulsarimages) · [pulsar.export](#pulsarexport)
- [pulsar.ui](#pulsarui): views, panels, menus, settings page, shortcuts, notices, track menu
- [Other members](#other-members)
- [Errors and safety](#errors-and-safety)
- [Stability](#stability)
- [Building modules with TypeScript](#building-modules-with-typescript)

## Quick start

Create a folder named after your module's id in the modules folder (Settings → General → Modules → Open modules folder), e.g. `modules/hello-pulsar/`, with two files:

`module.toml`

```toml
id = "hello-pulsar"
name = "Hello Pulsar"
version = "1.0.0"
author = "You"
description = "Shows a notice whenever a new track starts."
api = 1
```

`main.js`

```js
/** @param {import("./pulsar").Pulsar} pulsar */
export async function activate(pulsar) {
  pulsar.events.on("playback.track_changed", async ({ trackId }) => {
    if (trackId === null) return;
    const [track] = await pulsar.library.getTracks([trackId]);
    pulsar.ui.showNotice(`Now playing: ${track.title}`);
  });
}
```

Choose **Reload modules**, tick **On** next to Hello Pulsar, and play something. To share a module, zip its folder: users install it with **Install from zip…**, which accepts `module.toml` at the top of the zip or inside one folder, and refuses links, paths leading outside the folder and more than 100 MB. To see `console` output and errors, run Pulsar in development mode (`npm run tauri dev`) and open the WebView's developer tools (right-click is disabled, use the browser's dev tools shortcut, F12 / Ctrl+Shift+I). After editing your files, choose Reload modules; no restart is needed.

## The manifest: module.toml

| Key | Required | Meaning |
|---|---|---|
| `id` | yes | Lower-case letters, digits and `-`, starting with a letter, at most 64 characters. **Must equal the folder name.** `library`, `playlists`, `settings`, `pulsar`, `core` and `queue` are reserved. |
| `name` | | Shown in the module list and as its Settings group. Defaults to the id. |
| `version` | yes | Any text, e.g. `"1.2.0"`. |
| `author` | | Shown in the module list. |
| `description` | | One or two sentences; shown in the module list and as the overview of its Settings group. |
| `api` | yes | The module API version the module is written for. This document describes `1`. A module asking for a newer API than Pulsar has is listed as "Needs a newer Pulsar" and can't be turned on. |
| `min_pulsar` | | The oldest Pulsar version the module runs on, e.g. `"0.5.0"`. API 1 gains methods in new Pulsar versions without a new `api` number, so set this when you use something newer than your oldest supported Pulsar. An older Pulsar lists the module as "Needs a newer Pulsar" and Install from zip refuses it. Pulsar 0.4 and earlier ignore it. |
| `main` | | The entry point, relative to the folder. Default `main.js`. Must be a `.js` or `.mjs` file inside the folder. |
| `[[settings]]` | | Settings fields, see below. |

A manifest that can't be read, or breaks one of these rules, puts the module in the **Error** state with the reason shown in Settings → General → Modules.

### Settings fields

Each `[[settings]]` table declares one field. Pulsar draws them in the module's Settings group with the same look and help tips as its own settings, stores the values, and checks them.

| Key | Meaning |
|---|---|
| `key` | The name you read it by (`pulsar.settings.get("key")`). Unique within the module. |
| `type` | `boolean` (a check box), `number` (a number box), `text` (a text box) or `choice` (a drop-down). |
| `label` | Shown next to the field (for `boolean`, beside the check box). |
| `help` | The tip shown in the right-hand panel. Keep it to 1–3 plain sentences: what it does and where it shows. |
| `section` | Optional. The sub-section heading the field is listed under in the module's Settings group. Sections appear in the order their first field is declared; fields without one come under no heading. |
| `default` | The value until the user changes it. Checked against the type. |
| `min`, `max`, `step` | `number` only. Values are clamped to `min`/`max`. |
| `unit` | `number` / `text`: shown after the box ("seconds", "%"). |
| `options` | `choice` only: `[{ value = "a", label = "Option A" }, …]`. |

```toml
[[settings]]
key = "min_percent"
type = "number"
label = "Count after"
help = "A track counts as a listen once you have heard this much of it."
default = 50
min = 1
max = 100
unit = "% of the track"
```

## Lifecycle

```js
export function activate(pulsar) { /* register things, subscribe to events */ }
export function deactivate() { /* optional: flush buffers, etc. */ }
```

- **`activate(pulsar)`** is called when the module is turned on, at startup if it is on, and after Reload modules. It may be `async`; Pulsar waits for it. If it throws (or rejects), the module's status becomes **Error** with the message, and everything it registered so far is removed.
- **`deactivate()`** (optional) is called when the module is turned off or reloaded, before its registrations are removed.
- **You don't need to clean up registrations yourself.** Everything registered through `pulsar` (views, panels, menu items, shortcuts, settings page, event and settings listeners) is removed automatically when the module is turned off or reloaded. Do stop your own timers and DOM listeners, in `deactivate` or in a mount's cleanup function.
- After the module is turned off, its old `pulsar` object refuses every call (`module "<id>" is disabled`), so a leftover timer can't keep acting.
- Modules start in nav-bar order after Pulsar's own startup; the library may still be loading or scanning when `activate` runs.

## Conventions

- Every method that talks to Pulsar's core returns a **Promise**; failures reject with an `Error` whose message says why ("a scan is already running").
- Method names and payload fields are camelCase; event names are `area.snake_case`.
- **Times** are Unix milliseconds (`Date`-compatible); **durations and positions** are milliseconds.
- **Track ids** are numbers. They change when a file is moved or renamed (the old track is removed, a new one added) and after Force rescan or a database rebuild (`library.reset`). If you store references to tracks, also store the `path`.
- Calls return API-shaped objects documented here, never Pulsar's internal structures. Calling Pulsar's internal commands directly (`window.__TAURI_INTERNALS__`) is unsupported and will break between versions.

## pulsar.library

| Method | Returns |
|---|---|
| `getTracks(trackIds?)` | `Track[]`: the given tracks in the order asked (unknown ids left out), or every track when called without ids. |
| `getTags(trackIds)` | `TrackTags[]`: every tag of each track (see [Tags and field ids](#tags-and-field-ids)). |
| `getFields()` | `FieldInfo[]`: every field present in the library. |
| `getArtwork(trackIds)` | `{ trackId, url }[]`: an image URL for `<img src>`, or `null` without artwork. Follows the artwork source order in Settings → Library. |
| `search(query, { limit }?)` | `number[]`: ids of the tracks the Library's search box would show: every word must appear in the title (or file name), artist, album or album artist, ignoring case. In id order. |
| `rescan()` | Starts a scan of the watched folders (cheap for unchanged files). Rejected while a scan is running. Force rescan and database resets are not available to modules. |
| `setFavorite(trackIds, favorite)` | `WriteResult`. Stars or un-stars tracks with the favorites tag (Settings → Library → Tags). Rejected while favorites are off. |
| `setTag(trackId, key, values)` | `WriteResult`. Sets a **custom** field to `values` (replacing what it held) in the file and the library. An empty array removes the field. |
| `removeTag(trackId, key, index?)` | `WriteResult`. Removes value `index` of a custom field. **Without `index` it removes the whole field, every value** (see [Removing values](#removing-values)). |
| `getLyrics(trackIds)` | `{ trackId, lyrics: Lyrics[], multipleVersions }[]`: each track's lyrics, synchronized versions first (see [Lyrics](#lyrics)). `multipleVersions`: the file can hold several versions (ID3v2: MP3, AAC, WAV, AIFF). |
| `getFileTags(trackId)` | `FileTags`: what the track's file holds, read now, without writing anything. ID3v2 tags list every frame as stored in file order, duplicates included (`rows[].frame` is `TIT2`, `TXXX:USLT`…, `key` what a scan stores it under), and frames that aren't text give `size` only. `id3v1` lists an ID3v1 tag's fields. Other formats, and tags the frame parser refuses (`notice` says why), give what the scanner reads, with `frames: false`. `custom` is true for TXXX, an MP4 `----` field or a Vorbis or APE key outside the standard table, and null when unknown. |
| `writeTags(trackId, changes)` | `WriteResult`. Writes several fields of one track in one safe write, **standard fields included** (see [Writing standard fields](#writing-standard-fields)). `changes`: `{ "artist": ["A", "B"], "year": ["2004"], "LOVE RATING": ["L"] }`; `[]` removes a field. |
| `writeTagsBatch(entries)` | A [job](#pulsarjobs) running `writeTags` for `[{ trackId, changes }]`, file by file; its result is a `WriteResult`. Cancel stops between files (the partial result is in the job's info). |
| `measureLoudness(groups, { threads? })` | A [job](#pulsarjobs) that decodes tracks with Pulsar's own decoders and measures them, writing nothing. `groups` is an array of track-id arrays. See [Measuring loudness](#measuring-loudness). |
| `getEditableFields()` | `{ id, name, multiValue, formats }[]`: the standard fields `writeTags` can write; `formats` among `"id3v24"`, `"id3v23"`, `"vorbis"`, `"mp4"`, `"ape"`. |
| `setLyrics(trackId, lyrics)` | `WriteResult`. Replaces **all** of the track's lyrics with `lyrics` (see [Writing lyrics](#writing-lyrics)); `[]` removes them. |
| `getPictures(trackIds)` | `{ trackId, pictures, folderImage, error }[]`: every embedded picture (`{ type, description, image, url, mime, width, height, bytes }`, file order) and the folder image of the track's folder (`{ path, image, url, … }` or null). See [Pictures](#pictures). |
| `getArtSources(trackIds?)` | `{ tracks: { trackId, embedded, folder }[], images }`: per track, the embedded cover the library shows and the folder image (image names, looked up in `images`). Reads the library, not the files: fast enough for every album. |
| `writePictures(trackIds, action)` | A [job](#pulsarjobs) changing each track's embedded pictures, file by file; result `{ updated, failed, unchanged }`. See [Pictures](#pictures). |
| `saveFolderImage(trackIds, image, { replace? })` | `{ written, recycled, existing, failed, updated }`: saves `image` as the folder image of every folder holding one of the tracks. See [Pictures](#pictures). |
| `getAlbums(trackIds?)` | `Album[]`: every album as the Albums view groups them, or only the albums containing `trackIds` (each with all its tracks). |
| `query(sql, params?)` | `{ columns, rows }`: one read-only SQL query (see [Read-only SQL](#read-only-sql)). |
| `getScanIssues()` | `{ startedAt, finishedAt, truncated, issues }`: files the most recent scan skipped or imported with a warning (`issues`: `{ kind: "skipped" \| "warning", path, message, trackId }`; `trackId` is null for files not in the library). Times are Unix ms; `startedAt` is null before the first scan of the session. |
| `findLeftoverFiles()` | A [job](#pulsarjobs) that searches the watched folders for `*.pulsar-tmp` / `*.pulsar-bak` files left behind by an interrupted tag write. Result: `{ files: { path, kind: "temporary" \| "backup", size, modified }[], foldersSearched }`. It only lists them; nothing is deleted. |

```ts
interface Track {
  id: number;
  path: string;
  title: string;                 // the title tag, else the file name without extension
  artist: string | null;         // multi-value tags joined with "; "
  album: string | null;
  albumArtist: string | null;
  genre: string | null;
  year: string | null;           // "2004" (dates are shortened to the year)
  trackNumber: number | string | null; // a number, or the text as written ("A1")
  discNumber: number | string | null;
  durationMs: number | null;
  format: string | null;         // "mp3", "flac", …
  bitrate: number | null;        // kbit/s
  dateAdded: number | null;      // Unix ms
  favorite: boolean;             // always false while favorites are off
}

interface WriteResult {
  updated: number[];                                // tracks whose files were written
  failed: { trackId: number; reason: string }[];   // left unchanged, with the reason
}

interface Album {
  key: string;                // album artist + album, or (no album artist) folder + album
  album: string | null;
  artist: string;             // the album artist, else the one artist all tracks share, else "Various Artists"
  albumArtist: string | null;
  folder: string;             // the first track's folder
  year: string | null;
  trackIds: number[];         // in album order: disc, track number, title
}
```

### Lyrics

```ts
interface Lyrics {
  key: string;                 // native key: "SYLT" (synchronized), "USLT", "LYRICS", "©lyr"…
  synced: boolean;             // has timestamps: a SYLT frame, or LRC text in a lyrics field
  language: string | null;     // ID3v2 frames: the language ("eng"; "" when unset) and
  description: string | null;  //   content description; null for other fields and formats
  text: string;                // as stored; SYLT frames as LRC text
  lines: { timeMs: number; text: string; breakAfter?: boolean }[] | null;  // timed lines, sorted by time; breakAfter: a section break follows
}
```

Lyrics whose text is LRC (`[mm:ss.xx]line`, at least half of the lines timed) get `lines` whatever field they are in: some taggers write LRC into the plain lyrics field. Several stamps on one line (`[00:12.00][01:30.00]Chorus`) give one entry per stamp, metadata tags (`[ar:…]`) are skipped and `[offset:±ms]` is applied. Synchronized frames keep millisecond times (`[00:02.505]`) and empty entries (an instrumental gap) as a line with empty text.

### Writing lyrics

```ts
interface LyricsInput {
  synced: boolean;
  language?: string;      // ID3v2: three letters; "" = unknown ("xxx")
  description?: string;   // ID3v2: tells versions apart ("Romaji")
  text?: string;          // unsynced
  lines?: { timeMs: number; text: string; breakAfter?: boolean }[];  // synced (sorted by time when written)
}
```

`setLyrics(trackId, lyrics)` replaces every lyrics text Pulsar reads from the file, through the safe-write protocol (the read-back check compares every version, line by line, and confirms nothing else changed):

- **ID3v2** (MP3, AAC, WAV, AIFF): one `USLT` (unsynced) or `SYLT` (synced, millisecond stamps, content type "lyrics") frame per entry, in order. Language + description must be unique per kind. The frames replaced are `USLT`, lyrics/transcription `SYLT` and `TXXX:LYRICS` / `TXXX:UNSYNCEDLYRICS`; `SYLT` frames with other content (chords, events) are kept byte for byte.
- **Vorbis comments** (FLAC, Ogg, Opus), **MP4** (`©lyr`) and **APE**: one entry at most (the `LYRICS` field keeps an existing `UNSYNCEDLYRICS` spelling); synced lines are stored as LRC text. Language and description are ignored.
- Rejected before anything is written: empty text, synced lyrics without any line of text, a language that isn't three letters, NUL characters, more than one entry for a single-version format, more than 200,000 characters.
### Read-only SQL

`query(sql, params?)` runs one statement on a read-only connection with the same rules as [auto-playlist SQL](../playlists/sql-reference.md): only `SELECT` over the views `track_info`, `tag_values` and `tag_definitions` (raw tables, `PRAGMA`, `ATTACH` and writes are refused), stopped after 10 seconds, at most 1,000,000 rows. Unlike auto-playlists it may return any columns. `?` placeholders take `params` in order (text, numbers, booleans or null).

```js
const { columns, rows } = await pulsar.library.query(
  "SELECT tag_name, count(DISTINCT track_id) AS tracks FROM tag_values WHERE tag_name = ? GROUP BY tag_name",
  ["Genre"],
);
// columns: ["tag_name", "tracks"], rows: [["Genre", 15230]]
```

Values come back as numbers, text or null (blobs as null). Prefer one query over many `getTags` calls when you need a field across the whole library.
### Writing tags

`setTag`, `removeTag` and `setFavorite` use the same protocol as favorites ([How Pulsar writes to your files](../library/favorites.md#how-pulsar-writes-to-your-files)): the file must match the last scan, the change is made on a temporary copy, read back and verified, swapped in one step, and the library database is updated in the same operation; on any failure the original file is untouched. They are rejected while a scan is running. A track that fails is listed in `failed` with the reason (e.g. "the file is in use by another program"); the others are still written.

- **What can be written:** custom fields only: a TXXX description (MP3, AAC, WAV, AIFF), a Vorbis comment (FLAC, Ogg, Opus), an MP4 freeform `----:com.apple.iTunes:<name>` field, or an APE item. Pass the field's name (`"LOVE RATING"`; an MP4 freeform key is accepted too) or the neutral id `"favorite"` (Pulsar's own `FAVORITE` field). Names are printable ASCII except `=` and `~`, at most 64 characters; ID3v2 frame ids (`TPE1`, `APIC`, …) are refused; other four-letter names such as `TSER` are fine.
- **Standard fields** (Title, Artist, Year, Track Number, …) are refused by `setTag`/`removeTag` ("is a standard field; write it with library.writeTags"); `writeTags` writes them.
- Values are trimmed; empty values, NUL characters and values over 1000 characters are refused.

#### Writing standard fields

`writeTags(trackId, changes)` writes every field in `changes` in one safe write (all or nothing for the file). Keys are:

- a **neutral id** (`"artist"`, `"year"`, `"track_number"`): Pulsar picks the native key for the file's format and ID3 version, from a fixed table (`src-tauri/src/library/tag_fields.rs`), e.g. `year` → `TYER` in an ID3v2.3 tag, `TDRC` in v2.4, `DATE` in Vorbis comments, `©day` in MP4;
- a **native key** (`"TDRC"`), which must be the key this file uses for that field: `TDRC` in an ID3v2.3 file is refused ("isn't valid in this ID3v2.3 tag (it uses TYER)") rather than converted. Note that Pulsar reports ID3v2.3's `TYER` as `TDRC` when reading (lofty upgrades v2.3 frames), so prefer neutral ids;
- a **custom field name** (`"LOVE RATING"`), as with `setTag`.

Every key the library reads for a changed field is replaced (a file with both `TDRC` and `TYER` ends up with one). Grouping is special in ID3v2, where both `TIT1` and `GRP1` hold it: by its id `grouping` it stays in the frame the file already uses (`TIT1` for a file with neither), and each frame can be written by name, which leaves the other alone, so `{ "TIT1": [], "GRP1": ["x"] }` converts one into the other. Values are written in the format's multi-value convention (ID3v2: NUL-separated in both versions; Vorbis: repeated fields; APE: NUL-separated), and the read-back check compares each changed field with what was asked. Refused before anything is written: a field `getEditableFields` doesn't list or whose format column doesn't include this file (e.g. Mood in ID3v2.3, BPM in MP4), several values in an MP4 tag (lofty reads only the first), non-numeric track/disc numbers in MP4, a full date as the year in ID3v2.3, a track or disc total without a number. Track/disc numbers hold one value; leading zeros are dropped (`"07"` → `"7"`). Changing only a total keeps the number (and vice versa). Editing `comment` in ID3v2 replaces every `COMM` frame. Values are limited to 10,000 characters.

#### Removing values

`removeTag` works in two ways, depending on whether you pass `index`:

| Call | Field before | Field after |
|---|---|---|
| `removeTag(id, "MOOD SCORE", 1)` | `["calm", "dark", "slow"]` | `["calm", "slow"]` (only value 1) |
| `removeTag(id, "MOOD SCORE", 0)` | `["calm"]` | removed from the file (it was the last value) |
| `removeTag(id, "MOOD SCORE")` | `["calm", "dark", "slow"]` | removed from the file (**all values**) |

- `index` counts from 0, in the order of `values` from `getTags` (file order). An index past the last value changes nothing.
- **Leaving `index` out clears the whole field.** That's convenient for wiping a multi-value field in one call, but easy to trigger by accident: pass `index` whenever you mean a single value.
- Removing the last value deletes the field from the file and the library; Pulsar never leaves an empty field behind. `setTag(id, key, [])` does the same as `removeTag(id, key)`.
- Pulsar's own internal command `library_remove_tag` (used by the app, not by modules) removes the first value when no index is given; the module API deliberately differs.
- Every write is logged with your module's name and added to the session log in Settings → Library. `library.tracks_changed` follows for the written tracks.

### Measuring loudness

`measureLoudness(groups, { threads? })` measures each track, and each group as a whole, which is what album gain needs: pass an album's tracks as one group. `threads` is how many files are decoded at once; 0 (the default) is one less than the number of CPU cores. Its job's result:

```ts
interface LoudnessResult {
  groups: {
    index: number;           // the group's position in the request
    tracks: {
      trackId: number;
      loudness: number | null; // EBU R128 integrated loudness in LUFS
      peak: number | null;     // true peak, linear: 1 is full scale, and it can exceed that
      opus: boolean;           // Opus audio, whichever the extension: takes r128_* fields
      error: string | null;    // why it couldn't be measured
    }[];
    loudness: number | null;   // across the group, as if played in one go (not an average)
    peak: number | null;       // the highest of its tracks
    complete: boolean;         // false when a track failed, so the group's values leave it out
  }[];
}
```

A track that is silent or under 400 ms has a null `loudness` and no `error`, and doesn't make its group incomplete. **Cancel** stops within moments; a cancelled job's result lists only the groups that finished, so match them by `index`. Mono counts as dual mono. Measuring needs no ffmpeg. It reports loudness and leaves ReplayGain itself to the module: the reference level, the tag values, and writing them with `writeTagsBatch` (the fields are `replaygain_track_gain`, `replaygain_track_peak`, `replaygain_album_gain`, `replaygain_album_peak` and `r128_track_gain` and `r128_album_gain`). See the [ReplayGain module](replaygain.md).

### Pictures

Images are referred to by **name** (`"3f2a…c1.jpg"`): the name of the image in Pulsar's artwork cache, which is its content hash. Every image a module sees (`getPictures`, `getArtSources`, `images.import`, `files.openImage`) has one, plus a `url` for `<img src>`. Names stay valid for the session, so a picture of one track can be embedded in another or saved as a folder image without the module ever handling files.

`writePictures(trackIds, action)` actions:

| `action` | What each file gets |
|---|---|
| `{ kind: "set", image, type?, description?, replaceAll? }` | `image` (JPEG or PNG) as a picture of `type` (default `"front"`), replacing the pictures of that type, or **every** picture with `replaceAll`. A front cover goes first. |
| `{ kind: "remove", types?, images? }` | The pictures of `types` or with the content of `images` (names) removed; every picture when neither is given. |
| `{ kind: "setType", image?, type }` | The picture with the content of `image` (default: the one shown as the cover, i.e. the front cover or else the first picture) gets `type`; when that is `"front"`, other front covers become `"other"`. |
| `{ kind: "resize", maxSize, quality, images? }` | Pictures whose longest side is above `maxSize` px re-encoded as JPEG at `quality` (1–100), fitted into `maxSize`; others unchanged. |

Types are the ID3v2 ones: `"front"`, `"back"`, `"leaflet"`, `"media"`, `"artist"`, `"lead-artist"`, `"band"`, `"band-logo"`, `"illustration"`, `"other"`, … (see `PictureType` in `pulsar.d.ts`).

- Each file is written with the [safe-write protocol](../library/favorites.md#how-pulsar-writes-to-your-files): the copy must read back with exactly the expected pictures; tag values, pictures in any other tag and the audio must be unchanged. Formats: ID3v2 `APIC` frames (MP3, AAC, WAV, AIFF; v2.3 and v2.4), FLAC picture blocks, Ogg/Opus `METADATA_BLOCK_PICTURE`, MP4 `covr`, APE "Cover Art (…)" items.
- **MP4** pictures have no type: they all read as `"other"`, and the first one is the cover. `set` with type `"front"` replaces the first picture; `setType` changes nothing. MP4 and APE hold JPEG, PNG, GIF or BMP pictures; APE tags hold one picture per type.
- `unchanged` lists files that already were as asked. Files that fail are in `failed` with the reason; the others are written. Cancel stops between files.
- The library's artwork (`Track.art`, the Albums view) follows: `library.tracks_changed` is sent for written tracks.
- Pictures are limited to 16 MB each.

`saveFolderImage(trackIds, image, { replace })` writes a JPEG or PNG image as `<name>.jpg|png` into each folder holding one of the tracks, `<name>` being the first folder image name in Settings › Library › Artwork (default `cover`). The image is written to a temporary file in the folder and renamed into place. If a file of that name exists, or the folder's current folder image would still be preferred over the new one (e.g. `cover.jpg` when writing `cover.png`), nothing is written in that folder and the file is listed in `existing`, unless `replace` is set: those files then go to the **recycle bin** and are listed in `recycled`. Ask the user before passing `replace`. Writing the same image that is already there changes nothing.

### Moving and importing files

The calls behind the [Library Manager](library-manager.md). A module passes paths relative to a watched folder or a destination root, never absolute ones. Every part is checked like `export` paths: no `..` or absolute paths, nothing Windows/FAT/exFAT refuses, at most 260 characters in all. Paths have no extension: it is added by Pulsar.

| Method | |
|---|---|
| `getFolders()` | `{ id, path, available }[]`: the watched folders. |
| `planMoves(items)` | `MovePlan`: what `moveFiles` would do, changing nothing. Refused while a scan is running. |
| `moveFiles(items)` | **Pulsar asks the user to confirm**, with the file count and folders. Null when they decline, else a [job](#pulsarjobs); result `{ moved, failed, images, imagesKept, foldersRemoved }`. Refused if a scan is running when it starts. |
| `checkRemovable(keys)` | `{ key, reason }[]`: `reason` says why a key can't be removed from a file, else null. `TSSE` and ID3v2 frame ids can't be. |
| `listInbox(rootId)` | A job listing the music files in a folder from `export.pickRoot`; result `{ root, files: InboxFile[] }` with each file's `file` (relative path), `size`, `format`, `bitrate`, `durationMs`, `sampleRate`, `channels`, `fields` (like `getTags`) and `error`. |
| `planImport({ rootId, items })` | `ImportPlan`: what `importFiles` would do, changing nothing. Refused while a scan is running. |
| `importFiles({ rootId, items }, { ffmpeg?, threads? })` | **Pulsar asks the user to confirm**, with the file count and folders. Null when they decline, else a job; result `{ imported, failed, notRecycled, images, imagesKept }`. `imported[].trackId` comes from the scan the job runs afterwards. |

**Moves.** `items` are `{ trackId, path }[]`, with `path` relative to the track's own watched folder. A plan has `moves` (`{ trackId, from, to, fromRel, toRel }[]`), `conflicts` (`{ trackId, path, reason }[]`), `unchanged`, `images` (`{ from, to }[]`) and `folders`. The extension is kept and nothing is overwritten; targets colliding in a run are conflicts, ignoring letter case. A file changed since the last scan isn't moved, and neither is the playing track. Files are renamed only, so a rename that fails leaves the file in place and is listed in `failed`. Tracks keep their id, tags and date added; manual playlists follow, and `library.tracks_moved` fires. To undo, call `moveFiles` with each `fromRel` minus its extension.

**Imports.** `items` are `{ file, folderId, path, format?, custom?, strip? }[]`: `file` relative to the root, `folderId` from `getFolders`, `path` relative to that folder, `format` a preset (default `copy`) or `custom` as in `export`, and `strip` the fields to remove from the imported copy. A plan has `imports` (`{ file, target, targetRel, converted }[]`), `conflicts`, `images`, `needsFfmpeg`, `root` and `folders`. A file with nothing to change is moved (across drives: a copy compared with the original, which then goes to the recycle bin). Otherwise a new file is made and checked, and the original goes to the recycle bin; if that fails it stays and is listed in `notRecycled`.

**Folder images** (both): one moves only when every music file leaves its folder and they all land in one other folder, and never over a file. Only folders left empty are removed. A destination root can also be used with `export`.

### Tags and field ids

Every field has a **permanent, format-neutral id** so a module doesn't need to know file formats:

- Standard fields have fixed ids, e.g. `title`, `artist`, `album_artist`, `album`, `track_number`, `disc_number`, `year`, `genre`, `composer`, `grouping`, `comment`, `lyrics`, `synced_lyrics`, `bpm`, `isrc`, `replaygain_track_gain`, `musicbrainz_album_id`, `favorite`. The full list is the `id` column of `src-tauri/src/library/tags.rs`; a test keeps every id there unchanged forever.
- A custom field's id is its own name, as stored: `LOVE RATING`, `TSER`. (An MP4 freeform field loses its `----:com.apple.iTunes:` prefix.)
- Ids don't change when the user renames a tag in Settings → Library → Tags; the `name` does.

```ts
interface TrackTags {
  trackId: number;
  fields: { id: string; name: string; key: string; values: string[] }[];
  raw: { key: string; index: number; value: string; custom: boolean }[];   // every stored row
}
```

- `values` is **always an array**; multi-value tags have several entries, in file order.
- `name` is the current display name (e.g. a user who renamed `LOVE RATING` to "Love" sees `name: "Love"`).
- `key` is the native key the values came from (`TPE1`, `ARTIST`, `©ART`, a TXXX description…).
- When a file has two keys for the same field (an ID3 file with both `TDRC` and `TYER`), the first key in that field's row of `tags.rs` wins (`TDRC`); both stay visible in `raw`.
- `raw` lists every stored row: native key, value index and value, for tag-editor-style modules. Track and disc totals appear under the synthetic keys `TRACKTOTAL` / `DISCTOTAL` (ids `track_total` / `disc_total`).
- `raw[].custom` says how that value is stored: true for an ID3v2 `TXXX` frame or an MP4 `----` field, or in Vorbis and APE, which have no separate place for custom tags, for a key outside the standard table. One key can hold both kinds: `TXXX:USLT` beside a real `USLT` are two rows with the key `USLT`, one of each. Keys don't change, and the writer still matches by key, so removing `USLT` removes both.

```ts
interface FieldInfo {
  id: string;
  name: string;
  keys: string[];      // native keys stored under this field in the library
  trackCount: number;
  custom: boolean;     // not one of Pulsar's standard fields (favorite counts as custom)
                       // what it means, not how it is stored: replaygain_track_gain isn't custom,
                       // though its TXXX values are (raw[].custom)
  writable: boolean;   // setTag can write it
}
```

```js
const [tags] = await pulsar.library.getTags([trackId]);
const lyrics = tags.fields.find((f) => f.id === "lyrics")?.values.join("\n") ?? "";
const loved = tags.fields.find((f) => f.id === "LOVE RATING")?.values.includes("L");
```

## pulsar.playback

| Method | |
|---|---|
| `getState()` | `PlaybackState` (below). |
| `getPosition()` | `{ trackId, positionMs, durationMs, sampledAt }`. |
| `play()`, `pause()`, `toggle()`, `stop()` | |
| `next()`, `previous()` | Previous restarts the track when more than 3 s in, like the transport bar. |
| `seek(positionMs)` | |

Volume, mute and the playback mode are the user's and can be read (in `getState`) but not changed.

```ts
interface PlaybackState {
  status: "stopped" | "playing" | "paused";
  trackId: number | null;
  queueIndex: number | null;
  positionMs: number;
  durationMs: number | null;
  sampledAt: number;     // Unix ms when positionMs was measured
  volume: number;        // 0–1
  muted: boolean;
  mode: "sequential" | "repeat_one" | "repeat_all" | "shuffle";
}
```

Position events arrive about four times a second. For smooth progress bars, interpolate: while `status` is `"playing"`, the position now is `positionMs + (Date.now() - sampledAt)` (see Now Playing's `positionNow`).

## pulsar.queue

| Method | |
|---|---|
| `get()` | `{ trackIds, currentIndex }`. |
| `insert(trackIds, at)` | `at`: `"end"`, `"next"` (right after the playing track) or a queue index to insert before. |
| `remove(items)` | `items`: `{ index, trackId }[]`. |
| `move(index, trackId, to)` | Moves one item so that it ends up at index `to`. |
| `playAt(index, trackId)` | Plays queue item `index`. |
| `clear()` | |
| `upcoming(count?)` | `{ index, trackId }[]`: what plays after the current track if nothing changes, in the order the playback mode will play it (default 50, at most 1000). Shuffle's order is decided in advance and drawn again whenever the queue changes; repeat-all wraps around once; repeat-one lists what Next would play. `index` works with `playAt`. |

The queue can change between your `get()` and your edit (the user drags items, a scan removes tracks). So `remove`, `move` and `playAt` take the **track id you expect** at each index, and reject without changing anything when it doesn't match ("queue item 3 is track 812, not 640 (the queue changed)"). Read the queue again and retry.

## pulsar.settings

The module's settings: the values of its manifest fields (falling back to their `default`) plus any other keys it stores for itself.

| Method | |
|---|---|
| `get(key)` | The value, or `null` when it isn't set and has no default. |
| `getAll()` | Every value, as an object. |
| `set(key, value)` | Stores any JSON value; resolves to the stored value. A declared field is checked against its type (wrong types are rejected, numbers clamped to `min`/`max`, choices must be one of the options). `null` restores the default. |
| `onChange(handler)` | `handler(key, value)` runs when a setting changes, from the Settings page or `set`. Returns an unsubscribe function. |

Settings are stored in `settings.json` in the module's data folder.

## pulsar.data

The module's own folder for files: `<data dir>/Pulsar/module-data/<id>/` (`%APPDATA%\Pulsar\module-data\<id>` on Windows, `~/.local/share/Pulsar/module-data/<id>` on Linux). It survives updates and removal of the module folder. Paths are **relative** (`"listens.jsonl"`, `"cache/covers.json"`); `..`, absolute paths and drive letters are rejected. Missing folders are created on write.

| Method | |
|---|---|
| `folder()` | The folder's absolute path (for showing to the user). |
| `readText(path)` | The file's text, or `null` when it doesn't exist. |
| `writeText(path, text)` | Replaces the file in one step (written to a temporary file, then renamed), so a crash never leaves half a file. |
| `appendText(path, text)` | Appends (creates the file if needed). Good for logs. |
| `readJson(path)` / `writeJson(path, value)` | The same with `JSON.parse` / `JSON.stringify` (pretty-printed). |
| `list(path?)` | `{ name, isFolder, size, modified }[]` for a folder ("" or omitted = the data folder). |
| `remove(path)` | Deletes a file or an **empty** folder; resolves `false` when it didn't exist. |
| `fileUrl(path)` | A URL for a file in the data folder, usable with `import()` (e.g. a script the user wrote, such as a Now Playing custom view), `<img src>` or `fetch`. Add a `?v=<modified>` query after the file changes so the WebView doesn't reuse an old copy. |

Files are limited to 64 MB. Writes are logged with the module's id.

## pulsar.events

`pulsar.events.on(event, handler)` subscribes; it returns an unsubscribe function. Handlers are called with one payload object. A handler that throws is reported (status bar and console) and doesn't affect other handlers.

| Event | Payload | When |
|---|---|---|
| `playback.track_changed` | `{ trackId, previousTrackId, queueIndex }` | The current track changed (`trackId` is null when there is none). |
| `playback.state_changed` | `PlaybackState` | Play/pause/stop, volume, mute, mode, track or device changes. |
| `playback.position` | `{ trackId, positionMs, durationMs, sampledAt }` | About 4× a second while playing, and after seeks. |
| `playback.track_finished` | `{ trackId, playedMs, durationMs, reason }` | A track stopped being the playing track. `playedMs` is audible time actually heard: pauses don't count and seeking doesn't add the skipped part. `reason`: `"ended"` (played to its end), `"skipped"` (Next, Previous or another track started), `"stopped"` (Stop, or the track left the library). |
| `queue.changed` | `{ trackIds, currentIndex }` | Any queue edit. |
| `library.tracks_changed` | `{ trackIds }` | Tracks were added or re-read (scans stream them in batches; tag writes). |
| `library.tracks_removed` | `{ trackIds }` | A scan removed tracks whose files are gone. |
| `library.tracks_moved` | `{ trackIds, moves: { trackId, oldPath, newPath }[] }` | A scan found files at a new path, or `moveFiles` moved them. The tracks keep their ids and tags; `library.tracks_changed` follows with the new summaries. Update anything you stored by path. |
| `library.reset` | `{}` | Force rescan or database rebuild: every track id is gone. Drop anything keyed by track id. |
| `scan.started` | `{}` | A library scan started. |
| `scan.finished` | `{ added, updated, removed, moved, skipped, warnings }` | A scan finished. |
| `favorites.changed` | `{ added, removed }` | Tracks became or stopped being favorites, from any cause (stars, tag writes, scans, a new favorites tag). |
| `jobs.changed` | `JobInfo` | One of **this module's** jobs progressed or ended. |
| `library.selection_changed` | `{ trackIds, source }` | What `ui.getSelection()` returns changed (selection, playlist or view; sent at most every 120 ms). |
| `playlists.changed` **(0.5)** | `{}` | What `playlists.list()` returns may have changed: a playlist or folder was added, renamed, moved, converted or deleted, the playlist folder was re-read, or another one was chosen. Not sent when only a playlist's tracks change. |

For scrobbling-style rules, use `playback.track_finished`: e.g. "counts when `playedMs` ≥ half of `durationMs` or ≥ 4 minutes" (the Listen Log example).

`queue.changed` also covers a new shuffle order, and `playback.state_changed` a new playback mode: re-read `queue.upcoming` after either.

## pulsar.jobs

Work that takes longer than a call should runs in Pulsar's backend as a **job**: the call that starts it (e.g. `library.findLeftoverFiles()`) returns a `Job` handle at once. A job keeps running when the view that started it closes, and is cancelled when the module is turned off. Later versions use jobs for batch tag saves and sync.

```ts
interface Job<T> {
  id: number;
  info(): JobInfo;                         // the latest state
  onProgress(handler: (info: JobInfo) => void): () => void;
  cancel(): Promise<boolean>;              // false when it had already ended
  done: Promise<T>;                        // the result; rejects with the job's error,
}                                          //   or an Error named "AbortError" when cancelled

interface JobInfo {
  id: number; kind: string; label: string;
  state: "running" | "finished" | "failed" | "cancelled";
  done: number; total: number | null;      // steps done, and the total when known
  message: string | null;                  // the step in progress
  result: unknown; error: string | null;
  startedAt: number; finishedAt: number | null;   // Unix ms
}
```

| Method | |
|---|---|
| `pulsar.jobs.list()` | `JobInfo[]`: this module's running and recently finished jobs. |
| `pulsar.jobs.get(jobId)` | A `Job` handle for a job started earlier, e.g. by a view that has since closed. |

```js
const job = await pulsar.library.findLeftoverFiles();
job.onProgress((info) => status.textContent = `${info.done} folders searched`);
const { files } = await job.done;
```

## pulsar.playlists

| Method | |
|---|---|
| `getTrackIds(playlistId)` | `number[]`: a playlist's tracks in order (an auto-playlist's last result); entries whose file isn't in the library are left out. |
| `list()` | `{ id, name, kind, folder }[]`: every playlist (not folders) in sidebar order; `kind` is `"manual"` or `"auto"`, `folder` the sidebar folders as `"A/B"` (`""` at the top). |

## pulsar.images

Images in Pulsar's artwork cache (see [Pictures](#pictures)).

| Method | |
|---|---|
| `import(data)` | `ImageInfo`: copies an image (`Blob`, `File`, `ArrayBuffer`, `Uint8Array`: a pasted or dropped file) into the cache. JPEG and PNG are kept as they are; WebP, GIF and BMP become PNG, so every imported image can be embedded. At most 32 MB. |
| `get(image)` | `ImageInfo`, or null for an unknown name (e.g. from a drag-and-drop between views). |
| `resize(image, { maxSize, quality? })` | `ImageInfo` of a copy fitted into `maxSize` px as JPEG (`quality` default 90); the image itself when it already fits. |

`ImageInfo`: `{ image, url, mime, width, height, bytes }`.

## pulsar.export

Copies of library tracks in folders outside the library ([Sync](sync.md)). A module writes only under **destination roots**, folders the user picked in a folder dialog, and only deletes files it wrote there.

| Method | |
|---|---|
| `pickRoot({ title? })` | `{ id, path, available }`, or null when cancelled: the user picks a folder, which becomes one of this module's roots (kept in the config, up to 32). Refused inside or around a watched folder, Pulsar's data folder or the playlist folder. |
| `roots()` | This module's roots; `available` is false when the folder is missing (an unplugged drive). |
| `forgetRoot(rootId)` | Stop writing there; the files stay. |
| `presets()` | `{ id, label, extension, encoder }[]`: `copy`, `mp3-v0`, `mp3-v2`, `mp3-320`, `aac-256`, `aac-128`, `opus-160`, `opus-96`. |
| `encoders()` | The encoders a custom format can use: `{ id, label, extension, encoder, modes: { mode, label, min, max, step, default, unit }[], sampleRates }[]` (`mp3`, `aac`, `opus`, `vorbis`, `flac`, `alac`). |
| `formatInfo(format)` | For a custom format `{ encoder, mode, value, sampleRate?, channels? }`: `{ extension, encoder, kbps, command }`, the command for showing it read-only. Rejects when a field isn't allowed. A recipe uses one with `format: "custom", custom: { … }`; arguments are always built by Pulsar from these checked fields. |
| `checkFfmpeg(path)` | `{ version, encoders }` for the ffmpeg at `path`, with each encoder's ffmpeg name (`libmp3lame`, `aac`, `libopus`, `libvorbis`, `flac`, `alac`) and whether it exists (only a file named `ffmpeg`/`ffmpeg.exe` is run). |
| `plan(request)` | `SyncPlan`: what a sync would do, writing nothing (see below). |
| `sync(request, { allowRemovals?, ffmpeg?, threads?, name? })` | A [job](#pulsarjobs) doing it; result `{ written, removed, removalsSkipped, kept, failed, cancelled }`. `threads` 0 = CPU cores − 1. Removals happen only with `allowRemovals`. |

A **request** is `{ rootId, profileId, items, playlists?, playlistPrefix?, playlistCut? }`:

- `items`: `{ trackId, path, recipe }[]`. `path` is relative to the root with `/`, **without extension** (it comes from the format). Every part is checked: no `..` or absolute paths, nothing Windows/FAT/exFAT refuses (`<>:"|?*`, trailing dots or spaces, `CON`…), at most 255 characters per part and 260 for the whole path. `recipe`: `{ format?, tags?, lyrics?, artwork? }`: a preset id (default `copy`), fields to change on the copy (as [`writeTags`](#writing-standard-fields)), keep lyrics (default true), artwork `{ mode: "keep" | "strip" }` or `{ mode: "resize", maxSize, quality }`.
- `playlists`: `{ path, title, trackIds }[]`, written as `<path>.m3u8` with the paths of those tracks (among `items`) relative to it.
- `playlistPrefix` (additive): put before each playlist entry, for a player that needs its own paths. Each entry is then the prefix plus the track's path from the root (not from the playlist), joined with `/`, or `\` if the prefix only uses that; a trailing separator is dropped. Refused if it holds a line break or control character. Empty or left out: relative entries.
- `playlistCut` **(0.5)**: with a prefix, leave out this many folders from the front of each track's path before the prefix is put on (`Top/Album/01 Title.mp3` with 1: prefix + `Album/01 Title.mp3`). The file name always stays. Ignored without a prefix. Default 0.
- `profileId` names the owner: several profiles may share a root, each managing only the files it wrote.

**Reconcile.** `.pulsar-sync/state.json` in the root records each file a profile wrote (source path, size and modification time; a hash of the recipe; the copy's size and time). The plan compares the request with it: `add` (new), `update` (source or recipe changed, missing or changed at the destination), `unchanged`, `remove` (files of this profile no longer requested), and `conflicts`: items not written because two land on one path (letter case ignored), a file Pulsar didn't write (or another profile's) is in the way, the path is too long or invalid, or the source is gone. `firstSync` is true when the profile never wrote there; `bytes` estimates what is written; `playlistExample` is the first entry of the first playlist that has any, as it will be written. A removal deletes only a file still exactly as written (else it is left and reported in `kept`), then empty folders up to the root.

**Making a copy**: copied, or converted with ffmpeg (`-map 0:a:0 -map_metadata 0` plus the preset's encoder arguments; MP3 as ID3v2.3), under a temporary name `.<name>.pulsar-part1.<ext>`; then lyrics and pictures from the source (after a conversion), the recipe's lyrics/artwork/tag changes, each as a checked edit (the copy is edited into a second file and read back, the audio compared); finally renamed into place. The state file is saved every 20 files, so an interrupted sync resumes.

## pulsar.files

Files the user chooses in the system's file dialog (for import and export). A module never passes a path: Pulsar shows the dialog and reads or writes only the file picked.

| Method | |
|---|---|
| `openText({ title?, filters? })` | `{ name, path, text }`, or null when cancelled. UTF-8 (a BOM is dropped); a file that isn't valid UTF-8 is read as Latin-1. At most 16 MB. |
| `saveText(text, { title?, defaultName?, filters? })` | Writes `text` as UTF-8 where the user chose; resolves to the path, or null when cancelled. Music file names are refused. |
| `openImage({ title? })` | An image (JPEG, PNG, WebP, GIF, BMP; at most 32 MB) imported like `images.import`: `ImageInfo` plus its file `name`, or null when cancelled. |

`filters`: `[{ name: "Lyrics (LRC)", extensions: ["lrc", "txt"] }]`. Each read and write is logged with the module's id.

## pulsar.ui

Every `register…` method returns an unregister function; registrations are also removed automatically when the module is turned off.

### Mounting content

Views, panels and settings pages are drawn by a **mount function**:

```ts
type Mount = (element: HTMLElement) => void | (() => void);
```

Pulsar calls it with an empty `<div>` it owns; draw into it with the DOM (or any framework you bundle with the module). Return a cleanup function to stop timers or listeners when the element goes away (the module is turned off or reloaded). If the mount function throws, the area shows "This module stopped working" with the error, and the rest of Pulsar keeps working.

- **Styling:** your content is part of Pulsar's page. Use the stable module kit classes (`pulsar-button`, `pulsar-select`, `pulsar-table`, `pulsar-tabs`…) for controls that match Pulsar, prefix your own class names (`np-…`), and use Pulsar's theme variables so the module follows the theme and accent color. Both are listed in [Module styling](styling.md).
- **Images:** URLs from `library.getArtwork` work in `<img>` and CSS. Files inside your module folder can be loaded with `new URL("./image.png", import.meta.url)`, and files in the data folder with `pulsar.data.fileUrl(path)`.
- **Imports:** relative imports between your module's files (`import { css } from "./style.js"`) work; they are served from your module folder only.

### registerView(view)

Adds a top-level view to the nav bar. The view replaces the left sidebar and main panel when selected, like the Library and Playlists.

| Option | |
|---|---|
| `id` | Unique within the module (used by `openView`). |
| `label` | Nav-bar tooltip. |
| `icon` | SVG markup for the nav-bar button: a 24×24 `viewBox`, drawn with `currentColor`. A puzzle piece when omitted. |
| `main` | Mount for the main panel. |
| `sidebar` | Mount for the left sidebar; a plain header with the label when omitted. `false`: no left sidebar; the main panel takes its space. |
| `right` | Mount for the right sidebar; the play queue when omitted. `false`: no right sidebar. |

The view is placed in the nav bar where the user puts the module (Settings → General → Modules); several views of one module stay together, in registration order. Views stay mounted after their first visit (hidden while another view is shown), so their state survives switching.

### registerPanel(panel)

`{ id, label, mount }`. Adds a tab beside **Queue** at the top of the shared right sidebar (the one Library and Playlists use). Panels stay mounted while another tab is shown.

### registerMenu(menu, contribute)

Adds items to Pulsar's right-click menus. `contribute(context)` is called each time the menu opens and returns the items to add (an empty array for none). Items from modules appear below a divider, after Pulsar's own items.

| `menu` | Where | `context` |
|---|---|---|
| `"tracks"` | Track menus in the Library views and playlists, and menus modules open with `showTrackMenu` | `{ trackIds, source }`, `source` = `"library"`, `"playlist:<id>"` or `"module:<id>"` |
| `"album"` | Album and disc headers in the Albums view (with the track items) | `{ trackIds, album, albumArtist }` |
| `"queue"` | Queue items | `{ indices, trackIds }` |
| `"playlist"` | Playlists and folders in the Playlists sidebar | `{ playlistId, kind: "manual" \| "auto" \| "folder", name }` |

```ts
interface MenuItem {
  label: string;
  action?: () => void | Promise<void>;
  disabled?: boolean;
  checked?: boolean;    // shows a check state
  danger?: boolean;     // red, for destructive actions
  separator?: boolean;  // divider above this item
  submenu?: MenuItem[];
}
```

Keep `contribute` fast and synchronous (it runs while the menu opens); do the work in `action`. A `contribute` that throws only drops your items; an `action` that throws or rejects is reported in the status bar.

### registerSettingsPage(mount)

Draws extra content in the module's Settings group, below the fields declared in `module.toml` (for anything they can't express, e.g. a "Clear history" button). A module with a settings page or declared fields gets a Settings group; one with neither doesn't.

### registerShortcut(keys, run)

`keys` like `"Ctrl+Shift+L"`, `"Alt+K"`, `"F7"` (modifiers `Ctrl`, `Alt`, `Shift`; `Cmd` counts as Ctrl). Shortcuts work while Pulsar has focus and no text box is focused. To avoid firing while the user types, a shortcut must use **Ctrl or Alt**, or be **F1–F12**. Throws when the combination is Pulsar's own (Ctrl+F, Ctrl+M, Ctrl+S, Ctrl+A, Ctrl+, , Ctrl+arrows, copy/paste/undo…) or another module's; first come, first served.

### Other UI methods

| Method | |
|---|---|
| `showNotice(text)` | A short message in the status bar (a few seconds). |
| `openView(viewId)` | Switch to one of this module's views. |
| `openSettings()` | Open this module's Settings group. |
| `showTrackMenu(trackIds, event, extra?)` | Opens Pulsar's own track menu (Play, Play next, Add to queue, favorites, Add to playlist ▸ and other modules' items) at the mouse position of `event` (anything with `clientX`/`clientY`). Use it from `contextmenu` listeners so your lists behave like Pulsar's. `extra`: your own [menu items](#registermenumenu-contribute), above the track items. |
| `showMenu(items, event)` | Opens a menu of your own items at the mouse position of `event`. Items are as for `registerMenu`, submenus included. |
| `revealTracks(trackIds)` | Switches to the Library, clears its search and sidebar filter, selects the tracks and scrolls to the first. |
| `getSelection()` | `{ trackIds, source }`: the tracks selected in the Playlists view while it is shown (`source` `"playlist:<id>"`), else in the Library (`"library"`, in library order). While a module view is shown, the last of the two counts. |

## Other members

| Member | |
|---|---|
| `pulsar.apiVersion` | `1`. |
| `pulsar.pulsarVersion` | Pulsar's version, e.g. `"0.5.0"`. |
| `pulsar.module` | `{ id, name, version, folder }` from the manifest (`folder` = the module folder's absolute path). |
| `pulsar.log.info/warn/error(...)` | `console` output prefixed with `[module <id>]`. |

## Errors and safety

- Modules run with **full trust**, like VS Code extensions or foobar2000 components: they run inside Pulsar's window, and the user is warned once before turning on the first module. There are no permission prompts, apart from the confirmation before `moveFiles` and `importFiles`.
- What a module can change is limited to the API: it can't delete music files in the library, read files outside the library, its own folders, files the user picks in a dialog and destination roots, move a file out of its watched folder, run Force rescan or reset the database. Tag writes (custom and standard fields, lyrics and pictures) always go through the safe-write protocol. The only other files it can write are folder images next to library tracks (`saveFolderImage`; a replaced image goes to the recycle bin), text files the user picks, and copies under destination folders the user picked (`export`), where it deletes only files it wrote. Moving library files and importing files into the library (`moveFiles`, `importFiles`) are the one place Pulsar asks the user itself, for every run; this stops a buggy module rather than a hostile one.
- Every API call is logged with the module's id (debug level), every write at info level, and every write to a music file is added to the session log with the module's name.
- Pulsar's window has a content security policy, which applies to modules too. A module can load scripts, images and other files from its own folder and data folder, use `<style>` elements and `style` attributes, and show `data:` and `blob:` images. It can't use inline event handlers (`onclick="…"` in markup; use `addEventListener`), `eval` or `new Function`, scripts from `data:` or `blob:` URLs, or anything from the network.
- Tags, lyrics, file names and playlist names come from files people download. Show them with `textContent`, never by building `innerHTML` from them. A field can have any name, including `__proto__` or `constructor`, so use a `Map` when field names are the keys.
- Pulsar wraps every place it calls module code (mounts, menus, shortcuts, event handlers, settings listeners): a module that throws shows an error in its own area or the status bar instead of breaking the app. Errors thrown from your own DOM listeners and timers are outside that protection; catch them yourself.

## Stability

API 1 is stable: methods, events and fields documented here may gain optional fields and new members, but won't be renamed or removed without a new API version (a module declaring `api = 1` keeps working). The neutral tag ids never change. Everything not documented here, including Pulsar's internal commands and CSS class names, may change in any release.

Not in API 1 yet: separate windows for modules, changing volume/mode, playlist editing, and network access (e.g. online cover lookups).

## Building modules with TypeScript

A module is plain JavaScript in the end, but larger modules are easier to write in TypeScript and bundle into one file. Pulsar's official modules are built this way (`modules/<id>/` in the repository):

```
modules/<id>/module.toml     the manifest (copied as-is)
modules/<id>/src/main.ts     the entry point; imports are bundled
modules/<id>/assets/         optional, copied as-is
modules/shared/              helpers shared by the official modules
```

- `npm run build:modules` bundles each one with esbuild into `build/modules/<id>/main.js` (ES module, ES2022); `npm run watch:modules` rebuilds on change. `npm run build` also type-checks them (`tsc -p modules`) and the installer bundles `build/modules` as the read-only official modules folder. Debug builds read `build/modules` directly, so after a rebuild **Reload modules** picks up the change without restarting.
- Types come from `pulsar.d.ts`: `modules/tsconfig.json` maps `import type { Pulsar } from "pulsar"` to it. For your own module, copy `pulsar.d.ts` next to it and do the same, or use JSDoc (`/** @param {import("./pulsar").Pulsar} pulsar */`) in plain JavaScript.
- Any bundler that outputs one ES module works the same way; the result is installed like any other module.
