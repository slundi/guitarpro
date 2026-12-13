// Scale detection on alphaTab's own model of a real file: guards the
// `ScaleTrackLike` shape and the results on a known song.

import { readFileSync } from "node:fs";

import * as alphaTab from "@coderline/alphatab";
import { describe, expect, it } from "vitest";

import { detectScales, scaleBarsOf } from "./scales";

const DEMO = new URL("../../../test/Demo v5.gp5", import.meta.url);

describe("scales on Demo v5.gp5", () => {
  const score = alphaTab.importer.ScoreLoader.loadScoreFromBytes(new Uint8Array(readFileSync(DEMO)), new alphaTab.Settings());
  const byName = (name: string): alphaTab.model.Track => {
    const track = score.tracks.find((each) => each.name === name);
    if (!track) throw new Error(`no track ${name}`);
    return track;
  };

  it("reads every bar of a pitched track, none of a drum track", () => {
    expect(scaleBarsOf(byName("Percussions"))).toBeNull();
    const bars = scaleBarsOf(byName("Melody"));
    expect(bars).toHaveLength(score.masterBars.length);
    expect(bars?.some((bar) => bar.notes.length > 0)).toBe(true);
  });

  it("names the melody's scale and covers its bars", () => {
    const bars = scaleBarsOf(byName("Melody")) ?? [];
    const passages = detectScales(bars);
    expect(passages).toHaveLength(1);
    expect(passages[0].guesses[0]).toMatchObject({ root: 0, kind: "minorPentatonic", fit: 1 });
    expect(passages[0].last).toBe(score.masterBars.length - 1);
  });

  it("cuts the rhythm guitar where its notes change key, not at every chord", () => {
    const passages = detectScales(scaleBarsOf(byName("Rhythm Guitar")) ?? []);
    expect(passages.length).toBeLessThanOrEqual(3);
    for (const [index, passage] of passages.entries()) {
      if (index > 0) expect(passage.first).toBe(passages[index - 1].last + 1);
      expect(passage.last - passage.first + 1).toBeGreaterThanOrEqual(2);
    }
  });
});
