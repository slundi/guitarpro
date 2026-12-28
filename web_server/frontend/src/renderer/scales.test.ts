import { describe, expect, it } from "vitest";

import { outsideColorFrom, parseScaleDiagrams, shownScales } from "./scales";

const mark = { track: 0, first: 0, last: 3, name: "B minor", root: 11, intervals: [0, 2, 3, 5, 7, 8, 10] };

describe("shownScales", () => {
  it("takes the transposition off the roots and keeps the names", () => {
    const style = { diagrams: "once", outside: true, outsideColor: "#010203" } as const;
    const shown = shownScales([mark], 2, style);
    expect(shown).toEqual({ diagrams: "once", outside: "#010203", marks: [{ ...mark, root: 9 }] });
    expect(shownScales([{ ...mark, root: 1 }], 3, style).marks[0].root).toBe(10);
    expect(shownScales([mark], -2, style).marks[0].root).toBe(1);
  });

  it("marks no note unless asked", () => {
    const style = { diagrams: "off", outside: false, outsideColor: "#010203" } as const;
    expect(shownScales([mark], 0, style).outside).toBeNull();
  });
});

describe("scale settings", () => {
  it("reads only known values", () => {
    expect(parseScaleDiagrams("changes")).toBe("changes");
    expect(parseScaleDiagrams("twice")).toBe("off");
    expect(parseScaleDiagrams(null)).toBe("off");
    expect(outsideColorFrom("#AABBCC")).toBe("#aabbcc");
    expect(outsideColorFrom("red")).toBeUndefined();
    expect(outsideColorFrom(3)).toBeUndefined();
  });
});
