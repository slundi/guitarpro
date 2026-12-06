import { describe, expect, it } from "vitest";

import {
  QUARTER_TICKS,
  type TimelineBeat,
  type TimelineMasterBar,
  type TimelineScore,
  type TimelineTrack,
  barAt,
  barOnsets,
  busyLevel,
  cellLabel,
  cursorX,
  endingNumbers,
  fitCellWidth,
  fittingItems,
  headerBars,
  sectionSpans,
  timelineCells,
} from "./timeline";

const note = (tied = false) => ({ isTieDestination: tied });
const beat = (start: number, notes = [note()], extra: Partial<TimelineBeat> = {}): TimelineBeat =>
  ({ isRest: false, graceType: 0, playbackStart: start, notes, ...extra });
const rest = (start: number): TimelineBeat => ({ isRest: true, graceType: 0, playbackStart: start, notes: [] });

/** A track whose bars are given as voices of beats (one staff). */
const track = (name: string, bars: TimelineBeat[][][]): TimelineTrack =>
  ({ name, staves: [{ bars: bars.map((voices) => ({ voices: voices.map((beats) => ({ beats })) })) }] });

const masterBar = (numerator = 4, denominator = 4, extra: Partial<TimelineMasterBar> = {}): TimelineMasterBar => ({
  timeSignatureNumerator: numerator,
  timeSignatureDenominator: denominator,
  isRepeatStart: false,
  repeatCount: 0,
  alternateEndings: 0,
  section: null,
  tempoAutomations: [],
  calculateDuration: () => numerator * QUARTER_TICKS * (4 / denominator),
  ...extra,
});

describe("busyLevel", () => {
  it("is a fixed scale of notes per quarter note", () => {
    expect(busyLevel(0, 4)).toBe(0);
    expect(busyLevel(4, 4)).toBe(1);
    expect(busyLevel(8, 4)).toBe(2);
    expect(busyLevel(16, 4)).toBe(3);
    expect(busyLevel(17, 4)).toBe(4);
    // The same speed in 6/8 (three quarters) as in 4/4.
    expect(busyLevel(6, 3)).toBe(2);
  });
});

describe("barOnsets", () => {
  it("counts each moment notes start once: chords, voices and staves together", () => {
    const chord = [note(), note(), note()];
    const lead = track("Lead", [[[beat(0, chord), beat(960), beat(1920, [note(true)]), rest(2880)], [beat(960), beat(3360)]]]);
    // 0 (chord), 960 (both voices), 3360; the tied note and the rest don't count.
    expect(barOnsets(lead, 0)).toBe(3);
  });

  it("leaves grace notes out and survives missing bars", () => {
    const grace = track("G", [[[beat(0, [note()], { graceType: 1 }), beat(0)]]]);
    expect(barOnsets(grace, 0)).toBe(1);
    expect(barOnsets(grace, 5)).toBe(0);
    const twoStaves: TimelineTrack = {
      name: "Piano",
      staves: [
        { bars: [{ voices: [{ beats: [beat(0)] }] }] },
        { bars: [{ voices: [{ beats: [beat(0), beat(480)] }] }] },
      ],
    };
    expect(barOnsets(twoStaves, 0)).toBe(2);
  });
});

describe("timelineCells", () => {
  it("gives each track × bar its onsets and level", () => {
    const eighths = Array.from({ length: 8 }, (_, index) => beat(index * 480));
    const score: TimelineScore = {
      tempo: 120,
      masterBars: [masterBar(), masterBar()],
      tracks: [track("Lead", [[eighths], [[rest(0)]]]), track("Bass", [[[beat(0)]], [[beat(0), beat(1920)]]])],
    };
    expect(timelineCells(score)).toEqual([
      [{ onsets: 8, level: 2 }, { onsets: 0, level: 0 }],
      [{ onsets: 1, level: 1 }, { onsets: 2, level: 1 }],
    ]);
  });
});

describe("header", () => {
  it("says what changes: time signature, tempo, markers, repeats, voltas", () => {
    const score: TimelineScore = {
      tempo: 120,
      tracks: [],
      masterBars: [
        masterBar(4, 4, { isRepeatStart: true, section: { marker: "A", text: "Intro" } }),
        masterBar(4, 4, { repeatCount: 2, alternateEndings: 0b01 }),
        masterBar(3, 4, { alternateEndings: 0b10, tempoAutomations: [{ value: 96.4 }] }),
        masterBar(3, 4, { section: { marker: "B", text: " " } }),
      ],
    };
    expect(headerBars(score)).toEqual([
      { number: 1, timeSignature: "4/4", tempo: 120, marker: "Intro", repeatStart: true, repeatEnd: null, endings: [] },
      { number: 2, timeSignature: null, tempo: null, marker: null, repeatStart: false, repeatEnd: 2, endings: [1] },
      { number: 3, timeSignature: "3/4", tempo: 96, marker: null, repeatStart: false, repeatEnd: null, endings: [2] },
      { number: 4, timeSignature: null, tempo: null, marker: "B", repeatStart: false, repeatEnd: null, endings: [] },
    ]);
    expect(endingNumbers(0b1011)).toEqual([1, 2, 4]);
  });

  it("puts the form sections (1-based) within the score", () => {
    const sections = [
      { label: "A", bar_start: 1, bar_end: 4, name: "Verse" },
      { label: "B", bar_start: 5, bar_end: 40 },
      { label: "C", bar_start: 50, bar_end: 60 },
    ];
    expect(sectionSpans(sections, 8)).toEqual([
      { label: "A", name: "Verse", first: 0, last: 3 },
      { label: "B", name: null, first: 4, last: 7 },
    ]);
  });
});

describe("geometry", () => {
  it("finds the bar under the mouse and places the cursor", () => {
    expect(barAt(0, 20, 10)).toBe(0);
    expect(barAt(59, 20, 10)).toBe(2);
    expect(barAt(200, 20, 10)).toBeNull();
    expect(barAt(-1, 20, 10)).toBeNull();
    expect(cursorX(2, 0.5, 20)).toBe(50);
    expect(cursorX(2, 3, 20)).toBe(60);
  });

  it("narrows the cells for long scores, never below the minimum", () => {
    expect(fitCellWidth(100, 22, 6, 30_000)).toBe(22);
    expect(fitCellWidth(2000, 22, 6, 30_000)).toBe(15);
    expect(fitCellWidth(100_000, 22, 6, 30_000)).toBe(6);
    expect(fitCellWidth(0, 22, 6, 30_000)).toBe(22);
  });

  it("keeps header items that don't overlap", () => {
    const items = [
      { x: 40, width: 30, label: "c" },
      { x: 0, width: 50, label: "a" },
      { x: 60, width: 10, label: "d" },
      { x: 100, width: 10, label: "e" },
    ];
    expect(fittingItems(items, 6).map((item) => item.label)).toEqual(["a", "d", "e"]);
  });
});

describe("cellLabel", () => {
  it("names the track, the bar and what's in it", () => {
    const words = { bar: (number: number) => `Bar ${number}`, notes: (count: number) => `${count} notes`, empty: "nothing" };
    expect(cellLabel("Lead", 12, { onsets: 14, level: 3 }, words)).toBe("Lead · Bar 13 · 14 notes");
    expect(cellLabel("Lead", 0, { onsets: 0, level: 0 }, words)).toBe("Lead · Bar 1 · nothing");
  });
});
