import { describe, expect, it, vi } from "vitest";

import { EngineSwitch, parseScoreEngine, viewChanges } from "./engine";

describe("score engine", () => {
  it("is alphaTab unless ours was picked", () => {
    expect(parseScoreEngine(null)).toBe("alphatab");
    expect(parseScoreEngine("other")).toBe("alphatab");
    expect(parseScoreEngine("guitar-io")).toBe("guitar-io");
  });

  it("swaps the renderer and gives alphaTab's back", () => {
    const own = { destroy: vi.fn() };
    const ours = { destroy: vi.fn() };
    const slot: { instance: { destroy(): void } | undefined } = { instance: own };
    const engine = new EngineSwitch(slot, ours);
    expect(engine.use("alphatab")).toBe(false);
    expect(engine.use("guitar-io")).toBe(true);
    expect(slot.instance).toBe(ours);
    expect(engine.current).toBe("guitar-io");
    expect(engine.use("guitar-io")).toBe(false);
    expect(engine.use("alphatab")).toBe(true);
    expect(slot.instance).toBe(own);
    // alphaTab's worker is kept, ours frees its memory.
    expect(own.destroy).not.toHaveBeenCalled();
    expect(ours.destroy).toHaveBeenCalledOnce();
  });

  it("lists what the view changed", () => {
    const none = {
      transpose: false, chords: false, chordShapes: false, bass: false, lyrics: false,
      fingerColors: false, scales: false, setups: false, pendingChords: false,
    };
    expect(viewChanges(none)).toEqual([]);
    expect(viewChanges({ ...none, lyrics: true, transpose: true })).toEqual(["transpose", "lyrics"]);
  });
});
