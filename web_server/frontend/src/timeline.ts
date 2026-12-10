// The track timeline (Part 13.1): every track × every bar of the score, a
// cell shaded by how busy the bar is — notes struck per quarter note on a
// fixed scale (a chord counts once), so "dark" always means fast — and a
// header with the bars, sections, markers, repeats, tempo and time
// signature changes. Pure: computed from alphaTab's model. DOM in
// timelineView.ts.

import type { FormSection } from "./analysis";

/** alphaTab's ticks per quarter note. */
export const QUARTER_TICKS = 960;

/** · none, ░ up to 1 note per quarter, ▒ up to 2, ▓ up to 4, █ more. */
export type BusyLevel = 0 | 1 | 2 | 3 | 4;

/** The bits of alphaTab's model read here. */
export interface TimelineBeat {
  isRest: boolean;
  /** 0: not a grace note. */
  graceType: number;
  /** Within the bar. */
  playbackStart: number;
  playbackDuration?: number;
  notes: ReadonlyArray<{ isTieDestination: boolean; realValue?: number; string?: number; fret?: number }>;
}
export interface TimelineTrack {
  name: string;
  staves: ReadonlyArray<{ bars: ReadonlyArray<{ voices: ReadonlyArray<{ beats: ReadonlyArray<TimelineBeat> }> } | undefined> }>;
}
export interface TimelineMasterBar {
  /** The written tick (repeats not counted). */
  start?: number;
  timeSignatureNumerator: number;
  timeSignatureDenominator: number;
  isRepeatStart: boolean;
  /** > 0: a repeat sign closes this bar, played that many times. */
  repeatCount: number;
  /** Bit `n` set: volta `n + 1` covers this bar. */
  alternateEndings: number;
  section: { marker: string; text: string } | null;
  tempoAutomations: ReadonlyArray<{ value: number }>;
  calculateDuration(): number;
}
export interface TimelineScore {
  tempo: number;
  tracks: ReadonlyArray<TimelineTrack>;
  masterBars: ReadonlyArray<TimelineMasterBar>;
}

export interface TimelineCell {
  /** Distinct moments a note starts in the bar (a chord counts once). */
  onsets: number;
  level: BusyLevel;
}

/** What the header shows above a bar. */
export interface HeaderBar {
  /** 1-based. */
  number: number;
  /** "3/4" where the time signature changes (and on bar 1). */
  timeSignature: string | null;
  /** The tempo set at this bar (and on bar 1). */
  tempo: number | null;
  marker: string | null;
  repeatStart: boolean;
  /** Times played, where a repeat sign closes the bar. */
  repeatEnd: number | null;
  /** Volta numbers covering the bar. */
  endings: number[];
}

/** A form section across bars (0-based, inclusive). */
export interface SectionSpan {
  label: string;
  name: string | null;
  first: number;
  last: number;
}

/** The level for `onsets` notes struck over `quarters` quarter notes. */
export function busyLevel(onsets: number, quarters: number): BusyLevel {
  if (onsets <= 0) return 0;
  const perQuarter = onsets / Math.max(quarters, 1e-9);
  if (perQuarter <= 1) return 1;
  if (perQuarter <= 2) return 2;
  if (perQuarter <= 4) return 3;
  return 4;
}

/** Notes struck in bar `index` of `track`: the distinct starts (all staves
 * and voices) of beats with a note that isn't tied over (grace notes don't
 * count: they lean on the next note). */
export function barOnsets(track: TimelineTrack, index: number): number {
  const starts = new Set<number>();
  for (const staff of track.staves) {
    for (const voice of staff.bars[index]?.voices ?? []) {
      for (const beat of voice.beats) {
        if (beat.isRest || beat.graceType !== 0) continue;
        if (beat.notes.some((note) => !note.isTieDestination)) starts.add(beat.playbackStart);
      }
    }
  }
  return starts.size;
}

/** Every track's cells, bar by bar. */
export function timelineCells(score: TimelineScore): TimelineCell[][] {
  const quarters = score.masterBars.map((bar) => bar.calculateDuration() / QUARTER_TICKS);
  return score.tracks.map((track) =>
    quarters.map((length, index) => {
      const onsets = barOnsets(track, index);
      return { onsets, level: busyLevel(onsets, length) };
    }),
  );
}

/** The volta numbers in a bit set (bit 0 → 1). */
export function endingNumbers(bits: number): number[] {
  const numbers: number[] = [];
  for (let bit = 0; bit < 31; bit++) {
    if (bits & (1 << bit)) numbers.push(bit + 1);
  }
  return numbers;
}

