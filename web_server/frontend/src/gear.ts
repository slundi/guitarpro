// The user's gear (Part 12.1): instruments, effects, amps, each with its
// kind's fields and its controls (dials, switches, selectors — a guitar's
// pickup selector as much as a pedal's Drive). Pure logic: types, kind
// templates, the checks the server makes (so the message is in the UI's
// language), summaries. DOM in gearPage.ts.

import { type PlainKey, lang, t } from "./i18n";
import { pitchName } from "./instrument";

export const GEAR_KINDS = [
  "electric_guitar",
  "acoustic_guitar",
  "classical_guitar",
  "bass",
  "bowed_strings",
  "keyboard",
  "synth",
  "effect",
  "amp",
  "multi_effects",
  "other",
] as const;
export type GearKind = (typeof GEAR_KINDS)[number];

/** `id`: the server's, kept across edits (presets' values point at it); 0
 * for a control not saved yet. */
export type Control =
  | { type: "dial"; id: number; name: string; min: number; max: number; step: number; unit: string; default: number | null }
  | { type: "switch"; id: number; name: string; default: boolean }
  | { type: "selector"; id: number; name: string; options: string[]; default: string | null };
export type ControlType = Control["type"];

/** A control's value in a preset: a dial's number, a switch's state, a
 * selector's position. */
export type ControlValue = number | boolean | string;

export interface GearSpec {
  strings?: number;
  frets?: number;
  /** MIDI note numbers (60 = C4); both or neither. */
  lowest?: number;
  highest?: number;
  notes: string;
  controls: Control[];
  /** The server's (sent back as is). */
  next_control_id?: number;
}

export interface GearItem {
  id: number;
  kind: GearKind;
  name: string;
  spec: GearSpec;
  added_at: number;
}

/** Limits shared with the server (service/gear.rs). */
export const LIMITS = {
  name: 120,
  notes: 2000,
  controls: 64,
  controlName: 60,
  unit: 16,
  options: 64,
  strings: 18,
  frets: 36,
  dialSteps: 10_000,
} as const;

export function isGearKind(value: unknown): value is GearKind {
  return typeof value === "string" && (GEAR_KINDS as readonly string[]).includes(value);
}

export function hasStrings(kind: GearKind): boolean {
  return ["electric_guitar", "acoustic_guitar", "classical_guitar", "bass", "bowed_strings"].includes(kind);
}

export function hasFrets(kind: GearKind): boolean {
  return hasStrings(kind) && kind !== "bowed_strings";
}

export function hasKeys(kind: GearKind): boolean {
  return kind === "keyboard" || kind === "synth";
}

/** Can be a preset's instrument (service/gear.rs `fills_instrument`). */
export function fillsInstrument(kind: GearKind): boolean {
  return kind !== "effect" && kind !== "amp" && kind !== "multi_effects";
}

/** Can be in a preset's effect chain (`fills_chain`). */
export function fillsChain(kind: GearKind): boolean {
  return kind === "effect" || kind === "amp" || kind === "multi_effects" || kind === "other";
}

/** How far from a dial's step a value may be (float noise), as the server. */
const STEP_TOLERANCE = 1e-6;

/** Whether `control` can take `value` (Control::accepts on the server). */
export function controlAccepts(control: Control, value: ControlValue): boolean {
  if (control.type === "dial") {
    if (typeof value !== "number" || !Number.isFinite(value) || value < control.min || value > control.max) return false;
    const steps = (value - control.min) / control.step;
    return Math.abs(steps - Math.round(steps)) < STEP_TOLERANCE;
  }
  if (control.type === "switch") return typeof value === "boolean";
  return typeof value === "string" && control.options.includes(value);
}

/** A control's default as a value. */
export function controlDefault(control: Control): ControlValue {
  if (control.type === "dial") return control.default ?? control.min;
  if (control.type === "switch") return control.default;
  return control.default ?? control.options[0] ?? "";
}

export function kindLabel(kind: GearKind): string {
  return t(`gear.kind.${kind}`);
}

