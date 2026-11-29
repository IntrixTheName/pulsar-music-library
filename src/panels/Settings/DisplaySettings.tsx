import { useMemo, type ReactNode } from "react";
import { useFavoritesOn } from "../../hooks/useFavorites";
import { useTagValues } from "../../hooks/useLibrary";
import {
  DEFAULT_ALBUMS_VIEW,
  DEFAULT_COLUMNS,
  MAX_COLUMN_WIDTH,
  MIN_COLUMN_WIDTH,
  isSortableField,
  setColumns,
  updateAlbumsView,
  updateTracksView,
} from "../../hooks/useLibraryDisplay";
import { useLibraryStore } from "../../store/libraryStore";
import { usePlaybackStore } from "../../store/playbackStore";
import { useSettingsStore } from "../../store/settingsStore";
import type { AlbumsViewConfig, TrackSummary } from "../../types";
import { defaultColumnWidth, fieldLabel, fieldText, type TagValues } from "../../utils/fields";
import { cx, trackLabel } from "../../utils/format";
import { AddFieldSelect, FieldListEditor } from "./FieldPicker";
import { HelpArea } from "./Help";

const HELP = {
  favorites: {
    title: "Show favorites",
    // Previous tip, kept until the new wording is approved:
    // body: "Shows a star at the start of each entry, clicking it stars or un-stars the track. Configure the favorites tag in Settings → Library → Tags.",
    body: "Shows a star at the start of each entry, clicking it stars or un-stars the track. Configure the favorites tag in Library › Tags.",
  },
  trackNumber: {
    title: "Show track number",
    // Previous tip, kept until the new wording is approved:
    // body: "Shows the disc & track number at the start of each entry",
    body: "Shows the track number at the start of each entry. Albums with more than one disc show a header above each disc either way.",
  },
  main: {
    title: "Main fields",
    // Previous tip, kept until the new wording is approved:
    // body: "Shown first in each track entry, in the normal font. Several fields are joined with \" · \". Any tag can be used, including custom tags, plus file fields such as Time or Format. A tag with several values (e.g. two artists) shows them joined with \"; \".",
    body: "Shown first in each entry, in the normal font. Pick any tag, or a file field such as Time.",
  },
  secondary: {
    title: "Secondary fields",
    body: "Shown after the main fields in the smaller, dimmed font, like the album artist and year in the album header. Leave empty to show the main fields only.",
  },
  right: {
    title: "Right-aligned fields",
    body: "Shown at the right edge of each entry, e.g. the track length (Time).",
  },
  maxColumns: {
    title: "Maximum track columns",
    // Previous tip, kept until the new wording is approved:
    // body: "Album tracks flow into columns beside the artwork, top to bottom, then the next column. Pulsar uses as many columns as fit the panel width (each needs about 220 px), up to this maximum. A narrow panel also hides the artwork.",
    body: "The most columns an album's tracks are split into. Fewer are used when the panel is narrow, and a very narrow panel also hides the artwork.",
  },
  columns: {
    title: "Tracks view columns",
    body: "The columns of the Tracks view, left to right. Any tag can be a column. You can also resize a column by dragging the right edge of its header, reorder columns by dragging headers, and show or hide common columns by right-clicking the header.",
  },
  resetAlbums: {
    title: "Reset Albums view",
    body: "Restores the delivered Albums view entries: favorites and track number shown, Title as the main field, Artist as the secondary field, Time on the right, up to 3 track columns.",
  },
  resetTracks: {
    title: "Reset Tracks view",
    body: "Restores the delivered Tracks view: the columns Title, Artist, Album, #, Year, Time and Format at their default widths, sorted by Artist. To reset only the columns, right-click a column header in the Tracks view.",
  },
  sort: {
    title: "Tracks view sort order",
    // Previous tip, kept until the new wording is approved:
    // body: "The column the Tracks view is sorted by; clicking a column header does the same (click again to reverse). Tags can only be sorted by when their Sort box is checked in Settings → Library → Tags. Empty values always sort last. \"Library order\" sorts by album artist, album, then disc and track number.",
    body: "The column the Tracks view is sorted by. Clicking a column header changes it too; click again to reverse the order. Only tags with their Sort box checked in Library › Tags can be picked.",
  },
};

/** Delivered Tracks view sort order (mirrors `TracksViewConfig::default`). */
const DEFAULT_TRACKS_SORT = { sort_field: "Artist", sort_dir: "asc" } as const;

/**
 * One view's settings: the view name as heading, its settings, then a footer
 * with "Reset to default" in the same place for every view. Sections are
 * separated by a rule.
 */
