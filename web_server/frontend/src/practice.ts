// Practice helpers: tempo, loop range, count-in (Roadmap-web Part 4.3).
//
// Pure functions only — no DOM, no alphaTab runtime — so they can be unit
// tested with vitest. `main.ts` wires them to alphaTab and the toolbar.

// ── Tempo ─────────────────────────────────────────────────────────────────────

export const SPEED_MIN_PCT = 20;
export const SPEED_MAX_PCT = 200;
export const SPEED_STEP_PCT = 5;
export const DEFAULT_SPEED_PCT = 100;

/** Snap to the slider step and clamp to 20–200 %. Garbage → 100 %. */
export function clampSpeedPct(pct: number): number {
  if (!Number.isFinite(pct)) return DEFAULT_SPEED_PCT;
  const stepped = Math.round(pct / SPEED_STEP_PCT) * SPEED_STEP_PCT;
  return Math.min(SPEED_MAX_PCT, Math.max(SPEED_MIN_PCT, stepped));
}

/** alphaTab's `playbackSpeed` factor (1.0 = 100 %). */
export function speedFactor(pct: number): number {
  return clampSpeedPct(pct) / 100;
}

export function formatSpeed(pct: number): string {
  return `${clampSpeedPct(pct)}%`;
}

/** Score tempo scaled by the speed, rounded; `null` for an unknown tempo. */
export function effectiveBpm(scoreTempo: number, pct: number): number | null {
  if (!Number.isFinite(scoreTempo) || scoreTempo <= 0) return null;
  return Math.round((scoreTempo * clampSpeedPct(pct)) / 100);
}

export function formatBpm(bpm: number | null): string {
  return bpm === null ? "" : `♩ = ${bpm}`;
}

// ── Loop range ───────────────────────────────────────────────────────────────

/** Inclusive range of 0-based written bar indexes. */
export interface BarRange {
  firstBar: number;
  lastBar: number;
}

/** Clicks may come in either order; the range always runs forwards. */
export function orderedBarRange(barA: number, barB: number): BarRange {
  return { firstBar: Math.min(barA, barB), lastBar: Math.max(barA, barB) };
}

/** The written bars a tick range plays (every pass it overlaps, from the
 * tick cache's bars in play order), or `null` when it overlaps none: a loop
 * over a repeat (bar 2, back to 1, then 2) covers bars 1–2. */
export function coveredBarRange(
  played: ReadonlyArray<{ start: number; end: number; masterBar: { index: number } }>,
  startTick: number,
  endTick: number,
): BarRange | null {
  let range: BarRange | null = null;
  for (const lookup of played) {
    if (lookup.end <= startTick || lookup.start > endTick) continue;
    const bar = lookup.masterBar.index;
    range = range ? orderedBarRange(Math.min(range.firstBar, bar), Math.max(range.lastBar, bar)) : { firstBar: bar, lastBar: bar };
  }
  return range;
}

/** `Bar 5` / `Bars 5–8` (1-based), or empty without a range. */
export function formatBarRange(range: BarRange | null): string {
  if (!range) return "";
  const first = range.firstBar + 1;
  const last = range.lastBar + 1;
  return first === last ? `Bar ${first}` : `Bars ${first}–${last}`;
}

/** Two-click "set loop" interaction. */
export type LoopSelection =
  | { phase: "idle" }
  | { phase: "awaitingStart" }
  | { phase: "awaitingEnd"; startBar: number };

export const IDLE_SELECTION: LoopSelection = { phase: "idle" };

export function beginLoopSelection(): LoopSelection {
  return { phase: "awaitingStart" };
}

export interface LoopSelectionStep {
  selection: LoopSelection;
  /** Set once the second bar was picked. */
  range: BarRange | null;
}

/** Feed a clicked bar into the selection. Idle selections ignore clicks. */
export function selectLoopBar(selection: LoopSelection, barIndex: number): LoopSelectionStep {
  switch (selection.phase) {
    case "idle":
      return { selection, range: null };
    case "awaitingStart":
      return { selection: { phase: "awaitingEnd", startBar: barIndex }, range: null };
    case "awaitingEnd":
      return {
        selection: IDLE_SELECTION,
        range: orderedBarRange(selection.startBar, barIndex),
      };
  }
}

/** Hint shown while selecting, or `null` when idle. */
export function loopSelectionPrompt(selection: LoopSelection): string | null {
  switch (selection.phase) {
    case "idle":
      return null;
    case "awaitingStart":
      return "Click the first bar of the loop";
    case "awaitingEnd":
      return `Click the last bar (from bar ${selection.startBar + 1})`;
  }
}

/**
 * Ticks short of the next bar where the range ends, so the downbeat after
 * the loop does not sound. Same margin alphaTab uses for drag selections.
 */
export const LOOP_END_MARGIN_TICKS = 50;

export interface TickRange {
  startTick: number;
  endTick: number;
}

/**
 * Whole-bar playback range from MIDI tick positions: start of the first bar
 * up to the end of the last one. `null` when the range would be empty (e.g.
 * a jump makes the last bar's first play come before the first bar's).
 */
export function loopTickRange(
  firstBarStart: number,
  lastBarStart: number,
  lastBarDuration: number,
): TickRange | null {
  if (!(lastBarDuration > 0)) return null;
  const endTick = lastBarStart + lastBarDuration - LOOP_END_MARGIN_TICKS;
  if (endTick <= firstBarStart) return null;
  return { startTick: Math.max(0, firstBarStart), endTick };
}

// ── Count-in / metronome (Parts 4.3, 4.4) ────────────────────────────────────

/** alphaTab's `countInVolume` / `metronomeVolume` for an on/off toggle
 * (0 = off, 1 = full). */
export function clickVolume(enabled: boolean): number {
  return enabled ? 1 : 0;
}

/** Read a `"1"` / `"0"` localStorage flag, with a fallback for anything else. */
export function parseStoredFlag(value: string | null, fallback: boolean): boolean {
  if (value === "1") return true;
  if (value === "0") return false;
  return fallback;
}

export function storedFlag(enabled: boolean): string {
  return enabled ? "1" : "0";
}

/** The part of `Storage` the toggles need (so tests can pass a fake). */
export interface FlagStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

/** Read a persisted toggle. Storage can be missing or throw (blocked site
 * data, some private modes) — the toggle then simply starts at `fallback`. */
export function loadFlag(storage: FlagStorage | null, key: string, fallback: boolean): boolean {
  try {
    return parseStoredFlag(storage?.getItem(key) ?? null, fallback);
  } catch {
    return fallback;
  }
}

/** Persist a toggle; a failing storage only loses the preference. */
export function saveFlag(storage: FlagStorage | null, key: string, enabled: boolean): void {
  try {
    storage?.setItem(key, storedFlag(enabled));
  } catch {
    // Storage unavailable: keep the in-memory state only.
  }
}
