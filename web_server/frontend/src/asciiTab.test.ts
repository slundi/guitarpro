import { describe, expect, it } from "vitest";
import {
  type BarLike,
  type BeatLike,
  type NoteLike,
  type TabSign,
  DEFAULT_ASCII_TAB_WIDTH,
  asciiTab,
  barSigns,
  capoLine,
  clampAsciiTabWidth,
  lineNames,
  openingLine,
  tabBars,
  tabNote,
  tabTitle,
} from "./asciiTab";
import type { TimelineMasterBar } from "./timeline";

const STANDARD = [64, 59, 55, 50, 45, 40]; // e B G D A E, top first

function note(string: number, fret: number, extra: Partial<NoteLike> = {}): NoteLike {
  return {
    string,
    fret,
    isDead: false,
    isGhost: false,
    isTieDestination: false,
    harmonicType: 0,
    vibrato: 0,
    isHammerPullOrigin: false,
    hammerPullDestination: null,
    slideInType: 0,
    slideOutType: 0,
    slideTarget: null,
    bendPoints: null,
    ...extra,
  };
}

function beat(displayStart: number, notes: NoteLike[], graceType = 0): BeatLike {
  return { displayStart, graceType, notes };
}

function bar(index: number, voices: BeatLike[][], duration = 3840): BarLike {
  return { voices: voices.map((beats) => ({ beats })), masterBar: { index, calculateDuration: () => duration } };
}

const LEGEND: Record<TabSign, string> = {
  h: "h hammer-on",
  p: "p pull-off",
  slideUp: "/ slide up",
  slideDown: "\\ slide down",
  b: "b bend",
  r: "r release",
  "~": "~ vibrato",
  x: "x dead note",
  ghost: "(n) ghost note",
  harmonic: "<n> harmonic",
};

describe("the width setting", () => {
  it("keeps a whole width within bounds", () => {
    expect(clampAsciiTabWidth("100")).toBe(100);
    expect(clampAsciiTabWidth(10)).toBe(40);
    expect(clampAsciiTabWidth(999)).toBe(200);
    expect(clampAsciiTabWidth("72.6")).toBe(73);
  });

  it("defaults for anything unreadable", () => {
    expect(clampAsciiTabWidth(null)).toBe(DEFAULT_ASCII_TAB_WIDTH);
    expect(clampAsciiTabWidth("")).toBe(DEFAULT_ASCII_TAB_WIDTH);
    expect(clampAsciiTabWidth("wide")).toBe(DEFAULT_ASCII_TAB_WIDTH);
  });
});

describe("a note's text", () => {
  it("puts the fret on its line, the lowest string at the bottom", () => {
    expect(tabNote(note(1, 3), 6)).toEqual({ line: 5, text: "3", signs: [] });
    expect(tabNote(note(6, 12), 6)).toEqual({ line: 0, text: "12", signs: [] });
  });

  it("skips tied notes and strings off the staff", () => {
    expect(tabNote(note(2, 5, { isTieDestination: true }), 6)).toBeNull();
    expect(tabNote(note(7, 5), 6)).toBeNull();
  });

  it("writes dead, ghost and harmonic notes", () => {
    expect(tabNote(note(1, 5, { isDead: true }), 6)?.text).toBe("x");
    expect(tabNote(note(1, 5, { isGhost: true }), 6)?.text).toBe("(5)");
    expect(tabNote(note(1, 12, { harmonicType: 1 }), 6)?.text).toBe("<12>");
  });

  it("writes hammer-ons and pull-offs by where they go", () => {
    expect(tabNote(note(3, 7, { isHammerPullOrigin: true, hammerPullDestination: { fret: 9 } }), 6)?.text).toBe("7h");
    expect(tabNote(note(3, 9, { isHammerPullOrigin: true, hammerPullDestination: { fret: 7 } }), 6)?.text).toBe("9p");
    expect(tabNote(note(3, 9, { isHammerPullOrigin: true }), 6)?.text).toBe("9h");
  });

  it("writes slides in and out", () => {
    expect(tabNote(note(3, 5, { slideOutType: 1, slideTarget: { fret: 7 } }), 6)?.text).toBe("5/");
    expect(tabNote(note(3, 7, { slideOutType: 2, slideTarget: { fret: 5 } }), 6)?.text).toBe("7\\");
    expect(tabNote(note(3, 7, { slideOutType: 4 }), 6)?.text).toBe("7\\");
    expect(tabNote(note(3, 7, { slideInType: 1 }), 6)?.text).toBe("/7");
    expect(tabNote(note(3, 7, { slideInType: 2 }), 6)?.signs).toEqual(["slideDown"]);
  });

  it("writes bends with their height and release", () => {
    expect(tabNote(note(3, 7, { bendPoints: [{ value: 0 }, { value: 4 }] }), 6)?.text).toBe("7b9");
    expect(tabNote(note(3, 7, { bendPoints: [{ value: 0 }, { value: 4 }, { value: 0 }] }), 6)?.text).toBe("7b9r7");
    expect(tabNote(note(3, 7, { bendPoints: [{ value: 0 }, { value: 2 }] }), 6)?.text).toBe("7b8");
  });

  it("writes vibrato last", () => {
    expect(tabNote(note(3, 7, { vibrato: 1, bendPoints: [{ value: 0 }, { value: 4 }] }), 6)).toEqual({
      line: 3,
      text: "7b9~",
      signs: ["b", "~"],
    });
  });
});