/** `spec` without the fields `kind` hasn't (on a change of kind). */
export function forKind(spec: GearSpec, kind: GearKind): GearSpec {
  const kept: GearSpec = { notes: spec.notes, controls: spec.controls };
  if (hasStrings(kind) && spec.strings !== undefined) kept.strings = spec.strings;
  if (hasFrets(kind) && spec.frets !== undefined) kept.frets = spec.frets;
  if (hasKeys(kind) && spec.lowest !== undefined && spec.highest !== undefined) {
    kept.lowest = spec.lowest;
    kept.highest = spec.highest;
  }
  return kept;
}

// ── Templates ────────────────────────────────────────────────────────────────

export interface GearTemplate {
  /** Stable, for the picker's value. */
  id: string;
  label: string;
  spec: GearSpec;
}

function dial(name: string, min = 0, max = 10, step = 1, unit = "", value: number | null = null): Control {
  return { type: "dial", id: 0, name, min, max, step, unit, default: value ?? min };
}

function selector(name: string, options: string[]): Control {
  return { type: "selector", id: 0, name, options, default: options[0] ?? null };
}

function toggle(name: string): Control {
  return { type: "switch", id: 0, name, default: false };
}

function template(id: string, label: PlainKey, spec: Partial<GearSpec>): GearTemplate {
  return { id, label: t(label), spec: { notes: "", controls: [], ...spec } };
}

const FIVE_WAY = ["1", "2", "3", "4", "5"] as const;

/** The starting points for a new item of `kind`, the empty one first.
 * Control names are in the UI's language: once created, they're the
 * user's text. */
export function templatesFor(kind: GearKind): GearTemplate[] {
  const blank = template("blank", "gear.template.blank", {});
  const volumeTone = [dial(t("gear.control.volume"), 0, 10, 1, "", 10), dial(t("gear.control.tone"), 0, 10, 1, "", 10)];
  switch (kind) {
    case "electric_guitar":
      return [
        { ...blank, spec: { ...blank.spec, strings: 6, frets: 22 } },
        template("hh3", "gear.template.twoHumbuckers", {
          strings: 6,
          frets: 22,
          controls: [
            selector(t("gear.control.pickup"), [t("gear.option.neck"), t("gear.option.both"), t("gear.option.bridge")]),
            ...volumeTone,
            toggle(t("gear.control.coilSplit")),
          ],
        }),
        template("sss5", "gear.template.threeSingles", {
          strings: 6,
          frets: 22,
          controls: [
            selector(t("gear.control.pickup"), FIVE_WAY.map((position) => t(`gear.option.fiveWay${position}`))),
            ...volumeTone,
          ],
        }),
      ];
    case "acoustic_guitar":
      return [
        { ...blank, spec: { ...blank.spec, strings: 6, frets: 20 } },
        template("piezo", "gear.template.withPickup", { strings: 6, frets: 20, controls: volumeTone }),
      ];
    case "classical_guitar":
      return [{ ...blank, spec: { ...blank.spec, strings: 6, frets: 19 } }];
    case "bass":
      return [
        { ...blank, spec: { ...blank.spec, strings: 4, frets: 20 } },
        template("jazz", "gear.template.twoPickupBass", {
          strings: 4,
          frets: 20,
          controls: [
            dial(t("gear.control.neckVolume"), 0, 10, 1, "", 10),
            dial(t("gear.control.bridgeVolume"), 0, 10, 1, "", 10),
            dial(t("gear.control.tone"), 0, 10, 1, "", 10),
          ],
        }),
      ];
    case "bowed_strings":
      return [{ ...blank, spec: { ...blank.spec, strings: 4 } }];
    case "keyboard":
      return [
        template("keys88", "gear.template.keys88", { lowest: 21, highest: 108 }),
        template("keys61", "gear.template.keys61", { lowest: 36, highest: 96 }),
        blank,
      ];
    case "synth":
      return [
        template("synth61", "gear.template.synthPrograms", {
          lowest: 36,
          highest: 96,
          controls: [dial(t("gear.control.bank"), 0, 127), dial(t("gear.control.program"), 1, 128)],
        }),
        blank,
      ];
    case "effect":
      return [
        blank,
        template("drive", "gear.template.drive", {
          controls: [dial(t("gear.control.drive"), 0, 10, 1, "", 5), dial(t("gear.control.tone"), 0, 10, 1, "", 5), dial(t("gear.control.level"), 0, 10, 1, "", 5)],
        }),
        template("delay", "gear.template.delay", {
          controls: [
            dial(t("gear.control.time"), 20, 1000, 10, "ms", 400),
            dial(t("gear.control.feedback"), 0, 10, 1, "", 3),
            dial(t("gear.control.mix"), 0, 10, 1, "", 3),
          ],
        }),
        template("reverb", "gear.template.reverb", {
          controls: [dial(t("gear.control.decay"), 0, 10, 1, "", 4), dial(t("gear.control.mix"), 0, 10, 1, "", 3)],
        }),
      ];
    case "amp":
      return [
        blank,
        template("amp2", "gear.template.twoChannelAmp", {
          controls: [
            selector(t("gear.control.channel"), [t("gear.option.clean"), t("gear.option.lead")]),
            dial(t("gear.control.gain"), 0, 10, 1, "", 5),
            dial(t("gear.control.bass"), 0, 10, 1, "", 5),
            dial(t("gear.control.middle"), 0, 10, 1, "", 5),
            dial(t("gear.control.treble"), 0, 10, 1, "", 5),
            dial(t("gear.control.master"), 0, 10, 1, "", 3),
          ],
        }),
      ];
    case "multi_effects":
      return [blank, template("presets", "gear.template.presets", { controls: [dial(t("gear.control.preset"), 1, 100)] })];
    case "other":
      return [blank];
  }
}

