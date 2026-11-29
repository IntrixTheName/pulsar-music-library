# Troubleshooting

## Windows warns about the installer ("Windows protected your PC", "Unknown publisher")

Pulsar's releases aren't code signed, so Windows can't name a publisher and SmartScreen warns about the file. Choose **More info → Run anyway**. See [Windows says "Windows protected your PC"](../getting-started/README.md#windows-says-windows-protected-your-pc) for each warning and why it appears, and [Check a download](../getting-started/README.md#check-a-download) to make sure the file is the one on the release page.

## Files are missing from the library

1. Check the extension is supported: `.mp3 .m4a .mp4 .aac .ogg .oga .opus .flac .wav .aif .aiff`.
2. Check the file is inside a watched folder (Settings → Library).
3. Open **Settings → Library → Last scan**: files that could not be read are listed with the reason. The status strip also links there after a scan with problems.
4. Run **Rescan now**. Pulsar notices changes on its own while running, but only a few seconds after the last change in a folder.

## Tracks are still listed after I deleted the files

Pulsar keeps the tracks of a watched folder it can't reach (an unplugged drive or offline network share), so they survive a disconnected drive. Reconnect the drive and rescan, or remove the folder in Settings → Library.

## A tag shows a strange or truncated value

Pulsar shows values exactly as stored in the file. Some tools write broken values (for example a custom field that reads `lbumsort` instead of the value). Check the file in a tag editor; if the file is correct, please report it with the file's tag dump.

## The log says `"…" could not be parsed as a number`

This comes from the tag-reading library when a track or disc number isn't a number, e.g. a track numbered `A1` or a disc called `Disc A` (ID3 allows any text there). It is harmless: Pulsar keeps the value exactly as written, shows it in the Library and uses it as the disc header in the Albums view; see [Built-in fields](../library/tags.md#built-in-fields).

## An album is listed several times in the Albums view

