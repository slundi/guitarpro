import { describe, expect, it } from "vitest";

import {
  DEFAULT_KEYMAP,
  KEY_ACTIONS,
  type KeyEventLike,
  type KeyStroke,
  type Keymap,
  ROW_ACTIONS,
  SHORTCUT_IDS,
  actionFor,
  assignKey,
  assignRow,
  clearKey,
  isRowAction,
  keymapFromJson,
  keymapToJson,
  refusal,
  rowFor,
  rowLabel,
  rowPosition,
  sameStroke,
  strokeLabel,
  strokeOf,
  strokeParts,
} from "./keymap";

const NAMES = { ctrl: "Ctrl", alt: "Alt", shift: "Shift", space: "Space" };

function press(key: string, code: string, modifiers: Partial<KeyEventLike> = {}): KeyEventLike {
  return { key, code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...modifiers };
}

function stroke(key: string, code: string, modifiers: Partial<KeyStroke> = {}): KeyStroke {
  return { key, code, ctrl: false, alt: false, shift: false, ...modifiers };
}

describe("default keys", () => {
  it("are the keys the page had before they could change", () => {
    const cases: [KeyEventLike, string][] = [
      [press(" ", "Space"), "playPause"],
      [press("g", "KeyG"), "jump"],
      [press("e", "KeyE"), "editInfo"],
      [press("[", "BracketLeft"), "prevSection"],
      [press("]", "BracketRight"), "nextSection"],
      [press("+", "Equal", { shiftKey: true }), "zoomIn"],
      [press("=", "Equal"), "zoomIn"],
      [press("-", "Minus"), "zoomOut"],
      [press("_", "Minus", { shiftKey: true }), "zoomOut"],
      [press("t", "KeyT"), "mode"],
      [press("f", "KeyF"), "fingering"],
      [press("r", "KeyR"), "repeats"],
      [press("i", "KeyI"), "instrument"],
      [press("G", "KeyG", { shiftKey: true }), "game"],
      [press("T", "KeyT", { shiftKey: true }), "timeline"],
      [press("M", "KeyM", { shiftKey: true }), "mixer"],
      [press(",", "Comma"), "tempoDown"],
      [press(".", "Period"), "tempoUp"],
      [press("l", "KeyL"), "loop"],
      [press("m", "KeyM"), "metronome"],
      [press("L", "KeyL", { shiftKey: true }), "setLoop"],
      [press("?", "Slash", { shiftKey: true }), "help"],
    ];
    for (const [event, action] of cases) expect(actionFor(DEFAULT_KEYMAP, event)).toBe(action);
  });

  it("follow the layout's characters: ? on AZERTY is Shift+comma", () => {
    expect(actionFor(DEFAULT_KEYMAP, press("?", "KeyM", { shiftKey: true }))).toBe("help");
  });

  it("leave Ctrl, Alt and Cmd presses alone", () => {
    expect(actionFor(DEFAULT_KEYMAP, press("g", "KeyG", { ctrlKey: true }))).toBeNull();
    expect(actionFor(DEFAULT_KEYMAP, press("g", "KeyG", { altKey: true }))).toBeNull();
    expect(actionFor(DEFAULT_KEYMAP, press("g", "KeyG", { metaKey: true }))).toBeNull();
    expect(actionFor(DEFAULT_KEYMAP, press("Shift", "ShiftLeft", { shiftKey: true }))).toBeNull();
  });

  it("solo with 1–9 and mute with Shift, by position on the digit row or numpad", () => {
    expect(rowFor(DEFAULT_KEYMAP, press("1", "Digit1"))).toEqual({ action: "mixerSolo", position: 0 });
    expect(rowFor(DEFAULT_KEYMAP, press("&", "Digit1"))).toEqual({ action: "mixerSolo", position: 0 });
    expect(rowFor(DEFAULT_KEYMAP, press("(", "Digit9", { shiftKey: true }))).toEqual({ action: "mixerMute", position: 8 });
    expect(rowFor(DEFAULT_KEYMAP, press("3", "Numpad3"))).toEqual({ action: "mixerSolo", position: 2 });
    expect(rowFor(DEFAULT_KEYMAP, press("0", "Digit0"))).toBeNull();
    expect(rowFor(DEFAULT_KEYMAP, press("1", "Digit1", { ctrlKey: true }))).toBeNull();
    expect(rowFor(DEFAULT_KEYMAP, press("1", "Digit1", { metaKey: true }))).toBeNull();
  });

  it("have no key twice", () => {
    expect(keymapFromJson(keymapToJson(DEFAULT_KEYMAP))).toEqual({ keymap: DEFAULT_KEYMAP, defaulted: [], dropped: [] });
  });
});

