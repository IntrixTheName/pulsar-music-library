// Dialogs of the Playlists module. Rendered at the app level so "Add to
// playlist ▸ New playlist…" works from the Library too.

import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  convertToManual,
  createFolder,
  createManualPlaylist,
  deleteNode,
  duplicatePlaylist,
  loadTree,
  reloadDetail,
  renameNode,
  selectPlaylist,
} from "../../hooks/usePlaylists";
import { useFavoritesOn } from "../../hooks/useFavorites";
import { api, errorMessage } from "../../ipc";
import { useLibraryStore } from "../../store/libraryStore";
import { usePlaylistStore, type PlaylistDialog } from "../../store/playlistStore";
import type { AutoPlaylist, AutoPreview, AutoRule, PlaylistDetail, RuleOp } from "../../types";
import { FAVORITE_FIELD, fieldLabel } from "../../utils/fields";
import { cx, formatCount } from "../../utils/format";
import { useFieldOptions } from "../Settings/FieldPicker";

// ---------------------------------------------------------------------------
// Modal frame
// ---------------------------------------------------------------------------

function Modal({
  title,
  wide,
  busy,
  onClose,
  footer,
  children,
}: {
  title: string;
  wide?: boolean;
  busy?: boolean;
  onClose: () => void;
  footer: ReactNode;
  children: ReactNode;
}) {
  // Capture phase, so Escape closes the dialog rather than anything behind it.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      if (!busy) onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [busy, onClose]);

  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && !busy && onClose()}>
      <div className={wide ? "modal modal--wide" : "modal modal--narrow"} role="dialog" aria-modal="true" aria-label={title}>
        <div className="modal-header">
          <h2>{title}</h2>
        </div>
        <div className="modal-body">{children}</div>
        <div className="modal-footer">{footer}</div>
      </div>
    </div>
  );
}

function useDetail(id: string | null) {
  const [detail, setDetail] = useState<PlaylistDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (id === null) return;
    api.playlists.get(id).then(setDetail, (e: unknown) => setError(errorMessage(e)));
  }, [id]);
  return { detail, error };
}

// ---------------------------------------------------------------------------
// Manual playlist: create / edit
// ---------------------------------------------------------------------------

function ManualDialog({
  dialog,
  onClose,
}: {
  dialog: Extract<PlaylistDialog, { kind: "manual-create" | "manual-edit" }>;
  onClose: () => void;
}) {
  const editing = dialog.kind === "manual-edit";
  const { detail, error: loadError } = useDetail(editing ? dialog.id : null);
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [allowDuplicates, setAllowDuplicates] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (detail) {
      setTitle(detail.title);
      setDescription(detail.description);
      setAllowDuplicates(detail.allowDuplicates);
    }
  }, [detail]);

  const save = async () => {
    setBusy(true);
    try {
      if (dialog.kind === "manual-create") {
        await createManualPlaylist(dialog.folder, title, description, allowDuplicates, dialog.trackIds);
      } else {
        const newId = await api.playlists.setInfo(dialog.id, title, description, allowDuplicates);
        usePlaylistStore.getState().renameKey(dialog.id, newId);
        await loadTree();
        if (usePlaylistStore.getState().selectedId === newId) await reloadDetail();
      }
      onClose();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };

  const count = dialog.kind === "manual-create" ? dialog.trackIds.length : 0;
  return (
    <Modal
      title={editing ? "Edit playlist" : "New playlist"}
      busy={busy}
      onClose={onClose}
      footer={
        <>
          <button className="button" disabled={busy} onClick={onClose}>
            Cancel
          </button>
          <button
            className="button button--primary"
            disabled={busy || (editing && !detail)}
            onClick={() => void save()}
          >
            {editing ? "Save" : "Create"}
          </button>
        </>
      }
    >
      <form
        className="dialog-form"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <label className="dialog-field">
          <span>Title</span>
          <input
            type="text"
            value={title}
            placeholder="New playlist"
            autoFocus
            onChange={(e) => setTitle(e.currentTarget.value)}
          />
        </label>
        <label className="dialog-field">
          <span>Description</span>
          <textarea rows={3} value={description} onChange={(e) => setDescription(e.currentTarget.value)} />
        </label>
        <label className="settings-check">
          <input
            type="checkbox"
            checked={allowDuplicates}
            onChange={(e) => setAllowDuplicates(e.currentTarget.checked)}
          />
          Allow duplicates (adding a track that is already in the playlist adds it again)
        </label>
        {count > 0 && (
          <p className="settings-hint">
            Starts with the {formatCount(count)} selected {count === 1 ? "track" : "tracks"}.
          </p>
        )}
        <button type="submit" hidden />
      </form>
      {(error ?? loadError) && <p className="settings-error">{error ?? loadError}</p>}
    </Modal>
  );
}

