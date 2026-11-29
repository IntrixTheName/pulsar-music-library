// Playing one track right away without replacing the queue, shared by the Lyrics
// module's "Play it" and Now Playing's album card. `playback.next()` can't do
// this: under shuffle it plays whatever the shuffle order says comes next.

import type { Pulsar } from "pulsar";

/** Play the track where it is in the queue; if it isn't there, insert it after the current item first. */
export async function playTrackNow(pulsar: Pick<Pulsar, "queue">, trackId: number): Promise<void> {
  let index = (await pulsar.queue.get()).trackIds.indexOf(trackId);
  if (index < 0) {
    await pulsar.queue.insert([trackId], "next");
    index = (await pulsar.queue.get()).trackIds.indexOf(trackId);
  }
  await pulsar.queue.playAt(index, trackId);
}
