import { describe, expect, it } from "vitest";
import {
  type MergePreview,
  type PreviewBar,
  type Take,
  defaultTake,
  initialPair,
  isClash,
  mergeSummary,
  nextTake,
  orderWithMerged,
  previewCell,
  requestTakes,
  sectionOf,
  takeLetters,
  takeOf,
  withTake,
} from "./merge";

const bar = (first: boolean, second: boolean, both_fit = true, out_of_range = 0): PreviewBar => ({
  first,
  second,
  both_fit,
  out_of_range,
});

/** Bars: 0 lead, 1 solo, 2 clash, 3 clash (no room for both), 4 empty,
 * 5 clash (2 notes out of range). */
function preview(): MergePreview {
  return {
    bars: [bar(true, false), bar(false, true), bar(true, true), bar(true, true, false), bar(false, false), bar(true, true, true, 2)],
    refret: false,
    voice_limit: 2,
    format: "gp5",
    lossy: false,
    name: "Lead + Solo",
  };
}

const none = new Map<number, Take>();

describe("takes", () => {
  it("defaults to the second track only where the first is silent", () => {
    expect(preview().bars.map(defaultTake)).toEqual(["first", "second", "first", "first", "first", "first"]);
    expect(preview().bars.map(isClash)).toEqual([false, false, true, true, false, true]);
    expect(takeOf(preview(), new Map([[2, "both"]]), 2)).toBe("both");
    expect(takeOf(preview(), none, 99)).toBe("first");
  });

  it("cycles first → second → both, skipping both where it doesn't fit", () => {
    const roomy = bar(true, true);
    expect(nextTake(roomy, "first")).toBe("second");
    expect(nextTake(roomy, "second")).toBe("both");
    expect(nextTake(roomy, "both")).toBe("first");
    expect(nextTake(bar(true, true, false), "second")).toBe("first");
  });

  it("sets a take on the clashes only, and forgets defaults", () => {
    const all = [0, 1, 2, 3, 4, 5];
    const both = withTake(preview(), none, all, "both");
    expect([...both.entries()]).toEqual([[2, "both"], [5, "both"]]);
    const second = withTake(preview(), both, all, "second");
    expect([...second.entries()].sort(([left], [right]) => left - right)).toEqual([[2, "second"], [3, "second"], [5, "second"]]);
    expect(withTake(preview(), second, all, "first").size).toBe(0);
  });

  it("sends only the bars that don't take their default", () => {
    const choices = new Map<number, Take>([[5, "both"], [2, "second"], [0, "first"], [42, "second"]]);
    expect(requestTakes(preview(), choices)).toEqual([
      { bar: 2, take: "second" },
      { bar: 5, take: "both" },
    ]);
  });

  it("names a clash's take", () => {
    expect((["first", "second", "both"] as const).map(takeLetters)).toEqual(["A", "B", "A+B"]);
  });
});

describe("sections", () => {
  it("takes the form analysis' section first", () => {
    expect(sectionOf(preview(), 3, [{ first: 2, last: 4 }], [])).toEqual({ first: 2, last: 4 });
  });

  it("else goes from marker to marker", () => {
    const markers = [null, "Intro", null, null, "Solo", null];
    expect(sectionOf(preview(), 3, [], markers)).toEqual({ first: 1, last: 3 });
    expect(sectionOf(preview(), 0, [], markers)).toEqual({ first: 0, last: 0 });
    expect(sectionOf(preview(), 5, [], markers)).toEqual({ first: 4, last: 5 });
  });

  it("else is the run of clashes around the bar", () => {
    expect(sectionOf(preview(), 2, [], [])).toEqual({ first: 2, last: 3 });
    expect(sectionOf(preview(), 5, [], [])).toEqual({ first: 5, last: 5 });
  });
});

describe("the preview row", () => {
  it("shows who plays, the take and notes out of range", () => {
    const choices = new Map<number, Take>([[5, "second"]]);
    expect(previewCell(preview(), choices, 0)).toEqual({ kind: "one", take: "first", outOfRange: false });
    expect(previewCell(preview(), choices, 4)).toEqual({ kind: "empty", take: "first", outOfRange: false });
    expect(previewCell(preview(), choices, 5)).toEqual({ kind: "clash", take: "second", outOfRange: true });
    expect(previewCell(preview(), none, 5).outOfRange).toBe(false);
  });

  it("sums the bars up", () => {
    const choices = new Map<number, Take>([[2, "both"], [5, "second"]]);
    expect(mergeSummary(preview(), choices)).toEqual({
      firstOnly: 1,
      secondOnly: 1,
      clashes: 3,
      clashFirst: 1,
      clashSecond: 1,
      clashBoth: 1,
      outOfRange: 2,
    });
  });
});

describe("after the merge", () => {
  it("shows the new track right after the first", () => {
    expect(orderWithMerged([2, 0, 1], 0, 3)).toEqual([2, 0, 3, 1]);
    expect(orderWithMerged([0, 1, 3], 1, 3)).toEqual([0, 1, 3]);
    expect(orderWithMerged([0, 1], 7, 2)).toEqual([0, 1, 2]);
  });

  it("offers the first two pitched tracks", () => {
    expect(initialPair([3, 0, 1, 2], new Set([3]))).toEqual({ first: 0, second: 1 });
    expect(initialPair([0, 1], new Set([1]))).toBeNull();
  });
});
