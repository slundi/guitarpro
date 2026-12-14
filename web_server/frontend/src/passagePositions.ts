// Other positions for the selected bars (Roadmap-web 20.3): the selection's
// notes, in order, played elsewhere on the neck. The server ranks the ways
// (`POST /api/passage/positions`, guitarpro's analysis/positions.rs); this
// module builds the request from the beats, puts an option back on them and
// draws the dialog: one row per option with its effort, its shifts and a
// small tab, fingers under the frets. Hovering a row shows it on the
// instrument panel, a click plays it so (view only, like the chord
// alternatives of 19.2, whose picks it reuses).

import type { AlternativeNote, Neighbour, TabNote } from "./chordAlternatives";
import { formatEffort, tuningFromLowest } from "./chordAlternatives";
import { element } from "./domKit";
import { t } from "./i18n";

/** The most events the server takes (guitarpro's `MAX_EVENTS`). */
export const MAX_PASSAGE_EVENTS = 256;

export interface PassageEvent {
  notes: TabNote[];
  /** From the passage's first event. */
  seconds: number;
}

/** A note of the request: its event, its place in that event's notes. */
export interface NoteRef {
  event: number;
  note: number;
}

/** Two notes kept on one string (hammer-on, pull-off, legato slide). */
export interface PassageLink {
  from: NoteRef;
  to: NoteRef;
}

export interface PassageRequest {
  /** MIDI pitches, the lowest string first. */
  tuning: number[];
  capo: number;
  events: PassageEvent[];
  links: PassageLink[];
  before: Neighbour | null;
  after: Neighbour | null;
}

export type PositionKind = "best" | "written" | "open" | "position";

export interface PassageOption {
  kind: PositionKind;
  /** Where the index finger mostly is (written fret); `null`: open strings
   * only. */
  position: number | null;
  /** Each event's notes, as the request listed them, with fingers. */
  events: AlternativeNote[][];
  total: number;
  /** `total` per event. */
  effort: number;
  shifts: number;
  impossible: boolean;
  written: boolean;
  cheapest: boolean;
}

export interface PassagePositions {
  options: PassageOption[];
}

// ── From the beats to the request, and back ─────────────────────────────────

/** A beat of the passage: where it starts and its struck notes as the file
 * has them. */
export interface PassageBeat<B> {
  beat: B;
  tick: number;
  notes: TabNote[];
}

/** The beats struck together (two voices on one onset are one event). */
export interface PassageGroup<B> {
  tick: number;
  beats: B[];
  /** How many notes each beat brings, in `beats`' order. */
  counts: number[];
  /** The beats' notes one after the other. */
  notes: TabNote[];
}

/** The beats with notes, grouped by onset, in time order. */
export function groupPassage<B>(beats: readonly PassageBeat<B>[]): PassageGroup<B>[] {
  const sorted = beats
    .map((item, index) => ({ item, index }))
    .filter(({ item }) => item.notes.length > 0)
    .sort((left, right) => left.item.tick - right.item.tick || left.index - right.index);
  const groups: PassageGroup<B>[] = [];
  for (const { item } of sorted) {
    let group = groups[groups.length - 1];
    if (!group || group.tick !== item.tick) {
      group = { tick: item.tick, beats: [], counts: [], notes: [] };
      groups.push(group);
    }
    group.beats.push(item.beat);
    group.counts.push(item.notes.length);
    group.notes.push(...item.notes.map((note) => ({ string: note.string, fret: note.fret })));
  }
  return groups;
}

/** Finds the request's reference of a beat's `index`-th struck note. */
export function noteRefs<B>(groups: readonly PassageGroup<B>[]): (beat: B, index: number) => NoteRef | null {
  const where = new Map<B, { event: number; offset: number; count: number }>();
  groups.forEach((group, event) => {
    let offset = 0;
    group.beats.forEach((beat, slot) => {
      where.set(beat, { event, offset, count: group.counts[slot] });
      offset += group.counts[slot];
    });
  });
  return (beat, index) => {
    const found = where.get(beat);
    if (!found || index < 0 || index >= found.count) return null;
    return { event: found.event, note: found.offset + index };
  };
}

/** What to ask the server for the passage `groups` make on a staff tuned
 * `staffTuning` (alphaTab's order, highest first). */
export function passageRequest<B>(
  staffTuning: readonly number[],
  capo: number,
  groups: readonly PassageGroup<B>[],
  secondsOf: (tick: number) => number,
  links: PassageLink[],
  before: Neighbour | null,
  after: Neighbour | null,
): PassageRequest {
  const start = groups.length > 0 ? secondsOf(groups[0].tick) : 0;
  return {
    tuning: tuningFromLowest([...staffTuning]),
    capo,
    events: groups.map((group) => ({
      notes: group.notes.map((note) => ({ string: note.string, fret: note.fret })),
      seconds: Math.max(0, secondsOf(group.tick) - start),
    })),
    links,
    before,
    after,
  };
}

/** Each beat's notes once `option` is played (in its struck notes' order). */
export function optionRewrites<B>(groups: readonly PassageGroup<B>[], option: PassageOption): { beat: B; notes: AlternativeNote[] }[] {
  const rewrites: { beat: B; notes: AlternativeNote[] }[] = [];
  groups.forEach((group, event) => {
    const notes = option.events[event] ?? [];
    let offset = 0;
    group.beats.forEach((beat, slot) => {
      const count = group.counts[slot];
      rewrites.push({ beat, notes: notes.slice(offset, offset + count).map((note) => ({ ...note })) });
      offset += count;
    });
  });
  return rewrites;
}

// ── Names and the small tab ─────────────────────────────────────────────────

