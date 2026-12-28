import { describe, expect, it } from "vitest";

import { barFill, typeDigit } from "./editEntry";

describe("typing a fret", () => {
  it("waits for a second digit only while one fits the neck", () => {
    expect(typeDigit(null, "a", 1)).toEqual({ fret: 1, second: false, pending: { at: "a", fret: 1 } });
    expect(typeDigit(null, "a", 3).pending).toBeNull();
    expect(typeDigit(null, "a", 0).pending).toBeNull();
  });

  it("adds the second digit up to the last fret", () => {
    expect(typeDigit({ at: "a", fret: 1 }, "a", 2)).toEqual({ fret: 12, second: true, pending: null });
    expect(typeDigit({ at: "a", fret: 2 }, "a", 4).fret).toBe(24);
    expect(typeDigit({ at: "a", fret: 2 }, "a", 5)).toEqual({ fret: 5, second: false, pending: null });
  });

  it("starts over somewhere else", () => {
    expect(typeDigit({ at: "a", fret: 1 }, "b", 2).second).toBe(false);
  });
});

it("tells an incomplete or overfull bar, forgiving tuplet rounding", () => {
  expect(barFill([960, 960, 960, 960], 3840)).toBe("full");
  expect(barFill([960, 960], 3840)).toBe("incomplete");
  expect(barFill([3840, 480], 3840)).toBe("overfull");
  expect(barFill([1279, 1279, 1279], 3840)).toBe("full");
});
