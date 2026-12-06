import { afterEach, describe, expect, it } from "vitest";

import type { Control, GearItem, GearKind } from "./gear";
import { setLang } from "./i18n";
import {
  type Preset,
  type PresetSpec,
  PRESET_LIMITS,
  chainChoices,
  cleanSpec,
  copyPresetName,
  emptyPresetSpec,
  entryFor,
  entrySummary,
  instrumentChoices,
  presetProblem,
  presetSubtitle,
  presetsUsing,
  resolveEntry,
  sortPresets,
  valueText,
} from "./preset";

afterEach(() => setLang("en"));

const pickup: Control = { type: "selector", id: 1, name: "Pickup", options: ["Neck", "Bridge"], default: "Neck" };
const volume: Control = { type: "dial", id: 2, name: "Volume", min: 0, max: 10, step: 1, unit: "", default: 10 };
const drive: Control = { type: "dial", id: 1, name: "Drive", min: 0, max: 10, step: 0.5, unit: "", default: 5 };
const boost: Control = { type: "switch", id: 2, name: "Boost", default: false };
const time: Control = { type: "dial", id: 1, name: "Time", min: 20, max: 1000, step: 10, unit: "ms", default: 400 };

const item = (id: number, kind: GearKind, name: string, controls: Control[] = []): GearItem =>
  ({ id, kind, name, spec: { notes: "", controls }, added_at: id });

const guitar = item(1, "electric_guitar", "PRS", [pickup, volume]);
const pedal = item(2, "effect", "DS-1", [drive, boost]);
const delay = item(3, "effect", "Delay", [time]);
const amp = item(4, "amp", "Combo");
const box = item(5, "other", "Looper");
const gear = [guitar, pedal, delay, amp, box];
const byId = new Map(gear.map((entry) => [entry.id, entry]));

const preset = (id: number, name: string, spec: Partial<PresetSpec> = {}): Preset =>
  ({ id, name, spec: { ...emptyPresetSpec(), ...spec }, added_at: id });

describe("choices", () => {
  it("instruments can be played, chain items not twice", () => {
    expect(instrumentChoices(gear).map((entry) => entry.name)).toEqual(["PRS", "Looper"]);
    const spec: PresetSpec = { instrument: entryFor(box), chain: [entryFor(pedal)], notes: "" };
    expect(chainChoices(gear, spec).map((entry) => entry.name)).toEqual(["Delay", "Combo"]);
  });
});

describe("resolveEntry", () => {
  it("takes set values that fit, else the gear's default", () => {
    const entry = { gear_id: 2, enabled: true, values: { "1": 7.5 } };
    const resolved = resolveEntry(entry, pedal);
    expect(resolved.values.map((value) => [value.control.name, value.value, value.set])).toEqual([
      ["Drive", 7.5, true],
      ["Boost", false, false],
    ]);
    expect(resolved.stale).toBe(0);
  });

  it("counts set values that no longer fit (removed control, off range, wrong type)", () => {
    const entry = { gear_id: 2, enabled: true, values: { "1": 7.3, "2": "yes", "9": 1 } };
    const resolved = resolveEntry(entry, pedal);
    expect(resolved.stale).toBe(3);
    expect(resolved.values.every((value) => !value.set)).toBe(true);
  });
});

describe("cleanSpec", () => {
  it("drops stale values, keeps the instrument on, trims the notes", () => {
    const spec: PresetSpec = {
      instrument: { gear_id: 1, enabled: false, values: { "1": "Bridge", "7": 3 } },
      chain: [{ gear_id: 2, enabled: false, values: { "1": 6, "2": true, "3": 1 } }, { gear_id: 99, enabled: true, values: { "1": 1 } }],
      notes: "  verse  ",
    };
    expect(cleanSpec(spec, byId)).toEqual({
      instrument: { gear_id: 1, enabled: true, values: { "1": "Bridge" } },
      chain: [{ gear_id: 2, enabled: false, values: { "1": 6, "2": true } }, { gear_id: 99, enabled: true, values: { "1": 1 } }],
      notes: "verse",
    });
  });
});

