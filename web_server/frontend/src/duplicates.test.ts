import { describe, expect, it } from "vitest";

import {
  type DupGroup,
  baseName,
  eventText,
  groupHeader,
  parentDir,
  progressText,
  resultText,
  similarityPercent,
} from "./duplicates";

const group = (count: number): DupGroup => ({
  files: Array.from({ length: count }, (_, index) => ({
    path: `/music/${index}.gp5`,
    name: `${index}.gp5`,
    similarity: 1,
  })),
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
  });
});

describe("status texts", () => {
  it("shows progress by file name", () => {
    expect(progressText(3, 120, "/music/rock/song.gp5")).toBe("3/120: song.gp5");
  });

  it("counts groups", () => {
    expect(resultText([])).toBe("No duplicates found.");
    expect(resultText([group(2)])).toBe("Found 1 group.");
    expect(resultText([group(2), group(3)])).toBe("Found 2 groups.");
  });

  it("covers every event", () => {
    expect(eventText({ type: "progress", file: "/a/b.gp5", current: 1, total: 2 })).toBe(
      "1/2: b.gp5",
    );
    expect(eventText({ type: "result", groups: [] })).toBe("No duplicates found.");
    expect(eventText({ type: "error", message: "boom" })).toBe("Error: boom");
  });

  it("labels groups and similarities", () => {
    expect(groupHeader(0, group(3))).toBe("Group 1 · 3 files");
    expect(similarityPercent(0.874)).toBe("87%");
    expect(similarityPercent(1)).toBe("100%");
  });
});
