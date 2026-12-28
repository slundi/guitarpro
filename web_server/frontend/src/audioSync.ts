// The sync map of a score and a recording (Roadmap-audio-sync phase 3): a few
// anchors ("this bar is here in the file"), turned into the sync points
// alphaTab follows and the times of the clicks. No DOM.
//
// Score time is the written one (bars as played, tempo changes included, at
// normal speed); audio time is the file's. Both in milliseconds.

/** A place of the score and where it is in the recording (negative: before
 * the file's start). */
export interface Anchor {
  /** 0-based written bar, and which pass of it. */
  bar: number;
  occurrence: number;
  /** 0 to 1 through the bar, in ticks. */
  position: number;
  ms: number;
}

/** What is saved with a link. */
export interface Sync {
  /** With fewer than two anchors: how fast the recording plays against the
   * written tempo (1: the same). */
  tempoFactor: number;
  anchors: Anchor[];
}

export const MIN_TEMPO_FACTOR = 0.25;
export const MAX_TEMPO_FACTOR = 4;

/** What of alphaTab's tick cache a score's times are read from. */
export interface PlayedBar {
  start: number;
  end: number;
  tempoChanges: ReadonlyArray<{ tick: number; tempo: number }>;
  masterBar: { index: number; timeSignatureNumerator: number; timeSignatureDenominator: number };
}

const TICKS_PER_QUARTER = 960;
const DEFAULT_TEMPO = 120;

interface Stretch {
  tick: number;
  ms: number;
  tempo: number;
}

export interface TimedBar {
  bar: number;
  occurrence: number;
  startTick: number;
  endTick: number;
  startMs: number;
  endMs: number;
  beats: number;
  ticksPerBeat: number;
  /** Where each tempo of the bar starts. */
  stretches: Stretch[];
}

const millisecondsOf = (ticks: number, tempo: number): number => (ticks * 60_000) / (tempo * TICKS_PER_QUARTER);

/** The bars as played, each with its time. */
export function timeline(bars: readonly PlayedBar[]): TimedBar[] {
  let tempo = DEFAULT_TEMPO;
  let ms = 0;
  const passes = new Map<number, number>();
  return bars.map((bar) => {
    const startMs = ms;
    let tick = bar.start;
    const stretches: Stretch[] = [{ tick, ms, tempo }];
    for (const change of bar.tempoChanges) {
      const at = Math.min(Math.max(change.tick, tick), bar.end);
      ms += millisecondsOf(at - tick, tempo);
      tick = at;
      if (change.tempo > 0) tempo = change.tempo;
      stretches.push({ tick, ms, tempo });
    }
    ms += millisecondsOf(bar.end - tick, tempo);
    const { index, timeSignatureNumerator, timeSignatureDenominator } = bar.masterBar;
    const occurrence = passes.get(index) ?? 0;
    passes.set(index, occurrence + 1);
    return {
      bar: index,
      occurrence,
      startTick: bar.start,
      endTick: bar.end,
      startMs,
      endMs: ms,
      beats: timeSignatureNumerator,
      ticksPerBeat: (TICKS_PER_QUARTER * 4) / timeSignatureDenominator,
      stretches,
    };
  });
}

export function scoreLength(bars: readonly TimedBar[]): number {
  return bars[bars.length - 1]?.endMs ?? 0;
}

function timeOfTick(bar: TimedBar, tick: number): number {
  let from = bar.stretches[0]!;
  for (const stretch of bar.stretches) if (stretch.tick <= tick) from = stretch;
  return from.ms + millisecondsOf(tick - from.tick, from.tempo);
}

/** The score time of a place; null when the score doesn't play it. */
export function scoreTimeOf(bars: readonly TimedBar[], place: Pick<Anchor, "bar" | "occurrence" | "position">): number | null {
  const found = bars.find((bar) => bar.bar === place.bar && bar.occurrence === place.occurrence);
  if (!found) return null;
  return timeOfTick(found, found.startTick + place.position * (found.endTick - found.startTick));
}

/** How many times the written bar is played. */
export function passesOf(bars: readonly TimedBar[], bar: number): number {
  return bars.filter((each) => each.bar === bar).length;
}

interface Point {
  score: number;
  audio: number;
}

/** A sync map over one score: at least two points, both times increasing. */
export type SyncMap = readonly Point[];

/** The anchors the score plays, with their score times, in that order. */
function placed(sync: Sync, bars: readonly TimedBar[]): Point[] {
  return sync.anchors
    .flatMap((anchor) => {
      const score = scoreTimeOf(bars, anchor);
      return score === null ? [] : [{ score, audio: anchor.ms }];
    })
    .sort((left, right) => left.score - right.score);
}

const between = (from: number, to: number, fromValue: number, toValue: number, value: number): number =>
  fromValue + ((value - from) * (toValue - fromValue)) / (to - from);

/** The segment `value` of `side` falls in; the first or last one outside. */
function segment(map: SyncMap, side: keyof Point, value: number): [Point, Point] {
  let index = 0;
  while (index + 2 < map.length && map[index + 1]![side] <= value) index += 1;
  return [map[index]!, map[index + 1]!];
}

export function audioAt(map: SyncMap, score: number): number {
  const [from, to] = segment(map, "score", score);
  return between(from.score, to.score, from.audio, to.audio, score);
}

