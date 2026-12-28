// Keyboard shortcuts the user can redefine (Settings › Keyboard).
//
// An action has up to two keys. A key is what the browser reports for the
// press (`KeyboardEvent.key`, so it follows the keyboard layout) plus Ctrl
// and Alt; Shift counts only for keys that aren't characters (a character
// already says it: "G" is Shift+g, "?" is Shift+/ on QWERTY). The physical
// key (`code`) is kept to tell when a key clashes with a mixer row.
//
// The mixer's solo / mute of the nth track are rows of nine keys, matched by
// position (`code`), so they work on any layout: 1–9 (digit row or numpad),
// the numpad alone, or F1–F9, with one modifier.
//
// The editor's keys work in edit mode only, where they come first: one may
// be a viewer key too.
//
// Esc is fixed: it closes dialogs, leaves game mode and edit mode and cancels
// a key being recorded. Pure functions: no DOM, no storage.

export const KEY_ACTIONS = [
  "playPause",
  "jump",
  "editInfo",
  "prevSection",
  "nextSection",
  "zoomIn",
  "zoomOut",
  "mode",
  "fingering",
  "repeats",
  "instrument",
  "game",
  "timeline",
  "mixer",
  "tempoDown",
  "tempoUp",
  "loop",
  "metronome",
  "setLoop",
  "tapBar",
  "tapUndo",
  "tapRemove",
  "tapLoop",
  "help",
  "editToggle",
  "editLeft",
  "editRight",
  "editUp",
  "editDown",
  "editBarLeft",
  "editBarRight",
  "editRest",
  "editDot",
  "editTie",
  "editDelete",
  "editBackspace",
  "editInsert",
  "editUndo",
  "editRedo",
  "editSave",
  "editSharp",
  "editFlat",
  "editOctaveUp",
  "editOctaveDown",
  "editStringUp",
  "editStringDown",
  "editTriplet",
] as const;
export type KeyAction = (typeof KEY_ACTIONS)[number];

export const ROW_ACTIONS = ["mixerSolo", "mixerMute"] as const;
export type RowAction = (typeof ROW_ACTIONS)[number];

/** Anything with a binding: a key action or a mixer row. */
export type ShortcutId = KeyAction | RowAction;

/** The actions of edit mode (Settings › Keyboard lists them apart). */
export const EDITOR_ACTIONS = [
  "editLeft", "editRight", "editUp", "editDown", "editBarLeft", "editBarRight",
  "editRest", "editDot", "editTie", "editDelete", "editBackspace", "editInsert", "editUndo", "editRedo", "editSave",
  "editSharp", "editFlat", "editOctaveUp", "editOctaveDown", "editStringUp", "editStringDown",
  "editTriplet",
] as const;
export type EditorAction = (typeof EDITOR_ACTIONS)[number];

export function isEditorAction(id: ShortcutId): id is EditorAction {
  return (EDITOR_ACTIONS as readonly string[]).includes(id);
}

/** Whether two actions can't share a key: they work at the same time, and
 * neither is meant to come before the other. The edit mode switch works in
 * both, so it shares with none. */
function exclusive(first: ShortcutId, second: ShortcutId): boolean {
  if (first === "editToggle" || second === "editToggle") return true;
  return isEditorAction(first) === isEditorAction(second);
}

/** Most keys an action has. */
export const MAX_KEYS = 2;

export interface KeyStroke {
  /** `KeyboardEvent.key`: "g", "G", "?", " ", "F2", "ArrowUp"… */
  key: string;
  /** `KeyboardEvent.code`: "KeyG", "Slash"… ("" when unknown). */
  code: string;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
}

export const KEY_ROWS = ["digits", "numpad", "function"] as const;
export type KeyRow = (typeof KEY_ROWS)[number];
export const ROW_MODIFIERS = ["none", "shift", "ctrl", "alt"] as const;
export type RowModifier = (typeof ROW_MODIFIERS)[number];

export interface RowBinding {
  row: KeyRow;
  modifier: RowModifier;
}

export interface Keymap {
  keys: Readonly<Record<KeyAction, readonly KeyStroke[]>>;
  /** `null`: the row has no keys. */
  rows: Readonly<Record<RowAction, RowBinding | null>>;
}

/** What a keydown carries that matters here. */
export interface KeyEventLike {
  key: string;
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
  /** AltGr held: Ctrl and Alt are part of the character then. */
  altGraph?: boolean;
}

