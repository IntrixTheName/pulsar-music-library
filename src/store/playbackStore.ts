import { create } from "zustand";
import type { PlaybackErrorEvent, PlaybackSnapshot, PositionEvent, QueueSnapshot } from "../types";

interface PlaybackState {
  snapshot: PlaybackSnapshot;
  queue: number[];
  /** Index of the now-playing item in `queue`. */
  queueCurrent: number | null;
  lastError: PlaybackErrorEvent | null;

  setSnapshot: (snapshot: PlaybackSnapshot) => void;
  setPosition: (event: PositionEvent) => void;
  /** Optimistic local update (volume slider, seek bar) before the engine confirms. */
  patchSnapshot: (patch: Partial<PlaybackSnapshot>) => void;
  setQueue: (queue: QueueSnapshot) => void;
  setError: (error: PlaybackErrorEvent | null) => void;
}

export const usePlaybackStore = create<PlaybackState>()((set) => ({
  snapshot: {
    status: "stopped",
    trackId: null,
    queueIndex: null,
    positionMs: 0,
    durationMs: null,
    volume: 0.8,
    muted: false,
    mode: "sequential",
    deviceName: null,
    sampledAt: 0,
  },
  queue: [],
  queueCurrent: null,
  lastError: null,

  setSnapshot: (snapshot) => set({ snapshot, queueCurrent: snapshot.queueIndex }),
  setPosition: (event) =>
    set((state) =>
      event.trackId !== null && event.trackId !== state.snapshot.trackId
        ? state // stale event from before a track change
        : {
            snapshot: {
              ...state.snapshot,
              positionMs: event.positionMs,
              durationMs: event.durationMs ?? state.snapshot.durationMs,
            },
          },
    ),
  patchSnapshot: (patch) => set((state) => ({ snapshot: { ...state.snapshot, ...patch } })),
  setQueue: (queue) => set({ queue: queue.trackIds, queueCurrent: queue.currentIndex }),
  setError: (lastError) => set({ lastError }),
}));
