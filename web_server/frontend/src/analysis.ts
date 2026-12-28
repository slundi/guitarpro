// Analysis panels (Roadmap-web Part 5): repeats, form and fingering — the
// server's JSON, the texts and colors the sidebar shows, and the geometry
// the score overlays are drawn from.
//
// Pure functions only — no DOM, no alphaTab runtime — so they can be unit
// tested with vitest. `main.ts` renders them.

// ── Repeats (`GET /api/score/:id/analysis/repeats`) ──────────────────────────

export interface RepeatsBlock {
  open_bar: number;
  close_bar: number;
  /** Passes as written on the repeat close. */
  total_plays: number;
  /** Passes as played: raised to the last ending's number for a repeat with endings. */
  plays: number;
  volta_bars: Array<{ bar: number; endings: number[] }>;
}

export interface SimileRun {
  track: string;
  /** `"5"` or `"5-8"`. */
  bars: string;
  source_bars?: string;
  kind: string;
}

export interface RepeatsData {
  written_measures: number;
  sounding_measures: number;
  sounding_includes_jumps: boolean;
  /** Jumps the sequence can't follow (D.S.S., double coda, D.S. without a segno) were skipped. */
  sounding_skips_jumps: boolean;
  /** The repeats don't resolve to an end: the sequence was cut short. */
  sounding_truncated: boolean;
  navigation_events: Array<{
    bar: number;
    repeat_open: boolean;
    repeat_close?: number;
    /** Passes the close plays (`repeat_close` is as written). */
    repeat_plays?: number;
    volta?: number[];
    /** One sign, as the GP reader kept it before `directions` (GP files only). */
    direction?: string;
    /** Every direction sign in the bar. */
    directions?: string[];
    marker?: string;
  }>;
  repeat_blocks: RepeatsBlock[];
  play_sequence: Array<{ bar: number; pass: number }>;
  /** The server lists only the first bars of a very long sequence. */
  play_sequence_truncated: boolean;
  simile_runs: SimileRun[];
}

/** Palette for repeat blocks. */
export const BLOCK_COLORS = [
  "#e74c3c", "#3498db", "#2ecc71", "#e67e22", "#9b59b6",
  "#1abc9c", "#e91e63", "#ff9800", "#00bcd4", "#8bc34a",
];

/** The color of the `index`-th repeat block (the palette wraps). */
export function blockColor(index: number): string {
  return BLOCK_COLORS[index % BLOCK_COLORS.length];
}

/** "s" unless there's exactly one. */
function plural(count: number): string {
  return count !== 1 ? "s" : "";
}

/** Whether the score has anything to say about repeats. */
export function hasRepeatInfo(data: RepeatsData): boolean {
  return data.repeat_blocks.length > 0 || data.sounding_measures !== data.written_measures;
}

/** "2 blocks · 40 sounding bars (incl. jumps)". */
export function repeatsSummary(data: RepeatsData): string {
  const blocks = data.repeat_blocks.length;
  return (
    `${blocks} block${plural(blocks)} · ` +
    `${data.sounding_measures} sounding bars` +
    (data.sounding_includes_jumps ? " (incl. jumps)" : "") +
    (data.sounding_skips_jumps
      ? " (without jumps that can't be followed: D.S.S., double coda, D.S. without a segno)"
      : "") +
    (data.sounding_truncated ? " (cut short: the repeats don't resolve to an end)" : "")
  );
}

/** A block's sidebar line and, when it has endings, their tooltip. */
export function blockLabel(block: RepeatsBlock): { text: string; title: string | null } {
  let text = `Bars ${block.open_bar}–${block.close_bar} ×${block.plays}`;
  if (block.volta_bars.length === 0) return { text, title: null };
  text += ` (${block.volta_bars.length} volta)`;
  const title = block.volta_bars
    .map((volta) => `[${volta.endings.join(",")}] bar ${volta.bar}`)
    .join(", ");
  return { text, title };
}

/** "3 simile runs:". */
export function simileHeading(runs: SimileRun[]): string {
  return `${runs.length} simile run${plural(runs.length)}:`;
}

/** A simile run's sidebar line and tooltip. */
export function simileLabel(run: SimileRun): { text: string; title: string } {
  return {
    text: `${run.track}: bars ${run.bars}`,
    title: `source: ${run.source_bars ? `bars ${run.source_bars}` : "none"} · ${run.kind}`,
  };
}

