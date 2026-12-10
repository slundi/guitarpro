import { describe, expect, it } from "vitest";

import {
  type Alternative,
  type ChordPick,
  alternativesRequest,
  chordAtPoint,
  chordSpecOf,
  diagramOf,
  distinctNotes,
  formatEffort,
  isBlock,
  isPicked,
  readChordPicks,
  rewrittenBeats,
  secondsBetween,
  tuningFromLowest,
  withoutBeats,
  withPick,
} from "./chordAlternatives";
import { popoverPlace } from "./chordPopover";

/** alphaTab's standard tuning: the highest string first. */
const STAFF_TUNING = [64, 59, 55, 50, 45, 40];

/** Frets from the lowest string, "x" not played: "x 3 2 0 1 0". */
function shape(frets: string): { string: number; fret: number }[] {
  return frets.split(" ").flatMap((fret, index) => (fret === "x" ? [] : [{ string: index + 1, fret: Number(fret) }]));
}

function alternative(notes: { string: number; fret: number; finger: number }[], extra: Partial<Alternative> = {}): Alternative {
  return { notes, barres: [], shape: 1, moves: 0, total: 1, impossible: false, position: 1, written: false, ...extra };
}

const at = (bar: number, beat: number) => ({ track: 0, staff: 0, bar, voice: 0, beat });

describe("what the request says", () => {
  it("counts the tuning from the lowest string", () => {
    expect(tuningFromLowest(STAFF_TUNING)).toEqual([40, 45, 50, 55, 59, 64]);
  });

  it("tells a block chord, strummed again, from an arpeggio", () => {
    const c = shape("x 3 2 0 1 0");
    expect(isBlock([c])).toBe(true);
    expect(isBlock([c, [...c].reverse()])).toBe(true);
    expect(isBlock([[c[0]], [c[1]], [c[2]]])).toBe(false);
    expect(isBlock([])).toBe(false);
  });

  it("lists each written note once, in time order", () => {
    const beats = [[{ string: 2, fret: 3 }], [{ string: 4, fret: 0 }, { string: 2, fret: 3 }], [{ string: 5, fret: 1 }]];
    expect(distinctNotes(beats)).toEqual([{ string: 2, fret: 3 }, { string: 4, fret: 0 }, { string: 5, fret: 1 }]);
  });

  it("names the chord as the overlay does, with its tones and slash bass", () => {
    // C/G: G C E.
    expect(chordSpecOf([43, 48, 52], true, true)).toEqual({ root: 0, tones: [0, 4, 7], bass: 7, block: true });
    // Am7.
    expect(chordSpecOf([45, 52, 55, 60], true, true)).toMatchObject({ root: 9, tones: [9, 0, 4, 7], bass: null });
    // A cluster no template names: its own pitch classes over its lowest.
    expect(chordSpecOf([48, 49, 50], true, true)).toEqual({ root: 0, tones: [0, 1, 2], bass: null, block: true });
  });

  it("builds the request from the shown staff's tuning and capo", () => {
    const before = { notes: shape("3 2 0 0 0 3"), seconds: 0.5 };
    const request = alternativesRequest(STAFF_TUNING, 2, [shape("x 3 2 0 1 0")], before, null);
    expect(request.tuning).toEqual([40, 45, 50, 55, 59, 64]);
    expect(request.capo).toBe(2);
    expect(request.notes).toEqual(shape("x 3 2 0 1 0"));
    // An open C shape under a capo at 2 sounds D.
    expect(request.chord).toEqual({ root: 2, tones: [2, 6, 9], bass: null, block: true });
    expect(request.before).toBe(before);
    expect(request.after).toBeNull();
    const arpeggio = alternativesRequest(STAFF_TUNING, 0, [[{ string: 2, fret: 3 }], [{ string: 3, fret: 2 }], [{ string: 4, fret: 0 }]], null, null);
    expect(arpeggio.chord.block).toBe(false);
  });

  it("times the moves at the tempo", () => {
    expect(secondsBetween(960, 120)).toBe(0.5);
    expect(secondsBetween(1920, 60)).toBe(2);
    expect(secondsBetween(960, 0)).toBe(60);
  });
});

describe("what a pick rewrites", () => {
  const asked = [{ string: 1, fret: 3 }, { string: 4, fret: 0 }];
  const moved = alternative([{ string: 1, fret: 3, finger: 2 }, { string: 3, fret: 5, finger: 4 }]);

  it("moves each written note where the same-notes alternative puts it", () => {
    const beats = [[{ string: 4, fret: 0 }], [{ string: 1, fret: 3 }, { string: 4, fret: 0 }]];
    expect(rewrittenBeats(beats, asked, moved, "same")).toEqual([
      [{ string: 3, fret: 5, finger: 4 }],
      [{ string: 1, fret: 3, finger: 2 }, { string: 3, fret: 5, finger: 4 }],
    ]);
    // A note the request didn't list stays, unfingered.
    expect(rewrittenBeats([[{ string: 6, fret: 1 }]], asked, moved, "same")).toEqual([[{ string: 6, fret: 1, finger: 0 }]]);
  });

  it("puts another voicing's notes on every beat", () => {
    const voicing = alternative([{ string: 2, fret: 3, finger: 1 }, { string: 3, fret: 5, finger: 3 }, { string: 4, fret: 5, finger: 4 }]);
    const rewritten = rewrittenBeats([asked, asked], asked, voicing, "voicing");
    expect(rewritten).toEqual([voicing.notes, voicing.notes]);
    expect(rewritten[0]).not.toBe(voicing.notes);
  });
});

