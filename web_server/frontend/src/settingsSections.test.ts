import { describe, expect, it } from "vitest";

import {
  DEFAULT_SETTINGS_SECTION,
  parseSettingsSection,
  sectionForKey,
  SETTINGS_SECTIONS,
} from "./settingsSections";

describe("parseSettingsSection", () => {
  it("keeps every known section", () => {
    for (const section of SETTINGS_SECTIONS) {
      expect(parseSettingsSection(section)).toBe(section);
    }
  });

  it("falls back to User interface when nothing or something unknown is stored", () => {
    expect(DEFAULT_SETTINGS_SECTION).toBe("ui");
    expect(parseSettingsSection(null)).toBe("ui");
    expect(parseSettingsSection(undefined)).toBe("ui");
    expect(parseSettingsSection("")).toBe("ui");
    expect(parseSettingsSection("playback")).toBe("ui");
    expect(parseSettingsSection("LIBRARY")).toBe("ui");
  });
});

describe("sectionForKey", () => {
  it("lists the sections in display order", () => {
    expect(SETTINGS_SECTIONS).toEqual(["ui", "score", "library", "keys"]);
  });

  it("moves down and wraps to the first", () => {
    expect(sectionForKey("ui", "ArrowDown")).toBe("score");
    expect(sectionForKey("score", "ArrowDown")).toBe("library");
    expect(sectionForKey("library", "ArrowDown")).toBe("keys");
    expect(sectionForKey("keys", "ArrowDown")).toBe("ui");
    expect(sectionForKey("ui", "ArrowRight")).toBe("score");
  });

  it("moves up and wraps to the last", () => {
    expect(sectionForKey("library", "ArrowUp")).toBe("score");
    expect(sectionForKey("score", "ArrowUp")).toBe("ui");
    expect(sectionForKey("ui", "ArrowUp")).toBe("keys");
    expect(sectionForKey("keys", "ArrowUp")).toBe("library");
    expect(sectionForKey("score", "ArrowLeft")).toBe("ui");
  });

  it("jumps to the ends with Home and End", () => {
    expect(sectionForKey("keys", "Home")).toBe("ui");
    expect(sectionForKey("ui", "End")).toBe("keys");
  });

  it("ignores other keys", () => {
    expect(sectionForKey("score", "Enter")).toBeNull();
    expect(sectionForKey("score", "Tab")).toBeNull();
    expect(sectionForKey("score", "a")).toBeNull();
  });
});
