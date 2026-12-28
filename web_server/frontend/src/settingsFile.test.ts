import { describe, expect, it } from "vitest";

import { defaultChordRules } from "./chords";
import { DEFAULT_KEYMAP, assignKey, assignRow } from "./keymap";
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
  scoreEngine: ["alphatab", "guitar-io"],
  notation: ["notation-tab", "notation", "tab"],
  layout: ["page", "horizontal"],
  gameColors: ["off", "string", "pitch", "finger"],
  zoom: { min: 50, max: 200, step: 10 },
  styleIconsFrom: { min: 1, max: 100 },
  asciiTabWidth: { min: 40, max: 200 },
};

const defaults = (): DialogSettings => ({
  language: "auto",
  uiTheme: "dark",
  scoreTheme: "white",
  scoreEngine: "alphatab",
  notation: "notation-tab",
  layout: "page",
  zoom: 100,
  gameColors: "off",
  fingerColors: ["#3498db", "#2ecc71", "#e67e22", "#e74c3c"],
  scaleDiagrams: "off",
  scaleOutside: false,
  scaleOutsideColor: "#9b59b6",
  styleIconsFrom: 10,
  asciiTabWidth: 80,
  hidePercussionOnOpen: false,
  chords: defaultChordRules(),
  soundFont: "",
  renamePattern: "",
  keys: DEFAULT_KEYMAP,
});

const custom = (): DialogSettings => {
  const chords = defaultChordRules();
  chords.groups.minor = "name";
  chords.exceptions = [{ root: 11, suffix: "m", display: "diagram" }];
  const ctrlJ = { key: "j", code: "KeyJ", ctrl: true, alt: false, shift: false };
  const jump = assignKey(DEFAULT_KEYMAP, "jump", 0, ctrlJ).keymap;
  const keys = assignRow(jump, "mixerMute", { row: "function", modifier: "none" }).keymap;
  return {
    language: "fr",
    uiTheme: "light",
    scoreTheme: "warm",
    scoreEngine: "guitar-io",
    notation: "tab",
    layout: "horizontal",
    zoom: 130,
    gameColors: "finger",
    fingerColors: ["#000000", "#111111", "#222222", "#333333"],
    scaleDiagrams: "changes",
    scaleOutside: true,
    scaleOutsideColor: "#444444",
    styleIconsFrom: 25,
    asciiTabWidth: 100,
    hidePercussionOnOpen: true,
    chords,
    soundFont: "/sf/piano.sf2",
    renamePattern: "{artist} - {title}",
    keys,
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
    expect(defaulted).toContain("keys");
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
        asciiTabWidth: 300,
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
        "score.asciiTabWidth",
        "score.fingerColors",
        "score.scaleDiagrams",
        "score.scaleOutside",
        "score.scaleOutsideColor",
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
    expect(defaulted).toHaveLength(19);
  });

  it("reads the shortcuts one by one: invalid ones default, a shared key stays with the file's", () => {
    const text = JSON.stringify({
      format: SETTINGS_FORMAT,
      keys: {
        loop: [{ key: "g", code: "KeyG" }],
        zoomIn: [{ key: "+", ctrl: "yes" }],
        mixerSolo: null,
        colors: [],
      },
    });
    const { settings, defaulted, ignored } = imported(text);
    expect(settings.keys.keys.loop).toEqual([{ key: "g", code: "KeyG", ctrl: false, alt: false, shift: false }]);
    // "g" was the jump's default: the file gave it to loop.
    expect(settings.keys.keys.jump).toEqual([]);
    expect(settings.keys.keys.zoomIn).toEqual(DEFAULT_KEYMAP.keys.zoomIn);
    expect(settings.keys.rows.mixerSolo).toBeNull();
    expect(defaulted).toContain("keys.zoomIn");
    expect(defaulted).toContain("keys.jump");
    expect(defaulted).not.toContain("keys.loop");
    expect(ignored).toEqual(expect.arrayContaining(["keys.colors", "keys.jump[0]"]));
  });

  it("shortens long lists for the toast", () => {
    expect(listForToast(["a", "b"])).toBe("a, b");
    expect(listForToast(["a", "b", "c", "d"], 2)).toBe("a, b (+2)");
  });
});
