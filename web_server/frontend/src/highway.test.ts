import { describe, expect, it } from "vitest";

import {
  type BeatLookupLike,
  type Highway,
  type HighwayBeatLike,
  type HighwayCacheLike,
  type HighwayNoteLike,
  type MasterBarLookupLike,
  DEAD_NOTE_COLOR,
  DEFAULT_LOOKAHEAD_S,
  EMPTY_HIGHWAY,
  MAX_EXTRAPOLATION_MS,
  MAX_LOOKAHEAD_S,
  MIN_LOOKAHEAD_S,
  NEUTRAL_NOTE_COLOR,
  SINGLE_NOTE_COLOR,
  STRING_COLORS,
  buildHighway,
  clockTime,
  depthOf,
  depthScale,
  formatLookahead,
  markersBetween,
  noteColor,
  notesBetween,
  parseLookahead,
  parseNoteColoring,
  pitchColor,
  project,
  soundingAt,
  tempoMap,
  tickToMs,
} from "./highway";

const QUARTER = 960;
/** At 120 bpm a quarter lasts 500 ms. */
const BPM = 120;

function note(string: number, fret: number, extra: Partial<HighwayNoteLike> = {}): HighwayNoteLike {
  const tuning = [40, 45, 50, 55, 59, 64];
  return {
    fret,
    string,
    realValue: tuning[string - 1] + fret,
    isDead: false,
    isPercussion: false,
    isStringed: true,
    isTieDestination: false,
    ...extra,
  };
}

let nextBeatId = 1;
function beat(
  trackIndex: number,
  barIndex: number,
  notes: HighwayNoteLike[],
  duration = QUARTER,
  chord: string | null = null,
  capo = 0,
): HighwayBeatLike {
  return {
    id: nextBeatId++,
    playbackDuration: duration,
    displayStart: 0,
    graceType: 0,
    notes,
    chord: chord ? { name: chord } : null,
    voice: { bar: { index: barIndex, staff: { capo, track: { index: trackIndex } } } },
  };
}

/** A master bar whose slices each highlight the given beats. */
function masterBar(
  index: number,
  start: number,
  slices: { beat: HighwayBeatLike; playbackStart: number }[][],
  tempo = BPM,
): MasterBarLookupLike {
  let first: BeatLookupLike | null = null;
  for (const slice of [...slices].reverse()) first = { highlightedBeats: slice, nextBeat: first };
  return { start, tempoChanges: [{ tick: start, tempo }], masterBar: { index }, firstBeat: first };
}

describe("preferences", () => {
  it("parses the note coloring", () => {
    expect(parseNoteColoring("pitch")).toBe("pitch");
    expect(parseNoteColoring("finger")).toBe("finger");
    expect(parseNoteColoring("rainbow")).toBe("string");
    expect(parseNoteColoring(null)).toBe("string");
  });

  it("parses and clamps the lookahead", () => {
    expect(parseLookahead("4.5")).toBe(4.5);
    expect(parseLookahead("0.2")).toBe(MIN_LOOKAHEAD_S);
    expect(parseLookahead("99")).toBe(MAX_LOOKAHEAD_S);
    expect(parseLookahead("abc")).toBe(DEFAULT_LOOKAHEAD_S);
    expect(parseLookahead("")).toBe(DEFAULT_LOOKAHEAD_S);
    expect(parseLookahead(null)).toBe(DEFAULT_LOOKAHEAD_S);
    expect(formatLookahead(2.5)).toBe("2.5 s");
  });
});

describe("tempo", () => {
  it("converts ticks at a constant tempo", () => {
    const map = tempoMap([masterBar(0, 0, []), masterBar(1, 4 * QUARTER, [])]);
    expect(map).toEqual([{ tick: 0, ms: 0, bpm: BPM }]);
    expect(tickToMs(map, QUARTER)).toBe(500);
    expect(tickToMs(map, 8 * QUARTER)).toBe(4000);
  });

  it("follows tempo changes", () => {
    const map = tempoMap([masterBar(0, 0, [], 120), masterBar(1, 4 * QUARTER, [], 60)]);
    expect(map).toEqual([
      { tick: 0, ms: 0, bpm: 120 },
      { tick: 4 * QUARTER, ms: 2000, bpm: 60 },
    ]);
    expect(tickToMs(map, 5 * QUARTER)).toBe(3000);
  });

  it("assumes the first tempo from the start and survives no tempo", () => {
    const late: MasterBarLookupLike = { start: 0, tempoChanges: [{ tick: QUARTER, tempo: 60 }], masterBar: { index: 0 }, firstBeat: null };
    expect(tickToMs(tempoMap([late]), QUARTER)).toBe(1000);
    expect(tempoMap([])).toEqual([{ tick: 0, ms: 0, bpm: 120 }]);
    const sameTick: MasterBarLookupLike = {
      start: 0,
      tempoChanges: [{ tick: 0, tempo: 100 }, { tick: 0, tempo: 60 }],
      masterBar: { index: 0 },
      firstBeat: null,
    };
    expect(tempoMap([sameTick])).toEqual([{ tick: 0, ms: 0, bpm: 60 }]);
  });
});

