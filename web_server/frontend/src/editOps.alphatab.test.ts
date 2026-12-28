// The editor's operations on alphaTab's own model: links follow the notes,
// and undo puts everything back as it was.

import { readFileSync } from "node:fs";

import * as alphaTab from "@coderline/alphatab";
import { describe, expect, it } from "vitest";

import { type BeatRef, EditHistory, type Op, beatAt, durationIndex, durationOf, noteOn } from "./editOps";

type Score = alphaTab.model.Score;

const settings = new alphaTab.Settings();

function fromTex(bars: string): Score {
  const importer = new alphaTab.importer.AlphaTexImporter();
  importer.initFromString(`\\tuning (E4 B3 G3 D3 A2 E2) ${bars}`, settings);
  return importer.readScore();
}

const json = (score: Score) => alphaTab.model.JsonConverter.scoreToJson(score);
const at = (bar: number, beat: number): BeatRef => ({ track: 0, staff: 0, bar, voice: 0, beat });
const beats = (score: Score, bar: number) => score.tracks[0].staves[0].bars[bar].voices[0].beats;
/** "fret.string" per note, "r" for a rest, "-" for an empty beat. */
const written = (score: Score, bar: number) =>
  beats(score, bar).map((beat) =>
    beat.isEmpty ? "-" : beat.isRest ? "r" : beat.notes.map((note) => `${note.fret}.${note.string}`).join("+")
  );

/** Apply `ops`, check `after`, then undo them all and redo them all. */
function roundTrip(score: Score, ops: Op[], after: (score: Score) => void): void {
  const before = json(score);
  const history = new EditHistory();
  for (const op of ops) expect(history.apply(score, settings, op)).toBe(true);
  after(score);
  const edited = written(score, 0);
  while (history.undo(score, settings));
  expect(json(score)).toBe(before);
  while (history.redo(score, settings));
  after(score);
  expect(written(score, 0)).toEqual(edited);
  expect(history.ops).toEqual(ops);
}

describe("notes", () => {
  it("adds, changes and removes frets by string", () => {
    roundTrip(
      fromTex(":4 3.3 5.3 r r"),
      [
        { kind: "fret", at: at(0, 0), string: 1, fret: 3, duration: 4 },
        { kind: "fret", at: at(0, 1), string: 4, fret: 12, duration: 4 },
        { kind: "fret", at: at(0, 2), string: 2, fret: 0, duration: 4 },
        { kind: "removeNote", at: at(0, 0), string: 4 },
      ],
      (score) => {
        expect(written(score, 0)).toEqual(["3.1", "12.4", "0.2", "r"]);
        // A changed fret keeps the beat's own duration.
        expect(beats(score, 0)[1].duration).toBe(alphaTab.model.Duration.Quarter);
        expect(beats(score, 0)[0].getNoteOnString(1)?.fret).toBe(3);
        expect(beats(score, 0)[0].getNoteOnString(4)).toBeNull();
      },
    );
  });

  it("gives an empty bar's beat the typed duration", () => {
    const score = fromTex(":1 3.3 | 5.3");
    const history = new EditHistory();
    history.apply(score, settings, { kind: "removeBeat", at: at(1, 0) });
    history.apply(score, settings, { kind: "fret", at: at(1, 0), string: 1, fret: 5, duration: 4 });
    expect(beats(score, 1)[0].duration).toBe(alphaTab.model.Duration.Eighth);
    expect(written(score, 1)).toEqual(["5.1"]);
  });

  it("does nothing for a fret already there", () => {
    const history = new EditHistory();
    expect(history.apply(fromTex("3.3"), settings, { kind: "fret", at: at(0, 0), string: 4, fret: 3, duration: 3 })).toBe(false);
    expect(history.ops).toEqual([]);
  });

  it("replaces the last step for a second digit", () => {
    const score = fromTex(":4 r r r r");
    const history = new EditHistory();
    history.apply(score, settings, { kind: "fret", at: at(0, 0), string: 1, fret: 1, duration: 3 });
    history.amend(score, settings, { kind: "fret", at: at(0, 0), string: 1, fret: 12, duration: 3 });
    expect(written(score, 0)[0]).toBe("12.1");
    history.undo(score, settings);
    expect(written(score, 0)[0]).toBe("r");
    expect(history.undo(score, settings)).toBeNull();
  });
});

