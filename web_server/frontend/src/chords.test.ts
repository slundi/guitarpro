import { describe, expect, it } from "vitest";

import {
  type ChordBar,
  type ChordNote,
  beatTicks,
  chordDiagram,
  detectBar,
  detectTrack,
  identifyChord,
  parseChordsMode,
} from "./chords";

const name = (pitches: number[], power = true, flats = false): string | null =>
  identifyChord(pitches, flats, power)?.name ?? null;

describe("naming a chord", () => {
  it("names the examples", () => {
    // F5: F2 + C3 struck together; Am; Dm over its fifth.
    expect(name([41, 48])).toBe("F5");
    expect(name([57, 60, 64])).toBe("Am");
    expect(name([45, 50, 53, 57])).toBe("Dm/A");
  });

  it("finds 7ths, slash basses and extended chords", () => {
    expect(name([48, 52, 55, 58])).toBe("C7");
    // A 7th without its fifth.
    expect(name([48, 52, 58])).toBe("C7");
    expect(name([47, 50, 55])).toBe("G/B");
    expect(name([50, 53, 57, 60])).toBe("Dm7");
    expect(name([48, 52, 55, 62])).toBe("Cadd9");
    expect(name([43, 47, 50, 53, 57])).toBe("G9");
  });

  it("prefers the root in the bass on a tie", () => {
    expect(name([43, 48, 50])).toBe("Gsus4");
    expect(name([48, 50, 55])).toBe("Csus2");
  });

  it("breaks other ties the same way in every key", () => {
    // F A# C over C, and the same moved up 2 (G C D over D): one reading.
    const original = identifyChord([48, 53, 58, 65], false, true);
    const moved = identifyChord([50, 55, 60, 67], false, true);
    expect(original?.suffix).toBe(moved?.suffix);
    expect(((moved?.root ?? 0) - (original?.root ?? 0) + 12) % 12).toBe(2);
  });

  it("spells with flats when the key has them", () => {
    expect(name([46, 50, 53], true, true)).toBe("Bb");
    expect(name([46, 50, 53], true, false)).toBe("A#");
  });

  it("names nothing that isn't cleanly a chord", () => {
    expect(name([60])).toBeNull();
    expect(name([60, 72])).toBeNull();
    expect(name([60, 61, 64, 67])).toBeNull();
    // Root and fifth alone are a power chord only when allowed.
    expect(name([41, 48], false)).toBeNull();
    expect(name([])).toBeNull();
  });
});

const bar = (notes: Array<[number, number]>, length = 3840, beat = 960): ChordBar => ({
  length,
  beat,
  flats: false,
  notes: notes.map(([pitch, onset]): ChordNote => ({ pitch, onset, string: null, fret: null })),
});

const names = (found: ReturnType<typeof detectBar>): Array<[string, number]> =>
  found.map((detected) => [detected.chord.name, detected.onset]);

describe("finding the chords of a bar", () => {
  it("hears an arpeggio over the whole bar as one chord", () => {
    const arpeggio = bar([[57, 0], [60, 480], [64, 960], [69, 1440], [64, 1920], [60, 2400], [57, 2880], [60, 3360]]);
    expect(names(detectBar(arpeggio))).toEqual([["Am", 0]]);
  });

  it("splits at a chord change in the middle", () => {
    const change = bar([[48, 0], [52, 480], [55, 960], [52, 1440], [43, 1920], [47, 2400], [50, 2880], [55, 3360]]);
    expect(names(detectBar(change))).toEqual([["C", 0], ["G", 1920]]);
  });

  it("finds a block chord among single notes", () => {
    const mixed = bar([[60, 0], [62, 480], [66, 960], [55, 1920], [59, 1920], [62, 1920]]);
    expect(names(detectBar(mixed))).toEqual([["G", 1920]]);
  });

  it("doesn't take a passing bass note under a power chord for a fifthless 7th", () => {
    // C5 (C3 G3) struck, then an open A2 alone: not "Am7".
    const riff = bar([[48, 0], [55, 0], [45, 480], [48, 960], [55, 960], [45, 1440]], 1920, 960);
    expect(names(detectBar(riff))).toEqual([["C5", 0], ["C5", 960]]);
    // Struck all together, A C G is a fifthless Am7.
    expect(names(detectBar(bar([[45, 0], [48, 0], [55, 0]])))).toEqual([["Am7", 0]]);
  });

  it("names a power chord riff once, never a bass line", () => {
    const riff = bar([0, 480, 960, 1440, 1920, 2400, 2880, 3360].flatMap((onset): Array<[number, number]> => [[48, onset], [55, onset]]));
    expect(names(detectBar(riff))).toEqual([["C5", 0]]);
    const bassLine = bar([[48, 0], [55, 960], [48, 1920], [55, 2880]]);
    expect(detectBar(bassLine)).toEqual([]);
  });

  it("uses dotted-quarter beats in compound time", () => {
    expect(beatTicks(4, 4)).toBe(960);
    expect(beatTicks(3, 4)).toBe(960);
    expect(beatTicks(6, 8)).toBe(1440);
    expect(beatTicks(12, 8)).toBe(1440);
    expect(beatTicks(3, 8)).toBe(480);
    expect(beatTicks(2, 2)).toBe(1920);
    // 6/8: two beats, a chord each.
    const sixEight = bar([[48, 0], [52, 480], [55, 960], [45, 1440], [48, 1920], [52, 2400]], 2880, 1440);
    expect(names(detectBar(sixEight))).toEqual([["C", 0], ["Am", 1440]]);
  });
});

describe("a track's chords", () => {
  it("names a chord once until it changes or a bar has none", () => {
    const am = bar([[57, 0], [60, 0], [64, 0]]);
    const silent = bar([[60, 0]]);
    const found = detectTrack([am, am, silent, am]).map((chords) => chords.map((detected) => detected.chord.name));
    expect(found).toEqual([["Am"], [], [], ["Am"]]);
  });
});

describe("diagrams", () => {
  const fretted = (string: number, fret: number, onset = 0): ChordNote => ({ pitch: 0, onset, string, fret });

  it("draw the shape played, highest string first", () => {
    // Open C: A string fret 3, D 2, G open, B 1, high E open, low E unplayed.
    const openC = [fretted(2, 3), fretted(3, 2), fretted(4, 0), fretted(5, 1), fretted(6, 0)];
    expect(chordDiagram(openC, 6)).toEqual({ strings: [0, 1, 0, 2, 3, -1], firstFret: 1 });
  });

  it("start higher up the neck for a high shape, first fret played kept", () => {
    const barre = [fretted(1, 8), fretted(2, 10), fretted(3, 10), fretted(4, 9), fretted(5, 8), fretted(6, 8), fretted(6, 12, 480)];
    expect(chordDiagram(barre, 6)).toEqual({ strings: [8, 8, 9, 10, 10, 8], firstFret: 8 });
  });

  it("have none without tab", () => {
    expect(chordDiagram([{ pitch: 60, onset: 0, string: null, fret: null }], 6)).toBeNull();
    expect(chordDiagram([fretted(1, 3)], 0)).toBeNull();
  });

  it("remember the mode", () => {
    expect(parseChordsMode("diagrams")).toBe("diagrams");
    expect(parseChordsMode("names")).toBe("names");
    expect(parseChordsMode("x")).toBe("off");
    expect(parseChordsMode(null)).toBe("off");
  });
});
