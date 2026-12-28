import { describe, expect, it } from "vitest";

import { nextString, placePitch, spell, typedPitch } from "./editPitch";

/** A guitar as written: an octave above its sound. */
const guitar = [52, 57, 62, 67, 71, 76].map((base, index) => ({ string: index + 1, base }));

describe("letters", () => {
  it("takes the octave closest on the staff", () => {
    expect(typedPitch("d", 0, 60, [])).toBe(62);
    expect(typedPitch("f", 0, 60, [])).toBe(65); // A fourth up, not a fifth down.
    expect(typedPitch("g", 0, 60, [])).toBe(55);
    expect(typedPitch("c", 0, 71, [])).toBe(72);
    expect(typedPitch("b", 0, 72, [])).toBe(71);
  });

  it("follows the key signature", () => {
    expect(typedPitch("f", 1, 67, [])).toBe(66);
    expect(typedPitch("b", -1, 69, [])).toBe(70);
    expect(typedPitch("e", 7, 64, [])).toBe(65); // E sharp.
    expect(typedPitch("c", -7, 71, [])).toBe(71); // C flat, above the B flat.
  });

  it("keeps an earlier accidental of the bar, on its line only", () => {
    expect(typedPitch("f", 0, 65, [66])).toBe(66);
    expect(typedPitch("f", 1, 67, [65])).toBe(65); // A natural in G major.
    expect(typedPitch("f", 0, 77, [66])).toBe(77);
    expect(typedPitch("f", 0, 65, [66, 65])).toBe(65);
  });

  it("spells by the key", () => {
    expect(spell(70, 0)).toEqual({ index: 33, alter: 1 });
    expect(spell(70, -2)).toEqual({ index: 34, alter: -1 });
    expect(spell(60, 0)).toEqual({ index: 28, alter: 0 });
  });
});

describe("strings", () => {
  it("starts at the lowest fret", () => {
    expect(placePitch(67, guitar, [])).toEqual({ string: 4, fret: 0 });
    expect(placePitch(52, guitar, [])).toEqual({ string: 1, fret: 0 });
  });

  it("stays by the hand", () => {
    expect(placePitch(72, guitar, [7, 9, 8])).toEqual({ string: 3, fret: 10 });
    expect(placePitch(76, guitar, [5, 0])).toEqual({ string: 5, fret: 5 });
  });

  it("says when no free string can", () => {
    expect(placePitch(40, guitar, [])).toBeNull();
    expect(placePitch(52, guitar.slice(1), [])).toBeNull();
    expect(placePitch(101, guitar, [])).toBeNull();
  });

  it("moves a pitch to the next string that has it", () => {
    expect(nextString(67, guitar, 4, false)).toEqual({ string: 3, fret: 5 });
    expect(nextString(67, guitar, 3, true)).toEqual({ string: 4, fret: 0 });
    expect(nextString(67, guitar, 4, true)).toBeNull();
    // A string taken by another note is passed over.
    expect(nextString(67, guitar.filter((open) => open.string !== 3), 4, false)).toEqual({ string: 2, fret: 10 });
  });
});
