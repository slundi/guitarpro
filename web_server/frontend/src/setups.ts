// Track setups (Part 12.3): how a track of a score on disk is played with
// the user's presets — named, one default per track, made of parts (from a
// bar, a preset and the values it changes: control values, chain effects on
// or off). Pure logic: finding a setup's track again, the part at a bar,
// what a part resolves to, the checks, the print block's content. DOM in
// setupsView.ts.

import { fold } from "./domKit";
import { type Control, type ControlValue, type GearItem, controlAccepts } from "./gear";
import { t } from "./i18n";
import { type Preset, type PresetGear, resolveEntry, valueText } from "./preset";

export interface PartOverride {
  gear_id: number;
  /** A chain effect switched on or off; absent: as in the preset. */
  enabled?: boolean;
  /** By control id. */
  values: Record<string, ControlValue>;
}

export interface Part {
  /** 0-based bar index. */
  bar: number;
  preset_id: number;
  overrides: PartOverride[];
}

export interface Setup {
  id: number;
  path: string;
  track: number;
  track_name: string;
  name: string;
  is_default: boolean;
  parts: Part[];
  added_at: number;
}

export interface SetupBrief {
  id: number;
  track: number;
  track_name: string;
  name: string;
  is_default: boolean;
  parts: number;
  presets: number[];
}

export interface SetupFile {
  path: string;
  title: string;
  artist: string | null;
  exists: boolean;
  can_find: boolean;
  setups: SetupBrief[];
}

/** Limits shared with the server (service/setups.rs). */
export const SETUP_LIMITS = { name: 120, parts: 256 } as const;

/** The score's track a setup is for: same index and name, else the first
 * track with its name (tracks reordered), else its index (renamed); `null`
 * when the score has no such track. */
export function trackOf(setup: Pick<Setup, "track" | "track_name">, trackNames: readonly string[]): number | null {
  const name = setup.track_name.trim();
  if (trackNames[setup.track]?.trim() === name) return setup.track;
  if (name) {
    const byName = trackNames.findIndex((candidate) => candidate.trim() === name);
    if (byName >= 0) return byName;
  }
  return setup.track < trackNames.length ? setup.track : null;
}

/** The setups of track `index`, the default first. */
export function setupsOfTrack(setups: readonly Setup[], index: number, trackNames: readonly string[]): Setup[] {
  return setups
    .filter((setup) => trackOf(setup, trackNames) === index)
    .sort((left, right) => Number(right.is_default) - Number(left.is_default) || left.added_at - right.added_at || left.id - right.id);
}

/** The setup to show: the tab's choice if it's still there, else the
 * default, else the first. */
export function shownSetup(ofTrack: readonly Setup[], choice: number | undefined): Setup | null {
  return ofTrack.find((setup) => setup.id === choice) ?? ofTrack.find((setup) => setup.is_default) ?? ofTrack[0] ?? null;
}

/** The index of the part playing at bar `bar` (0-based): the last one
 * starting at or before it; -1 before the first (never, bar 1 has one). */
export function partIndexAt(parts: readonly Part[], bar: number): number {
  let found = -1;
  parts.forEach((part, index) => {
    if (part.bar <= bar) found = index;
  });
  return found;
}

/** Where a control's value comes from. */
export type ValueSource = "override" | "preset" | "default";

export interface ResolvedPartValue {
  control: Control;
  value: ControlValue;
  source: ValueSource;
}

export interface ResolvedPartEntry {
  /** `null`: the gear is gone. */
  item: GearItem | null;
  role: "instrument" | "chain";
  enabled: boolean;
  /** The part switches it on or off. */
  enabledOverride: boolean;
  values: ResolvedPartValue[];
}

/** A part over its preset: each gear item of the preset (instrument first,
 * then the chain) with its values — the part's override, else the preset's,
 * else the gear's default — and how many overrides no longer fit (gear out
 * of the preset, a value its control can't take, the instrument switched). */
