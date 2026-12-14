// The selection menu (Roadmap-web 20.0): what can be done with the loop's
// bars. Opened from "⋯" next to the loop label, or by a right-click inside
// the selected bars (the browser's own menu elsewhere). Each item tells why
// it's greyed out. The items themselves live in main.ts; this module decides
// which are offered and where the panel goes.

import { element } from "./domKit";
import { t, type PlainKey } from "./i18n";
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
}

export type SelectionActionId = "saveLick" | "exportImage" | "copyTab" | "positions";

export interface SelectionAction {
  id: SelectionActionId;
  label: PlainKey;
  /** Why it can't be used now; `null` when it can. */
  blocked: PlainKey | null;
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

/** The menu's items, in order. */
export function selectionActions(state: SelectionState): SelectionAction[] {
  return [
    { id: "saveLick", label: "selection.saveLick", blocked: saveLickBlock(state) },
    { id: "exportImage", label: "selection.exportImage", blocked: exportImageBlock(state) },
    { id: "copyTab", label: "selection.copyTab", blocked: copyTabBlock(state) },
    // Other positions need the same: one track, with tab.
    { id: "positions", label: "selection.positions", blocked: copyTabBlock(state) },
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
  const children: HTMLElement[] = [element("div", "selection-menu-heading", heading), element("div", "menu-sep")];
  for (const action of actions) {
    const button = element("button", "menu-item", t(action.label));
    button.setAttribute("role", "menuitem");
    button.dataset.action = action.id;
    button.disabled = action.blocked !== null;
    button.addEventListener("click", () => onPick(action.id));
    children.push(button);
    if (action.blocked !== null) children.push(element("div", "selection-menu-reason", t(action.blocked)));
  }
  panel.replaceChildren(...children);
}