describe("links between notes", () => {
  const linked = () => fromTex(":4 3.3{h} 5.3 7.3{sl} 9.3 | -.3 5.2 r r");

  it("removes a hammer-on's, a slide's and a tie's target, and brings them back", () => {
    for (const [bar, beat, string] of [[0, 1, 4], [0, 3, 4], [1, 0, 4], [0, 0, 4]]) {
      const score = linked();
      roundTrip(score, [{ kind: "removeNote", at: at(bar, beat), string }], (edited) => {
        const remaining = edited.tracks[0].staves[0].bars.flatMap((item) => item.voices[0].beats.flatMap((each) => each.notes));
        for (const note of remaining) {
          for (const other of [note.tieOrigin, note.tieDestination, note.hammerPullOrigin, note.hammerPullDestination, note.slideTarget, note.slideOrigin]) {
            if (other) expect(remaining).toContain(other);
          }
        }
      });
    }
  });

  it("ties to the note before on the string, taking its fret, and unties", () => {
    roundTrip(fromTex(":4 7.3 r r r"), [
      { kind: "fret", at: at(0, 1), string: 4, fret: 2, duration: 3 },
      { kind: "tie", at: at(0, 1), string: 4, on: true, duration: 3 },
    ], (score) => {
      const note = noteOn(beats(score, 0)[1], 4);
      expect(note?.isTieDestination).toBe(true);
      expect(note?.fret).toBe(7);
    });
    const score = linked();
    const history = new EditHistory();
    expect(history.apply(score, settings, { kind: "tie", at: at(1, 0), string: 4, on: false, duration: 3 })).toBe(true);
    expect(noteOn(beats(score, 1)[0], 4)?.tieOrigin).toBeNull();
    // Nothing before on that string: no tie.
    expect(history.apply(score, settings, { kind: "tie", at: at(1, 1), string: 5, on: true, duration: 3 })).toBe(false);
  });

  it("makes the tied note where the string has none", () => {
    roundTrip(fromTex(":4 7.3 r r r"), [{ kind: "tie", at: at(0, 1), string: 4, on: true, duration: 3 }], (score) => {
      expect(written(score, 0)).toEqual(["7.4", "7.4", "r", "r"]);
    });
  });

  it("unties a note given another fret", () => {
    const score = linked();
    new EditHistory().apply(score, settings, { kind: "fret", at: at(1, 0), string: 4, fret: 2, duration: 3 });
    expect(noteOn(beats(score, 1)[0], 4)?.isTieDestination).toBe(false);
    expect(noteOn(beats(score, 1)[0], 4)?.fret).toBe(2);
  });
});

describe("beats", () => {
  it("changes a duration and dots", () => {
    roundTrip(fromTex(":4 3.3 3.3 3.3 3.3"), [{ kind: "duration", at: at(0, 1), duration: 4, dots: 1 }], (score) => {
      expect(beats(score, 0)[1].duration).toBe(alphaTab.model.Duration.Eighth);
      expect(beats(score, 0)[1].dots).toBe(1);
      expect(beats(score, 0)[2].playbackStart).toBe(960 + 720);
    });
  });

  it("inserts before a beat and after the last, and removes", () => {
    roundTrip(fromTex(":4 1.3 2.3"), [
      { kind: "insertBeat", at: at(0, 1), duration: 4, dots: 0 },
      { kind: "insertBeat", at: at(0, 3), duration: 3, dots: 0 },
      { kind: "removeBeat", at: at(0, 0) },
    ], (score) => {
      expect(written(score, 0)).toEqual(["r", "2.4", "r"]);
      expect(beats(score, 0).map((beat) => beat.index)).toEqual([0, 1, 2]);
    });
  });

  it("keeps a voice's last beat, empty, and the first beat's instrument", () => {
    roundTrip(fromTex(":1 3.3 | 5.3"), [{ kind: "removeBeat", at: at(0, 0) }], (score) => {
      expect(written(score, 0)).toEqual(["-"]);
      expect(beats(score, 0)[0].automations.length).toBeGreaterThan(0);
    });
  });

  it("turns a chord into a rest", () => {
    roundTrip(fromTex(":4 (3.3 5.2){v} r r r"), [{ kind: "rest", at: at(0, 0), duration: 3 }], (score) => {
      expect(written(score, 0)[0]).toBe("r");
    });
  });
});

it("replays the edits on the file's score", () => {
  const load = () =>
    alphaTab.importer.ScoreLoader.loadScoreFromBytes(
      new Uint8Array(readFileSync(new URL("../../../test/Demo v5.gp5", import.meta.url))),
      settings,
    );
  const score = load();
  const history = new EditHistory();
  history.apply(score, settings, { kind: "removeBeat", at: at(0, 0) });
  history.apply(score, settings, { kind: "fret", at: at(0, 0), string: 1, fret: 5, duration: 4 });
  const again = load();
  history.replay(again, settings);
  expect(written(again, 0)).toEqual(written(score, 0));
  expect(beatAt(again, at(0, 0))?.notes.length).toBe(beatAt(score, at(0, 0))?.notes.length);
  expect(history.undo(again, settings)).not.toBeNull();
});

