import { describe, expect, it } from "vitest";

import {
  type FlagStorage,
  DEFAULT_SPEED_PCT,
  IDLE_SELECTION,
  LOOP_END_MARGIN_TICKS,
  SPEED_MAX_PCT,
  SPEED_MIN_PCT,
  beginLoopSelection,
  clampSpeedPct,
  clickVolume,
  coveredBarRange,
  effectiveBpm,
  formatBarRange,
  formatBpm,
  formatSpeed,
  loadFlag,
  loopSelectionPrompt,
  loopTickRange,
  orderedBarRange,
  parseStoredFlag,
  saveFlag,
  selectLoopBar,
  speedFactor,
  storedFlag,
} from "./practice";

describe("tempo", () => {
  it("clamps to the 20–200 % range", () => {
    expect(clampSpeedPct(5)).toBe(SPEED_MIN_PCT);
    expect(clampSpeedPct(500)).toBe(SPEED_MAX_PCT);
    expect(clampSpeedPct(SPEED_MIN_PCT)).toBe(20);
    expect(clampSpeedPct(SPEED_MAX_PCT)).toBe(200);
  });

  it("snaps to 5 % steps", () => {
    expect(clampSpeedPct(73)).toBe(75);
    expect(clampSpeedPct(72)).toBe(70);
    expect(clampSpeedPct(100)).toBe(100);
  });

  it("falls back to 100 % for garbage", () => {
    expect(clampSpeedPct(Number.NaN)).toBe(DEFAULT_SPEED_PCT);
    expect(clampSpeedPct(Number.POSITIVE_INFINITY)).toBe(DEFAULT_SPEED_PCT);
  });

  it("converts to alphaTab's speed factor", () => {
    expect(speedFactor(100)).toBe(1);
    expect(speedFactor(50)).toBe(0.5);
    expect(speedFactor(10)).toBe(0.2);
  });

  it("formats the percentage", () => {
    expect(formatSpeed(75)).toBe("75%");
    expect(formatSpeed(999)).toBe("200%");
  });

  it("scales the score tempo", () => {
    expect(effectiveBpm(120, 100)).toBe(120);
    expect(effectiveBpm(120, 75)).toBe(90);
    expect(effectiveBpm(97, 50)).toBe(49); // 48.5 rounds up
  });

  it("has no BPM for an unknown tempo", () => {
    expect(effectiveBpm(0, 100)).toBeNull();
    expect(effectiveBpm(-10, 100)).toBeNull();
    expect(effectiveBpm(Number.NaN, 100)).toBeNull();
    expect(formatBpm(null)).toBe("");
    expect(formatBpm(90)).toBe("♩ = 90");
  });
});

describe("bar ranges", () => {
  it("orders clicks forwards", () => {
    expect(orderedBarRange(7, 4)).toEqual({ firstBar: 4, lastBar: 7 });
    expect(orderedBarRange(4, 7)).toEqual({ firstBar: 4, lastBar: 7 });
  });

  it("names every written bar a tick range plays, repeats included", () => {
    // Bars 0, 1, back to 0, 1, then 2 — 100 ticks each.
    const played = [0, 1, 0, 1, 2].map((index, step) => ({ start: step * 100, end: step * 100 + 100, masterBar: { index } }));
    expect(coveredBarRange(played, 100, 290)).toEqual({ firstBar: 0, lastBar: 1 });
    expect(coveredBarRange(played, 300, 450)).toEqual({ firstBar: 1, lastBar: 2 });
    expect(coveredBarRange(played, 400, 410)).toEqual({ firstBar: 2, lastBar: 2 });
    expect(coveredBarRange(played, 900, 950)).toBeNull();
  });

  it("formats 1-based bar numbers", () => {
    expect(formatBarRange({ firstBar: 4, lastBar: 7 })).toBe("Bars 5–8");
    expect(formatBarRange({ firstBar: 2, lastBar: 2 })).toBe("Bar 3");
    expect(formatBarRange(null)).toBe("");
  });
});

