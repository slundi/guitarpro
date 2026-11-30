import { describe, expect, it } from "vitest";

import { breadcrumbs, entryIcon, filesUrl } from "./browser";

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
});

describe("entryIcon", () => {
  it("tells folders from scores", () => {
    const entry = { name: "x", path: "/x", size: 0, modified: 0, is_dir: true };
    expect(entryIcon(entry)).toBe("📁");
    expect(entryIcon({ ...entry, is_dir: false })).toBe("🎵");
  });
});
