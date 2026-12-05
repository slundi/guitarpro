import { describe, expect, it } from "vitest";

import {
  type StaffPitch,
  clampTranspose,
  shapeHint,
  transposeKeySignature,
  transposeLabel,
  transposeStaff,
  transposeTitle,
} from "./transpose";

const GUITAR: StaffPitch = { capo: 0, tuning: [64, 59, 55, 50, 45, 40], transpositionPitch: 0, percussion: false };
const PIANO: StaffPitch = { capo: 0, tuning: [], transpositionPitch: 0, percussion: false };
const DRUMS: StaffPitch = { capo: 0, tuning: [], transpositionPitch: 0, percussion: true };

describe("transposing a staff", () => {
  it("moves a guitar's capo up, its tuning down", () => {
    expect(transposeStaff(GUITAR, 2)).toEqual({ ...GUITAR, capo: 2 });
    expect(transposeStaff(GUITAR, -3).tuning).toEqual([61, 56, 52, 47, 42, 37]);
    expect(transposeStaff(GUITAR, -3).capo).toBe(0);
  });

  it("uses a capo already there before retuning", () => {
    const capo3 = { ...GUITAR, capo: 3 };
    expect(transposeStaff(capo3, -2)).toEqual({ ...capo3, capo: 1 });
    const down = transposeStaff(capo3, -5);
    expect(down.capo).toBe(0);
    expect(down.tuning[5]).toBe(38);
  });

  it("moves other notes, never drums", () => {
    expect(transposeStaff(PIANO, 4).transpositionPitch).toBe(-4);
    expect(transposeStaff({ ...PIANO, transpositionPitch: 12 }, -2).transpositionPitch).toBe(14);
    expect(transposeStaff(DRUMS, 5)).toEqual(DRUMS);
  });

  it("gives back the original at 0, without sharing its tuning", () => {
    const same = transposeStaff(GUITAR, 0);
    expect(same).toEqual(GUITAR);
    expect(same.tuning).not.toBe(GUITAR.tuning);
  });
});

describe("key signatures", () => {
  it("move around the circle of fifths", () => {
    // C + 2 = D (2 sharps); G − 2 = F (1 flat); E♭ + 1 = E (4 sharps).
    expect(transposeKeySignature(0, 2)).toBe(2);
    expect(transposeKeySignature(1, -2)).toBe(-1);
    expect(transposeKeySignature(-3, 1)).toBe(4);
    // C + 1: D♭ (5 flats) rather than C♯ (7 sharps).
    expect(transposeKeySignature(0, 1)).toBe(-5);
    expect(transposeKeySignature(0, 12)).toBe(0);
    expect(transposeKeySignature(-7, 0)).toBe(-7);
  });

  it("spell the six-accidental key like the original", () => {
    // F (1 flat) + 1 = G♭; G (1 sharp) − 1 = F♯.
    expect(transposeKeySignature(-1, 1)).toBe(-6);
    expect(transposeKeySignature(1, -1)).toBe(6);
  });
});

describe("labels", () => {
  it("say how far and how to keep the shapes", () => {
    expect(transposeLabel(0)).toBe("0");
    expect(transposeLabel(3)).toBe("+3");
    expect(transposeLabel(-2)).toBe("−2");
    expect(shapeHint(GUITAR, 2)).toBe("Capo 2");
    expect(shapeHint(GUITAR, -3)).toBe("Tune down 3");
    expect(shapeHint({ ...GUITAR, capo: 2 }, -2)).toBe("No capo");
    expect(shapeHint({ ...GUITAR, capo: 1 }, -3)).toBe("No capo, tune down 2");
    expect(shapeHint(GUITAR, 0)).toBe("");
    expect(shapeHint(PIANO, 2)).toBe("");
    expect(transposeTitle(0, "")).toContain("view only");
    expect(transposeTitle(-1, "Tune down 1")).toBe(
      "Transposed down 1 semitone (view and sound; the file is unchanged). Tab keeps its shapes: tune down 1.",
    );
  });

  it("clamp what's remembered", () => {
    expect(clampTranspose(3.4)).toBe(3);
    expect(clampTranspose(40)).toBe(12);
    expect(clampTranspose(-40)).toBe(-12);
    expect(clampTranspose("2")).toBe(0);
    expect(clampTranspose(Number.NaN)).toBe(0);
  });
});
