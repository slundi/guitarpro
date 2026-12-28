// Typing on the editor's cursor (docs/Roadmap-editor.md, phase 2): digits
// into frets, and whether a bar holds what its time signature says.
//
// Pure functions: no DOM, no alphaTab objects.

/** The highest fret typed. */
export const MAX_FRET = 24;

/** A first digit waiting for its second one. */
export interface Typed {
  /** Where it was typed. */
  at: string;
  fret: number;
}

export interface TypedDigit {
  fret: number;
  /** It completes the fret typed just before (one edit, not two). */
  second: boolean;
  /** Still waiting: a second digit may follow. */
  pending: Typed | null;
}

/** `digit` typed at `at`: the digits add up while the fret stays on the
 * neck. No timeout: moving or any other key ends the number. */
export function typeDigit(pending: Typed | null, at: string, digit: number): TypedDigit {
  if (pending && pending.at === at && pending.fret * 10 + digit <= MAX_FRET) {
    return { fret: pending.fret * 10 + digit, second: true, pending: null };
  }
  const waits = digit > 0 && digit * 10 <= MAX_FRET;
  return { fret: digit, second: false, pending: waits ? { at, fret: digit } : null };
}

export type BarFill = "full" | "incomplete" | "overfull";

/** Ticks a tuplet's rounding may leave. */
const ROUNDING = 5;

/** How a voice's beats (their durations in ticks) fill a bar of `length`. */
export function barFill(durations: readonly number[], length: number): BarFill {
  const total = durations.reduce((sum, ticks) => sum + ticks, 0);
  if (total > length + ROUNDING) return "overfull";
  return total < length - ROUNDING ? "incomplete" : "full";
}
