// Settings › Export / Import: the Settings dialog's values as a JSON file.
//
// The file has one object per section of the dialog:
//
//   { "format": "guitar-io-settings", "version": 1,
//     "ui": { "language", "uiTheme" },
//     "score": { "scoreTheme", "scoreEngine", "notation", "layout", "zoom",
//                "fingerColors", "scaleDiagrams", "scaleOutside",
//                "scaleOutsideColor", "gameColors", "styleIconsFrom", "asciiTabWidth",
//                "hidePercussionOnOpen", "chords", "soundFont" },
//     "library": { "renamePattern" },
//     "keys": { "playPause": [{ "key", "code", "ctrl", "alt", "shift" }], …,
//               "mixerSolo": { "row", "modifier" } | null, … } }
//
// Importing reads every setting the dialog has: one missing from the file,
// or with a value that doesn't exist any more (an old option, a number out
// of range), gets its default; keys the dialog doesn't know are ignored.
// Both are listed, for the toast. Pure functions: no DOM, no storage.

import { fingerColorsFrom } from "./analysis";
import { SCALE_DIAGRAMS, outsideColorFrom } from "./renderer/scales";
import { type ChordRules, chordRulesFrom } from "./chords";
import { type Keymap, SHORTCUT_IDS, keymapFromJson, keymapToJson } from "./keymap";

export const SETTINGS_FORMAT = "guitar-io-settings";
export const SETTINGS_VERSION = 1;

/** Everything the Settings dialog holds. */
export interface DialogSettings {
  language: string;
  uiTheme: string;
  scoreTheme: string;
  /** Who draws the score. */
  scoreEngine: string;
  /** Notation + tab, notation, or tab. */
  notation: string;
  layout: string;
  /** Percent. */
  zoom: number;
  gameColors: string;
  /** Index, middle, ring, pinky, as `#rrggbb`. */
  fingerColors: string[];
  /** Where our renderer draws the scales' neck diagrams. */
  scaleDiagrams: string;
  scaleOutside: boolean;
  scaleOutsideColor: string;
  /** Percent of a track. */
  styleIconsFrom: number;
  /** Characters a line of Copy as ASCII tab may take. */
  asciiTabWidth: number;
  hidePercussionOnOpen: boolean;
  chords: ChordRules;
  /** Empty: automatic. */
  soundFont: string;
  /** `null` when the server can't rename (no --allow-edit): neither
   * exported nor imported. Empty: the server's default pattern. */
  renamePattern: string | null;
  /** Keyboard shortcuts. */
  keys: Keymap;
}

/** What a setting may be: the dialog's own options and ranges. */
export interface SettingsChoices {
  language: readonly string[];
  uiTheme: readonly string[];
  scoreTheme: readonly string[];
  scoreEngine: readonly string[];
  notation: readonly string[];
  layout: readonly string[];
  gameColors: readonly string[];
  zoom: { min: number; max: number; step: number };
  styleIconsFrom: { min: number; max: number };
  asciiTabWidth: { min: number; max: number };
}

/** The file for `settings`. */
export function exportSettings(settings: DialogSettings): string {
  const library = settings.renamePattern === null ? {} : { renamePattern: settings.renamePattern };
  return `${JSON.stringify(
    {
      format: SETTINGS_FORMAT,
      version: SETTINGS_VERSION,
      ui: { language: settings.language, uiTheme: settings.uiTheme },
      score: {
        scoreTheme: settings.scoreTheme,
        scoreEngine: settings.scoreEngine,
        notation: settings.notation,
        layout: settings.layout,
        zoom: settings.zoom,
        gameColors: settings.gameColors,
        fingerColors: settings.fingerColors,
        scaleDiagrams: settings.scaleDiagrams,
        scaleOutside: settings.scaleOutside,
        scaleOutsideColor: settings.scaleOutsideColor,
        styleIconsFrom: settings.styleIconsFrom,
        asciiTabWidth: settings.asciiTabWidth,
        hidePercussionOnOpen: settings.hidePercussionOnOpen,
        chords: settings.chords,
        soundFont: settings.soundFont,
      },
      library,
      keys: keymapToJson(settings.keys),
    },
    null,
    2,
  )}\n`;
}

export interface ImportedSettings {
  settings: DialogSettings;
  /** Settings at their default: missing, or no longer valid
   * ("score.zoom", "score.chords.groups.sus"). */
  defaulted: string[];
  /** What the file has that isn't used ("score.colors",
   * "score.chords.exceptions[2]", "library.renamePattern" when the server
   * can't rename). */
  ignored: string[];
}

/** Why a file isn't a settings file at all. */
export type ImportError = "json" | "format";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

const SECTION_KEYS: Record<string, readonly string[]> = {
  ui: ["language", "uiTheme"],
  score: ["scoreTheme", "scoreEngine", "notation", "layout", "zoom", "gameColors", "fingerColors", "scaleDiagrams", "scaleOutside", "scaleOutsideColor", "styleIconsFrom", "asciiTabWidth", "hidePercussionOnOpen", "chords", "soundFont"],
  library: ["renamePattern"],
  keys: SHORTCUT_IDS,
};
const TOP_KEYS = ["format", "version", ...Object.keys(SECTION_KEYS)];

/** The settings in `text`, a settings file: each one from the file when
 * it's valid, else from `defaults`. `defaults.renamePattern` null: the
 * server can't rename, the file's pattern is ignored. */
