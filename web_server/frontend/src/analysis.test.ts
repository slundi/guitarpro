import { describe, expect, it } from "vitest";

import {
  type FormSection,
  type FormTrack,
  type MasterBarBounds,
  type RepeatsData,
  BLOCK_COLORS,
  FORM_COLORS,
  besideBadge,
  blockColor,
  blockLabel,
  beatOnset,
  buildFingeringLookup,
  buildFormBands,
  compactSequence,
  findAssignment,
  fingerColor,
  formColor,
  formLabelSummary,
  formTrackAt,
  hasFingering,
  hasRepeatInfo,
  hexToRgb,
  indexMasterBars,
  parseBarRange,
  parseFingeringStyle,
  repeatsSummary,
  sectionBadgeText,
  sectionsAround,
  simileBars,
  simileHeading,
  simileLabel,
  DEFAULT_FINGER_COLORS,
  parseFingerColors,
  setFingerColors
} from "./analysis";

function repeats(overrides: Partial<RepeatsData> = {}): RepeatsData {
  return {
    written_measures: 8,
    sounding_measures: 8,
    sounding_includes_jumps: false,
    sounding_skips_jumps: false,
    sounding_truncated: false,
    navigation_events: [],
    repeat_blocks: [],
    play_sequence: [],
    play_sequence_truncated: false,
    simile_runs: [],
    ...overrides,
  };
}

const block = { open_bar: 1, close_bar: 4, total_plays: 2, plays: 2, volta_bars: [] };

describe("repeats", () => {
  it("wraps the block palette", () => {
    expect(blockColor(0)).toBe(BLOCK_COLORS[0]);
    expect(blockColor(BLOCK_COLORS.length + 1)).toBe(BLOCK_COLORS[1]);
  });

  it("has something to say with blocks or a different sounding length", () => {
    expect(hasRepeatInfo(repeats())).toBe(false);
    expect(hasRepeatInfo(repeats({ repeat_blocks: [block] }))).toBe(true);
    expect(hasRepeatInfo(repeats({ sounding_measures: 12 }))).toBe(true);
  });

  it("summarises blocks and the sounding length", () => {
    expect(repeatsSummary(repeats({ repeat_blocks: [block] }))).toBe("1 block · 8 sounding bars");
    const all = repeatsSummary(
      repeats({
        repeat_blocks: [block, block],
        sounding_measures: 20,
        sounding_includes_jumps: true,
        sounding_skips_jumps: true,
        sounding_truncated: true,
      }),
    );
    expect(all).toContain("2 blocks · 20 sounding bars (incl. jumps)");
    expect(all).toContain("D.S.S.");
    expect(all).toContain("cut short");
  });

  it("labels blocks, with their endings as a tooltip", () => {
    expect(blockLabel(block)).toEqual({ text: "Bars 1–4 ×2", title: null });
    const withEndings = {
      ...block,
      plays: 3,
      volta_bars: [
        { bar: 4, endings: [1, 2] },
        { bar: 5, endings: [3] },
      ],
    };
    expect(blockLabel(withEndings)).toEqual({
      text: "Bars 1–4 ×3 (2 volta)",
      title: "[1,2] bar 4, [3] bar 5",
    });
  });

  it("labels simile runs", () => {
    const run = { track: "Gtr", bars: "5-8", source_bars: "1-4", kind: "double" };
    expect(simileHeading([run])).toBe("1 simile run:");
    expect(simileHeading([run, run])).toBe("2 simile runs:");
    expect(simileLabel(run)).toEqual({
      text: "Gtr: bars 5-8",
      title: "source: bars 1-4 · double",
    });
    expect(simileLabel({ ...run, source_bars: undefined }).title).toBe("source: none · double");
  });

  it("reads bar ranges", () => {
    expect(parseBarRange("5-8")).toEqual([5, 8]);
    expect(parseBarRange("5")).toEqual([5, 5]);
    expect(parseBarRange("x")).toBeNull();
  });

  it("lists each simile bar once", () => {
    const runs = [
      { track: "A", bars: "2-4", kind: "single" },
      { track: "B", bars: "3-5", kind: "single" },
      { track: "C", bars: "?", kind: "single" },
    ];
    expect(simileBars(runs)).toEqual([2, 3, 4, 5]);
  });
});