export function scoreAt(map: SyncMap, audio: number): number {
  const [from, to] = segment(map, "audio", audio);
  return between(from.audio, to.audio, from.score, to.score, audio);
}

/** The map of `sync`: without anchors, bar 1 is the file's start. */
export function syncMap(sync: Sync, bars: readonly TimedBar[]): SyncMap {
  const length = scoreLength(bars) || 1;
  const anchors = placed(sync, bars);
  const first = anchors[0] ?? { score: 0, audio: 0 };
  if (anchors.length < 2) {
    const from = (score: number): Point => ({ score, audio: first.audio + (score - first.score) / sync.tempoFactor });
    return [from(0), from(length)];
  }
  // The score's ends follow the nearest segment.
  const points = [...anchors];
  if (first.score > 0) points.unshift({ score: 0, audio: audioAt(anchors, 0) });
  if (anchors[anchors.length - 1]!.score < length) points.push({ score: length, audio: audioAt(anchors, length) });
  return points;
}

export interface SyncPoint {
  barIndex: number;
  barOccurence: number;
  barPosition: number;
  millisecondOffset: number;
}

/** The map as alphaTab's flat sync points. */
export function syncPoints(map: SyncMap, bars: readonly TimedBar[]): SyncPoint[] {
  return map.flatMap(({ score, audio }) => {
    // A bar's end is its own point only at the score's end.
    const bar = bars.find((each) => score < each.endMs) ?? bars[bars.length - 1];
    if (!bar) return [];
    let tick = bar.endTick;
    for (let index = bar.stretches.length - 1; index >= 0; index -= 1) {
      const stretch = bar.stretches[index]!;
      if (stretch.ms <= score) {
        tick = stretch.tick + ((score - stretch.ms) * stretch.tempo * TICKS_PER_QUARTER) / 60_000;
        break;
      }
    }
    const barPosition = Math.min(1, Math.max(0, (tick - bar.startTick) / (bar.endTick - bar.startTick)));
    return [{ barIndex: bar.bar, barOccurence: bar.occurrence, barPosition, millisecondOffset: audio }];
  });
}

const samePlace = (left: Anchor, right: Anchor): boolean =>
  left.bar === right.bar && left.occurrence === right.occurrence && left.position === right.position;

/** `anchors` with `anchor`, in the score's order; null when the recording
 * would have to go back in time. */
export function withAnchor(anchors: readonly Anchor[], anchor: Anchor, bars: readonly TimedBar[]): Anchor[] | null {
  const time = (each: Anchor): number => scoreTimeOf(bars, each) ?? Number.POSITIVE_INFINITY;
  const all = [...anchors.filter((each) => !samePlace(each, anchor)), anchor].sort((left, right) => time(left) - time(right));
  return all.every((each, index) => index === 0 || each.ms > all[index - 1]!.ms) ? all : null;
}

export const BAR_ONE = { bar: 0, occurrence: 0, position: 0 } as const;

/** Every anchor `delta` later in the file (bar 1 gets one when there's none). */
export function nudged(anchors: readonly Anchor[], delta: number): Anchor[] {
  const all = anchors.length > 0 ? anchors : [{ ...BAR_ONE, ms: 0 }];
  return all.map((anchor) => ({ ...anchor, ms: Math.round(anchor.ms + delta) }));
}

export interface Click {
  /** Score time. */
  ms: number;
  /** The first of its bar. */
  accent: boolean;
}

/** A click on every beat of every played bar. */
export function clicks(bars: readonly TimedBar[]): Click[] {
  return bars.flatMap((bar) => {
    const found: Click[] = [];
    for (let beat = 0; bar.startTick + beat * bar.ticksPerBeat < bar.endTick; beat += 1) {
      found.push({ ms: timeOfTick(bar, bar.startTick + beat * bar.ticksPerBeat), accent: beat === 0 });
    }
    return found;
  });
}

/** The clicks from `from` (included) to `to` in the recording, in its time. */
export function dueClicks(all: readonly Click[], map: SyncMap, from: number, to: number): Click[] {
  const first = scoreAt(map, from) - 1e-6;
  const found: Click[] = [];
  let low = 0;
  let high = all.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (all[middle]!.ms < first) low = middle + 1;
    else high = middle;
  }
  for (let index = low; index < all.length; index += 1) {
    const ms = audioAt(map, all[index]!.ms);
    if (ms >= to) break;
    found.push({ ms, accent: all[index]!.accent });
  }
  return found;
}

/** The bar of clicks to play before the recording starts at `audio`: how
 * many, and the file's time from one to the next. */
export function countIn(map: SyncMap, bars: readonly TimedBar[], audio: number): { beats: number; interval: number } | null {
  const score = scoreAt(map, audio);
  const bar = bars.find((each) => score < each.endMs - 1) ?? bars[bars.length - 1];
  if (!bar) return null;
  const from = Math.max(score, bar.startMs);
  const stretch = [...bar.stretches].reverse().find((each) => each.ms <= from + 1) ?? bar.stretches[0]!;
  const beat = millisecondsOf(bar.ticksPerBeat, stretch.tempo);
  return { beats: bar.beats, interval: audioAt(map, from + beat) - audioAt(map, from) };
}
