import { describe, expect, it } from "vitest";

import { audioAt, clicks, countIn, dueClicks, nudged, passesOf, scoreAt, scoreLength, scoreTimeOf, syncMap, syncPoints, timeline, withAnchor, type Anchor, type PlayedBar, type Sync } from "./audioSync";

const bar = (index: number, start: number, tempoChanges: PlayedBar["tempoChanges"] = []): PlayedBar => ({
  start,
  end: start + 3840,
  tempoChanges,
  masterBar: { index, timeSignatureNumerator: 4, timeSignatureDenominator: 4 },
});

const anchor = (index: number, ms: number, occurrence = 0, position = 0): Anchor => ({ bar: index, occurrence, position, ms });

const sync = (anchors: Anchor[] = [], tempoFactor = 1): Sync => ({ anchors, tempoFactor });

// Two bars at 120 (2 s each), played twice.
const repeated = timeline([bar(0, 0, [{ tick: 0, tempo: 120 }]), bar(1, 3840), bar(0, 7680), bar(1, 11520)]);
// A bar at 120, then half a bar at 120 and half at 60.
const slowing = timeline([bar(0, 0, [{ tick: 0, tempo: 120 }]), bar(1, 3840, [{ tick: 5760, tempo: 60 }])]);

describe("timeline", () => {
  it("follows the tempo changes, within a bar too", () => {
    expect(scoreLength(slowing)).toBe(5000);
    expect(scoreTimeOf(slowing, { bar: 1, occurrence: 0, position: 0.75 })).toBe(4000);
  });

  it("is 120 bpm without a tempo", () => {
    expect(scoreLength(timeline([bar(0, 0)]))).toBe(2000);
  });

  it("counts the passes of a bar", () => {
    expect(passesOf(repeated, 1)).toBe(2);
    expect(scoreTimeOf(repeated, { bar: 1, occurrence: 1, position: 0 })).toBe(6000);
    expect(scoreTimeOf(repeated, { bar: 1, occurrence: 2, position: 0 })).toBeNull();
  });
});

describe("syncMap", () => {
  it("is the file's start and the written tempo without anchors", () => {
    expect(syncPoints(syncMap(sync(), repeated), repeated)).toEqual([
      { barIndex: 0, barOccurence: 0, barPosition: 0, millisecondOffset: 0 },
      { barIndex: 1, barOccurence: 1, barPosition: 1, millisecondOffset: 8000 },
    ]);
  });

  it("moves and stretches from one anchor", () => {
    const map = syncMap(sync([anchor(1, 5000)], 2), repeated);
    expect(audioAt(map, 2000)).toBe(5000);
    expect(audioAt(map, 0)).toBe(4000);
    expect(audioAt(map, 8000)).toBe(8000);
    expect(scoreAt(map, 6000)).toBe(4000);
  });

  it("fits between anchors and goes on as the nearest segment", () => {
    // Bar 2 of the first pass to the second pass of bar 1 lasts twice as long.
    const map = syncMap(sync([anchor(0, 9000, 1), anchor(1, 5000)], 1), repeated);
    expect(audioAt(map, 2000)).toBe(5000);
    expect(audioAt(map, 3000)).toBe(7000);
    expect(audioAt(map, 0)).toBe(1000);
    expect(audioAt(map, 8000)).toBe(17000);
    expect(map).toHaveLength(4);
  });

  it("leaves out an anchor the score doesn't play", () => {
    expect(audioAt(syncMap(sync([anchor(7, 100), anchor(0, 300)]), repeated), 0)).toBe(300);
  });

  it("places a point after a tempo change", () => {
    const map = syncMap(sync([anchor(0, 0), anchor(1, 6000, 0, 0.75)]), slowing);
    expect(syncPoints(map, slowing)[1]).toEqual({ barIndex: 1, barOccurence: 0, barPosition: 0.75, millisecondOffset: 6000 });
  });
});

describe("anchors", () => {
  it("are kept in the score's order, one per place", () => {
    const first = withAnchor([anchor(1, 5000)], anchor(0, 3000), repeated);
    expect(first).toEqual([anchor(0, 3000), anchor(1, 5000)]);
    expect(withAnchor(first!, anchor(1, 5500), repeated)).toEqual([anchor(0, 3000), anchor(1, 5500)]);
  });

  it("can't make the recording go back", () => {
    expect(withAnchor([anchor(1, 5000)], anchor(0, 5000), repeated)).toBeNull();
  });

  it("are nudged together, from bar 1 when there is none", () => {
    expect(nudged([], -10)).toEqual([anchor(0, -10)]);
    expect(nudged([anchor(0, 100), anchor(1, 2100)], 100).map((each) => each.ms)).toEqual([200, 2200]);
  });
});

describe("clicks", () => {
  it("are on every beat, the first accented", () => {
    const found = clicks(slowing);
    expect(found.map((click) => click.ms)).toEqual([0, 500, 1000, 1500, 2000, 2500, 3000, 4000]);
    expect(found.filter((click) => click.accent)).toHaveLength(2);
  });

  it("are found in a stretch of the recording", () => {
    const map = syncMap(sync([anchor(0, 1000)], 2), slowing);
    expect(dueClicks(clicks(slowing), map, 1000, 1500)).toEqual([
      { ms: 1000, accent: true },
      { ms: 1250, accent: false },
    ]);
    expect(dueClicks(clicks(slowing), map, 9000, 9500)).toEqual([]);
  });

  it("count in a bar at the recording's tempo there", () => {
    const map = syncMap(sync([anchor(0, 1000)], 2), slowing);
    expect(countIn(map, slowing, 0)).toEqual({ beats: 4, interval: 250 });
    // In the slow half of bar 2.
    expect(countIn(map, slowing, audioAt(map, 3500))).toEqual({ beats: 4, interval: 500 });
    expect(countIn(map, [], 0)).toBeNull();
  });
});
