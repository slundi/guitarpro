import { describe, expect, it } from "vitest";

import {
  type EffortDrivers,
  type TrackEffort,
  EFFORT_LEVELS,
  barEffortIndex,
  barEffortLabel,
  effortBadge,
  effortColorVar,
  effortDriverLines,
  effortFilterLabel,
  effortLevelName,
  effortTitle,
  formatEffortValue,
  hitEffortBadges,
  isEffortLevel,
  parseEffortLevel,
} from "./effort";

const DRIVERS: EffortDrivers = {
  widest_span_mm: 91.6,
  widest_span_frets: 4,
  shifts_per_minute: 53.6,
  skips_per_minute: 11.4,
  barre_share: 0.204,
  peak_notes_per_second: 12.46,
  impossible_shapes: 0,
};

function effort(extra: Partial<TrackEffort> = {}): TrackEffort {
  return { score: 4.62, level: "hard", bars: 40, hardest_bar: 11, hardest: 7.04, drivers: DRIVERS, ...extra };
}

describe("levels", () => {
  it("parse the server's names, anything else as any", () => {
    for (const level of EFFORT_LEVELS) expect(parseEffortLevel(level)).toBe(level);
    expect(parseEffortLevel("insane")).toBe("");
    expect(parseEffortLevel(3)).toBe("");
    expect(parseEffortLevel(null)).toBe("");
    expect(isEffortLevel("very_hard")).toBe(true);
    expect(isEffortLevel("Very hard")).toBe(false);
  });

  it("are named, and offered as an upper bound", () => {
    expect(EFFORT_LEVELS.map(effortLevelName)).toEqual(["Easy", "Medium", "Hard", "Very hard"]);
    expect(effortFilterLabel("medium")).toBe("Effort ≤ medium");
    expect(effortFilterLabel("very_hard")).toBe("Effort: any level");
  });

  it("each have their theme color", () => {
    expect(effortColorVar("easy")).toBe("--effort-easy");
    expect(effortColorVar("very_hard")).toBe("--effort-very-hard");
  });
});

describe("tooltips", () => {
  it("say the level, the hardest bar (1-based) and what drives it", () => {
    expect(effortTitle(effort(), "Lead")).toBe(
      [
        "Lead: Hard (effort 4.6)",
        "Hardest bar: 12 (effort 7.0)",
        "Widest stretch: 4 frets (92 mm)",
        "Hand shifts: 54 per minute",
        "String skips: 11 per minute",
        "Barres: 20 % of the shapes",
        "Busiest bar: 12.5 notes per second",
      ].join("\n"),
    );
  });

  it("count the shapes out of reach when there are some", () => {
    expect(effortDriverLines({ ...DRIVERS, impossible_shapes: 1 })[5]).toBe("1 shape out of reach");
    expect(effortDriverLines({ ...DRIVERS, impossible_shapes: 3 })[5]).toBe("3 shapes out of reach");
    // A share out of bounds is clamped.
    expect(effortDriverLines({ ...DRIVERS, barre_share: 1.7 })[3]).toBe("Barres: 100 % of the shapes");
    // One finger at a time: no stretch to tell.
    expect(effortDriverLines({ ...DRIVERS, widest_span_frets: 0, widest_span_mm: 0 })[0]).toBe("Hand shifts: 54 per minute");
  });

  it("tell a short track has no level, without a hardest bar when none", () => {
    const title = effortTitle(effort({ level: null, bars: 4, hardest_bar: null, score: 0.5 }));
    expect(title.split("\n")[0]).toBe("played on 4 bars only: no level (effort 0.5)");
    expect(title).not.toContain("Hardest bar");
  });

  it("show values with one decimal", () => {
    expect(formatEffortValue(3)).toBe("3.0");
    expect(formatEffortValue(Number.NaN)).toBe("0.0");
  });
});

describe("badges", () => {
  it("only for a track with a level", () => {
    expect(effortBadge(effort())).toMatchObject({ level: "hard", text: "Hard" });
    expect(effortBadge(effort({ level: null }))).toBeNull();
    expect(effortBadge(null)).toBeNull();
    expect(effortBadge(undefined)).toBeNull();
  });

  it("one per rated track of a search row, in track order, named", () => {
    const badges = hitEffortBadges([
      { index: 0, name: "Lead", effort: effort() },
      { index: 1, name: "Vocals", effort: null },
      { index: 2, name: "  ", effort: effort({ level: "easy", score: 1.1 }) },
      { index: 3, name: "Solo", effort: effort({ level: null }) },
      { index: 4, name: "Keys" },
    ]);
    expect(badges.map((badge) => badge.level)).toEqual(["hard", "easy"]);
    expect(badges[0].title.split("\n")[0]).toBe("Lead: Hard (effort 4.6)");
    expect(badges[1].title.split("\n")[0]).toBe("Track 3: Easy (effort 1.1)");
  });
});

describe("bar efforts", () => {
  it("are found by their 1-based bar and labeled", () => {
    const index = barEffortIndex([
      { bar: 1, effort: 1.2, level: "easy" },
      { bar: 5, effort: 6.3, level: "very_hard" },
    ]);
    expect(index.get(5)?.effort).toBe(6.3);
    expect(index.get(2)).toBeUndefined();
    expect(barEffortLabel({ bar: 5, effort: 6.25, level: "very_hard" })).toBe("effort 6.3 (very hard)");
    expect(barEffortIndex(undefined).size).toBe(0);
    expect(barEffortIndex(null).size).toBe(0);
  });
});
