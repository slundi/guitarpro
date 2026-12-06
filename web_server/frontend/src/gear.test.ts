import { afterEach, describe, expect, it } from "vitest";

import {
  type Control,
  GEAR_KINDS,
  type GearItem,
  type GearSpec,
  LIMITS,
  controlAccepts,
  controlDefault,
  controlSummary,
  copyName,
  fillsChain,
  fillsInstrument,
  forKind,
  gearProblem,
  gearSubtitle,
  groupByKind,
  hasFrets,
  hasKeys,
  hasStrings,
  isGearKind,
  kindLabel,
  newControl,
  parseOptions,
  templatesFor,
  withType,
} from "./gear";
import { setLang } from "./i18n";
import { fr } from "./locales/fr";

afterEach(() => setLang("en"));

const spec = (controls: Control[] = [], extra: Partial<GearSpec> = {}): GearSpec => ({ notes: "", controls, ...extra });
const dial = (name: string, min = 0, max = 10, step = 1, value: number | null = null): Control =>
  ({ type: "dial", id: 0, name, min, max, step, unit: "", default: value });
const item = (id: number, kind: GearItem["kind"], name: string, itemSpec = spec()): GearItem =>
  ({ id, kind, name, spec: itemSpec, added_at: id });

describe("kinds", () => {
  it("know their fields", () => {
    expect(hasStrings("bass") && hasFrets("bass")).toBe(true);
    expect(hasStrings("bowed_strings") && !hasFrets("bowed_strings")).toBe(true);
    expect(hasKeys("synth") && !hasStrings("synth")).toBe(true);
    expect(hasStrings("effect") || hasKeys("effect")).toBe(false);
    expect(isGearKind("amp")).toBe(true);
    expect(isGearKind("theremin")).toBe(false);
  });

  it("have a label in each language", () => {
    expect(kindLabel("electric_guitar")).toBe("Electric guitar");
    setLang("fr");
    expect(kindLabel("electric_guitar")).toBe("Guitare électrique");
  });

  it("drop the fields a new kind hasn't", () => {
    const guitar = spec([dial("Volume")], { strings: 6, frets: 22, notes: "n" });
    expect(forKind(guitar, "effect")).toEqual(spec([dial("Volume")], { notes: "n" }));
    expect(forKind(guitar, "bowed_strings")).toEqual(spec([dial("Volume")], { strings: 6, notes: "n" }));
    // Half a key range isn't kept.
    expect(forKind(spec([], { lowest: 21 }), "keyboard")).toEqual(spec());
    expect(forKind(spec([], { lowest: 21, highest: 108 }), "synth")).toMatchObject({ lowest: 21, highest: 108 });
  });
});

describe("templates", () => {
  it("every kind has some, all valid as they come", () => {
    for (const kind of GEAR_KINDS) {
      const templates = templatesFor(kind);
      expect(templates.length, kind).toBeGreaterThan(0);
      expect(new Set(templates.map((choice) => choice.id)).size, kind).toBe(templates.length);
      for (const choice of templates) {
        expect(gearProblem(kind, "X", choice.spec), `${kind} ${choice.id}`).toBeNull();
      }
    }
  });

  it("name their controls in the UI's language", () => {
    const guitar = templatesFor("electric_guitar").find((choice) => choice.id === "hh3");
    expect(guitar?.spec.controls.map((control) => control.name)).toEqual(["Pickup", "Volume", "Tone", "Coil split"]);
    setLang("fr");
    const french = templatesFor("electric_guitar").find((choice) => choice.id === "hh3");
    expect(french?.spec.controls[0]).toMatchObject({ name: "Micro", options: ["Manche", "Les deux", "Chevalet"], default: "Manche" });
  });

  it("are fresh copies", () => {
    const first = templatesFor("effect")[1];
    first.spec.controls.push(dial("Extra"));
    expect(templatesFor("effect")[1].spec.controls).toHaveLength(3);
  });
});

