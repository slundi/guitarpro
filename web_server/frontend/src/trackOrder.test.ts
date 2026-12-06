import { describe, expect, it } from "vitest";

import { fileOrder, inOrder, isFileOrder, moveTrack, resolveOrder, savedOrder } from "./trackOrder";

const names = ["Rhythm", "Solo", "Melody", "Bass", "Drums"];

describe("resolveOrder", () => {
  it("finds the saved tracks by index and name", () => {
    const saved = [{ index: 1, name: "Solo" }, { index: 0, name: "Rhythm" }];
    // Unnamed tracks follow in the file's order.
    expect(resolveOrder(saved, names)).toEqual([1, 0, 2, 3, 4]);
  });

  it("follows a track by name when the file's tracks moved, by index when renamed", () => {
    const reordered = ["Solo", "Rhythm", "Melody", "Bass", "Drums"];
    expect(resolveOrder([{ index: 1, name: "Solo" }, { index: 0, name: "Rhythm" }], reordered)).toBeNull();
    const renamed = ["Rhythm", "Lead", "Melody", "Bass", "Drums"];
    expect(resolveOrder([{ index: 1, name: "Solo" }, { index: 0, name: "Rhythm" }], renamed)).toEqual([1, 0, 2, 3, 4]);
  });

  it("ignores what the score no longer has, and gives null for the file's order", () => {
    expect(resolveOrder([{ index: 9, name: "Gone" }, { index: 4, name: "Drums" }], names)).toEqual([4, 0, 1, 2, 3]);
    expect(resolveOrder([{ index: 0, name: "Rhythm" }], names)).toBeNull();
    expect(resolveOrder(null, names)).toBeNull();
    expect(resolveOrder([], names)).toBeNull();
    // Two entries naming the same track: the second finds nothing left.
    expect(resolveOrder([{ index: 2, name: "Melody" }, { index: 2, name: "Melody" }], names)).toEqual([2, 0, 1, 3, 4]);
  });
});

describe("moving and sorting", () => {
  it("moves a track from one position to another", () => {
    expect(moveTrack([0, 1, 2, 3], 3, 0)).toEqual([3, 0, 1, 2]);
    expect(moveTrack([0, 1, 2, 3], 0, 2)).toEqual([1, 2, 0, 3]);
    expect(moveTrack([0, 1, 2, 3], 1, 9)).toEqual([0, 2, 3, 1]);
    expect(moveTrack([0, 1], 5, 0)).toEqual([0, 1]);
  });

  it("sorts tracks by the order, the file's without one", () => {
    const tracks = [{ index: 3 }, { index: 0 }, { index: 1 }];
    expect(inOrder(tracks, [1, 3, 0, 2]).map((track) => track.index)).toEqual([1, 3, 0]);
    expect(inOrder(tracks, null).map((track) => track.index)).toEqual([0, 1, 3]);
  });

  it("knows the file's order and what to keep", () => {
    expect(fileOrder(3)).toEqual([0, 1, 2]);
    expect(isFileOrder([0, 1, 2])).toBe(true);
    expect(isFileOrder([1, 0, 2])).toBe(false);
    expect(savedOrder([2, 0], [" A ", "B", " Melody "])).toEqual([{ index: 2, name: "Melody" }, { index: 0, name: "A" }]);
  });
});
