import { describe, expect, it } from "vitest";

import { midiFileName, midiRequest, singingTracks } from "./midiExport";

describe("midiRequest", () => {
  it("sends the picked tracks in order as a .mid extract", () => {
    expect(midiRequest([3, 0, 2], false, 0, new Set())).toEqual({
      tracks: [3, 0, 2],
      format: "mid",
      lyrics: false,
      transpose: 0,
      mix: [],
      lyrics_from: [],
    });
  });

  it("sings shown lyrics on a picked target, its pairs only", () => {
    const singing = new Set([2]);
    const pairs = [{ target: 0, source: 2 }, { target: 3, source: 2 }];
    const guitar = midiRequest([0], true, 0, singing, [], pairs);
    expect(guitar.lyrics).toBe(true);
    expect(guitar.lyrics_from).toEqual([{ target: 0, source: 2 }]);
    // Lyrics unchecked: no pairs either.
    expect(midiRequest([0], false, 0, singing, [], pairs).lyrics_from).toEqual([]);
    // A source without lyrics makes no singer.
    expect(midiRequest([0], true, 0, new Set(), [], pairs).lyrics).toBe(false);
  });

  it("asks for lyrics only when a picked track sings", () => {
    const singing = new Set([1]);
    expect(midiRequest([0, 1], true, 0, singing).lyrics).toBe(true);
    expect(midiRequest([0, 2], true, 0, singing).lyrics).toBe(false);
    expect(midiRequest([1], false, 0, singing).lyrics).toBe(false);
  });

  it("sends the tab's transposition, within ±12", () => {
    expect(midiRequest([0], false, -3, new Set()).transpose).toBe(-3);
    expect(midiRequest([0], false, 15, new Set()).transpose).toBe(12);
    expect(midiRequest([0], false, -40, new Set()).transpose).toBe(-12);
  });

  it("sends the mixer's levels of the picked tracks only", () => {
    const mix = [{ track: 0, volume: 90, pan: 10 }, { track: 2, volume: 30, pan: 64 }];
    expect(midiRequest([2, 1], false, 0, new Set(), mix).mix).toEqual([{ track: 2, volume: 30, pan: 64 }]);
  });
});

describe("singingTracks", () => {
  it("keeps the tracks known to have lyrics", () => {
    const infos = [
      { index: 0, has_lyrics: false },
      { index: 1, has_lyrics: true },
      { index: 2, has_lyrics: null },
      { index: 4, has_lyrics: true },
    ];
    expect([...singingTracks(infos)]).toEqual([1, 4]);
  });

  it("adds the targets of a singing source", () => {
    const infos = [{ index: 1, has_lyrics: true }];
    const pairs = [{ target: 0, source: 1 }, { target: 3, source: 2 }];
    expect([...singingTracks(infos, new Set(), pairs)].sort()).toEqual([0, 1]);
  });
});

describe("midiFileName", () => {
  it("names the file after the title", () => {
    expect(midiFileName("Hysteria", ["Guitar", "Bass"])).toBe("Hysteria.mid");
  });

  it("adds the track's name for one track", () => {
    expect(midiFileName("Hysteria", ["Bass"])).toBe("Hysteria - Bass.mid");
  });

  it("removes characters a file name can't hold", () => {
    expect(midiFileName('AC/DC: "Back" <in> Black?', ["Lead | Rhythm"])).toBe("AC DC Back in Black - Lead Rhythm.mid");
  });

  it("falls back to 'score' and drops an empty track name", () => {
    expect(midiFileName("  ", ["  "])).toBe("score.mid");
    expect(midiFileName("...", [])).toBe("score.mid");
  });
});
