// Playing a recording instead of the synthesizer (Roadmap-audio-sync phase
// 2): what the server says of the recordings. No DOM.

import type { Anchor } from "./audioSync";

/** A linked recording (`GET /api/audio/links`). */
export interface AudioLink {
  /** The audio index's id; null when the file isn't indexed any more. */
  id: number | null;
  path: string;
  title: string | null;
  artist: string | null;
  duration_ms: number | null;
  is_default: boolean;
  /** It plays instead of the synthesizer when the score is opened. */
  active: boolean;
  missing: boolean;
  tempo_factor: number;
  anchors: Anchor[];
  /** The score's bars when the sync was last saved. */
  bar_count: number | null;
}

/** An indexed audio file (`/api/audio/search` and `/candidates`). */
export interface AudioFile {
  id: number;
  path: string;
  title: string | null;
  artist: string | null;
  album: string | null;
  duration_ms: number | null;
  reason?: "recording" | "song" | "tags" | "title" | "name";
}

/** The default recording, if its file is there. */
export function playable(links: readonly AudioLink[]): AudioLink | null {
  return links.find((link) => link.is_default && !link.missing && link.id !== null) ?? null;
}

export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** "Artist – Title", or the file's name without tags. */
export function audioName(file: { path: string; title: string | null; artist: string | null }): string {
  if (!file.title) return fileName(file.path);
  return file.artist ? `${file.artist} – ${file.title}` : file.title;
}

export function formatDuration(milliseconds: number | null | undefined): string {
  if (milliseconds === null || milliseconds === undefined) return "–:––";
  const seconds = Math.round(milliseconds / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}
