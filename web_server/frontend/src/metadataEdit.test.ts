import { describe, expect, it } from "vitest";

import {
  type FileMetadata,
  type MetadataField,
  type ReadItem,
  buildModel,
  buildSaveRequest,
  changedValues,
  cleanValue,
  fileName,
  hasChanges,
  matchedCount,
  movedName,
  musicBrainzValues,
  summarizeSave,
  valueProblem,
} from "./metadataEdit";

const ALL: MetadataField[] = [
  "title", "subtitle", "artist", "album", "music", "words", "copyright", "tabber", "instructions", "notice",
];
const LEGACY = ALL.filter((field) => field !== "words");
const MSCZ: MetadataField[] = ["title", "subtitle", "artist", "album", "music", "words", "copyright"];

function file(path: string, format: FileMetadata["format"], values: FileMetadata["values"], fields = ALL): ReadItem {
  return { path, metadata: { format, fields, values, stamp: `${path}:1` } };
}

describe("buildModel", () => {
  it("shows a common value, marks differing ones as mixed", () => {
    const model = buildModel([
      file("/m/a.gp5", "gp5", { title: "One", artist: "Metallica" }),
      file("/m/b.gp5", "gp5", { title: "Two", artist: "Metallica" }),
    ]);
    const artist = model.fields.find((state) => state.field === "artist");
    const title = model.fields.find((state) => state.field === "title");
    expect(artist).toEqual({ field: "artist", value: "Metallica", mixed: false, missingIn: 0 });
    expect(title).toMatchObject({ value: "", mixed: true });
    // An unset value is the empty one.
    expect(model.fields.find((state) => state.field === "album")).toMatchObject({ value: "", mixed: false });
  });

  it("lists the fields any file can store, and how many can't", () => {
    const model = buildModel([
      file("/m/a.gp3", "gp3", {}, LEGACY),
      file("/m/b.mscz", "mscz", {}, MSCZ),
    ]);
    expect(model.fields.map((state) => state.field)).toEqual(ALL);
    expect(model.fields.find((state) => state.field === "words")?.missingIn).toBe(1);
    expect(model.fields.find((state) => state.field === "notice")?.missingIn).toBe(1);
    expect(model.fields.find((state) => state.field === "title")?.missingIn).toBe(0);
    expect(model.wordsAndMusic).toBe(false);
    expect(model.someWordsAndMusic).toBe(true);
  });

  it("keeps the files that failed apart", () => {
    const model = buildModel([
      file("/m/a.gp4", "gp4", {}, LEGACY),
      { path: "/m/gone.gp5", error: { kind: "not_found", detail: "gone" } },
    ]);
    expect(model.files.map((entry) => entry.path)).toEqual(["/m/a.gp4"]);
    expect(model.failed).toEqual([{ path: "/m/gone.gp5", error: { kind: "not_found", detail: "gone" } }]);
    expect(model.wordsAndMusic).toBe(true);
    expect(model.fields.some((state) => state.field === "words")).toBe(false);
  });
});

describe("changedValues", () => {
  const model = buildModel([
    file("/m/a.gp5", "gp5", { title: "One", artist: "Metalica" }),
    file("/m/b.gp5", "gp5", { title: "Two", artist: "Metalica" }),
  ]);

  it("writes only touched fields that change", () => {
    const edits = new Map<MetadataField, string>([
      ["artist", " Metallica "],
      ["album", ""],
    ]);
    expect(changedValues(model, edits)).toEqual({ artist: "Metallica" });
  });

  it("writes a touched mixed field, even emptied", () => {
    expect(changedValues(model, new Map([["title", ""]]))).toEqual({ title: "" });
    expect(changedValues(model, new Map())).toEqual({});
  });

  it("keeps the notice's lines", () => {
    expect(cleanValue("notice", " a\r\nb \n")).toBe("a\nb");
    expect(cleanValue("title", "  x  ")).toBe("x");
  });
});

describe("valueProblem", () => {
  it("refuses line breaks in one-line fields and long values", () => {
    expect(valueProblem("title", "a\nb")).toBe("lineBreak");
    expect(valueProblem("notice", "a\nb")).toBeNull();
    expect(valueProblem("title", "x".repeat(2001))).toBe("tooLong");
    expect(valueProblem("title", "é".repeat(2000))).toBeNull();
  });
});

describe("buildSaveRequest", () => {
  const model = buildModel([
    file("/m/a.gp5", "gp5", {}),
    { ...file("/m/b.gp5", "gp5", {}), musicbrainz: { artist: "Band", title: " Song ", album: null } },
  ]);

  it("sends every readable file with its stamp", () => {
    const request = buildSaveRequest(model, { album: "X" }, { rename: true, musicbrainzNames: false, dryRun: true });
    expect(request).toEqual({
      paths: ["/m/a.gp5", "/m/b.gp5"],
      set: { album: "X" },
      rename: true,
      stamps: { "/m/a.gp5": "/m/a.gp5:1", "/m/b.gp5": "/m/b.gp5:1" },
      musicbrainz_names: false,
      dry_run: true,
      move_to_place: false,
    });
  });

  it("leaves the names to MusicBrainz when asked", () => {
    const request = buildSaveRequest(
      model,
      { artist: "Typed", copyright: "C" },
      { rename: false, musicbrainzNames: true, dryRun: false },
    );
    expect(request.set).toEqual({ copyright: "C" });
    expect(request.musicbrainz_names).toBe(true);
  });

  it("knows which files have a sure match", () => {
    expect(matchedCount(model)).toBe(1);
    expect(musicBrainzValues(model.files[1].musicbrainz)).toEqual({ artist: "Band", title: "Song" });
    expect(musicBrainzValues(null)).toEqual({});
  });

  it("asks for something or nothing", () => {
    expect(hasChanges({}, false, false)).toBe(false);
    expect(hasChanges({}, true, false)).toBe(true);
    expect(hasChanges({}, false, true)).toBe(true);
    expect(hasChanges({ title: "" }, false, false)).toBe(true);
  });
});

