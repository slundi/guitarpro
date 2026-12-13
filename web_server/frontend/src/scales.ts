// Scale detection for Overlays › Scales: the scale each track's notes are
// in, passage by passage.
//
// Pure functions only — no DOM, no alphaTab runtime — so they can be unit
// tested with vitest; `main.ts` feeds it each bar's sounding notes (after
// the view's transposition, so the names are the sounding scales).
//
// Two steps:
//
// 1. Cut the bars into passages: a Viterbi path over every scale, where a
//    note outside the scale costs, and a change of scale costs about two
//    bars of notes outside — so the cut comes where the notes leave the
//    scale, not where the chord changes (C5 Bb5 Eb5 F5 stay one passage).
//    A passage shorter than the minimum then joins its neighbour.
// 2. Name each passage: the scale holding its notes (few outside), using
//    them all (a scale note left unplayed costs: A minor pentatonic over A
//    minor when F and B never sound), on the tonic — the note the music
//    rests on, from long notes, bass notes, notes on strong beats and the
//    passage's last note. Modes of one note set (C major, A minor, D
//    Dorian…) differ by their tonic only. The next ones are its
//    alternatives.

import { beatTicks } from "./chords";

export type ScaleKind =
  | "major"
  | "minor"
  | "harmonicMinor"
  | "melodicMinor"
  | "majorPentatonic"
  | "minorPentatonic"
  | "blues"
  | "dorian"
  | "phrygian"
  | "lydian"
  | "mixolydian"
  | "locrian"
  | "wholeTone"
  | "diminished";

/** The 14 scales, their semitones from the root, and where their parent
 * major key is (semitones up from the root: its key signature spells the
 * root), or `null` for the symmetric ones that have none. */
export const SCALES: ReadonlyArray<{ kind: ScaleKind; intervals: readonly number[]; parentMajor: number | null }> = [
  { kind: "major", intervals: [0, 2, 4, 5, 7, 9, 11], parentMajor: 0 },
  { kind: "minor", intervals: [0, 2, 3, 5, 7, 8, 10], parentMajor: 3 },
  { kind: "harmonicMinor", intervals: [0, 2, 3, 5, 7, 8, 11], parentMajor: 3 },
  { kind: "melodicMinor", intervals: [0, 2, 3, 5, 7, 9, 11], parentMajor: 3 },
  { kind: "majorPentatonic", intervals: [0, 2, 4, 7, 9], parentMajor: 0 },
  { kind: "minorPentatonic", intervals: [0, 3, 5, 7, 10], parentMajor: 3 },
  { kind: "blues", intervals: [0, 3, 5, 6, 7, 10], parentMajor: 3 },
  { kind: "dorian", intervals: [0, 2, 3, 5, 7, 9, 10], parentMajor: 10 },
  { kind: "phrygian", intervals: [0, 1, 3, 5, 7, 8, 10], parentMajor: 8 },
  { kind: "lydian", intervals: [0, 2, 4, 6, 7, 9, 11], parentMajor: 7 },
  { kind: "mixolydian", intervals: [0, 2, 4, 5, 7, 9, 10], parentMajor: 5 },
  { kind: "locrian", intervals: [0, 1, 3, 5, 6, 8, 10], parentMajor: 1 },
  { kind: "wholeTone", intervals: [0, 2, 4, 6, 8, 10], parentMajor: null },
  { kind: "diminished", intervals: [0, 2, 3, 5, 6, 8, 9, 11], parentMajor: null },
];

export const SCALE_KINDS: readonly ScaleKind[] = SCALES.map(({ kind }) => kind);

/** A sounding note of a bar. */
export interface ScaleNote {
  /** MIDI pitch. */
  pitch: number;
  /** Ticks from the bar's start. */
  onset: number;
  /** Ticks. */
  duration: number;
}

export interface ScaleBar {
  /** One beat of its time signature, in ticks (chords.ts `beatTicks`). */
  beat: number;
  notes: ScaleNote[];
}

export interface ScaleGuess {
  /** Pitch class, 0 = C. */
  root: number;
  kind: ScaleKind;
  /** The share of the passage's notes (by weight) in the scale, 0–1. */
  fit: number;
}

export interface ScalePassage {
  /** First bar, 0-based. */
  first: number;
  /** Last bar, 0-based, included. */
  last: number;
  /** Best first: the shown scale, then its alternatives. */
  guesses: ScaleGuess[];
}

export interface ScaleOptions {
  /** A change must last this many bars (fewer join a neighbour). */
  minBars: number;
  /** Guesses kept per passage (the shown one included). */
  alternatives: number;
}

export const DEFAULT_SCALE_OPTIONS: ScaleOptions = { minBars: 2, alternatives: 5 };

/** A passage with fewer different notes names no scale (a bass on two
 * notes fits too many). */