it("numbers the durations from the whole note", () => {
  expect([1, 2, 3, 4, 5, 6, 7].map(durationOf)).toEqual([1, 2, 4, 8, 16, 32, 64]);
  expect(durationIndex(alphaTab.model.Duration.Eighth)).toBe(4);
});

/** A bar as `bar_notation` writes it (guitarpro/src/edit/notes.rs). */
function barNotation(score: Score, bar: number): string[][] {
  const voices = score.tracks[0].staves[0].bars[bar].voices.map((voice) => {
    const written = voice.beats
      .filter((beat) => beat.graceType === alphaTab.model.GraceType.None)
      .map((beat) => {
        if (beat.isEmpty) return "4 r";
        const tuplet = beat.tupletNumerator > 1 ? `/${beat.tupletNumerator}:${beat.tupletDenominator}` : "";
        const notes = [...beat.notes]
          .sort((first, second) => first.string - second.string)
          .map((note) => ` ${note.string}:${note.isDead ? "x" : note.fret}${note.isTieDestination ? "~" : ""}`);
        return `${beat.duration}${".".repeat(beat.dots)}${tuplet}${notes.join("") || " r"}`;
      });
    return written.length > 0 ? written : ["4 r"];
  });
  while (voices.length > 0 && voices[voices.length - 1].join() === "4 r") voices.pop();
  return voices;
}

/** A bar's repeat signs as `bar_marks` writes them. */
function barMarks(score: Score, bar: number): string {
  const master = score.masterBars[bar];
  const simile = score.tracks[0].staves[0].bars[bar].simileMark;
  return [
    master.isRepeatStart ? "|:" : "",
    master.repeatCount > 1 ? `:|${master.repeatCount}` : "",
    ["", "%", "%%", "%%"][simile],
  ].filter(Boolean).join(" ");
}

/** The cases the server's apply runs too. */
const shared = JSON.parse(readFileSync(new URL("../../../test/note_edits.json", import.meta.url), "utf8")) as {
  name: string;
  file: string;
  ops: Op[];
  bars: [number, string[][]][];
  marks?: [number, string][];
}[];

describe("the server's cases", () => {
  it.each(shared)("$name", ({ file, ops, bars, marks = [] }) => {
    const score = alphaTab.importer.ScoreLoader.loadScoreFromBytes(
      new Uint8Array(readFileSync(new URL(`../../../test/${file}`, import.meta.url))),
      settings,
    );
    const history = new EditHistory();
    for (const op of ops) expect(history.apply(score, settings, op)).toBe(true);
    for (const [bar, voices] of bars) expect(barNotation(score, bar), `bar ${bar}`).toEqual(voices);
    for (const [bar, signs] of marks) expect(barMarks(score, bar), `marks of bar ${bar}`).toEqual(signs);
    expect(history.savedOps).toEqual(ops);
  });
});