describe("the bars' columns", () => {
  it("merges voices by onset and keeps one note a line", () => {
    const [built] = tabBars([bar(1, [[beat(0, [note(6, 3)]), beat(1920, [note(5, 5)])], [beat(0, [note(1, 3), note(6, 8)])]])], 6);
    expect(built.number).toBe(2);
    expect(built.columns.map((column) => column.start)).toEqual([0, 1920]);
    expect(built.columns[0].notes.map((written) => written.text)).toEqual(["3", "3"]);
  });

  it("tells silent bars from bars where a note is held", () => {
    const held = note(1, 3, { isTieDestination: true });
    const built = tabBars([bar(0, [[beat(0, [])], []]), bar(1, [[beat(0, [held])]])], 6);
    expect(built.map((each) => each.silent)).toEqual([true, false]);
  });

  it("writes the bar a repeat-bar sign stands for, under its own number", () => {
    const first = bar(0, [[beat(0, [note(1, 3)])]]);
    const second: BarLike = { ...bar(1, [[beat(0, [note(1, 5)])]]), previousBar: first };
    const simple: BarLike = { ...bar(2, [[]]), simileMark: 1, previousBar: second };
    const again: BarLike = { ...bar(3, [[]]), simileMark: 1, previousBar: simple };
    const double: BarLike = { ...bar(3, [[]]), simileMark: 3, previousBar: { ...bar(2, [[]]), simileMark: 2, previousBar: second } };
    const written = (each: BarLike) => {
      const [built] = tabBars([each], 6);
      return [built.number, built.silent, built.columns[0]?.notes[0]?.text];
    };
    expect(written(simple)).toEqual([3, false, "5"]);
    expect(written(again)).toEqual([4, false, "5"]);
    expect(written(double)).toEqual([4, false, "5"]);
    // The first bar of the file has nothing to repeat.
    expect(written({ ...bar(0, [[]]), simileMark: 1, previousBar: null })).toEqual([1, true, undefined]);
  });

  it("puts grace notes just before their beat", () => {
    const [built] = tabBars([bar(0, [[beat(0, [note(3, 5)], 2), beat(0, [note(3, 7)])]])], 6);
    expect(built.columns.map((column) => column.grace)).toEqual([true, false]);
  });
});

describe("names and header lines", () => {
  it("names the lines, the top e in small letters", () => {
    expect(lineNames(STANDARD)).toEqual(["e", "B", "G", "D", "A", "E"]);
  });

  it("pads sharps to one width", () => {
    expect(lineNames([63, 58, 54, 49, 44, 39])).toEqual(["d#", "A#", "F#", "C#", "G#", "D#"]);
    expect(lineNames([43, 38, 33, 28])).toEqual(["G", "D", "A", "E"]);
    expect(lineNames([62, 59, 55, 50, 45, 38])).toEqual(["d", "B", "G", "D", "A", "D"]);
  });

  it("has a line for the capo only when there's one", () => {
    expect(capoLine(0, "Capo")).toBeNull();
    expect(capoLine(2, "Capo")).toBe("Capo 2");
  });

  it("titles the song, the track and the bars", () => {
    expect(tabTitle("Song", "Artist", "Lead", { firstBar: 4, lastBar: 7 })).toBe("Song — Artist · Lead · bars 5–8");
    expect(tabTitle("", "", "", { firstBar: 0, lastBar: 0 })).toBe("bar 1");
    expect(tabTitle("Song", "Artist", "Lead", null)).toBe("Song — Artist · Lead");
  });
});

