// The Files dialog's folder browser (Roadmap-web 7.1): `GET /api/files`
// and the breadcrumbs above the listing.
//
// Pure functions only — no DOM — so they can be unit tested with vitest.
// `main.ts` renders them.

import { pathParts, pathRoot, rootLabel, separatorOf } from "./paths";
import type { NamedStyle } from "./tracks";

/** An entry of `GET /api/files`. */
export interface FileEntry {
  name: string;
  path: string;
  size: number;
  /** Seconds since the Unix epoch. */
  modified: number;
  is_dir: boolean;
  /** The tracks' playing styles (drums and silent tracks left out), when
   * the file is indexed as it is now; absent otherwise. */
  tracks?: NamedStyle[];
}

export interface Listing {
  current: string;
  entries: FileEntry[];
}

/** The listing URL of `path`; the server's root when empty. */
export function filesUrl(path: string): string {
  return path ? `/api/files?path=${encodeURIComponent(path)}` : "/api/files";
}

/** One breadcrumb: its text, the folder it opens, and whether it's the current one. */
export interface Breadcrumb {
  label: string;
  path: string;
  current: boolean;
}

/** The root ("/", "C:", "\\server\share"), then one crumb per folder of
 * `current` (the last one being it). A crumb's path is written like
 * `current` (a `\\?\` prefix kept), so the server resolves it the same. */
export function breadcrumbs(current: string): Breadcrumb[] {
  const root = pathRoot(current) || "/";
  const separator = separatorOf(current);
  const crumbs: Breadcrumb[] = [{ label: rootLabel(root), path: root, current: false }];
  const parts = pathParts(current);
  let path = root;
  parts.forEach((part, index) => {
    const ended = separator === "/" ? path.endsWith("/") : /[\\/]$/.test(path);
    path += (ended ? "" : separator) + part;
    crumbs.push({ label: part, path, current: index === parts.length - 1 });
  });
  return crumbs;
}

/** 📁 for a folder, 🎵 for a score. */
export function entryIcon(entry: FileEntry): string {
  return entry.is_dir ? "📁" : "🎵";
}
