import { describe, expect, it } from "vitest";

import {
  type LyricBeat,
  PREF_LYRICS_FROM,
  joinSyllables,
  lyricsFromPairs,
  lyricsFromQuery,
  lyricsNoticeKinds,
  parseLyricsNotice,
  loadLyricChoices,
  lyricSourcesFor,
  needsNotice,
  projectLyrics,
  projectionSummary,
  remapLyricChoices,
  saveLyricChoice,
  showsLyricsControl,
  snapshotLyrics,
  targetBeatIndex,
  withLyrics,
  writeLyrics,
} from "./lyrics";
import type { FlagStorage } from "./practice";
import type { TrackInfo } from "./tracks";

/** A beat at `playbackStart` with `lyrics` (one string per line). */
function beat(playbackStart: number, ...lyrics: string[]): LyricBeat {
  return { playbackStart, isEmpty: false, lyrics: lyrics.length > 0 ? lyrics : null };
}

const EMPTY: LyricBeat = { playbackStart: 0, isEmpty: true, lyrics: null };

function info(index: number, overrides: Partial<TrackInfo> = {}): TrackInfo {
  return {
    index,
    name: `Track ${index}`,
    string_count: 6,
    tuning: [40, 45, 50, 55, 59, 64],
    tuning_name: "Standard",
    capo: 0,
    is_percussion: false,
    has_tab: true,
    has_lyrics: false,
    has_chords: false,
    filled_measures: 1,
    fill_ratio: 1,
    occupancy: [[1, 1]],
    ...overrides,
  };
}

class MemoryStorage implements FlagStorage {
  items = new Map<string, string>();
  getItem(key: string): string | null {
    return this.items.get(key) ?? null;
  }
  setItem(key: string, value: string): void {
    this.items.set(key, value);
  }
}

describe("joinSyllables", () => {
  it("keeps a split word joined after its hyphen", () => {
    expect(joinSyllables("ex-", "am")).toBe("ex-am");
    expect(joinSyllables("a-", "bout-")).toBe("a-bout-");
  });

  it("separates words with a space", () => {
    expect(joinSyllables("love", "world")).toBe("love world");
  });

  it("ignores an empty side", () => {
    expect(joinSyllables("", "la")).toBe("la");
    expect(joinSyllables("la", "")).toBe("la");
  });
});

describe("targetBeatIndex", () => {
  const bar = [beat(0), beat(960), beat(1920)];

  it("takes the latest beat starting at or before the syllable", () => {
    expect(targetBeatIndex(bar, 0)).toBe(0);
    expect(targetBeatIndex(bar, 959)).toBe(0);
    expect(targetBeatIndex(bar, 960)).toBe(1);
    expect(targetBeatIndex(bar, 3000)).toBe(2);
  });

  it("counts rests as beats", () => {
    // A rest is an ordinary (non-empty) beat here.
    expect(targetBeatIndex([beat(0), beat(1920)], 2000)).toBe(1);
  });

  it("skips alphaTab's empty placeholders", () => {
    expect(targetBeatIndex([EMPTY], 0)).toBeNull();
    expect(targetBeatIndex([], 0)).toBeNull();
  });

  it("sends a syllable before every beat to the first", () => {
    expect(targetBeatIndex([beat(480), beat(960)], 0)).toBe(0);
  });
});

