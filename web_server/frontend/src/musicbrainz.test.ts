import { describe, expect, it } from "vitest";

import { type MusicBrainzStatus, crawlerActive, formatCrawler, formatMusicBrainzStatus } from "./musicbrainz";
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
