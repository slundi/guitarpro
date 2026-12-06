import { afterEach, describe, expect, it } from "vitest";

import type { Control, GearItem, GearKind } from "./gear";
import { setLang } from "./i18n";
import type { Preset, PresetSpec } from "./preset";
import {
  type Part,
  type Setup,
  type SetupFile,
  cleanPart,
  copyChoices,
  exportFileName,
  importStamp,
  importSummary,
  legend,
  overridesSummary,
  partIndexAt,
  presetName,
  presetUses,
  resolvePart,
  setupProblem,
  setupsOfTrack,
  shownSetup,
  trackOf,
  withPart,
} from "./setups";

afterEach(() => setLang("en"));

const pickup: Control = { type: "selector", id: 1, name: "Pickup", options: ["Neck", "Bridge"], default: "Neck" };
const drive: Control = { type: "dial", id: 1, name: "Drive", min: 0, max: 10, step: 1, unit: "", default: 5 };
const time: Control = { type: "dial", id: 1, name: "Time", min: 20, max: 1000, step: 10, unit: "ms", default: 400 };

const item = (id: number, kind: GearKind, name: string, controls: Control[] = []): GearItem =>
  ({ id, kind, name, spec: { notes: "", controls }, added_at: id });
const guitar = item(1, "electric_guitar", "PRS", [pickup]);
const pedal = item(2, "effect", "DS-1", [drive]);
const delay = item(3, "effect", "Delay", [time]);
const gear = new Map([guitar, pedal, delay].map((entry) => [entry.id, entry]));

const preset = (id: number, name: string, spec: Partial<PresetSpec>): Preset =>
  ({ id, name, spec: { instrument: null, chain: [], notes: "", ...spec }, added_at: id });
const clean = preset(10, "Clean", {
  instrument: { gear_id: 1, enabled: true, values: {} },
  chain: [{ gear_id: 3, enabled: false, values: {} }],
});
const crunch = preset(11, "Crunch", {
  instrument: { gear_id: 1, enabled: true, values: { "1": "Bridge" } },
  chain: [{ gear_id: 2, enabled: true, values: { "1": 6 } }, { gear_id: 3, enabled: true, values: {} }],
  notes: "Amp on channel 2",
});
const presets = new Map([clean, crunch].map((entry) => [entry.id, entry]));

const setup = (id: number, track: number, trackName: string, name: string, extra: Partial<Setup> = {}): Setup => ({
  id,
  path: "/m/a.gp5",
  track,
  track_name: trackName,
  name,
  is_default: false,
  parts: [{ bar: 0, preset_id: 10, overrides: [] }],
  added_at: id,
  ...extra,
});

describe("trackOf", () => {
  const names = ["Lead", "Rhythm", "Bass"];

  it("index and name, else name, else index", () => {
    expect(trackOf({ track: 1, track_name: "Rhythm" }, names)).toBe(1);
    // Reordered: found by name.
    expect(trackOf({ track: 0, track_name: "Bass" }, names)).toBe(2);
    // Renamed: by index.
    expect(trackOf({ track: 1, track_name: "Guitar 2" }, names)).toBe(1);
    expect(trackOf({ track: 5, track_name: "Gone" }, names)).toBeNull();
  });

  it("lists a track's setups, the default first, and picks the shown one", () => {
    const all = [setup(1, 0, "Lead", "Studio"), setup(2, 0, "Lead", "Live", { is_default: true }), setup(3, 1, "Rhythm", "R")];
    const ofLead = setupsOfTrack(all, 0, names);
    expect(ofLead.map((entry) => entry.name)).toEqual(["Live", "Studio"]);
    expect(shownSetup(ofLead, undefined)?.name).toBe("Live");
    expect(shownSetup(ofLead, 1)?.name).toBe("Studio");
    // A choice that's gone falls back on the default.
    expect(shownSetup(ofLead, 99)?.name).toBe("Live");
    expect(shownSetup([], undefined)).toBeNull();
  });
});

