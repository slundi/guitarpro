import { describe, expect, it } from "vitest";

import {
  type TrackInfo,
  formatPercent,
  formatRanges,
  infoForTrack,
  isEmptyTrack,
  measureAtFraction,
  occupancySegments,
  setupSummary,
  stripTitle,
  trackIcons,
  trackIconsWithStyle,
  styleIcons,
  fileStyleIcons,
  clampStyleThreshold,
  DEFAULT_STYLE_THRESHOLD_PCT,
  type PlayingStyle,
  tracksShownOnOpen,
} from "./tracks";

function track(overrides: Partial<TrackInfo> = {}): TrackInfo {
  return {
    index: 0,
    name: "Guitar",
    string_count: 6,
    tuning: [40, 45, 50, 55, 59, 64],
    tuning_name: "Standard",
    capo: 0,
    is_percussion: false,
    has_tab: true,
    has_lyrics: false,
    has_chords: false,
    filled_measures: 10,
    fill_ratio: 1,
    occupancy: [[1, 10]],
    ...overrides,
  };
}

const kinds = (info: TrackInfo) => trackIcons(info).map((icon) => icon.kind);

describe("formatPercent", () => {
  it("rounds and clamps", () => {
    expect(formatPercent(0.78)).toBe("78 %");
    expect(formatPercent(0.784)).toBe("78 %");
    expect(formatPercent(1)).toBe("100 %");
    expect(formatPercent(0)).toBe("0 %");
    expect(formatPercent(1.5)).toBe("100 %");
    expect(formatPercent(-0.2)).toBe("0 %");
    expect(formatPercent(Number.NaN)).toBe("0 %");
  });
});

describe("trackIcons", () => {
  it("shows a plain standard-tuned guitar as tab only", () => {
    expect(kinds(track())).toEqual(["tab"]);
    expect(trackIcons(track())[0].title).toBe("Tab · 6 strings · Standard");
  });

  it("orders lyrics, chords, tab, setup", () => {
    const info = track({ has_lyrics: true, has_chords: true, tuning_name: "Drop D", capo: 2 });
    expect(kinds(info)).toEqual(["lyrics", "chords", "tab", "setup"]);
    expect(trackIcons(info).map((icon) => icon.glyph)).toEqual(["🎤", "🎸", "🎼", "⚙"]);
  });

  it("shows no icon for an indicator the server can't tell", () => {
    expect(kinds(track({ has_lyrics: null, has_chords: null }))).toEqual(["tab"]);
  });

  it("shows drums without tab", () => {
    const drums = track({
      is_percussion: true,
      has_tab: false,
      string_count: 0,
      tuning: [],
      tuning_name: null,
    });
    expect(kinds(drums)).toEqual(["drums"]);
  });

  it("names an unknown tuning as custom", () => {
    const info = track({ tuning_name: null });
    expect(trackIcons(info)[0].title).toBe("Tab · 6 strings · Custom tuning");
    expect(kinds(info)).toEqual(["tab", "setup"]);
  });
});

describe("setupSummary", () => {
  it("says nothing for standard tuning without capo", () => {
    expect(setupSummary(track())).toBe("");
  });

  it("lists tuning and capo", () => {
    expect(setupSummary(track({ tuning_name: "Drop D" }))).toBe("Drop D");
    expect(setupSummary(track({ capo: 3 }))).toBe("Capo 3");
    expect(setupSummary(track({ tuning_name: "Open G", capo: 5 }))).toBe("Open G · Capo 5");
  });

  it("says nothing for a track without tab", () => {
    expect(setupSummary(track({ has_tab: false, tuning_name: null, capo: 2 }))).toBe("");
  });
});

describe("occupancySegments", () => {
  it("places ranges in percent of the song", () => {
    expect(occupancySegments([[1, 5], [16, 20]], 20)).toEqual([
      { first: 1, last: 5, left: 0, width: 25 },
      { first: 16, last: 20, left: 75, width: 25 },
    ]);
  });

  it("clips ranges past the song and drops empty ones", () => {
    expect(occupancySegments([[9, 12], [15, 18]], 10)).toEqual([
      { first: 9, last: 10, left: 80, width: 20 },
    ]);
    expect(occupancySegments([[0, 1]], 4)).toEqual([{ first: 1, last: 1, left: 0, width: 25 }]);
  });

  it("is empty without measures", () => {
    expect(occupancySegments([[1, 2]], 0)).toEqual([]);
    expect(occupancySegments([[1, 2]], Number.NaN)).toEqual([]);
  });
});

describe("measureAtFraction", () => {
  it("maps a point along the strip to its measure", () => {
    expect(measureAtFraction(0, 10)).toBe(1);
    expect(measureAtFraction(0.05, 10)).toBe(1);
    expect(measureAtFraction(0.1, 10)).toBe(2);
    expect(measureAtFraction(0.999, 10)).toBe(10);
    expect(measureAtFraction(1, 10)).toBe(10);
  });

  it("clamps out-of-range points and bad counts", () => {
    expect(measureAtFraction(-1, 10)).toBe(1);
    expect(measureAtFraction(2, 10)).toBe(10);
    expect(measureAtFraction(Number.NaN, 10)).toBe(1);
    expect(measureAtFraction(0.5, 0)).toBe(1);
  });
});

