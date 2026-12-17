import { describe, expect, it } from "vitest";
import { CHORD_EDIT_SUFFIXES, PendingChords, beatKey, canWriteChords, chordNoteParts, parseChordName } from "./chordEdit";

describe("parseChordName", () => {
  it("reads root, kind and bass as the server does", () => {
    expect(parseChordName("Dm/A")).toEqual({ root: 2, suffix: "m", bass: 9, name: "Dm/A" });
    expect(parseChordName(" Bb ")).toEqual({ root: 10, suffix: "", bass: null, name: "Bb" });
    expect(parseChordName("C#m7b5")?.name).toBe("C#m7b5");
    expect(parseChordName("Eb/Bb")?.name).toBe("Eb/Bb");
    expect(parseChordName("aaug(maj7)")?.name).toBe("Aaug(maj7)");
  });

  it("drops a bass equal to the root and spells with flats when one is flat", () => {
    expect(parseChordName("G/G")?.name).toBe("G");
    expect(parseChordName("C/Bb")?.name).toBe("C/Bb");
    expect(parseChordName("A#/C")?.name).toBe("A#/C");
  });

  it("refuses what the file can't take", () => {
    for (const text of ["", "H", "Cmaj", "C/X", "Cm/", "C##", "Cé", "/A"]) expect(parseChordName(text)).toBeNull();
  });

  it("takes every kind", () => {
    for (const suffix of CHORD_EDIT_SUFFIXES) expect(parseChordName(`A${suffix}`)?.suffix).toBe(suffix);
  });
});

describe("canWriteChords", () => {
  it("takes Guitar Pro files, not MuseScore ones", () => {
    for (const name of ["a.gp3", "a.gp4", "a.gp5", "a.gpx", "a.gp"]) expect(canWriteChords(name)).toBe(true);
    for (const name of ["a.mscz", "a", null]) expect(canWriteChords(name)).toBe(false);
  });
});

describe("PendingChords", () => {
  const beat = { track: 1, bar: 3, voice: 0, onset: 960 };

  it("keeps one edit per beat, in order", () => {
    const pending = new PendingChords();
    pending.put({ ...beat, chord: { name: "Am" } }, false);
    pending.put({ ...beat, chord: { name: "C" } }, false);
    pending.put({ track: 0, bar: 9, voice: 1, onset: 0, chord: null }, true);
    expect(pending.count).toBe(2);
    expect(pending.changes().map((change) => change.chord?.name ?? null)).toEqual([null, "C"]);
    expect(pending.get(beat)?.chord?.name).toBe("C");
    expect(beatKey(beat)).toBe("1:3:0:960");
  });

  it("removing a chord the file doesn't have just drops the edit", () => {
    const pending = new PendingChords();
    pending.put({ ...beat, chord: { name: "Am" } }, false);
    pending.put({ ...beat, chord: null }, false);
    expect(pending.count).toBe(0);
    pending.put({ ...beat, chord: null }, true);
    expect(pending.get(beat)?.chord).toBeNull();
    pending.revert(beat);
    expect(pending.count).toBe(0);
  });

  it("clears a track's edits or all", () => {
    const pending = new PendingChords();
    pending.put({ ...beat, chord: { name: "Am" } }, false);
    pending.put({ ...beat, track: 2, chord: { name: "G" } }, false);
    pending.clear(1);
    expect(pending.changes().map((change) => change.track)).toEqual([2]);
    pending.clear();
    expect(pending.count).toBe(0);
  });
});

describe("chordNoteParts", () => {
  it("lists what a track gets", () => {
    expect(chordNoteParts({ track: 0, name: "Gtr", set: 4, diagrams: 2, replaced: 1, removed: 3 })).toEqual([
      { kind: "set", count: 4, diagrams: 2 },
      { kind: "replaced", count: 1 },
      { kind: "removed", count: 3 },
    ]);
    expect(chordNoteParts({ track: 0, name: "Gtr", set: 0, diagrams: 0, replaced: 0, removed: 0 })).toEqual([]);
  });
});
