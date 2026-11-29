import { describe, expect, it } from "vitest";

import {
  type FavoriteView,
  candidateLabel,
  fileName,
  findBlocker,
  formatSimilarity,
  savedSubtitle,
  savedTitle,
  scoreStar,
  sectionCount,
  starLook,
  withFavorite,
} from "./favorites";

function favorite(overrides: Partial<FavoriteView> = {}): FavoriteView {
  return {
    path: "/music/metallica/one.gp5",
    title: "One",
    artist: "Metallica",
    added_at: 1,
    exists: true,
    can_find: true,
    ...overrides,
  };
}

describe("titles", () => {
  it("falls back to the file name", () => {
    expect(savedTitle(favorite())).toBe("One");
    expect(savedTitle(favorite({ title: " " }))).toBe("one.gp5");
    expect(fileName("/a/b/c.gp")).toBe("c.gp");
    expect(fileName("plain.gp5")).toBe("plain.gp5");
  });

  it("shows the artist and the folder", () => {
    expect(savedSubtitle(favorite())).toBe("Metallica · /music/metallica");
    expect(savedSubtitle(favorite({ artist: null, path: "/top.gp5" }))).toBe("/");
    expect(savedSubtitle(favorite({ artist: "  " }))).toBe("/music/metallica");
  });
});

describe("Find", () => {
  it("formats similarity", () => {
    expect(formatSimilarity(1)).toBe("100 % · same notes");
    expect(formatSimilarity(0.923)).toBe("92 %");
    expect(formatSimilarity(-1)).toBe("0 %");
  });

  it("labels candidates", () => {
    expect(candidateLabel({ path: "/m/x.gp5", title: "", artist: null, similarity: 0.9 })).toBe("x.gp5 — 90 %");
  });

  it("tells why Find can't run", () => {
    expect(findBlocker(favorite())).toBe("The file is where it was");
    expect(findBlocker(favorite({ exists: false }))).toBeNull();
    expect(findBlocker(favorite({ exists: false, can_find: false }))).toMatch(/library index/);
  });
});

describe("stars", () => {
  it("looks filled for a favorite", () => {
    expect(starLook(true)).toEqual({ glyph: "★", label: "Remove from favorites", pressed: true });
    expect(starLook(false)).toEqual({ glyph: "☆", label: "Add to favorites", pressed: false });
  });

  it("is disabled for an upload", () => {
    expect(scoreStar(null, false)).toMatchObject({ disabled: true, glyph: "☆" });
    expect(scoreStar("/m/a.gp5", true)).toMatchObject({ disabled: false, glyph: "★", pressed: true });
  });

  it("updates the set without touching the original", () => {
    const original = new Set(["/a"]);
    const added = withFavorite(original, "/b", true);
    expect([...added].sort()).toEqual(["/a", "/b"]);
    expect([...withFavorite(added, "/a", false)]).toEqual(["/b"]);
    expect([...original]).toEqual(["/a"]);
  });

  it("counts sections", () => {
    expect(sectionCount(0)).toBe("");
    expect(sectionCount(3)).toBe("(3)");
  });
});
