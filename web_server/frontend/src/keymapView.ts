// Settings › Keyboard: every shortcut with its keys, changed in place.
//
// Click a key (or ＋) and press the new one: Esc cancels, a modifier alone
// keeps waiting. A key another action had moves here and the toast says
// from where. The mixer rows pick a row of nine keys and a modifier. The
// view edits a draft: Save keeps it, closing Settings drops it (main.ts).

import { type MessageKey, t, translateKey } from "./i18n";
import {
  DEFAULT_KEYMAP,
  EDITOR_ACTIONS,
  KEY_ROWS,
  type KeyAction,
  type KeyNames,
  type Keymap,
  type KeyRow,
  type KeyStroke,
  ROW_MODIFIERS,
  type RowAction,
  type RowBinding,
  type RowModifier,
  type ShortcutId,
  MAX_KEYS,
  assignKey,
  assignRow,
  clearKey,
  isEditorAction,
  isRowAction,
  refusal,
  rowLabel,
  strokeLabel,
  strokeOf,
  strokeParts,
} from "./keymap";

/** The words keys are shown with, in the page's language. */
export function keyNames(): KeyNames {
  return {
    ctrl: t("keys.name.ctrl"),
    alt: t("keys.name.alt"),
    shift: t("keys.name.shift"),
    space: t("keys.name.space"),
  };
}

/** What each binding does, as listed. */
const LABELS: Record<ShortcutId, MessageKey> = {
  playPause: "shortcuts.playPause",
  jump: "shortcuts.jump",
  editInfo: "shortcuts.editInfo",
  prevSection: "shortcuts.prevSection",
  nextSection: "shortcuts.nextSection",
  zoomIn: "shortcuts.zoomIn",
  zoomOut: "shortcuts.zoomOut",
  mode: "shortcuts.mode",
  fingering: "shortcuts.fingering",
  repeats: "shortcuts.repeats",
  instrument: "shortcuts.instrument",
  game: "shortcuts.game",
  timeline: "shortcuts.timeline",
  mixer: "shortcuts.mixer",
  mixerSolo: "shortcuts.mixerSolo",
  mixerMute: "shortcuts.mixerMute",
  tempoDown: "shortcuts.tempoDown",
  tempoUp: "shortcuts.tempoUp",
  loop: "shortcuts.loop",
  metronome: "shortcuts.metronome",
  setLoop: "shortcuts.setLoop",
  tapBar: "shortcuts.tapBar",
  tapUndo: "shortcuts.tapUndo",
  tapRemove: "shortcuts.tapRemove",
  tapLoop: "shortcuts.tapLoop",
  help: "shortcuts.help",
  editToggle: "shortcuts.editToggle",
  editLeft: "shortcuts.editLeft",
  editRight: "shortcuts.editRight",
  editUp: "shortcuts.editUp",
  editDown: "shortcuts.editDown",
  editBarLeft: "shortcuts.editBarLeft",
  editBarRight: "shortcuts.editBarRight",
  editRest: "shortcuts.editRest",
  editDot: "shortcuts.editDot",
  editTie: "shortcuts.editTie",
  editDelete: "shortcuts.editDelete",
  editBackspace: "shortcuts.editBackspace",
  editInsert: "shortcuts.editInsert",
  editUndo: "shortcuts.editUndo",
  editRedo: "shortcuts.editRedo",
  editSave: "shortcuts.editSave",
  editSharp: "shortcuts.editSharp",
  editFlat: "shortcuts.editFlat",
  editOctaveUp: "shortcuts.editOctaveUp",
  editOctaveDown: "shortcuts.editOctaveDown",
  editStringUp: "shortcuts.editStringUp",
  editStringDown: "shortcuts.editStringDown",
  editTriplet: "shortcuts.editTriplet",
};

/** The editor's digit and letter keys: fixed. Digits are matched by their
 * place on the keyboard, letters by what they type. */