/** The header, bar by bar: changes only (the first bar says everything). */
export function headerBars(score: TimelineScore): HeaderBar[] {
  let signature = "";
  return score.masterBars.map((bar, index): HeaderBar => {
    const current = `${bar.timeSignatureNumerator}/${bar.timeSignatureDenominator}`;
    const changed = current !== signature;
    signature = current;
    const tempo = bar.tempoAutomations[0]?.value ?? (index === 0 ? score.tempo : null);
    const marker = bar.section ? bar.section.text.trim() || bar.section.marker.trim() || null : null;
    return {
      number: index + 1,
      timeSignature: changed ? current : null,
      tempo: tempo === null ? null : Math.round(tempo),
      marker,
      repeatStart: bar.isRepeatStart,
      repeatEnd: bar.repeatCount > 0 ? bar.repeatCount : null,
      endings: endingNumbers(bar.alternateEndings),
    };
  });
}

/** The form analysis' sections (1-based bars) as spans within the score. */
export function sectionSpans(sections: readonly FormSection[], barCount: number): SectionSpan[] {
  return sections.flatMap((section): SectionSpan[] => {
    const first = Math.max(section.bar_start - 1, 0);
    const last = Math.min(section.bar_end - 1, barCount - 1);
    return first <= last ? [{ label: section.label, name: section.name?.trim() || null, first, last }] : [];
  });
}

/** A cell width that keeps the grid drawable (canvases cap near 32 000 px):
 * `preferred` unless there are too many bars, never under `minimum`. */
export function fitCellWidth(barCount: number, preferred: number, minimum: number, maxWidth: number): number {
  if (barCount <= 0) return preferred;
  return Math.max(minimum, Math.min(preferred, Math.floor(maxWidth / barCount)));
}

/** Which header items fit in a row: each item's start x and width, kept
 * left to right while they don't overlap the last kept one (+ a gap). */
export function fittingItems<T extends { x: number; width: number }>(items: readonly T[], gap: number): T[] {
  const kept: T[] = [];
  let end = -Infinity;
  for (const item of [...items].sort((left, right) => left.x - right.x)) {
    if (item.x < end + gap) continue;
    kept.push(item);
    end = item.x + item.width;
  }
  return kept;
}

/** The hover text of a cell: "Lead · bar 13 · 14 notes". */
export interface CellLabelWords {
  bar(number: number): string;
  notes(count: number): string;
  empty: string;
}

export function cellLabel(trackName: string, bar: number, cell: TimelineCell, words: CellLabelWords): string {
  return [trackName, words.bar(bar + 1), cell.onsets > 0 ? words.notes(cell.onsets) : words.empty].join(" · ");
}

// ── Layout switches (Part 13.3) ─────────────────────────────────────────────
// The grid's columns come from a list of steps: the written bars (written
// order) or every bar as it's played, repeats and jumps unrolled (played
// order, from alphaTab's tick cache — what playback follows). A column is a
// step, or a run of identical steps collapsed into one "×N" block. Columns
// are a fixed width or as wide as their bars last.

/** One bar on the grid: its written bar (0-based), playback ticks, length. */
export interface TimelineStep {
  bar: number;
  start: number;
  end: number;
  seconds: number;
  /** 1 the first time the bar plays, 2 the second… */
  pass: number;
}

/** The bits of alphaTab's `MasterBarTickLookup` read here. */
export interface TickLookup {
  start: number;
  end: number;
  masterBar: { index: number };
  /** Absolute ticks; the first is at `start`. */
  tempoChanges: ReadonlyArray<{ tick: number; tempo: number }>;
}

/** Seconds from `start` to `end` at the tempo changes given. */
export function lookupSeconds(lookup: TickLookup, fallbackTempo = 120): number {
  const changes = lookup.tempoChanges.length > 0 ? lookup.tempoChanges : [{ tick: lookup.start, tempo: fallbackTempo }];
  let seconds = 0;
  changes.forEach((change, index) => {
    const from = Math.max(change.tick, lookup.start);
    const to = Math.min(changes[index + 1]?.tick ?? lookup.end, lookup.end);
    if (to > from && change.tempo > 0) seconds += ((to - from) / QUARTER_TICKS) * (60 / change.tempo);
  });
  return seconds;
}

/** Every bar in the order it plays (each pass numbered). */
export function playedSteps(lookups: readonly TickLookup[]): TimelineStep[] {
  const passes = new Map<number, number>();
  let tempo = 120;
  return lookups.map((lookup) => {
    const bar = lookup.masterBar.index;
    const pass = (passes.get(bar) ?? 0) + 1;
    passes.set(bar, pass);
    const seconds = lookupSeconds(lookup, tempo);
    tempo = lookup.tempoChanges[lookup.tempoChanges.length - 1]?.tempo ?? tempo;
    return { bar, start: lookup.start, end: lookup.end, seconds, pass };
  });
}

