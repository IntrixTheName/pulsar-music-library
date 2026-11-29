import { useEffect, type CSSProperties } from "react";
import { loadDevices, setOutputDevice, setReplayGain } from "../../hooks/useSettings";
import { useSettingsStore } from "../../store/settingsStore";
import type { ReplayGainConfig, ReplayGainMode } from "../../types";
import { HelpArea } from "./Help";

const HELP = {
  device: {
    title: "Output device",
    body: "The sound card or headphones Pulsar plays through. \"System default\" follows the device chosen in your operating system. If the chosen device isn't connected, it stays selected (marked \"not connected\") and Pulsar plays through the system default instead; the chosen device is used again the next time Pulsar opens the audio output, e.g. on the next start.",
  },
  mode: {
    title: "ReplayGain",
    // Previous tip, kept until the new wording is approved:
    // body: "Plays tracks at a similar loudness using the ReplayGain values stored in their tags (by a tagger such as foobar2000, MusicBee or mp3tag; Pulsar doesn't analyze files itself). Track uses each track's own gain. Album keeps the loudness differences within an album. Auto uses album gain only when the whole queue is one album, and track gain otherwise, so a playlist across albums stays level. Off plays files as they are. Opus files' R128 gain tags are used too.",
    body: "Plays tracks at a similar loudness using the ReplayGain values stored in their tags. Track uses each track's own gain. Album keeps the loudness differences within an album. Auto uses album gain only when the whole queue is one album, and track gain otherwise, so a playlist across albums stays level. Off plays files as they are. Opus files' R128 gain tags are used too.",
  },
  preamp: {
    title: "Pre-amp",
    // Previous tip, kept until the new wording is approved:
    // body: "Added to the ReplayGain value of every tagged track. ReplayGain levels tracks to a fairly quiet reference (89 dB), so +3 to +6 dB is common to make leveled music as loud as unleveled music.",
    body: "Raises or lowers the volume of every track that has ReplayGain tags. Leveled music is fairly quiet, so +3 to +6 dB is common.",
  },
  untagged: {
    title: "Gain for untagged tracks",
    body: "Applied to tracks without ReplayGain tags, so they don't sound much louder than leveled ones. Something around -6 dB matches typical modern music.",
  },
  clipping: {
    title: "Prevent clipping",
    // Previous tip, kept until the new wording is approved:
    // body: "When raising the volume would push a track past full scale, Pulsar lowers the gain using the track's peak tag so it doesn't distort. Tracks without a peak tag are limited sample by sample instead.",
    body: "Keeps tracks from distorting when ReplayGain makes them louder.",
  },
};

const MODES: { id: ReplayGainMode; label: string }[] = [
  { id: "off", label: "Off" },
  { id: "track", label: "Track" },
  { id: "album", label: "Album" },
  { id: "auto", label: "Auto" },
];

const DEFAULT_REPLAYGAIN: ReplayGainConfig = {
  mode: "auto",
  preamp_db: 0,
  untagged_db: 0,
  prevent_clipping: true,
};

function formatDb(db: number): string {
  return `${db > 0 ? "+" : db < 0 ? "−" : ""}${Math.abs(db).toFixed(1)} dB`;
}

function DbSlider({
  label,
  value,
  disabled,
  onChange,
}: {
  label: string;
  value: number;
  disabled: boolean;
  onChange: (db: number) => void;
}) {
  const fill = ((value + 15) / 30) * 100;
  return (
    <div className="db-slider">
      <input
        type="range"
        className="slider"
        min={-15}
        max={15}
        step={0.5}
        value={value}
        disabled={disabled}
        aria-label={label}
        style={{ "--fill": `${fill}%` } as CSSProperties}
        onChange={(e) => onChange(Number(e.currentTarget.value))}
        onDoubleClick={() => onChange(0)}
      />
      <span className="db-slider-value">{formatDb(value)}</span>
    </div>
  );
}

/** Settings → General → Playback: audio output and ReplayGain. */
export function PlaybackSettings() {
  const current = useSettingsStore((s) => s.config?.playback.output_device ?? "");
  const devices = useSettingsStore((s) => s.devices);
  const rg = useSettingsStore((s) => s.config?.playback.replaygain ?? DEFAULT_REPLAYGAIN);
  const off = rg.mode === "off";

  useEffect(() => {
    void loadDevices();
  }, []);

  const options = current && !devices.includes(current) ? [current, ...devices] : devices;

  return (
    <>
      <section className="settings-section">
        <h3>Audio output</h3>
        <HelpArea topic={HELP.device} className="settings-row">
          <span className="settings-label">Output device</span>
          <select value={current} onChange={(e) => void setOutputDevice(e.currentTarget.value)}>
            <option value="">System default</option>
            {options.map((d) => (
              <option key={d} value={d}>
                {d}
                {!devices.includes(d) ? " (not connected)" : ""}
              </option>
            ))}
          </select>
        </HelpArea>
      </section>

      <section className="settings-section">
        <h3>Volume leveling (ReplayGain)</h3>
        <HelpArea topic={HELP.mode} className="settings-row">
          <span className="settings-label">Mode</span>
          <div className="segmented" role="radiogroup" aria-label="ReplayGain mode">
            {MODES.map((m) => (
              <button
                key={m.id}
                role="radio"
                aria-checked={rg.mode === m.id}
                className={rg.mode === m.id ? "is-active" : undefined}
                onClick={() => setReplayGain({ mode: m.id })}
              >
                {m.label}
              </button>
            ))}
          </div>
        </HelpArea>
        <HelpArea topic={HELP.preamp} className="settings-row">
          <span className="settings-label">Pre-amp</span>
          <DbSlider
            label="Pre-amp"
            value={rg.preamp_db}
            disabled={off}
            onChange={(preamp_db) => setReplayGain({ preamp_db })}
          />
        </HelpArea>
        <HelpArea topic={HELP.untagged} className="settings-row">
          <span className="settings-label">Untagged tracks</span>
          <DbSlider
            label="Gain for untagged tracks"
            value={rg.untagged_db}
            disabled={off}
            onChange={(untagged_db) => setReplayGain({ untagged_db })}
          />
        </HelpArea>
        <HelpArea topic={HELP.clipping} className="settings-row">
          <span className="settings-label">Clipping</span>
          <label className="settings-check">
            <input
              type="checkbox"
              checked={rg.prevent_clipping}
              disabled={off}
              onChange={(e) => setReplayGain({ prevent_clipping: e.currentTarget.checked })}
            />
            Prevent clipping
          </label>
        </HelpArea>
        <p className="settings-hint settings-footnote">
          Changes apply to the playing track within half a second. Double-click a slider to reset it
          to 0 dB.
        </p>
      </section>
    </>
  );
}