function ViewSettingsSection({
  title,
  resetHelp,
  onReset,
  children,
}: {
  title: string;
  resetHelp: { title: string; body: string };
  onReset: () => void;
  children: ReactNode;
}) {
  return (
    <section className="settings-section view-settings" aria-label={`${title} view`}>
      <h3>{title}</h3>
      {children}
      <div className="view-settings-footer">
        <HelpArea topic={resetHelp}>
          <button className="button" onClick={onReset}>
            Reset to default
          </button>
        </HelpArea>
      </div>
    </section>
  );
}

function joinFields(fields: string[], t: TrackSummary, tagValues: TagValues): string {
  return fields
    .map((f) => fieldText(f, t, tagValues))
    .filter(Boolean)
    .join(" · ");
}

/** One entry rendered with the current settings, using the playing (or first) track. */
function EntryPreview({ format }: { format: AlbumsViewConfig }) {
  const nowPlayingId = usePlaybackStore((s) => s.snapshot.trackId);
  const track = useLibraryStore((s) =>
    nowPlayingId !== null ? (s.byId.get(nowPlayingId) ?? s.tracks[0]) : s.tracks[0],
  );
  const fields = useMemo(
    () => [...format.main_fields, ...format.secondary_fields, ...format.right_fields],
    [format],
  );
  const tagValues = useTagValues(fields);
  if (!track) return null;
  const secondary = joinFields(format.secondary_fields, track, tagValues);
  const right = joinFields(format.right_fields, track, tagValues);
  return (
    <div className="entry-preview" aria-label="Preview">
      <span className="settings-label">Preview</span>
      <div className="album-entry album-entry--preview">
        {format.show_track_number && (
          <span className={cx("entry-num", track.trackText !== null && "entry-num--wide")}>{trackLabel(track)}</span>
        )}
        <span className="entry-text">
          <span className="entry-main">{joinFields(format.main_fields, track, tagValues)}</span>
          {secondary && <span className="entry-secondary">{secondary}</span>}
        </span>
        {right && <span className="entry-right">{right}</span>}
      </div>
    </div>
  );
}

function AlbumsViewSettings() {
  const format = useSettingsStore((s) => s.config?.ui.albums_view ?? DEFAULT_ALBUMS_VIEW);
  const favoritesOn = useFavoritesOn();
  return (
    <ViewSettingsSection
      title="Albums"
      resetHelp={HELP.resetAlbums}
      onReset={() => updateAlbumsView(DEFAULT_ALBUMS_VIEW)}
    >
      <HelpArea topic={HELP.trackNumber} className="settings-row">
        <span className="settings-label">Track number</span>
        <label className="settings-check">
          <input
            type="checkbox"
            checked={format.show_track_number}
            onChange={(e) => updateAlbumsView({ show_track_number: e.currentTarget.checked })}
          />
          Show track number
        </label>
      </HelpArea>
      <HelpArea topic={HELP.favorites} className="settings-row">
        <span className="settings-label">Favorites</span>
        <label className="settings-check">
          <input
            type="checkbox"
            checked={format.show_favorites && favoritesOn}
            disabled={!favoritesOn}
            onChange={(e) => updateAlbumsView({ show_favorites: e.currentTarget.checked })}
          />
          Show favorites
          {!favoritesOn && <span className="settings-note">(favorites are off: Library › Tags)</span>}
        </label>
      </HelpArea>
      <HelpArea topic={HELP.main} className="settings-row settings-row--top">
        <span className="settings-label">Main</span>
        <FieldListEditor
          fields={format.main_fields}
          min={1}
          onChange={(main_fields) => updateAlbumsView({ main_fields })}
        />
      </HelpArea>
      <HelpArea topic={HELP.secondary} className="settings-row settings-row--top">
        <span className="settings-label">Secondary</span>
        <FieldListEditor
          fields={format.secondary_fields}
          onChange={(secondary_fields) => updateAlbumsView({ secondary_fields })}
        />
      </HelpArea>
      <HelpArea topic={HELP.right} className="settings-row settings-row--top">
        <span className="settings-label">Right-aligned</span>
        <FieldListEditor
          fields={format.right_fields}
          onChange={(right_fields) => updateAlbumsView({ right_fields })}
        />
      </HelpArea>
      <HelpArea topic={HELP.maxColumns} className="settings-row">
        <span className="settings-label">Track columns</span>
        <select
          className="settings-select-narrow"
          value={format.max_columns}
          onChange={(e) => updateAlbumsView({ max_columns: Number(e.currentTarget.value) })}
        >
          {[1, 2, 3, 4].map((n) => (
            <option key={n} value={n}>
              Up to {n}
            </option>
          ))}
        </select>
      </HelpArea>
      <EntryPreview format={format} />
    </ViewSettingsSection>
  );
}

