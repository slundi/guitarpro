import { describe, expect, it } from "vitest";

import { type PendingSign, barFill, isSignKey, signDigit, typeDigit, typeSign } from "./editEntry";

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

it("reads the repeat signs as sequences, at one place", () => {
  const type = (keys: string, at = "a") =>
    [...keys].reduce<{ sign: string | null; pending: PendingSign | null }>(
      (typed, key) => (isSignKey(key) ? typeSign(typed.pending, at, key) : typed),
      { sign: null, pending: null },
    );
  expect(type("|:")).toEqual({ sign: "repeatStart", pending: null });
  expect(type(":|")).toEqual({ sign: "repeatEnd", pending: { at: "a", keys: ":|" } });
  expect(type("|").sign).toBeNull();
  expect(type("%").sign).toBe("barRepeat");
  expect(typeSign({ at: "a", keys: "|" }, "b", ":").sign).toBeNull();
});

it("takes the digits that go with a sign", () => {
  const closed: PendingSign = { at: "a", keys: ":|" };
  const bar: PendingSign = { at: "a", keys: "%" };
  expect(signDigit(closed, "a", 3)).toEqual({ sign: "passes", count: 3 });
  expect(signDigit(closed, "a", 1)).toBeNull();
  expect(signDigit(closed, "b", 3)).toBeNull();
  expect(signDigit(bar, "a", 2)).toEqual({ sign: "doubleBar" });
  expect(signDigit(bar, "a", 4)).toEqual({ sign: "fourBars" });
  expect(signDigit(bar, "a", 3)).toBeNull();
  expect(signDigit({ at: "a", keys: "|" }, "a", 2)).toBeNull();
  expect(signDigit(null, "a", 2)).toBeNull();
});