function stroke(key: string, code: string, shift = false): KeyStroke {
  return { key, code, ctrl: false, alt: false, shift };
}

export const DEFAULT_KEYMAP: Keymap = {
  keys: {
    playPause: [stroke(" ", "Space")],
    jump: [stroke("g", "KeyG")],
    editInfo: [stroke("e", "KeyE")],
    prevSection: [stroke("[", "BracketLeft")],
    nextSection: [stroke("]", "BracketRight")],
    zoomIn: [stroke("+", "Equal", true), stroke("=", "Equal")],
    zoomOut: [stroke("-", "Minus"), stroke("_", "Minus", true)],
    mode: [stroke("t", "KeyT")],
    fingering: [stroke("f", "KeyF")],
    repeats: [stroke("r", "KeyR")],
    instrument: [stroke("i", "KeyI")],
    game: [stroke("G", "KeyG", true)],
    timeline: [stroke("T", "KeyT", true)],
    mixer: [stroke("M", "KeyM", true)],
    tempoDown: [stroke(",", "Comma")],
    tempoUp: [stroke(".", "Period")],
    loop: [stroke("l", "KeyL")],
    metronome: [stroke("m", "KeyM")],
    setLoop: [stroke("L", "KeyL", true)],
    tapBar: [stroke("b", "KeyB")],
    tapUndo: [{ ...stroke("z", "KeyZ"), ctrl: true }],
    tapRemove: [stroke("Delete", "Delete"), stroke("Backspace", "Backspace")],
    tapLoop: [stroke("o", "KeyO")],
    help: [stroke("?", "Slash", true)],
    editToggle: [stroke("E", "KeyE", true)],
    editLeft: [stroke("ArrowLeft", "ArrowLeft")],
    editRight: [stroke("ArrowRight", "ArrowRight")],
    editUp: [stroke("ArrowUp", "ArrowUp")],
    editDown: [stroke("ArrowDown", "ArrowDown")],
    editBarLeft: [{ ...stroke("ArrowLeft", "ArrowLeft"), ctrl: true }],
    editBarRight: [{ ...stroke("ArrowRight", "ArrowRight"), ctrl: true }],
    editRest: [stroke("r", "KeyR")],
    editDot: [stroke(".", "Period")],
    editTie: [stroke("~", "Backquote", true)],
    editDelete: [stroke("Delete", "Delete")],
    editBackspace: [stroke("Backspace", "Backspace")],
    editInsert: [stroke("Insert", "Insert")],
    editUndo: [{ ...stroke("z", "KeyZ"), ctrl: true }],
    editRedo: [{ ...stroke("Z", "KeyZ", true), ctrl: true }],
    editSave: [{ ...stroke("s", "KeyS"), ctrl: true }],
    editSharp: [stroke("#", "Digit3", true)],
    editFlat: [stroke("-", "Minus")],
    editOctaveUp: [stroke("'", "Quote"), { ...stroke("ArrowUp", "ArrowUp"), ctrl: true }],
    editOctaveDown: [stroke(",", "Comma"), { ...stroke("ArrowDown", "ArrowDown"), ctrl: true }],
    editStringUp: [{ ...stroke("ArrowUp", "ArrowUp"), alt: true }],
    editStringDown: [{ ...stroke("ArrowDown", "ArrowDown"), alt: true }],
    editTriplet: [stroke("t", "KeyT")],
  },
  rows: {
    mixerSolo: { row: "digits", modifier: "none" },
    mixerMute: { row: "digits", modifier: "shift" },
  },
};

/** Keys that only modify another, or that the browser keeps. */
const NOT_A_KEY = new Set([
  "Shift",
  "Control",
  "Alt",
  "AltGraph",
  "Meta",
  "OS",
  "Super",
  "Hyper",
  "Fn",
  "FnLock",
  "CapsLock",
  "NumLock",
  "ScrollLock",
  "Dead",
  "Unidentified",
  "Process",
  "Compose",
]);

/** A character key: Shift is part of the character it gives. */
function isCharacter(key: string): boolean {
  return key !== " " && [...key].length === 1;
}

/** The key a press records, or null for a modifier alone (keep waiting) or
 * a press with the OS key (Cmd / Win: the system's). */
export function strokeOf(event: KeyEventLike): KeyStroke | null {
  if (event.metaKey || event.key === "" || NOT_A_KEY.has(event.key)) return null;
  const altGraph = event.altGraph === true;
  return {
    key: event.key,
    code: event.code,
    ctrl: event.ctrlKey && !altGraph,
    alt: event.altKey && !altGraph,
    shift: event.shiftKey,
  };
}

