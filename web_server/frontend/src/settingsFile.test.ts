import { describe, expect, it } from "vitest";

import { defaultChordRules } from "./chords";
import {
  type DialogSettings,
  type SettingsChoices,
  SETTINGS_FORMAT,
  exportSettings,
  importSettings,
  listForToast,
} from "./settingsFile";

const choices: SettingsChoices = {
  language: ["auto", "en", "fr"],
  uiTheme: ["dark", "light"],
  scoreTheme: ["white", "light", "warm", "dark"],
  notation: ["notation-tab", "notation", "tab"],
  layout: ["page", "horizontal"],
  gameColors: ["off", "string", "pitch", "finger"],
  zoom: { min: 50, max: 200, step: 10 },
  styleIconsFrom: { min: 1, max: 100 },
};

const defaults = (): DialogSettings => ({
  language: "auto",
  uiTheme: "dark",
  scoreTheme: "white",
  notation: "notation-tab",
  layout: "page",
  zoom: 100,
  gameColors: "off",
  styleIconsFrom: 10,
  hidePercussionOnOpen: false,
  chords: defaultChordRules(),
  soundFont: "",
  renamePattern: "",
});

const custom = (): DialogSettings => {
  const chords = defaultChordRules();
  chords.groups.minor = "name";
  chords.exceptions = [{ root: 11, suffix: "m", display: "diagram" }];
  return {
    language: "fr",
    uiTheme: "light",
    scoreTheme: "warm",
    notation: "tab",
    layout: "horizontal",
    zoom: 130,
    gameColors: "finger",
    styleIconsFrom: 25,
    hidePercussionOnOpen: true,
    chords,
    soundFont: "/sf/piano.sf2",
    renamePattern: "{artist} - {title}",
  };
};

function imported(text: string, base = defaults()) {
  const result = importSettings(text, base, choices);
  if (!result.ok) throw new Error(`import failed: ${result.error}`);
  return result.imported;
}

describe("settings file", () => {
  it("round-trips every setting with nothing defaulted or ignored", () => {
    const { settings, defaulted, ignored } = imported(exportSettings(custom()));
    expect(settings).toEqual(custom());
    expect(defaulted).toEqual([]);
    expect(ignored).toEqual([]);
  });

  it("writes one object per dialog section", () => {
    const file = JSON.parse(exportSettings(custom()));
    expect(file.format).toBe(SETTINGS_FORMAT);
    expect(file.version).toBe(1);
    expect(Object.keys(file.ui)).toEqual(["language", "uiTheme"]);
    expect(file.score.chords.exceptions).toEqual([{ root: 11, suffix: "m", display: "diagram" }]);
    expect(file.library).toEqual({ renamePattern: "{artist} - {title}" });
  });

  it("leaves the rename pattern out when the server can't rename", () => {
    const file = JSON.parse(exportSettings({ ...custom(), renamePattern: null }));
    expect(file.library).toEqual({});
  });

  it("sets a missing setting to its default", () => {
    const text = JSON.stringify({ format: SETTINGS_FORMAT, version: 1, ui: { uiTheme: "light" } });
    const { settings, defaulted } = imported(text);
    expect(settings).toEqual({ ...defaults(), uiTheme: "light" });
    expect(defaulted).toContain("ui.language");
    expect(defaulted).toContain("score.zoom");
    expect(defaulted).toContain("score.chords");
    expect(defaulted).toContain("library.renamePattern");
    expect(defaulted).not.toContain("ui.uiTheme");
  });

  it("defaults a value that no longer exists or is out of range", () => {
    const text = JSON.stringify({
      format: SETTINGS_FORMAT,
      version: 1,
      ui: { language: "de", uiTheme: "dark" },
      score: {
        scoreTheme: "sepia",
        notation: "tab",
        layout: 3,
        zoom: 500,
        gameColors: "pitch",
        styleIconsFrom: 0,
        hidePercussionOnOpen: "yes",
        soundFont: 42,
        chords: { groups: { minor: "diagrams", major: "name" }, exceptions: [] },
      },
      library: { renamePattern: ["x"] },
    });
    const { settings, defaulted } = imported(text);
    expect(settings).toEqual({
      ...defaults(),
      notation: "tab",
      gameColors: "pitch",
      chords: { ...defaultChordRules(), groups: { ...defaultChordRules().groups, major: "name" } },
    });
    expect(defaulted).toEqual(
      expect.arrayContaining([
        "ui.language",
        "score.scoreTheme",
        "score.layout",
        "score.zoom",
        "score.styleIconsFrom",
        "score.hidePercussionOnOpen",
        "score.soundFont",
        "library.renamePattern",
        "score.chords.groups.minor",
        "score.chords.groups.sus",
      ]),
    );
    expect(defaulted).not.toContain("score.chords.groups.major");
    expect(defaulted).not.toContain("score.chords.exceptions");
  });

  it("snaps the zoom to the slider's steps", () => {
    const text = JSON.stringify({ format: SETTINGS_FORMAT, score: { zoom: 124 } });
    expect(imported(text).settings.zoom).toBe(120);
  });

  it("ignores keys the dialog doesn't know, and invalid chord exceptions", () => {
    const text = JSON.stringify({
      format: SETTINGS_FORMAT,
      version: 2,
      extra: true,
      ui: { language: "en", fontSize: 3 },
      score: { chords: { groups: {}, exceptions: [{ root: 2, suffix: "m", display: "off" }, { root: 2, suffix: "m13", display: "off" }], colors: 1 } },
      playback: {},
    });
    const { settings, ignored } = imported(text);
    expect(settings.language).toBe("en");
    expect(settings.chords.exceptions).toEqual([{ root: 2, suffix: "m", display: "off" }]);
    expect(ignored).toEqual(["extra", "playback", "ui.fontSize", "score.chords.colors", "score.chords.exceptions[1]"]);
  });

  it("ignores the rename pattern when the server can't rename", () => {
    const { settings, ignored, defaulted } = imported(exportSettings(custom()), { ...defaults(), renamePattern: null });
    expect(settings.renamePattern).toBeNull();
    expect(ignored).toEqual(["library.renamePattern"]);
    expect(defaulted).toEqual([]);
  });

  it("refuses what isn't a settings file", () => {
    expect(importSettings("{", defaults(), choices)).toEqual({ ok: false, error: "json" });
    expect(importSettings("[]", defaults(), choices)).toEqual({ ok: false, error: "format" });
    expect(importSettings(JSON.stringify({ ui: {} }), defaults(), choices)).toEqual({ ok: false, error: "format" });
    expect(importSettings(JSON.stringify({ format: "other" }), defaults(), choices)).toEqual({ ok: false, error: "format" });
  });

  it("imports a file with only its format: every setting at its default", () => {
    const { settings, defaulted } = imported(JSON.stringify({ format: SETTINGS_FORMAT }));
    expect(settings).toEqual(defaults());
    expect(defaulted).toHaveLength(12);
  });

  it("shortens long lists for the toast", () => {
    expect(listForToast(["a", "b"])).toBe("a, b");
    expect(listForToast(["a", "b", "c", "d"], 2)).toBe("a, b (+2)");
  });
});