describe("compactSequence", () => {
  const steps = (bars: Array<[number, number]>) => bars.map(([bar, pass]) => ({ bar, pass }));

  it("says when there's nothing", () => {
    expect(compactSequence(repeats())).toBe("(empty)");
  });

  it("joins consecutive bars of a pass, showing passes when bars repeat", () => {
    const data = repeats({
      play_sequence: steps([[1, 1], [2, 1], [3, 1], [1, 2], [2, 2], [4, 1]]),
    });
    expect(compactSequence(data)).toBe("1–3 (p1), 1–2 (p2), 4 (p1)");
  });

  it("hides passes for a single pass", () => {
    expect(compactSequence(repeats({ play_sequence: steps([[1, 1], [2, 1], [5, 1]]) }))).toBe(
      "1–2, 5",
    );
  });

  it("tells a shortened or cut sequence", () => {
    const sequence = steps([[1, 1], [2, 1]]);
    expect(
      compactSequence(
        repeats({ play_sequence: sequence, play_sequence_truncated: true, sounding_measures: 10 }),
      ),
    ).toBe("1–2, … (8 more)");
    expect(compactSequence(repeats({ play_sequence: sequence, sounding_truncated: true }))).toBe(
      "1–2, … (cut short)",
    );
  });
});

function bar(index: number, x: number, y: number, firstOfLine = false): MasterBarBounds {
  return { index, realBounds: { x, y, w: 100, h: 50 }, isFirstOfLine: firstOfLine };
}

describe("indexMasterBars", () => {
  it("indexes bars and measures the extent", () => {
    const indexed = indexMasterBars([
      { bars: [bar(0, 0, 0), bar(1, 100, 0)] },
      { bars: [bar(2, 0, 60, true), { realBounds: { x: 0, y: 0, w: 10, h: 10 } }] },
      {},
    ]);
    expect([...indexed.byIndex.keys()]).toEqual([0, 1, 2]);
    expect(indexed.width).toBe(200);
    expect(indexed.height).toBe(110);
  });
});

describe("form", () => {
  const section = (label: string, start: number, end: number, name?: string): FormSection => ({
    label,
    bar_start: start,
    bar_end: end,
    name,
  });

  it("colors labels by base letter", () => {
    expect(formColor("A")).toBe(FORM_COLORS[0]);
    expect(formColor("A''")).toBe(FORM_COLORS[0]);
    expect(formColor("B")).toBe(FORM_COLORS[1]);
    expect(formColor("?")).toBe(FORM_COLORS[0]);
  });

  it("picks the track, falling back to the first", () => {
    const track: FormTrack = { name: "Gtr", form: "[A]", sections: [] };
    expect(formTrackAt(null, 0)).toBeNull();
    expect(formTrackAt({ tracks: [] }, 0)).toBeNull();
    expect(formTrackAt({ tracks: [track] }, 5)).toBe(track);
  });

  it("summarises each label once with all its bars", () => {
    const track: FormTrack = {
      name: "Gtr",
      form: "",
      sections: [section("A", 1, 4), section("B", 5, 8), section("A", 9, 12)],
    };
    expect(formLabelSummary(track)).toEqual([
      { label: "A", ranges: "1–4, 9–12" },
      { label: "B", ranges: "5–8" },
    ]);
  });

  it("names marked sections in the legend", () => {
    expect(sectionBadgeText(section("B", 1, 2, "Chorus"))).toBe("Chorus (B)");
    expect(sectionBadgeText(section("B", 1, 2))).toBe("B");
  });

  it("covers a section with one band per rendered line", () => {
    const bars = indexMasterBars([
      { bars: [bar(0, 0, 0), bar(1, 100, 0)] },
      { bars: [bar(2, 0, 60, true), bar(3, 100, 60)] },
    ]).byIndex;
    const bands = buildFormBands([section("A", 1, 4), section("B", 4, 4)], bars);
    expect(bands).toEqual([
      { x: 0, y: 0, w: 200, h: 50, label: "A", firstOfSection: true },
      { x: 0, y: 60, w: 200, h: 50, label: "A", firstOfSection: false },
      // Starting on a bar that opens a line isn't a break.
      { x: 100, y: 60, w: 100, h: 50, label: "B", firstOfSection: true },
    ]);
  });

  it("skips bars that weren't rendered", () => {
    expect(buildFormBands([section("A", 1, 2)], new Map())).toEqual([]);
  });
});

describe("section navigation", () => {
  const span = (start: number, end: number): FormSection => ({ label: "A", bar_start: start, bar_end: end });
  const sections = [span(3, 4), span(7, 8)];

  it("finds the neighbours of the section holding the bar", () => {
    expect(sectionsAround(sections, 3)).toEqual({ current: 0, previous: null, next: 1 });
    expect(sectionsAround(sections, 8)).toEqual({ current: 1, previous: 0, next: null });
  });

  it("still steps out of a silent stretch", () => {
    expect(sectionsAround(sections, 1)).toEqual({ current: null, previous: null, next: 0 });
    expect(sectionsAround(sections, 5)).toEqual({ current: null, previous: 0, next: 1 });
    expect(sectionsAround(sections, 9)).toEqual({ current: null, previous: 1, next: null });
  });
});