const ROMAN: readonly [number, string][] = [[10, "X"], [9, "IX"], [5, "V"], [4, "IV"], [1, "I"]];

/** 7 → "VII" (positions go up to 24). */
export function romanNumeral(value: number): string {
  let left = Math.max(0, Math.floor(value));
  let text = "";
  for (const [step, numeral] of ROMAN) {
    while (left >= step) {
      text += numeral;
      left -= step;
    }
  }
  return text;
}

/** "Open position", "Position VII". */
export function positionName(position: number | null): string {
  return position === null || position === 0 ? t("positions.open") : t("positions.position", { roman: romanNumeral(position) });
}

/** The row's name: "Best path · Position V", "As written · Open
 * position", "Position VII". */
export function optionName(option: PassageOption): string {
  switch (option.kind) {
    case "best":
      return `${t("positions.best")} · ${positionName(option.position)}`;
    case "written":
      return `${t("positions.written")} · ${positionName(option.position)}`;
    case "open":
      return t("positions.open");
    case "position":
      return positionName(option.position);
  }
}

const SUBSCRIPTS = "₀₁₂₃₄₅₆₇₈₉";

function subscript(value: number): string {
  return String(value).split("").map((digit) => SUBSCRIPTS[Number(digit)] ?? digit).join("");
}

/** The passage as a small tab, one line per string from the highest
 * (`names`: the line names, highest first, as `lineNames` gives them): each
 * event a column, each fret with its finger in subscript ("7₃"). */
export function miniTab(events: readonly AlternativeNote[][], names: readonly string[]): string[] {
  const strings = names.length;
  const cells = (note: AlternativeNote) => `${note.fret}${note.finger > 0 ? subscript(note.finger) : ""}`;
  const lines = names.map((name) => `${name}|-`);
  for (const notes of events) {
    const width = Math.max(1, ...notes.map((note) => cells(note).length));
    for (let row = 0; row < strings; row++) {
      const string = strings - row;
      const note = notes.find((other) => other.string === string);
      const cell = note ? cells(note) : "";
      lines[row] += `${cell}${"-".repeat(width - cell.length)}-`;
    }
  }
  return lines.map((line) => `${line}|`);
}

// ── The dialog ──────────────────────────────────────────────────────────────

export type PositionsState =
  | { kind: "loading" }
  | { kind: "failed"; detail: string }
  | { kind: "ready"; options: PassageOption[] };

export interface PositionsView {
  /** "Lead · bars 5–8". */
  heading: string;
  /** Tab line names, highest string first. */
  names: string[];
  state: PositionsState;
  /** The instrument panel shows this track's strings: hovering previews. */
  previewable: boolean;
  /** Whether `option` is what the score plays now. */
  isShown: (option: PassageOption) => boolean;
  onHover: (option: PassageOption | null) => void;
  onPick: (option: PassageOption) => void;
  onClose: () => void;
}

/** "effort 2.3 · 1 shift". */
export function optionMeta(option: PassageOption): string {
  const parts = [t("positions.effort", { value: formatEffort(option.effort) }), t("positions.shifts", { count: option.shifts })];
  if (option.impossible) parts.push(t("positions.impossible"));
  return parts.join(" · ");
}

function optionRow(view: PositionsView, option: PassageOption): HTMLElement {
  const row = element("button", "positions-row");
  row.type = "button";
  row.setAttribute("role", "option");
  const shown = view.isShown(option);
  row.setAttribute("aria-selected", String(shown));
  row.classList.toggle("cheapest", option.cheapest);
  row.classList.toggle("shown", shown);
  row.classList.toggle("impossible", option.impossible);
  row.title = t("positions.row.title", { total: formatEffort(option.total) });
  const head = element("span", "positions-row-head");
  head.append(element("span", "positions-row-name", optionName(option)));
  if (option.cheapest) head.append(element("span", "positions-badge", t("positions.cheapest")));
  if (shown) head.append(element("span", "positions-badge shown", t("positions.shown")));
  head.append(element("span", "positions-row-meta", optionMeta(option)));
  const tab = element("pre", "positions-tab", miniTab(option.events, view.names).join("\n"));
  row.append(head, tab);
  row.addEventListener("mouseenter", () => view.onHover(option));
  row.addEventListener("focus", () => view.onHover(option));
  row.addEventListener("mouseleave", () => view.onHover(null));
  row.addEventListener("blur", () => view.onHover(null));
  row.addEventListener("click", () => view.onPick(option));
  return row;
}

/** Fill `panel` for `view`. */
export function renderPositionsDialog(panel: HTMLElement, view: PositionsView): void {
  const header = element("div", "positions-header");
  header.append(element("strong", "positions-title", t("positions.title")), element("span", "positions-place", view.heading));
  const close = element("button", "positions-close", "✕");
  close.type = "button";
  close.setAttribute("aria-label", t("common.close"));
  close.addEventListener("click", () => view.onClose());
  header.append(close);
  const children: HTMLElement[] = [header];
  const state = view.state;
  if (state.kind === "loading") {
    children.push(element("p", "positions-note", t("positions.loading")));
  } else if (state.kind === "failed") {
    const note = element("p", "positions-note error", t("positions.failed"));
    note.title = state.detail;
    children.push(note, element("p", "positions-note", state.detail));
  } else if (state.options.length === 0) {
    children.push(element("p", "positions-note", t("positions.none")));
  } else {
    const list = element("div", "positions-list");
    list.setAttribute("role", "listbox");
    list.append(...state.options.map((option) => optionRow(view, option)));
    children.push(list);
    children.push(element("p", "positions-note", view.previewable ? t("positions.hint") : t("positions.hint.noPreview")));
  }
  panel.replaceChildren(...children);
}