export function resolvePart(part: Part, preset: Preset, gear: ReadonlyMap<number, GearItem>): { entries: ResolvedPartEntry[]; stale: number } {
  const overrides = new Map(part.overrides.map((entry) => [entry.gear_id, entry]));
  let fitting = 0;
  const resolve = (entry: PresetGear, role: "instrument" | "chain"): ResolvedPartEntry => {
    const item = gear.get(entry.gear_id) ?? null;
    const override = overrides.get(entry.gear_id);
    const canSwitch = role === "chain" && override?.enabled !== undefined;
    if (canSwitch) fitting++;
    const enabled = role === "instrument" ? true : canSwitch ? override?.enabled === true : entry.enabled;
    if (!item) return { item, role, enabled, enabledOverride: canSwitch, values: [] };
    const values = resolveEntry(entry, item).values.map((resolved): ResolvedPartValue => {
      const value = override?.values[String(resolved.control.id)];
      if (value !== undefined && controlAccepts(resolved.control, value)) {
        fitting++;
        return { control: resolved.control, value, source: "override" };
      }
      return { control: resolved.control, value: resolved.value, source: resolved.set ? "preset" : "default" };
    });
    return { item, role, enabled, enabledOverride: canSwitch, values };
  };
  const entries: ResolvedPartEntry[] = [];
  if (preset.spec.instrument) entries.push(resolve(preset.spec.instrument, "instrument"));
  for (const entry of preset.spec.chain) entries.push(resolve(entry, "chain"));
  const written = part.overrides.reduce((count, entry) => count + Object.keys(entry.values).length + (entry.enabled !== undefined ? 1 : 0), 0);
  return { entries, stale: written - fitting };
}

/** `part` without the overrides that no longer fit its preset (and without
 * empty ones), ready to save. */
export function cleanPart(part: Part, preset: Preset | undefined, gear: ReadonlyMap<number, GearItem>): Part {
  if (!preset) return { ...part, overrides: [] };
  const overrides: PartOverride[] = [];
  for (const entry of resolvePart(part, preset, gear).entries) {
    if (!entry.item) continue;
    const values: Record<string, ControlValue> = {};
    for (const resolved of entry.values) {
      if (resolved.source === "override") values[String(resolved.control.id)] = resolved.value;
    }
    const override: PartOverride = { gear_id: entry.item.id, values };
    if (entry.enabledOverride) override.enabled = entry.enabled;
    if (override.enabled !== undefined || Object.keys(values).length > 0) overrides.push(override);
  }
  return { bar: part.bar, preset_id: part.preset_id, overrides };
}

/** What a part changes, for the sidebar: "Drive 7 · Delay off"; "" when
 * nothing. */
export function overridesSummary(part: Part, preset: Preset | undefined, gear: ReadonlyMap<number, GearItem>): string {
  if (!preset) return "";
  const said: string[] = [];
  for (const entry of resolvePart(part, preset, gear).entries) {
    if (!entry.item) continue;
    if (entry.enabledOverride) said.push(`${entry.item.name} ${entry.enabled ? t("gear.on") : t("gear.off")}`);
    for (const resolved of entry.values) {
      if (resolved.source === "override") said.push(`${resolved.control.name} ${valueText(resolved.control, resolved.value)}`);
    }
  }
  return said.join(" · ");
}

/** A preset's name, or "Missing preset". */
export function presetName(presets: ReadonlyMap<number, Preset>, id: number): string {
  return presets.get(id)?.name ?? t("setups.missingPreset");
}

/** What's wrong with a setup before saving it, or `null` (the server's
 * checks, worded for the UI). `others`: the names of the track's other
 * setups. */
export function setupProblem(
  name: string,
  others: readonly string[],
  parts: readonly Part[],
  presets: ReadonlyMap<number, Preset>,
  measures: number,
): string | null {
  const trimmed = name.trim();
  if (!trimmed) return t("gear.problem.name");
  if (trimmed.length > SETUP_LIMITS.name) return t("gear.problem.nameLong", { max: SETUP_LIMITS.name });
  if (others.some((other) => fold(other) === fold(trimmed))) return t("setups.problem.nameTaken", { name: trimmed });
  if (parts.length === 0) return t("setups.problem.noPart");
  if (parts.length > SETUP_LIMITS.parts) return t("setups.problem.parts", { max: SETUP_LIMITS.parts });
  if (parts[0].bar !== 0) return t("setups.problem.firstBar");
  for (let index = 0; index < parts.length; index++) {
    const part = parts[index];
    if (index > 0 && part.bar <= parts[index - 1].bar) return t("setups.problem.order");
    if (!Number.isInteger(part.bar) || part.bar < 0 || part.bar >= measures) return t("setups.problem.bar", { bar: part.bar + 1, max: measures });
    if (!presets.has(part.preset_id)) return t("setups.problem.missingPreset");
  }
  return null;
}

/** `parts` with `part` put in bar order — replacing the one at `replace`
 * (its index) when given, or the one already at its bar. */
export function withPart(parts: readonly Part[], part: Part, replace: number | null): Part[] {
  const kept = parts.filter((existing, index) => index !== replace && existing.bar !== part.bar);
  return [...kept, part].sort((left, right) => left.bar - right.bar);
}

