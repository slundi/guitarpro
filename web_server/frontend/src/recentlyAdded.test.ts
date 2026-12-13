import { describe, expect, it } from "vitest";

import { type DayLabels, dayKey, groupByDay, mergedNewCount, recentlyAddedQuery } from "./recentlyAdded";

const labels: DayLabels = {
  today: "Today",
  yesterday: "Yesterday",
  undated: "Undated",
  day: (date) => `on ${dayKey(date)}`,
};

/** Seconds since the Unix epoch of a local time. */
function at(year: number, month: number, day: number, hour = 12): number {
  return new Date(year, month - 1, day, hour).getTime() / 1000;
}

describe("recently added", () => {
  it("asks for every file, newest first", () => {
    expect(recentlyAddedQuery()).toBe("sort=added&limit=100");
    expect(recentlyAddedQuery(5)).toBe("sort=added&limit=5");
  });

  it("puts the files under their day, today and yesterday by name", () => {
    const now = new Date(2026, 11, 13, 9);
    const files = [
      { name: "a", added_at: at(2026, 12, 13, 8) },
      { name: "b", added_at: at(2026, 12, 13, 0) },
      { name: "c", added_at: at(2026, 12, 12, 23) },
      { name: "d", added_at: at(2026, 12, 1) },
      { name: "e", added_at: at(2025, 12, 1) },
      { name: "f", added_at: null },
      { name: "g" },
    ];
    const groups = groupByDay(files, now, labels);
    expect(groups.map((group) => [group.key, group.label, group.items.map((file) => file.name).join("")])).toEqual([
      ["2026-12-13", "Today", "ab"],
      ["2026-12-12", "Yesterday", "c"],
      ["2026-12-01", "on 2026-12-01", "d"],
      ["2025-12-01", "on 2025-12-01", "e"],
      ["", "Undated", "fg"],
    ]);
  });

  it("knows yesterday across a month and a year", () => {
    const groups = groupByDay([{ added_at: at(2026, 12, 31, 22) }], new Date(2027, 0, 1, 1), labels);
    expect(groups[0]?.label).toBe("Yesterday");
    expect(groupByDay([], new Date(), labels)).toEqual([]);
  });

  it("adds up the new scores of a toast still shown", () => {
    expect(mergedNewCount(null, 3)).toBe(3);
    expect(mergedNewCount(3, 2)).toBe(5);
  });
});
