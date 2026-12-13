/** Settings modal sections: which one is shown and how the keyboard moves
 * between them. The DOM wiring is in main.ts. */

export const SETTINGS_SECTIONS = ["ui", "score", "library", "keys"] as const;
export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

/** localStorage: the section Settings last showed, to reopen on it. */
export const PREF_SETTINGS_SECTION = "settingsSection";

export const DEFAULT_SETTINGS_SECTION: SettingsSection = "ui";

/** A stored or `data-section` value, else the first section. */
export function parseSettingsSection(value: string | null | undefined): SettingsSection {
  return SETTINGS_SECTIONS.find((section) => section === value) ?? DEFAULT_SETTINGS_SECTION;
}

/** The section a key moves to from `current` in the vertical section list
 * (ARIA tabs: arrows wrap around, Home/End go to the ends), or null when the
 * key isn't one of those. */
export function sectionForKey(current: SettingsSection, key: string): SettingsSection | null {
  const last = SETTINGS_SECTIONS.length - 1;
  const index = SETTINGS_SECTIONS.indexOf(current);
  switch (key) {
    case "ArrowDown":
    case "ArrowRight":
      return SETTINGS_SECTIONS[index === last ? 0 : index + 1];
    case "ArrowUp":
    case "ArrowLeft":
      return SETTINGS_SECTIONS[index === 0 ? last : index - 1];
    case "Home":
      return SETTINGS_SECTIONS[0];
    case "End":
      return SETTINGS_SECTIONS[last];
    default:
      return null;
  }
}
