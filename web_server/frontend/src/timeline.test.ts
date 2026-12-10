import { describe, expect, it } from "vitest";

import {
  QUARTER_TICKS,
  type TimelineBeat,
  type TimelineMasterBar,
  type TimelineScore,
  type TimelineStep,
  type TimelineTrack,
  barContent,
  barContents,
  barOnsets,
  barSignatures,
  busyLevel,
  cellLabel,
  columnAt,
  columnOfStep,
  columnSections,
  columnWidths,
  endingNumbers,
  fitCellWidth,
  fittingItems,
  headerBars,
  isJump,
  joinsPrevious,
  lookupSeconds,
  parseLayout,
  placeColumns,
  playedSteps,
  sectionSpans,
  stepAtTick,
  stepGroups,
  stepX,
  timelineCells,
  writtenSteps,
} from "./timeline";

const note = (tied = false) => ({ isTieDestination: tied });
const beat = (start: number, notes: TimelineBeat["notes"] = [note()], extra: Partial<TimelineBeat> = {}): TimelineBeat =>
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

// ── Layout switches (13.3) ──────────────────────────────────────────────────

const BAR = 4 * QUARTER_TICKS;
const lookup = (index: number, start: number, tempo: number | null = null) => ({
  start,
  end: start + BAR,
  masterBar: { index },
  tempoChanges: tempo === null ? [] : [{ tick: start, tempo }],
});
const step = (bar: number, pass = 1, seconds = 2): TimelineStep => ({ bar, start: 0, end: BAR, seconds, pass });

describe("steps", () => {
  it("times a bar from its tempo changes", () => {
    expect(lookupSeconds(lookup(0, 0, 120))).toBe(2);
    // Half the bar at 120, half at 60.
    expect(lookupSeconds({ ...lookup(0, 0), tempoChanges: [{ tick: 0, tempo: 120 }, { tick: BAR / 2, tempo: 60 }] })).toBe(3);
    // No tempo given: the one before.
    expect(lookupSeconds(lookup(0, 0), 60)).toBe(4);
  });

  it("lists the bars as played, each pass numbered, the tempo carried on", () => {
    const played = playedSteps([lookup(0, 0, 60), lookup(1, BAR), lookup(0, 2 * BAR), lookup(1, 3 * BAR), lookup(2, 4 * BAR, 120)]);
    expect(played.map((item) => [item.bar, item.pass])).toEqual([[0, 1], [1, 1], [0, 2], [1, 2], [2, 1]]);
    expect(played.map((item) => item.seconds)).toEqual([4, 4, 4, 4, 2]);
    expect(isJump(played, 2)).toBe(true);
    expect(isJump(played, 1)).toBe(false);
    expect(isJump(played, 0)).toBe(false);
  });

  it("gives the written bars their first pass, or their written tick and tempo", () => {
    const score: TimelineScore = {
      tempo: 60,
      tracks: [],
      masterBars: [masterBar(), masterBar(4, 4, { tempoAutomations: [{ value: 120 }] }), masterBar(3, 4)],
    };
    const played = playedSteps([lookup(0, 0, 60), lookup(0, BAR, 60)]);
    expect(writtenSteps(score, played)).toEqual([
      { bar: 0, start: 0, end: BAR, seconds: 4, pass: 1 },
      { bar: 1, start: BAR, end: 2 * BAR, seconds: 2, pass: 1 },
      { bar: 2, start: 2 * BAR, end: 2 * BAR + 3 * QUARTER_TICKS, seconds: 1.5, pass: 1 },
    ]);
    // A written tick given by the model wins over counting.
    const withStart: TimelineScore = { ...score, masterBars: [masterBar(4, 4, { start: 100 })] };
    expect(writtenSteps(withStart, null)[0].start).toBe(100);
  });

  it("finds the step playing at a tick", () => {
    const played = playedSteps([lookup(0, 0), lookup(1, BAR), lookup(0, 2 * BAR)]);
    expect(stepAtTick(played, 0)).toBe(0);
    expect(stepAtTick(played, 2 * BAR + 5)).toBe(2);
    expect(stepAtTick(played, 3 * BAR)).toBeNull();
    expect(stepAtTick(played, -1)).toBeNull();
  });
});

