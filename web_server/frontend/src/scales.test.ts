import { describe, expect, it } from "vitest";

import {
  type ScaleBar,
  DEFAULT_SCALE_OPTIONS,
  SCALES,
  barWeights,
  detectScales,
  formatFit,
  passageAt,
  scaleFlats,
  scalePitchClasses,
} from "./scales";

const BEAT = 960;

/** A 4/4 bar from `[pitch, onset in beats, length in beats]`. */
function bar(...notes: Array<[number, number, number]>): ScaleBar {
  return { beat: BEAT, notes: notes.map(([pitch, onset, length]) => ({ pitch, onset: onset * BEAT, duration: length * BEAT })) };
}

/** Eight eighth notes. */
function eighths(...pitches: number[]): ScaleBar {
  return bar(...pitches.map((pitch, index): [number, number, number] => [pitch, index / 2, 0.5]));
}

function repeat(times: number, ...bars: ScaleBar[]): ScaleBar[] {
  return Array.from({ length: times }, () => bars).flat();
}

const A = 57;
const C = 60;
const D = 62;
const E = 64;
const G = 67;

/** A minor pentatonic riff on A: A low and long, the rest around it. */
const A_PENTATONIC_RIFF = [bar([45, 0, 2], [C, 2, 0.5], [D, 2.5, 0.5], [E, 3, 0.5], [G, 3.5, 0.5]), bar([45, 0, 1], [G, 1, 1], [E, 2, 1], [A, 3, 1])];

function best(bars: ScaleBar[]): { root: number; kind: string } | undefined {
  const passages = detectScales(bars);
  const guess = passages[0]?.guesses[0];
  return guess ? { root: guess.root, kind: guess.kind } : undefined;
}

describe("detectScales", () => {
  it("names a minor pentatonic riff resting on its root", () => {
    const passages = detectScales(repeat(4, ...A_PENTATONIC_RIFF));
    expect(passages).toHaveLength(1);
    expect(passages[0]).toMatchObject({ first: 0, last: 7 });
    expect(passages[0].guesses[0]).toEqual({ root: 9, kind: "minorPentatonic", fit: 1 });
  });

  it("names a major scale run ending on its root", () => {
    const run = [eighths(60, 62, 64, 65, 67, 69, 71, 72), eighths(71, 69, 67, 65, 64, 62, 64, 62), bar([60, 0, 4])];
    expect(best(repeat(2, ...run))).toEqual({ root: 0, kind: "major" });
  });

  it("lets the tonic choose between modes of the same notes", () => {
    // C major's notes, but the music rests on A: A minor.
    const onA = [bar([45, 0, 2], [C, 2, 0.5], [D, 2.5, 0.5], [E, 3, 0.5], [65, 3.5, 0.5]), bar([45, 0, 1], [71, 1, 1], [G, 2, 1], [A, 3, 1])];
    expect(best(repeat(4, ...onA))).toEqual({ root: 9, kind: "minor" });
  });

  it("finds a change of scale where it happens", () => {
    // Eight bars of A minor pentatonic, then eight of E major (with G#, D#).
    const eMajor = [eighths(52, 54, 56, 57, 59, 61, 63, 64), bar([40, 0, 2], [56, 2, 1], [59, 3, 1])];
    const passages = detectScales([...repeat(4, ...A_PENTATONIC_RIFF), ...repeat(4, ...eMajor)]);
    expect(passages.map(({ first, last }) => [first, last])).toEqual([
      [0, 7],
      [8, 15],
    ]);
    expect(passages[0].guesses[0]).toMatchObject({ root: 9, kind: "minorPentatonic" });
    expect(passages[1].guesses[0]).toMatchObject({ root: 4, kind: "major" });
  });

  it("ignores a single odd bar", () => {
    const odd = eighths(61, 63, 66, 68, 70, 61, 63, 66);
    const bars = [...repeat(3, ...A_PENTATONIC_RIFF), odd, ...repeat(3, ...A_PENTATONIC_RIFF)];
    const passages = detectScales(bars);
    expect(passages).toHaveLength(1);
    expect(passages[0]).toMatchObject({ first: 0, last: 12 });
  });

  it("joins a change shorter than the minimum to its neighbour", () => {
    const eMajor = eighths(52, 56, 59, 61, 63, 64, 66, 68);
    const bars = [...repeat(4, ...A_PENTATONIC_RIFF), eMajor, eMajor, ...repeat(4, ...A_PENTATONIC_RIFF)];
    expect(detectScales(bars).length).toBeGreaterThan(1);
    expect(detectScales(bars, { ...DEFAULT_SCALE_OPTIONS, minBars: 3 })).toHaveLength(1);
  });

  it("starts at the first bar with notes and keeps the scale over rests", () => {
    const bars = [bar(), bar(), ...repeat(2, ...A_PENTATONIC_RIFF), bar(), bar(), ...repeat(2, ...A_PENTATONIC_RIFF)];
    const passages = detectScales(bars);
    expect(passages).toEqual([expect.objectContaining({ first: 2, last: 11 })]);
  });

  it("names nothing for too few notes, or none", () => {
    expect(detectScales([])).toEqual([]);
    expect(detectScales([bar(), bar()])).toEqual([]);
    const passages = detectScales(repeat(4, bar([40, 0, 2], [45, 2, 2])));
    expect(passages).toHaveLength(1);
    expect(passages[0].guesses).toEqual([]);
  });

  it("tells blues and harmonic minor by their own notes", () => {
    const blues = [eighths(A, C, D, 63, E, G, 63, D), bar([45, 0, 2], [C, 2, 1], [A, 3, 1])];
    expect(best(repeat(4, ...blues))).toEqual({ root: 9, kind: "blues" });
    const harmonic = [eighths(A, 59, C, D, E, 65, 68, A), bar([45, 0, 2], [68, 2, 1], [A, 3, 1])];
    expect(best(repeat(4, ...harmonic))).toEqual({ root: 9, kind: "harmonicMinor" });
  });

  it("follows a transposition", () => {
    const up = (bars: ScaleBar[], semitones: number): ScaleBar[] =>
      bars.map((each) => ({ ...each, notes: each.notes.map((note) => ({ ...note, pitch: note.pitch + semitones })) }));
    for (const semitones of [1, 5, -3]) {
      expect(best(up(repeat(4, ...A_PENTATONIC_RIFF), semitones))).toEqual({ root: (9 + semitones + 12) % 12, kind: "minorPentatonic" });
    }
  });

  it("keeps alternatives, best first, with their fit", () => {
    const [passage] = detectScales(repeat(4, ...A_PENTATONIC_RIFF));
    expect(passage.guesses).toHaveLength(DEFAULT_SCALE_OPTIONS.alternatives);
    // Bigger scales on A holding these notes fit fully too.
    expect(passage.guesses.slice(1).map(({ root, kind }) => `${root}:${kind}`)).toContain("9:minor");
    expect(passage.guesses.every(({ fit }) => fit > 0 && fit <= 1)).toBe(true);
    expect(detectScales(repeat(4, ...A_PENTATONIC_RIFF), { minBars: 2, alternatives: 1 })[0].guesses).toHaveLength(1);
  });
});

