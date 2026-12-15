import { describe, expect, it } from "vitest";
import { acceptedOf, barCount, barRangesText, changeParts, type EditCheckBase, needsCare, type TrackChange } from "./fileEdit";

const clean: EditCheckBase = { format: "gp5", lossy: false, backup: true, changed: [], timeline_changed: false };

const lead: TrackChange = {
  track: 2,
  name: "Lead",
  setup: false,
  bars: [{ first: 2, last: 4 }, { first: 8, last: 8 }],
  lyrics: false,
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
  });

  it("tells a track's setup, bars and lyrics in that order", () => {
    expect(changeParts(lead)).toEqual([{ kind: "bars", count: 4, text: "3–5, 9" }]);
    expect(changeParts({ ...lead, setup: true, lyrics: true, bars: [] })).toEqual([{ kind: "setup" }, { kind: "lyrics" }]);
  });
});