describe("collapsing runs", () => {
  const riff = [beat(0, [{ isTieDestination: false, realValue: 40, string: 6, fret: 0 }], { playbackDuration: 960 })];
  const other = [beat(0, [{ isTieDestination: false, realValue: 42, string: 6, fret: 2 }], { playbackDuration: 960 })];

  it("says what a bar plays, so equal bars compare equal", () => {
    const lead = track("Lead", [[riff], [riff], [other], [[rest(0)]]]);
    expect(barContent(lead, 0)).toBe(barContent(lead, 1));
    expect(barContent(lead, 0)).not.toBe(barContent(lead, 2));
    expect(barContent(lead, 3)).toBe("");
    expect(barContent(lead, 9)).toBe("");
  });

  it("joins bars playing the same in every track, unless the header shows something", () => {
    const score: TimelineScore = {
      tempo: 120,
      masterBars: [masterBar(), masterBar(), masterBar(), masterBar(4, 4, { section: { marker: "B", text: "" } }), masterBar(), masterBar(3, 4)],
      tracks: [
        track("Lead", [[riff], [riff], [riff], [riff], [riff], [riff]]),
        track("Bass", [[riff], [riff], [other], [other], [other], [other]]),
      ],
    };
    const header = headerBars(score);
    const contents = barContents(score);
    const steps = score.masterBars.map((_, index) => step(index));
    const joins = steps.map((_, index) => joinsPrevious(steps, index, header, contents, new Set([4])));
    // 1: same in both tracks; 2: the bass differs; 3: a marker; 4: a mark
    // (section or setup part); 5: a new time signature.
    expect(joins).toEqual([false, true, false, false, false, false]);
    // Repeat signs and voltas break runs too.
    const repeats: TimelineScore = { ...score, masterBars: [masterBar(4, 4, { repeatCount: 2 }), masterBar(), masterBar(4, 4, { alternateEndings: 1 })] };
    const repeatSteps = [step(0), step(1), step(2)];
    expect(repeatSteps.map((_, index) => joinsPrevious(repeatSteps, index, headerBars(repeats), barContents(repeats), new Set()))).toEqual([false, false, false]);
    // A jump (played order) breaks a run, even back to the same bar.
    const again = [step(1), step(1, 2)];
    expect(joinsPrevious(again, 1, header, contents, new Set())).toBe(false);
    expect(joinsPrevious(steps, 1, [], contents, new Set())).toBe(false);
  });

  it("groups joined steps into runs, an opened run one by one", () => {
    const joins = [false, true, true, false, true];
    expect(stepGroups(joins, new Set())).toEqual([{ first: 0, last: 2 }, { first: 3, last: 4 }]);
    expect(stepGroups(joins, new Set([0]))).toEqual([{ first: 0, last: 0 }, { first: 1, last: 1 }, { first: 2, last: 2 }, { first: 3, last: 4 }]);
    expect(stepGroups([], new Set())).toEqual([]);
  });
});

describe("columns", () => {
  const groups = [{ first: 0, last: 0 }, { first: 1, last: 3 }, { first: 4, last: 4 }];
  const steps = [step(0, 1, 2), step(1, 1, 2), step(2, 1, 2), step(3, 1, 2), step(4, 1, 6)];

  it("sizes columns: fixed, or by duration with runs kept at the cell width", () => {
    expect(columnWidths(groups, steps, false, 22, 6, 30_000)).toEqual([22, 22, 22]);
    // A typical bar lasts 2 s → 22 px; the 6 s bar is three times as wide.
    expect(columnWidths(groups, steps, true, 22, 6, 30_000)).toEqual([22, 22, 66]);
    // Too wide overall: scaled down, never under 3 px.
    expect(columnWidths(groups, steps, true, 22, 6, 55)).toEqual([11, 11, 33]);
    expect(columnWidths(groups, steps, true, 22, 6, 1)).toEqual([3, 3, 3]);
  });

  it("places columns, finds them under the mouse and puts steps on them", () => {
    const columns = placeColumns(groups, [20, 30, 10]);
    expect(columns.map((column) => column.x)).toEqual([0, 20, 50]);
    expect(columnAt(columns, 0)).toBe(0);
    expect(columnAt(columns, 49)).toBe(1);
    expect(columnAt(columns, 60)).toBeNull();
    expect(columnAt(columns, -1)).toBeNull();
    expect(columnOfStep(columns, 2)).toBe(1);
    expect(columnOfStep(columns, 9)).toBeNull();
    expect(stepX(columns, 0, 0.5)).toBe(10);
    // Step 2 is the middle third of the run's 30 px.
    expect(stepX(columns, 2, 0)).toBe(30);
    expect(stepX(columns, 4, 5)).toBe(60);
    expect(stepX(columns, 9, 0)).toBeNull();
  });

  it("spreads the sections over the columns, split at jumps", () => {
    const spans = [{ label: "A", name: null, first: 0, last: 1 }, { label: "B", name: "Chorus", first: 2, last: 3 }];
    const played = [step(0), step(1), step(0, 2), step(1, 2), step(2), step(3)];
    const columns = placeColumns(played.map((_, index) => ({ first: index, last: index })), played.map(() => 10));
    expect(columnSections(columns, played, spans).map(({ span, x, width }) => [span.label, x, width])).toEqual([
      ["A", 0, 20],
      ["A", 20, 20],
      ["B", 40, 20],
    ]);
    // A run counts up to its last bar.
    const runColumns = placeColumns([{ first: 0, last: 1 }, { first: 2, last: 2 }], [10, 10]);
    const written = [step(0), step(1), step(2)];
    expect(columnSections(runColumns, written, [{ label: "A", name: null, first: 0, last: 2 }])).toHaveLength(1);
    expect(columnSections(runColumns, written, [])).toEqual([]);
  });

  it("knows the time signature in force at each bar", () => {
    const header = headerBars({ tempo: 120, tracks: [], masterBars: [masterBar(), masterBar(), masterBar(3, 4), masterBar(3, 4)] });
    expect(barSignatures(header)).toEqual(["4/4", "4/4", "3/4", "3/4"]);
  });
});

describe("parseLayout", () => {
  it("reads the switches, all off when unreadable", () => {
    expect(parseLayout(null)).toEqual({ played: false, duration: false, collapse: false, effort: false });
    expect(parseLayout("{oops")).toEqual({ played: false, duration: false, collapse: false, effort: false });
    expect(parseLayout("3")).toEqual({ played: false, duration: false, collapse: false, effort: false });
    expect(parseLayout('{"played":true,"collapse":"yes"}')).toEqual({ played: true, duration: false, collapse: false, effort: false });
    expect(parseLayout('{"effort":true}')).toEqual({ played: false, duration: false, collapse: false, effort: true });
  });
});