export function importSettings(
  text: string,
  defaults: DialogSettings,
  choices: SettingsChoices,
): { ok: true; imported: ImportedSettings } | { ok: false; error: ImportError } {
  let file: unknown;
  try {
    file = JSON.parse(text);
  } catch {
    return { ok: false, error: "json" };
  }
  if (!isRecord(file) || file.format !== SETTINGS_FORMAT) return { ok: false, error: "format" };

  const defaulted: string[] = [];
  const ignored: string[] = [];
  for (const key of Object.keys(file)) if (!TOP_KEYS.includes(key)) ignored.push(key);
  const sections: Record<string, Record<string, unknown>> = {};
  for (const [section, keys] of Object.entries(SECTION_KEYS)) {
    const found = file[section];
    sections[section] = isRecord(found) ? found : {};
    for (const key of Object.keys(sections[section])) if (!keys.includes(key)) ignored.push(`${section}.${key}`);
  }

  /** The file's `section.key` when `valid` says so, else the default. */
  function read<T>(section: string, key: string, fallback: T, valid: (value: unknown) => T | undefined): T {
    const value = sections[section][key];
    const accepted = value === undefined ? undefined : valid(value);
    if (accepted === undefined) {
      defaulted.push(`${section}.${key}`);
      return fallback;
    }
    return accepted;
  }
  const oneOf = (options: readonly string[]) => (value: unknown) =>
    typeof value === "string" && options.includes(value) ? value : undefined;
  const anyText = (value: unknown) => (typeof value === "string" ? value : undefined);

  const zoom = choices.zoom;
  const styles = choices.styleIconsFrom;
  const tabWidth = choices.asciiTabWidth;
  const settings: DialogSettings = {
    language: read("ui", "language", defaults.language, oneOf(choices.language)),
    uiTheme: read("ui", "uiTheme", defaults.uiTheme, oneOf(choices.uiTheme)),
    scoreTheme: read("score", "scoreTheme", defaults.scoreTheme, oneOf(choices.scoreTheme)),
    scoreEngine: read("score", "scoreEngine", defaults.scoreEngine, oneOf(choices.scoreEngine)),
    notation: read("score", "notation", defaults.notation, oneOf(choices.notation)),
    layout: read("score", "layout", defaults.layout, oneOf(choices.layout)),
    // Between the slider's ends, on one of its steps.
    zoom: read("score", "zoom", defaults.zoom, (value) =>
      typeof value === "number" && value >= zoom.min && value <= zoom.max
        ? zoom.min + Math.round((value - zoom.min) / zoom.step) * zoom.step
        : undefined),
    gameColors: read("score", "gameColors", defaults.gameColors, oneOf(choices.gameColors)),
    fingerColors: read("score", "fingerColors", defaults.fingerColors, fingerColorsFrom),
    scaleDiagrams: read("score", "scaleDiagrams", defaults.scaleDiagrams, oneOf(SCALE_DIAGRAMS)),
    scaleOutside: read("score", "scaleOutside", defaults.scaleOutside, (value) =>
      typeof value === "boolean" ? value : undefined),
    scaleOutsideColor: read("score", "scaleOutsideColor", defaults.scaleOutsideColor, outsideColorFrom),
    styleIconsFrom: read("score", "styleIconsFrom", defaults.styleIconsFrom, (value) =>
      typeof value === "number" && Number.isInteger(value) && value >= styles.min && value <= styles.max ? value : undefined),
    asciiTabWidth: read("score", "asciiTabWidth", defaults.asciiTabWidth, (value) =>
      typeof value === "number" && Number.isInteger(value) && value >= tabWidth.min && value <= tabWidth.max ? value : undefined),
    hidePercussionOnOpen: read("score", "hidePercussionOnOpen", defaults.hidePercussionOnOpen, (value) =>
      typeof value === "boolean" ? value : undefined),
    chords: defaults.chords,
    soundFont: read("score", "soundFont", defaults.soundFont, anyText),
    renamePattern: defaults.renamePattern,
    keys: defaults.keys,
  };

  // The chord rules: each group and exception on its own.
  const chords = sections.score.chords;
  if (chords === undefined) {
    defaulted.push("score.chords");
  } else {
    const found = chordRulesFrom(chords);
    settings.chords = found.rules;
    defaulted.push(...found.defaulted.map((path) => `score.chords.${path}`));
    ignored.push(...found.ignored.map((path) => `score.chords.${path}`));
  }

  // The shortcuts: each binding on its own; a key two share goes to one.
  if (file.keys === undefined) {
    defaulted.push("keys");
  } else {
    const found = keymapFromJson(sections.keys, defaults.keys);
    settings.keys = found.keymap;
    defaulted.push(...found.defaulted.map((path) => `keys.${path}`));
    ignored.push(...found.dropped.map((path) => `keys.${path}`));
  }

  if (defaults.renamePattern === null) {
    if (sections.library.renamePattern !== undefined) ignored.push("library.renamePattern");
  } else {
    settings.renamePattern = read("library", "renamePattern", defaults.renamePattern, anyText);
  }
  return { ok: true, imported: { settings, defaulted, ignored } };
}

/** `paths` for a toast: the first `max`, then how many more. */
export function listForToast(paths: readonly string[], max = 6): string {
  if (paths.length <= max) return paths.join(", ");
  return `${paths.slice(0, max).join(", ")} (+${paths.length - max})`;
}
