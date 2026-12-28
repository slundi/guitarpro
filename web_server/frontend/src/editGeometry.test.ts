import { describe, expect, it } from "vitest";

import { type RowBox, cursorBox, lineAt, lineY, rowAt, rowOrder } from "./editGeometry";

// The boxes alphaTab gave for a score + tab bar at scale 1.
const score: RowBox = { row: { staff: 0, kind: "score", strings: 0 }, box: { x: 0, y: 74, w: 200, h: 36 }, lines: 5 };
const tab: RowBox = { row: { staff: 0, kind: "tab", strings: 6 }, box: { x: 0, y: 181, w: 200, h: 65 }, lines: 6 };

describe("lines", () => {
  it("puts the strings on the tab's lines, the lowest at the bottom", () => {
    expect(lineY(tab, 1)).toBe(246);
    expect(lineY(tab, 6)).toBe(181);
    expect(lineAt(tab, 245)).toBe(1);
    expect(lineAt(tab, 100)).toBe(6);
  });

  it("counts half spaces from a staff's bottom line, past its lines too", () => {
    expect(lineY(score, 0)).toBe(110);
    expect(lineY(score, 8)).toBe(74);
    // The open low E of a guitar, three ledger lines down.
    expect(lineAt(score, 140.9)).toBe(-7);
  });

  it("gives a one-line staff a spacing", () => {
    expect(lineY({ ...score, box: { ...score.box, h: 0 }, lines: 1 }, 2)).toBe(65);
  });
});

it("picks the nearest row", () => {
  expect(rowAt([score, tab], 120)).toBe(score);
  expect(rowAt([score, tab], 170)).toBe(tab);
  expect(rowAt([], 0)).toBeNull();
});

it("centres the cursor on its line", () => {
  const box = cursorBox(tab, 1, 110);
  expect(box.x + box.w / 2).toBeCloseTo(110);
  expect(box.y + box.h / 2).toBeCloseTo(246);
});

it("orders a staff's boxes as alphaTab draws them", () => {
  expect(rowOrder({ slash: false, score: true, numbered: false, tab: true })).toEqual(["score", "tab"]);
  expect(rowOrder({ slash: true, score: false, numbered: false, tab: true })).toEqual([null, "tab"]);
});
