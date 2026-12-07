import { describe, expect, it } from "vitest";

import { MAX_FILES } from "./metadataEdit";
import { Selection, capFiles } from "./selection";

describe("Selection", () => {
  it("checks files and tells each change", () => {
    const selection = new Selection();
    let changes = 0;
    selection.onChange(() => (changes += 1));
    selection.setActive(true);
    selection.set("/a", true);
    selection.set("/a", true);
    selection.addAll(["/b", "/c", "/a"]);
    expect(selection.paths()).toEqual(["/a", "/b", "/c"]);
    expect(selection.size).toBe(3);
    expect(changes).toBe(3);
    expect(selection.hasAll(["/a", "/c"])).toBe(true);
    expect(selection.hasAll([])).toBe(false);
    selection.removeAll(["/a", "/x"]);
    selection.set("/b", false);
    expect(selection.paths()).toEqual(["/c"]);
  });

  it("forgets the files when the checkboxes go", () => {
    const selection = new Selection();
    selection.setActive(true);
    selection.addAll(["/a", "/b"]);
    selection.setActive(false);
    expect(selection.active).toBe(false);
    expect(selection.size).toBe(0);
  });

  it("follows a renamed file", () => {
    const selection = new Selection();
    selection.addAll(["/a", "/b"]);
    selection.rename("/a", "/A");
    selection.rename("/zzz", "/y");
    expect(selection.paths().sort()).toEqual(["/A", "/b"]);
    selection.clear();
    expect(selection.size).toBe(0);
  });
});

describe("capFiles", () => {
  it("keeps one of each, at most what a save takes", () => {
    expect(capFiles(["/a", "/a", "/b"])).toEqual({ paths: ["/a", "/b"], capped: false });
    const many = Array.from({ length: MAX_FILES + 5 }, (_, index) => `/f${index}`);
    const capped = capFiles(many);
    expect(capped.paths.length).toBe(MAX_FILES);
    expect(capped.capped).toBe(true);
  });
});
