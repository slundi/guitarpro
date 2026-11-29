// The projection on alphaTab's own model of a real file: guards the
// `LyricBeat` shape against alphaTab and its reading of Guitar Pro lyrics.

import { readFileSync } from "node:fs";

import * as alphaTab from "@coderline/alphatab";
import { describe, expect, it } from "vitest";

import { type LyricBar, projectLyrics } from "./lyrics";

const DEMO = new URL("../../../test/Demo v5.gp5", import.meta.url);

function loadDemo(): alphaTab.model.Score {
  return alphaTab.importer.ScoreLoader.loadScoreFromBytes(
    new Uint8Array(readFileSync(DEMO)),
    new alphaTab.Settings(),
  );
}

/** Voice 1 of the track's first staff, bar by bar (as `main.ts` reads it). */
function lyricBars(score: alphaTab.model.Score, trackIndex: number): LyricBar[] {
  return score.tracks[trackIndex].staves[0].bars.map((bar) => bar.voices[0].beats);
}

function syllables(bars: (string[] | null)[][]): string[] {
  return bars.flat().flatMap((lines) => (lines ? [lines[0]] : []));
}

describe("lyrics projection on Demo v5.gp5", () => {
  const score = loadDemo();
  // Track 2 ("Melody") carries the GP5 song lyrics.
  const melody = lyricBars(score, 2);

  it("reads the melody's lyrics as alphaTab imports them", () => {
    expect(score.tracks[2].name).toBe("Melody");
    const own = melody.flat().filter((beat) => beat.lyrics).map((beat) => beat.lyrics?.[0]);
    expect(own.slice(0, 7)).toEqual(["hi", "here", "is", "an", "e-", "xam-", "ple"]);
  });

  it("copies them syllable by syllable onto a busy track", () => {
    const { lyrics, stats } = projectLyrics(melody, lyricBars(score, 0));
    expect(stats).toEqual({ copied: 9, merged: 0, dropped: 0 });
    expect(syllables(lyrics).slice(0, 7)).toEqual(["hi", "here", "is", "an", "e-", "xam-", "ple"]);
    // Only the lines in use: alphaTab pads its import to 5.
    expect(lyrics.flat().find((lines) => lines)).toEqual(["hi"]);
  });

  it("merges the words sung over a held note", () => {
    const { lyrics, stats } = projectLyrics(melody, lyricBars(score, 1));
    expect(stats).toEqual({ copied: 9, merged: 5, dropped: 0 });
    expect(syllables(lyrics)[0]).toBe("hi here is an e-xam-");
  });
});