/** Whether two keys are the same press. */
export function sameStroke(first: KeyStroke, second: KeyStroke): boolean {
  return (
    first.key === second.key &&
    first.ctrl === second.ctrl &&
    first.alt === second.alt &&
    (isCharacter(first.key) || first.shift === second.shift)
  );
}

/** Why a key can't be given to an action: Esc is fixed, Tab moves the
 * focus, and the browser keeps some Ctrl keys for itself (close, new tab,
 * new window, quit, switch tabs). */
export function refusal(key: KeyStroke): "fixed" | "browser" | null {
  if (key.key === "Escape") return "fixed";
  if (key.key === "Tab") return "browser";
  if (key.ctrl && ["w", "t", "n", "q"].includes(key.key.toLowerCase())) return "browser";
  if (key.ctrl && (key.key === "PageUp" || key.key === "PageDown")) return "browser";
  if (key.alt && key.key === "F4") return "browser";
  return null;
}

/** The nth key (0-based) of a row, from the physical key, or null. */
export function rowPosition(row: KeyRow, code: string): number | null {
  const pattern =
    row === "digits" ? /^(?:Digit|Numpad)([1-9])$/ : row === "numpad" ? /^Numpad([1-9])$/ : /^F([1-9])$/;
  const match = pattern.exec(code);
  return match ? Number(match[1]) - 1 : null;
}

function modifierMatches(modifier: RowModifier, ctrl: boolean, alt: boolean, shift: boolean): boolean {
  return ctrl === (modifier === "ctrl") && alt === (modifier === "alt") && shift === (modifier === "shift");
}

/** Whether a key is one of a row's nine. */
function strokeInRow(key: KeyStroke, binding: RowBinding): boolean {
  return rowPosition(binding.row, key.code) !== null && modifierMatches(binding.modifier, key.ctrl, key.alt, key.shift);
}

/** Whether two rows share a key. */
function rowsOverlap(first: RowBinding, second: RowBinding): boolean {
  const sharesKeys = first.row === second.row || (first.row !== "function" && second.row !== "function");
  return sharesKeys && first.modifier === second.modifier;
}

/** The action a key press runs, or null. `editing`: edit mode is on, its
 * keys come first. */
export function actionFor(keymap: Keymap, event: KeyEventLike, editing = false): KeyAction | null {
  const pressed = strokeOf(event);
  if (pressed === null) return null;
  const has = (action: KeyAction) => keymap.keys[action].some((key) => sameStroke(key, pressed));
  const own = editing ? EDITOR_ACTIONS.find(has) : undefined;
  return own ?? KEY_ACTIONS.find((action) => !isEditorAction(action) && has(action)) ?? null;
}

/** The mixer row a key press belongs to, and which of its nine, or null. */
export function rowFor(keymap: Keymap, event: KeyEventLike): { action: RowAction; position: number } | null {
  if (event.metaKey) return null;
  const altGraph = event.altGraph === true;
  for (const action of ROW_ACTIONS) {
    const binding = keymap.rows[action];
    if (binding === null) continue;
    const position = rowPosition(binding.row, event.code);
    if (position === null) continue;
    if (modifierMatches(binding.modifier, event.ctrlKey && !altGraph, event.altKey && !altGraph, event.shiftKey)) {
      return { action, position };
    }
  }
  return null;
}

/** A change and the bindings it took a key from (in list order). */
export interface Assigned {
  keymap: Keymap;
  taken: ShortcutId[];
}

function copyKeys(keymap: Keymap): Record<KeyAction, KeyStroke[]> {
  return Object.fromEntries(KEY_ACTIONS.map((action) => [action, [...keymap.keys[action]]])) as Record<
    KeyAction,
    KeyStroke[]
  >;
}

/** Give `key` to `action` as its key number `slot` (0 or 1; past its last
 * key it's added). Whatever had the key loses it. */
