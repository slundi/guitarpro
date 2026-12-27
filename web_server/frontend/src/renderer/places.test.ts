import { describe, expect, it } from "vitest";

import { type BarPlace, type NotePlace, type SystemPlace, around, findNote, tiledRows, xAtTick } from "./places";

const area = (x: number, y: number, w: number, h: number) => ({ x, y, w, h });

describe("xAtTick", () => {
  const bar: BarPlace = { index: 0, area: area(100, 0, 100, 50), columns: [[0, 110], [960, 130], [1920, 160]], notes: [] };

  it("is the column's, or between its neighbours'", () => {
    expect(xAtTick(bar, 960)).toBe(130);
    expect(xAtTick(bar, 480)).toBe(120);
    expect(xAtTick(bar, 1440)).toBe(145);
  });

  it("stays in the bar before the first onset and after the last", () => {
    expect(xAtTick({ ...bar, columns: [[960, 140]] }, 480)).toBe(120);
    expect(xAtTick({ ...bar, columns: [[0, 110]] }, -10)).toBe(110);
    expect(xAtTick(bar, 2880)).toBe(180);
    expect(xAtTick({ ...bar, columns: [] }, 0)).toBe(108);
  });
});

describe("tiledRows", () => {
  const system = (y: number, h: number): SystemPlace => ({ area: area(0, y, 10, h), staves: [], bars: [] });

  it("leaves no gap between systems", () => {
    expect(tiledRows([system(10, 40), system(70, 30)], 120)).toEqual([{ y: 0, h: 60 }, { y: 60, h: 60 }]);
    expect(tiledRows([], 100)).toEqual([]);
  });
});

describe("around", () => {
  it("covers every area", () => {
    expect(around([area(0, 5, 10, 10), area(5, 0, 10, 10)])).toEqual(area(0, 0, 15, 15));
    expect(around([])).toBeNull();
  });
});

describe("findNote", () => {
  const note = (tick: number, string: number | null, fret: number | null, midi: number): NotePlace =>
    ({ track: 0, tab: true, voice: 0, tick, string, fret, midi, area: area(tick, 0, 1, 1) });
  const notes = [note(0, 5, 3, 48), note(960, 5, 3, 48), note(1280, 1, 0, 64), note(1920, null, null, 60)];
  const wanted = { tick: 960, string: 5, fret: 3, midi: 48, grace: false, percussion: false };

  it("matches the string and fret at the tick, whatever the pitch", () => {
    expect(findNote(notes, { ...wanted, midi: 99 })).toBe(notes[1]);
    expect(findNote(notes, { ...wanted, fret: 4, midi: 49 })).toBeNull();
    expect(findNote(notes, { ...wanted, tick: 500 })).toBeNull();
  });

  it("finds the same pitch on another string", () => {
    expect(findNote(notes, { ...wanted, string: 4, fret: 8 })).toBe(notes[1]);
  });

  it("allows for tuplets rounded differently", () => {
    expect(findNote(notes, { tick: 1279, string: 1, fret: 0, midi: 64, grace: false, percussion: false })).toBe(notes[2]);
  });

  it("matches pitches off a fretted instrument, and the nearest for a grace note", () => {
    expect(findNote(notes, { tick: 1920, string: null, fret: null, midi: 60, grace: false, percussion: false })).toBe(notes[3]);
    expect(findNote(notes, { ...wanted, tick: 700, grace: true })).toBe(notes[1]);
  });

  it("takes any note of the beat for a drum", () => {
    const drum = { tick: 960, string: null, fret: null, midi: 38, grace: false, percussion: true };
    expect(findNote(notes, drum)).toBe(notes[1]);
    expect(findNote(notes, { ...drum, tick: 400 })).toBeNull();
    expect(findNote(notes, { ...drum, percussion: false })).toBeNull();
  });
});
