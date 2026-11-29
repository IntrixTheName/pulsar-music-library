import { ACCENT_PRESETS, DEFAULT_ACCENT, setAccent, setTheme } from "../../hooks/useSettings";
import { useSettingsStore } from "../../store/settingsStore";
import type { Theme } from "../../types";
import { cx } from "../../utils/format";
import { HelpArea } from "./Help";

const HELP = {
  theme: {
    title: "Theme",
    body: "Dark or light colors for the whole app. The change applies immediately and is remembered.",
  },
  accent: {
    title: "Accent color",
    // Previous tip, kept until the new wording is approved:
    // body: "The color of highlights: selected rows, buttons, sliders, the playing track. Pick a preset or any color with Custom. Hover and selection shades are derived from it for each theme, and text on accent-colored buttons switches between white and dark to stay readable.",
    body: "The color of highlights such as selected rows, buttons, sliders and the playing track. Pick a preset, or any color with Custom.",
  },
};

/** Settings → General → Personalization: theme and accent color. */
export function PersonalizationSettings() {
  const theme = useSettingsStore((s) => s.config?.ui.theme ?? "dark");
  const accent = useSettingsStore((s) => s.config?.ui.accent ?? DEFAULT_ACCENT).toLowerCase();
  const isPreset = ACCENT_PRESETS.some((p) => p.color === accent);

  return (
    <section className="settings-section">
      <h3>Colors</h3>
      <HelpArea topic={HELP.theme} className="settings-row">
        <span className="settings-label">Theme</span>
        <div className="segmented" role="radiogroup" aria-label="Theme">
          {(["dark", "light"] as Theme[]).map((t) => (
            <button
              key={t}
              role="radio"
              aria-checked={theme === t}
              className={theme === t ? "is-active" : undefined}
              onClick={() => void setTheme(t)}
            >
              {t === "dark" ? "Dark" : "Light"}
            </button>
          ))}
        </div>
      </HelpArea>
      <HelpArea topic={HELP.accent} className="settings-row">
        <span className="settings-label">Accent color</span>
        <div className="accent-swatches" role="radiogroup" aria-label="Accent color">
          {ACCENT_PRESETS.map((p) => (
            <button
              key={p.color}
              role="radio"
              aria-checked={accent === p.color}
              className={cx("accent-swatch", accent === p.color && "is-selected")}
              title={p.name}
              onClick={() => setAccent(p.color)}
            >
              <span className="accent-swatch-color" style={{ background: p.color }} />
              {p.name}
            </button>
          ))}
          <label
            className={cx("accent-swatch", !isPreset && "is-selected")}
            title="Pick any color"
          >
            <input
              type="color"
              className="accent-custom-input"
              value={accent}
              aria-label="Custom accent color"
              onChange={(e) => setAccent(e.currentTarget.value.toLowerCase())}
            />
            Custom{!isPreset && ` (${accent})`}
          </label>
        </div>
      </HelpArea>
    </section>
  );
}
