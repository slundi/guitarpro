// An edit written into the score file itself (Roadmap-web 22.0): the
// server's check (`POST …/check`, a trial run: the edit, the file written
// and read back) tells what a save would do; the confirmation dialog
// (fileEditDialog.ts) shows it; the save sends back what the user agreed
// to. Pure rules here.

/** Bars `first..=last`, 0-based. */
export interface BarRange {
  first: number;
  last: number;
}

/** A track the edit leaves alone that the file's rewrite changes anyway
 * (what the format's writer can't keep). */
export interface TrackChange {
  /** Its index in the file as it is. */
  track: number;
  name: string;
  /** Its tuning, capo or kind of instrument. */
  setup: boolean;
  bars: BarRange[];
  lyrics: boolean;
}

/** What every check tells, besides the edit's own outcome. */
export interface EditCheckBase {
  /** The file's extension, written again in that format. */
  format: string;
  /** Writing it again loses layout, assets or styles (GP7, MuseScore). */
  lossy: boolean;
  /** A `.bak` would be made (the file's first edit). */
  backup: boolean;
  changed: TrackChange[];
  /** Bars, signatures, tempos, markers or repeats change. */
  timeline_changed: boolean;
}

export type EditCheck<T> = T & EditCheckBase;

/** The changes of a check the user agreed to, sent with the save. */
export interface Accepted {
  tracks: number[];
  timeline: boolean;
}

/** Agreeing to save after `check` accepts what it showed. */
export function acceptedOf(check: EditCheckBase): Accepted {
  return { tracks: check.changed.map((change) => change.track), timeline: check.timeline_changed };
}

/** Whether the confirmation has anything to warn about (Cancel is then the
 * default button). */
export function needsCare(check: EditCheckBase): boolean {
  return check.lossy || check.changed.length > 0 || check.timeline_changed;
}

/** Ranges shown before the rest are counted. */
const SHOWN_RANGES = 6;

/** "3–5, 9, 12" (1-based), at most a few ranges, then "…". */
export function barRangesText(bars: BarRange[]): string {
  const shown = bars.slice(0, SHOWN_RANGES).map((range) =>
    range.first === range.last ? String(range.first + 1) : `${range.first + 1}–${range.last + 1}`
  );
  if (bars.length > SHOWN_RANGES) shown.push("…");
  return shown.join(", ");
}

/** How many bars the ranges hold. */
export function barCount(bars: BarRange[]): number {
  return bars.reduce((count, range) => count + range.last - range.first + 1, 0);
}

/** What changes in a track, in the order shown. */
export type ChangePart =
  | { kind: "bars"; count: number; text: string }
  | { kind: "setup" }
  | { kind: "lyrics" };

export function changeParts(change: TrackChange): ChangePart[] {
  const parts: ChangePart[] = [];
  if (change.setup) parts.push({ kind: "setup" });
  if (change.bars.length > 0) parts.push({ kind: "bars", count: barCount(change.bars), text: barRangesText(change.bars) });
  if (change.lyrics) parts.push({ kind: "lyrics" });
  return parts;
}
