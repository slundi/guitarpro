import type * as alphaTab from "@coderline/alphatab";
import { describe, expect, it } from "vitest";
import { shownChords } from "./chords";

/** One track, one bar, a beat with an Am diagram and one without a chord. */
function score(inScore: boolean): alphaTab.model.Score {
  const chord = { name: "Am", showDiagram: true, strings: [0, 1, 2, 2, 0, -1], firstFret: 1 };
  const beats = [{ chordId: "a", playbackStart: 960 }, { chordId: null, playbackStart: 1920 }];
  const staff = { chords: new Map([["a", chord]]), bars: [{ index: 3, voices: [{ beats }] }] };
  return {
    stylesheet: { globalDisplayChordDiagramsInScore: inScore },
    tracks: [{ index: 1, staves: [staff] }],
  } as unknown as alphaTab.model.Score;
}

describe("shownChords", () => {
  it("leaves the file's chords to the renderer, diagrams as the file says", () => {
    expect(shownChords(score(false), false)).toEqual({ mode: "names", marks: null });
    expect(shownChords(score(true), false)).toEqual({ mode: "diagrams", marks: null });
  });

  it("gives the model's chords when the page changed them", () => {
    expect(shownChords(score(true), true)).toEqual({
      mode: "diagrams",
      marks: [{ track: 1, bar: 3, onset: 960, name: "Am", frets: [0, 1, 2, 2, 0, -1], first_fret: 1 }],
    });
    expect(shownChords(score(false), true)).toEqual({
      mode: "names",
      marks: [{ track: 1, bar: 3, onset: 960, name: "Am" }],
    });
  });
});