/** A fresh control of `type`, named `name`. */
export function newControl(type: ControlType, name: string): Control {
  if (type === "dial") return dial(name);
  if (type === "switch") return toggle(name);
  return selector(name, [t("gear.option.first"), t("gear.option.second")]);
}

/** The control changed to `type`, keeping its name and id (presets'
 * values that no longer fit are then left aside). */
export function withType(control: Control, type: ControlType): Control {
  return control.type === type ? control : { ...newControl(type, control.name), id: control.id };
}

// ── Checks (the server's, worded for the UI) ─────────────────────────────────

const fold = (text: string): string => text.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();

function controlProblem(control: Control): string | null {
  const name = control.name.trim();
  if (!name) return t("gear.problem.controlName");
  if (name.length > LIMITS.controlName) return t("gear.problem.controlNameLong", { name, max: LIMITS.controlName });
  if (control.type === "dial") {
    const { min, max, step } = control;
    if (![min, max, step].every(Number.isFinite) || min >= max) return t("gear.problem.dialRange", { name });
    if (step <= 0 || (max - min) / step > LIMITS.dialSteps) return t("gear.problem.dialStep", { name, max: LIMITS.dialSteps });
    if (control.unit.trim().length > LIMITS.unit) return t("gear.problem.unitLong", { name, max: LIMITS.unit });
    const value = control.default ?? min;
    if (!Number.isFinite(value) || value < min || value > max) return t("gear.problem.dialDefault", { name });
  }
  if (control.type === "selector") {
    const options = control.options.map((option) => option.trim());
    if (options.length < 2 || options.length > LIMITS.options) return t("gear.problem.positions", { name, max: LIMITS.options });
    const seen = new Set<string>();
    for (const option of options) {
      if (!option || option.length > LIMITS.controlName) return t("gear.problem.positionName", { name, max: LIMITS.controlName });
      if (seen.has(fold(option))) return t("gear.problem.positionTwice", { name, position: option });
      seen.add(fold(option));
    }
    if (control.default !== null && !options.includes(control.default.trim())) {
      return t("gear.problem.positionDefault", { name, position: control.default });
    }
  }
  return null;
}