describe("controls", () => {
  it("new ones are valid, a type change keeps the name", () => {
    for (const type of ["dial", "switch", "selector"] as const) {
      const control = newControl(type, "K");
      expect(gearProblem("effect", "X", spec([control])), type).toBeNull();
    }
    const changed = withType(dial("Drive"), "selector");
    expect(changed).toMatchObject({ type: "selector", id: 0, name: "Drive" });
    const same = dial("Drive", 0, 5);
    expect(withType(same, "dial")).toBe(same);
  });

  it("selector positions are typed one per line", () => {
    expect(parseOptions(" Neck\n\nBoth \nBridge\n")).toEqual(["Neck", "Both", "Bridge"]);
  });

  it("a type change keeps the id (presets' values then left aside)", () => {
    expect(withType({ ...dial("Drive"), id: 7 }, "switch")).toEqual({ type: "switch", id: 7, name: "Drive", default: false });
  });

  it("accept values as the server does", () => {
    const halfSteps = dial("Drive", 0, 10, 0.5);
    expect(controlAccepts(halfSteps, 7.5)).toBe(true);
    expect(controlAccepts(halfSteps, 10)).toBe(true);
    expect(controlAccepts(halfSteps, 7.3)).toBe(false);
    expect(controlAccepts(halfSteps, 10.5)).toBe(false);
    expect(controlAccepts(halfSteps, true)).toBe(false);
    expect(controlAccepts(dial("Time", 20, 1000, 0.1), 400.3)).toBe(true);
    const onOff: Control = { type: "switch", id: 1, name: "On", default: true };
    expect(controlAccepts(onOff, false)).toBe(true);
    expect(controlAccepts(onOff, "on")).toBe(false);
    const pickup: Control = { type: "selector", id: 2, name: "Pickup", options: ["Neck", "Bridge"], default: null };
    expect(controlAccepts(pickup, "Bridge")).toBe(true);
    expect(controlAccepts(pickup, "Middle")).toBe(false);
    expect([controlDefault(dial("D", 2, 9)), controlDefault(onOff), controlDefault(pickup)]).toEqual([2, true, "Neck"]);
  });

  it("know which kinds fill which place in a preset", () => {
    expect(fillsInstrument("electric_guitar") && !fillsChain("electric_guitar")).toBe(true);
    expect(fillsChain("amp") && !fillsInstrument("amp")).toBe(true);
    expect(fillsInstrument("other") && fillsChain("other")).toBe(true);
  });
});

describe("gearProblem", () => {
  it("passes a good item", () => {
    expect(gearProblem("electric_guitar", "PRS", spec([dial("Volume")], { strings: 6, frets: 24 }))).toBeNull();
  });

  it("names what's wrong, in the UI's language", () => {
    const cases: Array<[Parameters<typeof gearProblem>, string]> = [
      [["effect", "  ", spec()], "A name is needed."],
      [["effect", "x".repeat(LIMITS.name + 1), spec()], "The name is longer than 120 characters."],
      [["bass", "B", spec([], { strings: 0 })], "Strings: 1 to 18."],
      [["bass", "B", spec([], { strings: 4.5 })], "Strings: 1 to 18."],
      [["bass", "B", spec([], { frets: 37 })], "Frets: 0 to 36."],
      [["synth", "S", spec([], { lowest: 40 })], "The key range needs both keys, the lowest below the highest."],
      [["synth", "S", spec([], { lowest: 60, highest: 40 })], "The key range needs both keys, the lowest below the highest."],
      [["effect", "E", spec([dial(" ")])], "Every control needs a name."],
      [["effect", "E", spec([dial("Drive", 5, 1)])], "\"Drive\": the minimum must be below the maximum."],
      [["effect", "E", spec([dial("Drive", 0, 10, Number.NaN)])], "\"Drive\": the minimum must be below the maximum."],
      [["effect", "E", spec([dial("Drive", 0, 10, 0)])], "\"Drive\": the step must be above 0, with at most 10,000 steps."],
      [["effect", "E", spec([dial("Drive", 0, 10, 1, 11)])], "\"Drive\": the default must be between the minimum and the maximum."],
      [["effect", "E", spec([dial("Drive"), dial("drive")])], "Two controls are named \"drive\"."],
      [["amp", "A", spec([{ type: "selector", id: 0, name: "Ch", options: ["Clean"], default: null }])], "\"Ch\": a selector has 2 to 64 positions."],
      [["amp", "A", spec([{ type: "selector", id: 0, name: "Ch", options: ["Clean", "CLEAN"], default: null }])], "\"Ch\": two positions are named \"CLEAN\"."],
      [["amp", "A", spec([{ type: "selector", id: 0, name: "Ch", options: ["Clean", "Lead"], default: "Crunch" }])], "\"Ch\": the default \"Crunch\" isn't one of its positions."],
    ];
    for (const [args, message] of cases) expect(gearProblem(...args), message).toBe(message);
  });

  it("ignores fields the kind hasn't (they're dropped on save)", () => {
    expect(gearProblem("effect", "E", spec([], { strings: 99, lowest: 3 }))).toBeNull();
  });

  it("speaks French", () => {
    setLang("fr");
    expect(gearProblem("effect", "", spec())).toBe("Un nom est nécessaire.");
  });
});