describe("buildHighway", () => {
  it("is empty without a cache", () => {
    expect(buildHighway(null, 0)).toBe(EMPTY_HIGHWAY);
  });

  it("lists the track's notes once, in time, with bars and chords", () => {
    const first = beat(0, 0, [note(1, 0), note(2, 2)], 2 * QUARTER, "Em");
    const second = { ...beat(0, 0, [note(3, 2, { isDead: true })], QUARTER), displayStart: 2 * QUARTER };
    const other = beat(1, 0, [note(1, 5)]);
    const cache: HighwayCacheLike = {
      masterBars: [
        masterBar(0, 0, [
          [{ beat: first, playbackStart: 0 }, { beat: other, playbackStart: 0 }],
          // `first` spans two slices: listed again with the same start.
          [{ beat: first, playbackStart: 0 }],
          [{ beat: second, playbackStart: 2 * QUARTER }],
        ]),
      ],
    };
    const highway = buildHighway(cache, 0);
    expect(highway.notes).toEqual([
      { start: 0, end: 1000, string: 1, fret: 0, tabFret: 0, pitch: 40, dead: false, bar: 1, onset: 0 },
      { start: 0, end: 1000, string: 2, fret: 2, tabFret: 2, pitch: 47, dead: false, bar: 1, onset: 0 },
      { start: 1000, end: 1500, string: 3, fret: 2, tabFret: 2, pitch: 52, dead: true, bar: 1, onset: 2 * QUARTER },
    ]);
    expect(highway.bars).toEqual([{ ms: 0, number: 1 }]);
    expect(highway.chords).toEqual([{ ms: 0, name: "Em" }]);
    expect(highway.longestMs).toBe(1000);
  });

  it("keys notes by their beat's written start, grace notes by none", () => {
    const grace = { ...beat(0, 0, [note(5, 2)], 120), graceType: 1 };
    const main = { ...beat(0, 0, [note(5, 3)], 2 * QUARTER), displayStart: QUARTER };
    const cache: HighwayCacheLike = {
      masterBars: [
        masterBar(0, 0, [
          [{ beat: grace, playbackStart: QUARTER - 120 }],
          [{ beat: main, playbackStart: QUARTER }],
        ]),
      ],
    };
    const highway = buildHighway(cache, 0);
    expect(highway.notes.map((entry) => [entry.tabFret, entry.onset])).toEqual([
      [2, null],
      [3, QUARTER],
    ]);
  });

  it("unrolls repeats: a beat replayed later is a new note", () => {
    const riff = beat(0, 0, [note(1, 3)]);
    const cache: HighwayCacheLike = {
      masterBars: [
        masterBar(0, 0, [[{ beat: riff, playbackStart: 0 }]]),
        masterBar(0, 4 * QUARTER, [[{ beat: riff, playbackStart: 4 * QUARTER }]]),
      ],
    };
    const highway = buildHighway(cache, 0);
    expect(highway.notes.map((entry) => entry.start)).toEqual([0, 2000]);
    expect(highway.bars).toEqual([{ ms: 0, number: 1 }, { ms: 2000, number: 1 }]);
  });

  it("lengthens a note with its tie instead of adding one", () => {
    const held = beat(0, 0, [note(2, 2)]);
    const tied = beat(0, 1, [note(2, 2, { isTieDestination: true })]);
    const cache: HighwayCacheLike = {
      masterBars: [
        masterBar(0, 0, [[{ beat: held, playbackStart: 0 }]]),
        masterBar(1, QUARTER, [[{ beat: tied, playbackStart: QUARTER }]]),
      ],
    };
    const highway = buildHighway(cache, 0);
    expect(highway.notes).toHaveLength(1);
    expect(highway.notes[0]).toMatchObject({ start: 0, end: 1000 });
  });

  it("keeps a tie destination without an origin as a note", () => {
    const orphan = beat(0, 0, [note(2, 2, { isTieDestination: true })]);
    const cache: HighwayCacheLike = { masterBars: [masterBar(0, 0, [[{ beat: orphan, playbackStart: 0 }]])] };
    expect(buildHighway(cache, 0).notes).toHaveLength(1);
  });

  it("adds the capo to the neck position, skips drums, places non-stringed notes by pitch", () => {
    const capoed = beat(0, 0, [note(1, 1), note(1, 0, { isPercussion: true })], QUARTER, null, 3);
    const piano = beat(0, 0, [{ ...note(1, 0), isStringed: false, realValue: 60 }]);
    const cache: HighwayCacheLike = {
      masterBars: [masterBar(0, 0, [[{ beat: capoed, playbackStart: 0 }, { beat: piano, playbackStart: 0 }]])],
    };
    expect(buildHighway(cache, 0).notes).toEqual([
      { start: 0, end: 500, string: 1, fret: 4, tabFret: 1, pitch: 41, dead: false, bar: 1, onset: 0 },
      { start: 0, end: 500, string: 0, fret: 0, tabFret: 0, pitch: 60, dead: false, bar: 1, onset: 0 },
    ]);
  });
});