/** What's wrong with an item before saving it, or `null`. */
export function gearProblem(kind: GearKind, name: string, spec: GearSpec): string | null {
  const trimmed = name.trim();
  if (!trimmed) return t("gear.problem.name");
  if (trimmed.length > LIMITS.name) return t("gear.problem.nameLong", { max: LIMITS.name });
  const kept = forKind(spec, kind);
  if (kept.strings !== undefined && !(Number.isInteger(kept.strings) && kept.strings >= 1 && kept.strings <= LIMITS.strings)) {
    return t("gear.problem.strings", { max: LIMITS.strings });
  }
  if (kept.frets !== undefined && !(Number.isInteger(kept.frets) && kept.frets >= 0 && kept.frets <= LIMITS.frets)) {
    return t("gear.problem.frets", { max: LIMITS.frets });
  }
  if (hasKeys(kind) && (spec.lowest === undefined) !== (spec.highest === undefined)) return t("gear.problem.keys");
  if (kept.lowest !== undefined && kept.highest !== undefined && !(kept.lowest < kept.highest && kept.highest <= 127)) {
    return t("gear.problem.keys");
  }
  if (spec.notes.trim().length > LIMITS.notes) return t("gear.problem.notesLong", { max: LIMITS.notes });
  if (spec.controls.length > LIMITS.controls) return t("gear.problem.controls", { max: LIMITS.controls });
  const names = new Set<string>();
  for (const control of spec.controls) {
    const problem = controlProblem(control);
    if (problem) return problem;
    const key = fold(control.name.trim());
    if (names.has(key)) return t("gear.problem.controlTwice", { name: control.name.trim() });
    names.add(key);
  }
  return null;
}

// ── Summaries ────────────────────────────────────────────────────────────────

const number = (value: number): string => value.toLocaleString(lang());

function withUnit(value: number, unit: string): string {
  return unit ? `${number(value)} ${unit}` : number(value);
}

/** One line per control: "Drive: 0–10, 5", "Coil split: off",
 * "Pickup: Neck · Both · Bridge (Neck)". */
export function controlSummary(control: Control): string {
  if (control.type === "dial") {
    const range = `${withUnit(control.min, control.unit)}–${withUnit(control.max, control.unit)}`;
    const value = withUnit(control.default ?? control.min, control.unit);
    return t("gear.summary.dial", { name: control.name, range, value });
  }
  if (control.type === "switch") {
    return t("gear.summary.switch", { name: control.name, value: control.default ? t("gear.on") : t("gear.off") });
  }
  return t("gear.summary.selector", { name: control.name, options: control.options.join(" · "), value: control.default ?? control.options[0] ?? "" });
}

/** A list row's subtitle: "6 strings · 22 frets · 4 controls",
 * "A0–C8 · 88 keys". */
export function gearSubtitle(item: GearItem): string {
  const parts: string[] = [];
  const { spec } = item;
  if (hasStrings(item.kind) && spec.strings !== undefined) parts.push(t("gear.strings", { count: spec.strings }));
  if (hasFrets(item.kind) && spec.frets !== undefined) parts.push(t("gear.frets", { count: spec.frets }));
  if (hasKeys(item.kind) && spec.lowest !== undefined && spec.highest !== undefined) {
    parts.push(`${pitchName(spec.lowest)}–${pitchName(spec.highest)}`, t("gear.keys", { count: spec.highest - spec.lowest + 1 }));
  }
  if (spec.controls.length > 0) parts.push(t("gear.controls", { count: spec.controls.length }));
  return parts.join(" · ");
}

/** The items by kind, in kind order then name (as the server lists them). */
export function groupByKind(items: readonly GearItem[]): Array<{ kind: GearKind; items: GearItem[] }> {
  return GEAR_KINDS.map((kind) => ({
    kind,
    items: items.filter((item) => item.kind === kind).sort((left, right) => fold(left.name).localeCompare(fold(right.name))),
  })).filter((group) => group.items.length > 0);
}

/** The name a copy asks for (the server adds " 2"… when taken). */
export function copyName(name: string): string {
  const wanted = t("gear.copyName", { name });
  return wanted.length > LIMITS.name ? wanted.slice(0, LIMITS.name) : wanted;
}

/** A deep copy, to edit without touching the listed item. */
export function cloneSpec(spec: GearSpec): GearSpec {
  return JSON.parse(JSON.stringify(spec)) as GearSpec;
}

/** Selector positions typed one per line. */
export function parseOptions(text: string): string[] {
  return text.split("\n").map((line) => line.trim()).filter((line) => line !== "");
}
