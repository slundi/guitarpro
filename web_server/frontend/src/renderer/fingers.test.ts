import type * as alphaTab from "@coderline/alphatab";
import { describe, expect, it } from "vitest";
import { fingerMarks } from "./fingers";

describe("fingerMarks", () => {
  it("places each note by track, bar, onset, string and fret", () => {
    const note = {
      string: 2,
      fret: 3,
      leftHandFinger: 1,
      beat: { displayStart: 960, voice: { bar: { index: 4, staff: { track: { index: 1 } } } } },
    } as unknown as alphaTab.model.Note;
    expect(fingerMarks([note])).toEqual([{ track: 1, bar: 4, onset: 960, string: 2, fret: 3, finger: 1 }]);
  });
});