/** `"5-8"` → `[5, 8]`, `"5"` → `[5, 5]`; `null` when it isn't a bar. */
export function parseBarRange(bars: string): [number, number] | null {
  const [first, last] = bars.split("-");
  const start = parseInt(first);
  if (isNaN(start)) return null;
  const end = parseInt(last ?? first);
  return [start, isNaN(end) ? start : end];
}

/** The bars that get a `%` glyph: every bar of every run, once, in order. */
export function simileBars(runs: SimileRun[]): number[] {
  const bars = new Set<number>();
  for (const run of runs) {
    const range = parseBarRange(run.bars);
    if (!range) continue;
    for (let bar = range[0]; bar <= range[1]; bar++) bars.add(bar);
  }
  return [...bars];
}

/**
 * The play sequence as compact ranges, e.g. "1–4, 1–3 (p2), 5–8": passes
 * are shown only when some bar is played more than once; a sequence the
 * server shortened or the repeats cut short says so at the end.
 */
export function compactSequence(data: RepeatsData): string {
  const sequence = data.play_sequence;
  if (!sequence.length) return "(empty)";
  const multiPass = sequence.some((step) => step.pass > 1);

  const parts: string[] = [];
  let start = 0;
  while (start < sequence.length) {
    const pass = sequence[start].pass;
    let end = start;
    while (
      end + 1 < sequence.length &&
      sequence[end + 1].pass === pass &&
      sequence[end + 1].bar === sequence[end].bar + 1
    ) end++;
    const first = sequence[start].bar;
    const last = sequence[end].bar;
    const passText = multiPass ? ` (p${pass})` : "";
    parts.push(first === last ? `${first}${passText}` : `${first}–${last}${passText}`);
    start = end + 1;
  }

  const more = data.play_sequence_truncated
    ? `, … (${data.sounding_measures - sequence.length} more)`
    : "";
  const cut = data.sounding_truncated && !data.play_sequence_truncated ? ", … (cut short)" : "";
  return parts.join(", ") + more + cut;
}

// ── Rendered bars (alphaTab's bounds lookup) ─────────────────────────────────

/** A rectangle on the rendered score. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** The parts of alphaTab's `MasterBarBounds` the overlays read. */
export interface MasterBarBounds {
  /** 0-based. */
  index?: number;
  realBounds?: Rect;
  isFirstOfLine?: boolean;
}

/** The rendered master bars by 0-based measure index, and how far they reach. */
export interface IndexedBars {
  byIndex: Map<number, MasterBarBounds>;
  /** Right edge of the rightmost bar. */
  width: number;
  /** Bottom edge of the lowest bar. */
  height: number;
}

/** Index the master bars of the rendered staff systems. */
export function indexMasterBars(
  staffSystems: Array<{ bars?: MasterBarBounds[] }>,
): IndexedBars {
  const byIndex = new Map<number, MasterBarBounds>();
  let width = 0;
  let height = 0;
  for (const system of staffSystems) {
    for (const bar of system.bars ?? []) {
      const index = bar.index ?? -1;
      if (index >= 0) byIndex.set(index, bar);
      const bounds = bar.realBounds;
      if (bounds) {
        width = Math.max(width, bounds.x + bounds.w);
        height = Math.max(height, bounds.y + bounds.h);
      }
    }
  }
  return { byIndex, width, height };
}

// ── Form (`GET /api/score/:id/analysis/form`) ────────────────────────────────

export interface FormSection {
  label: string;
  bar_start: number;
  bar_end: number;
  name?: string;
}

export interface FormTrack {
  name: string;
  form: string;
  sections: FormSection[];
}

export interface FormReport {
  tracks: FormTrack[];
}

/** Base-letter palette (consistent across variants A, A', A''). */
export const FORM_COLORS = [
  "#3498db", "#e74c3c", "#2ecc71", "#e67e22",
  "#9b59b6", "#1abc9c", "#e91e63", "#ff9800",
  "#00bcd4", "#8bc34a", "#795548", "#607d8b",
];

/** A section label's color, from its first letter. */
export function formColor(label: string): string {
  const base = label.charCodeAt(0) - 65; // 'A' = 0
  return FORM_COLORS[Math.max(0, base) % FORM_COLORS.length];
}

/** The `index`-th track, else the first; `null` without tracks. */
export function formTrackAt(report: FormReport | null, index: number): FormTrack | null {
  if (!report || !report.tracks.length) return null;
  return report.tracks[index] ?? report.tracks[0];
}