// ---------------------------------------------------------------------------
// Auto-playlist: rules / SQL editor
// ---------------------------------------------------------------------------

const FAVORITE_OP_LABELS: Partial<Record<RuleOp, string>> = { is_not_empty: "is set", is_empty: "is not set" };

const OPS: { id: RuleOp; label: string; dateLabel?: string }[] = [
  { id: "is", label: "is" },
  { id: "is_not", label: "is not" },
  { id: "contains", label: "contains" },
  { id: "not_contains", label: "does not contain" },
  { id: "starts_with", label: "starts with" },
  { id: "ends_with", label: "ends with" },
  { id: "matches", label: "matches" },
  { id: "in", label: "is any of" },
  { id: "is_empty", label: "is empty" },
  { id: "is_not_empty", label: "is not empty" },
  { id: "greater_than", label: "is greater than", dateLabel: "is after" },
  { id: "less_than", label: "is less than", dateLabel: "is before" },
];

/** Operators that make sense for a field. */
function opsFor(field: string): RuleOp[] {
  switch (field) {
    case "<Time>":
    case "<Bitrate>":
      return ["is", "is_not", "in", "is_empty", "is_not_empty", "greater_than", "less_than"];
    case "<Date Added>":
      return ["is", "is_not", "in", "greater_than", "less_than"];
    case FAVORITE_FIELD:
      return ["is_not_empty", "is_empty"];
    default:
      return OPS.map((o) => o.id);
  }
}

function placeholderFor(field: string, op: RuleOp): string {
  if (op === "in") return field === "<Date Added>" ? "YYYY-MM-DD; YYYY-MM-DD" : "values separated by ;";
  if (op === "matches") return "% any text, _ one character";
  switch (field) {
    case "<Time>":
      return "m:ss";
    case "<Date Added>":
      return "YYYY-MM-DD";
    case "<Bitrate>":
      return "kbps";
    default:
      return "value";
  }
}

const RANDOM_SORT = "<Random>";

const EMPTY_AUTO: AutoPlaylist = {
  title: "",
  description: "",
  mode: "simple",
  match: "all",
  limit: 0,
  sql: "",
  sort: { field: "", dir: "asc" },
  rules: [{ field: "Genre", op: "contains", value: "" }],
};

const UNKNOWN_FIELD_HINT =
  "No track in the library has a tag with this name, so this matches nothing. " +
  "If the tag was renamed in Settings › Library › Tags, pick its new name.";

function FieldSelect({ value, onChange, extra }: { value: string; onChange: (f: string) => void; extra?: ReactNode }) {
  const { file, tags } = useFieldOptions();
  // Until the tag names have loaded, only the built-in ones are known.
  const loaded = useLibraryStore((s) => s.tagNames.length > 0);
  const known = file.includes(value) || tags.includes(value) || value === "" || value === RANDOM_SORT;
  const unknown = loaded && !known;
  return (
    <select
      value={value}
      className={cx(unknown && "is-unknown")}
      title={unknown ? UNKNOWN_FIELD_HINT : undefined}
      onChange={(e) => onChange(e.currentTarget.value)}
    >
      {extra}
      {!known && (
        <option value={value}>
          {fieldLabel(value)}
          {unknown && " (unknown tag)"}
        </option>
      )}
      <optgroup label="Tags">
        {tags.map((f) => (
          <option key={f} value={f}>
            {f}
          </option>
        ))}
      </optgroup>
      <optgroup label="File">
        {file.map((f) => (
          <option key={f} value={f}>
            {fieldLabel(f)}
          </option>
        ))}
      </optgroup>
    </select>
  );
}

