import { describe, expect, it } from "vitest";

import {
  type ClusterRelation,
  type DuplicateCopy,
  type DuplicateGroup,
  type NotationCluster,
  baseName,
  clusterHeading,
  clusterLabel,
  copyCredits,
  copyFlags,
  copyFormat,
  duplicatesUrl,
  formatSize,
  groupSummary,
  moreText,
  notHashedText,
  notesLine,
  parentDir,
  relationText,
  shortFolder,
  thresholdText,
  totalText,
} from "./duplicates";

const copy = (name: string, extra: Partial<DuplicateCopy> = {}): DuplicateCopy => ({
  path: `/music/${name}`,
  name,
  format: "gp5",
  size: 12_345,
  title: "Imperial March",
  artist: "John Williams",
  author: null,
  tab_writer: null,
  notes_text: null,
  same_bytes_as: null,
  track_order_differs: false,
  mixer_differs: false,
  tracks: ["Lead", "Bass"],
  ...extra,
});

const cluster = (...files: DuplicateCopy[]): NotationCluster => ({ tracks: 2, files });

const relation = (extra: Partial<ClusterRelation>): ClusterRelation => ({
  from: 0,
  to: 1,
  kind: "shares",
  shared: 3,
  of: 4,
  timeline_same: true,
  similarity: null,
  differing: [],
  ...extra,
});

describe("paths", () => {
  it("takes the last segment, with either separator", () => {
    expect(baseName("/music/rock/song.gp5")).toBe("song.gp5");
    expect(baseName("C:\\Music\\song.gp5")).toBe("song.gp5");
    expect(baseName("song.gp5")).toBe("song.gp5");
  });

  it("takes the folder, the root for a file at the top", () => {
    expect(parentDir("/music/rock/song.gp5")).toBe("/music/rock");
    expect(parentDir("/song.gp5")).toBe("/");
    expect(parentDir("song.gp5")).toBe("/");
    expect(parentDir("C:\\Music\\song.gp5")).toBe("C:\\Music");
    expect(parentDir("C:\\song.gp5")).toBe("C:\\");
  });
});

describe("request", () => {
  it("sends the text only when there is one, the offset only past the first page", () => {
    expect(duplicatesUrl({ text: "  ", threshold: 0.85, offset: 0 })).toBe(
      "/api/duplicates/library?threshold=0.85&limit=50",
    );
    expect(duplicatesUrl({ text: " imperial march ", threshold: 1, offset: 50 })).toBe(
      "/api/duplicates/library?q=imperial+march&threshold=1&offset=50&limit=50",
    );
  });

  it("shows the threshold as a percentage, off at 1", () => {
    expect(thresholdText(0.85)).toBe("85%");
    expect(thresholdText(1)).toBe("Off");
  });
});

describe("groups", () => {
  it("labels clusters with letters, then two", () => {
    expect([0, 1, 25, 26, 27, 51, 52].map(clusterLabel)).toEqual(["A", "B", "Z", "AA", "AB", "AZ", "BA"]);
  });

  it("counts notations, files and the versions not shown", () => {
    const group: DuplicateGroup = {
      title: "Imperial March",
      artist: "John Williams",
      clusters: [cluster(copy("a.gp5"), copy("b.gp3")), cluster(copy("c.gp5"))],
      relations: [],
      other_versions: 0,
    };
    expect(groupSummary(group)).toBe("2 notations · 3 files");
    expect(groupSummary({ ...group, clusters: [group.clusters[0]], other_versions: 1 })).toBe(
      "1 notation · 2 files · + 1 other version",
    );
    expect(clusterHeading(1, cluster(copy("c.gp5")))).toBe("Notation B · 2 tracks");
  });

  it("tells the totals and the files not compared yet", () => {
    expect(totalText({ total: 0, not_hashed: 0, groups: [] })).toBe("No duplicates found.");
    expect(totalText({ total: 1234, not_hashed: 0, groups: [] })).toMatch(/^1.234 songs with duplicates$/);
    expect(notHashedText(0)).toBe("");
    expect(notHashedText(1)).toBe("1 file isn't compared yet: re-index to include it.");
    expect(moreText(50, 248)).toBe("Show more (50 of 248)");
  });
});

describe("copies", () => {
  it("flags the same bytes by the earlier file's name, then order and mixer", () => {
    const first = copy("march.gp5");
    const again = copy("march (1).gp5", { same_bytes_as: 0, mixer_differs: true });
    const reordered = copy("march.gpx", { track_order_differs: true });
    const group = cluster(first, again, reordered);
    expect(copyFlags(first, group)).toEqual([]);
    expect(copyFlags(again, group)).toEqual(["same bytes as march.gp5", "mixer differs"]);
    expect(copyFlags(reordered, group)).toEqual(["track order differs"]);
    // A position out of the cluster is ignored.
    expect(copyFlags(copy("x.gp5", { same_bytes_as: 9 }), group)).toEqual([]);
    // The same name too: the earlier copy's folder tells them apart.
    const elsewhere = { ...copy("march.gp5", { same_bytes_as: 0 }), path: "/backup/old/tabs/march.gp5" };
    expect(copyFlags(elsewhere, cluster({ ...first, path: "/music/classic/williams/march.gp5" }, elsewhere))).toEqual(
      ["same bytes as the copy in classic/williams"],
    );
    expect(shortFolder("/march.gp5")).toBe("/");
    expect(shortFolder("\\\\?\\C:\\Music\\Classic\\Williams\\march.gp5")).toBe("Classic\\Williams");
    expect(shortFolder("\\\\?\\C:\\march.gp5")).toBe("C:");
  });

  it("shows the format and size", () => {
    expect(copyFormat(copy("a.gp5"))).toBe("GP5 · 12 KB");
    expect(formatSize(900)).toBe("900 B");
    expect(formatSize(1_500_000)).toBe("1.4 MB");
  });

  it("names the tab writer and author when given", () => {
    expect(copyCredits(copy("a.gp5"))).toBe("");
    expect(copyCredits(copy("a.gp5", { tab_writer: " T-Bozz ", author: "John Williams" }))).toBe(
      "Tab: T-Bozz · By John Williams",
    );
    expect(copyCredits(copy("a.gp5", { tab_writer: "  " }))).toBe("");
  });

  it("puts the notes on one line, cut", () => {
    expect(notesLine(copy("a.gp5", { notes_text: "Bass-tab by T-Bozz\n  tabber  Mikko" }))).toBe(
      "Bass-tab by T-Bozz tabber Mikko",
    );
    expect(notesLine(copy("a.gp5", { notes_text: "x".repeat(200) }), 10)).toBe(`${"x".repeat(9)}…`);
    expect(notesLine(copy("a.gp5"))).toBe("");
  });
});

describe("relations", () => {
  it("tells contains, shares and similar between cluster letters", () => {
    expect(relationText(relation({ kind: "contains", shared: 1, of: 4 }))).toBe("A contains B: 1 of 4 tracks");
    expect(relationText(relation({ from: 2, to: 0, differing: ["Bass", "Drums"] }))).toBe(
      "C and A share 3 of 4 tracks · differ: Bass, Drums",
    );
    expect(
      relationText(relation({ kind: "similar", shared: 0, similarity: 0.913, timeline_same: false })),
    ).toBe("A and B: notes 91% alike · tempo, signatures, markers or repeats differ");
  });
});