// ── Print ────────────────────────────────────────────────────────────────────

export interface LegendTrack {
  track: string;
  setup: string;
  parts: Array<{ bar: number; preset: string; changes: string }>;
}

export interface LegendPreset {
  name: string;
  /** "PRS — Pickup Bridge, Volume 10". */
  lines: string[];
  notes: string;
}

/** A gear item of a preset with all its values: "DS-1 — Drive 7, Level 5",
 * "(Delay — off)". */
function entryLine(entry: PresetGear, gear: ReadonlyMap<number, GearItem>, chain: boolean): string {
  const item = gear.get(entry.gear_id);
  if (!item) return t("preset.missing");
  const values = resolveEntry(entry, item).values.map((resolved) => `${resolved.control.name} ${valueText(resolved.control, resolved.value)}`);
  const line = values.length > 0 ? `${item.name} — ${values.join(", ")}` : item.name;
  return chain && !entry.enabled ? `(${line} — ${t("gear.off")})` : line;
}

/** The print block: per printed track its setup's parts, then every preset
 * they use in full. `shown`: the tracks printed with the setup each shows. */
export function legend(
  shown: ReadonlyArray<{ track: string; setup: Setup }>,
  presets: ReadonlyMap<number, Preset>,
  gear: ReadonlyMap<number, GearItem>,
): { tracks: LegendTrack[]; presets: LegendPreset[] } {
  const used: number[] = [];
  const tracks = shown.map(({ track, setup }): LegendTrack => ({
    track,
    setup: setup.name,
    parts: setup.parts.map((part) => {
      if (!used.includes(part.preset_id)) used.push(part.preset_id);
      return { bar: part.bar + 1, preset: presetName(presets, part.preset_id), changes: overridesSummary(part, presets.get(part.preset_id), gear) };
    }),
  }));
  const details = used.flatMap((id): LegendPreset[] => {
    const preset = presets.get(id);
    if (!preset) return [];
    const lines: string[] = [];
    if (preset.spec.instrument) lines.push(entryLine(preset.spec.instrument, gear, false));
    for (const entry of preset.spec.chain) lines.push(entryLine(entry, gear, true));
    return [{ name: preset.name, lines, notes: preset.spec.notes }];
  });
  return { tracks, presets: details };
}

// ── Import / export (Part 12.4) ──────────────────────────────────────────────

/** What an import (or a copy) did. */
export interface ImportReport {
  gear_added: number;
  gear_reused: number;
  presets_added: number;
  presets_reused: number;
  setups: Setup[];
  parts_dropped: number;
}

const pad = (value: number): string => String(value).padStart(2, "0");

/** The local time imports name things with: "2026-12-06 15:40:12". */
export function importStamp(date: Date): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

/** The export's file name: "Song - Lead - Live.guitar-io-setups.json",
 * without characters file systems refuse. */
export function exportFileName(title: string, track: string, setup: string): string {
  const parts = [title, track, setup].map((part) => part.trim()).filter((part) => part !== "");
  const base = parts.join(" - ").replace(/[\\/:*?"<>|\u0000-\u001f]+/g, "_").slice(0, 150) || "setup";
  return `${base}.guitar-io-setups.json`;
}

/** What an import did, in a line: "Live added · 2 gear (1 reused) · …". */
export function importSummary(report: ImportReport): string {
  const said: string[] = report.setups.map((setup) => t("transfer.setupAdded", { name: setup.name }));
  const gear = report.gear_added + report.gear_reused;
  if (gear > 0) said.push(t("transfer.gear", { count: gear, reused: report.gear_reused }));
  const presets = report.presets_added + report.presets_reused;
  if (presets > 0) said.push(t("transfer.presets", { count: presets, reused: report.presets_reused }));
  if (report.parts_dropped > 0) said.push(t("transfer.partsDropped", { count: report.parts_dropped }));
  return said.join(" · ");
}

/** The setups that can be copied, labelled "Title › Track › Setup". */
export function copyChoices(files: readonly SetupFile[]): Array<{ id: number; label: string }> {
  return files.flatMap((file) =>
    file.setups.map((setup) => ({ id: setup.id, label: `${file.title} › ${setup.track_name || setup.track + 1} › ${setup.name}` })),
  );
}

/** Where preset `presetId` is used: "Title › Track › Setup". */
export function presetUses(files: readonly SetupFile[], presetId: number): string[] {
  return files.flatMap((file) =>
    file.setups
      .filter((setup) => setup.presets.includes(presetId))
      .map((setup) => `${file.title} › ${setup.track_name || setup.track + 1} › ${setup.name}`),
  );
}
