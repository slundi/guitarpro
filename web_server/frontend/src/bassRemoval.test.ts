import { describe, expect, it } from "vitest";

import { type BassNote, bassToRemove, modesDone, readBassRemovals, sameRemoval } from "./bassRemoval";

function note(pitch: number, onset: number, extra: Partial<BassNote> = {}): BassNote {
  return { pitch, string: null, onset, staff: 0, struck: true, grace: false, ...extra };
}

const sorted = (found: Set<number>) => [...found].sort((left, right) => left - right);

describe("the lowest note of each chord", () => {
  it("takes one note from each chord, single notes stay", () => {
    const notes = [
      // C major: C3 E3 G3
      note(48, 0), note(52, 0), note(55, 0),
      // a single note
      note(60, 960),
      // two voices struck together make a chord: A2 under E4
      note(64, 1920), note(45, 1920, { staff: 0 }),
    ];
    expect(sorted(bassToRemove(notes, "lowest", 1))).toEqual([0, 5]);
  });

  it("leaves held, dead and grace notes out of a chord", () => {
    const notes = [
      note(40, 0, { struck: false }),
      note(52, 0),
      note(36, 480, { grace: true }),
      note(55, 480),
    ];
    expect(sorted(bassToRemove(notes, "lowest", 1))).toEqual([]);
  });

  it("takes one of two equal lowest notes", () => {
    expect(sorted(bassToRemove([note(48, 0), note(48, 0), note(55, 0)], "lowest", 1))).toEqual([0]);
  });
});

describe("the bass of a slash chord", () => {
  it("takes the bass under the root: Dm/A → Dm", () => {
    // A2 D3 F3 A3
    const notes = [note(45, 0), note(50, 0), note(53, 0), note(57, 0)];
    expect(sorted(bassToRemove(notes, "slash", 1))).toEqual([0]);
  });

  it("keeps the same note above the root", () => {
    // G/B: B2 G3 B3 D4 — B3 is the chord's third
    const notes = [note(47, 0), note(55, 0), note(59, 0), note(62, 0)];
    expect(sorted(bassToRemove(notes, "slash", 1))).toEqual([0]);
  });

  it("leaves root-position chords alone", () => {
    const notes = [note(48, 0), note(52, 0), note(55, 0), note(60, 0)];
    expect(sorted(bassToRemove(notes, "slash", 1))).toEqual([]);
  });

  it("leaves a chord that wouldn't be one any more", () => {
    // C/E as E2 C3 only: one note would be left
    expect(sorted(bassToRemove([note(40, 0), note(48, 0)], "slash", 1))).toEqual([]);
  });
});

describe("the low strings", () => {
  const notes = [
    note(40, 0, { string: 1 }),
    note(45, 0, { string: 2 }),
    note(50, 0, { string: 3 }),
    note(41, 480, { string: 1, struck: false }),
    note(43, 720, { string: 1, grace: true }),
    note(60, 960),
  ];

  it("takes every note on the lowest string, held and grace ones too", () => {
    expect(sorted(bassToRemove(notes, "lowString", 1))).toEqual([0, 3, 4]);
  });

  it("takes the two lowest strings", () => {
    expect(sorted(bassToRemove(notes, "lowStrings", 1))).toEqual([0, 1, 3, 4]);
  });
});

describe("a piano's left hand", () => {
  it("is the lower staff of a grand staff", () => {
    const notes = [note(72, 0, { staff: 0 }), note(55, 0, { staff: 0 }), note(64, 0, { staff: 1 }), note(36, 0, { staff: 1 })];
    expect(sorted(bassToRemove(notes, "leftHand", 2))).toEqual([2, 3]);
  });

  it("is below middle C on one staff", () => {
    const notes = [note(60, 0), note(59, 0), note(36, 480), note(72, 480)];
    expect(sorted(bassToRemove(notes, "leftHand", 1))).toEqual([1, 2]);
  });
});

describe("the removals kept by a tab", () => {
  const removal = { track: 1, firstBar: 2, lastBar: 5, mode: "slash" as const };

  it("reads them back, dropping malformed ones", () => {
    expect(readBassRemovals([
      removal,
      { ...removal, mode: "treble" },
      { ...removal, lastBar: 1 },
      { ...removal, track: -1 },
      "lowest",
      null,
    ])).toEqual([removal]);
    expect(readBassRemovals(undefined)).toEqual([]);
    expect(readBassRemovals({})).toEqual([]);
  });

  it("knows the modes used on exactly these bars", () => {
    const removals = [removal, { ...removal, mode: "lowest" as const }, { ...removal, lastBar: 6, mode: "leftHand" as const }];
    expect(modesDone(removals, 1, 2, 5)).toEqual(["slash", "lowest"]);
    expect(modesDone(removals, 0, 2, 5)).toEqual([]);
    expect(sameRemoval(removal, { ...removal })).toBe(true);
    expect(sameRemoval(removal, { ...removal, firstBar: 3 })).toBe(false);
  });
});
