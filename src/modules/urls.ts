import { convertFileSrc } from "@tauri-apps/api/core";

/**
 * URL of a file in a module's folder: module://localhost/<id>/<path>
 * (http://module.localhost/… on Windows). `@data/<path>` is a file in the
 * module's data folder.
 */
export function moduleFileUrl(moduleId: string, path: string): string {
  const base = convertFileSrc("", "module");
  const encoded = path.split(/[\\/]/).filter(Boolean).map(encodeURIComponent).join("/");
  return `${base}${encodeURIComponent(moduleId)}/${encoded}`;
}
