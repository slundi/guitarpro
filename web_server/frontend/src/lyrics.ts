// Lyrics from another track (Roadmap-web Part 10.2): show a vocal track's
// lyrics on another track (e.g. the guitar you practise), synced by bar and
// position in the bar.
//
// alphaTab renders from its own parse of the file, so this works on the
// client-side alphaTab model. Pure functions only — no DOM, no alphaTab
// runtime — so they can be unit tested with vitest; `main.ts` wires them.

import type { FlagStorage } from "./practice";
import type { TrackInfo } from "./tracks";

/** The part of an alphaTab `Beat` the projection reads and writes. */
export interface LyricBeat {
  /** Start within its bar, in MIDI ticks. */
  readonly playbackStart: number;
  /** alphaTab's placeholder in a voice with no beat: nothing is drawn. */
  readonly isEmpty: boolean;
  /** Line `i` of the lyrics on this beat; `null` for none. */
  lyrics: string[] | null;
}

/** A track's beats in one bar: voice 1 of its first staff (where Guitar
 * Pro keeps lyrics). */
export type LyricBar = readonly LyricBeat[];

/** Lyrics for each beat of each bar (`null`: none). */
export type BarLyrics = (string[] | null)[][];

export interface ProjectionStats {
  /** Syllables placed on a target beat (merged ones included). */
  copied: number;
  /** Placed syllables joined to one already on their target beat. */
  merged: number;
  /** Syllables in a bar where the target has no beat. */
  dropped: number;
}

export interface Projection {
  /** The target's new lyrics, bar by bar, beat by beat. */
  lyrics: BarLyrics;
  stats: ProjectionStats;
}

/** Two syllables on one beat: after a split word's hyphen they stay joined
 * ("ex-" + "am" → "ex-am"), else they're separate words. */
export function joinSyllables(previous: string, next: string): string {
  if (!previous) return next;
  if (!next) return previous;
  return previous.endsWith("-") ? `${previous}${next}` : `${previous} ${next}`;
}

/** The target beat (its index in the bar) a syllable starting at `start`
 * goes to: the latest drawn beat starting at or before it — rests too,
 * so the lyrics follow the bar even where the target doesn't play. A
 * syllable before every beat goes to the first; `null` when the bar has
 * no drawn beat. */
export function targetBeatIndex(bar: LyricBar, start: number): number | null {
  let found: number | null = null;
  let first: number | null = null;
  bar.forEach((beat, index) => {
    if (beat.isEmpty) return;
    first ??= index;
    if (beat.playbackStart <= start) found = index;
  });
  return found ?? first;
}

/** The lyrics `target` shows with `source`'s syllables, bar by bar: each
 * line of each syllable goes to its target beat; the target's own lyrics
 * are replaced. */
export function projectLyrics(source: readonly LyricBar[], target: readonly LyricBar[]): Projection {
  const stats: ProjectionStats = { copied: 0, merged: 0, dropped: 0 };
  const lyrics: BarLyrics = target.map((bar) => bar.map(() => null));
  let lineCount = 0;
  source.forEach((sourceBar, barIndex) => {
    const targetBar = target[barIndex] ?? [];
    for (const sourceBeat of sourceBar) {
      sourceBeat.lyrics?.forEach((raw, line) => {
        const syllable = raw.trim();
        if (!syllable) return;
        const beatIndex = targetBeatIndex(targetBar, sourceBeat.playbackStart);
        if (beatIndex === null) {
          stats.dropped += 1;
          return;
        }
        const lines = (lyrics[barIndex][beatIndex] ??= []);
        while (lines.length <= line) lines.push("");
        if (lines[line]) stats.merged += 1;
        lines[line] = joinSyllables(lines[line], syllable);
        stats.copied += 1;
        lineCount = Math.max(lineCount, line + 1);
      });
    }
  });
  // Every beat with lyrics has all the lines, as alphaTab's own import does.
  for (const bar of lyrics) {
    for (const lines of bar) {
      while (lines && lines.length < lineCount) lines.push("");
    }
  }
  return { lyrics, stats };
}

/** A copy of the bars' lyrics, to restore them later. */
export function snapshotLyrics(bars: readonly LyricBar[]): BarLyrics {
  return bars.map((bar) => bar.map((beat) => (beat.lyrics ? [...beat.lyrics] : null)));
}