Albums are told apart by **album artist + album title**. Tracks of one album with different (or differently spelled) album artists become separate blocks. Tracks without an album artist are grouped by album title and folder, so the same album spread over several folders without an album artist also splits. Give the tracks the same album artist in a tag editor; see [Albums view](../library/views.md#albums-view).

## A tag doesn't appear in Group by, Sort by or the Tracks view header

- **Group by / Sort by** only list tags whose **Group** / **Sort** box is checked in Settings → Library → Tags and, apart from the common tags pinned at the top, that at least one track has. Lyrics, comments, ReplayGain values, MusicBrainz IDs and URLs are unchecked by default.
- A **Tracks view** column whose Sort box is unchecked is shown but can't be clicked to sort.
- Two keys meaning the same thing (say a misspelled custom field) can be merged by giving them the same name in Settings → Library → Tags.

## My custom tag names are gone

Force rescan resets tag names and Group/Sort switches. Rebuild library carries them over as far as the damaged file can be read, and keeps that file as `library.db.corrupt-<timestamp>`. See [Data storage](data-storage.md).

## A star won't stick ("Couldn't star ...")

Starring writes a tag into the music file ([Favorites](../library/favorites.md)), and Pulsar cancels the write rather than risk the file. The status bar gives the reason:

- **The file is in use by another program**: close the other player or tag editor and try again. (A file Pulsar itself is playing is fine.)
- **The file changed on disk since the last scan**: another program edited it; Pulsar rescans it, then you can star it again.
- **The file is read-only**: clear the read-only attribute (or fix its permissions).
- **The file only has an ID3v1 tag / RIFF INFO tags / no ID3v2 chunk**: those can't hold custom fields. Add an ID3v2 tag with a tag editor first.
- **The tag uses unsynchronisation / an extended header**, or **other tag values would change**: Pulsar can't edit this file's tag without touching other data, so it doesn't. Re-saving the tags with a tag editor usually fixes it.
- **Pulsar is scanning the library**: wait for the scan to finish.

Every failure is also in **Settings → Library → Last scan → Show session log**. The file is left exactly as it was unless the message says otherwise.

## A `.pulsar-tmp` or `.pulsar-bak` file is next to a track

Pulsar was interrupted while writing a favorite (see [How Pulsar writes to your files](../library/favorites.md#how-pulsar-writes-to-your-files)).

- `.pulsar-tmp` is an unfinished copy; the next scan deletes it (or delete it yourself).
- `.pulsar-bak` is the **original** file. Compare it with the file next to it (play both, or check the tags): keep the one you want under the original name and delete the other. Until then, Pulsar won't write to that track again, and the scan report lists the backup.

The [Library Health](../modules/library-health.md) module's **Leftover temporary files** check lists every such file in your watched folders.

## A `.pulsar-part` file is in a sync destination

[Sync](../modules/sync.md) was interrupted while making a copy (`.<name>.pulsar-part1.<ext>`). It is an unfinished copy: the next sync of that track removes it, or delete it yourself.

## Sync lists a file under "Not written"

The reason is shown next to it. "A file Pulsar didn't write is in the way": a file of that name exists in the destination but isn't in Pulsar's list of files it wrote (`.pulsar-sync\state.json`); Pulsar never replaces such files. Move or delete it, or change the path template. "N tracks would be written to this path": two tracks get the same path; add a token such as `{filename}` or `[{disc}-]` to the template.

## An Opus file won't play

Mono and stereo Opus files play. If the status bar says "surround Opus files (more than two channels) can't be played yet", the file has 3–8 channels: the built-in Opus decoder doesn't handle those yet. Convert it to stereo (for example with ffmpeg: `ffmpeg -i in.opus -ac 2 -c:a libopus -b:a 160k out.opus`). Any other message means the file is damaged or not really Opus.

## No sound, or sound from the wrong device

- Check **Settings → General → Playback → Output device**. A device marked "(not connected)" is unavailable; Pulsar uses the system default meanwhile.
- Check the volume slider and mute button in the transport bar, and the system mixer (hardware volume keys control the system, not Pulsar).
- The status strip shows the device in use at the far right, and playback errors in red (click × to dismiss).

## Media keys don't work

Pulsar listens through the operating system's media controls (Windows media overlay; MPRIS on Linux). If another player is also running, the OS may send the keys to it instead. On Linux, MPRIS needs a D-Bus session.

## "Library database damaged", "from a newer Pulsar" or "can't be used right now"

Pulsar couldn't use its database, and the dialog's title says why. **Damaged:** **Rebuild library** moves the damaged file aside (nothing is deleted), carries over what it can and rescans. **From a newer Pulsar:** install that newer version again, or start over for this one. **Can't be used right now:** another program has the file locked, it is read-only or the disk is full; fix that and choose **Try again**. **Not now** closes the dialog in each case. See [If the library database can't be used](data-storage.md#if-the-library-database-cant-be-used).

## A module won't load

Settings → General → Modules shows the reason under the module's name.

- **"module.toml is missing"**: the module's folder must sit directly in the modules folder, with `module.toml` inside it. Extracting a zip by hand often adds an extra folder level (`modules/listen-log/listen-log/module.toml`); move the inner folder up, or use **Install from zip…**, which handles that.
- **Install from zip refuses the zip**: the message says why. "isn't a Pulsar module" means there's no `module.toml` at the top of the zip or inside its one folder; a zip with several modules has to be split. A path that leads outside the module's folder, or a link, is never allowed.
- **An official module looks old or different, with "Replaces official" next to it**: your modules folder holds a module with the same id, which takes the official one's place: usually an official module's zip you installed yourself, or a copy of its folder. Choose **Revert to bundled** next to it to use the official module again.
- **"the manifest id … doesn't match the folder name"**: rename the folder to the module's id (shown in that message).
- **Needs a newer Pulsar**: the module was written for a newer module API or a newer Pulsar; the reason under its name says which. Update Pulsar, or use an older version of the module (official modules: [Modules - Archive]({BASE}/modules-archive)).
- **An error after turning it on** (e.g. "doesn't export an activate(pulsar) function" or a JavaScript error): the module's code failed while starting. Update or fix the module, then choose **Reload modules**.

A module whose view or panel shows **"This module stopped working"** failed while drawing; the rest of Pulsar is unaffected. Turn the module off and on, or Reload modules, to retry. Module errors are also printed to the developer console, with the module's id.

## Settings were reset

If `config.toml` couldn't be read, Pulsar saved it as `config.toml.bak` and started with defaults. See [If config.toml is damaged](data-storage.md#if-configtoml-is-damaged).

## The page says "Pulsar must run in its own window"

You opened the development server address in a web browser. Start the app with `npm run tauri dev` instead.

## Logs

Pulsar logs to the terminal it was started from (`npm run tauri dev`). The default level is `info`; set the environment variable `RUST_LOG` (e.g. `RUST_LOG=debug` or `RUST_LOG=warn`) for more or less detail. Scan problems are also available in Settings → Library → Show session log.