describe("fingering", () => {
  const report = {
    tracks: [
      {
        name: "Gtr",
        measures: [
          {
            measure: 2,
            // String 1 fret 3 twice in the bar, with other fingers.
            assignments: [
              { onset: 0, string: 1, fret: 3, finger: 2, role: "single", position_shift: false },
              { onset: 1920, string: 1, fret: 3, finger: 4, role: "single", position_shift: true },
            ],
          },
        ],
      },
      { name: "Bass", measures: [] },
    ],
  };

  it("finds a note's finger by track, measure, onset, string and fret", () => {
    const lookup = buildFingeringLookup(report);
    expect(findAssignment(lookup, 0, 2, 0, 1, 3)?.finger).toBe(2);
    expect(findAssignment(lookup, 0, 2, 1920, 1, 3)?.finger).toBe(4);
    expect(findAssignment(lookup, 0, 2, 960, 1, 3)).toBeUndefined();
    expect(findAssignment(lookup, 0, 2, 0, 1, 4)).toBeUndefined();
    expect(findAssignment(lookup, 1, 2, 0, 1, 3)).toBeUndefined();
    expect(findAssignment(lookup, 0, 2, null, 1, 3)).toBeUndefined();
    expect(buildFingeringLookup(null).size).toBe(0);
  });

  it("fingers a beat at its written start, a grace beat not at all", () => {
    expect(beatOnset({ displayStart: 1440, graceType: 0 })).toBe(1440);
    expect(beatOnset({ displayStart: 1440, graceType: 1 })).toBeNull();
  });

  it("tells whether there's anything to show", () => {
    expect(hasFingering(report)).toBe(true);
    expect(hasFingering({ tracks: [{ name: "Bass", measures: [] }] })).toBe(false);
    expect(hasFingering(null)).toBe(false);
  });

  it("colors fingers, grey past the palette", () => {
    expect(fingerColor(1)).toBe("#3498db");
    expect(fingerColor(7)).toBe("#888");
  });
});

describe("fingering styles", () => {
  it("reads the saved style, defaulting to colored", () => {
    expect(parseFingeringStyle("beside")).toBe("beside");
    expect(parseFingeringStyle("colored")).toBe("colored");
    expect(parseFingeringStyle("disc")).toBe("colored");
    expect(parseFingeringStyle(null)).toBe("colored");
  });

  it("puts the badge left of the head, clear of it", () => {
    const head = { x: 100, y: 50, w: 9, h: 8 };
    const badge = besideBadge(head);
    expect(badge.cx + badge.radius).toBeLessThan(head.x);
    expect(badge.cy).toBeLessThan(head.y + head.h / 2);
    expect(badge.cy).toBeGreaterThan(head.y);
    expect(badge.fontSize).toBeGreaterThan(badge.radius);
  });

  it("sizes the badge from the head, within bounds", () => {
    expect(besideBadge({ x: 0, y: 0, w: 4, h: 2 }).radius).toBe(3.5);
    expect(besideBadge({ x: 0, y: 0, w: 30, h: 40 }).radius).toBe(7);
    expect(besideBadge({ x: 0, y: 0, w: 10, h: 10 }).radius).toBe(4.5);
  });

  it("parses hex colors", () => {
    expect(hexToRgb("#3498db")).toEqual([52, 152, 219]);
    expect(hexToRgb(" #E74C3C ")).toEqual([231, 76, 60]);
    expect(hexToRgb("blue")).toBeNull();
    expect(hexToRgb("#fff")).toBeNull();
  });
});

describe("finger colors", () => {
  it("reads four colors, else the defaults", () => {
    const own = ["#000000", "#111111", "#222222", "#ABCDEF"];
    expect(parseFingerColors(JSON.stringify(own))).toEqual(["#000000", "#111111", "#222222", "#abcdef"]);
    for (const broken of [null, "nope", "[]", '["red","#111111","#222222","#333333"]']) {
      expect(parseFingerColors(broken)).toEqual([...DEFAULT_FINGER_COLORS]);
    }
  });

  it("colors the fingers with the ones set", () => {
    setFingerColors(["#000000", "#111111", "#222222", "#333333"]);
    expect([fingerColor(1), fingerColor(4)]).toEqual(["#000000", "#333333"]);
    setFingerColors(DEFAULT_FINGER_COLORS);
    expect(fingerColor(1)).toBe("#3498db");
  });
});