export function assignKey(keymap: Keymap, action: KeyAction, slot: number, key: KeyStroke): Assigned {
  const keys = copyKeys(keymap);
  const rows = { ...keymap.rows };
  const taken: ShortcutId[] = [];
  for (const other of KEY_ACTIONS) {
    if (other !== action && !exclusive(action, other)) continue;
    const kept = keys[other].filter((existing) => !sameStroke(existing, key));
    if (kept.length !== keys[other].length && other !== action) taken.push(other);
    if (other !== action) keys[other] = kept;
  }
  for (const row of ROW_ACTIONS) {
    const binding = rows[row];
    if (binding !== null && exclusive(action, row) && strokeInRow(key, binding)) {
      rows[row] = null;
      taken.push(row);
    }
  }
  // The action's own list: the key in its slot, not twice.
  const own = keys[action];
  const index = Math.min(Math.max(0, slot), own.length);
  const replaced = [...own];
  replaced[index] = key;
  keys[action] = replaced.filter((existing, position) => position === index || !sameStroke(existing, key)).slice(0, MAX_KEYS);
  return { keymap: { keys, rows }, taken };
}

/** Remove an action's key number `slot`. */
export function clearKey(keymap: Keymap, action: KeyAction, slot: number): Keymap {
  const keys = copyKeys(keymap);
  keys[action] = keys[action].filter((_, position) => position !== slot);
  return { keys, rows: keymap.rows };
}

/** Set a mixer row (`null`: no keys). Keys and the other row that share
 * one of its keys lose it. */
export function assignRow(keymap: Keymap, action: RowAction, binding: RowBinding | null): Assigned {
  const keys = copyKeys(keymap);
  const rows = { ...keymap.rows, [action]: binding };
  const taken: ShortcutId[] = [];
  if (binding !== null) {
    for (const other of KEY_ACTIONS) {
      if (!exclusive(action, other)) continue;
      const kept = keys[other].filter((key) => !strokeInRow(key, binding));
      if (kept.length !== keys[other].length) {
        keys[other] = kept;
        taken.push(other);
      }
    }
    for (const other of ROW_ACTIONS) {
      const existing = rows[other];
      if (other !== action && existing !== null && rowsOverlap(existing, binding)) {
        rows[other] = null;
        taken.push(other);
      }
    }
  }
  return { keymap: { keys, rows }, taken };
}

/** Words a key is shown with, in the page's language. */
export interface KeyNames {
  ctrl: string;
  alt: string;
  shift: string;
  space: string;
}

