// Duplicate scan (Roadmap-web 7.2): the server-sent events of
// `POST /api/duplicates` (read with `sse.ts`) and the texts the Files
// dialog shows for them.
//
// Pure functions only — no DOM — so they can be unit tested with vitest.
// `main.ts` renders them.

export interface DupFile {
  path: string;
  name: string;
  /** Similarity to the group's first file, 0–1. */
  similarity: number;
}

export interface DupGroup {
  files: DupFile[];
}

export type DupEvent =
  | { type: "progress"; file: string; current: number; total: number }
  | { type: "result"; groups: DupGroup[] }
  | { type: "error"; message: string };

/** The last segment of a `/` or `\` separated path. */
export function baseName(path: string): string {
  return path.split(/[/\\]/).pop() || path;
}

/** Everything before the last segment; `/` for a file at the root. */
export function parentDir(path: string): string {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return cut > 0 ? path.slice(0, cut) : "/";
}

/** "3/120: song.gp5". */
export function progressText(current: number, total: number, file: string): string {
  return `${current}/${total}: ${baseName(file)}`;
}

/** "No duplicates found." or "Found 2 groups.". */
export function resultText(groups: DupGroup[]): string {
  if (groups.length === 0) return "No duplicates found.";
  return `Found ${groups.length} group${groups.length !== 1 ? "s" : ""}.`;
}

/** The status line for any scan event. */
export function eventText(event: DupEvent): string {
  switch (event.type) {
    case "progress":
      return progressText(event.current, event.total, event.file);
    case "result":
      return resultText(event.groups);
    case "error":
      return `Error: ${event.message}`;
  }
}

/** "Group 2 · 3 files" (`index` 0-based). */
export function groupHeader(index: number, group: DupGroup): string {
  return `Group ${index + 1} · ${group.files.length} files`;
}

/** "87%" for 0.87. */
export function similarityPercent(similarity: number): string {
  return `${Math.round(similarity * 100)}%`;
}
