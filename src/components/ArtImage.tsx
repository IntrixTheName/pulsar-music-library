import { useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { MusicNoteIcon } from "./Icons";

/**
 * URL of an artwork cache file (TrackSummary.art). The backend serves the
 * cache through the `art://` protocol, so images never travel over IPC.
 */
export function artUrl(name: string): string {
  return convertFileSrc(name, "art");
}

/** Album artwork, or the music-note placeholder when there is none (or it fails to load). */
export function ArtImage({ name, className }: { name: string | null | undefined; className?: string }) {
  const [failed, setFailed] = useState<string | null>(null);
  if (!name || failed === name) {
    return (
      <div className={className} aria-hidden="true">
        <MusicNoteIcon />
      </div>
    );
  }
  return (
    <div className={className} aria-hidden="true">
      <img
        className="art-image"
        src={artUrl(name)}
        alt=""
        loading="lazy"
        decoding="async"
        draggable={false}
        onError={() => setFailed(name)}
      />
    </div>
  );
}