describe("projectLyrics", () => {
  it("copies syllables to the matching target beats", () => {
    const source = [[beat(0, "Sun-"), beat(480, "shine"), beat(960, "world")]];
    const target = [[beat(0), beat(960)]];
    const { lyrics, stats } = projectLyrics(source, target);
    expect(lyrics).toEqual([[["Sun-shine"], ["world"]]]);
    expect(stats).toEqual({ copied: 3, merged: 1, dropped: 0 });
  });

  it("works bar by bar", () => {
    const source = [[beat(0, "one")], [beat(0, "two")]];
    const target = [[beat(0)], [beat(0), beat(960)]];
    expect(projectLyrics(source, target).lyrics).toEqual([[["one"]], [["two"], null]]);
  });

  it("drops syllables in a bar where the target has no beat", () => {
    const source = [[beat(0, "kept")], [beat(0, "lost"), beat(960, "too")]];
    const target = [[beat(0)], [EMPTY]];
    const { lyrics, stats } = projectLyrics(source, target);
    expect(lyrics).toEqual([[["kept"]], [null]]);
    expect(stats).toEqual({ copied: 1, merged: 0, dropped: 2 });
  });

  it("drops syllables past the target's bars", () => {
    const { stats } = projectLyrics([[beat(0, "a")], [beat(0, "b")]], [[beat(0)]]);
    expect(stats.dropped).toBe(1);
  });

  it("copies every verse line, merging each on its own", () => {
    const source = [[beat(0, "one", "uno"), beat(480, "two", "dos")]];
    const { lyrics, stats } = projectLyrics(source, [[beat(0)]]);
    expect(lyrics).toEqual([[["one two", "uno dos"]]]);
    expect(stats).toEqual({ copied: 4, merged: 2, dropped: 0 });
  });

  it("pads every beat with lyrics to the line count", () => {
    const source = [[beat(0, "one"), beat(960, "", "dos")]];
    const { lyrics, stats } = projectLyrics(source, [[beat(0), beat(960)]]);
    expect(lyrics).toEqual([[["one", ""], ["", "dos"]]]);
    // An empty line entry isn't a syllable.
    expect(stats.copied).toBe(2);
  });

  it("replaces the target's own lyrics", () => {
    const target = [[beat(0, "mine"), beat(960, "also mine")]];
    expect(projectLyrics([[beat(0, "theirs")]], target).lyrics).toEqual([[["theirs"], null]]);
  });

  it("trims syllables and skips blank ones", () => {
    const { lyrics, stats } = projectLyrics([[beat(0, "  la "), beat(480, "   ")]], [[beat(0)]]);
    expect(lyrics).toEqual([[["la"]]]);
    expect(stats.copied).toBe(1);
  });

  it("finds nothing in a source without lyrics", () => {
    const { lyrics, stats } = projectLyrics([[beat(0)]], [[beat(0)]]);
    expect(lyrics).toEqual([[null]]);
    expect(stats).toEqual({ copied: 0, merged: 0, dropped: 0 });
  });
});

describe("snapshotLyrics / writeLyrics", () => {
  it("restores the original lyrics exactly", () => {
    const bars = [[beat(0, "a", "b"), beat(960)], [beat(0, "c")]];
    const original = snapshotLyrics(bars);
    writeLyrics(bars, projectLyrics([[beat(0, "x")]], bars).lyrics);
    expect(bars[0][0].lyrics).toEqual(["x"]);
    expect(bars[1][0].lyrics).toBeNull();
    writeLyrics(bars, original);
    expect(snapshotLyrics(bars)).toEqual([[["a", "b"], null], [["c"]]]);
  });

  it("copies, so later edits don't leak into the snapshot", () => {
    const bars = [[beat(0, "a")]];
    const original = snapshotLyrics(bars);
    bars[0][0].lyrics?.splice(0, 1, "changed");
    expect(original).toEqual([[["a"]]]);
    writeLyrics(bars, original);
    bars[0][0].lyrics?.splice(0, 1, "again");
    expect(original).toEqual([[["a"]]]);
  });

  it("clears beats the lyrics don't cover", () => {
    const bars = [[beat(0, "a"), beat(960, "b")]];
    writeLyrics(bars, [[["z"]]]);
    expect(snapshotLyrics(bars)).toEqual([[["z"], null]]);
  });
});

describe("withLyrics", () => {
  it("projects from kept lyrics, leaving the beats alone", () => {
    // Track A shows another track's lyrics; its own are kept aside.
    const bars = [[beat(0, "shown"), beat(960)]];
    const own = [[null, ["mine"]]];
    const view = withLyrics(bars, own);
    expect(projectLyrics(view, [[beat(0), beat(960)]]).lyrics).toEqual([[null, ["mine"]]]);
    expect(bars[0][0].lyrics).toEqual(["shown"]);
    expect(view[0][1]).toEqual({ playbackStart: 960, isEmpty: false, lyrics: ["mine"] });
  });

  it("gives beats past the kept lyrics none", () => {
    expect(withLyrics([[beat(0, "a")], [beat(0, "b")]], [[["x"]]])[1][0].lyrics).toBeNull();
  });
});

