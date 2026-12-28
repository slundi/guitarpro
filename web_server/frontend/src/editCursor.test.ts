import { describe, expect, it } from "vitest";

import { type Place, type Row, type Sheet, fit, move, placeAt } from "./editCursor";

const SCORE: Row = { staff: 0, kind: "score", strings: 0 };
const TAB: Row = { staff: 0, kind: "tab", strings: 6 };

/** Bars by their beat count in voice 0; `notes`: lines by "bar.beat.kind". */
function sheet(beats: number[], rows: Row[] = [SCORE, TAB], notes: Record<string, number[]> = {}): Sheet {
  return {
    barCount: beats.length,
    rows,
    beatCount: (_staff, bar, voice) => (voice === 0 ? beats[bar] ?? 0 : 0),
    noteLines: (place) => notes[`${place.bar}.${place.beat}.${place.kind}`] ?? [],
  };
}

function at(bar: number, beat: number, kind: Place["kind"] = "tab", line = 3): Place {
  return { staff: 0, bar, voice: 0, beat, kind, line };
}

describe("left and right", () => {
  const track = sheet([2, 3]);

  it("goes beat by beat over the bar lines, keeping the line", () => {
    expect(move(track, at(0, 1), "right")).toEqual(at(1, 0));
    expect(move(track, at(1, 0), "left")).toEqual(at(0, 1));
  });

  it("stops at both ends of the score", () => {
    expect(move(track, at(0, 0), "left")).toEqual(at(0, 0));
    expect(move(track, at(1, 2), "right")).toEqual(at(1, 2));
  });

  it("falls back to the first voice where the other one is empty", () => {
    expect(move(track, { ...at(0, 0), voice: 1 }, "right").voice).toBe(0);
  });
});

describe("bar jumps", () => {
  const track = sheet([2, 3, 1]);

  it("goes to the start of the bar, then of the one before", () => {
    expect(move(track, at(1, 2), "barLeft")).toEqual(at(1, 0));
    expect(move(track, at(1, 0), "barLeft")).toEqual(at(0, 0));
    expect(move(track, at(0, 0), "barLeft")).toEqual(at(0, 0));
  });

  it("goes to the next bar, and stays in the last", () => {
    expect(move(track, at(0, 1), "barRight")).toEqual(at(1, 0));
    expect(move(track, at(2, 0), "barRight")).toEqual(at(2, 0));
  });
});

describe("up and down", () => {
  const track = sheet([1]);

  it("moves string by string on the tab", () => {
    expect(move(track, at(0, 0, "tab", 3), "up")).toEqual(at(0, 0, "tab", 4));
    expect(move(track, at(0, 0, "tab", 3), "down")).toEqual(at(0, 0, "tab", 2));
  });

  it("crosses from the top string to the staff's bottom line, and back", () => {
    const onStaff = move(track, at(0, 0, "tab", 6), "up");
    expect(onStaff).toEqual(at(0, 0, "score", 0));
    // A space under the staff, then the tab again.
    const under = move(track, onStaff, "down");
    expect(under).toEqual(at(0, 0, "score", -1));
    expect(move(track, under, "down")).toEqual(at(0, 0, "tab", 6));
  });

  it("reaches the notes past the staff's lines", () => {
    const low = sheet([1], [SCORE, TAB], { "0.0.score": [-7] });
    expect(move(low, at(0, 0, "score", -6), "down")).toEqual(at(0, 0, "score", -7));
    expect(move(low, at(0, 0, "score", -7), "down")).toEqual(at(0, 0, "tab", 6));
  });

  it("stops at the first and last rows", () => {
    expect(move(track, at(0, 0, "score", 9), "up")).toEqual(at(0, 0, "score", 9));
    expect(move(track, at(0, 0, "tab", 1), "down")).toEqual(at(0, 0, "tab", 1));
  });

  it("goes on to the next staff of the track", () => {
    const piano = sheet([1], [SCORE, { ...SCORE, staff: 1 }]);
    const next = move(piano, at(0, 0, "score", -1), "down");
    expect(next).toEqual({ ...at(0, 0, "score", 8), staff: 1 });
  });
});

describe("placing", () => {
  it("prefers the tab and the beat's first note", () => {
    const track = sheet([2], [SCORE, TAB], { "0.1.tab": [5, 4] });
    expect(placeAt(track, 0, 0, 0, 1)).toEqual(at(0, 1, "tab", 5));
    expect(placeAt(track, 0, 0, 0, 0)).toEqual(at(0, 0, "tab", 6));
    expect(placeAt(sheet([1], [SCORE]), 0, 0, 0, 0)).toEqual(at(0, 0, "score", 4));
  });

  it("brings a place back into a sheet that changed", () => {
    // The tab is hidden: the cursor goes to the staff.
    expect(fit(sheet([2], [SCORE]), at(0, 1))).toEqual(at(0, 1, "score", 4));
    expect(fit(sheet([2]), at(5, 7))).toEqual(at(0, 1));
    expect(fit(sheet([2], []), at(0, 0))).toBeNull();
  });
});