describe("bars and repeats", () => {
  const four = () => fromTex(":4 1.3{lyrics 0 'a'} 2.3 3.3 4.3 | 5.3 6.3 7.3 8.3 | r r r r | r r r r | r r r r");

  it("splits a beat into a triplet and makes it one again", () => {
    const score = fromTex(":4 3.3 5.3 r r");
    roundTrip(score, [{ kind: "triplet", at: at(0, 0), duration: 3 }], (edited) => {
      expect(written(edited, 0)).toEqual(["3.4", "r", "r", "5.4", "r", "r"]);
      expect(beats(edited, 0)[3].playbackStart).toBe(960);
    });
    const fresh = fromTex(":4 3.3 5.3 r r");
    const history = new EditHistory();
    history.apply(fresh, settings, { kind: "triplet", at: at(0, 1), duration: 3 });
    expect(history.apply(fresh, settings, { kind: "triplet", at: at(0, 2), duration: 3 })).toBe(true);
    expect(beats(fresh, 0).map((beat) => [beat.duration, beat.hasTuplet])).toEqual(Array(4).fill([4, false]));
    // A dotted beat has no triplet.
    history.apply(fresh, settings, { kind: "duration", at: at(0, 0), duration: 3, dots: 1 });
    expect(history.apply(fresh, settings, { kind: "triplet", at: at(0, 0), duration: 3 })).toBe(false);
  });

  it("opens and closes a repeat for the whole score", () => {
    roundTrip(four(), [
      { kind: "repeatStart", at: at(1, 0), on: true },
      { kind: "repeatEnd", at: at(2, 0), count: 3 },
    ], (score) => {
      const [, first, second] = score.masterBars;
      expect(first.repeatGroup).toBe(second.repeatGroup);
      expect(first.repeatGroup.closings.map((bar) => bar.index)).toEqual([2]);
      expect(second.repeatCount).toBe(3);
    });
  });

  it("repeats one or two bars, emptying them, and takes the sign away whole", () => {
    const score = four();
    roundTrip(score, [{ kind: "barRepeat", at: at(2, 0), bars: 2 }], (edited) => {
      expect([2, 3].map((bar) => barMarks(edited, bar))).toEqual(["%%", "%%"]);
    });
    const history = new EditHistory();
    history.apply(score, settings, { kind: "barRepeat", at: at(2, 0), bars: 2 });
    // No notes to type in a repeated bar.
    expect(history.apply(score, settings, { kind: "fret", at: at(2, 0), string: 1, fret: 1, duration: 3 })).toBe(false);
    history.apply(score, settings, { kind: "barRepeat", at: at(3, 0), bars: 0 });
    expect([2, 3].map((bar) => barMarks(score, bar))).toEqual(["", ""]);
    // Not enough bars before, or after.
    expect(history.apply(score, settings, { kind: "barRepeat", at: at(0, 0), bars: 1 })).toBe(false);
    expect(history.apply(score, settings, { kind: "barRepeat", at: at(4, 0), bars: 2 })).toBe(false);
    expect(history.apply(score, settings, { kind: "copyBars", at: at(2, 0), count: 4 })).toBe(false);
  });

  it("copies bars with their links, without their lyrics", () => {
    const score = fromTex(":4 3.3{h} 5.3 7.3 -.3 | r r r r");
    roundTrip(score, [{ kind: "copyBars", at: at(1, 0), count: 1 }], (edited) => {
      expect(written(edited, 1)).toEqual(written(edited, 0));
      const [first, second, third, held] = beats(edited, 1).map((beat) => beat.notes[0]);
      expect(first.hammerPullDestination).toBe(second);
      expect(held.tieOrigin).toBe(third);
      expect(beats(edited, 0)[0].notes[0].hammerPullDestination?.beat.voice.bar.index).toBe(0);
    });
    const copied = four();
    new EditHistory().apply(copied, settings, { kind: "copyBars", at: at(1, 0), count: 1 });
    expect(beats(copied, 1)[0].lyrics).toBeNull();
  });

  it("copies a repeated bar as what it plays", () => {
    const score = four();
    const history = new EditHistory();
    history.apply(score, settings, { kind: "barRepeat", at: at(1, 0), bars: 1 });
    history.apply(score, settings, { kind: "copyBars", at: at(2, 0), count: 2 });
    expect([2, 3].map((bar) => written(score, bar))).toEqual([written(score, 0), written(score, 0)]);
    expect([2, 3].map((bar) => barMarks(score, bar))).toEqual(["", ""]);
  });

  it("makes a voice where the bar has none, in every bar", () => {
    const score = four();
    const history = new EditHistory();
    const second: BeatRef = { ...at(1, 0), voice: 1 };
    expect(history.apply(score, settings, { kind: "fret", at: second, string: 1, fret: 3, duration: 1 })).toBe(true);
    expect(score.tracks[0].staves[0].bars.map((bar) => bar.voices.length)).toEqual([2, 2, 2, 2, 2]);
    expect(barNotation(score, 1)[1]).toEqual(["1 1:3"]);
    history.undo(score, settings);
    expect(barNotation(score, 1)).toHaveLength(1);
  });
});

it("counts beats for the server without grace beats, and keeps clear of them", () => {
  const score = fromTex(":8 3.3{gr} 5.3 7.3 r r");
  const history = new EditHistory();
  const apply = (op: Op) => history.apply(score, settings, op);
  expect(apply({ kind: "fret", at: at(0, 0), string: 4, fret: 1, duration: 3 })).toBe(false);
  expect(apply({ kind: "removeBeat", at: at(0, 1) })).toBe(false);
  expect(apply({ kind: "insertBeat", at: at(0, 1), duration: 3, dots: 0 })).toBe(false);
  expect(apply({ kind: "fret", at: at(0, 1), string: 4, fret: 2, duration: 3 })).toBe(true);
  expect(history.savedOps[0].at.beat).toBe(0);
  expect(history.ops[0].at.beat).toBe(1);
});