export const MIN_PITCH_CLASSES = 3;

// ── Model ────────────────────────────────────────────────────────────────────

/** The path: what a beat of notes outside the scale costs, and a change of
 * scale (two bars of one quarter note outside each). */
const PATH_OUTSIDE = 3;
const CHANGE_COST = 6;
/** The path: a beat of notes inside a scale of `k` notes scores
 * `-PATH_SIZE * ln k` — barely more for a smaller scale, so a passage
 * changes for a new note, hardly for a note left out. */
const PATH_SIZE = 0.1;
/** Naming: per share of the notes outside, per scale note left unplayed
 * (under `UNUSED_SHARE` of the notes), per share of the tonic weight on
 * the root and on its fifth. */
const RANK_OUTSIDE = 25;
const RANK_UNUSED = 0.35;
const UNUSED_SHARE = 0.02;
const RANK_ROOT = 1.5;
const RANK_FIFTH = 0.5;
/** Naming: the share of tonic weight the passage's last note adds. */
const LAST_NOTE_SHARE = 0.15;
/** Longest a note counts, in beats. */
const LONGEST_BEATS = 4;

function pitchClass(pitch: number): number {
  return ((pitch % 12) + 12) % 12;
}

/** Each candidate: its root, scale, and its notes as a set. */
interface Candidate {
  root: number;
  kind: ScaleKind;
  members: boolean[];
  size: number;
  /** Rare scales pay a little (ties go to the common ones). */
  prior: number;
}

const PRIORS: Record<ScaleKind, number> = {
  major: 0,
  minor: 0,
  majorPentatonic: 0,
  minorPentatonic: 0,
  blues: -0.2,
  harmonicMinor: -0.2,
  melodicMinor: -0.3,
  dorian: -0.3,
  mixolydian: -0.3,
  phrygian: -0.4,
  lydian: -0.4,
  locrian: -0.6,
  wholeTone: -0.8,
  diminished: -0.8,
};

const CANDIDATES: readonly Candidate[] = SCALES.flatMap(({ kind, intervals }) =>
  Array.from({ length: 12 }, (_, root) => {
    const members = new Array<boolean>(12).fill(false);
    for (const interval of intervals) members[(root + interval) % 12] = true;
    return { root, kind, members, size: intervals.length, prior: PRIORS[kind] };
  }),
);

/** A bar's notes as weights per pitch class: how much of each sounds
 * (`notes`) and how much it sounds like a tonic (`tonic`). */
interface Weights {
  notes: number[];
  tonic: number[];
}

function emptyWeights(): Weights {
  return { notes: new Array<number>(12).fill(0), tonic: new Array<number>(12).fill(0) };
}

/** A note's weight is its length in beats (capped); as a tonic it counts
 * more on the bar's first beat, on a beat, and as the lowest note struck. */
export function barWeights(bar: ScaleBar): Weights {
  const weights = emptyWeights();
  const beat = Math.max(1, bar.beat);
  const lowest = new Map<number, number>();
  for (const note of bar.notes) lowest.set(note.onset, Math.min(lowest.get(note.onset) ?? Infinity, note.pitch));
  for (const note of bar.notes) {
    const length = Math.min(LONGEST_BEATS, Math.max(0.25, note.duration / beat));
    const strong = note.onset === 0 ? 2 : note.onset % beat === 0 ? 1.25 : 1;
    const bass = lowest.get(note.onset) === note.pitch ? 1.5 : 1;
    const pc = pitchClass(note.pitch);
    weights.notes[pc] += length;
    weights.tonic[pc] += length * strong * bass;
  }
  return weights;
}

function addWeights(into: Weights, from: Weights): void {
  for (let pc = 0; pc < 12; pc++) {
    into.notes[pc] += from.notes[pc];
    into.tonic[pc] += from.tonic[pc];
  }
}

/** How well `candidate` holds a bar's notes, on the path (0 for none). */
function pathScore(candidate: Candidate, weights: Weights): number {
  const inside = -PATH_SIZE * Math.log(candidate.size);
  let score = 0;
  for (let pc = 0; pc < 12; pc++) {
    const weight = weights.notes[pc];
    if (weight > 0) score += weight * (candidate.members[pc] ? inside : -PATH_OUTSIDE);
  }
  return score;
}

/** How well `candidate` names a passage's notes (`tonic` as shares). */
function rankScore(candidate: Candidate, weights: Weights, tonic: number[]): number {
  const total = weights.notes.reduce((sum, weight) => sum + weight, 0);
  let outside = 0;
  let unused = 0;
  for (let pc = 0; pc < 12; pc++) {
    const share = weights.notes[pc] / total;
    if (!candidate.members[pc]) outside += share;
    else if (share < UNUSED_SHARE) unused += 1;
  }
  const fifth = (candidate.root + 7) % 12;
  return (
    -RANK_OUTSIDE * outside -
    RANK_UNUSED * unused +
    RANK_ROOT * tonic[candidate.root] +
    (candidate.members[fifth] ? RANK_FIFTH * tonic[fifth] : 0) +
    candidate.prior
  );
}

