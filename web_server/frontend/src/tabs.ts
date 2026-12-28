// The page's tabs: Library, Favorites and one tab per open score. Only the
// active score is loaded in alphaTab; the others keep their server session
// id and what to restore when shown again (tracks, loop, position, view).
// Disk tabs are remembered across reloads (uploads have no path to reopen).
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `main.ts` renders them.

import { type BassRemoval, readBassRemovals } from "./bassRemoval";
import { type ChordPick, readChordPicks } from "./chordAlternatives";
import type { EditState } from "./editorView";
import { EMPTY_MIX, type MixerState, readMixer } from "./mixer";
import { baseName } from "./paths";
import { clampTranspose } from "./transpose";

/** How a score is shown; each score tab keeps its own. */
export interface ViewState {
  /** "notation-tab" | "notation" | "tab". */
  mode: string;
  /** "page" | "horizontal". */
  layout: string;
  zoomPct: number;
  /** Instrument view: "off" | "auto" | "strings" | "piano". */
  instrument: string;
  /** Semitones the score is transposed by (view only; 0: as written). */
  transpose: number;
  /** Chord alternatives picked (view only; empty: as written). */
  chords: ChordPick[];
  /** Notes removed from the view (Remove bass; empty: as written). */
  bass: BassRemoval[];
  /** The track timeline is open (bottom panel). */
  timeline: boolean;
  /** The mixer is open (bottom panel). */
  mixer: boolean;
  /** The bottom panel's tab shown when more than one of the instrument
   * view, the timeline and the mixer is on. */
  bottomTab: BottomTab;
}

export type BottomTab = "instrument" | "timeline" | "mixer" | "sync";

export interface LoopState {
  /** 0-based bar indexes. */
  firstBar: number;
  lastBar: number;
  looping: boolean;
}

export interface PositionState {
  /** Playback cursor (MIDI tick). */
  tick: number;
  scrollTop: number;
  scrollLeft: number;
}

export interface ScoreTab {
  /** The page's own id for the tab ("t3"). */
  key: string;
  /** The server session; `null` until opened (a tab restored after a reload). */
  sessionId: string | null;
  /** Where the file is on disk; `null` for an upload. */
  path: string | null;
  title: string;
  /** `null`: whatever is showing when it's first opened. */
  view: ViewState | null;
  /** Indexes of the tracks shown; `null`: all. */
  tracks: number[] | null;
  loop: LoopState | null;
  position: PositionState | null;
  /** By track index: the track setup shown instead of its default;
   * `null`: the defaults. */
  setups: Record<string, number> | null;
  /** The mixer's changes to the file's mix (view only). */
  mix: MixerState;
  /** Edit mode as the tab was left (not kept over a reload). */
  edit?: EditState | null;
}

export type ActiveTab = { kind: "library" } | { kind: "favorites" } | { kind: "gear" } | { kind: "score"; key: string };

export interface TabsState {
  tabs: ScoreTab[];
  active: ActiveTab;
  /** For the next tab's key. */
  nextKey: number;
}

export const LIBRARY: ActiveTab = { kind: "library" };
export const FAVORITES: ActiveTab = { kind: "favorites" };
export const GEAR: ActiveTab = { kind: "gear" };
export const EMPTY_TABS: TabsState = { tabs: [], active: LIBRARY, nextKey: 1 };
export const PREF_OPEN_TABS = "openTabs";

export function findTab(state: TabsState, key: string): ScoreTab | undefined {
  return state.tabs.find((tab) => tab.key === key);
}

export function findByPath(state: TabsState, path: string): ScoreTab | undefined {
  return state.tabs.find((tab) => tab.path === path);
}

export function findBySession(state: TabsState, sessionId: string): ScoreTab | undefined {
  return state.tabs.find((tab) => tab.sessionId === sessionId);
}

/** The active score tab; `null` on Library or Favorites. */
export function activeScoreTab(state: TabsState): ScoreTab | null {
  const active = state.active;
  return active.kind === "score" ? findTab(state, active.key) ?? null : null;
}

export function isActive(state: TabsState, tab: ActiveTab): boolean {
  if (tab.kind !== state.active.kind) return false;
  return tab.kind !== "score" || (state.active.kind === "score" && state.active.key === tab.key);
}

export function activate(state: TabsState, active: ActiveTab): TabsState {
  if (active.kind === "score" && !findTab(state, active.key)) return state;
  return { ...state, active };
}

/** Open a score in a tab and make it active: the tab already showing that
 * file when there is one (one tab per file), else a new one at the end. */
export function openScoreTab(
  state: TabsState,
  opened: { sessionId: string | null; path: string | null; title: string },
): { state: TabsState; tab: ScoreTab; existing: boolean } {
  const existing = opened.path ? findByPath(state, opened.path) : undefined;
  if (existing) {
    const tab = { ...existing, sessionId: opened.sessionId ?? existing.sessionId };
    const tabs = state.tabs.map((candidate) => (candidate.key === tab.key ? tab : candidate));
    return { state: { ...state, tabs, active: { kind: "score", key: tab.key } }, tab, existing: true };
  }
  const tab: ScoreTab = {
    key: `t${state.nextKey}`,
    sessionId: opened.sessionId,
    path: opened.path,
    title: opened.title,
    view: null,
    tracks: null,
    loop: null,
    position: null,
    setups: null,
    mix: EMPTY_MIX,
  };
  return {
    state: { tabs: [...state.tabs, tab], active: { kind: "score", key: tab.key }, nextKey: state.nextKey + 1 },
    tab,
    existing: false,
  };
}

export function updateTab(state: TabsState, key: string, patch: Partial<Omit<ScoreTab, "key">>): TabsState {
  return { ...state, tabs: state.tabs.map((tab) => (tab.key === key ? { ...tab, ...patch } : tab)) };
}