describe("windows", () => {
  const highway: Highway = {
    ...EMPTY_HIGHWAY,
    notes: [
      { start: 0, end: 4000, string: 1, fret: 0, tabFret: 0, pitch: 40, dead: false, bar: 1, onset: 0 },
      { start: 1000, end: 1500, string: 2, fret: 2, tabFret: 2, pitch: 47, dead: false, bar: 1, onset: 0 },
      { start: 2000, end: 2500, string: 3, fret: 2, tabFret: 2, pitch: 52, dead: false, bar: 2, onset: 0 },
      { start: 9000, end: 9500, string: 3, fret: 4, tabFret: 4, pitch: 54, dead: false, bar: 5, onset: 0 },
    ],
    longestMs: 4000,
  };

  it("finds ringing and coming notes", () => {
    expect(notesBetween(highway, 1600, 3000).map((entry) => entry.start)).toEqual([0, 2000]);
    expect(notesBetween(highway, 5000, 8000)).toEqual([]);
    expect(notesBetween(EMPTY_HIGHWAY, 0, 1000)).toEqual([]);
  });

  it("finds the notes sounding now", () => {
    expect(soundingAt(highway, 1200).map((entry) => entry.pitch)).toEqual([40, 47]);
    expect(soundingAt(highway, 1500).map((entry) => entry.pitch)).toEqual([40]);
    expect(soundingAt(highway, 9600)).toEqual([]);
  });

  it("finds bars and chords in a window", () => {
    const bars = [{ ms: 0, number: 1 }, { ms: 2000, number: 2 }, { ms: 4000, number: 3 }];
    expect(markersBetween(bars, 1000, 4000).map((bar) => bar.number)).toEqual([2, 3]);
    expect(markersBetween(bars, 0, 0).map((bar) => bar.number)).toEqual([1]);
    expect(markersBetween([], 0, 10)).toEqual([]);
  });
});

describe("clock", () => {
  it("runs on between reports at the playback speed", () => {
    const clock = { ms: 1000, at: 50, playing: true, rate: 0.5 };
    expect(clockTime(clock, 250)).toBe(1100);
    expect(clockTime(clock, 10)).toBe(1000);
  });

  it("stops when paused and when the player stalls", () => {
    expect(clockTime({ ms: 1000, at: 0, playing: false, rate: 1 }, 400)).toBe(1000);
    expect(clockTime({ ms: 1000, at: 0, playing: true, rate: 1 }, 10_000)).toBe(1000 + MAX_EXTRAPOLATION_MS);
  });
});

describe("colors", () => {
  const plain = { string: 2, pitch: 45, dead: false };

  it("colors by string, pitch, finger or not at all", () => {
    expect(noteColor(plain, "off")).toBe(SINGLE_NOTE_COLOR);
    expect(noteColor(plain, "string")).toBe(STRING_COLORS[1]);
    expect(noteColor({ ...plain, string: 9 }, "string")).toBe(STRING_COLORS[0]);
    expect(noteColor(plain, "pitch")).toBe(pitchColor(45));
    expect(noteColor(plain, "finger", () => "#123456")).toBe("#123456");
  });

  it("falls back where the encoding doesn't apply", () => {
    expect(noteColor({ ...plain, string: 0 }, "string")).toBe(SINGLE_NOTE_COLOR);
    expect(noteColor(plain, "finger")).toBe(NEUTRAL_NOTE_COLOR);
    expect(noteColor({ ...plain, dead: true }, "pitch")).toBe(DEAD_NOTE_COLOR);
  });

  it("gives each pitch class its own hue, the same in every octave", () => {
    expect(pitchColor(60)).toBe("hsl(0, 78%, 62%)");
    expect(pitchColor(72)).toBe(pitchColor(60));
    expect(pitchColor(64)).toBe("hsl(120, 78%, 62%)");
  });
});

describe("perspective", () => {
  it("maps time to depth", () => {
    expect(depthOf(1500, 1000, 1000)).toBe(0.5);
    expect(depthOf(500, 1000, 1000)).toBe(-0.5);
    expect(depthOf(10, 0, 0)).toBe(0);
  });

  it("shrinks toward the vanishing point", () => {
    expect(depthScale(0)).toBe(1);
    expect(depthScale(1)).toBeCloseTo(1 / 4);
    expect(depthScale(-1)).toBe(1);
    const vanishing = { x: 500, y: 0 };
    expect(project(vanishing, 100, 600, 0)).toEqual({ x: 100, y: 600, scale: 1 });
    const far = project(vanishing, 100, 600, 1);
    expect(far.x).toBeCloseTo(500 - 400 / 4);
    expect(far.y).toBeCloseTo(150);
  });
});