describe("recording a key", () => {
  it("skips modifiers alone and the OS key", () => {
    expect(strokeOf(press("Control", "ControlLeft", { ctrlKey: true }))).toBeNull();
    expect(strokeOf(press("Dead", "BracketLeft"))).toBeNull();
    expect(strokeOf(press("", ""))).toBeNull();
    expect(strokeOf(press("k", "KeyK", { metaKey: true }))).toBeNull();
  });

  it("keeps Ctrl and Alt, but not when AltGr makes the character", () => {
    expect(strokeOf(press("k", "KeyK", { ctrlKey: true, altKey: true }))).toEqual(stroke("k", "KeyK", { ctrl: true, alt: true }));
    expect(strokeOf(press("[", "Digit5", { ctrlKey: true, altKey: true, altGraph: true }))).toEqual(stroke("[", "Digit5"));
  });

  it("refuses Esc and the browser's keys", () => {
    expect(refusal(stroke("Escape", "Escape"))).toBe("fixed");
    expect(refusal(stroke("Tab", "Tab"))).toBe("browser");
    expect(refusal(stroke("w", "KeyW", { ctrl: true }))).toBe("browser");
    expect(refusal(stroke("T", "KeyT", { ctrl: true, shift: true }))).toBe("browser");
    expect(refusal(stroke("PageDown", "PageDown", { ctrl: true }))).toBe("browser");
    expect(refusal(stroke("F4", "F4", { alt: true }))).toBe("browser");
    expect(refusal(stroke("w", "KeyW"))).toBeNull();
    expect(refusal(stroke("k", "KeyK", { ctrl: true }))).toBeNull();
  });

  it("counts Shift only for keys that aren't characters", () => {
    expect(sameStroke(stroke("?", "Slash", { shift: true }), stroke("?", "Comma"))).toBe(true);
    expect(sameStroke(stroke("F2", "F2", { shift: true }), stroke("F2", "F2"))).toBe(false);
    expect(sameStroke(stroke(" ", "Space", { shift: true }), stroke(" ", "Space"))).toBe(false);
    expect(sameStroke(stroke("g", "KeyG", { ctrl: true }), stroke("g", "KeyG"))).toBe(false);
  });
});

describe("assigning keys", () => {
  const ctrlJ = stroke("j", "KeyJ", { ctrl: true });

  it("replaces a key, or adds one past the last", () => {
    const replaced = assignKey(DEFAULT_KEYMAP, "jump", 0, ctrlJ);
    expect(replaced.keymap.keys.jump).toEqual([ctrlJ]);
    expect(replaced.taken).toEqual([]);
    const added = assignKey(DEFAULT_KEYMAP, "jump", 5, ctrlJ);
    expect(added.keymap.keys.jump).toEqual([DEFAULT_KEYMAP.keys.jump[0], ctrlJ]);
    // Defaults are never changed in place.
    expect(DEFAULT_KEYMAP.keys.jump).toEqual([stroke("g", "KeyG")]);
  });

  it("takes a key from the action that had it", () => {
    const result = assignKey(DEFAULT_KEYMAP, "loop", 0, stroke("g", "KeyG"));
    expect(result.taken).toEqual(["jump"]);
    expect(result.keymap.keys.jump).toEqual([]);
    expect(actionFor(result.keymap, press("g", "KeyG"))).toBe("loop");
  });

  it("doesn't list an action twice for its own key", () => {
    const zoom = assignKey(DEFAULT_KEYMAP, "zoomIn", 0, stroke("=", "Equal"));
    expect(zoom.taken).toEqual([]);
    expect(zoom.keymap.keys.zoomIn).toEqual([stroke("=", "Equal")]);
  });

  it("takes a key from a mixer row", () => {
    const result = assignKey(DEFAULT_KEYMAP, "metronome", 0, stroke("!", "Digit1", { shift: true }));
    expect(result.taken).toEqual(["mixerMute"]);
    expect(result.keymap.rows.mixerMute).toBeNull();
    expect(result.keymap.rows.mixerSolo).toEqual(DEFAULT_KEYMAP.rows.mixerSolo);
  });

  it("removes a key", () => {
    const zoom = clearKey(DEFAULT_KEYMAP, "zoomIn", 0);
    expect(zoom.keys.zoomIn).toEqual([stroke("=", "Equal")]);
    expect(zoom.rows).toBe(DEFAULT_KEYMAP.rows);
  });

  it("moves a mixer row, taking keys and the other row's overlap", () => {
    const fKeys = assignKey(DEFAULT_KEYMAP, "loop", 1, stroke("F3", "F3", { shift: true })).keymap;
    const result = assignRow(fKeys, "mixerSolo", { row: "function", modifier: "shift" });
    expect(result.taken).toEqual(["loop"]);
    expect(result.keymap.keys.loop).toEqual([stroke("l", "KeyL")]);
    expect(rowFor(result.keymap, press("F3", "F3", { shiftKey: true }))).toEqual({ action: "mixerSolo", position: 2 });

    const numpad = assignRow(DEFAULT_KEYMAP, "mixerSolo", { row: "numpad", modifier: "shift" });
    expect(numpad.taken).toEqual(["mixerMute"]);
    expect(numpad.keymap.rows.mixerMute).toBeNull();

    const none = assignRow(DEFAULT_KEYMAP, "mixerMute", null);
    expect(none.taken).toEqual([]);
    expect(none.keymap.rows.mixerMute).toBeNull();
  });

  it("keeps rows that don't share keys", () => {
    const result = assignRow(DEFAULT_KEYMAP, "mixerMute", { row: "function", modifier: "none" });
    expect(result.taken).toEqual([]);
    expect(rowFor(result.keymap, press("F9", "F9"))).toEqual({ action: "mixerMute", position: 8 });
    expect(rowFor(result.keymap, press("1", "Digit1"))).toEqual({ action: "mixerSolo", position: 0 });
  });
});

