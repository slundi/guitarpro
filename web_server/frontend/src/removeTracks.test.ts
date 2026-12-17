import { describe, expect, it } from "vitest";

import { canRemove, quotedNames, type Removed, removeNotes } from "./removeTracks";

const removed: Removed = {
  tracks: [1, 4],
  removed_names: ["Solo", "Drums"],
  names: ["Rhythm", "Melody", "Bass"],
  lyrics_dropped: false,
  tempos_moved: 0,
  tempo_tracks: [],
  tempos_lost: 0,
};

describe("removing tracks", () => {
  it("removes some tracks, never all", () => {
    expect(canRemove(0, 3)).toBe(false);
    expect(canRemove(1, 3)).toBe(true);
    expect(canRemove(2, 3)).toBe(true);
    expect(canRemove(3, 3)).toBe(false);
    expect(canRemove(1, 1)).toBe(false);
  });

  it("tells lyrics and tempos that go or move", () => {
    expect(removeNotes(removed)).toEqual([]);
    expect(
      removeNotes({ ...removed, lyrics_dropped: true, tempos_moved: 2, tempo_tracks: ["Rhythm", "Bass"], tempos_lost: 1 }),
    ).toEqual([
      { kind: "lyrics" },
      { kind: "tempos", count: 2, tracks: "“Rhythm”, “Bass”" },
      { kind: "temposLost", count: 1 },
    ]);
  });

  it("quotes names, a blank one named", () => {
    expect(quotedNames(["Solo", " "], (position) => `Track ${position + 1}`)).toBe("“Solo”, “Track 2”");
  });
});