describe("the tab text", () => {
  const names = lineNames(STANDARD);
  const plain = (bars: ReturnType<typeof tabBars>, width = 80) =>
    asciiTab({ header: [], names, bars, width, legend: null });

  it("spaces notes by their durations, a 16th a column", () => {
    // A quarter, two eighths, an eighth rest.
    const bars = tabBars([bar(0, [[beat(0, [note(1, 3)]), beat(960, [note(2, 2)]), beat(1440, [note(3, 0)]), beat(1920, [])]], 2400)], 6);
    expect(plain(bars)).toBe(
      [
        "  1",
        "e|-----------|",
        "B|-----------|",
        "G|-----------|",
        "D|-------0---|",
        "A|-----2-----|",
        "E|-3---------|",
        "",
      ].join("\n"),
    );
  });

  it("gives long texts room", () => {
    const bend = { bendPoints: [{ value: 0 }, { value: 4 }, { value: 0 }] };
    const bars = tabBars([bar(0, [[beat(0, [note(3, 12, bend)]), beat(240, [note(3, 12)])]], 480)], 6);
    expect(plain(bars)).toContain("D|-12b14r12-12-|");
  });

  it("writes the header, numbers and the signs used, without the tuning", () => {
    const hammer = { isHammerPullOrigin: true, hammerPullDestination: { fret: 7 } };
    const bars = tabBars([bar(4, [[beat(0, [note(2, 5, hammer)]), beat(480, [note(2, 7, { vibrato: 1 })])]], 960)], 6);
    const text = asciiTab({ header: ["Song · bar 5", null, "Capo 2"], names, bars, width: 80, legend: LEGEND });
    expect(text).toBe(
      [
        "Song · bar 5",
        "Capo 2",
        "",
        "  5",
        "e|-------|",
        "B|-------|",
        "G|-------|",
        "D|-------|",
        "A|-5h-7~-|",
        "E|-------|",
        "",
        "h hammer-on · ~ vibrato",
        "",
      ].join("\n"),
    );
  });

  it("wraps between bars at the width", () => {
    // Whole notes: 16 columns + the leading dash + the bar line = 18 each.
    const bars = tabBars([0, 1, 2].map((index) => bar(index, [[beat(0, [note(1, index)])]], 3840)), 6);
    const systems = plain(bars, 40).trimEnd().split("\n\n");
    expect(systems).toHaveLength(2);
    expect(systems[0].split("\n")[0]).toBe(`  1${" ".repeat(17)}2`);
    expect(systems[1].split("\n")[0]).toBe("  3");
    for (const system of systems) for (const row of system.split("\n").slice(1)) expect(row.length).toBeLessThanOrEqual(40);
  });

  it("puts a bar wider than the width alone", () => {
    const bars = tabBars([0, 1].map((index) => bar(index, [[beat(0, [note(1, 0)])]], 3840)), 6);
    expect(plain(bars, 10).trimEnd().split("\n\n")).toHaveLength(2);
  });

  it("draws an empty bar by its length", () => {
    expect(plain(tabBars([bar(0, [[]], 1920)], 6))).toContain("e|---------|");
  });

  it("leaves the legend out when no sign is used", () => {
    const bars = tabBars([bar(0, [[beat(0, [note(1, 0)])]], 960)], 6);
    expect(asciiTab({ header: [], names, bars, width: 80, legend: LEGEND })).not.toContain("hammer");
  });
});

function masterBar(extra: Partial<TimelineMasterBar> = {}): TimelineMasterBar {
  return {
    timeSignatureNumerator: 4,
    timeSignatureDenominator: 4,
    isRepeatStart: false,
    repeatCount: 0,
    alternateEndings: 0,
    section: null,
    tempoAutomations: [],
    calculateDuration: () => 3840,
    ...extra,
  };
}

const score = (...masterBars: TimelineMasterBar[]) => ({ tempo: 120, masterBars });

