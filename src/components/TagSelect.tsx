import type { PickerOptions } from "../hooks/useLibrary";
import { ownValue } from "../utils/fields";

interface TagSelectProps {
  value: string;
  options: PickerOptions;
  onChange: (name: string) => void;
  /** Display text for option values that aren't tag names (e.g. "<Date Added>"). */
  labels?: Record<string, string>;
  "aria-label"?: string;
}

const DIVIDER = "────────────";

/** Tag picker: common tags first, a divider, then every other tag A–Z. */
export function TagSelect({ value, options, onChange, labels, ...rest }: TagSelectProps) {
  const { pinned, rest: others } = options;
  // Keep a stale value visible until the store falls back to a valid one.
  const missing = !pinned.includes(value) && !others.includes(value);
  const option = (name: string) => (
    <option key={name} value={name}>
      {(labels && ownValue(labels, name)) ?? name}
    </option>
  );
  return (
    <select value={value} onChange={(e) => onChange(e.currentTarget.value)} {...rest}>
      {missing && option(value)}
      {pinned.map(option)}
      {pinned.length > 0 && others.length > 0 && (
        <option disabled value="" aria-hidden="true">
          {DIVIDER}
        </option>
      )}
      {others.map(option)}
    </select>
  );
}