describe("rows", () => {
  it("map physical keys to the nth track", () => {
    expect(rowPosition("digits", "Numpad5")).toBe(4);
    expect(rowPosition("numpad", "Digit5")).toBeNull();
    expect(rowPosition("numpad", "Numpad9")).toBe(8);
    expect(rowPosition("function", "F1")).toBe(0);
    expect(rowPosition("function", "F10")).toBeNull();
  });

  it("match their modifier exactly (AltGr isn't Alt)", () => {
    const alt = assignRow(DEFAULT_KEYMAP, "mixerSolo", { row: "digits", modifier: "alt" }).keymap;
    expect(rowFor(alt, press("1", "Digit1", { altKey: true }))).toEqual({ action: "mixerSolo", position: 0 });
    expect(rowFor(alt, press("1", "Digit1", { altKey: true, ctrlKey: true, altGraph: true }))).toBeNull();
  });
});

describe("labels", () => {
  it("show keys as on the keyboard", () => {
    expect(strokeLabel(stroke(" ", "Space"), NAMES)).toBe("Space");
    expect(strokeLabel(stroke("g", "KeyG"), NAMES)).toBe("g");
    expect(strokeLabel(stroke("G", "KeyG", { shift: true }), NAMES)).toBe("Shift+G");
    expect(strokeLabel(stroke("?", "Slash", { shift: true }), NAMES)).toBe("?");
    expect(strokeLabel(stroke("F2", "F2", { shift: true, ctrl: true }), NAMES)).toBe("Ctrl+Shift+F2");
    expect(strokeParts(stroke("ArrowUp", "ArrowUp", { alt: true }), NAMES)).toEqual(["Alt", "↑"]);
  });

  it("show rows with their modifier", () => {
    expect(rowLabel({ row: "digits", modifier: "none" }, NAMES)).toBe("1–9");
    expect(rowLabel({ row: "function", modifier: "shift" }, { ...NAMES, shift: "Maj" })).toBe("Maj+F1–F9");
    expect(rowLabel({ row: "numpad", modifier: "ctrl" }, NAMES)).toBe("Ctrl+Num 1–9");
  });
});

