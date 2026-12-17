// The selection menu (Roadmap-web 20.0): what can be done with the loop's
// bars. Opened from "⋯" next to the loop label, or by a right-click inside
// the selected bars (the browser's own menu elsewhere). Each item tells why
// it's greyed out. The items themselves live in main.ts; this module decides
// which are offered and where the panel goes.

import { element } from "./domKit";
import { t, type PlainKey } from "./i18n";
import type { BassMode } from "./bassRemoval";
import type { BarRange } from "./practice";

/** What the menu's items depend on. */
export interface SelectionState {
  /** The user-data database answered (favorites, licks). */
  userdata: boolean;
  scoreReady: boolean;
  /** The file on disk; `null` for an uploaded one. */
  path: string | null;
  /** The selected bars; `null` while they can't be told. */
  bars: BarRange | null;
  /** The selection's track: the one right-clicked or pressed last, else
   * the only one shown; `null` when several are shown and none was. */
  track: number | null;
  /** The selection's track has tab: stringed, not drums. */
  tabTrack: boolean;
  /** The selection's track has pitches (not drums only). */
  pitchedTrack: boolean;
  /** The selection's track is a keyboard: a grand staff, or a piano or
   * organ on one staff. */
  pianoTrack: boolean;
  /** The Remove bass modes already used on exactly these bars. */
  bassDone: readonly BassMode[];
  /** Playback can start: a sound font, or the file's backing track. */
  playable: boolean;
  /** The library index is on (a passage is searched in it). */
  index: boolean;
}

export type SelectionActionId =
  | "saveLick"
  | "exportImage"
  | "copyTab"
  | "positions"
  | "findPassage"
  | "findBars"
  | "practice"
  | "chordBeat"
  | `bass:${BassMode}`;

export interface SelectionAction {
  id: SelectionActionId;
  label: PlainKey;
  /** Why it can't be used now; `null` when it can. */
  blocked: PlainKey | null;
  /** Items of one group follow a heading (Remove bass). */
  group?: PlainKey;
}

/** Why the bars can't be saved as a lick or riff, or `null`. */
export function saveLickBlock(state: SelectionState): PlainKey | null {
  if (!state.userdata) return "selection.blocked.userdata";
  if (!state.scoreReady || state.bars === null) return "selection.blocked.rendering";
  if (state.path === null) return "selection.blocked.upload";
  if (state.track === null) return "selection.blocked.track";
  return null;
}

/** Why the bars can't be drawn as an image, or `null`. */
export function exportImageBlock(state: SelectionState): PlainKey | null {
  return !state.scoreReady || state.bars === null ? "selection.blocked.rendering" : null;
}

/** Why the bars can't be copied as ASCII tab, or `null`. */
export function copyTabBlock(state: SelectionState): PlainKey | null {
  if (!state.scoreReady || state.bars === null) return "selection.blocked.rendering";
  if (state.track === null) return "selection.blocked.track";
  if (!state.tabTrack) return "selection.blocked.noTab";
  return null;
}

/** Why the passage can't be searched for in the library, or `null`: its
 * track's melody is searched, any file (an upload too). */
export function findPassageBlock(state: SelectionState): PlainKey | null {
  if (!state.scoreReady || state.bars === null) return "selection.blocked.rendering";
  if (state.track === null) return "selection.blocked.track";
  if (!state.pitchedTrack) return "selection.blocked.noMelody";
  if (!state.index) return "selection.blocked.noIndex";
  return null;
}

/** Why the same bars can't be searched for in the library, or `null`:
 * the track's notes, any file (an upload too). */
export function findBarsBlock(state: SelectionState): PlainKey | null {
  if (!state.scoreReady || state.bars === null) return "selection.blocked.rendering";
  if (state.track === null) return "selection.blocked.track";
  if (!state.pitchedTrack) return "selection.blocked.noBars";
  if (!state.index) return "selection.blocked.noIndex";
  return null;
}

/** Why the bars can't be practised with a speed ramp, or `null`. Any
 * track: the shown ones all play. */
export function practiceBlock(state: SelectionState): PlainKey | null {
  if (!state.scoreReady || state.bars === null) return "selection.blocked.rendering";
  if (!state.playable) return "selection.blocked.player";
  return null;
}

const BASS_LABELS: Record<BassMode, PlainKey> = {
  lowest: "selection.bass.lowest",
  slash: "selection.bass.slash",
  lowString: "selection.bass.lowString",
  lowStrings: "selection.bass.lowStrings",
  leftHand: "selection.bass.leftHand",
};