describe("a whole track's signs", () => {
  it("opens with the tempo and time signature", () => {
    expect(openingLine(score(masterBar()))).toBe("♩=120 · 4/4");
    expect(openingLine(score(masterBar({ timeSignatureNumerator: 3, tempoAutomations: [{ value: 95.6 }] })))).toBe("♩=96 · 3/4");
    expect(openingLine(score())).toBeNull();
  });

  it("marks changes only, the opening ones left to the header", () => {
    const signs = barSigns(score(
      masterBar({ tempoAutomations: [{ value: 120 }] }),
      masterBar({ tempoAutomations: [{ value: 120 }] }),
      masterBar({ timeSignatureNumerator: 3, tempoAutomations: [{ value: 96 }] }),
      masterBar({ timeSignatureNumerator: 3, tempoAutomations: [{ value: 96 }, { value: 80 }] }),
      masterBar({ timeSignatureNumerator: 3, tempoAutomations: [{ value: 80 }] }),
    ));
    expect(signs.map((sign) => sign.above)).toEqual(["", "", "3/4 ♩=96", "♩=96→80", ""]);
  });

  it("marks an ending where it starts", () => {
    const signs = barSigns(score(
      masterBar({ isRepeatStart: true }),
      masterBar({ alternateEndings: 0b011 }),
      masterBar({ alternateEndings: 0b011, repeatCount: 3 }),
      masterBar({ alternateEndings: 0b100 }),
    ));
    expect(signs.map((sign) => sign.above)).toEqual(["", "1.2.", "", "3."]);
    expect(signs.map((sign) => sign.repeatStart)).toEqual([true, false, false, false]);
    expect(signs.map((sign) => sign.repeatEnd)).toEqual([null, null, 3, null]);
  });
});

describe("a whole track's text", () => {
  const names = lineNames([43, 38, 33, 28]);
  const whole = (signs: ReturnType<typeof barSigns>, contents: BeatLike[][], width = 80) =>
    asciiTab({
      header: [],
      names,
      bars: tabBars(contents.map((beats, index) => bar(index, [beats], 960)), 4),
      width,
      legend: null,
      track: { signs, rest: "rest" },
    });
  const played = [beat(0, [note(1, 3)])];
  const silent = [beat(0, [])];

  it("draws repeats, their count, endings and changes over the bars", () => {
    const signs = barSigns(score(
      masterBar({ isRepeatStart: true }),
      masterBar({ alternateEndings: 0b01, repeatCount: 3 }),
      masterBar({ alternateEndings: 0b10, tempoAutomations: [{ value: 90 }] }),
    ));
    expect(whole(signs, [played, played, played])).toBe(
      [
        "         1.  x3 2. ♩=90",
        "  1      2      3",
        "G|:-----|-----:|-------|",
        "D|:-----|-----:|-------|",
        "A|:-----|-----:|-------|",
        "E|:-3---|-3---:|-3-----|",
        "",
      ].join("\n"),
    );
  });

  it("starts a system at each section, under its name", () => {
    const signs = barSigns(score(
      masterBar({ section: { marker: "A", text: "Intro" } }),
      masterBar(),
      masterBar({ section: { marker: "", text: "Verse\n1" } }),
    ));
    const systems = whole(signs, [played, played, played]).trimEnd().split("\n\n");
    expect(systems.map((system) => system.split("\n").slice(0, 2))).toEqual([
      ["[Intro]", "  1     2"],
      ["[Verse 1]", "  3"],
    ]);
  });

  it("shortens silent stretches, not one silent bar", () => {
    const signs = barSigns(score(...Array.from({ length: 6 }, () => masterBar())));
    expect(whole(signs, [silent, played, silent, silent, silent, played])).toBe(
      [
        "  1     2     3–5: rest  6",
        "G|-----|-----|----------|-----|",
        "D|-----|-----|----------|-----|",
        "A|-----|-----|----------|-----|",
        "E|-----|-3---|----------|-3---|",
        "",
      ].join("\n"),
    );
  });

  it("cuts a silent stretch where something is shown", () => {
    const signs = barSigns(score(
      masterBar(),
      masterBar({ repeatCount: 2 }),
      masterBar(),
      masterBar({ section: { marker: "", text: "Solo" } }),
      masterBar(),
      masterBar({ tempoAutomations: [{ value: 90 }] }),
      masterBar({ isRepeatStart: true }),
    ));
    const text = whole(signs, Array.from({ length: 7 }, () => silent));
    expect(text).toContain("1–2: rest  3\n");
    expect(text).toContain("4–5: rest  6     7\n");
    expect(text).toContain("G|---------:|-----|\n");
  });

  it("keeps every row of a system the same width, within the limit", () => {
    const signs = barSigns(score(
      ...Array.from({ length: 12 }, (_, index) =>
        masterBar({ isRepeatStart: index % 3 === 0, repeatCount: index % 3 === 2 ? 4 : 0, tempoAutomations: [{ value: 100 + index }] })),
    ));
    const systems = whole(signs, Array.from({ length: 12 }, () => played), 40).trimEnd().split("\n\n");
    expect(systems.length).toBeGreaterThan(1);
    for (const system of systems) {
      const rows = system.split("\n").slice(-4);
      expect(new Set(rows.map((row) => row.length)).size).toBe(1);
      expect(rows[0].length).toBeLessThanOrEqual(40);
    }
  });
});