function RuleRow({
  rule,
  onChange,
  onRemove,
}: {
  rule: AutoRule;
  onChange: (rule: AutoRule) => void;
  onRemove: () => void;
}) {
  const ops = opsFor(rule.field);
  const isDate = rule.field === "<Date Added>";
  const isFavorite = rule.field === FAVORITE_FIELD;
  const favoritesOn = useFavoritesOn();
  return (
    <>
      <div className="rule-row">
        <FieldSelect
          value={rule.field}
          onChange={(field) => {
            const allowed = opsFor(field);
            onChange({ ...rule, field, op: allowed.includes(rule.op) ? rule.op : allowed[0] });
          }}
        />
        <select value={rule.op} onChange={(e) => onChange({ ...rule, op: e.currentTarget.value as RuleOp })}>
          {/* An operator a saved rule uses but the field doesn't offer stays visible, so it can be changed. */}
          {OPS.filter((o) => ops.includes(o.id) || o.id === rule.op)
            .sort((a, b) => (isFavorite ? ops.indexOf(a.id) - ops.indexOf(b.id) : 0))
            .map((o) => (
            <option key={o.id} value={o.id}>
              {(isFavorite && FAVORITE_OP_LABELS[o.id]) || (isDate && o.dateLabel) || o.label}
            </option>
          ))}
        </select>
        {rule.op !== "is_empty" && rule.op !== "is_not_empty" ? (
          <input
            type={isDate && rule.op !== "in" ? "date" : "text"}
            value={rule.value}
            placeholder={placeholderFor(rule.field, rule.op)}
            onChange={(e) => onChange({ ...rule, value: e.currentTarget.value })}
          />
        ) : (
          <span />
        )}
        <button className="button button--small" aria-label="Remove rule" onClick={onRemove}>
          Remove
        </button>
      </div>
      {isFavorite && !favoritesOn && (
        <p className="settings-hint">
          Favorites are off (Settings › Library › Tags), so this rule matches nothing.
        </p>
      )}
    </>
  );
}