const FIXED_KEYS = {
  editLetters: { label: "shortcuts.editLetters", keys: ["A–G"] },
  editChord: { label: "shortcuts.editChord", keys: ["keys.name.shift", "A–G"] },
  editFrets: { label: "shortcuts.editFrets", keys: ["0–9"] },
  editDurations: { label: "shortcuts.editDurations", keys: ["keys.name.alt", "1–7"] },
  editVoices: { label: "shortcuts.editVoices", keys: ["keys.name.ctrl", "1–4"] },
  editRepeats: { label: "shortcuts.editRepeats", keys: ["|:  :|"] },
  editBarRepeats: { label: "shortcuts.editBarRepeats", keys: ["%"] },
} as const;

const isFixedKey = (id: string): id is keyof typeof FIXED_KEYS => id in FIXED_KEYS;

/** The list's order; "escape" is the fixed Esc line. */
const ORDER: readonly (ShortcutId | "escape" | "editorHeading" | keyof typeof FIXED_KEYS)[] = [
  "playPause",
  "escape",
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
  "mixerSolo",
  "mixerMute",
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
  "editorHeading",
  "editFrets",
  "editDurations",
  "editLetters",
  "editChord",
  "editVoices",
  "editRepeats",
  "editBarRepeats",
  ...EDITOR_ACTIONS,
];

const ROW_NAMES: Record<KeyRow, MessageKey> = {
  digits: "keys.row.digits",
  numpad: "keys.row.numpad",
  function: "keys.row.function",
};
const MODIFIER_NAMES: Record<RowModifier, MessageKey> = {
  none: "keys.modifier.none",
  shift: "keys.name.shift",
  ctrl: "keys.name.ctrl",
  alt: "keys.name.alt",
};

export interface KeymapDeps {
  /** Where the list goes (emptied). */
  container: HTMLElement;
  toast(kind: "info" | "error", title: string, detail?: string): void;
}

export interface KeymapView {
  /** Show `keymap` (the draft starts from it). */
  show(keymap: Keymap): void;
  /** The draft, as shown. */
  value(): Keymap;
  /** Stop waiting for a key (Settings closes). */
  cancel(): void;
}

function kbd(parts: readonly string[]): DocumentFragment {
  const fragment = document.createDocumentFragment();
  parts.forEach((part, index) => {
    if (index > 0) fragment.append("+");
    const key = document.createElement("kbd");
    key.textContent = part;
    fragment.append(key);
  });
  return fragment;
}

