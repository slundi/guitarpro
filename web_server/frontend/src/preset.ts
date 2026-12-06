// Presets (Part 12.2): an optional instrument and an effect chain from the
// user's gear, each with the control values the user set — a control left
// alone follows its gear's default. Values are keyed by control id, which
// survives renaming a control. Pure logic; DOM in presetPage.ts.

import { fold } from "./domKit";
import {
  type Control,
  type ControlValue,
  type GearItem,
  type GearKind,
  controlAccepts,
  controlDefault,
  fillsChain,
  fillsInstrument,
} from "./gear";
import { lang, t } from "./i18n";

export interface PresetGear {
  gear_id: number;
  /** In the chain: switched on (the instrument always is). */
  enabled: boolean;
  /** By control id. */
  values: Record<string, ControlValue>;
}

export interface PresetSpec {
  instrument: PresetGear | null;
  /** In signal order. */
  chain: PresetGear[];
  notes: string;
}

export interface Preset {
  id: number;
  name: string;
  spec: PresetSpec;
  added_at: number;
}

/** Limits shared with the server (service/presets.rs). */
export const PRESET_LIMITS = { name: 120, notes: 2000, chain: 32 } as const;

export function emptyPresetSpec(): PresetSpec {
  return { instrument: null, chain: [], notes: "" };
}

export function clonePresetSpec(spec: PresetSpec): PresetSpec {
  return JSON.parse(JSON.stringify(spec)) as PresetSpec;
}

export function entryFor(item: GearItem): PresetGear {
  return { gear_id: item.id, enabled: true, values: {} };
}

/** The names of the presets using gear item `gearId` — all of them for
 * `newKind` null (a removal), else those that need the role `newKind`
 * can't fill (a change of kind). */
export function presetsUsing(presets: readonly Preset[], gearId: number, newKind: GearKind | null): string[] {
  const names: string[] = [];
  for (const preset of presets) {
    const asInstrument = preset.spec.instrument?.gear_id === gearId;
    const inChain = preset.spec.chain.some((entry) => entry.gear_id === gearId);
    if (!asInstrument && !inChain) continue;
    const blocked = newKind === null
      || (asInstrument && !fillsInstrument(newKind))
      || (!asInstrument && inChain && !fillsChain(newKind));
    if (blocked) names.push(preset.name);
  }
  return names;
}

/** The gear that can be the instrument, and the gear that can go in the
 * chain (not already in `spec`). */
export function instrumentChoices(gear: readonly GearItem[]): GearItem[] {
  return gear.filter((item) => fillsInstrument(item.kind));
}

export function chainChoices(gear: readonly GearItem[], spec: PresetSpec): GearItem[] {
  const used = new Set([spec.instrument?.gear_id, ...spec.chain.map((entry) => entry.gear_id)]);
  return gear.filter((item) => fillsChain(item.kind) && !used.has(item.id));
}

/** One control of an entry: its value, and whether the preset sets it (else
 * it's the gear's default). */
export interface ResolvedValue {
  control: Control;
  value: ControlValue;
  set: boolean;
}

/** An entry against its gear: each control's value, and how many set values
 * no longer fit (a control removed, retyped, a position renamed). */
export function resolveEntry(entry: PresetGear, item: GearItem): { values: ResolvedValue[]; stale: number } {
  const values = item.spec.controls.map((control): ResolvedValue => {
    const value = entry.values[String(control.id)];
    return value !== undefined && controlAccepts(control, value)
      ? { control, value, set: true }
      : { control, value: controlDefault(control), set: false };
  });
  const fitting = new Set(values.filter((resolved) => resolved.set).map((resolved) => String(resolved.control.id)));
  const stale = Object.keys(entry.values).filter((key) => !fitting.has(key)).length;
  return { values, stale };
}

/** `entry` without the values that no longer fit its gear. */
export function cleanEntry(entry: PresetGear, item: GearItem): PresetGear {
  const values: Record<string, ControlValue> = {};
  for (const resolved of resolveEntry(entry, item).values) {
    if (resolved.set) values[String(resolved.control.id)] = resolved.value;
  }
  return { ...entry, values };
}