describe("parts", () => {
  const parts: Part[] = [{ bar: 0, preset_id: 10, overrides: [] }, { bar: 8, preset_id: 11, overrides: [] }, { bar: 16, preset_id: 10, overrides: [] }];

  it("the part at a bar is the last one started", () => {
    expect([0, 7, 8, 15, 16, 40].map((bar) => partIndexAt(parts, bar))).toEqual([0, 0, 1, 1, 2, 2]);
    expect(partIndexAt([], 3)).toBe(-1);
  });

  it("adding or moving a part keeps bar order and replaces one at the same bar", () => {
    expect(withPart(parts, { bar: 4, preset_id: 11, overrides: [] }, null).map((part) => part.bar)).toEqual([0, 4, 8, 16]);
    expect(withPart(parts, { bar: 8, preset_id: 10, overrides: [] }, null).map((part) => [part.bar, part.preset_id])).toEqual([[0, 10], [8, 10], [16, 10]]);
    // Moving part 2 from bar 16 to bar 2.
    expect(withPart(parts, { bar: 2, preset_id: 10, overrides: [] }, 2).map((part) => part.bar)).toEqual([0, 2, 8]);
  });
});

describe("resolvePart", () => {
  it("override, else the preset's value, else the gear's default", () => {
    const part: Part = { bar: 0, preset_id: 11, overrides: [{ gear_id: 2, values: { "1": 8 } }, { gear_id: 3, enabled: false, values: {} }] };
    const { entries, stale } = resolvePart(part, crunch, gear);
    expect(stale).toBe(0);
    expect(entries.map((entry) => [entry.item?.name, entry.role, entry.enabled, entry.enabledOverride])).toEqual([
      ["PRS", "instrument", true, false],
      ["DS-1", "chain", true, false],
      ["Delay", "chain", false, true],
    ]);
    expect(entries.map((entry) => entry.values.map((value) => [value.value, value.source]))).toEqual([
      [["Bridge", "preset"]],
      [[8, "override"]],
      [[400, "default"]],
    ]);
  });

  it("counts overrides that no longer fit", () => {
    const part: Part = {
      bar: 0,
      preset_id: 10,
      overrides: [
        { gear_id: 2, values: { "1": 3 } },
        { gear_id: 1, enabled: false, values: { "1": "Middle" } },
        { gear_id: 3, values: { "1": 25 } },
      ],
    };
    expect(resolvePart(part, clean, gear).stale).toBe(4);
  });

  it("cleans a part down to what fits, and says what it changes", () => {
    const part: Part = {
      bar: 4,
      preset_id: 11,
      overrides: [{ gear_id: 2, values: { "1": 8, "9": 1 } }, { gear_id: 3, enabled: false, values: {} }, { gear_id: 99, values: { "1": 1 } }, { gear_id: 1, values: {} }],
    };
    expect(cleanPart(part, crunch, gear)).toEqual({
      bar: 4,
      preset_id: 11,
      overrides: [{ gear_id: 2, values: { "1": 8 } }, { gear_id: 3, enabled: false, values: {} }],
    });
    expect(cleanPart(part, undefined, gear).overrides).toEqual([]);
    expect(overridesSummary(part, crunch, gear)).toBe("Drive 8 · Delay off");
    expect(overridesSummary({ bar: 0, preset_id: 11, overrides: [] }, crunch, gear)).toBe("");
    setLang("fr");
    expect(overridesSummary(part, crunch, gear)).toBe("Drive 8 · Delay désactivé");
  });
});

describe("setupProblem", () => {
  const good: Part[] = [{ bar: 0, preset_id: 10, overrides: [] }, { bar: 4, preset_id: 11, overrides: [] }];

  it("passes a good setup", () => {
    expect(setupProblem("Live", ["Studio"], good, presets, 32)).toBeNull();
  });

  it("names what's wrong", () => {
    const cases: Array<[string, string[], Part[], string]> = [
      ["", [], good, "A name is needed."],
      ["studio", ["Studio"], good, "This track already has a setup named \"studio\"."],
      ["Live", [], [], "A setup needs at least one part."],
      ["Live", [], [{ bar: 2, preset_id: 10, overrides: [] }], "The first part starts at bar 1."],
      ["Live", [], [good[0], { bar: 0, preset_id: 11, overrides: [] }], "Two parts start at the same bar."],
      ["Live", [], [good[0], { bar: 40, preset_id: 11, overrides: [] }], "Bar 41 isn't in the score (1 to 32)."],
      ["Live", [], [{ bar: 0, preset_id: 99, overrides: [] }], "A part's preset is gone: pick another."],
    ];
    for (const [name, others, parts, message] of cases) expect(setupProblem(name, others, parts, presets, 32), message).toBe(message);
  });
});

