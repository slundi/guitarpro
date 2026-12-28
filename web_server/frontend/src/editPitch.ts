// Note letters typed on the editor's cursor (docs/Roadmap-editor.md, phase
// 4): which pitch a letter means, and where on the neck it goes.
//
// A pitch here is the written one, as a MIDI number: what the standard staff
// shows (a guitar's is an octave above what it sounds).
//
// Pure functions: no DOM, no alphaTab objects.

import { MAX_FRET } from "./editEntry";

export type Letter = "a" | "b" | "c" | "d" | "e" | "f" | "g";

/** C to B: the diatonic steps and their semitones. */
const STEPS: Record<Letter, number> = { c: 0, d: 1, e: 2, f: 3, g: 4, a: 5, b: 6 };
const SEMITONES = [0, 2, 4, 5, 7, 9, 11];

/** The steps a key signature alters, in the order it adds them. */
const SHARPS = [3, 0, 4, 1, 5, 2, 6];
const FLATS = [6, 2, 5, 1, 4, 0, 3];

/** How many semitones `key` (-7 flats … 7 sharps) alters `step` by. */
function keyAlter(step: number, key: number): number {
  if (key > 0) return SHARPS.indexOf(step) < key ? 1 : 0;
  return key < 0 && FLATS.indexOf(step) < -key ? -1 : 0;
}

/** A note on the staff: `index` counts diatonic steps up from C0. */
export interface Spelled {
  index: number;
  alter: number;
}

function midiOf({ index, alter }: Spelled): number {
  const step = ((index % 7) + 7) % 7;
  return (Math.floor(index / 7) + 1) * 12 + SEMITONES[step] + alter;
}

/** How a pitch is written in `key`: the key's own notes, else natural, else
 * sharp (flat in a flat key). */
export function spell(midi: number, key: number): Spelled {
  const alters = [null, 0, key < 0 ? -1 : 1];
  for (const wanted of alters) {
    for (let step = 0; step < 7; step++) {
      const alter = wanted ?? keyAlter(step, key);
      const octave = (midi - alter - SEMITONES[step]) / 12 - 1;
      if (Number.isInteger(octave)) return { index: octave * 7 + step, alter };
    }
  }
  return { index: 0, alter: 0 };
}

/** The pitch of `letter` typed after `reference`: the octave closest to it on
 * the staff (never more than a fourth away), with the accidental of the key
 * or of an earlier note of the bar on the same line (`inBar`, in order). */
export function typedPitch(letter: Letter, key: number, reference: number, inBar: readonly number[]): number {
  const step = STEPS[letter];
  const from = spell(reference, key).index;
  let index = from - (((from % 7) + 7) % 7) + step;
  if (index - from > 3) index -= 7;
  if (from - index > 3) index += 7;
  const earlier = inBar.map((midi) => spell(midi, key)).filter((note) => note.index === index);
  return midiOf({ index, alter: earlier.length > 0 ? earlier[earlier.length - 1].alter : keyAlter(step, key) });
}

/** A string to play on: `base` is the written pitch of its fret 0. */
export interface OpenString {
  string: number;
  base: number;
}

export interface Placed {
  string: number;
  fret: number;
}

const fretOn = (pitch: number, open: OpenString): number | null => {
  const fret = pitch - open.base;
  return fret >= 0 && fret <= MAX_FRET ? fret : null;
};

/** Where to play `pitch`: of the `free` strings, the one whose fret is
 * closest to the hand (`around`: the frets fretted just before; an open
 * string costs one fret). With no hand yet, the lowest fret. `null`: no
 * string can. */
export function placePitch(pitch: number, free: readonly OpenString[], around: readonly number[]): Placed | null {
  const fretted = around.filter((fret) => fret > 0).sort((first, second) => first - second);
  const hand = fretted.length > 0 ? fretted[Math.floor((fretted.length - 1) / 2)] : null;
  const cost = (fret: number) => (hand === null ? fret : fret === 0 ? 1 : Math.abs(fret - hand));
  const places = free.flatMap((open) => {
    const fret = fretOn(pitch, open);
    return fret === null ? [] : [{ string: open.string, fret }];
  });
  places.sort((first, second) => cost(first.fret) - cost(second.fret) || first.fret - second.fret);
  return places[0] ?? null;
}

/** The same pitch on the next of the `free` strings above (`up`) or below
 * `from` that can play it. */
export function nextString(pitch: number, free: readonly OpenString[], from: number, up: boolean): Placed | null {
  const beyond = free
    .filter((open) => (up ? open.string > from : open.string < from))
    .sort((first, second) => (up ? first.string - second.string : second.string - first.string));
  for (const open of beyond) {
    const fret = fretOn(pitch, open);
    if (fret !== null) return { string: open.string, fret };
  }
  return null;
}