describe("barWeights", () => {
  it("weighs long, low, first-beat notes more as a tonic", () => {
    const weights = barWeights(bar([45, 0, 2], [E, 0, 2], [C, 2, 0.5]));
    expect(weights.notes[9]).toBe(2);
    expect(weights.notes[0]).toBe(0.5);
    // Low A on the first beat: 2 beats × 2 (first beat) × 1.5 (bass).
    expect(weights.tonic[9]).toBe(6);
    expect(weights.tonic[4]).toBe(4);
    expect(weights.tonic[0]).toBe(0.5 * 1.25 * 1.5);
  });

  it("caps long notes and floors short ones", () => {
    const weights = barWeights(bar([C, 0, 12], [D, 1, 0.05]));
    expect(weights.notes[0]).toBe(4);
    expect(weights.notes[2]).toBe(0.25);
  });
});

describe("names", () => {
  it("lists a scale's pitch classes from its root", () => {
    expect(scalePitchClasses(9, "minorPentatonic")).toEqual([9, 0, 2, 4, 7]);
    expect(scalePitchClasses(0, "major")).toEqual([0, 2, 4, 5, 7, 9, 11]);
    expect(SCALES).toHaveLength(14);
  });

  it("spells with flats when the parent key has them", () => {
    expect(scaleFlats(5, "major", false)).toBe(true); // F major
    expect(scaleFlats(2, "minor", false)).toBe(true); // D minor (F major)
    expect(scaleFlats(4, "minor", true)).toBe(false); // E minor (G major)
    expect(scaleFlats(2, "dorian", true)).toBe(false); // D Dorian (C major)
    expect(scaleFlats(1, "major", false)).toBe(true); // Db, not C#
    expect(scaleFlats(1, "minor", false)).toBe(false); // C# minor (E major)
    expect(scaleFlats(0, "wholeTone", true)).toBe(true); // the key signature's
  });

  it("formats a fit and finds a bar's passage", () => {
    expect(formatFit(0.956)).toBe("96%");
    expect(formatFit(1.2)).toBe("100%");
    const passages = [
      { first: 2, last: 5, guesses: [] },
      { first: 6, last: 9, guesses: [] },
    ];
    expect(passageAt(passages, 1)).toBeNull();
    expect(passageAt(passages, 6)).toBe(passages[1]);
  });
});