describe("projectionSummary / needsNotice", () => {
  it("reports merges and drops", () => {
    const stats = { copied: 10, merged: 3, dropped: 1 };
    expect(projectionSummary("Vocals", stats)).toBe("Lyrics from Vocals: 3 syllables merged, 1 dropped");
    expect(needsNotice(stats)).toBe(true);
  });

  it("uses the singular for one", () => {
    expect(projectionSummary("V", { copied: 2, merged: 1, dropped: 0 })).toBe("Lyrics from V: 1 syllable merged");
    expect(projectionSummary("V", { copied: 0, merged: 0, dropped: 1 })).toBe("Lyrics from V: 1 syllable dropped");
  });

  it("just counts a clean copy, which needs no notice", () => {
    const stats = { copied: 12, merged: 0, dropped: 0 };
    expect(projectionSummary("Vocals", stats)).toBe("Lyrics from Vocals: 12 syllables");
    expect(needsNotice(stats)).toBe(false);
  });

  it("says when there was nothing to copy", () => {
    const stats = { copied: 0, merged: 0, dropped: 0 };
    expect(projectionSummary("Vocals", stats)).toBe("Lyrics from Vocals: no syllables found");
    expect(needsNotice(stats)).toBe(true);
  });
});

describe("lyricSourcesFor / showsLyricsControl", () => {
  const infos = [
    info(0, { name: "Guitar" }),
    info(1, { name: "Vocals", has_lyrics: true, has_tab: false }),
    info(2, { name: "Drums", is_percussion: true }),
    info(3, { name: "Choir", has_lyrics: true }),
    info(4, { name: "Unknown", has_lyrics: null }),
  ];

  it("lists the other tracks with lyrics", () => {
    expect(lyricSourcesFor(infos, 0).map((track) => track.index)).toEqual([1, 3]);
    expect(lyricSourcesFor(infos, 1).map((track) => track.index)).toEqual([3]);
  });

  it("shows the control on non-drum tracks with a source", () => {
    expect(showsLyricsControl(infos[0], infos)).toBe(true);
    expect(showsLyricsControl(infos[2], infos)).toBe(false);
    // The only lyric track has no other source.
    const solo = [info(0), info(1, { has_lyrics: true })];
    expect(showsLyricsControl(solo[1], solo)).toBe(false);
    expect(showsLyricsControl(solo[0], solo)).toBe(true);
  });

  it("shows nothing when no track has lyrics", () => {
    const none = [info(0), info(1, { has_lyrics: null })];
    expect(showsLyricsControl(none[0], none)).toBe(false);
  });
});

describe("loadLyricChoices / saveLyricChoice", () => {
  it("remembers choices per file", () => {
    const storage = new MemoryStorage();
    saveLyricChoice(storage, "song.gp5", 0, 2);
    saveLyricChoice(storage, "song.gp5", 3, 2);
    saveLyricChoice(storage, "other.gp", 0, 1);
    expect([...loadLyricChoices(storage, "song.gp5")]).toEqual([[0, 2], [3, 2]]);
    expect([...loadLyricChoices(storage, "other.gp")]).toEqual([[0, 1]]);
    expect(loadLyricChoices(storage, "missing.gp").size).toBe(0);
  });

  it("forgets a choice set back to none, and an emptied file", () => {
    const storage = new MemoryStorage();
    saveLyricChoice(storage, "song.gp5", 0, 2);
    saveLyricChoice(storage, "song.gp5", 0, null);
    expect(loadLyricChoices(storage, "song.gp5").size).toBe(0);
    expect(JSON.parse(storage.getItem(PREF_LYRICS_FROM) ?? "")).toEqual({});
  });

  it("survives corrupt or odd stored values", () => {
    const storage = new MemoryStorage();
    storage.setItem(PREF_LYRICS_FROM, "not json");
    expect(loadLyricChoices(storage, "song.gp5").size).toBe(0);
    storage.setItem(PREF_LYRICS_FROM, "[1, 2]");
    expect(loadLyricChoices(storage, "song.gp5").size).toBe(0);
    storage.setItem(PREF_LYRICS_FROM, JSON.stringify({ "song.gp5": { "0": 1, x: 2, "1": -1, "2": "3", "3": 1.5 } }));
    expect([...loadLyricChoices(storage, "song.gp5")]).toEqual([[0, 1]]);
    // A save over a corrupt value starts afresh.
    storage.setItem(PREF_LYRICS_FROM, "not json");
    saveLyricChoice(storage, "song.gp5", 1, 0);
    expect([...loadLyricChoices(storage, "song.gp5")]).toEqual([[1, 0]]);
  });

  it("works without storage, or with a throwing one", () => {
    expect(loadLyricChoices(null, "song.gp5").size).toBe(0);
    expect(() => saveLyricChoice(null, "song.gp5", 0, 1)).not.toThrow();
    const throwing: FlagStorage = {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("blocked");
      },
    };
    expect(loadLyricChoices(throwing, "song.gp5").size).toBe(0);
    expect(() => saveLyricChoice(throwing, "song.gp5", 0, 1)).not.toThrow();
  });
});