function TracksViewSettings() {
  const tv = useSettingsStore((s) => s.config?.ui.tracks_view);
  const tagNames = useLibraryStore((s) => s.tagNames);
  const columns = tv?.columns ?? DEFAULT_COLUMNS;

  const move = (i: number, delta: number) => {
    const next = columns.slice();
    const [c] = next.splice(i, 1);
    next.splice(i + delta, 0, c);
    setColumns(next);
  };
  // Sortable columns, plus the current sort field if its column was since hidden.
  const sortable = columns.map((c) => c.field).filter((f) => isSortableField(f, tagNames));
  if (tv?.sort_field && !sortable.includes(tv.sort_field)) sortable.push(tv.sort_field);

  return (
    <ViewSettingsSection
      title="Tracks"
      resetHelp={HELP.resetTracks}
      onReset={() => updateTracksView({ columns: DEFAULT_COLUMNS, ...DEFAULT_TRACKS_SORT })}
    >
      <HelpArea topic={HELP.columns}>
        <table className="column-table">
          <thead>
            <tr>
              <th>Column</th>
              <th className="column-table-width">Width (px)</th>
              <th className="column-table-actions" aria-label="Actions" />
            </tr>
          </thead>
          <tbody>
            {columns.map((c, i) => (
              <tr key={c.field}>
                <td>{fieldLabel(c.field)}</td>
                <td className="column-table-width">
                  <input
                    type="number"
                    min={MIN_COLUMN_WIDTH}
                    max={MAX_COLUMN_WIDTH}
                    value={c.width}
                    aria-label={`Width of ${fieldLabel(c.field)}`}
                    onChange={(e) => {
                      const width = Number(e.currentTarget.value);
                      if (Number.isFinite(width) && width > 0) {
                        setColumns(columns.map((x) => (x.field === c.field ? { ...x, width } : x)));
                      }
                    }}
                    onBlur={(e) => {
                      const width = Math.min(
                        MAX_COLUMN_WIDTH,
                        Math.max(MIN_COLUMN_WIDTH, Number(e.currentTarget.value) || 0),
                      );
                      setColumns(columns.map((x) => (x.field === c.field ? { ...x, width } : x)));
                    }}
                  />
                </td>
                <td className="column-table-actions">
                  <button
                    className="button button--small"
                    aria-label={`Move ${fieldLabel(c.field)} up`}
                    disabled={i === 0}
                    onClick={() => move(i, -1)}
                  >
                    ↑
                  </button>
                  <button
                    className="button button--small"
                    aria-label={`Move ${fieldLabel(c.field)} down`}
                    disabled={i === columns.length - 1}
                    onClick={() => move(i, 1)}
                  >
                    ↓
                  </button>
                  <button
                    className="button button--small"
                    disabled={columns.length === 1}
                    onClick={() => setColumns(columns.filter((x) => x.field !== c.field))}
                  >
                    Remove
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        <div className="settings-actions">
          <AddFieldSelect
            label="Add column…"
            exclude={columns.map((c) => c.field)}
            onAdd={(field) => setColumns([...columns, { field, width: defaultColumnWidth(field) }])}
          />
        </div>
      </HelpArea>
      <HelpArea topic={HELP.sort} className="settings-row settings-row--spaced">
        <span className="settings-label">Sort by</span>
        <select
          value={tv?.sort_field ?? ""}
          onChange={(e) => updateTracksView({ sort_field: e.currentTarget.value })}
        >
          <option value="">Library order</option>
          {sortable.map((f) => (
            <option key={f} value={f}>
              {fieldLabel(f)}
            </option>
          ))}
        </select>
        <select
          className="settings-select-narrow"
          aria-label="Sort direction"
          value={tv?.sort_dir ?? "asc"}
          disabled={!tv?.sort_field}
          onChange={(e) =>
            updateTracksView({ sort_dir: e.currentTarget.value === "desc" ? "desc" : "asc" })
          }
        >
          <option value="asc">Ascending</option>
          <option value="desc">Descending</option>
        </select>
      </HelpArea>
    </ViewSettingsSection>
  );
}

/** Settings → Library → Library Views: how the Library views present tracks. */
export function DisplaySettings() {
  return (
    <>
      <AlbumsViewSettings />
      <TracksViewSettings />
    </>
  );
}
