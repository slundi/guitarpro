import { describe, expect, it } from "vitest";
import {
  acceptedOf,
  barCount,
  barRangesText,
  changeParts,
  droppedParts,
  type EditCheckBase,
  needsCare,
  orderLines,
  type RemovedTrackData,
  removedParts,
  type TrackChange,
} from "./fileEdit";

const clean: EditCheckBase = { format: "gp5", lossy: false, backup: true, changed: [], timeline_changed: false };

const lead: TrackChange = {
  track: 2,
  name: "Lead",
  setup: false,
  bars: [{ first: 2, last: 4 }, { first: 8, last: 8 }],
  lyrics: false,
};

const drums: RemovedTrackData = {
  track: 4,
  name: "Drums",
  licks: 2,
  favorite: true,
  setups: ["Live", "Studio"],
  players: [{ person: "Max", band: "Foxes" }],
};

describe("bar ranges", () => {
  it("reads 1-based, a single bar alone", () => {
    expect(barRangesText(lead.bars)).toBe("3–5, 9");
    expect(barCount(lead.bars)).toBe(4);
    expect(barRangesText([])).toBe("");
  });

  it("stops after a few ranges", () => {
    const many = Array.from({ length: 9 }, (_, index) => ({ first: index * 3, last: index * 3 }));
    expect(barRangesText(many)).toBe("1, 4, 7, 10, 13, 16, …");
    expect(barCount(many)).toBe(9);
  });
});

describe("a check", () => {
  it("accepts what it showed", () => {
    expect(acceptedOf(clean)).toEqual({ tracks: [], timeline: false });
    const changed = { ...clean, changed: [lead, { ...lead, track: 0 }], timeline_changed: true };
    expect(acceptedOf(changed)).toEqual({ tracks: [2, 0], timeline: true });
  });

  it("needs care when something is lost or changes", () => {
    expect(needsCare(clean)).toBe(false);
    expect(needsCare({ ...clean, lossy: true })).toBe(true);
    expect(needsCare({ ...clean, changed: [lead] })).toBe(true);
    expect(needsCare({ ...clean, timeline_changed: true })).toBe(true);
    expect(needsCare({ ...clean, removed_data: [] })).toBe(false);
    expect(needsCare({ ...clean, removed_data: [drums] })).toBe(true);
  });

  it("tells a track's setup, bars and lyrics in that order", () => {
    expect(changeParts(lead)).toEqual([{ kind: "bars", count: 4, text: "3–5, 9" }]);
    expect(changeParts({ ...lead, setup: true, lyrics: true, bars: [] })).toEqual([{ kind: "setup" }, { kind: "lyrics" }]);
  });
});

describe("removed tracks and orders", () => {
  it("tells what a removed track takes with it", () => {
    expect(removedParts(drums)).toEqual([
      { kind: "licks", count: 2 },
      { kind: "favorite" },
      { kind: "setups", names: "“Live”, “Studio”" },
      { kind: "players", names: "Max (Foxes)" },
    ]);
    expect(removedParts({ ...drums, licks: 0, favorite: false, setups: [], players: [] })).toEqual([]);
  });

  it("numbers the tracks in their new order", () => {
    expect(orderLines([2, 0, 1], ["Bass", " ", "Rhythm"], (old) => `Track ${old + 1}`)).toEqual([
      "1. Bass",
      "2. Track 1",
      "3. Rhythm",
    ]);
  });
});

describe("dropped rows", () => {
  it("lists the kinds a save deleted", () => {
    expect(droppedParts(undefined)).toEqual([]);
    expect(droppedParts({ licks: 2, favorite_tracks: 0, setups: 1, players: 0 })).toEqual([
      { kind: "licks", count: 2 },
      { kind: "setups", count: 1 },
    ]);
  });
});
