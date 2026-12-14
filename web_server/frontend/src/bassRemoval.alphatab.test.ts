// Remove bass on alphaTab's own model of real files: the right notes go
// (with what's tied on from them), no kept note links to a removed one, a
// beat left without notes is a rest, and everything comes back exactly.

import { readFileSync } from "node:fs";

import * as alphaTab from "@coderline/alphatab";
import { describe, expect, it } from "vitest";

import { type BassRemoval, BassRemover } from "./bassRemoval";
import { isStruck } from "./chordRewrite";

type Beat = alphaTab.model.Beat;
type Note = alphaTab.model.Note;
type Score = alphaTab.model.Score;

function load(name: string): Score {
  const path = new URL(`../../../test/${name}`, import.meta.url);
  return alphaTab.importer.ScoreLoader.loadScoreFromBytes(new Uint8Array(readFileSync(path)), new alphaTab.Settings());
}

function everyBeat(score: Score): Beat[] {
  return score.tracks.flatMap((track) =>
    track.staves.flatMap((staff) => staff.bars.flatMap((bar) => bar.voices.flatMap((voice) => voice.beats)))
  );
}

const LINKS = [
  "tieOrigin",
  "tieDestination",
  "hammerPullOrigin",
  "hammerPullDestination",
  "slurOrigin",
  "slurDestination",
  "slideOrigin",
  "slideTarget",
] as const;

/** Everything a removal may touch, for the whole score. */
function snapshot(score: Score) {
  return everyBeat(score).map((beat) => ({
    notes: [...beat.notes],
    links: beat.notes.map((note) => [...LINKS.map((field) => note[field]), note.isHammerPullOrigin, note.isSlurDestination, note.index]),
    lookup: [...beat.noteStringLookup.entries()],
    marks: [beat.slap, beat.pop, beat.tap, beat.vibrato, beat.pickStroke, beat.brushType],
    min: beat.minNote,
    max: beat.maxNote,
  }));
}

/** Links from a note still on a beat to one that isn't. */
function danglingLinks(score: Score): string[] {
  const shown = new Set<Note>(everyBeat(score).flatMap((beat) => beat.notes));
  return everyBeat(score).flatMap((beat) =>
    beat.notes.flatMap((note) => LINKS.flatMap((field) => {
      const other = note[field];
      return other && !shown.has(other) ? [`${field} of bar ${beat.voice.bar.index + 1}`] : [];
    }))
  );
}

function barBeats(score: Score, removal: BassRemoval): Beat[] {
  return score.tracks[removal.track].staves.flatMap((staff) =>
    staff.bars.slice(removal.firstBar, removal.lastBar + 1).flatMap((bar) => bar.voices.flatMap((voice) => voice.beats))
  );
}

describe("removing bass on Demo v5.gp5", () => {
  it("takes the lowest note of each chord of the rhythm guitar, and puts it back", () => {
    const score = load("Demo v5.gp5");
    const removal: BassRemoval = { track: 0, firstBar: 0, lastBar: 3, mode: "lowest" };
    const before = snapshot(score);
    const struckBefore = new Map(barBeats(score, removal).map((beat) => [beat, beat.notes.filter(isStruck)]));
    const remover = new BassRemover();
    const count = remover.apply(score, removal);
    expect(count).toBeGreaterThan(0);
    for (const [beat, struck] of struckBefore) {
      if (struck.length < 2 || beat.graceType !== alphaTab.model.GraceType.None) continue;
      const lowest = struck.reduce((low, note) => (note.realValue < low.realValue ? note : low));
      expect(beat.notes).not.toContain(lowest);
      expect(beat.notes.length).toBeGreaterThan(0);
    }
    expect(danglingLinks(score)).toEqual([]);
    remover.restoreAll();
    expect(snapshot(score)).toEqual(before);
  });

  it("empties the bass's two lowest strings into rests, its hammer-ons let go", () => {
    const score = load("Demo v5.gp5");
    const removal: BassRemoval = { track: 3, firstBar: 36, lastBar: 40, mode: "lowStrings" };
    const before = snapshot(score);
    const lowBefore = barBeats(score, removal).flatMap((beat) => beat.notes.filter((note) => note.string <= 2));
    expect(lowBefore.length).toBeGreaterThan(0);
    const remover = new BassRemover();
    remover.apply(score, removal);
    for (const beat of barBeats(score, removal)) {
      expect(beat.notes.some((note) => note.string <= 2)).toBe(false);
      if (beat.notes.length === 0) {
        expect(beat.isRest).toBe(true);
        expect([beat.slap, beat.pop, beat.tap]).toEqual([false, false, false]);
      }
    }
    expect(barBeats(score, removal).some((beat) => beat.isRest)).toBe(true);
    expect(danglingLinks(score)).toEqual([]);
    expect(remover.changedBeats.length).toBeGreaterThan(0);
    remover.restoreAll();
    expect(snapshot(score)).toEqual(before);
  });

  it("takes the notes tied on from a removed one, past the selection", () => {
    const score = load("Demo v5.gp5");
    // A chord whose lowest note is held on into a later beat.
    const beat = everyBeat(score).find((candidate) => {
      const struck = candidate.notes.filter(isStruck);
      if (struck.length < 2 || candidate.graceType !== alphaTab.model.GraceType.None) return false;
      const lowest = struck.reduce((low, note) => (note.realValue < low.realValue ? note : low));
      return lowest.tieDestination !== null;
    });
    if (!beat) throw new Error("no held chord in Demo v5");
    const bar = beat.voice.bar;
    const struck = beat.notes.filter(isStruck);
    const lowest = struck.reduce((low, note) => (note.realValue < low.realValue ? note : low));
    const held = lowest.tieDestination as Note;
    const removal: BassRemoval = { track: bar.staff.track.index, firstBar: bar.index, lastBar: bar.index, mode: "lowest" };
    const before = snapshot(score);
    const remover = new BassRemover();
    remover.apply(score, removal);
    expect(beat.notes).not.toContain(lowest);
    expect(held.beat.notes).not.toContain(held);
    expect(danglingLinks(score)).toEqual([]);
    remover.restoreAll();
    expect(snapshot(score)).toEqual(before);
  });

  it("puts two removals on one beat back as written", () => {
    const score = load("Demo v5.gp5");
    const before = snapshot(score);
    const remover = new BassRemover();
    remover.apply(score, { track: 0, firstBar: 0, lastBar: 1, mode: "lowest" });
    remover.apply(score, { track: 0, firstBar: 0, lastBar: 1, mode: "lowStrings" });
    remover.restoreAll();
    expect(snapshot(score)).toEqual(before);
  });

  it("leaves a drum track alone", () => {
    const score = load("Demo v5.gp5");
    const remover = new BassRemover();
    expect(remover.apply(score, { track: 4, firstBar: 0, lastBar: 10, mode: "lowest" })).toBe(0);
  });
});

