// Settings › Score & tabs › Chords: how each chord group of the Chords
// overlay shows, and the chords shown otherwise than their group
// (exceptions). The fields show the rules given and are read back on Save;
// the rules themselves are in chords.ts.

import {
  CHORD_DISPLAYS,
  CHORD_GROUPS,
  type ChordDisplay,
  type ChordException,
  type ChordGroup,
  type ChordRules,
  defaultChordRules,
  rootLabel,
  uniqueExceptions,
} from "./chords";
import { t } from "./i18n";

const GROUP_LABELS: Record<ChordGroup, () => string> = {
  major: () => t("settings.chords.group.major"),
  minor: () => t("settings.chords.group.minor"),
  power: () => t("settings.chords.group.power"),
  sus: () => t("settings.chords.group.sus"),
  add: () => t("settings.chords.group.add"),
  seventh: () => t("settings.chords.group.seventh"),
  ninth: () => t("settings.chords.group.ninth"),
  dim: () => t("settings.chords.group.dim"),
  aug: () => t("settings.chords.group.aug"),
};

const DISPLAY_LABELS: Record<ChordDisplay, () => string> = {
  off: () => t("settings.chords.display.off"),
  name: () => t("settings.chords.display.name"),
  slash: () => t("settings.chords.display.slash"),
  diagram: () => t("settings.chords.display.diagram"),
};

/** A new exception: C major with its diagram. */
const NEW_EXCEPTION: ChordException = { root: 0, suffix: "", display: "diagram" };

export interface ChordSettingsFields {
  /** Where a row per group goes. */
  groups: HTMLElement;
  /** Where a row per exception goes. */
  exceptions: HTMLElement;
  /** Appends an exception row. */
  add: HTMLButtonElement;
}

function option(value: string, label: string): HTMLOptionElement {
  const element = document.createElement("option");
  element.value = value;
  element.textContent = label;
  return element;
}

function displaySelect(display: ChordDisplay, label: string): HTMLSelectElement {
  const select = document.createElement("select");
  select.className = "chord-display";
  select.setAttribute("aria-label", label);
  for (const value of CHORD_DISPLAYS) select.append(option(value, DISPLAY_LABELS[value]()));
  select.value = display;
  return select;
}

function exceptionRow(exception: ChordException): HTMLElement {
  const row = document.createElement("div");
  row.className = "chord-exception";

  const root = document.createElement("select");
  root.className = "chord-exception-root";
  root.setAttribute("aria-label", t("settings.chords.root"));
  for (let pitchClass = 0; pitchClass < 12; pitchClass++) root.append(option(String(pitchClass), rootLabel(pitchClass)));
  root.value = String(exception.root);

  // The types by group; major's has no suffix, so it's named.
  const type = document.createElement("select");
  type.className = "chord-exception-type";
  type.setAttribute("aria-label", t("settings.chords.type"));
  for (const { group, suffixes } of CHORD_GROUPS) {
    const optgroup = document.createElement("optgroup");
    optgroup.label = GROUP_LABELS[group]();
    for (const suffix of suffixes) optgroup.append(option(suffix, suffix === "" ? t("settings.chords.type.major") : suffix));
    type.append(optgroup);
  }
  type.value = exception.suffix;

  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "chord-exception-remove";
  remove.textContent = "✕";
  remove.title = t("settings.chords.removeException");
  remove.setAttribute("aria-label", t("settings.chords.removeException"));
  remove.addEventListener("click", () => row.remove());

  row.append(root, type, displaySelect(exception.display, t("settings.chords.display")), remove);
  return row;
}

/** Show `rules` in the fields. */
export function showChordRules(fields: ChordSettingsFields, rules: ChordRules): void {
  fields.groups.replaceChildren(
    ...CHORD_GROUPS.map(({ group }) => {
      const row = document.createElement("label");
      row.className = "chord-group";
      row.dataset.group = group;
      const name = document.createElement("span");
      name.textContent = GROUP_LABELS[group]();
      row.append(name, displaySelect(rules.groups[group], GROUP_LABELS[group]()));
      return row;
    }),
  );
  fields.exceptions.replaceChildren(...rules.exceptions.map(exceptionRow));
}

/** The rules the fields show (one exception per chord: the last row). */
export function readChordRules(fields: ChordSettingsFields): ChordRules {
  const rules = defaultChordRules();
  for (const row of fields.groups.querySelectorAll<HTMLElement>(".chord-group")) {
    const group = CHORD_GROUPS.find((entry) => entry.group === row.dataset.group)?.group;
    const display = row.querySelector<HTMLSelectElement>(".chord-display")?.value;
    if (group && display && (CHORD_DISPLAYS as readonly string[]).includes(display)) {
      rules.groups[group] = display as ChordDisplay;
    }
  }
  const exceptions = [...fields.exceptions.querySelectorAll<HTMLElement>(".chord-exception")].flatMap((row): ChordException[] => {
    const root = Number(row.querySelector<HTMLSelectElement>(".chord-exception-root")?.value);
    const suffix = row.querySelector<HTMLSelectElement>(".chord-exception-type")?.value;
    const display = row.querySelector<HTMLSelectElement>(".chord-display")?.value;
    if (!Number.isInteger(root) || suffix === undefined || !display || !(CHORD_DISPLAYS as readonly string[]).includes(display)) {
      return [];
    }
    return [{ root, suffix, display: display as ChordDisplay }];
  });
  rules.exceptions = uniqueExceptions(exceptions);
  return rules;
}

/** Wire the Add button (once). */
export function initChordSettings(fields: ChordSettingsFields): void {
  fields.add.addEventListener("click", () => {
    const row = exceptionRow(NEW_EXCEPTION);
    fields.exceptions.append(row);
    row.querySelector<HTMLSelectElement>(".chord-exception-root")?.focus();
  });
}
