import { describe, expect, it } from "vitest";

import {
  type AlbumBrief,
  type SongCandidate,
  type UnsureRow,
  albumChoices,
  albumLabel,
  artistFacts,
  candidatesQuery,
  confidenceLabel,
  reviewCountLabel,
  scopeLabel,
  songFacts,
  unsureFileLine,
  unsureMatchLine,
} from "./correct";
import { countryFlag } from "./musicbrainz";
import { formatCount } from "./search";

const innuendo: AlbumBrief = { mbid: "a1", title: "Innuendo", type: "Album", year: 1991 };
const greatest: AlbumBrief = { mbid: "a2", title: "The Greatest 3", type: "Album", year: 1999 };
const single: AlbumBrief = { mbid: "a3", title: "Innuendo", type: "Single", year: null };

function song(overrides: Partial<SongCandidate> = {}): SongCandidate {
  return {
    mbid: "s1",
    title: "Innuendo",
    artist_mbid: "q",
    artist: "Queen",
    year: 1991,
    length_ms: 392_000,
    album: innuendo,
    albums: [innuendo, greatest],
    confidence: 90,
    current: false,
    searched: true,
    ...overrides,
  };
}

const file = { path: "/music/queen/innuendo.gp5", artist: "Queen", title: "Innuendo", album: null };

describe("candidatesQuery", () => {
  it("sends the file, and what to search only when it differs", () => {
    expect(candidatesQuery(file, null, false)).toBe("path=%2Fmusic%2Fqueen%2Finnuendo.gp5&artist=Queen&title=Innuendo");
    expect(candidatesQuery(file, { artist: " Queen ", title: "Innuendo" }, true)).toBe(
      "path=%2Fmusic%2Fqueen%2Finnuendo.gp5&artist=Queen&title=Innuendo&remote=true",
    );
    expect(candidatesQuery(file, { artist: "Queen", title: "Headlong" }, true)).toContain(
      "search_artist=Queen&search_title=Headlong&remote=true",
    );
    expect(candidatesQuery({ path: "/a.gp5" }, null, false)).toBe("path=%2Fa.gp5");
  });
});

describe("labels", () => {
  it("names albums, songs and the confidence", () => {
    expect(albumLabel(innuendo)).toBe("Innuendo (1991)");
    expect(albumLabel(single)).toBe("Innuendo · Single");
    expect(songFacts(song())).toBe("Queen · Innuendo (1991) · 6:32");
    expect(songFacts(song({ album: null, length_ms: null }))).toBe("Queen · 1991");
    expect(confidenceLabel(89.6)).toBe("90 %");
    expect(confidenceLabel(120)).toBe("100 %");
  });

  it("says who a choice is for", () => {
    expect(scopeLabel(0)).toBe("Applies to this file.");
    expect(scopeLabel(1)).toBe("Applies to this file and 1 other file with the same artist and title.");
    expect(scopeLabel(1200)).toBe(`Applies to this file and ${formatCount(1200)} other files with the same artist and title.`);
  });

  it("describes an artist", () => {
    const queen = { mbid: "q", name: "Queen", type: "Group", country: "GB", area: "United Kingdom", albums: 12 };
    expect(artistFacts(queen, countryFlag)).toBe("Group · 🇬🇧 United Kingdom · 12 albums");
    expect(artistFacts({ ...queen, type: null, country: null, area: null, albums: 1 }, countryFlag)).toBe("1 album");
    expect(artistFacts({ ...queen, albums: 0 }, countryFlag)).toBe("Group · 🇬🇧 United Kingdom");
  });
});

describe("albumChoices", () => {
  it("puts the song's albums first, each once", () => {
    const artistAlbums = [greatest, single, { mbid: "a4", title: "Made in Heaven", type: "Album", year: 1995 }];
    expect(albumChoices(song(), artistAlbums).map((album) => album.mbid)).toEqual(["a1", "a2", "a3", "a4"]);
    expect(albumChoices(song({ album: null, albums: [] }), [])).toEqual([]);
  });
});

describe("review rows", () => {
  const row: UnsureRow = {
    file: { path: "/music/queen/people.gp3", artist: "Queen", title: "All God´s People" },
    file_title: "All God´s People",
    confidence: 55,
    artist: "Queen",
    album: "Innuendo",
    song: "All God’s People",
    year: 1991,
  };

  it("says what it was matched to, and where the file is", () => {
    expect(unsureMatchLine(row)).toBe("All God’s People — Queen · Innuendo (1991)");
    expect(unsureMatchLine({ ...row, song: null, album: null })).toBe("Queen · 1991");
    expect(unsureMatchLine({ ...row, song: null, artist: null, album: null, year: null })).toBe("Unknown");
    expect(unsureFileLine(row)).toBe("Queen · /music/queen");
    expect(unsureFileLine({ ...row, file: { path: "/top.gp5" } })).toBe("/");
  });

  it("counts them", () => {
    expect(reviewCountLabel(0)).toBe("");
    expect(reviewCountLabel(1)).toBe("1 unsure match to review");
    expect(reviewCountLabel(3)).toBe("3 unsure matches to review");
  });
});
