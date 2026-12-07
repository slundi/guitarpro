import { describe, expect, it } from "vitest";

import {
  allMovable,
  baseName,
  buildTree,
  carryChoice,
  changedSettings,
  chosenCounts,
  groupItems,
  groupOf,
  type OrganizePlan,
  type PlanItem,
  relativeTo,
  settingsOf,
} from "./organizePlan";

function item(path: string, extra: Partial<PlanItem> = {}): PlanItem {
  return {
    path,
    new_path: `/lib/M/Metallica/${baseName(path)}`,
    status: "move",
    names: { artist: "Metallica", album: null, title: "One", year: null },
    sources: { artist: "file", title: "file" },
    orphan: false,
    stamp: "1:2",
    ...extra,
  };
}

const guessed = item("/lib/pack/Mew - Snow.gp5", {
  new_path: "/lib/M/_Orphan-tracks/Mew - Snow.gp5",
  sources: { artist: "file_name", title: "file_name" },
  orphan: true,
});
const clash = item("/lib/pack/a.gp5", {
  status: "clash",
  new_path: "/lib/M/Metallica/One (2).gp5",
  companions: [{ path: "/lib/pack/a.pdf", new_path: "/lib/M/Metallica/One (2).pdf" }],
});
const stays = item("/lib/track01.gp5", { status: "cannot_place", new_path: undefined, sources: { title: "file_name" } });
const moves = item("/lib/pack/b.gp5", { new_path: "/lib/M/Metallica/Fade.gp5" });

describe("groups", () => {
  it("lists can't place, guessed, clashes and moves apart", () => {
    expect(groupOf(stays)).toBe("cannot_place");
    expect(groupOf(guessed)).toBe("guessed");
    expect(groupOf(clash)).toBe("clash");
    expect(groupOf(moves)).toBe("move");
    const groups = groupItems([stays, guessed, clash, moves]);
    expect(groups.map((group) => group.kind)).toEqual(["move", "clash", "guessed", "cannot_place"]);
    expect(groupItems([])).toEqual([]);
  });
});

describe("choice", () => {
  it("ticks every movable file and counts companions", () => {
    const items = [stays, guessed, clash, moves];
    const chosen = allMovable(items);
    expect([...chosen].sort()).toEqual([clash.path, guessed.path, moves.path].sort());
    expect(chosenCounts(items, chosen)).toEqual({ scores: 3, companions: 1 });
    chosen.delete(clash.path);
    expect(chosenCounts(items, chosen)).toEqual({ scores: 2, companions: 0 });
  });

  it("keeps what was unticked across a new plan", () => {
    const before = [guessed, moves];
    const chosen = new Set([moves.path]);
    const fresh = item("/lib/pack/new.gp5");
    const next = carryChoice(before, chosen, [guessed, moves, fresh, stays]);
    expect([...next].sort()).toEqual([fresh.path, moves.path].sort());
  });
});

describe("paths", () => {
  it("shows paths under a folder without it", () => {
    expect(relativeTo("/lib", "/lib/M/One.gp5")).toBe("M/One.gp5");
    expect(relativeTo("/lib/", "/lib/M/One.gp5")).toBe("M/One.gp5");
    expect(relativeTo("/lib", "/library/One.gp5")).toBe("/library/One.gp5");
    expect(relativeTo("/lib", "/lib")).toBe("");
    expect(relativeTo("C:\\Music", "C:\\Music\\M\\One.gp5")).toBe("M\\One.gp5");
    expect(relativeTo("", "/x.gp5")).toBe("x.gp5");
    expect(baseName("C:\\Music\\One.gp5")).toBe("One.gp5");
  });
});

describe("tree", () => {
  it("builds the folders the moves make", () => {
    const tree = buildTree({ root: "/lib", items: [moves, clash, guessed, stays] });
    expect(tree.count).toBe(4);
    expect(tree.folders.map((folder) => folder.name)).toEqual(["M"]);
    const letter = tree.folders[0];
    expect(letter.folders.map((folder) => folder.name)).toEqual(["_Orphan-tracks", "Metallica"]);
    const artist = letter.folders[1];
    expect(artist.count).toBe(3);
    expect(artist.files.map((file) => [file.name, file.companion])).toEqual([
      ["Fade.gp5", false],
      ["One (2).gp5", false],
      ["One (2).pdf", true],
    ]);
    expect(artist.files[2].score).toBe(clash.path);
  });
});

describe("settings", () => {
  const plan: OrganizePlan = {
    root: "/lib",
    scope: "/lib",
    layout: "{letter}/{artist}/{title}",
    orphan_folder: "_Orphan-tracks",
    move_companions: true,
    items: [],
    left_behind: [],
    counts: { moves: 0, clashes: 0, in_place: 0, cannot_place: 0, guessed: 0, orphans: 0, companions: 0, left_behind: 0, long_paths: 0 },
    library_counted: true,
  };

  it("sends only what changed", () => {
    const current = settingsOf(plan);
    expect(changedSettings(current, { ...current })).toEqual({});
    expect(changedSettings(current, { ...current, layout_pattern: " {artist}/{title} ", move_companions: false })).toEqual({
      layout_pattern: "{artist}/{title}",
      move_companions: false,
    });
    expect(changedSettings(current, { ...current, orphan_folder: "Singles" })).toEqual({ orphan_folder: "Singles" });
  });
});
