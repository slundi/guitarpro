import { describe, expect, it } from "vitest";

import {
  EMPTY_TABS,
  FAVORITES,
  GEAR,
  LIBRARY,
  type ScoreTab,
  type TabsState,
  activate,
  activeScoreTab,
  closeTab,
  findByPath,
  findBySession,
  fromSaved,
  isActive,
  openScoreTab,
  tabLabel,
  toSaved,
  updateTab,
} from "./tabs";

/** Library + three tabs: a.gp5 (s1), an upload (s2), c.gp (s3, active). */
function threeTabs(): TabsState {
  let state = openScoreTab(EMPTY_TABS, { sessionId: "s1", path: "/m/a.gp5", title: "A" }).state;
  state = openScoreTab(state, { sessionId: "s2", path: null, title: "Upload" }).state;
  return openScoreTab(state, { sessionId: "s3", path: "/m/c.gp", title: "C" }).state;
}

const keys = (state: TabsState) => state.tabs.map((tab) => tab.key);

describe("opening tabs", () => {
  it("starts on the Library with no score tab", () => {
    expect(EMPTY_TABS.active).toEqual(LIBRARY);
    expect(activeScoreTab(EMPTY_TABS)).toBeNull();
  });

  it("adds a tab at the end and makes it active", () => {
    const state = threeTabs();
    expect(keys(state)).toEqual(["t1", "t2", "t3"]);
    expect(activeScoreTab(state)?.title).toBe("C");
    expect(activeScoreTab(state)?.view).toBeNull();
  });

  it("switches to the tab already showing a file", () => {
    const state = threeTabs();
    const again = openScoreTab(state, { sessionId: "s9", path: "/m/a.gp5", title: "A" });
    expect(again.existing).toBe(true);
    expect(keys(again.state)).toEqual(["t1", "t2", "t3"]);
    expect(activeScoreTab(again.state)?.key).toBe("t1");
    // Its session is the new one; a null session keeps the old.
    expect(again.tab.sessionId).toBe("s9");
    expect(openScoreTab(state, { sessionId: null, path: "/m/a.gp5", title: "A" }).tab.sessionId).toBe("s1");
  });

  it("never merges uploads", () => {
    const state = openScoreTab(threeTabs(), { sessionId: "s4", path: null, title: "Upload" });
    expect(state.existing).toBe(false);
    expect(state.state.tabs).toHaveLength(4);
  });

  it("finds tabs by path and session", () => {
    const state = threeTabs();
    expect(findByPath(state, "/m/c.gp")?.key).toBe("t3");
    expect(findBySession(state, "s2")?.key).toBe("t2");
    expect(findByPath(state, "/m/none.gp")).toBeUndefined();
  });
});

describe("activating, updating, closing", () => {
  it("activates pages and existing tabs only", () => {
    const state = threeTabs();
    expect(activate(state, FAVORITES).active).toEqual(FAVORITES);
    expect(activate(state, { kind: "score", key: "t1" }).active).toEqual({ kind: "score", key: "t1" });
    expect(activate(state, { kind: "score", key: "t99" })).toBe(state);
    expect(isActive(state, { kind: "score", key: "t3" })).toBe(true);
    expect(isActive(state, { kind: "score", key: "t1" })).toBe(false);
    expect(isActive(state, LIBRARY)).toBe(false);
  });

  it("updates one tab", () => {
    const state = updateTab(threeTabs(), "t2", { tracks: [0, 2], title: "Renamed" });
    expect(state.tabs[1].tracks).toEqual([0, 2]);
    expect(tabLabel(state.tabs[1])).toBe("Renamed");
    expect(state.tabs[0].tracks).toBeNull();
  });

  it("moves to the right neighbour, then the left, then the Library", () => {
    let state = activate(threeTabs(), { kind: "score", key: "t2" });
    state = closeTab(state, "t2");
    expect(state.active).toEqual({ kind: "score", key: "t3" });
    state = closeTab(state, "t3");
    expect(state.active).toEqual({ kind: "score", key: "t1" });
    state = closeTab(state, "t1");
    expect(state.active).toEqual(LIBRARY);
    expect(state.tabs).toEqual([]);
  });

  it("keeps the active tab when closing another", () => {
    const state = closeTab(threeTabs(), "t1");
    expect(state.active).toEqual({ kind: "score", key: "t3" });
    expect(closeTab(state, "t99")).toBe(state);
  });

  it("labels a tab by title, then file name", () => {
    const tab: ScoreTab = {
      key: "t1",
      sessionId: null,
      path: "/m/song.gp5",
      title: " ",
      view: null,
      tracks: null,
      loop: null,
      position: null,
      setups: null,
      mix: {},
    };
    expect(tabLabel(tab)).toBe("song.gp5");
    expect(tabLabel({ ...tab, path: null })).toBe("Untitled");
  });
});

