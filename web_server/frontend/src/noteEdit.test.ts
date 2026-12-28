import { describe, expect, it } from "vitest";

import { noteLines } from "./noteEdit";

describe("the save's lines", () => {
  it("names each track and its bars, 1-based", () => {
    const tracks = [
      { track: 0, name: "Lead", bars: [{ first: 0, last: 2 }, { first: 6, last: 6 }] },
      { track: 1, name: "", bars: [{ first: 4, last: 4 }] },
    ];
    expect(noteLines(tracks, (track) => `Track ${track + 1}`)).toEqual([
      { name: "Lead", bars: "1–3, 7" },
      { name: "Track 2", bars: "5" },
    ]);
  });
});