describe("loop selection", () => {
  it("ignores clicks while idle", () => {
    expect(selectLoopBar(IDLE_SELECTION, 3)).toEqual({ selection: IDLE_SELECTION, range: null });
    expect(loopSelectionPrompt(IDLE_SELECTION)).toBeNull();
  });

  it("takes two clicks and returns to idle", () => {
    let selection = beginLoopSelection();
    expect(loopSelectionPrompt(selection)).toBe("Click the first bar of the loop");

    const first = selectLoopBar(selection, 8);
    expect(first.range).toBeNull();
    selection = first.selection;
    expect(loopSelectionPrompt(selection)).toBe("Click the last bar (from bar 9)");

    const second = selectLoopBar(selection, 3);
    expect(second.range).toEqual({ firstBar: 3, lastBar: 8 });
    expect(second.selection).toEqual(IDLE_SELECTION);
  });

  it("allows a single-bar loop", () => {
    const first = selectLoopBar(beginLoopSelection(), 5);
    expect(selectLoopBar(first.selection, 5).range).toEqual({ firstBar: 5, lastBar: 5 });
  });
});

describe("loopTickRange", () => {
  it("spans whole bars minus the end margin", () => {
    expect(loopTickRange(3840, 11520, 3840)).toEqual({
      startTick: 3840,
      endTick: 11520 + 3840 - LOOP_END_MARGIN_TICKS,
    });
  });

  it("supports a single bar", () => {
    expect(loopTickRange(0, 0, 3840)).toEqual({ startTick: 0, endTick: 3840 - LOOP_END_MARGIN_TICKS });
  });

  it("rejects empty or backwards ranges", () => {
    expect(loopTickRange(0, 0, 0)).toBeNull();
    expect(loopTickRange(0, 0, Number.NaN)).toBeNull();
    expect(loopTickRange(0, 0, LOOP_END_MARGIN_TICKS)).toBeNull();
    // Last bar first heard before the first bar (jumps).
    expect(loopTickRange(20000, 3840, 3840)).toBeNull();
  });

  it("never starts before zero", () => {
    expect(loopTickRange(-100, 0, 3840)?.startTick).toBe(0);
  });
});

describe("count-in / metronome", () => {
  it("maps the toggle to a volume", () => {
    expect(clickVolume(true)).toBe(1);
    expect(clickVolume(false)).toBe(0);
  });

  it("round-trips the stored flag", () => {
    expect(parseStoredFlag(storedFlag(true), false)).toBe(true);
    expect(parseStoredFlag(storedFlag(false), true)).toBe(false);
  });

  it("falls back for missing or unknown values", () => {
    expect(parseStoredFlag(null, false)).toBe(false);
    expect(parseStoredFlag(null, true)).toBe(true);
    expect(parseStoredFlag("yes", false)).toBe(false);
  });
});

describe("persisted toggles", () => {
  function memoryStorage(): FlagStorage & { data: Map<string, string> } {
    const data = new Map<string, string>();
    return {
      data,
      getItem: (key) => data.get(key) ?? null,
      setItem: (key, value) => { data.set(key, value); },
    };
  }

  const throwingStorage: FlagStorage = {
    getItem: () => { throw new Error("SecurityError"); },
    setItem: () => { throw new Error("QuotaExceededError"); },
  };

  it("round-trips through storage", () => {
    const storage = memoryStorage();
    saveFlag(storage, "metronome", true);
    expect(storage.data.get("metronome")).toBe("1");
    expect(loadFlag(storage, "metronome", false)).toBe(true);
    saveFlag(storage, "metronome", false);
    expect(loadFlag(storage, "metronome", true)).toBe(false);
  });

  it("keeps toggles independent", () => {
    const storage = memoryStorage();
    saveFlag(storage, "metronome", true);
    expect(loadFlag(storage, "countIn", false)).toBe(false);
  });

  it("uses the fallback for unset keys", () => {
    expect(loadFlag(memoryStorage(), "metronome", false)).toBe(false);
    expect(loadFlag(memoryStorage(), "metronome", true)).toBe(true);
  });

  it("survives missing or throwing storage", () => {
    expect(loadFlag(null, "metronome", true)).toBe(true);
    expect(loadFlag(throwingStorage, "metronome", false)).toBe(false);
    expect(() => saveFlag(throwingStorage, "metronome", true)).not.toThrow();
    expect(() => saveFlag(null, "metronome", true)).not.toThrow();
  });
});