describe("saving and restoring", () => {
  const view = {
    mode: "tab",
    layout: "horizontal",
    zoomPct: 120,
    instrument: "strings",
    transpose: -2,
    chords: [],
    bass: [{ track: 1, firstBar: 2, lastBar: 3, mode: "slash" as const }],
    timeline: true,
    mixer: true,
    bottomTab: "timeline" as const,
  };
  const loop = { firstBar: 4, lastBar: 7, looping: true };
  const position = { tick: 3840, scrollTop: 600, scrollLeft: 0 };

  it("keeps disk tabs with their state, drops uploads", () => {
    const state = updateTab(threeTabs(), "t3", { view, loop, position, tracks: [1], setups: { 1: 7 } });
    const saved = toSaved(state);
    expect(saved.tabs.map((tab) => tab.path)).toEqual(["/m/a.gp5", "/m/c.gp"]);
    // The active c.gp is now the second saved tab.
    expect(saved.active).toBe(1);
    expect(saved.tabs[1]).toEqual({ path: "/m/c.gp", title: "C", view, tracks: [1], loop, position, setups: { 1: 7 }, mix: {} });
  });

  it("restores the setups shown, dropping garbage", () => {
    const saved = { version: 1, tabs: [{ path: "/m/a.gp5", setups: { 0: 3, x: 4, 2: "five" } }], active: 0 };
    expect(fromSaved(saved).tabs[0].setups).toEqual({ 0: 3 });
    expect(fromSaved({ ...saved, tabs: [{ path: "/m/a.gp5", setups: { y: 1 } }] }).tabs[0].setups).toBeNull();
    expect(fromSaved({ ...saved, tabs: [{ path: "/m/a.gp5" }] }).tabs[0].setups).toBeNull();
  });

  it("saves the active page, or the Library for an active upload", () => {
    expect(toSaved(activate(threeTabs(), FAVORITES)).active).toBe("favorites");
    expect(toSaved(activate(threeTabs(), GEAR)).active).toBe("gear");
    expect(toSaved(activate(threeTabs(), { kind: "score", key: "t2" })).active).toBe("library");
    expect(toSaved(EMPTY_TABS)).toEqual({ version: 1, tabs: [], active: "library" });
  });

  it("restores a view saved before transposing as written, a bad one clamped", () => {
    const { transpose: _, bass: _bass, ...older } = view;
    const saved = { version: 1, tabs: [{ path: "/m/a.gp5", title: "A", view: older }], active: 0 };
    expect(fromSaved(saved).tabs[0].view).toEqual({ ...older, transpose: 0, chords: [], bass: [] });
    const wild = { ...saved, tabs: [{ path: "/m/a.gp5", title: "A", view: { ...view, transpose: 99 } }] };
    expect(fromSaved(wild).tabs[0].view?.transpose).toBe(12);
  });

  it("restores the chord alternatives picked, dropping malformed ones", () => {
    const pick = { beats: [{ at: { track: 0, staff: 0, bar: 3, voice: 0, beat: 1 }, notes: [{ string: 2, fret: 3, finger: 3 }] }] };
    const bad = { beats: [{ at: { track: -1, staff: 0, bar: 3, voice: 0, beat: 1 }, notes: [] }] };
    const saved = { version: 1, tabs: [{ path: "/m/a.gp5", title: "A", view: { ...view, chords: [pick, bad, "x"] } }], active: 0 };
    expect(fromSaved(saved).tabs[0].view?.chords).toEqual([pick]);
    const { chords: _, ...older } = view;
    const before = { ...saved, tabs: [{ path: "/m/a.gp5", title: "A", view: older }] };
    expect(fromSaved(before).tabs[0].view?.chords).toEqual([]);
  });

  it("restores a view saved before the timeline or the mixer with them closed", () => {
    const { timeline: _, mixer: ___, bottomTab: __, ...older } = view;
    const saved = { version: 1, tabs: [{ path: "/m/a.gp5", title: "A", view: older }], active: 0 };
    expect(fromSaved(saved).tabs[0].view).toMatchObject({ timeline: false, mixer: false, bottomTab: "instrument" });
    const odd = { ...saved, tabs: [{ path: "/m/a.gp5", title: "A", view: { ...view, timeline: "yes", mixer: 1, bottomTab: "drums" } }] };
    expect(fromSaved(odd).tabs[0].view).toMatchObject({ timeline: false, mixer: false, bottomTab: "instrument" });
    const mixing = { ...saved, tabs: [{ path: "/m/a.gp5", title: "A", view: { ...view, bottomTab: "mixer" } }] };
    expect(fromSaved(mixing).tabs[0].view).toMatchObject({ mixer: true, bottomTab: "mixer" });
  });

  it("keeps each tab's mix, dropping garbage", () => {
    const mix = { 1: { volume: 90, pan: 20, mute: true, solo: false } };
    const state = updateTab(threeTabs(), "t3", { mix });
    const restored = fromSaved(JSON.parse(JSON.stringify(toSaved(state))));
    expect(restored.tabs[1].mix).toEqual(mix);
    expect(restored.tabs[0].mix).toEqual({});
    const saved = { version: 1, tabs: [{ path: "/m/a.gp5", mix: { 0: { volume: 300, pan: -5 }, x: {}, 2: "loud" } }], active: 0 };
    expect(fromSaved(saved).tabs[0].mix).toEqual({ 0: { volume: 127, pan: 0, mute: false, solo: false } });
    expect(fromSaved({ ...saved, tabs: [{ path: "/m/a.gp5" }] }).tabs[0].mix).toEqual({});
  });

  it("round-trips into unopened tabs", () => {
    const state = updateTab(threeTabs(), "t3", { view, loop, position, tracks: [1] });
    const restored = fromSaved(JSON.parse(JSON.stringify(toSaved(state))));
    expect(restored.tabs.map((tab) => [tab.key, tab.path, tab.sessionId])).toEqual([
      ["t1", "/m/a.gp5", null],
      ["t2", "/m/c.gp", null],
    ]);
    expect(restored.active).toEqual({ kind: "score", key: "t2" });
    expect(restored.tabs[1]).toMatchObject({ view, loop, position, tracks: [1], title: "C" });
    expect(restored.nextKey).toBe(3);
  });

  it("drops what it can't read", () => {
    expect(fromSaved(null)).toEqual(EMPTY_TABS);
    expect(fromSaved({ version: 2, tabs: [] })).toEqual(EMPTY_TABS);
    expect(fromSaved("junk")).toEqual(EMPTY_TABS);
    const restored = fromSaved({
      version: 1,
      tabs: [
        { path: "" },
        { path: "/m/a.gp5", title: 5, view: { mode: "tab" }, tracks: ["x"], loop: { firstBar: 1 }, position: {} },
        { path: "/m/a.gp5" },
        { path: "/m/b.gp5" },
        "nope",
      ],
      active: 3,
    });
    expect(restored.tabs.map((tab) => tab.path)).toEqual(["/m/a.gp5", "/m/b.gp5"]);
    expect(restored.tabs[0]).toMatchObject({ title: "", view: null, tracks: null, loop: null, position: null });
    // Saved index 3 (b.gp5) is the second kept tab.
    expect(restored.active).toEqual({ kind: "score", key: "t2" });
    expect(fromSaved({ version: 1, tabs: [{ path: "/m/a.gp5" }], active: 7 }).active).toEqual(LIBRARY);
    expect(fromSaved({ version: 1, tabs: [], active: "favorites" }).active).toEqual(FAVORITES);
    expect(fromSaved({ version: 1, tabs: [], active: "gear" }).active).toEqual(GEAR);
    expect(fromSaved({ version: 1, tabs: [], active: "drums" }).active).toEqual(LIBRARY);
  });
});
