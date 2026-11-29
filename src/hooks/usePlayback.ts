import { useEffect } from "react";
import { api, errorMessage, on, subscribeAll } from "../ipc";
import { usePlaybackStore } from "../store/playbackStore";
import type { PlaybackMode } from "../types";

function report(e: unknown) {
  usePlaybackStore.getState().setError({ trackId: null, message: errorMessage(e) });
}

/** Run an IPC call, routing failures to the status bar. */
function run(p: Promise<unknown>) {
  p.catch(report);
}

/** Load initial playback/queue state and subscribe to engine events. */
export function usePlaybackBootstrap() {
  useEffect(() => {
    const store = usePlaybackStore.getState;
    const unsubscribe = subscribeAll([
      on("playback:state", (s) => store().setSnapshot(s)),
      on("playback:position", (p) => store().setPosition(p)),
      on("playback:error", (e) => store().setError(e)),
      on("queue:changed", (q) => store().setQueue(q)),
    ]);
    api.playback.getState().then((s) => store().setSnapshot(s), report);
    api.queue.get().then((q) => store().setQueue(q), report);
    return unsubscribe;
  }, []);
}

const MODE_CYCLE: PlaybackMode[] = ["sequential", "repeat_all", "repeat_one", "shuffle"];

export const MODE_LABELS: Record<PlaybackMode, string> = {
  sequential: "Sequential",
  repeat_all: "Repeat all",
  repeat_one: "Repeat one",
  shuffle: "Shuffle",
};

export const playback = {
  toggle: () => run(api.playback.toggle()),
  play: () => run(api.playback.play()),
  pause: () => run(api.playback.pause()),
  stop: () => run(api.playback.stop()),
  next: () => run(api.playback.next()),
  previous: () => run(api.playback.previous()),

  seek: (ms: number) => {
    usePlaybackStore.getState().patchSnapshot({ positionMs: ms });
    run(api.playback.seek(ms));
  },

  setVolume: (volume: number) => {
    const v = Math.min(1, Math.max(0, volume));
    usePlaybackStore.getState().patchSnapshot({ volume: v });
    run(api.playback.setVolume(v));
  },

  nudgeVolume: (delta: number) => {
    playback.setVolume(usePlaybackStore.getState().snapshot.volume + delta);
  },

  toggleMute: () => {
    const muted = !usePlaybackStore.getState().snapshot.muted;
    usePlaybackStore.getState().patchSnapshot({ muted });
    run(api.playback.setMuted(muted));
  },

  cycleMode: () => {
    const current = usePlaybackStore.getState().snapshot.mode;
    const next = MODE_CYCLE[(MODE_CYCLE.indexOf(current) + 1) % MODE_CYCLE.length];
    usePlaybackStore.getState().patchSnapshot({ mode: next });
    run(api.playback.setMode(next));
  },

  playQueueIndex: (index: number) => run(api.queue.playIndex(index)),
  removeFromQueue: (indices: number[]) => run(api.queue.remove(indices)),
  moveInQueue: (indices: number[], to: number) => run(api.queue.move(indices, to)),
  insertIntoQueue: (ids: number[], index: number) => run(api.queue.insertAt(ids, index)),
  appendToQueue: (ids: number[]) => run(api.queue.append(ids)),
  clearQueue: () => run(api.queue.clear()),
};