describe("print legend", () => {
  it("lists each printed track's parts, then every preset used in full", () => {
    const live = setup(1, 0, "Lead", "Live", {
      parts: [{ bar: 0, preset_id: 10, overrides: [] }, { bar: 16, preset_id: 11, overrides: [{ gear_id: 2, values: { "1": 8 } }] }],
    });
    const data = legend([{ track: "Lead", setup: live }], presets, gear);
    expect(data.tracks).toEqual([
      { track: "Lead", setup: "Live", parts: [{ bar: 1, preset: "Clean", changes: "" }, { bar: 17, preset: "Crunch", changes: "Drive 8" }] },
    ]);
    expect(data.presets).toEqual([
      { name: "Clean", lines: ["PRS — Pickup Neck", "(Delay — Time 400 ms — off)"], notes: "" },
      { name: "Crunch", lines: ["PRS — Pickup Bridge", "DS-1 — Drive 6", "Delay — Time 400 ms"], notes: "Amp on channel 2" },
    ]);
  });

  it("names a missing preset", () => {
    expect(presetName(presets, 99)).toBe("Missing preset");
  });
});

describe("presetUses", () => {
  it("says where a preset is used", () => {
    const files: SetupFile[] = [{
      path: "/m/a.gp5",
      title: "Song",
      artist: null,
      exists: true,
      can_find: false,
      setups: [
        { id: 1, track: 0, track_name: "Lead", name: "Live", is_default: true, parts: 2, presets: [10, 11] },
        { id: 2, track: 2, track_name: "", name: "Studio", is_default: true, parts: 1, presets: [10] },
      ],
    }];
    expect(presetUses(files, 11)).toEqual(["Song › Lead › Live"]);
    expect(presetUses(files, 10)).toEqual(["Song › Lead › Live", "Song › 3 › Studio"]);
    expect(presetUses(files, 12)).toEqual([]);
  });
});

describe("import and export", () => {
  it("stamps imports with the local time", () => {
    expect(importStamp(new Date(2026, 11, 6, 9, 5, 3))).toBe("2026-12-06 09:05:03");
  });

  it("names the export file safely", () => {
    expect(exportFileName("Song", "Lead", "Live")).toBe("Song - Lead - Live.guitar-io-setups.json");
    expect(exportFileName("AC/DC: Back?", " ", "Live*")).toBe("AC_DC_ Back_ - Live_.guitar-io-setups.json");
    expect(exportFileName("", "", "")).toBe("setup.guitar-io-setups.json");
  });

  it("says what an import did", () => {
    const report = { gear_added: 1, gear_reused: 1, presets_added: 0, presets_reused: 1, setups: [setup(9, 0, "Lead", "Live")], parts_dropped: 2 };
    expect(importSummary(report)).toBe("\"Live\" added · 2 gear items (1 reused) · 1 preset (1 reused) · 2 parts left out");
    expect(importSummary({ gear_added: 0, gear_reused: 0, presets_added: 0, presets_reused: 0, setups: [], parts_dropped: 0 })).toBe("");
  });

  it("lists the setups to copy", () => {
    const files: SetupFile[] = [{
      path: "/m/a.gp5", title: "Song", artist: null, exists: true, can_find: false,
      setups: [{ id: 4, track: 1, track_name: "", name: "Live", is_default: true, parts: 1, presets: [] }],
    }];
    expect(copyChoices(files)).toEqual([{ id: 4, label: "Song › 2 › Live" }]);
  });
});
