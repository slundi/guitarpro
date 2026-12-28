import { describe, expect, it } from "vitest";

import { abcUrl, lickAbcUrl, lossSummary, pastedFileName } from "./abc";

describe("lossSummary", () => {
  it("names each loss with its count", () => {
    const losses = [{ name: "tab", count: 2 }, { name: "bend", count: 1 }];
    expect(lossSummary(losses)).toBe("Tablature × 2, Bends × 1");
  });

  it("keeps a name it doesn't know, and is empty without losses", () => {
    expect(lossSummary([{ name: "something new", count: 1 }])).toBe("something new × 1");
    expect(lossSummary([])).toBe("");
  });
});

describe("links", () => {
  it("asks for one track or all of them", () => {
    expect(abcUrl("id", null)).toBe("/api/score/id/abc");
    expect(abcUrl("id", 0)).toBe("/api/score/id/abc?track=0");
    expect(lickAbcUrl(7)).toBe("/api/licks/abc?id=7");
  });
});

describe("pastedFileName", () => {
  it("takes the first title, without its comment", () => {
    expect(pastedFileName("X:1\nT: The/Reel % note\nT:Other\nK:D\n")).toBe("The Reel.abc");
  });

  it("has a name without a title", () => {
    expect(pastedFileName("X:1\nK:D\nD")).toBe("pasted.abc");
  });
});
