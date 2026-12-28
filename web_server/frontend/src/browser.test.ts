import { describe, expect, it } from "vitest";

import { breadcrumbs, entryIcon, filesUrl, tuneLabel } from "./browser";

describe("filesUrl", () => {
  it("lists the root without a path", () => {
    expect(filesUrl("")).toBe("/api/files");
  });

  it("encodes the path", () => {
    expect(filesUrl("/music/AC DC & co")).toBe("/api/files?path=%2Fmusic%2FAC%20DC%20%26%20co");
  });
});

describe("breadcrumbs", () => {
  it("builds one crumb per folder, the last being the current one", () => {
    expect(breadcrumbs("/home/me/music")).toEqual([
      { label: "/", path: "/", current: false },
      { label: "home", path: "/home", current: false },
      { label: "me", path: "/home/me", current: false },
      { label: "music", path: "/home/me/music", current: true },
    ]);
  });

  it("is just the root at the root", () => {
    expect(breadcrumbs("/")).toEqual([{ label: "/", path: "/", current: false }]);
  });

  it("ignores doubled and trailing separators", () => {
    expect(breadcrumbs("//music/").map((crumb) => crumb.path)).toEqual(["/", "/music"]);
  });

  it("starts a canonical Windows path at its drive, prefix hidden but kept in the paths", () => {
    expect(breadcrumbs("\\\\?\\C:\\Users\\me\\Tabs")).toEqual([
      { label: "C:", path: "\\\\?\\C:\\", current: false },
      { label: "Users", path: "\\\\?\\C:\\Users", current: false },
      { label: "me", path: "\\\\?\\C:\\Users\\me", current: false },
      { label: "Tabs", path: "\\\\?\\C:\\Users\\me\\Tabs", current: true },
    ]);
  });

  it("starts a network share at the share", () => {
    expect(breadcrumbs("\\\\?\\UNC\\nas\\tabs\\rock")).toEqual([
      { label: "\\\\nas\\tabs", path: "\\\\?\\UNC\\nas\\tabs\\", current: false },
      { label: "rock", path: "\\\\?\\UNC\\nas\\tabs\\rock", current: true },
    ]);
  });

  it("keeps a backslash inside a POSIX folder name", () => {
    expect(breadcrumbs("/tabs/AC\\DC").map((crumb) => crumb.label)).toEqual(["/", "tabs", "AC\\DC"]);
  });
});

describe("entryIcon", () => {
  it("tells folders from scores", () => {
    const entry = { name: "x", path: "/x", size: 0, modified: 0, is_dir: true };
    expect(entryIcon(entry)).toBe("📁");
    expect(entryIcon({ ...entry, is_dir: false })).toBe("🎵");
  });
});

describe("tuneLabel", () => {
  it("numbers the title, when there is one", () => {
    expect(tuneLabel({ path: "a.abc#3", number: "3", title: "Reel" })).toBe("3. Reel");
    expect(tuneLabel({ path: "a.abc#3", number: "3", title: "" })).toBe("3.");
    expect(tuneLabel({ path: "a.abc#@1", number: "", title: "Jig" })).toBe("Jig");
  });
});