/** Where bar `measure` (1-based) is among the sections, which leave gaps
 * where the track is silent: the section holding it and the ones before and
 * after, as indexes (`null` when there's none). */
export function sectionsAround(
  sections: readonly FormSection[],
  measure: number,
): { current: number | null; previous: number | null; next: number | null } {
  const found = (index: number): number | null => (index >= 0 && index < sections.length ? index : null);
  const after = sections.findIndex((section) => section.bar_start > measure);
  const started = (after < 0 ? sections.length : after) - 1;
  const inside = started >= 0 && measure <= sections[started].bar_end;
  return {
    current: inside ? started : null,
    previous: found(inside ? started - 1 : started),
    next: found(after),
  };
}

/** One sidebar line per label, in order of first appearance, with all its bars. */
export function formLabelSummary(track: FormTrack): Array<{ label: string; ranges: string }> {
  const ranges = new Map<string, string[]>();
  for (const section of track.sections) {
    const list = ranges.get(section.label) ?? [];
    list.push(`${section.bar_start}–${section.bar_end}`);
    ranges.set(section.label, list);
  }
  return [...ranges].map(([label, list]) => ({ label, ranges: list.join(", ") }));
}

/** A legend badge's text: "Chorus (B)", or just the label. */
export function sectionBadgeText(section: FormSection): string {
  return section.name ? `${section.name} (${section.label})` : section.label;
}

/** One colored rectangle on one rendered line. */
export interface FormBand extends Rect {
  label: string;
  /** The section's first band, which carries its label badge. */
  firstOfSection: boolean;
}

/**
 * The bands that cover each section: one per rendered line the section
 * spans (a new line starts at a bar alphaTab marks `isFirstOfLine`).
 */
export function buildFormBands(
  sections: FormSection[],
  bars: Map<number, MasterBarBounds>,
): FormBand[] {
  const bands: FormBand[] = [];
  for (const section of sections) {
    let current: Rect | null = null;
    let firstBand = true;
    for (let index = section.bar_start - 1; index < section.bar_end; index++) {
      const bar = bars.get(index);
      const bounds = bar?.realBounds;
      if (!bar || !bounds) continue;
      const lineBreak = bar.isFirstOfLine === true && index !== section.bar_start - 1;
      if (current === null || lineBreak) {
        if (current !== null) {
          bands.push({ ...current, label: section.label, firstOfSection: firstBand });
          firstBand = false;
        }
        current = { x: bounds.x, y: bounds.y, w: bounds.w, h: bounds.h };
      } else {
        const right = Math.max(current.x + current.w, bounds.x + bounds.w);
        const bottom = Math.max(current.y + current.h, bounds.y + bounds.h);
        current.w = right - current.x;
        current.h = bottom - current.y;
      }
    }
    if (current !== null) {
      bands.push({ ...current, label: section.label, firstOfSection: firstBand });
    }
  }
  return bands;
}

// ── Fingering (`GET /api/score/:id/analysis/fingering`) ──────────────────────

export interface FingerAssignment {
  /** Where the note starts: ticks from the bar start, 960 per quarter, as
   * alphaTab's `Beat.displayStart`. */
  onset: number;
  /** 1 = the lowest string, as alphaTab's `Note.string`. */
  string: number;
  fret: number;
  finger: number;
  role: string;
  position_shift: boolean;
}

export interface FingeringReport {
  tracks: Array<{
    name: string;
    measures: Array<{ measure: number; assignments: FingerAssignment[] }>;
  }>;
}

/** localStorage key of the finger colors (Settings › Score & tabs). */
export const PREF_FINGER_COLORS = "fingerColors";

/** Index, middle, ring, pinky. */
export const DEFAULT_FINGER_COLORS: readonly string[] = ["#3498db", "#2ecc71", "#e67e22", "#e74c3c"];

/** The colors in use. Index 0 unused; 1 = index … 4 = pinky. */
export const FINGER_COLORS = ["", ...DEFAULT_FINGER_COLORS];

/** `value` as the four colors, `#rrggbb` in lower case; `undefined` for
 * anything else. */
