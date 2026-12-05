// Transposing the shown score (view only: the file never changes). Every
// pitched track moves by the same number of semitones, sound included;
// drums never. A stringed track keeps its tab shapes — the fret numbers as
// written — and moves its capo (up) or its tuning (down, or below its capo)
// instead, so no fret goes negative; other tracks move their notes.
//
// Pure functions only — no DOM, no alphaTab — so they can be unit tested
// with vitest. `main.ts` applies them to the loaded score.

export const TRANSPOSE_MIN = -12;
export const TRANSPOSE_MAX = 12;

/** A whole number of semitones in range; 0 for anything else. */
export function clampTranspose(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return 0;
  return Math.max(TRANSPOSE_MIN, Math.min(TRANSPOSE_MAX, Math.round(value)));
}

/** What a staff's pitch depends on (as the file gives it). */
export interface StaffPitch {
  capo: number;
  /** MIDI pitches of the open strings; empty when not stringed. */
  tuning: number[];
  /** alphaTab's own offset of a non-stringed staff (subtracted). */
  transpositionPitch: number;
  percussion: boolean;
}

/** `original` moved by `semitones`. Stringed: capo + semitones when that
 * isn't negative, else no capo and the strings tuned down by what's left.
 * Others: their notes move. Drums: unchanged. */
export function transposeStaff(original: StaffPitch, semitones: number): StaffPitch {
  if (original.percussion || semitones === 0) return { ...original, tuning: [...original.tuning] };
  if (original.tuning.length > 0) {
    const capo = original.capo + semitones;
    if (capo >= 0) return { ...original, capo, tuning: [...original.tuning] };
    return { ...original, capo: 0, tuning: original.tuning.map((pitch) => pitch + capo) };
  }
  return { ...original, tuning: [], transpositionPitch: original.transpositionPitch - semitones };
}

/** A key signature (fifths: −7 = 7 flats … 7 = 7 sharps) moved by
 * `semitones`: the key with the fewest accidentals, flats for the
 * six-accidental key when the original had flats. */
export function transposeKeySignature(fifths: number, semitones: number): number {
  if (semitones === 0) return fifths;
  // A semitone is 7 steps around the circle of fifths.
  let moved = (((fifths + 7 * semitones) % 12) + 12) % 12;
  if (moved > 6) moved -= 12;
  if (moved === 6 && fifths < 0) moved = -6;
  return moved;
}

/** "0", "+2", "−3" (a real minus sign). */
export function transposeLabel(semitones: number): string {
  if (semitones > 0) return `+${semitones}`;
  if (semitones < 0) return `−${-semitones}`;
  return "0";
}

/** How to play a stringed track's unchanged shapes in the new key: "Capo
 * 2", "No capo", "Tune down 3"; "" when nothing changes. */
export function shapeHint(original: StaffPitch, semitones: number): string {
  if (original.percussion || original.tuning.length === 0 || semitones === 0) return "";
  const moved = transposeStaff(original, semitones);
  const lowered = original.tuning[0] - moved.tuning[0];
  if (lowered > 0) {
    const tune = `Tune down ${lowered}`;
    return original.capo > 0 ? `No capo, ${tune.toLowerCase()}` : tune;
  }
  return moved.capo > 0 ? `Capo ${moved.capo}` : "No capo";
}

/** The score bar's tooltip for a transposition. */
export function transposeTitle(semitones: number, hint: string): string {
  if (semitones === 0) return "Transpose the score (view only): − / + a semitone";
  const steps = Math.abs(semitones);
  const way = semitones > 0 ? "up" : "down";
  const shapes = hint ? ` Tab keeps its shapes: ${hint.charAt(0).toLowerCase()}${hint.slice(1)}.` : "";
  return `Transposed ${way} ${steps} semitone${steps === 1 ? "" : "s"} (view and sound; the file is unchanged).${shapes}`;
}
