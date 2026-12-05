import { describe, expect, it } from "vitest";

import { artistFilesLabel, emptyControls, filterArtists, findPinned, pinLook, withPinned } from "./artists";
import type { PinnedArtist } from "./search";
import { EMPTY_SEARCH, formatCount, isSearchActive, searchQueryString, suggestQueryString } from "./search";

function pinned(name: string, key = `text:${name.toLowerCase()}`, files: number | null = 3): PinnedArtist {
  return { key, name, mbid: null, added_at: 1, files };
}

describe("pinned artists", () => {
  const artists = [pinned("Beyoncé"), pinned("Metallica", "mb:65f4"), pinned("The Beatles")];

  it("filter by name, accents and case ignored", () => {
    expect(filterArtists(artists, "").map((artist) => artist.name)).toEqual(["Beyoncé", "Metallica", "The Beatles"]);
    expect(filterArtists(artists, "beyonce").map((artist) => artist.name)).toEqual(["Beyoncé"]);
    expect(filterArtists(artists, "BEAT the").map((artist) => artist.name)).toEqual(["The Beatles"]);
    expect(filterArtists(artists, "zz")).toEqual([]);
  });

  it("count their files", () => {
    expect(artistFilesLabel(1)).toBe("1 file");
    expect(artistFilesLabel(0)).toBe("0 files");
    expect(artistFilesLabel(1234)).toBe(`${formatCount(1234)} files`);
    expect(artistFilesLabel(null)).toBe("");
  });

  it("are found by key", () => {
    expect(findPinned(artists, "mb:65f4")?.name).toBe("Metallica");
    expect(findPinned(artists, "mb:gone")).toBeNull();
    expect(findPinned(artists, null)).toBeNull();
  });

  it("toggle", () => {
    expect(pinLook("Queen", false)).toEqual({ label: "Pin Queen to Favorites › Artists", pressed: false });
    expect(pinLook("Queen", true).pressed).toBe(true);
    const keys = withPinned(new Set(["a"]), "b", true);
    expect([...keys]).toEqual(["a", "b"]);
    expect([...withPinned(keys, "a", false)]).toEqual(["b"]);
  });

  it("start the artist view empty, grouped by album", () => {
    const controls = emptyControls("album");
    expect(controls.group).toBe("album");
    expect(controls.q).toBe("");
    expect(controls.tempo_min).toBeNull();
  });
});

describe("artist searches", () => {
  it("send the artist's key, active even with nothing typed", () => {
    const state = { ...EMPTY_SEARCH, artist_ref: "mb:65f4", q: "one" };
    expect(searchQueryString(state)).toBe("q=one&artist_ref=mb%3A65f4&limit=50");
    expect(isSearchActive({ ...EMPTY_SEARCH, artist_ref: "text:queen" })).toBe(true);
  });

  it("suggest the artist's albums only", () => {
    const state = { ...EMPTY_SEARCH, artist_ref: "mb:65f4" };
    expect(suggestQueryString("album", "ma", state)).toBe("field=album&q=ma&artist_ref=mb%3A65f4&limit=20");
    expect(suggestQueryString("artist", "ma", state)).toBe("field=artist&q=ma&limit=20");
  });
});
