import { describe, expect, it } from "vitest";

import {
  type FileDetails,
  type MusicBrainzStatus,
  countryFlag,
  crawlerActive,
  detailsView,
  formatCrawler,
  formatLength,
  formatMusicBrainzStatus,
  lookupPending,
  shownLinks,
} from "./musicbrainz";
import { formatCount, formatTimestamp } from "./search";

function status(overrides: Partial<MusicBrainzStatus> = {}): MusicBrainzStatus {
  return {
    enabled: true,
    artists: 0,
    albums: 0,
    songs: 0,
    files_matched: 0,
    unsure: 0,
    queued: 0,
    dump: null,
    crawler: { busy: false, current: null, done: 0, last_error: null, library_queued: 0, requests: 0 },
    ...overrides,
  };
}

describe("formatMusicBrainzStatus", () => {
  it("says when it's off or empty", () => {
    expect(formatMusicBrainzStatus(status({ enabled: false, artists: 3 }))).toBe(
      "Disabled on this server (--no-musicbrainz)",
    );
    expect(formatMusicBrainzStatus(status())).toBe("Nothing looked up yet");
  });

  it("counts what is there, the unsure matches and the queue", () => {
    expect(
      formatMusicBrainzStatus(status({ artists: 1, albums: 2, songs: 1234, files_matched: 80, unsure: 5, queued: 3 })),
    ).toBe(`1 artist · 2 albums · ${formatCount(1234)} songs · 80 files matched (5 unsure) · 3 queued · no dump imported`);
    expect(formatMusicBrainzStatus(status({ artists: 1, files_matched: 1 }))).toBe(
      "1 artist · 0 albums · 0 songs · 1 file matched · no dump imported",
    );
  });

  it("names the dump imported and when", () => {
    const importedAt = new Date(2026, 11, 5, 10, 30).getTime();
    expect(formatMusicBrainzStatus(status({ dump: { folder: "20261202-001001", imported_at: importedAt } }))).toBe(
      `0 artists · 0 albums · 0 songs · 0 files matched · dump 20261202-001001, imported ${formatTimestamp(importedAt / 1000)}`,
    );
    expect(formatMusicBrainzStatus(status({ dump: { folder: "20261202-001001", imported_at: null } }))).toContain(
      "dump 20261202-001001",
    );
  });
});

describe("formatCrawler", () => {
  it("says it's idle, off, or what it works on", () => {
    expect(formatCrawler(status())).toBe("Idle");
    expect(formatCrawler(status({ enabled: false }))).toBe("");
    const working = status({
      queued: 1234,
      crawler: { busy: true, current: "/music/queen/Innuendo.gp5", done: 56, last_error: null, library_queued: 1200, requests: 1 },
    });
    expect(formatCrawler(working)).toBe(
      `Looking up Innuendo.gp5 · ${formatCount(1234)} queued (${formatCount(1200)} of the library) · 56 done · 1 request`,
    );
    expect(crawlerActive(working)).toBe(true);
    expect(crawlerActive(status())).toBe(false);
    expect(crawlerActive(status({ enabled: false, queued: 3 }))).toBe(false);
  });

  it("shows the last error", () => {
    const failing = status({
      queued: 2,
      crawler: { busy: false, current: null, done: 0, last_error: "MusicBrainz is busy (503, 6 tries)", library_queued: 0, requests: 6 },
    });
    expect(formatCrawler(failing)).toBe("Waiting · 2 queued · 6 requests — last error: MusicBrainz is busy (503, 6 tries)");
  });
});

describe("score details", () => {
  const matched: FileDetails = {
    state: "matched",
    confidence: 100,
    unsure: false,
    chosen_by_hand: false,
    artist: {
      mbid: "0383dadf-2a4e-4d10-a46a-e9e041da8eb3",
      name: "Queen",
      type: "Group",
      country: "GB",
      area: "United Kingdom",
      genres: ["rock", "glam rock"],
      links: [
        { type: "discogs", url: "https://www.discogs.com/artist/81013" },
        { type: "BBC Music page", url: "https://www.bbc.co.uk/music/artists/x" },
        { type: "official homepage", url: "https://www.queenonline.com/" },
        { type: "wikidata", url: "javascript:alert(1)" },
      ],
    },
    album: { mbid: "daf57856-a734-3441-b0fd-26aa5f28ca64", title: "Innuendo", type: "Album", year: 1991, genres: ["art rock"], links: [] },
    song: { mbid: "2cb525eb", title: "All God’s People", year: 1991, length_ms: 235_000, genres: [] },
  };

  it("lays out the artist, album and song", () => {
    const view = detailsView(matched);
    expect(view.cover).toBe("/api/musicbrainz/cover/daf57856-a734-3441-b0fd-26aa5f28ca64");
    expect(view.notice).toBeNull();
    expect(view.sections.map((section) => [section.heading, section.title, section.facts])).toEqual([
      ["Artist", "Queen", ["Group", "🇬🇧 United Kingdom"]],
      ["Album", "Innuendo", ["Album", "1991"]],
      ["Song", "All God’s People", ["First released 1991", "3:55"]],
    ]);
    // Known links only, homepage first; never a non-http one.
    expect(view.sections[0].links).toEqual([
      { label: "Homepage", url: "https://www.queenonline.com/" },
      { label: "Discogs", url: "https://www.discogs.com/artist/81013" },
    ]);
  });

  it("gives a song without genres its album's, else its artist's", () => {
    expect(detailsView(matched).sections[2]).toMatchObject({ genres: ["art rock"], genresFrom: "album" });
    const noAlbumGenres = { ...matched, album: { ...matched.album!, genres: [] } };
    expect(detailsView(noAlbumGenres).sections[2]).toMatchObject({ genres: ["rock", "glam rock"], genresFrom: "artist" });
    const own = { ...matched, song: { ...matched.song!, genres: ["piano rock"] } };
    expect(detailsView(own).sections[2]).toMatchObject({ genres: ["piano rock"], genresFrom: null });
  });

  it("says where the lookup is otherwise", () => {
    const pending = (state: FileDetails["state"]): FileDetails => ({ ...matched, state, artist: null, album: null, song: null });
    expect(detailsView(pending("queued")).notice).toMatch("Waiting");
    expect(detailsView(pending("looking")).notice).toMatch("Looking up");
    expect(detailsView(pending("none")).notice).toBe("Not found on MusicBrainz");
    expect(detailsView(pending("off")).notice).toBeNull();
    expect(lookupPending(pending("queued"))).toBe(true);
    expect(lookupPending(pending("looking"))).toBe(true);
    expect(lookupPending(matched)).toBe(false);
  });

  it("formats flags and lengths", () => {
    expect(countryFlag("FR")).toBe("🇫🇷");
    expect(countryFlag("XW")).toBe("");
    expect(countryFlag("gb")).toBe("");
    expect(countryFlag(null)).toBe("");
    expect(formatLength(392_000)).toBe("6:32");
    expect(formatLength(61_499)).toBe("1:01");
    expect(formatLength(null)).toBe("");
    expect(shownLinks([])).toEqual([]);
  });
});
