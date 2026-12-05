import { describe, expect, it } from "vitest";

import { chunkGroups, groupItems, groupKey, groupLabel, parseGroupBy } from "./grouping";

const song = (artist: string | null, album: string | null, year: number | null, title = "") => ({
  artist,
  album,
  year,
  title,
});

describe("grouping", () => {
  it("reads the saved choice, none by default", () => {
    expect(parseGroupBy("album")).toBe("album");
    expect(parseGroupBy("decade")).toBe("none");
    expect(parseGroupBy(null)).toBe("none");
  });

  it("keys groups as the server does", () => {
    const one = song("Metallica", "…And Justice for All", 1988);
    expect(groupKey(one, "artist")).toBe("Metallica");
    expect(groupKey(one, "album")).toBe("Metallica\u001f…And Justice for All");
    expect(groupKey(one, "year")).toBe("1988");
    expect(groupKey(song(null, null, null), "album")).toBe("\u001f");
    expect(groupKey(song(null, null, null), "year")).toBe("");
  });

  it("labels groups, unknown ones too", () => {
    expect(groupLabel(song("Queen", "Innuendo", 1991), "album")).toBe("Queen — Innuendo");
    expect(groupLabel(song(" ", null, null), "album")).toBe("Unknown artist — Unknown album");
    expect(groupLabel(song("Queen", null, null), "artist")).toBe("Queen");
    expect(groupLabel(song("Queen", null, null), "year")).toBe("Unknown year");
  });

  it("chunks consecutive items of one group", () => {
    const items = [song("A", null, null, "1"), song("A", null, null, "2"), song("B", null, null, "3"), song("A", null, null, "4")];
    expect(chunkGroups(items, "artist").map((group) => [group.label, group.items.length])).toEqual([
      ["A", 2],
      ["B", 1],
      ["A", 1],
    ]);
  });

  it("sorts artists A→Z, albums inside, the unknown last, keeping the order within", () => {
    const items = [
      song("metallica", "Ride", null, "first"),
      song(null, null, null, "nobody"),
      song("Beyoncé", "B'Day", null, "halo"),
      song("Metallica", "Load", null, "second"),
      song("Metallica", "Ride", null, "third"),
    ];
    const byAlbum = groupItems(items, "album");
    expect(byAlbum.map((group) => group.label)).toEqual([
      "Beyoncé — B'Day",
      "Metallica — Load",
      "metallica — Ride",
      "Metallica — Ride",
      "Unknown artist — Unknown album",
    ]);
    // "metallica" and "Metallica" are one artist when sorting, two groups by key.
    expect(groupItems(items, "artist").map((group) => group.items.map((item) => item.title))).toEqual([
      ["halo"],
      ["first"],
      ["second", "third"],
      ["nobody"],
    ]);
  });

  it("sorts years newest first, unknown last", () => {
    const items = [song("A", null, 1986), song("B", null, null), song("C", null, 2008), song("D", null, 1986)];
    expect(groupItems(items, "year").map((group) => [group.label, group.items.length])).toEqual([
      ["2008", 1],
      ["1986", 2],
      ["Unknown year", 1],
    ]);
  });

  it("groups by the MusicBrainz names when matched", () => {
    const filed = { ...song("GNR", "Use Your Illusion 1", 1991), mb_artist: "Guns N’ Roses", mb_album: "Use Your Illusion I" };
    const other = song("Guns n Roses", null, null);
    const artistOnly = { ...song("guns", "Live", null), mb_artist: "Guns N’ Roses", mb_album: null };
    expect(groupKey(filed, "artist")).toBe("Guns N’ Roses");
    expect(groupKey(filed, "album")).toBe("Guns N’ Roses\u001fUse Your Illusion I");
    expect(groupKey(artistOnly, "album")).toBe("Guns N’ Roses\u001fLive");
    expect(groupLabel(filed, "album")).toBe("Guns N’ Roses — Use Your Illusion I");
    const groups = groupItems([other, filed, artistOnly], "artist");
    expect(groups.map((group) => [group.label, group.items.length])).toEqual([
      ["Guns n Roses", 1],
      ["Guns N’ Roses", 2],
    ]);
  });

  it("is one plain group without grouping", () => {
    const items = [song("B", null, null), song("A", null, null)];
    expect(groupItems(items, "none")).toEqual([{ key: "", label: "", items }]);
  });
});