function AutoDialog({
  dialog,
  onClose,
}: {
  dialog: Extract<PlaylistDialog, { kind: "auto-create" | "auto-edit" }>;
  onClose: () => void;
}) {
  const editing = dialog.kind === "auto-edit";
  const { detail, error: loadError } = useDetail(editing ? dialog.id : null);
  const [def, setDef] = useState<AutoPlaylist>(EMPTY_AUTO);
  /** The SQL as last generated from the rules; SQL mode is "edited" once it differs. */
  const [generatedSql, setGeneratedSql] = useState("");
  const [preview, setPreview] = useState<AutoPreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (detail?.auto) {
      setDef(detail.auto);
      if (detail.auto.mode === "sql") setGeneratedSql("");
    }
  }, [detail]);

  // Live preview: generated SQL and result count, debounced.
  const request = useRef(0);
  useEffect(() => {
    const n = ++request.current;
    const timer = window.setTimeout(() => {
      api.playlists.preview(def).then(
        (p) => {
          if (n !== request.current) return;
          setPreview(p);
          if (def.mode === "simple") setGeneratedSql(p.sql);
        },
        (e: unknown) => n === request.current && setPreview({ sql: "", count: null, error: errorMessage(e) }),
      );
    }, 300);
    return () => window.clearTimeout(timer);
  }, [def]);

  const sqlEdited = def.mode === "sql" && def.sql.trim() !== generatedSql.trim();
  const patch = (p: Partial<AutoPlaylist>) => setDef((d) => ({ ...d, ...p }));
  const setRule = (i: number, rule: AutoRule) =>
    patch({ rules: def.rules.map((r, j) => (j === i ? rule : r)) });

  const save = async () => {
    setBusy(true);
    try {
      if (dialog.kind === "auto-create") {
        const id = await api.playlists.createAuto(dialog.folder, def);
        await loadTree();
        if (dialog.folder) usePlaylistStore.getState().toggleCollapsed(dialog.folder, false);
        await selectPlaylist(id);
      } else {
        const newId = await api.playlists.saveAuto(dialog.id, def);
        usePlaylistStore.getState().renameKey(dialog.id, newId);
        await loadTree();
        if (usePlaylistStore.getState().selectedId === newId) await reloadDetail();
      }
      onClose();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };

  const sortExtra = (
    <>
      <option value="">None (query order)</option>
      <option value={RANDOM_SORT}>Random</option>
    </>
  );

  return (
    <Modal
      title={editing ? "Edit auto-playlist" : "New auto-playlist"}
      wide
      busy={busy}
      onClose={onClose}
      footer={
        <>
          <span className="dialog-preview" aria-live="polite">
            {preview?.error ? (
              <span className="settings-error">{preview.error}</span>
            ) : preview?.count !== null && preview?.count !== undefined ? (
              `${formatCount(preview.count)} ${preview.count === 1 ? "track" : "tracks"} match`
            ) : (
              "…"
            )}
          </span>
          <button className="button" disabled={busy} onClick={onClose}>
            Cancel
          </button>
          <button
            className="button button--primary"
            disabled={busy || (editing && !detail) || !!preview?.error}
            onClick={() => void save()}
          >
            {editing ? "Save" : "Create"}
          </button>
        </>
      }
    >
      <div className="dialog-form">
        <label className="dialog-field">
          <span>Title</span>
          <input
            type="text"
            value={def.title}
            placeholder="New auto-playlist"
            autoFocus
            onChange={(e) => patch({ title: e.currentTarget.value })}
          />
        </label>
        <label className="dialog-field">
          <span>Description</span>
          <textarea rows={2} value={def.description} onChange={(e) => patch({ description: e.currentTarget.value })} />
        </label>

        {def.mode === "simple" ? (
          <>
            <div className="rule-match">
              Tracks matching
              <select
                value={def.match}
                onChange={(e) => patch({ match: e.currentTarget.value === "any" ? "any" : "all" })}
              >
                <option value="all">all</option>
                <option value="any">any</option>
              </select>
              of these rules{def.rules.length === 0 && " (no rules: the whole library)"}:
            </div>
            <div className="rule-list">
              {def.rules.map((rule, i) => (
                <RuleRow
                  key={i}
                  rule={rule}
                  onChange={(r) => setRule(i, r)}
                  onRemove={() => patch({ rules: def.rules.filter((_, j) => j !== i) })}
                />
              ))}
            </div>
            <div className="settings-actions">
              <button
                className="button button--small"
                onClick={() => patch({ rules: [...def.rules, { field: "Artist", op: "is", value: "" }] })}
              >
                Add rule
              </button>
            </div>
            <div className="rule-options">
              <label className="dialog-inline">
                Sort by
                <FieldSelect
                  value={def.sort.field}
                  extra={sortExtra}
                  onChange={(field) => patch({ sort: { ...def.sort, field } })}
                />
                <select
                  value={def.sort.dir}
                  disabled={!def.sort.field || def.sort.field === RANDOM_SORT}
                  onChange={(e) =>
                    patch({ sort: { ...def.sort, dir: e.currentTarget.value === "desc" ? "desc" : "asc" } })
                  }
                >
                  <option value="asc">Ascending</option>
                  <option value="desc">Descending</option>
                </select>
              </label>
              <label className="dialog-inline">
                Limit to
                <input
                  type="number"
                  min={0}
                  className="dialog-number"
                  value={def.limit}
                  onChange={(e) => patch({ limit: Math.max(0, Math.floor(Number(e.currentTarget.value) || 0)) })}
                />
                tracks (0 = no limit)
              </label>
            </div>
          </>
        ) : (
          <>
            <label className="dialog-field">
              <span>SQL</span>
              <textarea
                className="sql-editor"
                rows={10}
                spellCheck={false}
                value={def.sql}
                onChange={(e) => patch({ sql: e.currentTarget.value })}
              />
            </label>
            <p className="settings-hint">
              One SELECT statement returning a single column named <code>track_id</code>. It can read
              the views <code>track_info</code>, <code>tag_values</code> and{" "}
              <code>tag_definitions</code> (see docs/playlists/sql-reference.md). Rows are used as
              returned: duplicates and ORDER BY are kept.
            </p>
          </>
        )}

        <label className="settings-check">
          <input
            type="checkbox"
            checked={def.mode === "sql"}
            disabled={sqlEdited}
            onChange={(e) =>
              e.currentTarget.checked
                ? patch({ mode: "sql", sql: generatedSql || preview?.sql || def.sql })
                : patch({ mode: "simple" })
            }
          />
          Advanced: edit as SQL
        </label>
        {sqlEdited && (
          <p className="settings-hint">
            The SQL has been edited, so it can't be turned back into rules. Create a new
            auto-playlist to use the simple editor again.
          </p>
        )}
      </div>
      {(error ?? loadError) && <p className="settings-error">{error ?? loadError}</p>}
    </Modal>
  );
}

