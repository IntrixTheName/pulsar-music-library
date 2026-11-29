// Path templates, shared by Sync (Place) and the Library Manager
// (Organize, Inbox): "{albumartist}/{album}/[{disc}-]{track} {title}".
//
// - `{field}`: a field's id or its name in Settings › Library › Tags, in any
//   letter case. `{field|default}` uses the default when the field is empty:
//   `{Grouping|_Ungrouped}`.
// - `[…]`: a section that disappears when a token in it is empty.
// - `/` separates folders. Values never create folders.

/** What a template reads. Keys of `values` are lower case. */
export interface PathSource {
  path: string;
  /** Field id (lower case) → values. */
  values: Map<string, string[]>;
  /** A field's name (lower case) → its id (lower case), for a renamed custom field such as `{Series}`. */
  names?: Map<string, string>;
}

const ALIASES: Record<string, string> = {
  albumartist: "album_artist",
  track: "track_number",
  tracknumber: "track_number",
  tracktotal: "track_total",
  disc: "disc_number",
  discnumber: "disc_number",
  disctotal: "disc_total",
};

/** The id a template or a step means by `name`. */
export function fieldKey(name: string): string {
  return aliasOf(name) ?? name.trim().toLowerCase();
}

/** The canonical spelling of an alias, for writing it back ("albumartist" → "album_artist"). */
export function aliasOf(name: string): string | undefined {
  const k = name.trim().toLowerCase().replace(/[\s_]/g, "");
  return Object.hasOwn(ALIASES, k) ? ALIASES[k] : undefined;
}

function fileStem(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  return name.replace(/\.[^.]+$/, "");
}

function valuesOf(t: PathSource, name: string): string[] {
  const key = fieldKey(name);
  const direct = t.values.get(key);
  if (direct) return direct;
  const id = t.names?.get(name.trim().toLowerCase());
  return (id !== undefined ? t.values.get(id) : undefined) ?? [];
}

/** "{Grouping|_Ungrouped}"'s two parts. */
function splitToken(token: string): { name: string; fallback: string } {
  const i = token.indexOf("|");
  return i < 0 ? { name: token, fallback: "" } : { name: token.slice(0, i), fallback: token.slice(i + 1).trim() };
}

/** A token's text: "" when the field is empty and it has no default. */
export function tokenValue(t: PathSource, token: string): string {
  const { name, fallback } = splitToken(token);
  const key = fieldKey(name);
  if (key === "filename") return fileStem(t.path);
  let values = valuesOf(t, name);
  if (key === "album_artist" && !values.length) values = valuesOf(t, "artist");
  if (key === "title" && !values.length) values = [fileStem(t.path)];
  const v = values.filter((x) => x.trim()).join(", ");
  if (!v) return fallback;
  if (key === "track_number" || key === "disc_number") {
    const n = parseInt(v, 10);
    if (Number.isFinite(n) && String(n) === v.replace(/^0+(?=\d)/, "")) return key === "track_number" ? String(n).padStart(2, "0") : String(n);
  }
  if (key === "year") return v.slice(0, 4);
  return v;
}

const RESERVED = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/i;

/** One path component that Windows, FAT32 and exFAT accept. */
export function safeName(text: string): string {
  let s = text
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/[. ]+$/, "");
  if (!s) s = "_";
  if (RESERVED.test(s.split(".")[0])) s += "_";
  if (s.length > 120) s = s.slice(0, 120).trim().replace(/[. ]+$/, "") || "_";
  return s;
}

/**
 * The template filled in: `[…]` sections disappear when a token in them is
 * empty; `/` separates folders. Token values never create folders.
 */
export function placePath(t: PathSource, template: string): string {
  const fill = (text: string) => text.replace(/\{([^{}]+)\}/g, (_, token: string) => tokenValue(t, token).replace(/[/\\]/g, "_"));
  const withSections = template.replace(/\[([^\[\]]*)\]/g, (_, inner: string) => {
    const tokens = [...inner.matchAll(/\{([^{}]+)\}/g)].map((m) => m[1]);
    return tokens.some((token) => !tokenValue(t, token)) ? "" : inner;
  });
  // Filled first: a value or default holding "/" is one name, not two folders.
  return fill(withSections)
    .split("/")
    .filter((part) => part.trim())
    .map((part) => {
      const s = safeName(part);
      return s === "_" ? "Unknown" : s;
    })
    .join("/");
}

/**
 * The tokens outside `[…]` sections with nothing to fill them. Moving a file
 * with one would silently drop that level of its path, so the Library Manager
 * lists such a file instead of placing it.
 */
export function missingTokens(t: PathSource, template: string): string[] {
  const outside = template.replace(/\[[^\[\]]*\]/g, "");
  const tokens = [...outside.matchAll(/\{([^{}]+)\}/g)].map((m) => m[1]);
  return [...new Set(tokens.filter((token) => !tokenValue(t, token)))];
}
