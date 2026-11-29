# ReplayGain

An official module (ships with Pulsar, off until you turn it on in **Settings → General → Modules**). It measures how loud your tracks and albums are and writes ReplayGain tags, so [playback leveling](../playback/README.md#replaygain) doesn't depend on another tool. It only ever writes tags: the audio never changes.

Measuring changes nothing. It fills a preview of old and new values, and only **Write tags** touches your files.

## Using it

1. Choose the **Tracks**:
   - **Selected tracks**: what is selected in the Library, or in the Playlists view while it is shown. **Measure ReplayGain…** in the track and album menus opens this view with those tracks.
   - **Albums of the selected tracks**: every track of those albums.
   - **Whole library**.
2. **Only tracks missing gain** (on by default) skips tracks that already have what you asked for: a track gain and, with **Album gain** on, an album gain.
3. **Album gain** (on by default) also measures each album as a whole.
4. **Measure**. It runs as a job with progress and **Cancel**. Albums that finished before you cancel stay in the preview.
5. Check the preview, then **Write tags**. The number on the button is how many tracks would change.

## The preview

| Column | Meaning |
|---|---|
| Track | Title, artist and album. |
| Loudness | EBU R128 integrated loudness, in LUFS. |
| True peak | The highest level between samples as well as at them. 1.000 is full scale, and it can be higher. |
| Track gain, Album gain | The value now, and what it becomes. `none → +2.00 dB` is new. A crossed-out value differs from the existing one, which stays unless you overwrite it. A plain value is already right. |

Values within 0.005 dB of each other count as the same, so measuring tagged files again doesn't rewrite them just for a rounding difference.

## Existing values

Without **Overwrite existing values**, a value that differs stays, and only missing tags are filled in. With it on, the new values replace the old ones, and Pulsar asks you to confirm first. Other taggers' results differ slightly from Pulsar's, so overwriting a library that is already tagged changes nearly every file for little benefit.

## How it measures

- **Reference level.** ReplayGain 2.0's −18 LUFS: the gain is −18 minus the track's loudness.
- **Album gain** is measured across every track of the album, as if played in one go, so the loudest parts count for more than an average of the tracks' values would give. It uses Pulsar's own [album grouping](../library/views.md). A whole album is decoded even when only some of its tracks get tags. Only those tracks are written, and any other track of the album keeps what it has.
- **Decoding** uses Pulsar's own decoders, the same as playback, so ffmpeg isn't needed, and anything Pulsar can play can be measured.
- **Mono** files count as dual mono: they play on both speakers, so a mono file measures the same as a stereo file with two identical channels.

## What gets written

| Files | Tags |
|---|---|
| MP3, AAC, FLAC, Ogg Vorbis, WAV, AIFF and others | `REPLAYGAIN_TRACK_GAIN`, `REPLAYGAIN_TRACK_PEAK`, `REPLAYGAIN_ALBUM_GAIN`, `REPLAYGAIN_ALBUM_PEAK`, in the file's own tag format. Gains read like `-6.54 dB`, peaks like `0.987654`. |
| Opus | `R128_TRACK_GAIN` and `R128_ALBUM_GAIN`, as [RFC 7845](https://www.rfc-editor.org/rfc/rfc7845) defines them: whole numbers, in 1/256 dB, against −23 LUFS. There are no peak tags. Replacing a value also removes any `REPLAYGAIN_*` gain tags from the file, since players prefer those. |

Every write uses the same [safe protocol](../library/favorites.md#how-pulsar-writes-to-your-files) as other tag writes, and is noted in the session log with the module's name.

## What it leaves alone

- **Silent tracks, and tracks under 400 ms.** They have no loudness, so they get no track gain, and are listed as *Silent or too short*. They still count as part of their album, and still get its album gain. Because they can never have a track gain, **Only tracks missing gain** keeps finding them.
- **Tracks without an album tag** get a track gain only.
- **An album with a track that can't be measured** (such as a surround Opus file) gets no album gain, because the value would leave that track out. The other tracks still get their track gain, and the reason shows in the table.

It doesn't detect BPM or musical key, and it isn't part of the [Inbox](library-manager.md#inbox): import files first, then measure them like any others.

## Settings

**Settings → ReplayGain**: **Parallel measurements**, how many files are measured at once (0: one less than the number of CPU cores).