// ---------------------------------------------------------------------------
// Names and confirmations
// ---------------------------------------------------------------------------

function NameDialog({
  title,
  initial,
  label,
  confirmLabel,
  onSubmit,
  onClose,
  children,
}: {
  title: string;
  initial: string;
  label: string;
  confirmLabel: string;
  onSubmit: (name: string) => Promise<unknown>;
  onClose: () => void;
  children?: ReactNode;
}) {
  const [name, setName] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async () => {
    if (!name.trim()) return;
    setBusy(true);
    try {
      await onSubmit(name.trim());
      onClose();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };
  return (
    <Modal
      title={title}
      busy={busy}
      onClose={onClose}
      footer={
        <>
          <button className="button" disabled={busy} onClick={onClose}>
            Cancel
          </button>
          <button className="button button--primary" disabled={busy || !name.trim()} onClick={() => void submit()}>
            {confirmLabel}
          </button>
        </>
      }
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <label className="dialog-field">
          <span>{label}</span>
          <input
            type="text"
            value={name}
            autoFocus
            onFocus={(e) => e.currentTarget.select()}
            onChange={(e) => setName(e.currentTarget.value)}
          />
        </label>
      </form>
      {children}
      {error && <p className="settings-error">{error}</p>}
    </Modal>
  );
}

function ConfirmDialog({
  title,
  confirmLabel,
  onConfirm,
  onClose,
  children,
}: {
  title: string;
  confirmLabel: string;
  onConfirm: () => Promise<unknown>;
  onClose: () => void;
  children: ReactNode;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const confirm = async () => {
    setBusy(true);
    try {
      await onConfirm();
      onClose();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };
  return (
    <Modal
      title={title}
      busy={busy}
      onClose={onClose}
      footer={
        <>
          <button className="button" disabled={busy} onClick={onClose} autoFocus>
            Cancel
          </button>
          <button className="button button--danger-solid" disabled={busy} onClick={() => void confirm()}>
            {confirmLabel}
          </button>
        </>
      }
    >
      {children}
      {error && <p className="settings-error">{error}</p>}
    </Modal>
  );
}

/** Whichever playlist dialog is open. */
export function PlaylistDialogs() {
  const dialog = usePlaylistStore((s) => s.dialog);
  const close = usePlaylistStore((s) => s.closeDialog);
  const tree = usePlaylistStore((s) => s.tree);
  const duplicateHasDraft = usePlaylistStore((s) => dialog?.kind === "duplicate" && s.drafts.has(dialog.id));
  const folderCount = useMemo(() => {
    if (dialog?.kind !== "delete" || !dialog.isFolder) return 0;
    const count = (id: string): number => {
      const find = (nodes: NonNullable<typeof tree>["nodes"]): number => {
        for (const n of nodes) {
          if (n.id === id) {
            const walk = (ns: typeof nodes): number =>
              ns.reduce((sum, c) => sum + (c.kind === "folder" ? walk(c.children) : 1), 0);
            return walk(n.children);
          }
          const inner = find(n.children);
          if (inner >= 0) return inner;
        }
        return -1;
      };
      return Math.max(0, find(tree?.nodes ?? []));
    };
    return count(dialog.id);
  }, [dialog, tree]);

  if (!dialog) return null;
  switch (dialog.kind) {
    case "manual-create":
    case "manual-edit":
      return <ManualDialog key={JSON.stringify(dialog)} dialog={dialog} onClose={close} />;
    case "auto-create":
    case "auto-edit":
      return <AutoDialog key={JSON.stringify(dialog)} dialog={dialog} onClose={close} />;
    case "folder-create":
      return (
        <NameDialog
          title="New folder"
          label="Folder name"
          initial="New folder"
          confirmLabel="Create"
          onSubmit={(name) => createFolder(dialog.parent, name)}
          onClose={close}
        />
      );
    case "rename":
      return (
        <NameDialog
          title={dialog.isFolder ? "Rename folder" : "Rename playlist"}
          label={dialog.isFolder ? "Folder name" : "Title"}
          initial={dialog.name}
          confirmLabel="Rename"
          onSubmit={(name) => renameNode(dialog.id, name)}
          onClose={close}
        />
      );
    case "duplicate":
      return (
        <NameDialog
          title="Duplicate playlist"
          label="Title of the copy"
          initial={`${dialog.name} (copy)`}
          confirmLabel="Duplicate"
          onSubmit={(name) => duplicatePlaylist(dialog.id, name)}
          onClose={close}
        >
          <p className="settings-hint">
            The copy keeps the description and settings
            {dialog.id.endsWith(".toml") ? ", rules and sort order" : " and tracks"} of the original.
            {duplicateHasDraft && " Unsaved changes to the original are not copied."}
          </p>
        </NameDialog>
      );
    case "delete":
      return (
        <ConfirmDialog
          title={dialog.isFolder ? "Delete folder?" : "Delete playlist?"}
          confirmLabel="Move to trash"
          onConfirm={() => deleteNode(dialog.id)}
          onClose={close}
        >
          <p>
            {dialog.isFolder ? (
              <>
                The folder <strong>{dialog.name}</strong>
                {folderCount > 0 &&
                  ` and the ${formatCount(folderCount)} ${folderCount === 1 ? "playlist" : "playlists"} in it`}{" "}
                will be moved to the recycle bin / trash.
              </>
            ) : (
              <>
                <strong>{dialog.name}</strong> will be moved to the recycle bin / trash.
              </>
            )}
          </p>
          <p className="settings-hint">Your music files are not affected.</p>
        </ConfirmDialog>
      );
    case "convert":
      return (
        <ConfirmDialog
          title="Convert to manual playlist?"
          confirmLabel="Convert"
          onConfirm={() => convertToManual(dialog.id)}
          onClose={close}
        >
          <p>
            <strong>{dialog.name}</strong> will run its query once more and become a manual playlist
            holding the tracks it finds now. It stops updating by itself.
          </p>
          <p className="settings-hint">
            The auto-playlist file is replaced (moved to the recycle bin / trash), so its rules are
            gone afterwards.
          </p>
        </ConfirmDialog>
      );
  }
}