describe("presetProblem", () => {
  const good: PresetSpec = { instrument: entryFor(guitar), chain: [entryFor(pedal), entryFor(amp)], notes: "" };

  it("passes a good preset, and an empty one", () => {
    expect(presetProblem("Crunch", good, byId, [])).toBeNull();
    expect(presetProblem("Nothing", emptyPresetSpec(), byId, [])).toBeNull();
  });

  it("names what's wrong", () => {
    const cases: Array<[string, PresetSpec, Preset[], string]> = [
      [" ", good, [], "A name is needed."],
      ["x".repeat(PRESET_LIMITS.name + 1), good, [], "The name is longer than 120 characters."],
      ["crunch", good, [preset(9, "Crunch")], "There is already a preset named \"Crunch\"."],
      ["P", { ...good, instrument: entryFor(pedal) }, [], "\"DS-1\" can't be the instrument."],
      ["P", { ...good, chain: [entryFor(guitar)] }, [], "\"PRS\" can't be in the effect chain."],
      ["P", { ...good, chain: [entryFor(pedal), entryFor(pedal)] }, [], "\"DS-1\" is in the preset twice."],
      ["P", { instrument: entryFor(box), chain: [entryFor(box)], notes: "" }, [], "\"Looper\" is in the preset twice."],
      ["P", { ...good, chain: [{ gear_id: 99, enabled: true, values: {} }] }, [], "Some gear of this preset is gone: take it out."],
      ["P", { ...good, chain: Array.from({ length: PRESET_LIMITS.chain + 1 }, () => entryFor(amp)) }, [], "At most 32 items in the chain."],
      ["P", { ...good, notes: "n".repeat(PRESET_LIMITS.notes + 1) }, [], "The notes are longer than 2,000 characters."],
    ];
    for (const [name, spec, others, message] of cases) expect(presetProblem(name, spec, byId, others), message).toBe(message);
  });
});

describe("summaries", () => {
  it("show values with units and switch words", () => {
    expect(valueText(time, 400)).toBe("400 ms");
    expect(valueText(boost, true)).toBe("on");
    expect(valueText(pickup, "Bridge")).toBe("Bridge");
    setLang("fr");
    expect(valueText(drive, 7.5)).toBe("7,5");
    expect(valueText(boost, false)).toBe("désactivé");
  });

  it("list an entry's set values, or say defaults", () => {
    expect(entrySummary({ gear_id: 2, enabled: true, values: { "1": 7.5, "2": true } }, pedal)).toBe("Drive 7.5 · Boost on");
    expect(entrySummary(entryFor(pedal), pedal)).toBe("Defaults");
  });

  it("give a row's subtitle: instrument then chain, off items in brackets", () => {
    const crunch = preset(1, "Crunch", {
      instrument: entryFor(guitar),
      chain: [entryFor(pedal), { ...entryFor(delay), enabled: false }, { gear_id: 99, enabled: true, values: {} }],
    });
    expect(presetSubtitle(crunch, byId)).toBe("PRS → DS-1 → (Delay) → Missing gear");
    expect(presetSubtitle(preset(2, "Empty"), byId)).toBe("Empty");
  });
});

describe("presetsUsing", () => {
  const presets = [
    preset(1, "Crunch", { instrument: entryFor(guitar), chain: [entryFor(pedal)] }),
    preset(2, "Lead", { chain: [entryFor(pedal), entryFor(box)] }),
    preset(3, "Loop", { instrument: entryFor(box) }),
  ];

  it("lists every user for a removal", () => {
    expect(presetsUsing(presets, pedal.id, null)).toEqual(["Crunch", "Lead"]);
    expect(presetsUsing(presets, amp.id, null)).toEqual([]);
  });

  it("lists only the roles a new kind can't take", () => {
    expect(presetsUsing(presets, pedal.id, "amp")).toEqual([]);
    expect(presetsUsing(presets, pedal.id, "bass")).toEqual(["Crunch", "Lead"]);
    expect(presetsUsing(presets, guitar.id, "effect")).toEqual(["Crunch"]);
    // "Other" fills both: the Looper as instrument and in a chain.
    expect(presetsUsing(presets, box.id, "synth")).toEqual(["Lead"]);
    expect(presetsUsing(presets, box.id, "amp")).toEqual(["Loop"]);
  });
});

describe("names", () => {
  it("copy in the UI's language, sorted folded", () => {
    expect(copyPresetName("Crunch")).toBe("Crunch (copy)");
    expect(copyPresetName("x".repeat(PRESET_LIMITS.name))).toHaveLength(PRESET_LIMITS.name);
    expect(sortPresets([preset(1, "lead"), preset(2, "Écho"), preset(3, "Clean")]).map((entry) => entry.name))
      .toEqual(["Clean", "Écho", "lead"]);
  });
});