describe("removing bass on Effects.gp5", () => {
  it("lets slides and hammer-ons go of removed notes", () => {
    const score = load("Effects.gp5");
    const before = snapshot(score);
    const remover = new BassRemover();
    const count = remover.apply(score, { track: 0, firstBar: 0, lastBar: 3, mode: "lowStrings" });
    expect(count).toBeGreaterThan(0);
    expect(danglingLinks(score)).toEqual([]);
    remover.restoreAll();
    expect(snapshot(score)).toEqual(before);
  });
});

describe("a piano's left hand", () => {
  it("is the lower staff of a grand staff, even its notes above middle C", () => {
    const importer = new alphaTab.importer.AlphaTexImporter();
    importer.initFromString(
      `\\track "Piano" \\instrument piano
\\staff {score} \\clef G2 c5.4 (e5 g5).4 c6.2 |
\\staff {score} \\clef F4 c3.4 (e3 g3).4 c4.2 |`,
      new alphaTab.Settings(),
    );
    const score = importer.readScore();
    const bars = score.masterBars.length - 1;
    const notesOf = (staff: number) =>
      score.tracks[0].staves[staff].bars.flatMap((bar) => bar.voices.flatMap((voice) => voice.beats.flatMap((beat) => beat.notes)));
    const upper = notesOf(0).length;
    const lower = notesOf(1).length;
    expect(lower).toBeGreaterThan(0);
    const before = snapshot(score);
    const remover = new BassRemover();
    expect(remover.apply(score, { track: 0, firstBar: 0, lastBar: bars, mode: "leftHand" })).toBe(lower);
    expect(notesOf(0)).toHaveLength(upper);
    expect(notesOf(1)).toHaveLength(0);
    // Its C4 too: the staff decides, not the pitch.
    expect(notesOf(0).every((note) => note.realValue >= 72)).toBe(true);
    remover.restoreAll();
    expect(snapshot(score)).toEqual(before);
  });

  it("is below middle C on one staff (clefs.gp)", () => {
    const score = load("clefs.gp");
    const notes = () => everyBeat(score).flatMap((beat) => beat.notes);
    const low = notes().filter((note) => note.realValue < 60).length;
    const remover = new BassRemover();
    expect(remover.apply(score, { track: 0, firstBar: 0, lastBar: score.masterBars.length - 1, mode: "leftHand" })).toBe(low);
    expect(notes().every((note) => note.realValue >= 60)).toBe(true);
    expect(danglingLinks(score)).toEqual([]);
  });
});

describe("slash chords on Chords.gp5", () => {
  it("leave no link dangling and come back", () => {
    const score = load("Chords.gp5");
    const before = snapshot(score);
    const remover = new BassRemover();
    remover.apply(score, { track: 0, firstBar: 0, lastBar: score.masterBars.length - 1, mode: "slash" });
    expect(danglingLinks(score)).toEqual([]);
    remover.restoreAll();
    expect(snapshot(score)).toEqual(before);
  });
});
