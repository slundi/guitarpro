import { describe, expect, it } from "vitest";

import { timeline, type Anchor, type PlayedBar, type Sync } from "./audioSync";
import { dragged, loudestBetween, markerNear, markers, peaksOf, removed, tapped } from "./tapEditor";

// Four bars of 2 s.
const bars = timeline(
  [0, 1, 2, 3].map((index): PlayedBar => ({
    start: index * 3840,
    end: (index + 1) * 3840,
    tempoChanges: [],
    masterBar: { index, timeSignatureNumerator: 4, timeSignatureDenominator: 4 },
  })),
);

const anchor = (bar: number, ms: number): Anchor => ({ bar, occurrence: 0, position: 0, ms });
const place = (bar: number) => ({ bar, occurrence: 0, position: 0 });
const sync = (anchors: Anchor[]): Sync => ({ anchors, tempoFactor: 1 });

describe("peaks", () => {
  it("keeps the loudest sample of each slice, over the channels", () => {
    const peaks = peaksOf([Float32Array.of(0.1, -0.5, 0, 0.25), Float32Array.of(0.2, 0, -0.75, 0)], 4, 2);
    expect([...peaks]).toEqual([0.5, 0.75]);
    expect(loudestBetween(peaks, 0, 500, 2)).toBe(0.5);
    expect(loudestBetween(peaks, -100, 5000, 2)).toBe(0.75);
    expect(peaksOf([], 4).length).toBe(0);
  });
});

describe("markers", () => {
  it("are one per played bar, the placed ones told apart", () => {
    const all = markers(sync([anchor(0, 1000), anchor(2, 7000)]), bars);
    expect(all.map((marker) => marker.ms)).toEqual([1000, 4000, 7000, 10000]);
    expect(all.map((marker) => marker.anchored)).toEqual([true, false, true, false]);
  });

  it("are found near a time, a placed one first", () => {
    const all = markers(sync([anchor(2, 2100)]), bars);
    expect(markerNear(all, 110, 50)).toBe(1);
    expect(markerNear(all, 1000, 50)).toBeNull();
    const close = [
      { bar: 0, occurrence: 0, ms: 100, anchored: false },
      { bar: 1, occurrence: 0, ms: 130, anchored: true },
    ];
    expect(markerNear(close, 112, 40)).toBe(1);
  });
});

describe("tapping", () => {
  it("places a bar and drops the later points it overtakes", () => {
    const before = [anchor(0, 1000), anchor(2, 5000), anchor(3, 9000)];
    expect(tapped(before, place(1), 5500.4, bars)).toEqual([anchor(0, 1000), anchor(1, 5500), anchor(3, 9000)]);
  });

  it("can't go back past an earlier point", () => {
    expect(tapped([anchor(0, 1000)], place(1), 900, bars)).toBeNull();
    expect(tapped([], { bar: 9, occurrence: 0, position: 0 }, 900, bars)).toBeNull();
  });
});

describe("dragging", () => {
  it("is stopped by the neighbours", () => {
    const before = [anchor(0, 1000), anchor(2, 5000)];
    expect(dragged(before, place(1), 100, bars)).toEqual([anchor(0, 1000), anchor(1, 1010), anchor(2, 5000)]);
    expect(dragged(before, place(1), 9000, bars)?.[1]).toEqual(anchor(1, 4990));
    expect(dragged([anchor(0, 0), anchor(2, 15)], place(1), 8, bars)).toBeNull();
  });

  it("drops an anchor the score no longer plays", () => {
    expect(dragged([anchor(7, 100)], place(0), 50, bars)).toEqual([anchor(0, 50)]);
  });

  it("is undone by removing the point", () => {
    expect(removed([anchor(0, 1000), anchor(1, 3000)], place(1))).toEqual([anchor(0, 1000)]);
  });
});
