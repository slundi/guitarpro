import { describe, expect, it } from "vitest";

import {
  type PassageOption,
  groupPassage,
  miniTab,
  noteRefs,
  optionMeta,
  optionName,
  optionRewrites,
  passageRequest,
  positionName,
  romanNumeral,
} from "./passagePositions";

const STAFF_TUNING = [64, 59, 55, 50, 45, 40]; // alphaTab's order: highest first
const NAMES = ["e", "B", "G", "D", "A", "E"];

function option(events: PassageOption["events"], extra: Partial<PassageOption> = {}): PassageOption {
  return {
    kind: "position",
    position: 5,
    events,
    total: 3,
    effort: 1,
    shifts: 0,
    impossible: false,
    written: false,
    cheapest: false,
    ...extra,
  };
}

describe("grouping the beats", () => {
  it("puts beats struck together in one event, in time order", () => {
    const groups = groupPassage([
      { beat: "b", tick: 960, notes: [{ string: 2, fret: 3 }] },
      { beat: "a", tick: 0, notes: [{ string: 1, fret: 0 }] },
      { beat: "c", tick: 960, notes: [{ string: 5, fret: 1 }, { string: 6, fret: 0 }] },
    ]);
    expect(groups.map((group) => group.tick)).toEqual([0, 960]);
    expect(groups[1].beats).toEqual(["b", "c"]);
    expect(groups[1].counts).toEqual([1, 2]);
    expect(groups[1].notes).toEqual([{ string: 2, fret: 3 }, { string: 5, fret: 1 }, { string: 6, fret: 0 }]);
  });

  it("leaves out beats with no struck note", () => {
    const groups = groupPassage([
      { beat: "held", tick: 0, notes: [] },
      { beat: "struck", tick: 480, notes: [{ string: 1, fret: 2 }] },
    ]);
    expect(groups).toHaveLength(1);
    expect(groups[0].beats).toEqual(["struck"]);
  });
});

describe("referring to a note", () => {
  const groups = groupPassage([
    { beat: "a", tick: 0, notes: [{ string: 1, fret: 5 }] },
    { beat: "b", tick: 480, notes: [{ string: 1, fret: 7 }] },
    { beat: "c", tick: 480, notes: [{ string: 3, fret: 2 }, { string: 4, fret: 2 }] },
  ]);
  const refOf = noteRefs(groups);

  it("counts the notes of the beats before it on the onset", () => {
    expect(refOf("a", 0)).toEqual({ event: 0, note: 0 });
    expect(refOf("c", 1)).toEqual({ event: 1, note: 2 });
  });

  it("knows nothing outside the passage", () => {
    expect(refOf("z", 0)).toBeNull();
    expect(refOf("b", 1)).toBeNull();
    expect(refOf("b", -1)).toBeNull();
  });
});

describe("the request", () => {
  it("lists the tuning from the lowest string and times from the first event", () => {
    const groups = groupPassage([
      { beat: "a", tick: 1920, notes: [{ string: 1, fret: 3 }] },
      { beat: "b", tick: 2400, notes: [{ string: 2, fret: 5 }] },
    ]);
    const link = { from: { event: 0, note: 0 }, to: { event: 1, note: 0 } };
    const request = passageRequest(STAFF_TUNING, 2, groups, (tick) => tick / 960 / 2, [link], null, { notes: [], seconds: 1 });
    expect(request.tuning).toEqual([40, 45, 50, 55, 59, 64]);
    expect(request.capo).toBe(2);
    expect(request.events.map((event) => event.seconds)).toEqual([0, 0.25]);
    expect(request.events[1].notes).toEqual([{ string: 2, fret: 5 }]);
    expect(request.links).toEqual([link]);
    expect(request.after).toEqual({ notes: [], seconds: 1 });
  });
});

describe("an option back on the beats", () => {
  it("splits each event's notes between its beats", () => {
    const groups = groupPassage([
      { beat: "a", tick: 0, notes: [{ string: 4, fret: 7 }] },
      { beat: "b", tick: 0, notes: [{ string: 1, fret: 0 }] },
      { beat: "c", tick: 480, notes: [{ string: 3, fret: 9 }] },
    ]);
    const picked = option([
      [{ string: 5, fret: 2, finger: 2 }, { string: 1, fret: 0, finger: 0 }],
      [{ string: 4, fret: 4, finger: 4 }],
    ]);
    expect(optionRewrites(groups, picked)).toEqual([
      { beat: "a", notes: [{ string: 5, fret: 2, finger: 2 }] },
      { beat: "b", notes: [{ string: 1, fret: 0, finger: 0 }] },
      { beat: "c", notes: [{ string: 4, fret: 4, finger: 4 }] },
    ]);
  });
});

describe("names", () => {
  it("writes positions in roman numerals", () => {
    expect(romanNumeral(1)).toBe("I");
    expect(romanNumeral(4)).toBe("IV");
    expect(romanNumeral(7)).toBe("VII");
    expect(romanNumeral(9)).toBe("IX");
    expect(romanNumeral(12)).toBe("XII");
    expect(romanNumeral(19)).toBe("XIX");
  });

  it("calls the first frets the open position", () => {
    expect(positionName(0)).toBe("Open position");
    expect(positionName(null)).toBe("Open position");
    expect(positionName(5)).toBe("Position V");
  });

  it("names each kind of row", () => {
    expect(optionName(option([], { kind: "best", position: 7 }))).toBe("Best path · Position VII");
    expect(optionName(option([], { kind: "written", position: 0 }))).toBe("As written · Open position");
    expect(optionName(option([], { kind: "open", position: 1 }))).toBe("Open position");
    expect(optionName(option([], { kind: "position", position: 12 }))).toBe("Position XII");
  });

  it("gives the effort with one decimal and the shifts", () => {
    expect(optionMeta(option([], { effort: 1.234, shifts: 1 }))).toBe("effort 1.2 · 1 shift");
    expect(optionMeta(option([], { effort: 2, shifts: 3, impossible: true }))).toBe("effort 2.0 · 3 shifts · out of reach somewhere");
  });
});

describe("the small tab", () => {
  it("puts each event in a column, fingers in small figures", () => {
    const lines = miniTab(
      [
        [{ string: 4, fret: 7, finger: 1 }],
        [{ string: 4, fret: 10, finger: 4 }],
        [{ string: 1, fret: 0, finger: 0 }, { string: 3, fret: 9, finger: 3 }],
      ],
      NAMES,
    );
    expect(lines).toEqual([
      "e|-----------|",
      "B|-----------|",
      "G|-7₁-10₄----|",
      "D|--------9₃-|",
      "A|-----------|",
      "E|--------0--|",
    ]);
  });

  it("draws an empty passage as bare lines", () => {
    expect(miniTab([], ["e", "B"])).toEqual(["e|-|", "B|-|"]);
  });
});