export function fingerColorsFrom(value: unknown): string[] | undefined {
  if (!Array.isArray(value) || value.length !== DEFAULT_FINGER_COLORS.length) return undefined;
  const valid = value.every((color) => typeof color === "string" && /^#[0-9a-f]{6}$/i.test(color));
  return valid ? (value as string[]).map((color) => color.toLowerCase()) : undefined;
}

/** The stored colors; the defaults for none or a broken value. */
export function parseFingerColors(stored: string | null): string[] {
  try {
    return fingerColorsFrom(JSON.parse(stored ?? "null")) ?? [...DEFAULT_FINGER_COLORS];
  } catch {
    return [...DEFAULT_FINGER_COLORS];
  }
}

/** Use `colors` (index to pinky) from now on. */
export function setFingerColors(colors: readonly string[]): void {
  FINGER_COLORS.splice(1, DEFAULT_FINGER_COLORS.length, ...colors);
}
export const FINGER_NAMES = ["", "Index", "Middle", "Ring", "Pinky"];

/** A finger's color; grey for one past the palette. */
export function fingerColor(finger: number): string {
  return FINGER_COLORS[finger] ?? "#888";
}

/** Track index → measure (1-based) → `"onset:string:fret"` → assignment.
 * The onset tells a note from the same one played again in the bar, which
 * may get another finger. */
export type FingeringLookup = Map<number, Map<number, Map<string, FingerAssignment>>>;

function noteKey(onset: number, string: number, fret: number): string {
  return `${onset}:${string}:${fret}`;
}

/** The assignment lookup a rendered note is matched against. */
export function buildFingeringLookup(report: FingeringReport | null): FingeringLookup {
  const lookup: FingeringLookup = new Map();
  if (!report) return lookup;
  report.tracks.forEach((track, trackIndex) => {
    const measures = new Map<number, Map<string, FingerAssignment>>();
    for (const measure of track.measures) {
      const notes = new Map<string, FingerAssignment>();
      for (const assignment of measure.assignments) {
        notes.set(noteKey(assignment.onset, assignment.string, assignment.fret), assignment);
      }
      measures.set(measure.measure, notes);
    }
    lookup.set(trackIndex, measures);
  });
  return lookup;
}

/** The assignment of the note on `string` (1 = lowest) / `fret` whose beat
 * is written at `onset` (alphaTab's `Beat.displayStart`) in `measure`
 * (1-based), if any. A grace note (`onset` null) has none. */
export function findAssignment(
  lookup: FingeringLookup,
  trackIndex: number,
  measure: number,
  onset: number | null,
  string: number,
  fret: number,
): FingerAssignment | undefined {
  if (onset === null) return undefined;
  return lookup.get(trackIndex)?.get(measure)?.get(noteKey(onset, string, fret));
}

/** The onset an alphaTab beat's notes are fingered at: its written start,
 * `null` for a grace beat (the library fingers no grace note). */
export function beatOnset(beat: { displayStart: number; graceType: number }): number | null {
  return beat.graceType === 0 ? beat.displayStart : null;
}

/** Whether any track has a fingering to show. */
export function hasFingering(report: FingeringReport | null): boolean {
  return report?.tracks.some((track) => track.measures.length > 0) ?? false;
}

/** How fingering shows: a small badge beside each note (the notes stay
 * visible), or alphaTab's own drawing — the note heads and fret numbers in
 * the finger's color, the number engraved beside the notation head. */
export type FingeringStyle = "beside" | "colored";
export const PREF_FINGERING_STYLE = "fingeringStyle";
export const DEFAULT_FINGERING_STYLE: FingeringStyle = "colored";

export function parseFingeringStyle(raw: string | null | undefined): FingeringStyle {
  return raw === "beside" || raw === "colored" ? raw : DEFAULT_FINGERING_STYLE;
}

export interface Badge {
  cx: number;
  cy: number;
  radius: number;
  fontSize: number;
}

/** Where a finger badge goes for a note whose head (or tab fret number)
 * fills `head`: to its left, a little above its middle, never on it. Sized
 * from the head, so it follows the zoom and stays inside a staff space in
 * chords. */
export function besideBadge(head: Rect): Badge {
  const radius = Math.min(7, Math.max(3.5, head.h * 0.45));
  return {
    cx: head.x - radius - 1,
    cy: head.y + head.h / 2 - radius * 0.35,
    radius,
    fontSize: Math.round(radius * 1.45 * 10) / 10,
  };
}

/** `#rrggbb` as red, green, blue (0–255); `null` for anything else. */
export function hexToRgb(hex: string): [number, number, number] | null {
  const match = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex.trim());
  if (!match) return null;
  return [parseInt(match[1], 16), parseInt(match[2], 16), parseInt(match[3], 16)];
}
