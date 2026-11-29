# Playback

Playback controls live in the **transport bar** at the bottom of the window, and the **play queue** in the right sidebar. Both stay available in every module (Settings replaces the queue with its help panel while it is open).

## The transport bar

From left to right:

| Control | What it does |
|---|---|
| Now playing | The current track's artwork (a music note when it has none), its title, then artist — album. |
| ⏮ Previous | Within the first 3 seconds of a track: go to the previous queue item. Later: restart the current track. |
| ⏹ Stop | Stop playback. |
| ▶ / ⏸ Play/Pause | Toggle playback. |
| ⏭ Next | Go to the next queue item (according to the playback mode). |
| Seek bar | Shows the position; drag (or use the arrow keys on it) to seek. The jump happens when you let go. |
| Mode button | Cycles Sequential → Repeat all → Repeat one → Shuffle. It is highlighted when not Sequential. |
| Speaker button | Mute / unmute. |
| Volume slider | Volume. Moving it while muted unmutes. |

Volume, mute and the playback mode are remembered between sessions. The volume slider follows a perceptual curve (the output level is the slider position squared), so the lower half of the slider gives fine control at low volumes. Muting keeps the volume setting.

## Playback modes

| Mode | At the end of a track | Next / Previous buttons |
|---|---|---|
| **Sequential** | Plays the next item; stops after the last | Next on the last item stops playback; Previous on the first item restarts it |
| **Repeat all** | Plays the next item; after the last, starts over from the first | Wrap around in both directions |
| **Repeat one** | Plays the same track again | Next moves to the next item (after the last: the first); Previous to the previous item |
| **Shuffle** | Plays the items in a random order, each once per round; once every item has played, a new round starts | Next plays the next item of the shuffled order; Previous walks back through the tracks played so far |

The shuffle order is decided in advance, so it can be shown before it plays (the [Now Playing](../modules/now-playing.md) module's Queue and Jukebox views do). Any edit to the queue draws a new order and starts a new round. Double-clicking a queue item moves it to the current place in the order: the items between still play in this round, and the ones already played don't repeat.

## Gapless playback

Pulsar starts decoding the next track before the current one ends and plays them back to back with no gap. The "now playing" display switches exactly when the new track becomes audible.

## ReplayGain

ReplayGain plays tracks at a similar loudness. It uses gain values stored in the files' tags, by a tagger (foobar2000, MusicBee, mp3tag, ...) or by Pulsar's own [ReplayGain module](../modules/replaygain.md). Playback itself doesn't analyze files. Configure it in [Settings → General → Playback](../settings/README.md#general--playback).

**Tags read.** `REPLAYGAIN_TRACK_GAIN`, `REPLAYGAIN_TRACK_PEAK`, `REPLAYGAIN_ALBUM_GAIN` and `REPLAYGAIN_ALBUM_PEAK` in any tag format (ID3 `TXXX` frames, Vorbis comments, MP4 `----:com.apple.iTunes:` atoms, APE), in any letter case. For Opus files, `R128_TRACK_GAIN` / `R128_ALBUM_GAIN` are used when there is no ReplayGain tag (converted to the ReplayGain reference level by adding 5 dB). Renaming these tags in Settings → Library → Tags doesn't affect ReplayGain.

**Which gain.** *Track* uses the track gain, *Album* the album gain; either falls back to the other when only one is tagged. *Auto* uses album gain only when the whole queue is two or more tracks of one album (same album artist and album title; for tracks without an album artist, same album title and folder, like the [Albums view](../library/views.md#albums-view)), so an album played on its own keeps its dynamics, and track gain for everything else. Album gain leaves a track off the reference level by the gap between its album and track gains, so tracks from different albums only match when each uses its track gain. The choice is made when a track starts, so changing the queue takes effect from the next track. *Off* leaves the audio untouched.

**Pre-amp.** ReplayGain levels tracks to a fairly quiet reference loudness (89 dB SPL in the original ReplayGain proposal, roughly −18 LUFS), so leveled music is often quieter than unleveled music; a pre-amp of +3 to +6 dB is common to compensate. The pre-amp applies to tagged tracks only; untagged tracks use their own setting.

**How it is applied.** When Pulsar opens a track it computes one factor: 10^((gain + pre-amp) / 20) for tagged tracks, 10^(untagged gain / 20) for untagged ones. The factor is applied to that track's decoded audio, not to the volume slider, so during gapless playback the gain changes exactly at the track boundary and the volume slider keeps working as before.

**Clipping.** With *Prevent clipping* on, a factor that would push the track's peak above full scale (peak × factor > 1) is lowered to 1 / peak. Tracks without a peak tag are limited sample by sample to full scale instead.

**Changing settings while playing** applies to the playing track right away; audio already buffered (up to half a second) still plays at the old level.

## The queue

The right sidebar lists the queue: number, title — artist, and length. The header shows the number of tracks and total length; the ▶ marker shows the current item, and the list scrolls to keep it in view.

**Filling the queue** (from the Library; [playlists](../playlists/README.md#playing) work the same way):

- **Double-click** a track: the queue is *replaced* with everything listed in the Library and playback starts at that track.
- Right-click → **Play** (replace with the selection), **Play next** (insert after the current item), **Add to queue** (append).
- **Drag** tracks onto the queue and drop them where you want them; a blue line shows the spot.

**Working in the queue:**

| Action | Result |
|---|---|
| Click / Ctrl+click / Shift+click | Select items |
| Ctrl+A | Select all |
| Double-click, or Enter | Play that item |
| Drag selected items | Reorder |
| Delete or Backspace | Remove the selected items |
| Right-click | **Play**, **Remove from queue**, **Clear queue** |
| Clear button (header) | Empty the queue |

Removing the item that is playing doesn't stop it; Next then continues from the item that took its place.

**The queue survives restarts.** It is saved as you change it, together with the current item and position. When Pulsar starts again, the queue is restored, paused at the point where you left off (or at the start of the track, if that point can't be reached, e.g. the file was shortened). Tracks that disappear from the library are removed from the queue. Force rescan clears it.

## Media keys and system controls

Pulsar registers with the operating system's media controls: the **Windows media overlay** (System Media Transport Controls) and **MPRIS** on Linux. Keyboard media keys (play/pause, next, previous, stop), headset buttons and desktop media widgets (including seeking, where the system offers it) therefore work even when Pulsar isn't focused, and show the current track.

Hardware volume and mute keys are left to the operating system's mixer.

In-app shortcuts are listed in [Keyboard shortcuts](../reference/keyboard-shortcuts.md).

## Audio output

**Settings → General → Playback → Output device** picks the sound device: "System default", or a specific device. If the chosen device isn't connected, Pulsar plays through the system default instead, and uses the chosen device again the next time it opens the audio output (for example on the next start). If the device in use disappears during playback, Pulsar reopens the output and continues from the same position.

Audio is converted to the device's sample rate and channel layout automatically (mono is sent to all channels; surround files are mixed down to stereo devices).

## Formats

MP3, AAC (M4A/MP4), Ogg Vorbis, Opus, FLAC, WAV and AIFF play.

**Opus** is decoded by a decoder written in Rust and built into Pulsar (`rusty-opus`; no extra library to install). Mono and stereo files play, gaplessly: the encoder's lead-in (pre-skip) and end padding are removed, and seeking starts decoding 80 ms early so the sound is settled at the new position. Surround Opus files (more than two channels) can't be played yet: Pulsar says so and skips to the next track. The header's output gain is applied, as the format requires, and R128 gain tags are used for [ReplayGain](#replaygain).