describe("picks", () => {
  const first: ChordPick = { beats: [{ at: at(1, 0), notes: [{ string: 2, fret: 3, finger: 3 }] }] };
  const second: ChordPick = { beats: [{ at: at(2, 0), notes: [{ string: 3, fret: 2, finger: 2 }] }, { at: at(2, 1), notes: [] }] };

  it("replaces what was picked on the same beats", () => {
    const again: ChordPick = { beats: [{ at: at(1, 0), notes: [{ string: 5, fret: 8, finger: 1 }] }] };
    expect(withPick([first, second], again)).toEqual([second, again]);
    expect(withPick([first], second)).toEqual([first, second]);
  });

  it("drops the picks touching beats", () => {
    expect(withoutBeats([first, second], [at(2, 1)])).toEqual([first]);
    expect(withoutBeats([first, second], [at(5, 0)])).toEqual([first, second]);
  });

  it("tells whether rewrites are the ones shown", () => {
    expect(isPicked([first, second], first.beats)).toBe(true);
    expect(isPicked([first], [{ at: at(1, 0), notes: [{ string: 2, fret: 4, finger: 3 }] }])).toBe(false);
    expect(isPicked([first], second.beats)).toBe(false);
    expect(isPicked([first], [])).toBe(false);
  });

  it("reads saved picks, dropping malformed ones", () => {
    expect(readChordPicks(JSON.parse(JSON.stringify([first, second])))).toEqual([first, second]);
    expect(readChordPicks(null)).toEqual([]);
    expect(readChordPicks([{ beats: [] }, { beats: [{ at: at(0, 0), notes: [{ string: 0, fret: 1, finger: 1 }] }] }])).toEqual([]);
    expect(readChordPicks([{ beats: [{ at: { ...at(0, 0), voice: 1.5 }, notes: [] }] }])).toEqual([]);
    expect(readChordPicks([{ beats: [{ at: at(0, 0), notes: [{ string: 1, fret: 1, finger: 5 }] }] }])).toEqual([]);
    expect(readChordPicks([{ beats: "x" }, 3])).toEqual([]);
  });
});

describe("diagrams", () => {
  it("draws an open chord from the nut, open and unplayed strings above", () => {
    const notes = [
      { string: 2, fret: 3, finger: 3 },
      { string: 3, fret: 2, finger: 2 },
      { string: 4, fret: 0, finger: 0 },
      { string: 5, fret: 1, finger: 1 },
      { string: 6, fret: 0, finger: 0 },
    ];
    const model = diagramOf(notes, [], 6);
    expect(model).toMatchObject({ strings: 6, firstFret: 1, rows: 4, open: [4, 6], muted: [1] });
    expect(model.dots.map((dot) => dot.string)).toEqual([2, 3, 5]);
  });

  it("starts a shape high on the neck at its lowest fret", () => {
    const barre = { finger: 1, fret: 8, low_string: 1, high_string: 6 };
    const notes = shape("8 10 10 9 8 8").map((note) => ({ ...note, finger: note.fret === 8 ? 1 : 3 }));
    const model = diagramOf(notes, [barre], 6);
    expect(model).toMatchObject({ firstFret: 8, rows: 4, open: [], muted: [], barres: [barre] });
    // A wide one gets more rows; open strings only, the nut.
    expect(diagramOf([{ string: 1, fret: 7, finger: 1 }, { string: 3, fret: 12, finger: 4 }], [], 6).rows).toBe(6);
    expect(diagramOf([{ string: 1, fret: 0, finger: 0 }], [], 4)).toMatchObject({ firstFret: 1, open: [1], muted: [2, 3, 4] });
  });

  it("shows efforts with one decimal", () => {
    expect(formatEffort(1.57)).toBe("1.6");
    expect(formatEffort(10)).toBe("10.0");
  });
});

describe("the popover's place", () => {
  it("opens below and right of the click, inside the view", () => {
    expect(popoverPlace(100, 100, 300, 200, 1000, 800)).toEqual({ left: 100, top: 112 });
    expect(popoverPlace(900, 100, 300, 200, 1000, 800)).toEqual({ left: 692, top: 112 });
    expect(popoverPlace(100, 700, 300, 200, 1000, 800)).toEqual({ left: 100, top: 488 });
    expect(popoverPlace(0, 50, 300, 900, 1000, 800)).toEqual({ left: 8, top: 8 });
  });
});

describe("the chord clicked", () => {
  // Two staves of one system: notation lines at 280–320, tab at 390–455.
  const spots = [
    { item: "C5 over notation", top: 280, bottom: 320, x: 136 },
    { item: "C5 over tab", top: 390, bottom: 455, x: 136 },
    { item: "next C5", top: 280, bottom: 320, x: 400 },
  ];

  it("is the one above the staff nearest below the click", () => {
    expect(chordAtPoint(spots, 140, 170)).toBe("C5 over notation");
    expect(chordAtPoint(spots, 140, 360)).toBe("C5 over tab");
    expect(chordAtPoint(spots, 390, 170)).toBe("next C5");
  });

  it("is none below every staff or too far along it", () => {
    expect(chordAtPoint(spots, 140, 500)).toBeNull();
    expect(chordAtPoint(spots, 900, 170)).toBeNull();
    expect(chordAtPoint([], 0, 0)).toBeNull();
  });
});