/** Why `mode` can't remove bass from the bars, or `null`. */
export function removeBassBlock(state: SelectionState, mode: BassMode): PlainKey | null {
  if (!state.scoreReady || state.bars === null) return "selection.blocked.rendering";
  if (state.track === null) return "selection.blocked.track";
  if (!state.pitchedTrack) return "selection.blocked.drums";
  // A piano's strings in a Guitar Pro file aren't played as strings.
  if ((mode === "lowString" || mode === "lowStrings") && (!state.tabTrack || state.pianoTrack)) return "selection.blocked.noTab";
  if (mode === "leftHand" && !state.pianoTrack) return "selection.blocked.notPiano";
  if (state.bassDone.includes(mode)) return "selection.blocked.bassDone";
  return null;
}

/** Whether a track is played with two hands on keys: a grand staff, or a
 * piano or organ (GM programs 0–7, 16–23) on one staff; never a track
 * showing tab. (Guitar Pro gives every track strings, pianos too: having a
 * tuning tells nothing.) */
export function isKeyboardTrack(staves: number, showsTab: boolean, program: number): boolean {
  if (showsTab) return false;
  return staves >= 2 || (program >= 0 && program <= 7) || (program >= 16 && program <= 23);
}

/** The menu's items, in order. */
export function selectionActions(state: SelectionState): SelectionAction[] {
  return [
    { id: "saveLick", label: "selection.saveLick", blocked: saveLickBlock(state) },
    { id: "exportImage", label: "selection.exportImage", blocked: exportImageBlock(state) },
    { id: "copyTab", label: "selection.copyTab", blocked: copyTabBlock(state) },
    // Other positions need the same: one track, with tab.
    { id: "positions", label: "selection.positions", blocked: copyTabBlock(state) },
    { id: "findPassage", label: "selection.findPassage", blocked: findPassageBlock(state) },
    { id: "findBars", label: "selection.findBars", blocked: findBarsBlock(state) },
    { id: "practice", label: "selection.practice", blocked: practiceBlock(state) },
    ...(["lowest", "slash", "lowString", "lowStrings", "leftHand"] as const).map((mode): SelectionAction => ({
      id: `bass:${mode}`,
      label: BASS_LABELS[mode],
      blocked: removeBassBlock(state, mode),
      group: "selection.removeBass",
    })),
  ];
}

/** Whether written bar `bar` is one of the selected `bars`. */
export function barInSelection(bars: BarRange | null, bar: number): boolean {
  return bars !== null && bar >= bars.firstBar && bar <= bars.lastBar;
}

export interface Place {
  left: number;
  top: number;
}

const MARGIN = 8;

/** Opened from the ⋯ button whose box starts at (`anchorLeft`,
 * `anchorTop`): just above it (it's in the bottom bar), kept inside a view
 * `viewWidth` wide. */
export function placeAbove(anchorLeft: number, anchorTop: number, width: number, height: number, viewWidth: number): Place {
  return {
    left: Math.max(MARGIN, Math.min(anchorLeft, viewWidth - width - MARGIN)),
    top: Math.max(MARGIN, anchorTop - height - 4),
  };
}

/** Opened by a right-click at (`x`, `y`): its corner on the pointer, moved
 * left or up when it would leave the view, as a context menu does. */
export function placeAtPointer(x: number, y: number, width: number, height: number, viewWidth: number, viewHeight: number): Place {
  const left = x + width <= viewWidth - MARGIN ? x : x - width;
  const top = y + height <= viewHeight - MARGIN ? y : y - height;
  return {
    left: Math.max(MARGIN, Math.min(left, viewWidth - width - MARGIN)),
    top: Math.max(MARGIN, Math.min(top, viewHeight - height - MARGIN)),
  };
}

/** Fill `panel`: a heading naming the bars (and track), then the items; a
 * greyed-out item has its reason written under it. */
export function renderSelectionMenu(
  panel: HTMLElement,
  heading: string,
  actions: readonly SelectionAction[],
  onPick: (id: SelectionActionId) => void,
): void {
  let groupShown: PlainKey | undefined;
  const children: HTMLElement[] = [element("div", "selection-menu-heading", heading), element("div", "menu-sep")];
  actions.forEach((action, index) => {
    if (action.group && action.group !== groupShown) {
      children.push(element("div", "menu-sep"), element("div", "selection-menu-group", t(action.group)));
    }
    groupShown = action.group;
    const button = element("button", "menu-item", t(action.label));
    if (action.group) button.classList.add("in-group");
    button.setAttribute("role", "menuitem");
    button.dataset.action = action.id;
    button.disabled = action.blocked !== null;
    button.addEventListener("click", () => onPick(action.id));
    children.push(button);
    // Items of a group blocked for one reason: written once, under the last.
    const next = actions[index + 1];
    const sameNext = action.group !== undefined && next?.group === action.group && next.blocked === action.blocked;
    if (action.blocked !== null && !sameNext) children.push(element("div", "selection-menu-reason", t(action.blocked)));
  });
  panel.replaceChildren(...children);
}
