import { describe, expect, it } from "vitest";

import {
  type LickView,
  barsLabel,
  defaultLickName,
  filterLicks,
  kindLabel,
  lickFindBlocker,
  licksEmptyText,
  lickSubtitle,
  lickTitle,
  newLick,
  searchLicks,
  showsOnlyTrack,
  trackLabel,
} from "./licks";

function lick(overrides: Partial<LickView> = {}): LickView {
  return {
    id: 1,
    path: "/music/band/song.gp5",
    kind: "riff",
    name: "",
    track: 0,
    track_name: "Lead",
    first_bar: 4,
    last_bar: 7,
    title: "Song",
    artist: "Band",
    added_at: 1,
    exists: true,
    can_find: false,
    ...overrides,
  };
}

describe("labels", () => {
  it("names kinds, bars and tracks", () => {
    expect(kindLabel("lick")).toBe("Lick");
    expect(kindLabel("riff")).toBe("Riff");
    expect(barsLabel(4, 7)).toBe("bars 5–8");
    expect(barsLabel(7, 4)).toBe("bars 5–8");
    expect(barsLabel(0, 0)).toBe("bar 1");
    expect(trackLabel(" Lead ", 0)).toBe("Lead");
    expect(trackLabel("  ", 2)).toBe("Track 3");
    expect(defaultLickName("", 1, 0, 3)).toBe("Track 2 · bars 1–4");
  });

  it("titles a lick by its name, else where it is", () => {
    expect(lickTitle(lick())).toBe("Lead · bars 5–8");
    expect(lickTitle(lick({ name: " Main riff " }))).toBe("Main riff");
  });

  it("subtitles with the kind, the song and, when named, the place", () => {
    expect(lickSubtitle(lick())).toBe("Riff · Song — Band");
    expect(lickSubtitle(lick({ name: "Hook", kind: "lick" }))).toBe("Lick · Song — Band · Lead, bars 5–8");
    expect(lickSubtitle(lick({ title: "", artist: null }))).toBe("Riff · song.gp5");
  });
});

describe("filterLicks / licksEmptyText", () => {
  const all = [lick({ id: 1, kind: "lick" }), lick({ id: 2 }), lick({ id: 3 })];

  it("keeps the asked kind", () => {
    expect(filterLicks(all, "all")).toHaveLength(3);
    expect(filterLicks(all, "riff").map((item) => item.id)).toEqual([2, 3]);
    expect(filterLicks(all, "lick").map((item) => item.id)).toEqual([1]);
  });

  it("says why the list is empty", () => {
    expect(licksEmptyText("all")).toMatch("Set loop");
    expect(licksEmptyText("lick")).toBe("No licks yet");
    expect(licksEmptyText("riff")).toBe("No riffs yet");
  });
});

describe("lickFindBlocker", () => {
  it("only lets Find run for a missing file it can look for", () => {
    expect(lickFindBlocker(lick())).toMatch("where it was");
    expect(lickFindBlocker(lick({ exists: false }))).toMatch("index");
    expect(lickFindBlocker(lick({ exists: false, can_find: true }))).toBeNull();
  });
});

describe("newLick", () => {
  it("orders the bars and leaves a blank name out", () => {
    expect(newLick("/a.gp5", 2, { firstBar: 9, lastBar: 3 }, "lick", "   ")).toEqual({
      path: "/a.gp5",
      track: 2,
      first_bar: 3,
      last_bar: 9,
      kind: "lick",
    });
    expect(newLick("/a.gp5", 0, { firstBar: 1, lastBar: 1 }, "riff", " Hook ").name).toBe("Hook");
  });
});

describe("showsOnlyTrack", () => {
  it("is true only for exactly that track", () => {
    expect(showsOnlyTrack([2], 2)).toBe(true);
    expect(showsOnlyTrack([0, 2], 2)).toBe(false);
    expect(showsOnlyTrack([1], 2)).toBe(false);
    expect(showsOnlyTrack([], 2)).toBe(false);
  });
});

describe("searchLicks", () => {
  const all = [
    lick({ id: 1, name: "Sweep intro" }),
    lick({ id: 2, kind: "lick", title: "Autre chanson", artist: "Téléphone" }),
  ];
  const found = (query: string): number[] => searchLicks(all, query).map((item) => item.id);

  it("looks at the name, kind, track and song", () => {
    expect(found("")).toEqual([1, 2]);
    expect(found("sweep")).toEqual([1]);
    expect(found("telephone lick")).toEqual([2]);
    expect(found("lead")).toEqual([1, 2]);
    expect(found("bass")).toEqual([]);
  });
});
