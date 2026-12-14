import { describe, expect, it } from "vitest";

import {
  albumGroupKey,
  artistGroupKey,
  chunkGroups,
  fold,
  groupItems,
  groupKey,
  groupLabel,
  mostWritten,
  namedLabel,
  parseGroupBy,
} from "./grouping";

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
    expect(parseGroupBy("tag:12")).toBe("tag:12");
    expect(parseGroupBy("tag:mood")).toBe("none");
  });

  it("names a tag's group by the tag, and leaves the others' name open", () => {
    const hits = [{ ...song("A", null, null), group: "7" }, { ...song("B", null, null), group: "" }];
    const groups = chunkGroups(hits, "tag:3", new Map([["7", "calm"], ["", ""]]));
    expect(groups.map((group) => [group.key, group.label])).toEqual([["7", "calm"], ["", ""]]);
  });

  it("keys every spelling of a name alike, as the server does", () => {
    expect(fold("MÖTLEY Crüe")).toBe("motley crue");
    expect(artistGroupKey("The Iron Maiden")).toBe("ironmaiden");
    expect(artistGroupKey("iron maiden")).toBe("ironmaiden");
    expect(artistGroupKey("Beatles, The")).toBe("beatles");
    expect(artistGroupKey("Simon & Garfunkel")).toBe("simonandgarfunkel");
    expect(artistGroupKey("!!!")).toBe("!!!");
    expect(artistGroupKey("  ")).toBeNull();
    expect(artistGroupKey(null)).toBeNull();
    expect(albumGroupKey(" Piece  Of\tMind ")).toBe("piece of mind");
    expect(albumGroupKey("Alive (Live)")).toBe("alive (live)");
    expect(albumGroupKey("")).toBeNull();
  });

  it("keys groups as the server does, its own key first", () => {
    const one = song("Metallica", "…And Justice for All", 1988);
    expect(groupKey(one, "artist")).toBe("metallica");
    expect(groupKey(one, "album")).toBe("metallica\u001f...and justice for all");
    expect(groupKey(one, "year")).toBe("1988");
    expect(groupKey(song(null, null, null), "album")).toBe("\u001f");
    expect(groupKey(song(null, null, null), "year")).toBe("");
    expect(groupKey({ ...one, group: "from-the-server" }, "artist")).toBe("from-the-server");
  });

  it("labels groups, unknown ones too", () => {
    expect(groupLabel(song("Queen", "Innuendo", 1991), "album")).toBe("Queen — Innuendo");
    expect(groupLabel(song(" ", null, null), "album")).toBe("Unknown artist — Unknown album");
    expect(groupLabel(song("Queen", null, null), "artist")).toBe("Queen");
    expect(groupLabel(song("Queen", null, null), "year")).toBe("Unknown year");
    expect(namedLabel("Queen\u001fInnuendo", "album")).toBe("Queen — Innuendo");
    expect(namedLabel("\u001f", "album")).toBe("Unknown artist — Unknown album");
    expect(namedLabel("Queen", "artist")).toBe("Queen");
    expect(namedLabel("", "year")).toBe("Unknown year");
  });

  it("picks the most written name, mixed case first on a tie", () => {
    expect(mostWritten(["iron maiden", "Iron Maiden", "Iron Maiden", "Iron maiden"])).toBe("Iron Maiden");
    expect(mostWritten(["BEATLES", "beatles", "Beatles"])).toBe("Beatles");
    expect(mostWritten([null, " ", undefined])).toBeNull();
  });

  it("chunks consecutive items of one group, named by the server when it says", () => {
    const items = [song("A", null, null, "1"), song("a", null, null, "2"), song("B", null, null, "3"), song("A", null, null, "4")];
    expect(chunkGroups(items, "artist").map((group) => [group.label, group.items.length])).toEqual([
      ["A", 2],
      ["B", 1],
      ["A", 1],
    ]);
    const names = new Map([["a", "A (most written)"]]);
    expect(chunkGroups(items, "artist", names)[0].label).toBe("A (most written)");
  });

  it("sorts artists by key, albums inside, the unknown last, keeping the order within", () => {
    const items = [
      song("metallica", "Ride", null, "first"),
      song(null, null, null, "nobody"),
      song("Beyoncé", "B'Day", null, "halo"),
      song("Metallica", "Load", null, "second"),
      song("Metallica", "ride", null, "third"),
      song("The Metallica", "Load", null, "fourth"),
    ];
    const byAlbum = groupItems(items, "album");
    expect(byAlbum.map((group) => [group.label, group.items.length])).toEqual([
      ["Beyoncé — B'Day", 1],
      ["Metallica — Load", 2],
      // "metallica" and "Metallica" tie: mixed case; "Ride" and "ride" too.
      ["Metallica — Ride", 2],
      ["Unknown artist — Unknown album", 1],
    ]);
    // Every spelling of Metallica is one group.
    expect(groupItems(items, "artist").map((group) => [group.label, group.items.map((item) => item.title)])).toEqual([
      ["Beyoncé", ["halo"]],
      ["Metallica", ["first", "second", "third", "fourth"]],
      ["Unknown artist", ["nobody"]],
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
    expect(groupKey(filed, "artist")).toBe("gunsnroses");
    expect(groupKey(filed, "album")).toBe("gunsnroses\u001fuse your illusion i");
    expect(groupKey(artistOnly, "album")).toBe("gunsnroses\u001flive");
    expect(groupLabel(filed, "album")).toBe("Guns N’ Roses — Use Your Illusion I");
    // "Guns n Roses" as written meets the MusicBrainz name.
    const groups = groupItems([other, filed, artistOnly], "artist");
    expect(groups.map((group) => [group.label, group.items.length])).toEqual([["Guns N’ Roses", 3]]);
  });

  it("is one plain group without grouping", () => {
    const items = [song("B", null, null), song("A", null, null)];
    expect(groupItems(items, "none")).toEqual([{ key: "", label: "", items }]);
  });
});