/** Set the bars' lyrics (from `projectLyrics` or `snapshotLyrics`); beats
 * past `lyrics` get none. Each beat gets its own copy. */
export function writeLyrics(bars: readonly LyricBar[], lyrics: BarLyrics): void {
  bars.forEach((bar, barIndex) => {
    bar.forEach((beat, beatIndex) => {
      const lines = lyrics[barIndex]?.[beatIndex] ?? null;
      beat.lyrics = lines ? [...lines] : null;
    });
  });
}

/** The bars' beats with other lyrics (e.g. a track's own, kept while
 * another's are shown), to project from without touching the beats. */
export function withLyrics(bars: readonly LyricBar[], lyrics: BarLyrics): LyricBar[] {
  return bars.map((bar, barIndex) =>
    bar.map((beat, beatIndex) => ({
      playbackStart: beat.playbackStart,
      isEmpty: beat.isEmpty,
      lyrics: lyrics[barIndex]?.[beatIndex] ?? null,
    })),
  );
}

function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

/** What a projection did, for its notice and the control's tooltip. */
export function projectionSummary(sourceName: string, stats: ProjectionStats): string {
  const head = `Lyrics from ${sourceName}`;
  if (stats.copied === 0 && stats.dropped === 0) return `${head}: no syllables found`;
  const parts: string[] = [];
  if (stats.merged > 0) parts.push(`${plural(stats.merged, "syllable")} merged`);
  if (stats.dropped > 0) {
    parts.push(stats.merged > 0 ? `${stats.dropped} dropped` : `${plural(stats.dropped, "syllable")} dropped`);
  }
  if (parts.length === 0) parts.push(plural(stats.copied, "syllable"));
  return `${head}: ${parts.join(", ")}`;
}

/** Whether a projection deserves a notice: something was merged, dropped,
 * or there was nothing to copy. */
export function needsNotice(stats: ProjectionStats): boolean {
  return stats.merged > 0 || stats.dropped > 0 || stats.copied === 0;
}

/** The tracks `target` can take lyrics from: the others with lyrics. */
export function lyricSourcesFor(infos: readonly TrackInfo[], target: number): TrackInfo[] {
  return infos.filter((info) => info.index !== target && info.has_lyrics === true);
}

/** Whether a track gets the "Lyrics from" control: not a drum track, and
 * another track has lyrics. */
export function showsLyricsControl(info: TrackInfo, infos: readonly TrackInfo[]): boolean {
  return !info.is_percussion && lyricSourcesFor(infos, info.index).length > 0;
}

export const PREF_LYRICS_FROM = "lyricsFrom";

/** Stored choices: file name → target track index → source track index. */
type StoredChoices = Record<string, Record<string, number>>;

function readChoices(storage: FlagStorage | null): StoredChoices {
  try {
    const parsed: unknown = JSON.parse(storage?.getItem(PREF_LYRICS_FROM) ?? "{}");
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? (parsed as StoredChoices) : {};
  } catch {
    return {};
  }
}

/** The remembered sources of a file's tracks (target → source); invalid
 * entries are skipped. */
export function loadLyricChoices(storage: FlagStorage | null, fileName: string): Map<number, number> {
  const choices = new Map<number, number>();
  const stored = readChoices(storage)[fileName];
  if (!stored || typeof stored !== "object") return choices;
  for (const [key, value] of Object.entries(stored)) {
    const target = Number(key);
    if (Number.isInteger(target) && target >= 0 && Number.isInteger(value) && value >= 0) {
      choices.set(target, value);
    }
  }
  return choices;
}

/** Remember (or with `null`, forget) a track's source for a file; a
 * failing storage only loses the preference. */
export function saveLyricChoice(
  storage: FlagStorage | null,
  fileName: string,
  target: number,
  source: number | null,
): void {
  const all = readChoices(storage);
  const forFile = { ...(all[fileName] ?? {}) };
  if (source === null) delete forFile[String(target)];
  else forFile[String(target)] = source;
  if (Object.keys(forFile).length > 0) all[fileName] = forFile;
  else delete all[fileName];
  try {
    storage?.setItem(PREF_LYRICS_FROM, JSON.stringify(all));
  } catch {
    // Storage unavailable: keep the in-memory state only.
  }
}
