// "Practice this" (Roadmap-web 20.6): loop the selected bars starting
// slower, the speed raised every few passes up to a target, then kept there.
// No listening: a pass is one loop played through. Pure helpers; main.ts
// counts the passes (alphaTab's `playerFinished` fires at each loop's end).

import { SPEED_MAX_PCT, SPEED_MIN_PCT } from "./practice";

export interface RampSettings {
  /** Speed of the first pass, in percent. */
  start: number;
  /** Speed the ramp stops at, in percent. */
  target: number;
  /** Raised by this many percent at a time. */
  step: number;
  /** Raised after this many passes. */
  every: number;
}

export const DEFAULT_RAMP: Readonly<RampSettings> = { start: 70, target: 100, step: 5, every: 2 };

export const RAMP_STEP_MIN = 1;
export const RAMP_STEP_MAX = 50;
export const RAMP_EVERY_MIN = 1;
export const RAMP_EVERY_MAX = 20;

/** `value` as a whole number in `[min, max]`; `fallback` when it isn't a
 * finite number. */
function clampWhole(value: unknown, min: number, max: number, fallback: number): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return fallback;
  return Math.min(max, Math.max(min, Math.round(value)));
}

/** Settings with each value kept in range; a missing or bad one takes its
 * default. */
export function clampRamp(values: Partial<Record<keyof RampSettings, unknown>>): RampSettings {
  return {
    start: clampWhole(values.start, SPEED_MIN_PCT, SPEED_MAX_PCT, DEFAULT_RAMP.start),
    target: clampWhole(values.target, SPEED_MIN_PCT, SPEED_MAX_PCT, DEFAULT_RAMP.target),
    step: clampWhole(values.step, RAMP_STEP_MIN, RAMP_STEP_MAX, DEFAULT_RAMP.step),
    every: clampWhole(values.every, RAMP_EVERY_MIN, RAMP_EVERY_MAX, DEFAULT_RAMP.every),
  };
}

/** The remembered settings (JSON), the defaults for what's missing. */
export function parseRampSettings(raw: string | null | undefined): RampSettings {
  if (!raw) return { ...DEFAULT_RAMP };
  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return { ...DEFAULT_RAMP };
    return clampRamp(parsed as Record<string, unknown>);
  } catch {
    return { ...DEFAULT_RAMP };
  }
}

/** Where the run is after `passesDone` whole passes. */
export interface RampPoint {
  /** Speed of the pass being played, in percent. */
  speed: number;
  /** Number of the pass being played, from 1. */
  pass: number;
  /** The speed is the target: it won't change any more. */
  reached: boolean;
}

/** The speed after `passesDone` passes: `step` closer to the target every
 * `every` passes, never past it. A start above the target slows down. */
export function rampPoint(settings: RampSettings, passesDone: number): RampPoint {
  const done = Math.max(0, Math.floor(passesDone));
  const raises = Math.floor(done / settings.every);
  const distance = Math.abs(settings.target - settings.start);
  const moved = Math.min(distance, raises * settings.step);
  const speed = settings.target >= settings.start ? settings.start + moved : settings.start - moved;
  return { speed, pass: done + 1, reached: moved === distance };
}

/** Passes before the target is reached (0 when the start is the target). */
export function passesToTarget(settings: RampSettings): number {
  const raises = Math.ceil(Math.abs(settings.target - settings.start) / settings.step);
  return raises * settings.every;
}
