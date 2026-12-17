import { describe, expect, it } from "vitest";
import type { LyricBar } from "./lyrics";
import { canWriteLyrics, extensionOf, gpxCopyUrl, hasLyrics, lyricLines, type Projected, projectNotes } from "./lyricsEdit";

function bar(...lyrics: (string[] | null)[]): LyricBar {
  return lyrics.map((line, index) => ({ playbackStart: index * 960, isEmpty: false, lyrics: line }));
}

function projected(overrides: Partial<Projected> = {}): Projected {
  return {
    target: 0,
    source: 2,
    target_name: "Rhythm",
    source_name: "Vocals",
    replaced: false,
    copied: 12,
    merged: 0,
    dropped: 0,
    source_loses: false,
    moved: 0,
    ...overrides,
  };
}

describe("canWriteLyrics", () => {
  it("takes the formats that keep lyrics", () => {
    for (const name of ["song.gp4", "song.GP5", "song.gpx", "a.b.gp"]) expect(canWriteLyrics(name)).toBe(true);
  });

  it("refuses GP3, MuseScore and names without an extension", () => {
    for (const name of ["song.gp3", "song.mscz", "song", ".gp5", null]) expect(canWriteLyrics(name)).toBe(false);
  });

  it("reads the extension in lower case", () => {
    expect(extensionOf("Song.GPX")).toBe("gpx");
    expect(extensionOf(null)).toBe("");
  });
});

describe("projectNotes", () => {
  it("says nothing for a plain copy", () => {
    expect(projectNotes(projected())).toEqual([]);
  });

  it("lists what else happens, in order", () => {
    expect(projectNotes(projected({ replaced: true, source_loses: true, moved: 3, merged: 2, dropped: 1 }))).toEqual([
      { kind: "replaced" },
      { kind: "sourceLoses", source: "Vocals" },
      { kind: "moved", count: 3 },
      { kind: "merged", count: 2 },
      { kind: "dropped", count: 1 },
    ]);
  });
});

describe("lyricLines", () => {
  it("lists the lines with a syllable, first words joined", () => {
    const bars = [bar(["Sun-", "", "  "], ["ny", "One"]), bar(null, ["day", "", "", "Four"])];
    expect(lyricLines(bars)).toEqual([
      { line: 0, words: "Sun-ny day" },
      { line: 1, words: "One" },
      { line: 3, words: "Four" },
    ]);
    expect(hasLyrics(bars)).toBe(true);
  });

  it("cuts a long line", () => {
    const words = Array.from({ length: 10 }, (_, index) => [`w${index}`]);
    expect(lyricLines([bar(...words)])).toEqual([{ line: 0, words: "w0 w1 w2 w3 w4 w5 w6 w7 …" }]);
  });

  it("finds none on blank beats", () => {
    expect(lyricLines([bar(null, ["", " "])])).toEqual([]);
    expect(hasLyrics([])).toBe(false);
  });
});

describe("gpxCopyUrl", () => {
  it("downloads a GPX with the target showing the source's lyrics", () => {
    expect(gpxCopyUrl("abc", 0, 2)).toBe("/api/score/abc/download?format=gpx&lyrics_from=0%3A2");
  });
});
