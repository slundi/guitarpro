import { describe, expect, it } from "vitest";

import type { BassRemoval } from "./bassRemoval";
import type { ChordPick } from "./chordAlternatives";
import type { ViewState } from "./tabs";
import {
  orderRemap,
  removalRemap,
  remapBass,
  remapChordPicks,
  remapIndex,
  remapLyricSources,
  remapRecord,
  remapShown,
  remapTab,
} from "./trackRemap";

/** Tracks Lead 0, Rhythm 1, Bass 2, Drums 3: Rhythm removed, Drums first. */
const REMOVED = [1, null, 2, 0];

function pick(...tracks: number[]): ChordPick {
  return { beats: tracks.map((track) => ({ at: { track, staff: 0, bar: 2, voice: 0, beat: 1 }, notes: [] })) };
}

function bass(track: number): BassRemoval {
  return { track, firstBar: 0, lastBar: 3, mode: "lowest" };
}

describe("orderRemap", () => {
  it("tells where each track of a reorder goes", () => {
    expect(orderRemap([3, 0, 1, 2])).toEqual([1, 2, 3, 0]);
    expect(orderRemap([0, 1])).toEqual([0, 1]);
    expect(orderRemap([])).toEqual([]);
  });

  it("names no place for an index out of range", () => {
    expect(orderRemap([5, 0])).toEqual([1, null]);
    expect(remapIndex([1, 0], 7)).toBeNull();
  });
});

describe("remapping a tab's state", () => {
  it("moves the shown tracks, all shown staying all", () => {
    expect(remapShown([0, 3], REMOVED)).toEqual([1, 0]);
    expect(remapShown(null, REMOVED)).toBeNull();
    // Only the removed track was shown: all are.
    expect(remapShown([1], REMOVED)).toBeNull();
  });

  it("moves records by track index", () => {
    const mix = { "0": { volume: 1 }, "1": { volume: 2 }, "3": { volume: 4 }, x: { volume: 9 } };
    expect(remapRecord(mix, REMOVED)).toEqual({ "1": { volume: 1 }, "0": { volume: 4 } });
  });

  it("moves chord picks, dropping one that touches a removed track", () => {
    expect(remapChordPicks([pick(0, 2), pick(2, 1), pick(3)], REMOVED)).toEqual([pick(1, 2), pick(0)]);
  });

  it("moves bass removals", () => {
    expect(remapBass([bass(1), bass(2)], REMOVED)).toEqual([bass(2)]);
  });

  it("moves lyrics sources, a pair with a removed track going", () => {
    const sources = new Map([[0, 3], [2, 1]]);
    expect([...remapLyricSources(sources, REMOVED)]).toEqual([[1, 0]]);
  });

  it("remaps a whole tab", () => {
    const view = { mode: "tab", chords: [pick(3)], bass: [bass(0)] } as unknown as ViewState;
    const tab = { tracks: [1, 2], setups: { "1": 5 }, mix: { "3": { volume: 1, pan: 64, mute: true, solo: false } }, view };
    expect(remapTab(tab, REMOVED)).toEqual({
      tracks: [2],
      setups: null,
      mix: { "0": { volume: 1, pan: 64, mute: true, solo: false } },
      view: { mode: "tab", chords: [pick(0)], bass: [bass(1)] },
    });
    expect(remapTab({ tracks: null, setups: null, mix: {}, view: null }, [1, 0])).toEqual({
      tracks: null,
      setups: null,
      mix: {},
      view: null,
    });
  });
});

describe("removalRemap", () => {
  it("closes up the tracks left", () => {
    expect(removalRemap(4, [1, 3])).toEqual([0, null, 1, null]);
    expect(removalRemap(2, [])).toEqual([0, 1]);
  });
});
