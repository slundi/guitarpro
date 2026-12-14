// The view-only rewrite on alphaTab's own model of a real file: what a beat
// draws and sounds from changes, ties follow, and everything comes back.

import { readFileSync } from "node:fs";

import * as alphaTab from "@coderline/alphatab";
import { describe, expect, it } from "vitest";

import { ChordRewriter, beatAddress, beatAt, isStruck } from "./chordRewrite";

const DEMO = new URL("../../../test/Demo v5.gp5", import.meta.url);

type Beat = alphaTab.model.Beat;

function loadDemo(): alphaTab.model.Score {
  return alphaTab.importer.ScoreLoader.loadScoreFromBytes(new Uint8Array(readFileSync(DEMO)), new alphaTab.Settings());
}

function tabBeats(score: alphaTab.model.Score): Beat[] {
  return score.tracks.flatMap((track) =>
    track.staves
      .filter((staff) => staff.tuning.length > 0)
      .flatMap((staff) => staff.bars.flatMap((bar) => bar.voices.flatMap((voice) => voice.beats)))
  );
}

/** A beat of 3+ struck notes whose ties are `kind`. */
function chordBeat(score: alphaTab.model.Score, kind: "none" | "held" | "partial"): Beat {
  const found = tabBeats(score).find((beat) => {
    const struck = beat.notes.filter(isStruck);
    if (struck.length < 3) return false;
    const holds = struck.map((note) => note.tieDestination);
    if (kind === "none") return holds.every((hold) => hold === null) && beat.notes.every(isStruck);
    if (kind === "held") return holds.every((hold) => hold !== null && hold.beat === holds[0]?.beat);
    return holds.some((hold) => hold !== null) && holds.some((hold) => hold === null);
  });
  if (!found) throw new Error(`no ${kind} chord in Demo v5`);
  return found;
}

/** What a beat draws from. */
function snapshot(beat: Beat) {
  return {
    notes: beat.notes.map((note) => [note.string, note.fret, note.isTieDestination, note.tieOrigin, note.tieDestination]),
    objects: [...beat.notes],
    strings: [...beat.noteStringLookup.keys()].sort(),
    min: beat.minStringNote,
    max: beat.maxStringNote,
  };
}

const pitches = (beat: Beat) => beat.notes.map((note) => note.realValue).sort((left, right) => left - right);