function fitOf(candidate: Candidate, weights: Weights): number {
  let total = 0;
  let inside = 0;
  for (let pc = 0; pc < 12; pc++) {
    total += weights.notes[pc];
    if (candidate.members[pc]) inside += weights.notes[pc];
  }
  return total > 0 ? inside / total : 0;
}

function hasNotes(weights: Weights): boolean {
  return weights.notes.some((weight) => weight > 0);
}

/** Each bar's candidate on the best path: the one explaining the bars
 * best, paying `CHANGE_COST` for each change (bars without notes keep the
 * scale). */
function bestPath(bars: Weights[]): number[] {
  const count = CANDIDATES.length;
  let totals = new Float64Array(count);
  const from: Int16Array[] = [];
  for (const weights of bars) {
    let best = 0;
    for (let index = 1; index < count; index++) if (totals[index] > totals[best]) best = index;
    const next = new Float64Array(count);
    const came = new Int16Array(count);
    for (let index = 0; index < count; index++) {
      const switched = totals[best] - CHANGE_COST;
      // Staying wins ties: a change needs the notes to ask for it.
      const stay = totals[index] >= switched;
      came[index] = stay ? index : best;
      next[index] = (stay ? totals[index] : switched) + (hasNotes(weights) ? pathScore(CANDIDATES[index], weights) : 0);
    }
    from.push(came);
    totals = next;
  }
  const path = new Array<number>(bars.length).fill(0);
  if (bars.length === 0) return path;
  let state = 0;
  for (let index = 1; index < count; index++) if (totals[index] > totals[state]) state = index;
  for (let bar = bars.length - 1; bar >= 0; bar--) {
    path[bar] = state;
    state = from[bar][state];
  }
  return path;
}

/** The candidates ranked for the notes of bars `first..last`. */
function rank(bars: Weights[], first: number, last: number, lastPitch: number | null, keep: number): ScaleGuess[] {
  const weights = emptyWeights();
  for (let bar = first; bar <= last; bar++) addWeights(weights, bars[bar]);
  const distinct = weights.notes.filter((weight) => weight > 0).length;
  if (distinct < MIN_PITCH_CLASSES) return [];
  const tonicTotal = weights.tonic.reduce((sum, weight) => sum + weight, 0);
  const tonic = weights.tonic.map((weight) => weight / tonicTotal);
  // The passage ends on its tonic, more often than not.
  if (lastPitch !== null) tonic[pitchClass(lastPitch)] += LAST_NOTE_SHARE;
  return CANDIDATES.map((candidate) => ({ candidate, score: rankScore(candidate, weights, tonic) }))
    .sort((left, right) => right.score - left.score || left.candidate.root - right.candidate.root)
    .slice(0, keep)
    .map(({ candidate }) => ({ root: candidate.root, kind: candidate.kind, fit: fitOf(candidate, weights) }));
}

/** The last note sounding in bars `first..last` (its lowest when struck
 * with others), or `null`. */
function lastPitchIn(bars: ScaleBar[], first: number, last: number): number | null {
  for (let bar = last; bar >= first; bar--) {
    const notes = bars[bar].notes;
    if (notes.length === 0) continue;
    const onset = Math.max(...notes.map((note) => note.onset));
    return Math.min(...notes.filter((note) => note.onset === onset).map((note) => note.pitch));
  }
  return null;
}

interface Run {
  first: number;
  last: number;
  state: number;
}

/** Runs of equal candidates; bars before the first note belong to none. */
function runsOf(path: number[], weights: Weights[]): Run[] {
  const start = weights.findIndex(hasNotes);
  if (start < 0) return [];
  const runs: Run[] = [];
  for (let bar = start; bar < path.length; bar++) {
    const previous = runs[runs.length - 1];
    if (previous && previous.state === path[bar]) previous.last = bar;
    else runs.push({ first: bar, last: bar, state: path[bar] });
  }
  return runs;
}

/** Runs shorter than `minBars` join the one before (the first joins the
 * one after); one between two runs of the same scale joins them. */
function joinShort(runs: Run[], minBars: number): Run[] {
  const joined = runs.map((run) => ({ ...run }));
  for (;;) {
    const short = joined.findIndex((run) => run.last - run.first + 1 < minBars);
    if (short < 0 || joined.length < 2) break;
    const before = joined[short - 1];
    const after = joined[short + 1];
    if (before && after && before.state === after.state) {
      // An excursion between two runs of one scale: all one.
      before.last = after.last;
      joined.splice(short, 2);
    } else if (before) {
      before.last = joined[short].last;
      joined.splice(short, 1);
    } else {
      after.first = joined[short].first;
      joined.splice(short, 1);
    }
  }
  return joined;
}