/** What to save: stale values dropped, the instrument on. Entries whose
 * gear is gone stay (the check reports them). */
export function cleanSpec(spec: PresetSpec, gear: ReadonlyMap<number, GearItem>): PresetSpec {
  const clean = (entry: PresetGear): PresetGear => {
    const item = gear.get(entry.gear_id);
    return item ? cleanEntry(entry, item) : entry;
  };
  return {
    instrument: spec.instrument ? { ...clean(spec.instrument), enabled: true } : null,
    chain: spec.chain.map(clean),
    notes: spec.notes.trim(),
  };
}

/** What's wrong with a preset before saving it, or `null` (the server's
 * checks, worded for the UI). `others`: the other presets, for the name. */
export function presetProblem(
  name: string,
  spec: PresetSpec,
  gear: ReadonlyMap<number, GearItem>,
  others: readonly Preset[],
): string | null {
  const trimmed = name.trim();
  if (!trimmed) return t("preset.problem.name");
  if (trimmed.length > PRESET_LIMITS.name) return t("preset.problem.nameLong", { max: PRESET_LIMITS.name });
  const taken = others.find((preset) => fold(preset.name) === fold(trimmed));
  if (taken) return t("preset.problem.nameTaken", { name: taken.name });
  if (spec.instrument) {
    const item = gear.get(spec.instrument.gear_id);
    if (!item) return t("preset.problem.missingGear");
    if (!fillsInstrument(item.kind)) return t("preset.problem.notInstrument", { name: item.name });
  }
  if (spec.chain.length > PRESET_LIMITS.chain) return t("preset.problem.chainLong", { max: PRESET_LIMITS.chain });
  const seen = new Set<number>(spec.instrument ? [spec.instrument.gear_id] : []);
  for (const entry of spec.chain) {
    const item = gear.get(entry.gear_id);
    if (!item) return t("preset.problem.missingGear");
    if (!fillsChain(item.kind)) return t("preset.problem.notInChain", { name: item.name });
    if (seen.has(entry.gear_id)) return t("preset.problem.twice", { name: item.name });
    seen.add(entry.gear_id);
  }
  if (spec.notes.trim().length > PRESET_LIMITS.notes) return t("preset.problem.notesLong", { max: PRESET_LIMITS.notes });
  return null;
}

/** A value as shown: "7.5 ms", "on", "Bridge". */
export function valueText(control: Control, value: ControlValue): string {
  if (typeof value === "boolean") return value ? t("gear.on") : t("gear.off");
  if (typeof value === "number") {
    const number = value.toLocaleString(lang());
    return control.type === "dial" && control.unit ? `${number} ${control.unit}` : number;
  }
  return value;
}

/** An entry's set values: "Drive 7.5 · Boost on"; "defaults" when none. */
export function entrySummary(entry: PresetGear, item: GearItem): string {
  const set = resolveEntry(entry, item).values.filter((resolved) => resolved.set);
  if (set.length === 0) return t("preset.allDefaults");
  return set.map((resolved) => `${resolved.control.name} ${valueText(resolved.control, resolved.value)}`).join(" · ");
}

/** A list row's subtitle: "PRS → DS-1 → (Delay) → Combo", switched-off
 * effects in brackets. */
export function presetSubtitle(preset: Preset, gear: ReadonlyMap<number, GearItem>): string {
  const name = (entry: PresetGear): string => gear.get(entry.gear_id)?.name ?? t("preset.missing");
  const parts = preset.spec.chain.map((entry) => (entry.enabled ? name(entry) : `(${name(entry)})`));
  if (preset.spec.instrument) parts.unshift(name(preset.spec.instrument));
  return parts.length > 0 ? parts.join(" → ") : t("preset.empty");
}

/** The name a copy asks for (the server adds " 2"… when taken). */
export function copyPresetName(name: string): string {
  const wanted = t("preset.copyName", { name });
  return wanted.length > PRESET_LIMITS.name ? wanted.slice(0, PRESET_LIMITS.name) : wanted;
}

/** By name, folded. */
export function sortPresets(presets: readonly Preset[]): Preset[] {
  return [...presets].sort((left, right) => fold(left.name).localeCompare(fold(right.name)) || left.id - right.id);
}
