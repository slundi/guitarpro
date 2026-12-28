import { describe, expect, it } from "vitest";

import { baseName, displayPath, parentDir, pathParts, pathRoot, rootLabel, separatorOf, shownFolder } from "./paths";

describe("displayPath", () => {
  it("hides the verbatim prefix of a canonical Windows path", () => {
    expect(displayPath("\\\\?\\C:\\Music\\One.gp5")).toBe("C:\\Music\\One.gp5");
    expect(displayPath("\\\\?\\UNC\\nas\\tabs\\One.gp5")).toBe("\\\\nas\\tabs\\One.gp5");
  });

  it("leaves other paths alone", () => {
    expect(displayPath("C:\\Music\\One.gp5")).toBe("C:\\Music\\One.gp5");
    expect(displayPath("\\\\nas\\tabs\\One.gp5")).toBe("\\\\nas\\tabs\\One.gp5");
    expect(displayPath("/home/me/One.gp5")).toBe("/home/me/One.gp5");
    expect(displayPath("")).toBe("");
  });
});

describe("pathRoot", () => {
  it("finds every kind of root", () => {
    expect(pathRoot("/home/me")).toBe("/");
    expect(pathRoot("C:\\Music")).toBe("C:\\");
    expect(pathRoot("c:/Music")).toBe("c:/");
    expect(pathRoot("C:")).toBe("C:");
    expect(pathRoot("\\\\?\\C:\\Music")).toBe("\\\\?\\C:\\");
    expect(pathRoot("\\\\nas\\tabs\\rock")).toBe("\\\\nas\\tabs\\");
    expect(pathRoot("\\\\?\\UNC\\nas\\tabs\\rock")).toBe("\\\\?\\UNC\\nas\\tabs\\");
    expect(pathRoot("\\\\?\\Volume{1234}\\Music")).toBe("\\\\?\\Volume{1234}\\");
  });

  it("is empty for a relative path", () => {
    expect(pathRoot("Music\\One.gp5")).toBe("");
    expect(pathRoot("One.gp5")).toBe("");
  });
});

describe("pathParts / baseName", () => {
  it("splits after the root", () => {
    expect(pathParts("/home/me/One.gp5")).toEqual(["home", "me", "One.gp5"]);
    expect(pathParts("\\\\?\\C:\\Music\\One.gp5")).toEqual(["Music", "One.gp5"]);
    expect(pathParts("\\\\?\\UNC\\nas\\tabs\\One.gp5")).toEqual(["One.gp5"]);
    expect(pathParts("C:/Music\\One.gp5")).toEqual(["Music", "One.gp5"]);
  });

  it("keeps a backslash inside a POSIX name", () => {
    expect(baseName("/tabs/AC\\DC - TNT.gp5")).toBe("AC\\DC - TNT.gp5");
    expect(pathParts("/tabs/AC\\DC/TNT.gp5")).toEqual(["tabs", "AC\\DC", "TNT.gp5"]);
  });

  it("names the file, else shows the root", () => {
    expect(baseName("\\\\?\\C:\\Music\\One.gp5")).toBe("One.gp5");
    expect(baseName("One.gp5")).toBe("One.gp5");
    expect(baseName("\\\\?\\C:\\")).toBe("C:\\");
    expect(baseName("/")).toBe("/");
    expect(baseName("")).toBe("");
  });
});

describe("parentDir / shownFolder", () => {
  it("keeps the path as written, so it can be sent back", () => {
    expect(parentDir("/music/rock/One.gp5")).toBe("/music/rock");
    expect(parentDir("\\\\?\\C:\\Music\\Rock\\One.gp5")).toBe("\\\\?\\C:\\Music\\Rock");
    expect(parentDir("\\\\?\\UNC\\nas\\tabs\\rock\\One.gp5")).toBe("\\\\?\\UNC\\nas\\tabs\\rock");
  });

  it("is the root for a file at the root", () => {
    expect(parentDir("/One.gp5")).toBe("/");
    expect(parentDir("C:\\One.gp5")).toBe("C:\\");
    expect(parentDir("\\\\?\\C:\\One.gp5")).toBe("\\\\?\\C:\\");
    expect(parentDir("One.gp5")).toBe("/");
  });

  it("shows the folder without the verbatim prefix", () => {
    expect(shownFolder("\\\\?\\C:\\Music\\Rock\\One.gp5")).toBe("C:\\Music\\Rock");
    expect(shownFolder("\\\\?\\UNC\\nas\\tabs\\One.gp5")).toBe("\\\\nas\\tabs\\");
    expect(shownFolder("/music/One.gp5")).toBe("/music");
  });
});

describe("separatorOf / rootLabel", () => {
  it("tells the separator a path is written with", () => {
    expect(separatorOf("/home/me")).toBe("/");
    expect(separatorOf("/tabs/AC\\DC")).toBe("/");
    expect(separatorOf("C:\\Music")).toBe("\\");
    expect(separatorOf("C:/Music")).toBe("/");
  });

  it("labels roots without a trailing separator", () => {
    expect(rootLabel("/")).toBe("/");
    expect(rootLabel("\\\\?\\C:\\")).toBe("C:");
    expect(rootLabel("\\\\?\\UNC\\nas\\tabs\\")).toBe("\\\\nas\\tabs");
  });
});

describe("tunes of a book", () => {
  it("sets the number apart", () => {
    expect(displayPath("/m/book.abc#3")).toBe("/m/book.abc #3");
    expect(baseName("/m/book.abc#@2")).toBe("book.abc #@2");
    expect(displayPath("/m/C#1.gp5")).toBe("/m/C#1.gp5");
  });
});