/** The scale passages of a track's bars, in order. A passage has no
 * guesses when its notes are too few to tell. */
export function detectScales(bars: ScaleBar[], options: ScaleOptions = DEFAULT_SCALE_OPTIONS): ScalePassage[] {
  const weights = bars.map(barWeights);
  const runs = joinShort(runsOf(bestPath(weights), weights), Math.max(1, options.minBars));
  const passages: ScalePassage[] = [];
  for (const run of runs) {
    const guesses = rank(weights, run.first, run.last, lastPitchIn(bars, run.first, run.last), Math.max(1, options.alternatives));
    const previous = passages[passages.length - 1];
    // Ranked on their own, two passages may name the same scale: one.
    if (previous && sameScale(previous.guesses[0], guesses[0])) {
      previous.last = run.last;
      previous.guesses = rank(weights, previous.first, run.last, lastPitchIn(bars, previous.first, run.last), Math.max(1, options.alternatives));
    } else {
      passages.push({ first: run.first, last: run.last, guesses });
    }
  }
  return passages;
}

function sameScale(left: ScaleGuess | undefined, right: ScaleGuess | undefined): boolean {
  if (!left || !right) return left === right;
  return left.root === right.root && left.kind === right.kind;
}

/** The passage bar `bar` (0-based) is in, or `null`. */
export function passageAt(passages: readonly ScalePassage[], bar: number): ScalePassage | null {
  return passages.find((passage) => passage.first <= bar && bar <= passage.last) ?? null;
}

// ── From alphaTab's model ────────────────────────────────────────────────────

/** The bits of alphaTab's model read (its `Track`). */
export interface ScaleTrackLike {
  staves: ReadonlyArray<{
    isPercussion: boolean;
    bars: ReadonlyArray<{ voices: ReadonlyArray<{ beats: ReadonlyArray<ScaleBeatLike> }> }>;
  }>;
  score: { masterBars: ReadonlyArray<{ timeSignatureNumerator: number; timeSignatureDenominator: number }> };
}

export interface ScaleBeatLike {
  isRest: boolean;
  /** alphaTab's `GraceType`: 0 = not a grace note. */
  graceType: number;
  /** Ticks from the bar's start. */
  playbackStart: number;
  playbackDuration: number;
  notes: ReadonlyArray<{ isDead: boolean; realValue: number }>;
}

/** Every bar of a track as the detection reads it (all its staves; a tied
 * note sounds on, so it counts), or `null` for a drum track. */
export function scaleBarsOf(track: ScaleTrackLike): ScaleBar[] | null {
  const staves = track.staves.filter((staff) => !staff.isPercussion);
  if (staves.length === 0) return null;
  return track.score.masterBars.map((masterBar, index) => {
    const notes: ScaleNote[] = [];
    for (const staff of staves) {
      for (const voice of staff.bars[index]?.voices ?? []) {
        for (const beat of voice.beats) {
          if (beat.isRest || beat.graceType !== 0) continue;
          for (const note of beat.notes) {
            if (!note.isDead) notes.push({ pitch: note.realValue, onset: beat.playbackStart, duration: beat.playbackDuration });
          }
        }
      }
    }
    return { beat: beatTicks(masterBar.timeSignatureNumerator, masterBar.timeSignatureDenominator), notes };
  });
}

// ── Names ────────────────────────────────────────────────────────────────────

/** The pitch classes of a scale, from its root up. */
export function scalePitchClasses(root: number, kind: ScaleKind): number[] {
  const scale = SCALES.find((entry) => entry.kind === kind);
  return (scale?.intervals ?? []).map((interval) => (root + interval) % 12);
}

/** Circle-of-fifths position of each major key, the side with fewer
 * accidentals (F# major over Gb, Db over C#). */
const MAJOR_FIFTHS = [0, -5, 2, -3, 4, -1, 6, 1, -4, 3, -2, 5];

/** Whether a scale's notes are spelled with flats: its parent major key's
 * signature has flats; for the symmetric scales, `keyFlats` (the bar's
 * key signature). */
export function scaleFlats(root: number, kind: ScaleKind, keyFlats: boolean): boolean {
  const parent = SCALES.find((entry) => entry.kind === kind)?.parentMajor ?? null;
  if (parent === null) return keyFlats;
  return MAJOR_FIFTHS[(root + parent) % 12] < 0;
}

/** A fit as a whole percentage ("96%"). */
export function formatFit(fit: number): string {
  return `${Math.round(Math.max(0, Math.min(1, fit)) * 100)}%`;
}
