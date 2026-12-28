import { describe, expect, it } from "vitest";
import { moodColor, moodGradient, moodSlices, sliceAt, stepOfSlice } from "./mood";

describe("moodbar", () => {
  it("colours by register and energy, as the library does", () => {
    expect(moodColor({ energy: 255, register: 1 })).toBe("rgb(110, 70, 190)");
    expect(moodColor({ energy: 255, register: 255 })).toBe("rgb(255, 145, 40)");
    expect(moodColor({ energy: 0, register: 0 })).toBe("rgb(45, 45, 45)");
  });

  it("reads a hit's byte pairs", () => {
    expect(moodSlices([10, 20, 0, 0])).toEqual([
      { energy: 10, register: 20 },
      { energy: 0, register: 0 },
    ]);
    expect(moodSlices([])).toEqual([]);
  });

  it("draws hard-edged stops, silence clear", () => {
    expect(moodGradient([{ energy: 255, register: 1 }, { energy: 0, register: 0 }])).toBe(
      "linear-gradient(to right, rgb(110, 70, 190) 0% 50%, transparent 50% 100%)",
    );
    expect(moodGradient([])).toBe("none");
  });

  it("finds the slice under the pointer", () => {
    expect(sliceAt([1, 2, 3, 4], 0.5)).toBe(3);
    expect(sliceAt([1, 2], 1)).toBe(2);
    expect(sliceAt([1, 2], -0.1)).toBe(1);
    expect(sliceAt([], 0.5)).toBeNull();
  });

  it("finds the slice's step by bar and pass", () => {
    const steps = [{ bar: 0, pass: 1 }, { bar: 0, pass: 2 }, { bar: 1, pass: 1 }];
    const slice = { energy: 1, register: 1, bar: 1, pass: 2 };
    expect(stepOfSlice(steps, slice)).toBe(steps[1]);
    expect(stepOfSlice(steps, { ...slice, pass: 3 })).toBe(steps[0]);
    expect(stepOfSlice(steps, { ...slice, bar: 9 })).toBeNull();
  });
});