describe("summaries", () => {
  it("describe each control", () => {
    expect(controlSummary({ type: "dial", id: 0, name: "Time", min: 20, max: 1000, step: 10, unit: "ms", default: 400 }))
      .toBe("Time: 20 ms–1,000 ms, default 400 ms");
    expect(controlSummary(dial("Drive"))).toBe("Drive: 0–10, default 0");
    expect(controlSummary({ type: "switch", id: 0, name: "Boost", default: true })).toBe("Boost: switch, on by default");
    expect(controlSummary({ type: "selector", id: 0, name: "Pickup", options: ["Neck", "Bridge"], default: "Bridge" }))
      .toBe("Pickup: Neck · Bridge — default Bridge");
    setLang("fr");
    expect(controlSummary({ type: "dial", id: 0, name: "Gain", min: 0, max: 10, step: 0.5, unit: "", default: 7.5 }))
      .toBe("Gain : 0–10, par défaut 7,5");
  });

  it("give a row's subtitle", () => {
    expect(gearSubtitle(item(1, "electric_guitar", "PRS", spec([dial("V")], { strings: 6, frets: 24 }))))
      .toBe("6 strings · 24 frets · 1 control");
    expect(gearSubtitle(item(2, "keyboard", "Piano", spec([], { lowest: 21, highest: 108 })))).toBe("A0–C8 · 88 keys");
    expect(gearSubtitle(item(3, "effect", "Fuzz"))).toBe("");
    // Fields the kind hasn't don't show.
    expect(gearSubtitle(item(4, "effect", "Fuzz", spec([], { strings: 6 })))).toBe("");
  });
});

describe("groupByKind", () => {
  it("groups in kind order, names folded", () => {
    const groups = groupByKind([
      item(1, "effect", "Fuzz"),
      item(2, "electric_guitar", "PRS"),
      item(3, "effect", "écho"),
      item(4, "effect", "Delay"),
    ]);
    expect(groups.map((group) => [group.kind, group.items.map((entry) => entry.name)])).toEqual([
      ["electric_guitar", ["PRS"]],
      ["effect", ["Delay", "écho", "Fuzz"]],
    ]);
  });
});

describe("copyName", () => {
  it("asks for a copy name in the UI's language, within the limit", () => {
    expect(copyName("PRS")).toBe("PRS (copy)");
    setLang("fr");
    // The French word itself would trip the typos hook: compare with the catalog.
    expect(copyName("PRS")).toBe(fr["gear.copyName"].toString().replace("{name}", "PRS"));
    expect(copyName("PRS")).not.toBe("PRS (copy)");
    expect(copyName("x".repeat(LIMITS.name))).toHaveLength(LIMITS.name);
  });
});
