// Playing a recording instead of the synthesizer (Roadmap-audio-sync phase
// 2): what the server says of the recordings, and the sync map that makes
// the cursor follow one. No DOM.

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

/** What of alphaTab's tick cache a score's length is read from. */
export interface PlayedBar {
  start: number;
  end: number;
  tempoChanges: ReadonlyArray<{ tick: number; tempo: number }>;
  masterBar: { index: number };
}

const TICKS_PER_QUARTER = 960;

/** The written length of the score in milliseconds, bars as played. */
export function scoreMilliseconds(bars: readonly PlayedBar[]): number {
  let tempo = 120;
  let total = 0;
  for (const bar of bars) {
    let from = bar.start;
    for (const change of bar.tempoChanges) {
      const at = Math.min(Math.max(change.tick, from), bar.end);
      total += ((at - from) * 60_000) / (tempo * TICKS_PER_QUARTER);
      from = at;
      if (change.tempo > 0) tempo = change.tempo;
    }
    total += ((bar.end - from) * 60_000) / (tempo * TICKS_PER_QUARTER);
  }
  return total;
}

export interface SyncPoint {
  barIndex: number;
  barOccurence: number;
  barPosition: number;
  millisecondOffset: number;
}

/** The recording's time as the score's: its start and its end. Without sync
 * points alphaTab's cursor ignores the playback speed, and with one it
 * ignores tempo changes. */
export function identitySyncPoints(bars: readonly PlayedBar[]): SyncPoint[] {
  const last = bars[bars.length - 1];
  if (!last) return [];
  const occurrences = bars.filter((bar) => bar.masterBar.index === last.masterBar.index).length;
  return [
    { barIndex: bars[0]!.masterBar.index, barOccurence: 0, barPosition: 0, millisecondOffset: 0 },
    {
      barIndex: last.masterBar.index,
      barOccurence: occurrences - 1,
      barPosition: 1,
      millisecondOffset: scoreMilliseconds(bars),
    },
  ];
}
