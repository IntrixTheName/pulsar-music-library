import { useEffect, useMemo, useState, type KeyboardEvent } from "react";
import { loadTagNames, reloadAfterTagRename } from "../../hooks/useLibrary";
import { api, errorMessage } from "../../ipc";
import type { TagDefinition } from "../../types";
import { cx, formatCount } from "../../utils/format";
import { FavoritesSettings } from "./FavoritesSettings";
import { HelpArea } from "./Help";

const HELP = {
  name: {
    title: "Name",
    body: "The name the tag is shown under in the Library (Group by, Sort by, columns, entry fields). Keys with the same name are merged into one tag. Type a new name to rename a tag, or clear it to restore the default. Names that feed the built-in fields (Title, Artist, Album, Album Artist, Genre, Year, Track Number, Disc Number) can't be changed.",
  },
  key: {
    title: "Tag key",
    // Previous tip, kept until the new wording is approved:
    // body: "The key as stored in your files: an ID3 frame (TPE1), a Vorbis comment (ARTIST), an MP4 atom, an ID3 TXXX description, and so on. \"+N\" means N other keys share this row's name.",
    body: "The tag's name as stored in your files, which differs between file formats (e.g. TPE1 in MP3s, ARTIST in FLAC files). \"+N\" means N other keys share this row's name.",
  },
  tracks: {
    title: "Tracks",
    body: "How many tracks have a value for this key.",
  },
  group: {
    title: "Group",
    body: "Offer this tag in the sidebar's Group by list. Applies to every key with the same name. If the tag you are grouping by is turned off, grouping falls back to Album.",
  },
  sort: {
    title: "Sort",
    body: "Offer this tag in the Albums view's Sort by list, and allow sorting the Tracks view by its column. Applies to every key with the same name. Turning it off for the current sort tag falls back to Album (Albums view) or library order (Tracks view).",
  },
  sample: {
    title: "Example value",
    body: "The most common value of this key in your library, to help identify cryptic keys.",
  },
  filter: {
    title: "Filter and unused tags",
    body: "Type to filter by name, key or example value. \"Show tags not in library\" also lists the built-in tag definitions that no track uses yet.",
  },
};

/**
 * Settings → Library → Tags: the tag validation table (`track_tags_val`). Each native key
 * found in files maps to a colloquial name; keys sharing a name are merged in
 * the Group by list and the sidebar. "Group" / "Sort" choose which names the
 * library's Group by and Sort by pickers offer.
 */
