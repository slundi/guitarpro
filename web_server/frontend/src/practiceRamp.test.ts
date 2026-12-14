import { describe, expect, it } from "vitest";
import { clampRamp, DEFAULT_RAMP, parseRampSettings, passesToTarget, rampPoint } from "./practiceRamp";

describe("rampPoint", () => {
  it("raises 5 % every 2 passes from 70 % to 100 %", () => {
    const speeds = Array.from({ length: 16 }, (_, done) => rampPoint(DEFAULT_RAMP, done).speed);
    expect(speeds).toEqual([70, 70, 75, 75, 80, 80, 85, 85, 90, 90, 95, 95, 100, 100, 100, 100]);
  });

  it("numbers the pass being played from 1", () => {
    expect(rampPoint(DEFAULT_RAMP, 0).pass).toBe(1);
    expect(rampPoint(DEFAULT_RAMP, 7).pass).toBe(8);
  });

  it("tells when the target is reached, and stays there", () => {
    expect(rampPoint(DEFAULT_RAMP, 11)).toEqual({ speed: 95, pass: 12, reached: false });
    expect(rampPoint(DEFAULT_RAMP, 12)).toEqual({ speed: 100, pass: 13, reached: true });
    expect(rampPoint(DEFAULT_RAMP, 99)).toEqual({ speed: 100, pass: 100, reached: true });
  });

  it("never steps past a target that isn't a whole number of steps away", () => {
    const settings = { start: 70, target: 92, step: 10, every: 1 };
    expect([0, 1, 2, 3, 4].map((done) => rampPoint(settings, done).speed)).toEqual([70, 80, 90, 92, 92]);
    expect(rampPoint(settings, 2).reached).toBe(false);
    expect(rampPoint(settings, 3).reached).toBe(true);
  });

  it("slows down when the start is above the target", () => {
    const settings = { start: 120, target: 100, step: 10, every: 1 };
    expect([0, 1, 2, 3].map((done) => rampPoint(settings, done).speed)).toEqual([120, 110, 100, 100]);
  });

  it("is at the target from the start when both are equal", () => {
    expect(rampPoint({ start: 80, target: 80, step: 5, every: 2 }, 0)).toEqual({ speed: 80, pass: 1, reached: true });
  });

  it("reads a negative or fractional count as whole passes from 0", () => {
    expect(rampPoint(DEFAULT_RAMP, -3).pass).toBe(1);
    expect(rampPoint(DEFAULT_RAMP, 2.7).speed).toBe(75);
  });
});

describe("passesToTarget", () => {
  it("counts the passes before the target", () => {
    expect(passesToTarget(DEFAULT_RAMP)).toBe(12);
    expect(passesToTarget({ start: 70, target: 92, step: 10, every: 1 })).toBe(3);
    expect(passesToTarget({ start: 80, target: 80, step: 5, every: 2 })).toBe(0);
    expect(passesToTarget({ start: 120, target: 100, step: 10, every: 3 })).toBe(6);
  });
});

describe("clampRamp", () => {
  it("keeps each value in range, whole", () => {
    expect(clampRamp({ start: 5, target: 900, step: 0, every: 99 })).toEqual({ start: 20, target: 200, step: 1, every: 20 });
    expect(clampRamp({ start: 72.4, target: 99.6, step: 2.5, every: 1.2 })).toEqual({ start: 72, target: 100, step: 3, every: 1 });
  });

  it("takes the default for a missing or bad value", () => {
    expect(clampRamp({ start: Number.NaN, target: "100", every: Infinity })).toEqual(DEFAULT_RAMP);
  });
});

describe("parseRampSettings", () => {
  it("reads the remembered values", () => {
    expect(parseRampSettings('{"start":60,"target":110,"step":10,"every":3}')).toEqual({ start: 60, target: 110, step: 10, every: 3 });
  });

  it("falls back to the defaults", () => {
    for (const raw of [null, undefined, "", "not json", "[]", "null", "42"]) expect(parseRampSettings(raw)).toEqual(DEFAULT_RAMP);
    expect(parseRampSettings('{"start":60}')).toEqual({ ...DEFAULT_RAMP, start: 60 });
  });

  it("gives a copy, not the defaults themselves", () => {
    expect(parseRampSettings(null)).not.toBe(DEFAULT_RAMP);
  });
});
