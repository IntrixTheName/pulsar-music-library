import { useState, type CSSProperties, type ReactNode } from "react";
import { ArtImage } from "../components/ArtImage";
import {
  MuteIcon,
  NextIcon,
  PauseIcon,
  PlayIcon,
  PrevIcon,
  RepeatIcon,
  RepeatOneIcon,
  SequentialIcon,
  ShuffleIcon,
  StopIcon,
  VolumeIcon,
} from "../components/Icons";
import { MODE_LABELS, playback } from "../hooks/usePlayback";
import { useLibraryStore } from "../store/libraryStore";
import { usePlaybackStore } from "../store/playbackStore";
import type { PlaybackMode } from "../types";
import { cx, displayTitle, formatDuration } from "../utils/format";

const MODE_ICONS: Record<PlaybackMode, ReactNode> = {
  sequential: <SequentialIcon />,
  repeat_all: <RepeatIcon />,
  repeat_one: <RepeatOneIcon />,
  shuffle: <ShuffleIcon />,
};

/** Always-visible bottom bar: now playing, transport controls, seek, volume. */
export function TransportBar() {
  const snapshot = usePlaybackStore((s) => s.snapshot);
  const trackId = snapshot.trackId;
  const track = useLibraryStore((s) => (trackId !== null ? s.byId.get(trackId) : undefined));

  const [scrub, setScrub] = useState<number | null>(null);
  const duration = snapshot.durationMs ?? track?.durationMs ?? 0;
  const position = Math.min(scrub ?? snapshot.positionMs, duration || Infinity);
  const isPlaying = snapshot.status === "playing";
  const hasTrack = trackId !== null;

  const commitSeek = () => {
    if (scrub !== null) {
      playback.seek(scrub);
      setScrub(null);
    }
  };

  const progressPct = duration > 0 ? (position / duration) * 100 : 0;
  const volumePct = (snapshot.muted ? 0 : snapshot.volume) * 100;

  return (
    <div className="transport">
      <div className="transport-now">
        <ArtImage name={track?.art} className="art-placeholder" />
        <div className="now-text">
          <div className="now-title" title={track ? displayTitle(track) : undefined}>
            {track ? displayTitle(track) : hasTrack ? "Unknown track" : "Not playing"}
          </div>
          <div className="now-sub">
            {track && [track.artist, track.album].filter(Boolean).join(" — ")}
          </div>
        </div>
      </div>

      <div className="transport-center">
        <div className="transport-buttons">
          <button className="icon-button" title="Previous (Ctrl+←)" aria-label="Previous" onClick={playback.previous}>
            <PrevIcon />
          </button>
          <button className="icon-button" title="Stop" aria-label="Stop" onClick={playback.stop}>
            <StopIcon />
          </button>
          <button
            className="icon-button icon-button--primary"
            title={isPlaying ? "Pause (Space)" : "Play (Space)"}
            aria-label={isPlaying ? "Pause" : "Play"}
            onClick={playback.toggle}
          >
            {isPlaying ? <PauseIcon /> : <PlayIcon />}
          </button>
          <button className="icon-button" title="Next (Ctrl+→)" aria-label="Next" onClick={playback.next}>
            <NextIcon />
          </button>
        </div>

        <div className="seek">
          <span className="seek-time">{formatDuration(hasTrack ? position : null) || "0:00"}</span>
          <input
            type="range"
            className="slider seek-slider"
            min={0}
            max={Math.max(duration, 1)}
            step={1}
            value={hasTrack ? position : 0}
            disabled={!hasTrack || duration <= 0}
            style={{ "--fill": `${progressPct}%` } as CSSProperties}
            aria-label="Seek"
            onChange={(e) => setScrub(Number(e.currentTarget.value))}
            onPointerUp={commitSeek}
            onKeyUp={commitSeek}
            onBlur={commitSeek}
          />
          <span className="seek-time">{formatDuration(hasTrack ? duration : null) || "0:00"}</span>
        </div>
      </div>

      <div className="transport-right">
        <button
          className={cx("icon-button", snapshot.mode !== "sequential" && "is-active")}
          title={`Mode: ${MODE_LABELS[snapshot.mode]}`}
          aria-label={`Playback mode: ${MODE_LABELS[snapshot.mode]}`}
          onClick={playback.cycleMode}
        >
          {MODE_ICONS[snapshot.mode]}
        </button>
        <button
          className="icon-button"
          title={snapshot.muted ? "Unmute (Ctrl+M)" : "Mute (Ctrl+M)"}
          aria-label={snapshot.muted ? "Unmute" : "Mute"}
          onClick={playback.toggleMute}
        >
          {snapshot.muted || snapshot.volume === 0 ? <MuteIcon /> : <VolumeIcon />}
        </button>
        <input
          type="range"
          className="slider volume-slider"
          min={0}
          max={1}
          step={0.01}
          value={snapshot.muted ? 0 : snapshot.volume}
          style={{ "--fill": `${volumePct}%` } as CSSProperties}
          aria-label="Volume"
          title={`Volume ${Math.round(snapshot.volume * 100)}%`}
          onChange={(e) => {
            if (snapshot.muted) playback.toggleMute();
            playback.setVolume(Number(e.currentTarget.value));
          }}
        />
      </div>
    </div>
  );
}