export function TagsTab() {
  const [rows, setRows] = useState<TagDefinition[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [showUnused, setShowUnused] = useState(false);

  useEffect(() => {
    api.library
      .getTagDefinitions()
      .then(setRows)
      .catch((e) => setError(errorMessage(e)));
  }, []);

  /** Keys per colloquial name, to show which keys are merged together. */
  const keysByName = useMemo(() => {
    const map = new Map<string, string[]>();
    for (const r of rows ?? []) {
      if (r.trackCount === 0) continue;
      const keys = map.get(r.colloquialName);
      if (keys) keys.push(r.tag);
      else map.set(r.colloquialName, [r.tag]);
    }
    return map;
  }, [rows]);

  const visible = useMemo(() => {
    const terms = filter.toLocaleLowerCase().split(/\s+/).filter(Boolean);
    return (rows ?? []).filter((r) => {
      if (!showUnused && r.trackCount === 0) return false;
      if (terms.length === 0) return true;
      const h = `${r.tag}\n${r.colloquialName}\n${r.sample ?? ""}`.toLocaleLowerCase();
      return terms.every((t) => h.includes(t));
    });
  }, [rows, filter, showUnused]);

  const rename = async (row: TagDefinition, name: string) => {
    const { definitions, playlists } = await api.library.setTagName(row.tag, name);
    setRows(definitions);
    // Auto-playlists that followed the rename are updated by the backend; only
    // a failure needs mentioning.
    setError(
      playlists.failed.length === 0
        ? null
        : `Renamed, but ${playlists.failed.length === 1 ? "1 auto-playlist" : `${playlists.failed.length} auto-playlists`} couldn't be updated and ` +
            `still use "${row.colloquialName}": ` +
            playlists.failed.map(([id, reason]) => (id ? `${id} (${reason})` : reason)).join("; "),
    );
    const newName = definitions.find((r) => r.tag === row.tag)?.colloquialName ?? name;
    if (newName !== row.colloquialName) await reloadAfterTagRename(row.colloquialName, newName);
  };

  const setFlags = async (row: TagDefinition, allowGroup: boolean, allowSort: boolean) => {
    setRows(await api.library.setTagFlags(row.tag, allowGroup, allowSort));
    setError(null);
    // Refresh the pickers; a choice that is no longer allowed falls back to Album.
    await loadTagNames();
  };

  return (
    <>
      <FavoritesSettings rows={rows} />
      <section className="settings-section tags-tab">
        <h3>Tag names</h3>
        <p className="settings-hint">
          Each row is a tag key as stored in your files. Keys with the same name are treated as one
          tag in the library. Clear a name to restore its default. Group and Sort choose which tags
          the library can be grouped and sorted by; they apply to every key with the same name.
        </p>
        <HelpArea topic={HELP.filter} className="tags-toolbar">
          <input
            type="search"
            className="tags-filter"
            placeholder="Filter tags…"
            aria-label="Filter tags"
            value={filter}
            onChange={(e) => setFilter(e.currentTarget.value)}
          />
          <label className="tags-checkbox">
            <input
              type="checkbox"
              checked={showUnused}
              onChange={(e) => setShowUnused(e.currentTarget.checked)}
            />
            Show tags not in library
          </label>
        </HelpArea>
        {error && <p className="settings-error">{error}</p>}
        {rows === null ? (
          !error && <p className="settings-hint">Loading…</p>
        ) : (
          <div className="tag-table-wrap">
            <table className="tag-table">
              <thead>
                <tr>
                  <th className="tag-table-name">
                    <HelpArea topic={HELP.name}>Name</HelpArea>
                  </th>
                  <th className="tag-table-key">
                    <HelpArea topic={HELP.key}>Tag key</HelpArea>
                  </th>
                  <th className="tag-table-num">
                    <HelpArea topic={HELP.tracks}>Tracks</HelpArea>
                  </th>
                  <th className="tag-table-flag" title="Offer in the sidebar's Group by list">
                    <HelpArea topic={HELP.group}>Group</HelpArea>
                  </th>
                  <th className="tag-table-flag" title="Offer in Sort by and allow column sorting">
                    <HelpArea topic={HELP.sort}>Sort</HelpArea>
                  </th>
                  <th>
                    <HelpArea topic={HELP.sample}>Example value</HelpArea>
                  </th>
                </tr>
              </thead>
              <tbody>
                {visible.map((row) => {
                  const merged = (keysByName.get(row.colloquialName) ?? []).filter(
                    (k) => k !== row.tag,
                  );
                  return (
                    <tr key={row.tag} className={cx(row.trackCount === 0 && "is-unused")}>
                      <td>
                        <NameCell row={row} onRename={rename} onError={setError} />
                      </td>
                      <td title={row.tag}>
                        <span className="tag-key">{row.tag}</span>
                        {merged.length > 0 && (
                          <span className="tag-merged" title={`Merged with ${merged.join(", ")}`}>
                            +{merged.length}
                          </span>
                        )}
                      </td>
                      <td className="tag-table-num">{formatCount(row.trackCount)}</td>
                      <td className="tag-table-flag">
                        <FlagCheckbox
                          label={`Allow grouping by ${row.colloquialName}`}
                          checked={row.allowGroup}
                          onChange={(v) => setFlags(row, v, row.allowSort)}
                          onError={setError}
                        />
                      </td>
                      <td className="tag-table-flag">
                        <FlagCheckbox
                          label={`Allow sorting by ${row.colloquialName}`}
                          checked={row.allowSort}
                          onChange={(v) => setFlags(row, row.allowGroup, v)}
                          onError={setError}
                        />
                      </td>
                      <td className="tag-sample" title={row.sample ?? undefined}>
                        {row.sample}
                      </td>
                    </tr>
                  );
                })}
                {visible.length === 0 && (
                  <tr>
                    <td colSpan={6} className="tag-table-empty">
                      No matching tags.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </>
  );
}

interface FlagCheckboxProps {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => Promise<void>;
  onError: (message: string) => void;
}

function FlagCheckbox({ label, checked, onChange, onError }: FlagCheckboxProps) {
  const [saving, setSaving] = useState(false);
  return (
    <input
      type="checkbox"
      aria-label={label}
      title={label}
      checked={checked}
      disabled={saving}
      onChange={async (e) => {
        const value = e.currentTarget.checked;
        setSaving(true);
        try {
          await onChange(value);
        } catch (err) {
          onError(errorMessage(err));
        } finally {
          setSaving(false);
        }
      }}
    />
  );
}

interface NameCellProps {
  row: TagDefinition;
  onRename: (row: TagDefinition, name: string) => Promise<void>;
  onError: (message: string) => void;
}

/** Inline name editor: commits on Enter or blur, Escape reverts. */
function NameCell({ row, onRename, onError }: NameCellProps) {
  const [draft, setDraft] = useState(row.colloquialName);
  const [saving, setSaving] = useState(false);

  useEffect(() => setDraft(row.colloquialName), [row.colloquialName]);

  const commit = async (value: string) => {
    if (value.trim() === row.colloquialName) {
      setDraft(row.colloquialName);
      return;
    }
    setSaving(true);
    try {
      await onRename(row, value);
    } catch (e) {
      onError(errorMessage(e));
      setDraft(row.colloquialName);
    } finally {
      setSaving(false);
    }
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.currentTarget.blur();
    } else if (e.key === "Escape") {
      // Revert instead of closing the dialog.
      e.stopPropagation();
      setDraft(row.colloquialName);
      requestAnimationFrame(() => (e.target as HTMLInputElement).blur());
    }
  };

  if (row.locked) {
    return (
      <span className="tag-name-locked" title={`Supplies the ${row.defaultName} column`}>
        {row.colloquialName}
      </span>
    );
  }

  return (
    <div className="tag-name-cell">
      <input
        className="tag-name-input"
        value={draft}
        placeholder={row.defaultName}
        disabled={saving}
        aria-label={`Name for ${row.tag}`}
        onChange={(e) => setDraft(e.currentTarget.value)}
        onBlur={(e) => void commit(e.currentTarget.value)}
        onKeyDown={onKeyDown}
      />
      {row.colloquialName !== row.defaultName && (
        <button
          className="button button--small"
          title={`Reset to "${row.defaultName}"`}
          disabled={saving}
          // Keep focus in the input so its blur doesn't commit a second rename.
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => void commit("")}
        >
          Reset
        </button>
      )}
    </div>
  );
}
