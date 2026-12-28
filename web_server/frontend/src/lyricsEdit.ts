// Lyrics written into the score file itself (Roadmap-web 22.5): the lyrics
// a track shows from another (10.2) saved as its own, or a track's lyrics
// removed (one line or all). The server's outcomes, what the confirmation
// says beside the shared file edit lines (fileEdit.ts), and the lines the
// "Remove lyrics…" dialog lists. Pure.

import { joinSyllables, type LyricBar } from "./lyrics";

/** What saving a projection makes (the check's and the save's outcome). */
export interface Projected {
  target: number;
  source: number;
  target_name: string;
  source_name: string;
  /** The target had lyrics of its own, replaced. */
  replaced: boolean;
  copied: number;
  merged: number;
  dropped: number;
  /** GP4–5 keep one lyric track: the source loses its lyrics. */
  source_loses: boolean;
  /** GP4–5: syllables on the target's rests, moved to its next note. */
  moved: number;
}

/** What removing lyrics makes. */
export interface Cleared {
  track: number;
  name: string;
  /** One line (0-based), or `null` for all. */
  line: number | null;
}

/** File extensions whose lyrics can't be written: GP3 has none, our
 * MuseScore writer writes none. */
const NO_LYRICS = new Set(["gp3", "mscz", "abc"]);

/** The extension of a file name, lower case ("" for none). */
export function extensionOf(fileName: string | null): string {
  const dot = fileName?.lastIndexOf(".") ?? -1;
  return fileName && dot > 0 ? fileName.slice(dot + 1).toLowerCase() : "";
}

/** Whether a file of this name may get lyrics written into it. */
export function canWriteLyrics(fileName: string | null): boolean {
  const ext = extensionOf(fileName);
  return ext !== "" && !NO_LYRICS.has(ext);
}

/** What else saving a projection does, in the order shown. */
export type ProjectNote =
  | { kind: "replaced" }
  | { kind: "sourceLoses"; source: string }
  | { kind: "moved"; count: number }
  | { kind: "merged"; count: number }
  | { kind: "dropped"; count: number };

export function projectNotes(projected: Projected): ProjectNote[] {
  const notes: ProjectNote[] = [];
  if (projected.replaced) notes.push({ kind: "replaced" });
  if (projected.source_loses) notes.push({ kind: "sourceLoses", source: projected.source_name });
  if (projected.moved > 0) notes.push({ kind: "moved", count: projected.moved });
  if (projected.merged > 0) notes.push({ kind: "merged", count: projected.merged });
  if (projected.dropped > 0) notes.push({ kind: "dropped", count: projected.dropped });
  return notes;
}

/** A lyric line of a track, as the "Remove lyrics…" dialog lists it. */
export interface LyricLineChoice {
  /** 0-based. */
  line: number;
  /** Its first words ("Sun-ny day …"). */
  words: string;
}

/** How many syllables a line's preview shows. */
const PREVIEW_SYLLABLES = 8;

/** The track's lyric lines that have a syllable, each with its first
 * words, from its beats (voice 1, bar by bar). */
export function lyricLines(bars: readonly LyricBar[]): LyricLineChoice[] {
  const lines = new Map<number, { text: string; count: number; more: boolean }>();
  for (const bar of bars) {
    for (const beat of bar) {
      (beat.lyrics ?? []).forEach((raw, line) => {
        const syllable = raw.trim();
        if (!syllable) return;
        const found = lines.get(line) ?? { text: "", count: 0, more: false };
        if (found.count < PREVIEW_SYLLABLES) {
          found.text = joinSyllables(found.text, syllable);
          found.count += 1;
        } else {
          found.more = true;
        }
        lines.set(line, found);
      });
    }
  }
  return [...lines.entries()]
    .sort(([left], [right]) => left - right)
    .map(([line, found]) => ({ line, words: found.more ? `${found.text} …` : found.text }));
}

/** Whether a track's beats carry a syllable. */
export function hasLyrics(bars: readonly LyricBar[]): boolean {
  return lyricLines(bars).length > 0;
}

/** The download of a GPX copy with `target` showing `source`'s lyrics: the
 * file left alone (the alternative GP4–5 offer). */
export function gpxCopyUrl(sessionId: string, target: number, source: number): string {
  return `/api/score/${sessionId}/download?format=gpx&lyrics_from=${encodeURIComponent(`${target}:${source}`)}`;
}
