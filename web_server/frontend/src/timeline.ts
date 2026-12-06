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
  playbackStart: number;
  notes: ReadonlyArray<{ isTieDestination: boolean }>;
}
export interface TimelineTrack {
  name: string;
  staves: ReadonlyArray<{ bars: ReadonlyArray<{ voices: ReadonlyArray<{ beats: ReadonlyArray<TimelineBeat> }> } | undefined> }>;
}
export interface TimelineMasterBar {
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

/** The bar under `x` pixels from the grid's left edge, or `null` outside. */
export function barAt(x: number, cellWidth: number, barCount: number): number | null {
  if (x < 0 || cellWidth <= 0) return null;
  const bar = Math.floor(x / cellWidth);
  return bar < barCount ? bar : null;
}

/** The cursor's x: bar `bar` (0-based), `fraction` of the way through it. */
export function cursorX(bar: number, fraction: number, cellWidth: number): number {
  return (bar + Math.min(Math.max(fraction, 0), 1)) * cellWidth;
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