export function initKeymapView(deps: KeymapDeps): KeymapView {
  let draft: Keymap = DEFAULT_KEYMAP;
  /** The key being recorded: which action and which of its keys. */
  let waiting: { action: KeyAction; slot: number } | null = null;
  /** The press that finished a recording: its keyup must not click. */
  let swallowKeyUp = false;

  const hint = document.createElement("p");
  hint.className = "settings-hint keys-hint";
  hint.textContent = t("keys.hint");
  const defaults = document.createElement("button");
  defaults.type = "button";
  defaults.className = "secondary keys-defaults";
  defaults.textContent = t("keys.defaults");
  defaults.title = t("keys.defaults.title");
  const table = document.createElement("table");
  table.className = "shortcuts-table keys-table";
  const body = document.createElement("tbody");
  table.append(body);
  const head = document.createElement("div");
  head.className = "keys-head";
  head.append(hint, defaults);
  deps.container.replaceChildren(head, table);

  defaults.addEventListener("click", () => {
    stopWaiting();
    draft = DEFAULT_KEYMAP;
    render();
  });

  function stopWaiting(): void {
    if (waiting === null) return;
    waiting = null;
    render();
  }

  function tellTaken(label: string, taken: readonly ShortcutId[]): void {
    if (taken.length === 0) return;
    const actions = taken.map((id) => translateKey(LABELS[id])).join(", ");
    deps.toast("info", t("keys.taken", { key: label, actions }));
  }

  function focusSlot(action: KeyAction, slot: number): void {
    const selector = `[data-action="${action}"][data-slot="${slot}"]`;
    (body.querySelector<HTMLButtonElement>(selector) ?? body.querySelector<HTMLButtonElement>(`[data-action="${action}"]`))?.focus();
  }

  // While waiting, every key press is for the recording (before the page's
  // own shortcuts and Esc closing Settings).
  window.addEventListener(
    "keydown",
    (event) => {
      if (waiting === null) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      const { action, slot } = waiting;
      if (event.key === "Escape") {
        swallowKeyUp = true;
        stopWaiting();
        focusSlot(action, slot);
        return;
      }
      const pressed = strokeOf({
        key: event.key,
        code: event.code,
        ctrlKey: event.ctrlKey,
        altKey: event.altKey,
        shiftKey: event.shiftKey,
        metaKey: event.metaKey,
        altGraph: event.getModifierState("AltGraph"),
      });
      if (pressed === null) return;
      const refused = refusal(pressed);
      if (refused !== null) {
        deps.toast("error", t(refused === "fixed" ? "keys.refused.fixed" : "keys.refused.browser", { key: strokeLabel(pressed, keyNames()) }));
        return;
      }
      const result = assignKey(draft, action, slot, pressed);
      draft = result.keymap;
      waiting = null;
      swallowKeyUp = true;
      render();
      tellTaken(strokeLabel(pressed, keyNames()), result.taken);
      focusSlot(action, Math.min(slot, draft.keys[action].length - 1));
    },
    true,
  );
  window.addEventListener(
    "keyup",
    (event) => {
      if (!swallowKeyUp && waiting === null) return;
      swallowKeyUp = false;
      event.preventDefault();
      event.stopImmediatePropagation();
    },
    true,
  );

  function startWaiting(action: KeyAction, slot: number): void {
    waiting = { action, slot };
    render();
    focusSlot(action, slot);
  }

  function keyButton(action: KeyAction, slot: number, key: KeyStroke | null): HTMLButtonElement {
    const button = document.createElement("button");
    button.type = "button";
    button.className = key === null ? "key-slot key-add" : "key-slot";
    button.dataset.action = action;
    button.dataset.slot = String(slot);
    const recording = waiting?.action === action && waiting.slot === slot;
    if (recording) {
      button.classList.add("recording");
      button.textContent = t("keys.press");
    } else if (key === null) {
      button.textContent = "＋";
      button.title = t("keys.add");
      button.setAttribute("aria-label", t("keys.add"));
    } else {
      button.append(kbd(strokeParts(key, keyNames())));
      button.title = t("keys.change");
    }
    button.addEventListener("click", () => {
      if (recording) stopWaiting();
      else startWaiting(action, slot);
    });
    // Clicking elsewhere ends the recording.
    button.addEventListener("blur", () => {
      if (recording && waiting?.action === action && waiting.slot === slot) stopWaiting();
    });
    return button;
  }

  function keyCell(action: KeyAction): HTMLTableCellElement {
    const cell = document.createElement("td");
    cell.className = "key-cell";
    const keys = draft.keys[action];
    keys.forEach((key, slot) => {
      const group = document.createElement("span");
      group.className = "key-group";
      const clear = document.createElement("button");
      clear.type = "button";
      clear.className = "key-clear";
      clear.textContent = "✕";
      clear.title = t("keys.clear");
      clear.setAttribute("aria-label", `${t("keys.clear")}: ${strokeLabel(key, keyNames())}`);
      clear.addEventListener("click", () => {
        draft = clearKey(draft, action, slot);
        waiting = null;
        render();
        focusSlot(action, 0);
      });
      group.append(keyButton(action, slot, key), clear);
      cell.append(group);
    });
    const adding = waiting?.action === action && waiting.slot >= keys.length;
    if (keys.length < MAX_KEYS || adding) cell.append(keyButton(action, keys.length, null));
    if (keys.length === 0 && !adding) {
      const none = document.createElement("span");
      none.className = "key-none";
      none.textContent = t("keys.none");
      cell.append(none);
    }
    return cell;
  }

  function select<T extends string>(values: readonly T[], label: (value: T) => string, current: T): HTMLSelectElement {
    const field = document.createElement("select");
    for (const value of values) {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = label(value);
      field.append(option);
    }
    field.value = current;
    return field;
  }

  function rowCell(action: RowAction): HTMLTableCellElement {
    const cell = document.createElement("td");
    cell.className = "key-cell";
    const binding = draft.rows[action];
    const rows = select<KeyRow | "off">(["off", ...KEY_ROWS], (value) => translateKey(value === "off" ? "keys.none" : ROW_NAMES[value]), binding?.row ?? "off");
    const modifier = select<RowModifier>(ROW_MODIFIERS, (value) => translateKey(MODIFIER_NAMES[value]), binding?.modifier ?? "none");
    rows.setAttribute("aria-label", `${translateKey(LABELS[action])}: ${t("keys.row.label")}`);
    modifier.setAttribute("aria-label", `${translateKey(LABELS[action])}: ${t("keys.modifier.label")}`);
    modifier.disabled = binding === null;
    const change = () => {
      const picked: RowBinding | null =
        rows.value === "off" ? null : { row: rows.value as KeyRow, modifier: modifier.value as RowModifier };
      const result = assignRow(draft, action, picked);
      draft = result.keymap;
      render();
      if (picked !== null) tellTaken(rowLabel(picked, keyNames()), result.taken);
      body.querySelector<HTMLSelectElement>(`[data-row="${action}"] select`)?.focus();
    };
    rows.addEventListener("change", change);
    modifier.addEventListener("change", change);
    cell.append(modifier, rows);
    return cell;
  }

  function render(): void {
    const lines = ORDER.map((id) => {
      const line = document.createElement("tr");
      const label = document.createElement("td");
      if (id === "editorHeading") {
        line.className = "keys-group edit-only";
        label.colSpan = 2;
        label.textContent = t("keys.group.editor");
        line.append(label);
        return line;
      }
      if (isFixedKey(id)) {
        line.className = "edit-only";
        label.textContent = t(FIXED_KEYS[id].label);
        const keys = document.createElement("td");
        keys.className = "key-cell";
        const fixed = document.createElement("span");
        fixed.className = "key-fixed";
        fixed.textContent = t("keys.fixed");
        keys.append(kbd((FIXED_KEYS[id].keys as readonly string[]).map((key) => (key === "keys.name.alt" || key === "keys.name.shift" ? t(key) : key))), fixed);
        line.append(label, keys);
        return line;
      }
      if (id === "escape") {
        label.textContent = t("shortcuts.stop");
        const keys = document.createElement("td");
        keys.className = "key-cell";
        const fixed = document.createElement("span");
        fixed.className = "key-fixed";
        fixed.textContent = t("keys.fixed");
        keys.append(kbd([t("keys.name.escape")]), fixed);
        line.append(label, keys);
        return line;
      }
      label.textContent = translateKey(LABELS[id]);
      // Shown where the score's info may be edited (as before).
      if (id === "editInfo" || id === "editToggle" || isEditorAction(id)) line.classList.add("edit-only");
      if (isRowAction(id)) {
        line.dataset.row = id;
        line.append(label, rowCell(id));
        if (draft.rows[id] === null) line.classList.add("unbound");
      } else {
        line.append(label, keyCell(id));
        if (draft.keys[id].length === 0) line.classList.add("unbound");
      }
      return line;
    });
    body.replaceChildren(...lines);
  }

  render();
  return {
    show(keymap) {
      waiting = null;
      draft = keymap;
      render();
    },
    value: () => draft,
    cancel: stopWaiting,
  };
}