describe("summarizeSave", () => {
  it("lists per file what changes and its new name", () => {
    const model = buildModel([
      file("/m/a.gp5", "gp5", { title: "One", artist: "Metalica" }),
      file("/m/b.gp3", "gp3", { title: "Two", artist: "Metalica" }, LEGACY),
      file("/m/c.gp5", "gp5", { artist: "Metallica" }),
      file("/m/d.gp5", "gp5", {}),
    ]);
    const summary = summarizeSave(model, [
      {
        path: "/m/a.gp5",
        status: "saved",
        new_path: "/m/Metallica - One.gp5",
        metadata: { format: "gp5", fields: ALL, values: { title: "One", artist: "Metallica" }, stamp: "" },
      },
      {
        path: "/m/b.gp3",
        status: "saved",
        skipped: ["words"],
        warnings: ["careful"],
        metadata: { format: "gp3", fields: LEGACY, values: { title: "Two", artist: "Metallica" }, stamp: "" },
      },
      { path: "/m/c.gp5", status: "unchanged" },
      { path: "/m/d.gp5", status: "failed", error: { kind: "conflict", detail: "changed" } },
    ]);
    expect(summary.changed).toEqual([
      {
        path: "/m/a.gp5",
        name: "a.gp5",
        newName: "Metallica - One.gp5",
        changes: [{ field: "artist", from: "Metalica", to: "Metallica" }],
        skipped: [],
        warnings: [],
        companions: [],
        alsoMoved: [],
      },
      {
        path: "/m/b.gp3",
        name: "b.gp3",
        newName: null,
        changes: [{ field: "artist", from: "Metalica", to: "Metallica" }],
        skipped: ["words"],
        warnings: ["careful"],
        companions: [],
        alsoMoved: [],
      },
    ]);
    expect(summary.unchanged).toBe(1);
    expect(summary.failed).toEqual([{ path: "/m/d.gp5", error: { kind: "conflict", detail: "changed" } }]);
  });

  it("names files on either separator", () => {
    expect(fileName("/m/a b.gp5")).toBe("a b.gp5");
    expect(fileName("C:\\m\\c.gp")).toBe("c.gp");
  });
});

describe("moving to its place", () => {
  const model = buildModel([file("/lib/pack/a.gp5", "gp5", {})]);

  it("asks for the move instead of a rename", () => {
    const request = buildSaveRequest(model, {}, { rename: true, musicbrainzNames: false, dryRun: true, moveToPlace: true });
    expect(request.move_to_place).toBe(true);
    expect(request.rename).toBe(false);
    expect(hasChanges({}, false, false, true)).toBe(true);
  });

  it("shows the folders that change", () => {
    expect(movedName("/lib/pack/a.gp5", "/lib/M/Metallica/One.gp5")).toBe("M/Metallica/One.gp5");
    expect(movedName("/lib/M/Metallica/a.gp5", "/lib/M/Metallica/One.gp5")).toBe("One.gp5");
    expect(movedName("C:\\lib\\a.gp5", "C:\\lib\\M\\Mew\\Snow.gp5")).toBe("M\\Mew\\Snow.gp5");
    expect(movedName("\\\\?\\C:\\lib\\a.gp5", "\\\\?\\C:\\lib\\Snow.gp5")).toBe("Snow.gp5");
    expect(movedName("\\\\?\\C:\\lib\\a.gp5", "\\\\?\\D:\\lib\\Snow.gp5")).toBe("D:\\lib\\Snow.gp5");
    expect(movedName("/lib/M/Mew/deep/a.gp5", "/lib/M/Mew/a.gp5")).toBe("a.gp5");
  });

  it("lists what moves with it", () => {
    const companion = { path: "/lib/pack/a.pdf", new_path: "/lib/M/Mew/Snow.pdf" };
    const orphan = { path: "/lib/M/_Orphan-tracks/Mew - Wide.gp5", new_path: "/lib/M/Mew/Wide.gp5" };
    const summary = summarizeSave(model, [
      {
        path: "/lib/pack/a.gp5",
        status: "saved",
        new_path: "/lib/M/Mew/Snow.gp5",
        companions: [companion],
        also_moved: [orphan],
        metadata: { format: "gp5", fields: ALL, values: {}, stamp: "" },
      },
    ]);
    expect(summary.changed[0]).toMatchObject({ newName: "M/Mew/Snow.gp5", companions: [companion], alsoMoved: [orphan] });
  });
});