const ARROWS: Record<string, string> = { ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→" };

/** A key as the parts to show ("Ctrl", "Shift", "G"): a lowercase letter
 * as itself, an uppercase one as Shift + it. */
export function strokeParts(key: KeyStroke, names: KeyNames): string[] {
  const parts: string[] = [];
  if (key.ctrl) parts.push(names.ctrl);
  if (key.alt) parts.push(names.alt);
  const upperLetter = isCharacter(key.key) && key.key !== key.key.toLowerCase();
  if ((key.shift && !isCharacter(key.key)) || upperLetter) parts.push(names.shift);
  parts.push(key.key === " " ? names.space : (ARROWS[key.key] ?? key.key));
  return parts;
}

/** A key in one piece: "Ctrl+G", "Shift+T", "?". */
export function strokeLabel(key: KeyStroke, names: KeyNames): string {
  return strokeParts(key, names).join("+");
}

/** A row's nine keys as shown: "1–9", "Num 1–9", "F1–F9". */
export const ROW_KEYS_LABEL: Record<KeyRow, string> = { digits: "1–9", numpad: "Num 1–9", function: "F1–F9" };

/** A row as one piece: "Shift+1–9". */
export function rowLabel(binding: RowBinding, names: KeyNames): string {
  const modifier = binding.modifier === "none" ? "" : `${names[binding.modifier]}+`;
  return `${modifier}${ROW_KEYS_LABEL[binding.row]}`;
}

// ── Stored form (localStorage and the settings file) ────────────────────────

/** `{ playPause: [{key, code, ctrl, alt, shift}], …, mixerSolo: {row,
 * modifier} | null, … }` */
export function keymapToJson(keymap: Keymap): Record<string, unknown> {
  const json: Record<string, unknown> = {};
  for (const action of KEY_ACTIONS) json[action] = keymap.keys[action].map((key) => ({ ...key }));
  for (const action of ROW_ACTIONS) json[action] = keymap.rows[action] === null ? null : { ...keymap.rows[action] };
  return json;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function strokeFromJson(value: unknown): KeyStroke | null {
  if (!isRecord(value)) return null;
  const { key, code, ctrl, alt, shift } = value;
  if (typeof key !== "string" || key === "" || NOT_A_KEY.has(key)) return null;
  const flag = (flagValue: unknown) => (flagValue === undefined ? false : flagValue === true ? true : flagValue === false ? false : null);
  const [ctrlFlag, altFlag, shiftFlag] = [flag(ctrl), flag(alt), flag(shift)];
  if (ctrlFlag === null || altFlag === null || shiftFlag === null) return null;
  if (code !== undefined && typeof code !== "string") return null;
  return { key, code: code ?? "", ctrl: ctrlFlag, alt: altFlag, shift: shiftFlag };
}

function rowFromJson(value: unknown): RowBinding | null | undefined {
  if (value === null) return null;
  if (!isRecord(value)) return undefined;
  const row = KEY_ROWS.find((candidate) => candidate === value.row);
  const modifier = ROW_MODIFIERS.find((candidate) => candidate === value.modifier);
  return row && modifier ? { row, modifier } : undefined;
}

export interface ReadKeymap {
  keymap: Keymap;
  /** Bindings at their default: missing or not valid ("zoomIn"). */
  defaulted: string[];
  /** Bindings dropped: a key refused, or one an earlier binding has
   * ("loop[1]", "mixerMute"). */
  dropped: string[];
}

/** A stored keymap: each binding from `value` when valid, else from
 * `defaults`. A key two bindings share stays with the one `value` gives
 * (the first in list order when both or neither do). Unknown names are
 * left to the caller. */
export function keymapFromJson(value: unknown, defaults: Keymap = DEFAULT_KEYMAP): ReadKeymap {
  const source = isRecord(value) ? value : {};
  const defaulted: string[] = [];
  const dropped: string[] = [];
  const keys = {} as Record<KeyAction, KeyStroke[]>;
  const rows = {} as Record<RowAction, RowBinding | null>;
  const fromFile = new Set<ShortcutId>();

  for (const action of KEY_ACTIONS) {
    const found = source[action];
    const strokes = Array.isArray(found) && found.length <= MAX_KEYS ? found.map(strokeFromJson) : null;
    if (strokes === null || strokes.some((key) => key === null)) {
      defaulted.push(action);
      keys[action] = [...defaults.keys[action]];
    } else {
      keys[action] = strokes as KeyStroke[];
      fromFile.add(action);
    }
  }
  for (const action of ROW_ACTIONS) {
    const found = rowFromJson(source[action]);
    if (found === undefined) {
      defaulted.push(action);
      rows[action] = defaults.rows[action];
    } else {
      rows[action] = found;
      fromFile.add(action);
    }
  }

  // Refused keys go; then the stored bindings, then the defaulted ones,
  // keep their keys in list order: a later one sharing a key loses it.
  let result: Keymap = {
    keys: Object.fromEntries(KEY_ACTIONS.map((action) => [action, []])) as unknown as Keymap["keys"],
    rows: { mixerSolo: null, mixerMute: null },
  };
  const order = [...KEY_ACTIONS, ...ROW_ACTIONS];
  const passes = [order.filter((id) => fromFile.has(id)), order.filter((id) => !fromFile.has(id))];
  for (const pass of passes) {
    for (const id of pass) {
      if (isRowAction(id)) {
        const binding = rows[id];
        if (binding === null) continue;
        const clash =
          KEY_ACTIONS.some((action) => exclusive(id, action) && result.keys[action].some((key) => strokeInRow(key, binding))) ||
          ROW_ACTIONS.some((other) => {
            const existing = result.rows[other];
            return existing !== null && rowsOverlap(existing, binding);
          });
        if (clash) dropped.push(id);
        else result = { keys: result.keys, rows: { ...result.rows, [id]: binding } };
        continue;
      }
      keys[id].forEach((key, slot) => {
        const clash =
          refusal(key) !== null ||
          KEY_ACTIONS.some((action) => exclusive(id, action) && result.keys[action].some((existing) => sameStroke(existing, key))) ||
          ROW_ACTIONS.some((row) => {
            const binding = result.rows[row];
            return binding !== null && exclusive(id, row) && strokeInRow(key, binding);
          });
        if (clash) dropped.push(`${id}[${slot}]`);
        else result = { keys: { ...result.keys, [id]: [...result.keys[id], key] }, rows: result.rows };
      });
    }
  }
  return { keymap: result, defaulted, dropped };
}

export function isRowAction(id: ShortcutId): id is RowAction {
  return (ROW_ACTIONS as readonly string[]).includes(id);
}

/** Every binding name, for the settings file's unknown-key check. */
export const SHORTCUT_IDS: readonly ShortcutId[] = [...KEY_ACTIONS, ...ROW_ACTIONS];
