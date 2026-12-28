// The tap editor's logic (Roadmap-audio-sync phase 4): the waveform's peaks,
// a marker per played bar, and what tapping, dragging and removing one do to
// the anchors. No DOM.

import { audioAt, scoreTimeOf, syncMap, type Anchor, type Sync, type TimedBar } from "./audioSync";

/** Markers never get closer than this to their anchored neighbours. */
const APART_MS = 10;

export const PEAKS_PER_SECOND = 200;

/** The loudest sample of each slice of the recording, 0 to 1. */
export function peaksOf(channels: readonly Float32Array[], rate: number, perSecond = PEAKS_PER_SECOND): Float32Array {
  const length = channels[0]?.length ?? 0;
  const size = rate / perSecond;
  const peaks = new Float32Array(Math.ceil(length / size));
  for (const samples of channels) {
    for (let slice = 0; slice < peaks.length; slice += 1) {
      const end = Math.min(length, Math.round((slice + 1) * size));
      let loudest = peaks[slice]!;
      for (let index = Math.round(slice * size); index < end; index += 1) loudest = Math.max(loudest, Math.abs(samples[index]!));
      peaks[slice] = loudest;
    }
  }
  return peaks;
}

/** The loudest peak between two times of the file. */
export function loudestBetween(peaks: Float32Array, from: number, to: number, perSecond = PEAKS_PER_SECOND): number {
  const first = Math.max(0, Math.floor((from * perSecond) / 1000));
  const last = Math.min(peaks.length, Math.max(first + 1, Math.ceil((to * perSecond) / 1000)));
  let loudest = 0;
  for (let index = first; index < last; index += 1) loudest = Math.max(loudest, peaks[index]!);
  return loudest;
}

/** A played bar's start in the file. */
export interface Marker {
  bar: number;
  occurrence: number;
  ms: number;
  /** Placed by hand; else worked out from the others. */
  anchored: boolean;
}

type Place = Pick<Anchor, "bar" | "occurrence" | "position">;

const isAt = (anchor: Anchor, place: Place): boolean =>
  anchor.bar === place.bar && anchor.occurrence === place.occurrence && anchor.position === place.position;

export const barStart = (bar: TimedBar): Place => ({ bar: bar.bar, occurrence: bar.occurrence, position: 0 });

/** One marker per played bar, in that order. */
export function markers(sync: Sync, bars: readonly TimedBar[]): Marker[] {
  const map = syncMap(sync, bars);
  return bars.map((bar) => ({
    bar: bar.bar,
    occurrence: bar.occurrence,
    ms: audioAt(map, bar.startMs),
    anchored: sync.anchors.some((anchor) => isAt(anchor, barStart(bar))),
  }));
}

/** The anchors before and after `place` in the score (those the score no
 * longer plays are dropped). */
function around(anchors: readonly Anchor[], place: Place, bars: readonly TimedBar[]): { before: Anchor[]; after: Anchor[] } | null {
  const at = scoreTimeOf(bars, place);
  if (at === null) return null;
  const before: Anchor[] = [];
  const after: Anchor[] = [];
  for (const anchor of anchors) {
    const time = scoreTimeOf(bars, anchor);
    if (time === null || isAt(anchor, place)) continue;
    (time < at ? before : after).push(anchor);
  }
  return { before, after };
}

/** `anchors` with `place` tapped at `ms`: the later ones the tap overtakes
 * are being redone and go. Null when an earlier one is at or past it. */
export function tapped(anchors: readonly Anchor[], place: Place, ms: number, bars: readonly TimedBar[]): Anchor[] | null {
  const found = around(anchors, place, bars);
  const rounded = Math.round(ms);
  if (!found || found.before.some((anchor) => anchor.ms >= rounded)) return null;
  return [...found.before, { ...place, ms: rounded }, ...found.after.filter((anchor) => anchor.ms > rounded)];
}

/** `anchors` with `place` dragged to `ms`, stopped by its neighbours. */
export function dragged(anchors: readonly Anchor[], place: Place, ms: number, bars: readonly TimedBar[]): Anchor[] | null {
  const found = around(anchors, place, bars);
  if (!found) return null;
  const lowest = Math.max(Number.NEGATIVE_INFINITY, ...found.before.map((anchor) => anchor.ms + APART_MS));
  const highest = Math.min(Number.POSITIVE_INFINITY, ...found.after.map((anchor) => anchor.ms - APART_MS));
  if (lowest > highest) return null;
  const kept = Math.round(Math.min(highest, Math.max(lowest, ms)));
  return [...found.before, { ...place, ms: kept }, ...found.after];
}

/** `anchors` without the one at `place`: its marker is worked out again. */
export function removed(anchors: readonly Anchor[], place: Place): Anchor[] {
  return anchors.filter((anchor) => !isAt(anchor, place));
}

/** The marker closest to `ms`, at most `within` away: a placed one first. */
export function markerNear(all: readonly Marker[], ms: number, within: number): number | null {
  let best: number | null = null;
  let distance = Number.POSITIVE_INFINITY;
  all.forEach((marker, index) => {
    const away = Math.abs(marker.ms - ms) - (marker.anchored ? within / 4 : 0);
    if (Math.abs(marker.ms - ms) <= within && away < distance) {
      best = index;
      distance = away;
    }
  });
  return best;
}