describe("lyrics in exports", () => {
  it("sends the shown choices by target, and as a link's pairs", () => {
    const pairs = lyricsFromPairs(new Map([[3, 1], [0, 1]]));
    expect(pairs).toEqual([{ target: 0, source: 1 }, { target: 3, source: 1 }]);
    expect(lyricsFromQuery(pairs)).toBe("0:1,3:1");
    expect(lyricsFromQuery([])).toBe("");
  });

  it("reads the server's notice, tolerating what isn't one", () => {
    const notice = parseLyricsNotice(
      '{"copied":9,"merged":0,"dropped":0,"moved":2,"kept_source":false,"unsupported":false}',
    );
    expect(notice).toEqual({ copied: 9, merged: 0, dropped: 0, moved: 2, kept_source: false, unsupported: false });
    expect(parseLyricsNotice(null)).toBeNull();
    expect(parseLyricsNotice("not json")).toBeNull();
    expect(parseLyricsNotice("3")).toBeNull();
    expect(parseLyricsNotice('{"kept_source":true}')?.copied).toBe(0);
  });

  it("tells only what the view doesn't show: the format's limits", () => {
    const quiet = { copied: 9, merged: 2, dropped: 1, moved: 0, kept_source: false, unsupported: false };
    expect(lyricsNoticeKinds(quiet)).toEqual([]);
    expect(lyricsNoticeKinds({ ...quiet, moved: 2, kept_source: true })).toEqual(["keptSource", "moved"]);
    expect(lyricsNoticeKinds({ ...quiet, unsupported: true })).toEqual(["unsupported"]);
  });
});

describe("remapLyricChoices", () => {
  it("moves a file's choices with its tracks, dropping removed ones", () => {
    const storage = new MemoryStorage();
    saveLyricChoice(storage, "song.gp5", 0, 2);
    saveLyricChoice(storage, "song.gp5", 3, 1);
    saveLyricChoice(storage, "other.gp", 0, 1);
    // 0 → 1, 1 removed, 2 → 0, 3 → 2.
    remapLyricChoices(storage, "song.gp5", [1, null, 0, 2]);
    expect([...loadLyricChoices(storage, "song.gp5")]).toEqual([[1, 0]]);
    expect([...loadLyricChoices(storage, "other.gp")]).toEqual([[0, 1]]);
  });

  it("forgets a file left without choices, and leaves unknown files alone", () => {
    const storage = new MemoryStorage();
    saveLyricChoice(storage, "song.gp5", 0, 1);
    remapLyricChoices(storage, "song.gp5", [0, null]);
    expect(JSON.parse(storage.getItem(PREF_LYRICS_FROM) ?? "")).toEqual({});
    remapLyricChoices(storage, "missing.gp5", [1, 0]);
    expect(JSON.parse(storage.getItem(PREF_LYRICS_FROM) ?? "")).toEqual({});
    expect(() => remapLyricChoices(null, "song.gp5", [1, 0])).not.toThrow();
  });
});
