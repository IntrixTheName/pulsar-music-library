import { useEffect, useMemo, useState } from "react";
import { saveFavoritesConfig } from "../../hooks/useFavorites";
import { useSettingsStore } from "../../store/settingsStore";
import type { FavoritesConfig, FavoritesMode, TagDefinition } from "../../types";
import { HelpArea } from "./Help";

const HELP = {
  mode: {
    title: "Favorites tag",
    // Previous tip, kept until the new wording is approved:
    // body: "Which tag marks a track as a favorite. Off: no stars, and Pulsar never writes to your files. Pulsar tag: starring writes FAVORITE = 1 (an ID3 TXXX frame, a Vorbis comment, or an MP4 freeform atom, depending on the file). A tag from my library: use a custom tag you already have, such as MusicBee's LOVE RATING = L. Starring and un-starring write to the music file; each write is checked on a copy before it replaces the original.",
    body: "Which tag marks a track as a favorite. Off shows no stars, Pulsar tag uses Pulsar's own tag, and A tag from my library uses a tag you already have. Starring or un-starring a track saves the change into the music file.",
  },
  custom: {
    title: "Tag from your library",
    // Previous tip, kept until the new wording is approved:
    // body: "A custom tag found in your files, and the value that means \"favorite\" (case-sensitive). Only custom tags are offered: Pulsar never writes standard fields such as Title or Artist. Starring a track replaces the tag's value with this one (e.g. MusicBee's B for banned becomes L); un-starring removes the tag. Switching tags doesn't move existing stars.",
    body: "A custom tag from your files and the value that means \"favorite\". Starring a track sets this value; un-starring removes the tag.",
  },
};

const OFF: FavoritesConfig = { mode: "off", tag: "", value: "" };

/** The custom field name of a tag key: MP4 freeform keys lose their prefix. */
function fieldOf(key: string): string {
  return key.startsWith("----:") ? key.slice(key.lastIndexOf(":") + 1) : key;
}

interface FieldOption {
  field: string;
  label: string;
  /** Most common value, suggested as the favorite value. */
  sample: string;
}

/**
 * Settings → Library → Tags → Favorites: which tag the stars read and write
 * (`library.favorites` in config.toml).
 */
export function FavoritesSettings({ rows }: { rows: TagDefinition[] | null }) {
  const saved = useSettingsStore((s) => s.config?.library.favorites ?? OFF);
  const [mode, setMode] = useState<FavoritesMode>(saved.mode);
  const [tag, setTag] = useState(saved.tag);
  const [value, setValue] = useState(saved.value);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setMode(saved.mode);
    setTag(saved.tag);
    setValue(saved.value);
  }, [saved]);

  /** Custom fields Pulsar can write, one per field name (keys of several formats merge). */
  const options = useMemo(() => {
    const seen = new Map<string, FieldOption>();
    for (const r of rows ?? []) {
      const field = fieldOf(r.tag);
      const id = field.toUpperCase();
      if (!r.writable || r.trackCount === 0 || id === "FAVORITE" || seen.has(id)) continue;
      const label = r.colloquialName === field ? field : `${r.colloquialName} (${field})`;
      seen.set(id, { field, label, sample: r.sample ?? "" });
    }
    const list = [...seen.values()].sort((a, b) => a.label.localeCompare(b.label));
    // Keep the saved tag listed even if no track uses it at the moment.
    if (saved.tag && !seen.has(saved.tag.toUpperCase())) {
      list.unshift({ field: saved.tag, label: saved.tag, sample: "" });
    }
    return list;
  }, [rows, saved.tag]);

  const apply = async (next: FavoritesConfig) => {
    setError(await saveFavoritesConfig(next));
  };

  const customChanged =
    saved.mode !== "custom" || tag !== saved.tag || value.trim() !== saved.value;

  return (
    <section className="settings-section">
      <h3>Favorites</h3>
      <HelpArea topic={HELP.mode} className="settings-row">
        <span className="settings-label">Favorites tag</span>
        <select
          value={mode}
          onChange={(e) => {
            const next = e.currentTarget.value as FavoritesMode;
            setMode(next);
            setError(null);
            // Custom needs a tag and a value first (Apply).
            if (next !== "custom") void apply({ ...saved, mode: next });
          }}
        >
          <option value="off">Off</option>
          <option value="pulsar">Pulsar tag (FAVORITE = 1)</option>
          <option value="custom">A tag from my library…</option>
        </select>
      </HelpArea>
      {mode === "custom" && (
        <HelpArea topic={HELP.custom} className="settings-row favorites-custom">
          <span className="settings-label">Tag</span>
          <select
            value={tag}
            onChange={(e) => {
              const field = e.currentTarget.value;
              setTag(field);
              const sample = options.find((o) => o.field === field)?.sample;
              if (sample) setValue(sample);
            }}
          >
            <option value="">Choose a tag…</option>
            {options.map((o) => (
              <option key={o.field} value={o.field}>
                {o.label}
              </option>
            ))}
          </select>
          <label className="favorites-value">
            Value
            <input
              type="text"
              className="settings-text"
              value={value}
              spellCheck={false}
              onChange={(e) => setValue(e.currentTarget.value)}
            />
          </label>
          <button
            type="button"
            className="button"
            disabled={!tag || !value.trim() || !customChanged}
            onClick={() => void apply({ mode: "custom", tag, value: value.trim() })}
          >
            Apply
          </button>
        </HelpArea>
      )}
      {saved.mode !== "off" && (
        <p className="settings-hint">
          Pulsar writes this tag into your music files when you star or un-star a track (the star
          before each entry in the Albums view, a Favorite column, or the track menu). Each write is
          checked on a temporary copy before it replaces the original; a file that is in use or
          read-only is left unchanged.
        </p>
      )}
      {error && <p className="settings-error">{error}</p>}
    </section>
  );
}
