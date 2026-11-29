// Listen Log: appends one JSON line per listen to listens.jsonl in the
// module's data folder (Settings › General › Modules shows where that is;
// it is <data dir>/Pulsar/module-data/listen-log/).
//
// A reference for the module API: events, settings and the data folder, with
// no UI of its own. Its settings page is generated from module.toml.

const LOG_FILE = "listens.jsonl";

/** @param {import("../pulsar").Pulsar} pulsar */
export async function activate(pulsar) {
  let settings = await pulsar.settings.getAll();
  pulsar.settings.onChange((key, value) => {
    settings = { ...settings, [key]: value };
  });

  pulsar.events.on("playback.track_finished", async (finished) => {
    if (!counts(finished, settings)) return;
    const [track] = await pulsar.library.getTracks([finished.trackId]);
    if (!track) return; // left the library meanwhile
    const entry = {
      time: new Date().toISOString(),
      trackId: track.id,
      path: track.path,
      title: track.title,
      artist: track.artist,
      album: track.album,
      albumArtist: track.albumArtist,
      durationMs: finished.durationMs,
      playedMs: finished.playedMs,
      reason: finished.reason,
    };
    try {
      await pulsar.data.appendText(LOG_FILE, JSON.stringify(entry) + "\n");
    } catch (e) {
      pulsar.log.error("could not write the listen log", e);
    }
  });

  pulsar.log.info(`logging listens to ${await pulsar.data.folder()}`);
}

/** Whether a finished track counts as a listen under the current settings. */
function counts(finished, settings) {
  if (finished.reason === "skipped" && !settings.count_skips) return false;
  if (finished.reason === "stopped" && !settings.count_skips) return false;
  const duration = finished.durationMs;
  if (duration !== null && duration < settings.min_track_seconds * 1000) return false;
  const byTime = finished.playedMs >= settings.max_seconds * 1000;
  const byShare = duration !== null && finished.playedMs >= (duration * settings.min_percent) / 100;
  return byTime || byShare;
}