/** The written bars, each at its first pass (`played`); a bar never played,
 * or every bar without a tick cache, at its written tick and tempo. */
export function writtenSteps(score: TimelineScore, played: readonly TimelineStep[] | null): TimelineStep[] {
  const first = new Map<number, TimelineStep>();
  for (const step of played ?? []) if (!first.has(step.bar)) first.set(step.bar, step);
  let tempo = score.tempo > 0 ? score.tempo : 120;
  let tick = 0;
  return score.masterBars.map((masterBar, bar) => {
    tempo = masterBar.tempoAutomations[0]?.value ?? tempo;
    const duration = masterBar.calculateDuration();
    const start = masterBar.start ?? tick;
    tick = start + duration;
    const seen = first.get(bar);
    if (seen) return { ...seen, pass: 1 };
    return { bar, start, end: start + duration, seconds: (duration / QUARTER_TICKS) * (60 / tempo), pass: 1 };
  });
}

/** What a bar of a track plays — pitches (string/fret), starts, lengths, ties —
 * as a string: two bars play the same when their strings match. */
export function barContent(track: TimelineTrack, index: number): string {
  const parts: string[] = [];
  track.staves.forEach((staff, staffIndex) => {
    (staff.bars[index]?.voices ?? []).forEach((voice, voiceIndex) => {
      for (const beat of voice.beats) {
        if (beat.isRest || beat.notes.length === 0) continue;
        const notes = beat.notes
          .map((note) => `${note.realValue ?? ""}:${note.string ?? ""}:${note.fret ?? ""}${note.isTieDestination ? "~" : ""}`)
          .join(",");
        parts.push(`${staffIndex}.${voiceIndex}@${beat.playbackStart}+${beat.playbackDuration ?? ""}${beat.graceType ? "g" : ""}[${notes}]`);
      }
    });
  });
  return parts.join(" ");
}

/** Every track's bar contents, bar by bar. */
export function barContents(score: TimelineScore): string[][] {
  return score.tracks.map((track) => score.masterBars.map((_, index) => barContent(track, index)));
}

/** The time signature in force at each bar (the header names changes only). */
export function barSignatures(header: readonly HeaderBar[]): string[] {
  let current = "";
  return header.map((bar) => (current = bar.timeSignature ?? current));
}

/** Where a step comes after a jump (not the bar after the one before). */
export function isJump(steps: readonly TimelineStep[], index: number): boolean {
  return index > 0 && steps[index].bar !== steps[index - 1].bar + 1;
}

/** Whether step `index` can join the run before it: the next written bar
 * (no jump), the same notes in every track (or empty in every track), and
 * nothing in between the header would show — no marker, section or setup
 * part starting (`marks`, written bars), no repeat sign, no other volta, no
 * tempo or time signature change. */
export function joinsPrevious(
  steps: readonly TimelineStep[],
  index: number,
  header: readonly HeaderBar[],
  contents: readonly string[][],
  marks: ReadonlySet<number>,
): boolean {
  if (index <= 0 || isJump(steps, index)) return false;
  const previous = header[steps[index - 1].bar];
  const current = header[steps[index].bar];
  if (!previous || !current) return false;
  if (current.marker || current.timeSignature || current.tempo !== null || current.repeatStart) return false;
  if (previous.repeatEnd !== null || previous.endings.join() !== current.endings.join()) return false;
  if (marks.has(steps[index].bar)) return false;
  const [before, after] = [steps[index - 1].bar, steps[index].bar];
  return contents.every((row) => row[before] === row[after]);
}

/** Steps grouped into columns (first–last step, inclusive): runs of steps
 * that join the one before (`joins[i]`) as one column unless the run's first
 * step is in `expanded`; otherwise a column per step. */
export function stepGroups(joins: readonly boolean[], expanded: ReadonlySet<number>): Array<{ first: number; last: number }> {
  const runs: Array<{ first: number; last: number }> = [];
  joins.forEach((joined, index) => {
    const open = runs[runs.length - 1];
    if (open && joined) open.last = index;
    else runs.push({ first: index, last: index });
  });
  return runs.flatMap((run) => {
    if (!expanded.has(run.first)) return [run];
    return Array.from({ length: run.last - run.first + 1 }, (_, offset) => ({ first: run.first + offset, last: run.first + offset }));
  });
}

/** A column of the grid: steps `first`–`last`, at `x`, `width` pixels. */
export interface TimelineColumn {
  first: number;
  last: number;
  x: number;
  width: number;
}

/** The columns' widths: `preferred` each (narrowed for long scores), or, by
 * duration, the bars' seconds scaled so a typical bar is `preferred` wide (a
 * collapsed run stays `preferred`); never past `maxTotal` overall. */
