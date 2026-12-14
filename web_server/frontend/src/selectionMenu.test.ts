import { describe, expect, it } from "vitest";
import {
  type SelectionState,
  barInSelection,
  copyTabBlock,
  exportImageBlock,
  placeAbove,
  placeAtPointer,
  saveLickBlock,
  selectionActions,
} from "./selectionMenu";

const ready: SelectionState = {
  userdata: true,
  scoreReady: true,
  path: "/music/song.gp5",
  bars: { firstBar: 4, lastBar: 7 },
  track: 0,
  tabTrack: true,
};

describe("saving the selection as a lick", () => {
  it("is allowed with everything known", () => {
    expect(saveLickBlock(ready)).toBeNull();
  });

  it("needs the user-data database", () => {
    expect(saveLickBlock({ ...ready, userdata: false })).toBe("selection.blocked.userdata");
  });

  it("waits for the render and the bars", () => {
    expect(saveLickBlock({ ...ready, scoreReady: false })).toBe("selection.blocked.rendering");
    expect(saveLickBlock({ ...ready, bars: null })).toBe("selection.blocked.rendering");
  });

  it("refuses an uploaded file", () => {
    expect(saveLickBlock({ ...ready, path: null })).toBe("selection.blocked.upload");
  });

  it("needs a track", () => {
    expect(saveLickBlock({ ...ready, track: null })).toBe("selection.blocked.track");
  });

  it("gives the first reason when several apply", () => {
    expect(saveLickBlock({ ...ready, userdata: false, path: null, track: null })).toBe("selection.blocked.userdata");
  });
});

describe("the selection menu's items", () => {
  it("offers every action in order", () => {
    expect(selectionActions(ready)).toEqual([
      { id: "saveLick", label: "selection.saveLick", blocked: null },
      { id: "exportImage", label: "selection.exportImage", blocked: null },
      { id: "copyTab", label: "selection.copyTab", blocked: null },
      { id: "positions", label: "selection.positions", blocked: null },
    ]);
  });

  it("gives each item its own reason", () => {
    const uploaded = selectionActions({ ...ready, path: null, userdata: false, track: null });
    expect(uploaded.map((action) => action.blocked)).toEqual(["selection.blocked.userdata", null, "selection.blocked.track", "selection.blocked.track"]);
  });
});

describe("exporting the selection as an image", () => {
  it("needs only the rendered bars", () => {
    expect(exportImageBlock({ ...ready, path: null, userdata: false, track: null })).toBeNull();
    expect(exportImageBlock({ ...ready, scoreReady: false })).toBe("selection.blocked.rendering");
    expect(exportImageBlock({ ...ready, bars: null })).toBe("selection.blocked.rendering");
  });
});

describe("a bar inside the selection", () => {
  it("counts both ends", () => {
    const bars = { firstBar: 4, lastBar: 7 };
    expect(barInSelection(bars, 4)).toBe(true);
    expect(barInSelection(bars, 7)).toBe(true);
    expect(barInSelection(bars, 3)).toBe(false);
    expect(barInSelection(bars, 8)).toBe(false);
  });

  it("is never inside no selection", () => {
    expect(barInSelection(null, 0)).toBe(false);
  });
});

describe("where the menu opens", () => {
  it("goes just above the ⋯ button", () => {
    expect(placeAbove(300, 700, 200, 100, 1000)).toEqual({ left: 300, top: 596 });
  });

  it("stays inside the view from the ⋯ button", () => {
    expect(placeAbove(900, 700, 200, 100, 1000)).toEqual({ left: 792, top: 596 });
    expect(placeAbove(300, 50, 200, 100, 1000)).toEqual({ left: 300, top: 8 });
  });

  it("puts its corner on a right-click", () => {
    expect(placeAtPointer(100, 100, 200, 100, 1000, 800)).toEqual({ left: 100, top: 100 });
  });

  it("opens left or up near the view's edges", () => {
    expect(placeAtPointer(900, 100, 200, 100, 1000, 800)).toEqual({ left: 700, top: 100 });
    expect(placeAtPointer(100, 750, 200, 100, 1000, 800)).toEqual({ left: 100, top: 650 });
  });

  it("stays inside a view smaller than it", () => {
    expect(placeAtPointer(50, 50, 200, 900, 1000, 800)).toEqual({ left: 50, top: 8 });
  });
});

describe("copying the selection as ASCII tab", () => {
  it("needs the bars, a track and its tab", () => {
    expect(copyTabBlock(ready)).toBeNull();
    expect(copyTabBlock({ ...ready, path: null, userdata: false })).toBeNull();
    expect(copyTabBlock({ ...ready, bars: null })).toBe("selection.blocked.rendering");
    expect(copyTabBlock({ ...ready, track: null })).toBe("selection.blocked.track");
    expect(copyTabBlock({ ...ready, tabTrack: false })).toBe("selection.blocked.noTab");
  });

  it("blocks other positions for the same reasons", () => {
    const noTab = selectionActions({ ...ready, tabTrack: false });
    expect(noTab.find((action) => action.id === "positions")?.blocked).toBe("selection.blocked.noTab");
  });
});