/** Close a tab. When it was the active one, its right neighbour becomes
 * active, else its left one, else the Library. */
export function closeTab(state: TabsState, key: string): TabsState {
  const index = state.tabs.findIndex((tab) => tab.key === key);
  if (index < 0) return state;
  const tabs = state.tabs.filter((tab) => tab.key !== key);
  if (!(state.active.kind === "score" && state.active.key === key)) return { ...state, tabs };
  const neighbour = tabs[index] ?? tabs[index - 1];
  return { ...state, tabs, active: neighbour ? { kind: "score", key: neighbour.key } : LIBRARY };
}

/** A tab's label: its title, else the file name, else "Untitled". */
export function tabLabel(tab: ScoreTab): string {
  return tab.title.trim() || (tab.path ? baseName(tab.path) : "") || "Untitled";
}

// ── Persistence ──────────────────────────────────────────────────────────────

interface SavedTab {
  path: string;
  title: string;
  view: ViewState | null;
  tracks: number[] | null;
  loop: LoopState | null;
  position: PositionState | null;
  setups: Record<string, number> | null;
  mix: MixerState;
}

export interface SavedTabs {
  version: 1;
  tabs: SavedTab[];
  /** "library", "favorites", "gear", or the index of the active tab in `tabs`. */
  active: "library" | "favorites" | "gear" | number;
}

/** What survives a reload: the tabs of files on disk (an upload can't be
 * reopened) and which tab was active. */
export function toSaved(state: TabsState): SavedTabs {
  const kept = state.tabs.filter((tab): tab is ScoreTab & { path: string } => tab.path !== null);
  const tabs = kept.map(({ path, title, view, tracks, loop, position, setups, mix }) => ({
    path,
    title,
    view,
    tracks,
    loop,
    position,
    setups,
    mix,
  }));
  let active: SavedTabs["active"] = state.active.kind === "score" ? "library" : state.active.kind;
  if (state.active.kind === "score") {
    const key = state.active.key;
    const index = kept.findIndex((tab) => tab.key === key);
    if (index >= 0) active = index;
  }
  return { version: 1, tabs, active };
}

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null;
const isNumber = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);

function readView(raw: unknown): ViewState | null {
  if (!isRecord(raw)) return null;
  const { mode, layout, zoomPct, instrument, transpose, chords, bass, timeline, mixer, bottomTab } = raw;
  if (typeof mode !== "string" || typeof layout !== "string" || !isNumber(zoomPct) || typeof instrument !== "string") {
    return null;
  }
  // Saved before transposing or chord alternatives existed: as written;
  // before the timeline or the mixer: closed.
  return {
    mode,
    layout,
    zoomPct,
    instrument,
    transpose: clampTranspose(transpose),
    chords: readChordPicks(chords),
    bass: readBassRemovals(bass),
    timeline: timeline === true,
    mixer: mixer === true,
    bottomTab: bottomTab === "timeline" || bottomTab === "mixer" ? bottomTab : "instrument",
  };
}

function readLoop(raw: unknown): LoopState | null {
  if (!isRecord(raw)) return null;
  const { firstBar, lastBar, looping } = raw;
  if (!isNumber(firstBar) || !isNumber(lastBar) || typeof looping !== "boolean") return null;
  return { firstBar, lastBar, looping };
}

function readPosition(raw: unknown): PositionState | null {
  if (!isRecord(raw)) return null;
  const { tick, scrollTop, scrollLeft } = raw;
  if (!isNumber(tick) || !isNumber(scrollTop) || !isNumber(scrollLeft)) return null;
  return { tick, scrollTop, scrollLeft };
}

function readTracks(raw: unknown): number[] | null {
  return Array.isArray(raw) && raw.every(isNumber) ? raw : null;
}

/** Track index → setup id; entries that aren't numbers dropped. */
function readSetups(raw: unknown): Record<string, number> | null {
  if (!isRecord(raw)) return null;
  const kept = Object.fromEntries(Object.entries(raw).filter(([key, value]) => /^\d+$/.test(key) && isNumber(value)));
  return Object.keys(kept).length > 0 ? kept as Record<string, number> : null;
}

/** The tabs saved by {@link toSaved}, not yet opened (no session); anything
 * unreadable is dropped, garbage gives no tabs. */
export function fromSaved(raw: unknown): TabsState {
  if (!isRecord(raw) || raw.version !== 1 || !Array.isArray(raw.tabs)) return EMPTY_TABS;
  const tabs: ScoreTab[] = [];
  // Saved index → the kept tab's key (dropped entries shift the rest).
  const keyAt = new Map<number, string>();
  for (const [index, saved] of raw.tabs.entries()) {
    if (!isRecord(saved) || typeof saved.path !== "string" || saved.path === "") continue;
    if (tabs.some((tab) => tab.path === saved.path)) continue;
    keyAt.set(index, `t${tabs.length + 1}`);
    tabs.push({
      key: `t${tabs.length + 1}`,
      sessionId: null,
      path: saved.path,
      title: typeof saved.title === "string" ? saved.title : "",
      view: readView(saved.view),
      tracks: readTracks(saved.tracks),
      loop: readLoop(saved.loop),
      position: readPosition(saved.position),
      setups: readSetups(saved.setups),
      mix: readMixer(saved.mix),
    });
  }
  let active: ActiveTab = raw.active === "favorites" ? FAVORITES : raw.active === "gear" ? GEAR : LIBRARY;
  if (isNumber(raw.active)) {
    const key = keyAt.get(raw.active);
    if (key) active = { kind: "score", key };
  }
  return { tabs, active, nextKey: tabs.length + 1 };
}
