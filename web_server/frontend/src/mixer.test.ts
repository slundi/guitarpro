import { describe, expect, it } from "vitest";
import {
  CENTER,
  EMPTY_MIX,
  alphaTabFromLevel,
  anySolo,
  clampLevel,
  exportMix,
  isSilenced,
  levelFromAlphaTab,
  mixerShortcut,
  panLabel,
  readMasterVolume,
  readMixer,
  resetTrackMix,
  setTrackMix,
  sharedChannels,
  trackMix,
  volumeFactor,
  volumeLabel,
} from "./mixer";

const file = { volume: 104, pan: CENTER };

describe("levels", () => {
  it("clamps to MIDI's 0–127, a non-number to the center", () => {
    expect(clampLevel(-3)).toBe(0);
    expect(clampLevel(130)).toBe(127);
    expect(clampLevel(63.6)).toBe(64);
    expect(clampLevel(Number.NaN)).toBe(CENTER);
  });

  it("reads alphaTab's 0–16 as its MIDI generator writes it, and back", () => {
    expect(levelFromAlphaTab(13)).toBe(104);
    expect(levelFromAlphaTab(8)).toBe(64);
    expect(levelFromAlphaTab(16)).toBe(127);
    expect(alphaTabFromLevel(104)).toBe(13);
    // What alphaTab's generator writes for it: value × 8.
    expect(alphaTabFromLevel(100) * 8).toBe(100);
  });

  it("labels a volume in percent and a pan from the center", () => {
    expect(volumeLabel(127)).toBe("100 %");
    expect(volumeLabel(0)).toBe("0 %");
    expect(panLabel(64)).toBe("C");
    expect(panLabel(0)).toBe("L 100");
    expect(panLabel(32)).toBe("L 50");
    expect(panLabel(127)).toBe("R 100");
  });
});

describe("a track's mix", () => {
  it("starts at the file's levels, neither muted nor solo", () => {
    expect(trackMix(EMPTY_MIX, 2, file)).toEqual({ volume: 104, pan: 64, mute: false, solo: false });
  });

  it("keeps what changed, and forgets a track back to the file's", () => {
    let state = setTrackMix(EMPTY_MIX, 2, file, { volume: 50 });
    expect(state).toEqual({ 2: { volume: 50, pan: 64, mute: false, solo: false } });
    state = setTrackMix(state, 2, file, { mute: true });
    expect(trackMix(state, 2, file)).toEqual({ volume: 50, pan: 64, mute: true, solo: false });
    state = setTrackMix(state, 2, file, { volume: 104, mute: false });
    expect(state).toEqual({});
    // The state given isn't changed.
    const before = setTrackMix(EMPTY_MIX, 1, file, { pan: 0 });
    setTrackMix(before, 1, file, { pan: 64 });
    expect(before[1].pan).toBe(0);
  });

  it("clamps the levels set", () => {
    expect(setTrackMix(EMPTY_MIX, 0, file, { volume: 500, pan: -9 })[0]).toMatchObject({ volume: 127, pan: 0 });
  });

  it("resets one track", () => {
    const state = setTrackMix(setTrackMix(EMPTY_MIX, 0, file, { solo: true }), 1, file, { mute: true });
    expect(resetTrackMix(state, 0)).toEqual({ 1: state[1] });
  });
});

describe("who is heard", () => {
  it("silences the muted tracks, and the others while one is solo", () => {
    let state = setTrackMix(EMPTY_MIX, 1, file, { mute: true });
    expect(isSilenced(state, 1)).toBe(true);
    expect(isSilenced(state, 0)).toBe(false);
    expect(anySolo(state)).toBe(false);
    state = setTrackMix(state, 2, file, { solo: true });
    expect(anySolo(state)).toBe(true);
    expect(isSilenced(state, 0)).toBe(true);
    expect(isSilenced(state, 2)).toBe(false);
  });

  it("lets a mute win over a solo, as alphaTab does", () => {
    const state = setTrackMix(EMPTY_MIX, 0, file, { solo: true, mute: true });
    expect(isSilenced(state, 0)).toBe(true);
  });
});

describe("live volume", () => {
  it("is the factor of the MIDI's channel volume", () => {
    expect(volumeFactor(52, 104)).toBe(0.5);
    expect(volumeFactor(127, 100)).toBeCloseTo(1.27);
  });

  it("needs a new MIDI when the MIDI's volume is 0", () => {
    expect(volumeFactor(50, 0)).toBeNull();
    expect(volumeFactor(0, 0)).toBe(1);
  });
});

describe("MIDI export", () => {
  it("sends the levels of the picked tracks the mixer changed", () => {
    let state = setTrackMix(EMPTY_MIX, 0, file, { volume: 20 });
    state = setTrackMix(state, 3, file, { pan: 0 });
    expect(exportMix(state, [3, 1])).toEqual([{ track: 3, volume: 104, pan: 0 }]);
    expect(exportMix(state, [0, 3])).toEqual([{ track: 0, volume: 20, pan: 64 }, { track: 3, volume: 104, pan: 0 }]);
    expect(exportMix(EMPTY_MIX, [0])).toEqual([]);
  });
});

describe("shared channels", () => {
  it("names the tracks sharing one of a track's channels", () => {
    const shared = sharedChannels([
      { index: 0, primary: 0, secondary: 1 },
      { index: 1, primary: 2, secondary: 3 },
      { index: 2, primary: 1, secondary: 1 },
      { index: 3, primary: 9, secondary: 9 },
    ]);
    expect(shared.get(0)).toEqual([2]);
    expect(shared.get(2)).toEqual([0]);
    expect(shared.has(1)).toBe(false);
    expect(shared.has(3)).toBe(false);
  });
});

describe("shortcuts", () => {
  it("solos with 1–9, mutes with Shift, by key position", () => {
    expect(mixerShortcut("Digit1", false)).toEqual({ action: "solo", position: 0 });
    expect(mixerShortcut("Digit9", true)).toEqual({ action: "mute", position: 8 });
    expect(mixerShortcut("Numpad3", false)).toEqual({ action: "solo", position: 2 });
    expect(mixerShortcut("Digit0", false)).toBeNull();
    expect(mixerShortcut("KeyM", true)).toBeNull();
  });
});

describe("saved values", () => {
  it("reads the master volume, 100 % when unset or unreadable", () => {
    expect(readMasterVolume(null)).toBe(100);
    expect(readMasterVolume("")).toBe(100);
    expect(readMasterVolume("abc")).toBe(100);
    expect(readMasterVolume("42")).toBe(42);
    expect(readMasterVolume("250")).toBe(100);
    expect(readMasterVolume("-4")).toBe(0);
  });

  it("reads a tab's mixer, dropping what it can't", () => {
    expect(readMixer(null)).toEqual({});
    expect(readMixer([1, 2])).toEqual({});
    expect(readMixer({ 1: { volume: 64.4, pan: 999, mute: "yes", solo: true }, a: { volume: 1, pan: 1 }, 2: { volume: 1 } }))
      .toEqual({ 1: { volume: 64, pan: 127, mute: false, solo: true } });
  });
});