describe("chord rewrites on Demo v5.gp5", () => {
  it("finds a beat by its address", () => {
    const score = loadDemo();
    const beat = chordBeat(score, "none");
    expect(beatAt(score, beatAddress(beat))).toBe(beat);
    expect(beatAt(score, { ...beatAddress(beat), bar: 9999 })).toBeNull();
  });

  it("moves the same notes to other strings: the sound stays, the drawing follows", () => {
    const score = loadDemo();
    const beat = chordBeat(score, "none");
    const before = snapshot(beat);
    const sounding = pitches(beat);
    const tuning = beat.voice.bar.staff.tuning;
    const capo = beat.voice.bar.staff.capo;
    // The lowest struck note one string up, five frets down, where it fits.
    const struck = beat.notes.filter(isStruck);
    const rewriter = new ChordRewriter();
    expect(rewriter.written(beat)).toEqual(struck.map((note) => ({ string: note.string, fret: note.fret })));
    const targets = struck.map((note) => ({ string: note.string, fret: note.fret, finger: 1 }));
    const low = struck.reduce((lowest, note) => (note.string < lowest.string ? note : lowest));
    const index = struck.indexOf(low);
    const free = [...Array(tuning.length).keys()].map((value) => value + 1).find((string) => {
      const fret = low.realValue - capo - tuning[tuning.length - string];
      return !struck.some((note) => note.string === string) && fret >= 0;
    });
    if (free === undefined) throw new Error("no free string");
    targets[index] = { string: free, fret: low.realValue - capo - tuning[tuning.length - free], finger: 2 };
    rewriter.rewrite(beat, targets);
    expect(pitches(beat)).toEqual(sounding);
    expect(beat.noteStringLookup.get(free)).toBe(low);
    expect(beat.minStringNote?.string).toBe(Math.min(...beat.notes.map((note) => note.string)));
    expect(beat.maxStringNote?.string).toBe(Math.max(...beat.notes.map((note) => note.string)));
    expect(rewriter.fingerOf(low)).toBe(2);
    expect(rewriter.isChanged(beat)).toBe(true);
    expect(rewriter.changed).toBe(true);
    // As written for the next pick or request.
    expect(rewriter.written(beat)).toEqual(before.notes.filter((_, at) => isStruck(before.objects[at])).map(([string, fret]) => ({ string, fret })));
    // alphaTab's notes in the same order, for what links them.
    expect(rewriter.writtenNotes(beat)).toEqual(before.objects.filter((note) => isStruck(note)));
    rewriter.restore(beat);
    expect(snapshot(beat)).toEqual(before);
    expect(rewriter.fingerOf(low)).toBeUndefined();
    expect(rewriter.changed).toBe(false);
  });

  it("puts another voicing with more or fewer notes, and takes it back", () => {
    const score = loadDemo();
    const beat = chordBeat(score, "none");
    const before = snapshot(beat);
    const rewriter = new ChordRewriter();
    const strings = beat.voice.bar.staff.tuning.length;
    const wide = [...Array(strings).keys()].map((value) => ({ string: value + 1, fret: 5, finger: 1 }));
    rewriter.rewrite(beat, wide);
    expect(beat.notes).toHaveLength(strings);
    expect(beat.notes.every((note, index) => note.index === index && note.beat === beat)).toBe(true);
    expect(beat.minStringNote?.string).toBe(1);
    expect(beat.maxStringNote?.string).toBe(strings);
    expect(beat.noteValueLookup.size).toBeGreaterThan(0);
    rewriter.rewrite(beat, wide.slice(0, 2));
    expect(beat.notes).toHaveLength(2);
    rewriter.restoreAll();
    expect(snapshot(beat)).toEqual(before);
  });

  it("holds a whole chord held by ties as the new notes", () => {
    const score = loadDemo();
    const beat = chordBeat(score, "held");
    const held = beat.notes.find(isStruck)?.tieDestination?.beat;
    if (!held) throw new Error("not held");
    const before = [snapshot(beat), snapshot(held)];
    const rewriter = new ChordRewriter();
    const voicing = [{ string: 1, fret: 3, finger: 2 }, { string: 2, fret: 5, finger: 3 }, { string: 3, fret: 5, finger: 4 }, { string: 4, fret: 4, finger: 1 }];
    rewriter.rewrite(beat, voicing);
    const placed = beat.notes.filter((note) => !note.isTieDestination && voicing.some((target) => target.string === note.string));
    expect(placed).toHaveLength(4);
    for (const note of placed) {
      const hold = note.tieDestination;
      expect(hold?.beat).toBe(held);
      expect(hold?.tieOrigin).toBe(note);
      expect([hold?.string, hold?.fret]).toEqual([note.string, note.fret]);
      expect(hold?.isTieDestination).toBe(true);
    }
    expect(rewriter.isChanged(held)).toBe(true);
    rewriter.restore(beat);
    expect([snapshot(beat), snapshot(held)]).toEqual(before);
  });

  it("lets each held note follow its own when only some are held", () => {
    const score = loadDemo();
    const beat = chordBeat(score, "partial");
    const struck = beat.notes.filter(isStruck);
    const holders = struck.flatMap((note) => (note.tieDestination ? [note.tieDestination.beat] : []));
    const before = [beat, ...holders].map(snapshot);
    const rewriter = new ChordRewriter();
    // Every struck note one fret up (on its string): the holds follow.
    rewriter.rewrite(beat, struck.map((note) => ({ string: note.string, fret: note.fret + 1, finger: 1 })));
    for (const note of struck) {
      if (note.tieDestination) expect(note.tieDestination.fret).toBe(note.fret);
    }
    // Fewer notes: a dropped note's hold goes too.
    const droppedHolds = struck.slice(1).flatMap((note) => (note.tieDestination ? [note.tieDestination] : []));
    expect(droppedHolds.length).toBeGreaterThan(0);
    rewriter.rewrite(beat, struck.slice(0, 1).map((note) => ({ string: note.string, fret: note.fret, finger: 1 })));

    for (const hold of droppedHolds) expect(hold.beat.notes.includes(hold)).toBe(false);
    rewriter.restoreAll();
    expect([beat, ...holders].map(snapshot)).toEqual(before);
  });
});
