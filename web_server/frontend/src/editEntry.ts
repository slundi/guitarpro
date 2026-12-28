// Typing on the editor's cursor (docs/Roadmap-editor.md, phases 2 and 5):
// digits into frets, the repeat signs, and whether a bar holds what its time
// signature says.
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

/** The keys the repeat signs are typed with: `|:`, `:|`, `%`. */
export type SignKey = "|" | ":" | "%";

export const isSignKey = (key: string): key is SignKey => key === "|" || key === ":" || key === "%";

/** A sign a next key may complete or change. */
export interface PendingSign {
  /** Where it was typed. */
  at: string;
  keys: "|" | ":" | ":|" | "%";
}

export interface TypedSign {
  /** The sign just completed. */
  sign: "repeatStart" | "repeatEnd" | "barRepeat" | null;
  pending: PendingSign | null;
}

export function typeSign(pending: PendingSign | null, at: string, key: SignKey): TypedSign {
  const before = pending?.at === at ? pending.keys : null;
  if (key === "%") return { sign: "barRepeat", pending: { at, keys: "%" } };
  if (key === ":" && before === "|") return { sign: "repeatStart", pending: null };
  if (key === "|" && before === ":") return { sign: "repeatEnd", pending: { at, keys: ":|" } };
  return { sign: null, pending: { at, keys: key } };
}

export type SignDigit =
  /** `:|3`: how many times the closed repeat plays. */
  | { sign: "passes"; count: number }
  /** `%2`: a repeat of two bars. */
  | { sign: "doubleBar" }
  /** `%4`: the four bars before, again. */
  | { sign: "fourBars" };

/** What `digit` makes of the sign typed just before; `null`: it isn't one of
 * its digits. */
export function signDigit(pending: PendingSign | null, at: string, digit: number): SignDigit | null {
  if (pending?.at !== at) return null;
  if (pending.keys === ":|") return digit >= 2 ? { sign: "passes", count: digit } : null;
  if (pending.keys !== "%") return null;
  if (digit === 2) return { sign: "doubleBar" };
  return digit === 4 ? { sign: "fourBars" } : null;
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
