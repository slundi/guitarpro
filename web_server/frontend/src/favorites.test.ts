import { describe, expect, it } from "vitest";

import {
  type FavoriteView,
  candidateLabel,
  fileName,
  findBlocker,
  formatSimilarity,
  savedSubtitle,
  favoriteTrackToShow,
  favoriteTracksLabel,
  withFavoriteTrack,
  savedTitle,
  scoreStar,
  searchSaved,
  sectionCount,
  sortByTitle,
  starLook,
  titleWithoutNumber,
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
    expect(sectionCount(1, 3)).toBe("(1 of 3)");
    expect(sectionCount(0, 3)).toBe("(0 of 3)");
  });
});

describe("searchSaved", () => {
  const all = [
    favorite(),
    favorite({ path: "/music/fr/cendrillon.gp4", title: "Cendrillon", artist: "Téléphone" }),
    favorite({ path: "/music/untitled.gpx", title: "", artist: null }),
  ];
  const found = (query: string): string[] => searchSaved(all, query).map((item) => item.path);

  it("keeps everything for a blank search", () => {
    expect(found("")).toHaveLength(3);
    expect(found("  ")).toHaveLength(3);
  });

  it("finds every word in the title, artist or path, ignoring case and accents", () => {
    expect(found("TELEPHONE")).toEqual(["/music/fr/cendrillon.gp4"]);
    expect(found("one metallica")).toEqual(["/music/metallica/one.gp5"]);
    expect(found("untitled")).toEqual(["/music/untitled.gpx"]);
    expect(found("cendrillon metallica")).toEqual([]);
  });
});

describe("title order", () => {
  it("drops a leading track number, like the library index", () => {
    expect(titleWithoutNumber("01 - One")).toBe("One");
    expect(titleWithoutNumber("7. Fade to Black")).toBe("Fade to Black");
    expect(titleWithoutNumber("12) Battery ")).toBe("Battery");
    expect(titleWithoutNumber("3- Orion")).toBe("Orion");
    expect(titleWithoutNumber("99 Luftballons")).toBe("99 Luftballons");
    expect(titleWithoutNumber("1979")).toBe("1979");
    expect(titleWithoutNumber("1234 - Long")).toBe("1234 - Long");
    expect(titleWithoutNumber("01 - ")).toBe("01 -");
  });

  it("sorts by title ignoring case, accents and numbers, then by artist, then path", () => {
    const items = [
      favorite({ path: "/b/zz.gp5", title: "Zombie", artist: "Cranberries" }),
      favorite({ path: "/b/one.gp5", title: "02 - One", artist: "U2" }),
      favorite({ path: "/a/one.gp5", title: "one", artist: "Metallica" }),
      favorite({ path: "/c/ete.gp5", title: "Été indien", artist: null }),
      favorite({ path: "/z/one.gp5", title: "One", artist: "Metallica" }),
    ];
    expect(sortByTitle(items).map((item) => item.path))
      .toEqual(["/c/ete.gp5", "/a/one.gp5", "/z/one.gp5", "/b/one.gp5", "/b/zz.gp5"]);
    expect(items[0]?.path).toBe("/b/zz.gp5");
  });
});

describe("favorite tracks", () => {
  const names = ["Rhythm", "Lead", "Bass"];

  it("name them in the row", () => {
    expect(savedSubtitle(favorite({ tracks: [{ index: 2, name: "Bass" }] }))).toBe("Metallica · ★ Bass · /music/metallica");
    expect(favoriteTracksLabel([{ index: 0, name: "Rhythm" }, { index: 4, name: " " }])).toBe("★ Rhythm, Track 5");
    expect(favoriteTracksLabel([])).toBe("");
  });

  it("show the first one the score still has", () => {
    expect(favoriteTrackToShow([{ index: 2, name: "Bass" }, { index: 1, name: "Lead" }], names)).toBe(1);
    expect(favoriteTrackToShow([], names)).toBeNull();
    // Reordered: found by name.
    expect(favoriteTrackToShow([{ index: 0, name: "Bass" }], names)).toBe(2);
    // Renamed: its index.
    expect(favoriteTrackToShow([{ index: 1, name: "Solo" }], names)).toBe(1);
    // Gone (fewer tracks now): the next one.
    expect(favoriteTrackToShow([{ index: 7, name: "Keys" }, { index: 9, name: "Bass" }], names)).toBe(2);
    expect(favoriteTrackToShow([{ index: 7, name: "Keys" }], names)).toBeNull();
    expect(favoriteTrackToShow([{ index: 0, name: "" }], names)).toBe(0);
  });

  it("toggle, kept in track order", () => {
    const one = withFavoriteTrack([], 2, " Bass ", true);
    expect(one).toEqual([{ index: 2, name: "Bass" }]);
    const two = withFavoriteTrack(one, 0, "Rhythm", true);
    expect(two.map((track) => track.index)).toEqual([0, 2]);
    expect(withFavoriteTrack(two, 2, "Bass", false)).toEqual([{ index: 0, name: "Rhythm" }]);
  });
});
