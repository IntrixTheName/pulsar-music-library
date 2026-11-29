// The comparison operators of auto-playlist rules, for values a module holds
// in memory (Sync's conditions). They return what the auto-playlist
// engine's SQL returns (src-tauri/src/playlists/auto.rs); `npm run test:modules`
// and a Rust test hold both to test-fixtures/comparators.json.
//
// A field may hold several values: a rule matches when any value does; "is
// not", "does not contain" and "is empty" match only when none does. As in
// SQLite, only the letters A-Z ignore case.

export type CompareOp =
  | "is"
  | "is_not"
  | "contains"
  | "not_contains"
  | "starts_with"
  | "ends_with"
  | "matches"
  | "in"
  | "is_empty"
  | "is_not_empty"
  | "greater_than"
  | "less_than";

export const COMPARE_OPS: { op: CompareOp; label: string; hint?: string }[] = [
  { op: "is", label: "is" },
  { op: "is_not", label: "is not" },
  { op: "contains", label: "contains" },
  { op: "not_contains", label: "does not contain" },
  { op: "starts_with", label: "starts with" },
  { op: "ends_with", label: "ends with" },
  { op: "matches", label: "matches", hint: "pattern: % any text, _ one character" },
  { op: "in", label: "is any of", hint: "values separated by ;" },
  { op: "is_empty", label: "is empty" },
  { op: "is_not_empty", label: "is not empty" },
  { op: "greater_than", label: "is greater than" },
  { op: "less_than", label: "is less than" },
];

/** Operators that take no value. */
export function opTakesValue(op: CompareOp): boolean {
  return op !== "is_empty" && op !== "is_not_empty";
}

/** Folds A-Z only, like SQLite's LIKE and NOCASE. */
function fold(s: string): string {
  return s.replace(/[A-Z]/g, (c) => c.toLowerCase());
}

/** SQLite's trim(): spaces only. */
function hasText(s: string): boolean {
  return s.replace(/^ +| +$/g, "") !== "";
}

/** A LIKE pattern as a regular expression over folded text. */
function likeRegex(pattern: string): RegExp {
  const body = [...fold(pattern)]
    .map((c) => (c === "%" ? "[\\s\\S]*" : c === "_" ? "[\\s\\S]" : c.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&")))
    .join("");
  return new RegExp(`^${body}$`, "u");
}

/** Text the auto-playlist engine accepts as a number. */
function asNumber(value: string): number | null {
  const n = Number(value);
  return value !== "" && Number.isFinite(n) ? n : null;
}

/** `value` looks numeric, as SQL's check on tag values (a leading number). */
function leadingNumber(value: string): number | null {
  const s = value.replace(/^ +/, "");
  if (!/^-?[0-9]/.test(s)) return null;
  const n = parseFloat(s);
  return Number.isFinite(n) ? n : null;
}

/** Compare by number when the wanted value is a number, else as text. */
function ordered(values: string[], want: string, sign: 1 | -1): boolean {
  const n = asNumber(want);
  if (n !== null) {
    return values.some((v) => {
      const m = leadingNumber(v);
      return m !== null && (sign > 0 ? m > n : m < n);
    });
  }
  const w = fold(want);
  return values.some((v) => (sign > 0 ? fold(v) > w : fold(v) < w));
}

export function compare(values: string[], op: CompareOp, value: string): boolean {
  const want = value.trim();
  const folded = values.map(fold);
  const w = fold(want);
  switch (op) {
    case "is":
      return folded.includes(w);
    case "is_not":
      return !folded.includes(w);
    case "contains":
      return folded.some((v) => v.includes(w));
    case "not_contains":
      return !folded.some((v) => v.includes(w));
    case "starts_with":
      return folded.some((v) => v.startsWith(w));
    case "ends_with":
      return folded.some((v) => v.endsWith(w));
    case "matches": {
      const re = likeRegex(want);
      return folded.some((v) => re.test(v));
    }
    case "in": {
      const list = want.split(";").map((s) => fold(s.trim())).filter(Boolean);
      return folded.some((v) => list.includes(v));
    }
    case "is_empty":
      return !values.some(hasText);
    case "is_not_empty":
      return values.some(hasText);
    case "greater_than":
      return ordered(values, want, 1);
    case "less_than":
      return ordered(values, want, -1);
  }
}