describe("stored keymap", () => {
  it("round-trips", () => {
    let keymap: Keymap = assignKey(DEFAULT_KEYMAP, "help", 1, stroke("F1", "F1")).keymap;
    keymap = assignRow(keymap, "mixerSolo", null).keymap;
    expect(keymapFromJson(JSON.parse(JSON.stringify(keymapToJson(keymap))))).toEqual({ keymap, defaulted: [], dropped: [] });
  });

  it("defaults what's missing or invalid", () => {
    const read = keymapFromJson({
      jump: [{ key: "j" }],
      loop: "l",
      mode: [{ key: "Shift" }],
      fingering: [{ key: "f", ctrl: 1 }],
      repeats: [{ key: "r", code: 5 }],
      instrument: [{}, {}, {}],
      mixerSolo: { row: "keypad", modifier: "none" },
      mixerMute: { row: "numpad", modifier: "alt" },
    });
    expect(read.keymap.keys.jump).toEqual([stroke("j", "")]);
    expect(read.keymap.rows.mixerMute).toEqual({ row: "numpad", modifier: "alt" });
    for (const id of ["loop", "mode", "fingering", "repeats", "instrument", "mixerSolo", "playPause"]) {
      expect(read.defaulted).toContain(id);
    }
    expect(read.defaulted).not.toContain("jump");
    expect(keymapFromJson("nonsense").keymap).toEqual(DEFAULT_KEYMAP);
  });

  it("drops refused keys and keys an earlier binding has", () => {
    const read = keymapFromJson({
      ...keymapToJson(DEFAULT_KEYMAP),
      loop: [{ key: "Escape" }, { key: "l", code: "KeyL" }],
      metronome: [{ key: "l", code: "KeyL" }],
      tempoUp: [{ key: "5", code: "Digit5" }],
      mixerMute: { row: "numpad", modifier: "none" },
    });
    expect(read.keymap.keys.loop).toEqual([stroke("l", "KeyL")]);
    expect(read.keymap.keys.metronome).toEqual([]);
    // Keys come before the rows: 5 stays, the digit row it's in goes; the
    // numpad row shares no key with 5 then.
    expect(read.keymap.keys.tempoUp).toEqual([stroke("5", "Digit5")]);
    expect(read.keymap.rows.mixerSolo).toBeNull();
    expect(read.keymap.rows.mixerMute).toEqual({ row: "numpad", modifier: "none" });
    expect(read.dropped).toEqual(["loop[0]", "metronome[0]", "mixerSolo"]);
  });

  it("lets a stored binding keep a key over a defaulted one", () => {
    const read = keymapFromJson({ loop: [{ key: "g", code: "KeyG" }], mixerMute: { row: "digits", modifier: "none" } });
    expect(read.keymap.keys.loop).toEqual([stroke("g", "KeyG")]);
    expect(read.keymap.keys.jump).toEqual([]);
    expect(read.keymap.rows.mixerSolo).toBeNull();
    expect(read.dropped).toEqual(["jump[0]", "mixerSolo"]);
  });
});

describe("names", () => {
  it("list every binding once", () => {
    expect(new Set(SHORTCUT_IDS).size).toBe(KEY_ACTIONS.length + ROW_ACTIONS.length);
    expect(SHORTCUT_IDS.filter(isRowAction)).toEqual([...ROW_ACTIONS]);
  });
});

describe("editor keys", () => {
  const freeKey = stroke("m", "KeyM");

  it("count in edit mode only, before the viewer's", () => {
    const left = press("ArrowLeft", "ArrowLeft");
    expect(actionFor(DEFAULT_KEYMAP, left)).toBeNull();
    expect(actionFor(DEFAULT_KEYMAP, left, true)).toBe("editLeft");
    const shared = assignKey(DEFAULT_KEYMAP, "editLeft", 0, freeKey);
    expect(shared.taken).toEqual([]);
    expect(actionFor(shared.keymap, press("m", "KeyM"))).toBe("metronome");
    expect(actionFor(shared.keymap, press("m", "KeyM"), true)).toBe("editLeft");
    expect(actionFor(shared.keymap, press(" ", "Space"), true)).toBe("playPause");
  });

  it("don't take a viewer key or a mixer row, stored or changed", () => {
    const digit = assignKey(DEFAULT_KEYMAP, "editUp", 0, stroke("1", "Digit1"));
    expect(digit.taken).toEqual([]);
    expect(digit.keymap.rows.mixerSolo).not.toBeNull();
    expect(keymapFromJson(keymapToJson(digit.keymap))).toEqual({ keymap: digit.keymap, defaulted: [], dropped: [] });
  });

  it("share no key with the edit mode switch", () => {
    const taken = assignKey(DEFAULT_KEYMAP, "editRight", 0, DEFAULT_KEYMAP.keys.editToggle[0]);
    expect(taken.taken).toEqual(["editToggle"]);
  });
});

describe("the editor's pitch keys", () => {
  const press = (key: string, code: string, modifiers: { shiftKey?: boolean; ctrlKey?: boolean; altKey?: boolean } = {}) => ({
    key, code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...modifiers,
  });

  it("works in edit mode only", () => {
    const cases = [
      [press("#", "Digit3", { shiftKey: true }), "editSharp"],
      [press("t", "KeyT"), "editTriplet"],
      [press("-", "Digit6"), "editFlat"],
      [press("'", "Digit4"), "editOctaveUp"],
      [press(",", "KeyM"), "editOctaveDown"],
      [press("ArrowUp", "ArrowUp", { ctrlKey: true }), "editOctaveUp"],
      [press("ArrowUp", "ArrowUp", { altKey: true }), "editStringUp"],
      [press("ArrowDown", "ArrowDown", { altKey: true }), "editStringDown"],
    ] as const;
    for (const [event, action] of cases) {
      expect(actionFor(DEFAULT_KEYMAP, event, true)).toBe(action);
      expect(actionFor(DEFAULT_KEYMAP, event)).not.toBe(action);
    }
  });
});
