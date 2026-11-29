import { useMemo } from "react";
import { useLibraryStore } from "../../store/libraryStore";
import { NON_TAG_FIELDS, SUMMARY_TAG_VALUES, fieldLabel } from "../../utils/fields";
import { collator } from "../../utils/format";

/** Every field a display setting can use: file fields, then tags in the library A–Z. */
export function useFieldOptions(): { file: string[]; tags: string[] } {
  const tagNames = useLibraryStore((s) => s.tagNames);
  return useMemo(() => {
    const tags = new Set(Object.keys(SUMMARY_TAG_VALUES));
    for (const t of tagNames) if (t.inLibrary) tags.add(t.name);
    return {
      file: [...NON_TAG_FIELDS],
      tags: [...tags].sort((a, b) => collator.compare(a, b) || a.localeCompare(b)),
    };
  }, [tagNames]);
}

interface AddFieldSelectProps {
  /** Fields already used (not offered again). */
  exclude: string[];
  onAdd: (field: string) => void;
  label?: string;
}

/** "Add field…" dropdown: picking an entry adds it and resets the select. */
export function AddFieldSelect({ exclude, onAdd, label = "Add field…" }: AddFieldSelectProps) {
  const { file, tags } = useFieldOptions();
  const used = new Set(exclude);
  const option = (f: string) =>
    used.has(f) ? null : (
      <option key={f} value={f}>
        {fieldLabel(f)}
      </option>
    );
  return (
    <select
      className="field-add"
      value=""
      aria-label={label}
      onChange={(e) => {
        const f = e.currentTarget.value;
        if (f) onAdd(f);
      }}
    >
      <option value="">{label}</option>
      <optgroup label="File">{file.map(option)}</optgroup>
      <optgroup label="Tags">{tags.map(option)}</optgroup>
    </select>
  );
}

interface FieldListEditorProps {
  fields: string[];
  onChange: (fields: string[]) => void;
  /** Smallest allowed number of fields. */
  min?: number;
}

/** Ordered list of fields as chips: move left/right, remove, add. */
export function FieldListEditor({ fields, onChange, min = 0 }: FieldListEditorProps) {
  const move = (i: number, delta: number) => {
    const next = fields.slice();
    const [f] = next.splice(i, 1);
    next.splice(i + delta, 0, f);
    onChange(next);
  };
  return (
    <div className="field-list">
      {fields.map((f, i) => (
        <span key={f} className="field-chip">
          <button
            className="field-chip-move"
            aria-label={`Move ${fieldLabel(f)} left`}
            disabled={i === 0}
            onClick={() => move(i, -1)}
          >
            ‹
          </button>
          <span className="field-chip-label">{fieldLabel(f)}</span>
          <button
            className="field-chip-move"
            aria-label={`Move ${fieldLabel(f)} right`}
            disabled={i === fields.length - 1}
            onClick={() => move(i, 1)}
          >
            ›
          </button>
          <button
            className="field-chip-remove"
            aria-label={`Remove ${fieldLabel(f)}`}
            disabled={fields.length <= min}
            onClick={() => onChange(fields.filter((x) => x !== f))}
          >
            ×
          </button>
        </span>
      ))}
      <AddFieldSelect exclude={fields} onAdd={(f) => onChange([...fields, f])} />
    </div>
  );
}