export function columnWidths(
  groups: ReadonlyArray<{ first: number; last: number }>,
  steps: readonly TimelineStep[],
  byDuration: boolean,
  preferred: number,
  minimum: number,
  maxTotal: number,
): number[] {
  if (!byDuration) {
    const width = fitCellWidth(groups.length, preferred, minimum, maxTotal);
    return groups.map(() => width);
  }
  const lengths = steps.map((step) => step.seconds).filter((seconds) => seconds > 0).sort((left, right) => left - right);
  const typical = lengths[Math.floor(lengths.length / 2)] ?? 1;
  const perSecond = preferred / typical;
  const floor = Math.min(minimum, 3);
  const widths = groups.map((group) =>
    group.last > group.first ? preferred : Math.max(floor, steps[group.first].seconds * perSecond)
  );
  const total = widths.reduce((sum, width) => sum + width, 0);
  if (total <= maxTotal) return widths;
  const scale = maxTotal / total;
  return widths.map((width) => Math.max(floor, width * scale));
}

/** Columns placed left to right. */
export function placeColumns(groups: ReadonlyArray<{ first: number; last: number }>, widths: readonly number[]): TimelineColumn[] {
  let x = 0;
  return groups.map((group, index) => {
    const column = { ...group, x, width: widths[index] ?? 0 };
    x += column.width;
    return column;
  });
}

/** The index of the column under `x`, or `null` outside. */
export function columnAt(columns: readonly TimelineColumn[], x: number): number | null {
  let low = 0;
  let high = columns.length - 1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const column = columns[middle];
    if (x < column.x) high = middle - 1;
    else if (x >= column.x + column.width) low = middle + 1;
    else return middle;
  }
  return null;
}

/** The index of the column holding step `step`, or `null`. */
export function columnOfStep(columns: readonly TimelineColumn[], step: number): number | null {
  let low = 0;
  let high = columns.length - 1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const column = columns[middle];
    if (step < column.first) high = middle - 1;
    else if (step > column.last) low = middle + 1;
    else return middle;
  }
  return null;
}

/** The x of step `step`, `fraction` of the way through it (a step in a
 * collapsed run gets its share of the block). */
export function stepX(columns: readonly TimelineColumn[], step: number, fraction: number): number | null {
  const index = columnOfStep(columns, step);
  if (index === null) return null;
  const column = columns[index];
  const count = column.last - column.first + 1;
  const within = step - column.first + Math.min(Math.max(fraction, 0), 1);
  return column.x + (within / count) * column.width;
}

/** The step playing at `tick` (steps in tick order), or `null`. */
export function stepAtTick(steps: readonly TimelineStep[], tick: number): number | null {
  let low = 0;
  let high = steps.length - 1;
  let found: number | null = null;
  while (low <= high) {
    const middle = (low + high) >> 1;
    if (steps[middle].start <= tick) {
      found = middle;
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  if (found === null || tick >= steps[found].end) return null;
  return found;
}

/** The form sections over the columns: a span per stretch of columns in the
 * same section with no jump in between. */
export function columnSections(
  columns: readonly TimelineColumn[],
  steps: readonly TimelineStep[],
  spans: readonly SectionSpan[],
): Array<{ span: SectionSpan; x: number; width: number }> {
  const out: Array<{ span: SectionSpan; x: number; width: number; lastBar: number }> = [];
  for (const column of columns) {
    const bar = steps[column.first]?.bar ?? -1;
    const lastBar = steps[column.last]?.bar ?? bar;
    const span = spans.find((candidate) => bar >= candidate.first && bar <= candidate.last);
    if (!span) continue;
    const open = out[out.length - 1];
    if (open && open.span === span && open.lastBar + 1 === bar && open.x + open.width === column.x) {
      open.width += column.width;
      open.lastBar = lastBar;
    } else {
      out.push({ span, x: column.x, width: column.width, lastBar });
    }
  }
  return out.map(({ span, x, width }) => ({ span, x, width }));
}

/** Which layout switches are on (one preference for every score). */
export interface TimelineLayout {
  played: boolean;
  duration: boolean;
  collapse: boolean;
  /** Guitar and bass bars colored by their effort (19.3), not by how busy
   * they are. */
  effort: boolean;
}

export const DEFAULT_LAYOUT: TimelineLayout = { played: false, duration: false, collapse: false, effort: false };

/** The switches from a stored string (anything unreadable: all off). */
export function parseLayout(raw: string | null): TimelineLayout {
  try {
    const value = JSON.parse(raw ?? "null") as Partial<TimelineLayout> | null;
    if (!value || typeof value !== "object") return { ...DEFAULT_LAYOUT };
    return {
      played: value.played === true,
      duration: value.duration === true,
      collapse: value.collapse === true,
      effort: value.effort === true,
    };
  } catch {
    return { ...DEFAULT_LAYOUT };
  }
}