describe("stripTitle", () => {
  it("summarises how much and where the track plays", () => {
    const info = track({ filled_measures: 6, fill_ratio: 0.3, occupancy: [[1, 4], [7, 7], [9, 9]] });
    expect(stripTitle(info, 20)).toBe("Plays 30 % of the song (6/20 bars): bars 1–4, 7, 9");
  });

  it("handles silent tracks and an unknown measure count", () => {
    expect(stripTitle(track({ filled_measures: 0, fill_ratio: 0, occupancy: [] }), 8)).toBe(
      "Plays no measure",
    );
    expect(stripTitle(track(), 0)).toBe("Plays 100 % of the song: bars 1–10");
  });
});

describe("helpers", () => {
  it("formats ranges", () => {
    expect(formatRanges([])).toBe("");
    expect(formatRanges([[3, 3], [5, 8]])).toBe("3, 5–8");
  });

  it("tells empty tracks", () => {
    expect(isEmptyTrack(track({ filled_measures: 0 }))).toBe(true);
    expect(isEmptyTrack(track())).toBe(false);
  });

  it("finds a track's info by index", () => {
    const infos = [track({ index: 0, name: "A" }), track({ index: 2, name: "C" })];
    expect(infoForTrack(infos, 2)?.name).toBe("C");
    expect(infoForTrack(infos, 1)).toBeUndefined();
  });
});

describe("playing styles", () => {
  const style = (overrides: Partial<PlayingStyle> = {}): PlayingStyle => ({
    single: 0.6,
    chords: 0.3,
    arpeggios: 0.05,
    thumb_bass: 0.5,
    ...overrides,
  });

  it("clamps the threshold, defaulting what can't be read", () => {
    expect(clampStyleThreshold(25)).toBe(25);
    expect(clampStyleThreshold("12.6")).toBe(13);
    expect(clampStyleThreshold("0")).toBe(1);
    expect(clampStyleThreshold(400)).toBe(100);
    expect(clampStyleThreshold("lots")).toBe(DEFAULT_STYLE_THRESHOLD_PCT);
    expect(clampStyleThreshold(null)).toBe(DEFAULT_STYLE_THRESHOLD_PCT);
    expect(clampStyleThreshold("")).toBe(DEFAULT_STYLE_THRESHOLD_PCT);
  });

  it("shows the styles reaching the threshold, with their share", () => {
    const icons = styleIcons(style(), 10);
    expect(icons.map((icon) => icon.kind)).toEqual(["single", "chord", "thumb"]);
    expect(icons[1].title).toBe("Chords · 30 % of the beats");
    expect(icons[2].title).toBe("Thumb bass · 50 % of the bars");
    expect(styleIcons(style(), 5).map((icon) => icon.kind)).toContain("arpeggio");
    expect(styleIcons(style(), 55).map((icon) => icon.kind)).toEqual(["single"]);
    expect(styleIcons(null, 10)).toEqual([]);
    expect(styleIcons(undefined, 10)).toEqual([]);
  });

  it("adds them after a track's content icons", () => {
    const info = track({ has_chords: true, style: style({ thumb_bass: 0 }) });
    expect(trackIconsWithStyle(info, 10).map((icon) => icon.kind)).toEqual(["chords", "tab", "single", "chord"]);
    expect(trackIconsWithStyle(track(), 10).map((icon) => icon.kind)).toEqual(["tab"]);
    expect(trackIcons(info).find((icon) => icon.kind === "chords")?.title).toBe("Chord symbols");
  });

  it("merges a file's tracks, naming who plays each style", () => {
    const icons = fileStyleIcons(
      [
        { index: 0, name: "Rhythm", style: style({ single: 0.1, chords: 0.62 }) },
        { index: 1, name: "", style: style({ chords: 0.15, thumb_bass: 0 }) },
        { index: 2, name: "Pad", style: null },
      ],
      10,
    );
    expect(icons.map((icon) => icon.kind)).toEqual(["single", "chord", "thumb"]);
    expect(icons[1].title).toBe("Chords: Rhythm 62 %, Track 2 15 %");
    expect(icons[2].title).toBe("Thumb bass: Rhythm 50 %");
    expect(fileStyleIcons([], 10)).toEqual([]);
  });
});

describe("tracksShownOnOpen", () => {
  it("keeps every track when the setting is off", () => {
    expect(tracksShownOnOpen([false, true, false], false)).toBeNull();
  });

  it("shows the other tracks in file order when it is on", () => {
    expect(tracksShownOnOpen([false, true, false, true], true)).toEqual([0, 2]);
  });

  it("keeps every track when there is no percussion track", () => {
    expect(tracksShownOnOpen([false, false], true)).toBeNull();
  });

  it("keeps every track when all of them are percussion", () => {
    expect(tracksShownOnOpen([true, true], true)).toBeNull();
  });

  it("keeps a score without tracks as it is", () => {
    expect(tracksShownOnOpen([], true)).toBeNull();
  });
});
